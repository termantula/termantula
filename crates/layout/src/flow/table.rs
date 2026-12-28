//! Table layout: places the rows and cells of a table in a grid, with each
//! column as wide as its content needs, as far as the width allows.
//!
//! This is a simplified form of CSS 2.1's automatic table layout. Each
//! column has a narrowest width (its longest word) and a widest (its
//! content unwrapped), and the table shares its width out between them.
//! Columns are a whole number of character cells wide, with one blank
//! column between them. Each row is as tall as its tallest cell.
//! See <https://www.w3.org/TR/CSS2/tables.html#auto-table-layout>

use std::ops::Range;

use style::{
    BoxSizing, CaptionSide, ComputedStyle, Display, LengthPercentage, LengthPercentageAuto,
    VerticalAlign,
};

use super::{
    BorderLine, CELL_WIDTH, Flow, InlineCollector, LINE_HEIGHT, Rect, TextStyle, block_widths,
    cell_count, columns_for, columns_in, expand_tabs, resolve, resolve_auto, text_style,
};
use crate::boxes::{BoxId, BoxKind, BoxTree};
use crate::wrap::{display_width, min_content_width};

/// The number of blank columns between two table columns.
const GAP: usize = 1;

/// The most columns a table can have. Cells beyond them are not shown.
/// (Browsers allow more, but no table needs them in a terminal, and this
/// keeps a page from making a huge grid.)
const MAX_COLUMNS: usize = 1000;

/// The narrowest and widest a box can usefully be, in columns: its
/// min-content and max-content widths.
/// See <https://www.w3.org/TR/css-sizing-3/#intrinsic-sizes>
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Sizes {
    pub(super) min: usize,
    pub(super) max: usize,
}

/// A table's captions, and its cells placed in rows and columns.
#[derive(Debug, Default)]
struct Grid {
    captions: Vec<BoxId>,
    rows: Vec<Row>,
    /// In order of their first row, then of column.
    cells: Vec<Cell>,
    columns: usize,
}

/// A row of a table.
#[derive(Debug)]
struct Row {
    /// The row's box, or `None` for cells that were not in a row.
    id: Option<BoxId>,
    /// The row group (`<tbody>`, say) it is in, if any.
    group: Option<BoxId>,
}

/// A cell of a table, and the slots of the grid it covers.
#[derive(Debug)]
struct Cell {
    id: BoxId,
    row: usize,
    column: usize,
    rows: usize,
    columns: usize,
}

impl Grid {
    /// The grid of the table `table`. Header rows come first and footer
    /// rows last; cells not in a row get a row of their own.
    /// See <https://www.w3.org/TR/CSS2/tables.html#table-display>
    fn new(tree: &BoxTree, table: BoxId) -> Grid {
        let mut grid = Grid::default();
        let mut header = None;
        let mut footer = None;
        let mut body = Vec::new();
        for &child in &tree.get(table).children {
            if !tree.get(child).kind.is_block_level() {
                continue;
            }
            match tree.get(child).style.display {
                Display::TableCaption => grid.captions.push(child),
                Display::TableHeaderGroup if header.is_none() => header = Some(child),
                Display::TableFooterGroup if footer.is_none() => footer = Some(child),
                _ => body.push(child),
            }
        }

        // Each row's box, group and cells.
        let mut rows: Vec<(Option<BoxId>, Option<BoxId>, Vec<BoxId>)> = Vec::new();
        let mut loose = Vec::new();
        for part in header.into_iter().chain(body).chain(footer) {
            match tree.get(part).style.display {
                Display::TableRowGroup | Display::TableHeaderGroup | Display::TableFooterGroup => {
                    end_loose(&mut loose, None, &mut rows);
                    for &child in &tree.get(part).children {
                        if !tree.get(child).kind.is_block_level() {
                            continue;
                        }
                        if tree.get(child).style.display == Display::TableRow {
                            end_loose(&mut loose, Some(part), &mut rows);
                            rows.push((Some(child), Some(part), row_cells(tree, child)));
                        } else {
                            loose.push(child);
                        }
                    }
                    end_loose(&mut loose, Some(part), &mut rows);
                }
                Display::TableRow => {
                    end_loose(&mut loose, None, &mut rows);
                    rows.push((Some(part), None, row_cells(tree, part)));
                }
                _ => loose.push(part),
            }
        }
        end_loose(&mut loose, None, &mut rows);

        // Place the cells. A cell takes the first free slot in its row;
        // slots can be taken by cells from rows above that span down.
        // A row span stops at the end of the row's group, and 0 means "to
        // the end of the group".
        // See https://html.spec.whatwg.org/multipage/tables.html#forming-a-table
        let mut group_ends = vec![rows.len(); rows.len()];
        for index in (0..rows.len().saturating_sub(1)).rev() {
            group_ends[index] = if rows[index].1 == rows[index + 1].1 {
                group_ends[index + 1]
            } else {
                index + 1
            };
        }
        let mut taken: Vec<Vec<bool>> = vec![Vec::new(); rows.len()];
        for (index, (_, _, cells)) in rows.iter().enumerate() {
            let group_end = group_ends[index];
            let mut column = 0;
            for &cell in cells {
                while taken[index].get(column) == Some(&true) {
                    column += 1;
                }
                if column >= MAX_COLUMNS {
                    break;
                }
                let layout_box = tree.get(cell);
                let columns = layout_box.colspan.clamp(1, MAX_COLUMNS - column);
                let rows_left = group_end - index;
                let span_rows = match layout_box.rowspan {
                    0 => rows_left,
                    rowspan => rowspan.min(rows_left),
                };
                for row in &mut taken[index..index + span_rows] {
                    if row.len() < column + columns {
                        row.resize(column + columns, false);
                    }
                    row[column..column + columns].fill(true);
                }
                grid.cells.push(Cell {
                    id: cell,
                    row: index,
                    column,
                    rows: span_rows,
                    columns,
                });
                column += columns;
            }
        }

        // Drop columns that no cell starts in, such as those made only by
        // a `colspan="100"` meaning "all the columns". (Browsers do too:
        // otherwise each would add a gap.)
        let used = taken.iter().map(Vec::len).max().unwrap_or(0);
        let mut starts = vec![false; used];
        for cell in &grid.cells {
            starts[cell.column] = true;
        }
        // The new number of each old column, and of the end.
        let mut renumber = Vec::with_capacity(used + 1);
        let mut count = 0;
        for starts in starts {
            renumber.push(count);
            count += usize::from(starts);
        }
        renumber.push(count);
        for cell in &mut grid.cells {
            let end = renumber[cell.column + cell.columns];
            cell.column = renumber[cell.column];
            cell.columns = end - cell.column;
        }
        grid.columns = count;
        grid.rows = rows
            .into_iter()
            .map(|(id, group, _)| Row { id, group })
            .collect();
        grid
    }
}

/// Where a table has lines (from its borders and its cells'): one for
/// each boundary between columns, and between rows, including the outer
/// edges.
struct Lines {
    /// For each boundary between columns, from the left edge to the right.
    vertical: Vec<bool>,
    /// For each boundary between rows, from the top edge to the bottom.
    horizontal: Vec<bool>,
}

impl Lines {
    /// How many columns the lines and gaps take across a table: one
    /// between each pair of columns, line or not, and one for each line on
    /// the outside.
    fn across(&self) -> usize {
        let columns = self.vertical.len() - 1;
        if columns == 0 {
            return 0;
        }
        (columns - 1) * GAP
            + usize::from(self.vertical[0]) * GAP
            + usize::from(self.vertical[columns]) * GAP
    }
}

impl Grid {
    /// Where table `table`, with this grid, has lines. Borders are always
    /// "collapsed": a cell's border and its neighbour's are one line.
    /// See <https://www.w3.org/TR/CSS2/tables.html#collapsing-borders>
    fn lines(&self, tree: &BoxTree, table: BoxId) -> Lines {
        let mut vertical = vec![false; self.columns + 1];
        let mut horizontal = vec![false; self.rows.len() + 1];
        if self.columns > 0 && !self.rows.is_empty() {
            let style = &tree.get(table).style;
            horizontal[0] |= style.has_border(0);
            vertical[self.columns] |= style.has_border(1);
            horizontal[self.rows.len()] |= style.has_border(2);
            vertical[0] |= style.has_border(3);
        }
        for cell in &self.cells {
            let style = &tree.get(cell.id).style;
            horizontal[cell.row] |= style.has_border(0);
            vertical[cell.column + cell.columns] |= style.has_border(1);
            horizontal[cell.row + cell.rows] |= style.has_border(2);
            vertical[cell.column] |= style.has_border(3);
        }
        Lines {
            vertical,
            horizontal,
        }
    }
}

/// The percentage width each column of `grid` asks for, if any: the
/// largest its cells (those in it alone) ask for.
fn column_percents(tree: &BoxTree, grid: &Grid) -> Vec<Option<f32>> {
    let mut percents = vec![None; grid.columns];
    for cell in grid.cells.iter().filter(|cell| cell.columns == 1) {
        if let LengthPercentageAuto::Percent(percent) = tree.get(cell.id).style.width {
            let wanted: &mut Option<f32> = &mut percents[cell.column];
            *wanted = Some(wanted.map_or(percent, |other| other.max(percent)));
        }
    }
    percents
}

/// Puts cells that were not in a row into a row of their own.
fn end_loose(
    loose: &mut Vec<BoxId>,
    group: Option<BoxId>,
    rows: &mut Vec<(Option<BoxId>, Option<BoxId>, Vec<BoxId>)>,
) {
    if !loose.is_empty() {
        rows.push((None, group, std::mem::take(loose)));
    }
}

/// The cells of a row: its block-level children. A row holding only text
/// is one cell itself.
fn row_cells(tree: &BoxTree, row: BoxId) -> Vec<BoxId> {
    let children = &tree.get(row).children;
    let blocks: Vec<BoxId> = children
        .iter()
        .copied()
        .filter(|&child| tree.get(child).kind.is_block_level())
        .collect();
    if blocks.is_empty() && !children.is_empty() {
        vec![row]
    } else {
        blocks
    }
}

/// A fixed size in pixels, ignoring percentages, which can't be known
/// before the width is.
fn fixed(value: LengthPercentage) -> f32 {
    value.px().unwrap_or(0.0)
}

/// Shares `amount` out in proportion to `weights`, in whole numbers. What
/// is left after rounding down goes to those that lost the most to it.
fn share(amount: usize, weights: &[usize]) -> Vec<usize> {
    let total: usize = weights.iter().sum();
    if total == 0 {
        return vec![0; weights.len()];
    }
    let mut shares: Vec<usize> = weights.iter().map(|w| amount * w / total).collect();
    let mut left = amount - shares.iter().sum::<usize>();
    let mut by_remainder: Vec<usize> = (0..weights.len()).collect();
    by_remainder.sort_by_key(|&index| std::cmp::Reverse(amount * weights[index] % total));
    for index in by_remainder {
        if left == 0 {
            break;
        }
        shares[index] += 1;
        left -= 1;
    }
    shares
}

/// The widths of columns whose narrowest and widest widths are `min` and
/// `max`, sharing `room` columns. Each column gets at least its narrowest
/// width, if they all fit (see [`cut_to_fit`] if not); room beyond that
/// goes to the columns that can use it, in proportion to how much more
/// they could use. Room beyond their widest goes to the columns not
/// `fixed` (by a percentage width), if any.
fn distribute(min: &[usize], max: &[usize], fixed: &[bool], room: usize) -> Vec<usize> {
    let total_min: usize = min.iter().sum();
    let total_max: usize = max.iter().sum();
    if room <= total_min {
        return cut_to_fit(min, room);
    }
    let (base, weights, amount) = if room >= total_max {
        // Everything fits unwrapped; wider columns get more of the rest.
        let free: Vec<usize> = max
            .iter()
            .zip(fixed)
            .map(|(&max, &fixed)| if fixed { 0 } else { max.max(1) })
            .collect();
        let weights = if free.iter().any(|&weight| weight > 0) {
            free
        } else if total_max == 0 {
            vec![1; max.len()]
        } else {
            max.to_vec()
        };
        (max, weights, room - total_max)
    } else {
        let wants: Vec<usize> = min.iter().zip(max).map(|(min, max)| max - min).collect();
        (min, wants, room - total_min)
    };
    base.iter()
        .zip(share(amount, &weights))
        .map(|(base, extra)| base + extra)
        .collect()
}

/// Columns whose narrowest widths, `min`, add up to more than `room`, cut
/// to fit it: the widest are cut down to the same width, as wide as fits,
/// and the narrower are left as they are. Their text then wraps narrower
/// than its longest word, which is cut at the cell's edge, as a word too
/// long for a paragraph's line is. Browsers let the table overflow the
/// page instead, but a terminal can't show what is past its edge. Each
/// column keeps at least 1, so the result can still be wider than `room`
/// if there are more columns than that.
fn cut_to_fit(min: &[usize], room: usize) -> Vec<usize> {
    let widest = min.iter().copied().max().unwrap_or(0);
    // The widest cap at which the columns fit.
    let mut cap = widest;
    while cap > 1 && min.iter().map(|&width| width.min(cap)).sum::<usize>() > room {
        cap -= 1;
    }
    let mut widths: Vec<usize> = min.iter().map(|&width| width.min(cap)).collect();
    // What the cap left over goes, a column each, to the columns it cut,
    // the widest first.
    let mut left = room.saturating_sub(widths.iter().sum());
    let mut widest_first: Vec<usize> = (0..min.len()).collect();
    widest_first.sort_by_key(|&index| std::cmp::Reverse(min[index]));
    for index in widest_first {
        if left > 0 && widths[index] < min[index] {
            widths[index] += 1;
            left -= 1;
        }
    }
    widths
}

/// Widens `columns` (and the gaps between them) evenly, if need be, to
/// make `need` columns in all.
fn widen(columns: &mut [usize], need: usize) {
    let have = columns.iter().sum::<usize>() + columns.len().saturating_sub(1) * GAP;
    if need <= have || columns.is_empty() {
        return;
    }
    let extra = need - have;
    let count = columns.len();
    for (index, column) in columns.iter_mut().enumerate() {
        *column += extra / count + usize::from(index < extra % count);
    }
}

impl Flow<'_> {
    /// Whether box `id` is laid out as a table: it is one, and has rows,
    /// cells or captions in it. (One with only text in it is laid out like
    /// a block.)
    pub(super) fn is_table(&self, id: BoxId) -> bool {
        let layout_box = self.tree.get(id);
        matches!(
            layout_box.style.display,
            Display::Table | Display::InlineTable
        ) && layout_box
            .children
            .iter()
            .any(|&child| self.tree.get(child).kind.is_block_level())
    }

    /// The style table `id` is laid out with: with an `auto` width, it is
    /// as wide as its columns want, if there is room; and it is never
    /// narrower than its columns need.
    pub(super) fn table_style(
        &mut self,
        id: BoxId,
        mut style: ComputedStyle,
        containing: f32,
    ) -> ComputedStyle {
        let sizes = self.content_sizes(id);
        // The room it has: the containing block's width, less its margins,
        // borders and padding.
        let width = std::mem::replace(&mut style.width, LengthPercentageAuto::Auto);
        let room = columns_in(block_widths(&style, containing).content);
        style.width = width;
        if matches!(style.width, LengthPercentageAuto::Auto) {
            let columns = sizes.max.min(room);
            style.width = LengthPercentageAuto::Px(columns as f32 * CELL_WIDTH);
            style.box_sizing = BoxSizing::ContentBox;
        }
        // A table is at least as wide as its columns' narrowest widths, but
        // not wider than its room: there, its columns are cut to fit (see
        // `cut_to_fit`).
        let min = sizes.min.min(room) as f32 * CELL_WIDTH;
        if block_widths(&style, containing).content < min {
            style.width = LengthPercentageAuto::Px(min);
            style.box_sizing = BoxSizing::ContentBox;
            style.max_width = None;
        }
        style
    }

    /// The narrowest and widest the content of box `id` can be, without
    /// its own padding.
    pub(super) fn content_sizes(&mut self, id: BoxId) -> Sizes {
        if let Some(sizes) = self.sizes[id.index()] {
            return sizes;
        }
        let tree = self.tree;
        let layout_box = tree.get(id);
        let sizes = if layout_box.kind == BoxKind::Rule {
            Sizes { min: 1, max: 1 }
        } else if let Some(image) = layout_box
            .image
            .as_ref()
            .filter(|image| image.size.is_some())
        {
            // As wide as it is drawn, which `outer_sizes` adds from its
            // width. But one sized as a percentage of its container (as
            // `width: 100%` is) can be as narrow as that: it doesn't widen
            // a grid column or a flex item that holds it.
            // See https://drafts.csswg.org/css-sizing-3/#min-percentage-contribution
            let columns = image.columns();
            let style = &layout_box.style;
            let compressible = style
                .width
                .non_auto()
                .is_some_and(LengthPercentage::has_percentage)
                || style
                    .max_width
                    .is_some_and(LengthPercentage::has_percentage);
            Sizes {
                min: if compressible { 0 } else { columns },
                max: columns,
            }
        } else if self.is_table(id) {
            self.table_sizes(id)
        } else if self.is_flex_or_grid(id) {
            if layout_box.style.display == Display::Grid {
                self.grid_sizes(id)
            } else {
                self.flex_sizes(id)
            }
        } else if layout_box
            .children
            .iter()
            .any(|&child| tree.get(child).kind.is_block_level())
        {
            let mut sizes = Sizes::default();
            for &child in &layout_box.children {
                let child_sizes = self.outer_sizes(child);
                sizes.min = sizes.min.max(child_sizes.min);
                sizes.max = sizes.max.max(child_sizes.max);
            }
            sizes
        } else {
            let (mut sizes, floats) = inline_sizes(tree, id);
            // Floats go beside the text, if there is room.
            for float in floats {
                let float_sizes = self.outer_sizes(float);
                sizes.min = sizes.min.max(float_sizes.min);
                sizes.max += float_sizes.max;
            }
            sizes
        };
        self.sizes[id.index()] = Some(sizes);
        sizes
    }

    /// The narrowest and widest block-level box `id` can be, with its
    /// padding and margins, and with any fixed width it is given.
    pub(super) fn outer_sizes(&mut self, id: BoxId) -> Sizes {
        let mut sizes = self.content_sizes(id);
        let style = &self.tree.get(id).style;
        let padding = columns_for(fixed(style.padding[1]) + fixed(style.padding[3]));
        let content = |px: f32| match style.box_sizing {
            BoxSizing::ContentBox => columns_for(px),
            BoxSizing::BorderBox => columns_for(px).saturating_sub(padding),
        };
        // A fixed width is the width it wants, if its content fits.
        if let LengthPercentageAuto::Px(width) = style.width {
            sizes.max = content(width).max(sizes.min);
        }
        if let Some(LengthPercentage::Px(max_width)) = style.max_width {
            sizes.max = sizes.max.min(content(max_width)).max(sizes.min);
        }
        if let LengthPercentage::Px(min_width) = style.min_width {
            sizes.min = sizes.min.max(content(min_width));
            sizes.max = sizes.max.max(sizes.min);
        }
        let margins = [style.margin[1], style.margin[3]]
            .into_iter()
            .filter_map(|margin| resolve_auto(margin, 0.0))
            .map(|margin| margin.max(0.0))
            .sum::<f32>();
        let extra = padding + columns_for(margins);
        Sizes {
            min: sizes.min + extra,
            max: sizes.max + extra,
        }
    }

    /// The narrowest and widest table `id`'s content can be: its columns
    /// and the gaps between them, and its captions.
    fn table_sizes(&mut self, id: BoxId) -> Sizes {
        let grid = Grid::new(self.tree, id);
        let (min, max) = self.column_sizes(&grid);
        let gaps = grid.lines(self.tree, id).across();
        let mut sizes = Sizes {
            min: min.iter().sum::<usize>() + gaps,
            max: max.iter().sum::<usize>() + gaps,
        };
        // Browsers let only a caption's narrowest width widen the table.
        // We use its widest too: images are not drawn yet, so a figure
        // laid out as a table (as on Wikipedia) would otherwise squeeze
        // its caption into a narrow column.
        for &caption in &grid.captions {
            let mut caption_sizes = self.outer_sizes(caption);
            // Its own border lines, if it has any.
            let style = &self.tree.get(caption).style;
            let lines = usize::from(style.has_border(1)) + usize::from(style.has_border(3));
            caption_sizes.min += lines * GAP;
            caption_sizes.max += lines * GAP;
            sizes.min = sizes.min.max(caption_sizes.min);
            sizes.max = sizes.max.max(caption_sizes.max);
        }
        sizes.max = sizes.max.max(sizes.min);
        sizes
    }

    /// The narrowest and widest each column of `grid` can be.
    fn column_sizes(&mut self, grid: &Grid) -> (Vec<usize>, Vec<usize>) {
        let mut min = vec![0; grid.columns];
        let mut max = vec![0; grid.columns];
        let mut spanning = Vec::new();
        for cell in &grid.cells {
            let sizes = self.outer_sizes(cell.id);
            if cell.columns == 1 {
                min[cell.column] = min[cell.column].max(sizes.min);
                max[cell.column] = max[cell.column].max(sizes.max);
            } else {
                spanning.push((cell, sizes));
            }
        }
        // Cells that span columns widen them if they need more room than
        // the columns give, narrowest spans first.
        spanning.sort_by_key(|(cell, _)| cell.columns);
        for (cell, sizes) in spanning {
            let span = cell.column..cell.column + cell.columns;
            widen(&mut min[span.clone()], sizes.min);
            widen(&mut max[span], sizes.max);
        }
        for (max, min) in max.iter_mut().zip(&min) {
            *max = (*max).max(*min);
        }
        (min, max)
    }

    /// Lays out the captions and cells of table `id`, whose content box
    /// starts at `x` and `y` and is `width` pixels wide, and returns the
    /// height they take.
    pub(super) fn table(
        &mut self,
        id: BoxId,
        x: f32,
        width: f32,
        y: f32,
        text: TextStyle,
        link: Option<usize>,
    ) -> f32 {
        let tree = self.tree;
        let grid = Grid::new(tree, id);
        // Its lines are drawn in whole rows, and its text is rounded to the
        // nearest row: from a whole row, they line up wherever the table
        // is.
        let start = y;
        let y = (y / LINE_HEIGHT).round() * LINE_HEIGHT;
        let mut cursor = y;
        let (top_captions, bottom_captions): (Vec<BoxId>, Vec<BoxId>) = grid
            .captions
            .iter()
            .partition(|&&caption| tree.get(caption).style.caption_side == CaptionSide::Top);
        let lines = grid.lines(tree, id);
        let (min, max) = self.column_sizes(&grid);
        let room = columns_in(width).saturating_sub(lines.across());
        // A column with a percentage width (from its cells, as with
        // `<td width="30%">`) wants that share of the room, if its content
        // fits in it, rather than its content's width.
        let mut max = max;
        let percents = column_percents(tree, &grid);
        for (column, percent) in percents.iter().enumerate() {
            if let Some(percent) = percent {
                let share = cell_count((room as f32 * percent / 100.0).round());
                max[column] = share.max(min[column]);
            }
        }
        let fixed: Vec<bool> = percents.iter().map(Option::is_some).collect();
        let widths = distribute(&min, &max, &fixed, room);
        // Where each column starts, in columns from `x`, and where each
        // vertical line (or the gap between columns) is: `before[c]` is
        // just before column `c`, and the last just after the last column.
        let mut starts = Vec::with_capacity(grid.columns);
        let mut before = Vec::with_capacity(grid.columns + 1);
        let mut at = 0;
        for (column, column_width) in widths.iter().enumerate() {
            before.push(at);
            if column > 0 || lines.vertical[0] {
                at += GAP;
            }
            starts.push(at);
            at += column_width;
        }
        before.push(at);
        if lines.vertical[grid.columns] && grid.columns > 0 {
            at += GAP;
        }
        let px = |column: usize| x + column as f32 * CELL_WIDTH;

        // Captions are as wide as the columns and lines.
        let caption_width = if grid.columns > 0 {
            at as f32 * CELL_WIDTH
        } else {
            width
        };
        for caption in top_captions {
            cursor += self.caption(caption, x, caption_width, cursor, text, link);
        }
        let span_width = |cell: &Cell| {
            let last = cell.column + cell.columns - 1;
            (starts[last] + widths[last] - starts[cell.column]) as f32 * CELL_WIDTH
        };

        // The text style of each row's cells.
        let row_text = |row: &Row| {
            let group = row
                .group
                .map_or(text, |group| text_style(&tree.get(group).style, &text));
            row.id
                .map_or(group, |row| text_style(&tree.get(row).style, &group))
        };

        // Lay the rows out from top to bottom. A row is as tall as its
        // tallest cell; a cell spanning rows makes its last row taller if
        // the rows are not tall enough for it. A line between rows, where
        // there is one, takes a line of its own.
        let outer_min_columns = std::mem::replace(&mut self.min_columns, 1);
        let mut tops = Vec::with_capacity(grid.rows.len());
        let mut bottoms = Vec::with_capacity(grid.rows.len());
        // Where each horizontal line is: above each row, and below the last.
        let mut line_ys = vec![None; grid.rows.len() + 1];
        // The cells spanning more than one row, and their heights, by the
        // row they end in.
        let mut spans_ending: Vec<Vec<(usize, f32)>> = vec![Vec::new(); grid.rows.len()];
        // For each cell, the text and border lines it made, and its height,
        // to move it down within its row once the row's height is known.
        let mut made = Vec::with_capacity(grid.cells.len());
        let mut next = 0;
        for (index, row) in grid.rows.iter().enumerate() {
            if lines.horizontal[index] {
                line_ys[index] = Some(cursor);
                cursor += LINE_HEIGHT;
            }
            tops.push(cursor);
            let cell_text = row_text(row);
            let mut height: f32 = 0.0;
            while let Some(cell) = grid.cells.get(next)
                && cell.row == index
            {
                let (lines_before, borders_before) = (self.lines.len(), self.borders.len());
                let cell_height = self.cell(
                    cell.id,
                    px(starts[cell.column]),
                    span_width(cell),
                    cursor,
                    cell_text,
                    link,
                );
                made.push((
                    lines_before..self.lines.len(),
                    borders_before..self.borders.len(),
                    cell_height,
                ));
                if cell.rows == 1 {
                    height = height.max(cell_height);
                } else {
                    spans_ending[index + cell.rows - 1].push((cell.row, cell_height));
                }
                next += 1;
            }
            for &(first_row, cell_height) in &spans_ending[index] {
                height = height.max(tops[first_row] + cell_height - cursor);
            }
            // A whole number of lines, so lines between rows stay in step
            // with the text. (Cells with margins inside can be any height.)
            cursor += (height / LINE_HEIGHT - 0.001).ceil().max(0.0) * LINE_HEIGHT;
            bottoms.push(cursor);
        }
        if lines.horizontal[grid.rows.len()] && !grid.rows.is_empty() {
            line_ys[grid.rows.len()] = Some(cursor);
            cursor += LINE_HEIGHT;
        }
        self.min_columns = outer_min_columns;
        for caption in bottom_captions {
            cursor += self.caption(caption, x, caption_width, cursor, text, link);
        }

        // Where the rows, row groups and cells are.
        let mut groups: Vec<(BoxId, f32, f32)> = Vec::new();
        for (index, row) in grid.rows.iter().enumerate() {
            let (top, bottom) = (tops[index], bottoms[index]);
            if let Some(row) = row.id {
                self.rects[row.index()] = Some(Rect {
                    x,
                    y: top,
                    width,
                    height: bottom - top,
                });
            }
            match (row.group, groups.last_mut()) {
                (Some(group), Some(last)) if last.0 == group => last.2 = bottom,
                (Some(group), _) => groups.push((group, top, bottom)),
                (None, _) => {}
            }
        }
        for (group, top, bottom) in groups {
            self.rects[group.index()] = Some(Rect {
                x,
                y: top,
                width,
                height: bottom - top,
            });
        }
        // `vertical-align`: content goes down by half the room left in its
        // rows (`middle`) or all of it (`bottom`), in whole lines.
        // See https://www.w3.org/TR/CSS2/tables.html#height-layout
        for (cell, (lines_made, borders_made, cell_height)) in grid.cells.iter().zip(made) {
            let room = bottoms[cell.row + cell.rows - 1] - tops[cell.row] - cell_height;
            let down = match tree.get(cell.id).style.vertical_align {
                VerticalAlign::Baseline | VerticalAlign::Top => 0.0,
                VerticalAlign::Middle => (room / 2.0 / LINE_HEIGHT).floor() * LINE_HEIGHT,
                VerticalAlign::Bottom => (room / LINE_HEIGHT).floor() * LINE_HEIGHT,
            };
            if down > 0.0 {
                self.move_down(cell.id, lines_made, borders_made, down);
            }
        }
        for cell in &grid.cells {
            let top = tops[cell.row];
            self.rects[cell.id.index()] = Some(Rect {
                x: px(starts[cell.column]),
                y: top,
                width: span_width(cell),
                height: bottoms[cell.row + cell.rows - 1] - top,
            });
        }

        // The lines: each side of each cell with a border, from corner to
        // corner, and the table's own border around them all. Where there
        // is no line to meet, a line ends at the cell's edge; between
        // columns, it goes on across the gap.
        if !grid.rows.is_empty() && grid.columns > 0 {
            let last_column = grid.columns;
            let last_row = grid.rows.len();
            // The first column a horizontal line between boundaries `left`
            // and `right` covers, and the column just past its last (the
            // same if it covers none, as over a column 0 wide).
            let across = |left: usize, right: usize| {
                let first = if left > 0 || lines.vertical[0] {
                    before[left]
                } else {
                    starts[0]
                };
                let end = if right < last_column || lines.vertical[last_column] {
                    before[right] + 1
                } else {
                    before[right]
                };
                (first, end)
            };
            // The top and bottom of a vertical line between row boundaries
            // `top` and `bottom`. If the rows are empty and there is no
            // line below, it is only the cell where it meets the line
            // above, if there is one.
            let down = |top: usize, bottom: usize| {
                let first = line_ys[top].unwrap_or(tops[top]);
                let empty = bottoms[bottom - 1] - tops[top] < LINE_HEIGHT;
                match line_ys[bottom] {
                    Some(last) => Some((first, last)),
                    None if empty => line_ys[top].map(|first| (first, first)),
                    None => Some((first, bottoms[bottom - 1] - LINE_HEIGHT)),
                }
            };
            let add = |borders: &mut Vec<BorderLine>, style: &ComputedStyle, edges: [usize; 4]| {
                let [top, right, bottom, left] = edges;
                for side in (0..4).filter(|&side| style.has_border(side)) {
                    let color = style.border_color(side);
                    let line = if side % 2 == 0 {
                        let row = if side == 0 { top } else { bottom };
                        let (first, end) = across(left, right);
                        line_ys[row].map(|y| BorderLine {
                            x: px(first),
                            y,
                            length: end.saturating_sub(first) as f32 * CELL_WIDTH,
                            vertical: false,
                            color,
                            owner: id,
                        })
                    } else {
                        let column = if side == 3 { left } else { right };
                        down(top, bottom).map(|(first, last)| BorderLine {
                            x: px(before[column]),
                            y: first,
                            length: last - first + LINE_HEIGHT,
                            vertical: true,
                            color,
                            owner: id,
                        })
                    };
                    borders.extend(line);
                }
            };
            let mut borders = std::mem::take(&mut self.borders);
            add(
                &mut borders,
                &tree.get(id).style,
                [0, last_column, last_row, 0],
            );
            for cell in &grid.cells {
                let edges = [
                    cell.row,
                    cell.column + cell.columns,
                    cell.row + cell.rows,
                    cell.column,
                ];
                add(&mut borders, &tree.get(cell.id).style, edges);
            }
            self.borders = borders;
        }
        cursor - start
    }

    /// Moves what is inside box `id` down by `down` pixels: the boxes in
    /// it, and the text and border lines it made, which are these ranges
    /// of [`Flow::lines`] and [`Flow::borders`].
    fn move_down(&mut self, id: BoxId, lines: Range<usize>, borders: Range<usize>, down: f32) {
        for line in &mut self.lines[lines] {
            line.rect.y += down;
        }
        for border in &mut self.borders[borders] {
            border.y += down;
        }
        let mut stack = self.tree.get(id).children.clone();
        while let Some(inside) = stack.pop() {
            if let Some(rect) = &mut self.rects[inside.index()] {
                rect.y += down;
            }
            stack.extend(self.tree.get(inside).children.iter().copied());
        }
    }

    /// Lays out table caption `id` at `x` and `y`, `width` pixels wide,
    /// inside its border lines if it has any, and returns the height it
    /// takes. (Wikipedia's figures are tables whose caption's border
    /// carries on the table's.)
    fn caption(
        &mut self,
        id: BoxId,
        x: f32,
        width: f32,
        y: f32,
        text: TextStyle,
        link: Option<usize>,
    ) -> f32 {
        let style = &self.tree.get(id).style;
        let [top, right, bottom, left] = [0, 1, 2, 3].map(|side| style.has_border(side));
        let line = |drawn: bool, size: f32| if drawn { size } else { 0.0 };
        let inner_x = x + line(left, CELL_WIDTH);
        let inner_width = (width - line(left, CELL_WIDTH) - line(right, CELL_WIDTH)).max(0.0);
        let content_y = y + line(top, LINE_HEIGHT);
        let content_height = self.block(id, inner_x, inner_width, content_y, text, link);
        let height = line(top, LINE_HEIGHT) + content_height + line(bottom, LINE_HEIGHT);
        if height == 0.0 {
            return 0.0;
        }
        let across = |y: f32, side: usize| BorderLine {
            x,
            y,
            length: width,
            vertical: false,
            color: style.border_color(side),
            owner: id,
        };
        let down = |x: f32, side: usize| BorderLine {
            x,
            y,
            length: height,
            vertical: true,
            color: style.border_color(side),
            owner: id,
        };
        if top {
            self.borders.push(across(y, 0));
        }
        if right {
            self.borders.push(down(x + width - CELL_WIDTH, 1));
        }
        if bottom {
            self.borders.push(across(y + height - LINE_HEIGHT, 2));
        }
        if left {
            self.borders.push(down(x, 3));
        }
        height
    }

    /// Lays out the content of table cell `id`, at `x` and `y`, `width`
    /// pixels wide, and returns the height it takes, with its padding.
    fn cell(
        &mut self,
        id: BoxId,
        x: f32,
        width: f32,
        y: f32,
        parent_text: TextStyle,
        parent_link: Option<usize>,
    ) -> f32 {
        let tree = self.tree;
        let layout_box = tree.get(id);
        let style = &layout_box.style;
        let link = layout_box.link.or(parent_link);
        let [top, right, bottom, left] = style
            .padding
            .map(|padding| resolve(padding, width).max(0.0));
        // Padding above and below is rounded to whole lines, so that the
        // text of cells in a row starts on the same line even if their
        // padding differs by less than a line.
        let [top, bottom] =
            [top, bottom].map(|padding| (padding / LINE_HEIGHT).round() * LINE_HEIGHT);
        let content_width = (width - left - right).max(0.0);
        let text = text_style(style, &parent_text);
        let has_blocks = layout_box
            .children
            .iter()
            .any(|&child| tree.get(child).kind.is_block_level());
        let (first_line, first_border) = (self.lines.len(), self.borders.len());
        // A cell holds the floats in it.
        let outer = self.start_context();
        let content_height = if has_blocks {
            self.block_children(id, x + left, content_width, y + top, text, link)
        } else {
            self.inline_content(id, x + left, content_width, y + top, text, link)
        };
        let content_height = self.end_context(outer, y + top, content_height);
        // Its text goes on whole rows from its top, as the table's lines
        // do, so they line up: halfway (as below a paragraph's margin) goes
        // up.
        if let Some(line) = self.lines.get(first_line) {
            let below = line.rect.y - (y + top);
            let off = below - (below / LINE_HEIGHT).floor() * LINE_HEIGHT;
            let shift = if off <= LINE_HEIGHT / 2.0 {
                -off
            } else {
                LINE_HEIGHT - off
            };
            if shift != 0.0 {
                let (lines, borders) = (self.lines.len(), self.borders.len());
                self.move_down(id, first_line..lines, first_border..borders, shift);
            }
        }
        let height = top + content_height + bottom;
        self.rects[id.index()] = Some(Rect {
            x,
            y,
            width,
            height,
        });
        height
    }
}

/// The narrowest and widest the inline content (text) of box `id` can be,
/// and the floats in it, which are not counted.
fn inline_sizes(tree: &BoxTree, id: BoxId) -> (Sizes, Vec<BoxId>) {
    let layout_box = tree.get(id);
    let mut collector = InlineCollector::new(TextStyle::default());
    for &child in &layout_box.children {
        collector.add_box(tree, child, TextStyle::default(), None);
    }
    let text = collector.text;
    let max = text
        .split('\n')
        .map(|line| display_width(&expand_tabs(line)))
        .max()
        .unwrap_or(0);
    let min = if super::wraps(layout_box.style.white_space) {
        min_content_width(&text)
    } else {
        max
    };
    let floats = collector.floats.iter().map(|float| float.id).collect();
    (Sizes { min, max }, floats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_rounds_fairly() {
        assert_eq!(share(10, &[1, 1, 1]), [4, 3, 3]);
        assert_eq!(share(5, &[3, 1]), [4, 1]);
        assert_eq!(share(3, &[0, 0]), [0, 0]);
    }

    #[test]
    fn columns_get_what_they_want_when_it_fits() {
        assert_eq!(
            distribute(&[3, 4], &[10, 20], &[false, false], 30),
            [10, 20]
        );
        // More room: wider columns get more of it.
        assert_eq!(
            distribute(&[3, 4], &[10, 20], &[false, false], 33),
            [11, 22]
        );
    }

    #[test]
    fn columns_share_what_room_there_is() {
        // Each gets its narrowest, plus room in proportion to what more it
        // could use (7 and 16 here).
        assert_eq!(distribute(&[3, 4], &[10, 20], &[false, false], 14), [5, 9]);
        // Too little room: the widest are cut down to fit.
        assert_eq!(distribute(&[3, 4], &[10, 20], &[false, false], 5), [2, 3]);
        assert_eq!(distribute(&[2, 30], &[2, 40], &[false, false], 20), [2, 18]);
        // Never below 1 a column, even if that overflows.
        assert_eq!(
            distribute(&[5, 5, 5], &[5, 5, 5], &[false; 3], 2),
            [1, 1, 1]
        );
    }

    #[test]
    fn spare_room_skips_columns_with_percentage_widths() {
        assert_eq!(distribute(&[1, 1], &[20, 1], &[true, false], 79), [20, 59]);
        // Unless they all have one.
        assert_eq!(distribute(&[1, 1], &[20, 20], &[true, true], 80), [40, 40]);
    }

    #[test]
    fn spanning_cells_widen_their_columns_evenly() {
        let mut columns = [2, 2];
        widen(&mut columns, 10);
        assert_eq!(columns, [5, 4]);
        let mut columns = [5, 5];
        widen(&mut columns, 8);
        assert_eq!(columns, [5, 5]);
    }
}
