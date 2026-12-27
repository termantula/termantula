//! Normal flow layout: gives the boxes of a [`BoxTree`] positions and sizes
//! in CSS pixels.
//!
//! Block-level boxes stack from top to bottom, each as wide as its
//! container allows (CSS 2.1 section 10.3.3), with vertical margins that
//! collapse together (section 8.3.1). The inline content of a block, its
//! text and inline boxes, is broken into lines (section 9.4.2).
//!
//! A terminal has one size of text, so every line is [`LINE_HEIGHT`] pixels
//! high and every character [`CELL_WIDTH`] pixels wide (two for wide
//! characters). Positions are kept in pixels here; whoever draws the page
//! snaps them to cells.

use std::collections::HashMap;
use std::fmt::Write;
use std::iter::Peekable;
use std::ops::Range;
use std::vec::IntoIter;

use dom::Document;
use style::{
    BoxSizing, ComputedStyle, Display, LengthPercentage, LengthPercentageAuto, Rgba, Styles,
    TextAlign, WhiteSpace,
};

use crate::boxes::{
    BoxId, BoxKind, BoxTree, build_box_tree, build_box_tree_with_images, is_block_level,
};
use crate::images::Images;
use crate::text_style::TextStyle;
use crate::wrap::{LineRoom, display_width, wrap_ranges_with};

/// The width of a character cell, in CSS pixels.
pub const CELL_WIDTH: f32 = 8.0;
/// The height of a line of text (a row of cells), in CSS pixels.
pub const LINE_HEIGHT: f32 = 16.0;
/// Text is never wrapped narrower than this many columns, however narrow
/// its box, so that deeply nested text stays readable. (Table cells are
/// exempt: table layout has already made them wide enough.)
const MIN_TEXT_COLUMNS: usize = 10;

/// How much less than a whole column a width may be and still count as
/// it. Widths found by adding and sharing out fractions of a pixel come
/// out a hair off (55.99999 for 56), which shouldn't cost a column.
const COLUMN_SLACK: f32 = 0.001;

/// The most cells a length can take up: far more than any screen is wide,
/// and few enough that adding up many of them can't overflow.
const MAX_CELLS: usize = 100_000;

/// `cells`, a number of cells worked out from a page's lengths, as a
/// count: 0 if it is negative or not a number, and at most [`MAX_CELLS`].
pub(crate) fn cell_count(cells: f32) -> usize {
    // `as` would turn a huge float into `usize::MAX`, which overflows as
    // soon as anything is added to it.
    cells.clamp(0.0, MAX_CELLS as f32) as usize
}

/// The number of whole columns that fit in `px` pixels.
fn columns_in(px: f32) -> usize {
    cell_count((px / CELL_WIDTH + COLUMN_SLACK).floor())
}

/// The number of whole columns `px` pixels need.
fn columns_for(px: f32) -> usize {
    cell_count((px / CELL_WIDTH - COLUMN_SLACK).ceil())
}

mod flex;
mod float;
mod grid;
mod position;
mod table;

use float::{FloatArea, Room};
use position::{Pending, Placed, Starts};

/// A straight line of a table's border, a cell thick. It runs along a row
/// of cells (if horizontal) or a column (if vertical), from the cell at
/// `x` and `y`. Where lines meet, they join.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderLine {
    /// The left edge of its first cell.
    pub x: f32,
    /// The top edge of its first cell.
    pub y: f32,
    /// How far it goes, to the far edge of its last cell: a whole number
    /// of cells.
    pub length: f32,
    /// Whether it runs down rather than across.
    pub vertical: bool,
    /// Its colour, or `None` for the default text colour.
    pub color: Option<Rgba>,
    /// The box whose border it is: a table, or its caption.
    pub owner: BoxId,
}

/// A rectangle, in CSS pixels from the top left of the page.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    /// The left edge.
    pub x: f32,
    /// The top edge.
    pub y: f32,
    /// The width.
    pub width: f32,
    /// The height.
    pub height: f32,
}

/// A laid-out page: its box tree, where each box is, and its lines of text.
#[derive(Debug, Clone)]
pub struct PageLayout {
    /// The boxes.
    pub tree: BoxTree,
    /// Where each box is, indexed by [`BoxId::index`]. For a block-level
    /// box, its border box. For an inline box, where its content starts:
    /// a zero-width rectangle on its first line. `None` for text, and for
    /// boxes with nothing in them to place.
    rects: Vec<Option<Rect>>,
    /// Every line of text, from top to bottom.
    pub lines: Vec<LineBox>,
    /// The lines of tables' borders.
    pub borders: Vec<BorderLine>,
    /// The width the page was laid out at.
    pub width: f32,
    /// The height of the whole page.
    pub height: f32,
}

/// One line of text.
#[derive(Debug, Clone, PartialEq)]
pub struct LineBox {
    /// The block box whose inline content it is part of.
    pub container: BoxId,
    /// Where it is. Its width is the container's content width.
    pub rect: Rect,
    /// Its text, in stretches of one style, from left to right.
    pub runs: Vec<TextRun>,
}

/// A stretch of text on a line, all in one style.
#[derive(Debug, Clone, PartialEq)]
pub struct TextRun {
    /// The left edge, in CSS pixels. A list marker with no room before
    /// its item can start left of the page (below 0).
    pub x: f32,
    /// The text, with tabs expanded and non-breaking spaces as spaces.
    pub text: String,
    /// How it looks.
    pub style: TextStyle,
    /// The link it is part of, as an index in [`BoxTree::links`].
    pub link: Option<usize>,
}

impl PageLayout {
    /// Where box `id` is, if it was placed: see [`PageLayout`].
    pub fn rect(&self, id: BoxId) -> Option<Rect> {
        self.rects.get(id.index()).copied().flatten()
    }

    /// The layout as indented text, for debugging and tests, as printed by
    /// `termantula --dump-layout`: each block-level box with its position
    /// and size, and the lines of text inside it.
    pub fn dump(&self, document: &Document) -> String {
        let mut out = String::new();
        let Some(root) = self.tree.root() else {
            return out;
        };
        let mut lines_by_container: Vec<Vec<&LineBox>> = vec![Vec::new(); self.tree.len()];
        for line in &self.lines {
            if let Some(lines) = lines_by_container.get_mut(line.container.index()) {
                lines.push(line);
            }
        }
        let mut stack = vec![(root, 0)];
        while let Some((id, depth)) = stack.pop() {
            let layout_box = self.tree.get(id);
            if !layout_box.kind.is_block_level() && layout_box.kind != BoxKind::Float {
                // Floats can be inside inline boxes.
                for &child in layout_box.children.iter().rev() {
                    stack.push((child, depth));
                }
                continue;
            }
            let indent = "  ".repeat(depth);
            let name = self.tree.describe(layout_box, document);
            match self.rect(id) {
                Some(rect) => {
                    let _ = writeln!(
                        out,
                        "{indent}{name} at {},{} size {}x{}",
                        number(rect.x),
                        number(rect.y),
                        number(rect.width),
                        number(rect.height)
                    );
                }
                None => {
                    let _ = writeln!(out, "{indent}{name}");
                }
            }
            for line in &lines_by_container[id.index()] {
                let _ = writeln!(
                    out,
                    "{indent}  line at y {}: {:?}",
                    number(line.rect.y),
                    line_text(line)
                );
            }
            // Positioned boxes after the children.
            for &(_, positioned) in layout_box.positioned.iter().rev() {
                stack.push((positioned, depth + 1));
            }
            for &child in layout_box.children.iter().rev() {
                stack.push((child, depth + 1));
            }
        }
        out
    }
}

/// A number of pixels, without a fraction if it is whole.
fn number(value: f32) -> String {
    if value.fract() == 0.0 {
        format!("{value}")
    } else {
        format!("{value:.2}")
    }
}

/// A line's text, from the left edge of the page, with spaces before and
/// between its runs.
fn line_text(line: &LineBox) -> String {
    let mut text = String::new();
    let mut column = 0;
    for run in &line.runs {
        let run_column = cell_count((run.x / CELL_WIDTH).round());
        while column < run_column {
            text.push(' ');
            column += 1;
        }
        text.push_str(&run.text);
        column += display_width(&run.text);
    }
    text
}

/// Builds the box tree for `document` and lays it out at `width` CSS
/// pixels, with images shown as their `alt` text.
pub fn layout_page(document: &Document, styles: &Styles, width: f32) -> PageLayout {
    let tree = build_box_tree(document, styles);
    layout(tree, width)
}

/// As [`layout_page`], with images as `images` says.
pub fn layout_page_with_images(
    document: &Document,
    styles: &Styles,
    width: f32,
    images: &Images,
) -> PageLayout {
    let tree = build_box_tree_with_images(document, styles, images);
    layout(tree, width)
}

/// Lays out `tree` at `width` CSS pixels.
pub fn layout(tree: BoxTree, width: f32) -> PageLayout {
    let mut flow = Flow {
        tree: &tree,
        rects: vec![None; tree.len()],
        lines: Vec::new(),
        markers: Vec::new(),
        borders: Vec::new(),
        sizes: vec![None; tree.len()],
        min_columns: MIN_TEXT_COLUMNS,
        independent: vec![false; tree.len()],
        heights: HashMap::new(),
        flex_depth: 0,
        absolute: Vec::new(),
        page_width: width,
        floats: Vec::new(),
    };
    let height = match tree.root() {
        Some(root) => {
            let top = flow.collapsed_top(root, width).value();
            let height = flow.block(root, 0.0, width, top, TextStyle::default(), None);
            let height = top + height + flow.collapsed_bottom(root, width).value();
            // Positioned boxes can hang below the rest.
            flow.lines
                .iter()
                .map(|line| line.rect.y + line.rect.height)
                .fold(height, f32::max)
        }
        None => 0.0,
    };
    let Flow {
        rects,
        lines,
        borders,
        ..
    } = flow;
    PageLayout {
        tree,
        rects,
        lines,
        borders,
        width,
        height,
    }
}

/// A vertical gap (a margin or padding) of `px` pixels, rounded to whole
/// lines: half a line or more makes a line. Text is drawn in rows, so a
/// gap of part of a line would show as a blank line or as none, depending
/// on where on the page it falls; rounded, the same CSS makes the same gap
/// everywhere. (Browsers keep the pixels.)
fn snap_gap(px: f32) -> f32 {
    (px / LINE_HEIGHT).round() * LINE_HEIGHT
}

/// A box's top and bottom padding, `top` and `bottom` pixels, in whole
/// lines (see [`snap_gap`]) that add up to their sum rounded, so half a line
/// above and below the text makes one line, not two. A half line goes to
/// the side with more padding, or below the text if they are equal.
fn snap_padding(top: f32, bottom: f32) -> (f32, f32) {
    let total = snap_gap(top + bottom);
    let snapped_top = if top > bottom {
        snap_gap(top)
    } else {
        snap_offset(top)
    }
    .clamp(0.0, total);
    (snapped_top, total - snapped_top)
}

/// An offset of `px` pixels down, in whole lines, with half a line
/// rounded down: an item centred beside one a line taller shares its first
/// row, rather than going to its second.
fn snap_offset(px: f32) -> f32 {
    (px / LINE_HEIGHT - 0.5).ceil() * LINE_HEIGHT
}

/// Collapsing margins: the largest positive margin and the most negative
/// one of a set of adjoining margins. Together they make one margin.
/// See <https://www.w3.org/TR/CSS2/box.html#collapsing-margins>
#[derive(Debug, Clone, Copy, Default)]
struct Strut {
    positive: f32,
    negative: f32,
}

impl Strut {
    fn of(margin: f32) -> Strut {
        Strut::default().with(margin)
    }

    /// The set with one more margin in it.
    fn with(self, margin: f32) -> Strut {
        Strut {
            positive: self.positive.max(margin),
            negative: self.negative.min(margin),
        }
    }

    /// The set with another set's margins in it.
    fn join(self, other: Strut) -> Strut {
        self.with(other.positive).with(other.negative)
    }

    /// The size of the collapsed margin, in whole lines (see
    /// [`snap_gap`]).
    fn value(self) -> f32 {
        snap_gap(self.positive + self.negative)
    }
}

/// A list marker waiting for its item's first line: the text, and the left
/// edge of the item's content (the marker goes just before it).
struct Marker {
    text: String,
    content_x: f32,
    style: TextStyle,
}

/// The state of laying out one tree. The `'a` is the lifetime of the
/// borrowed tree.
struct Flow<'a> {
    tree: &'a BoxTree,
    rects: Vec<Option<Rect>>,
    lines: Vec<LineBox>,
    /// List markers for the next line, outermost first.
    markers: Vec<Marker>,
    /// The lines of tables' borders.
    borders: Vec<BorderLine>,
    /// The narrowest and widest each box's content can be, worked out
    /// when first needed. See [`Flow::content_sizes`].
    sizes: Vec<Option<table::Sizes>>,
    /// Text is not wrapped narrower than this many columns.
    min_columns: usize,
    /// Which boxes lay out their content on their own, so their children's
    /// margins don't collapse with theirs: flex items. (Indexed by
    /// [`BoxId::index`].)
    independent: Vec<bool>,
    /// The heights of boxes' content at a given width, as measured for
    /// flex layout: see [`Flow::content_height`]. Keyed by the box's index
    /// and the width's bits (an `f32` can't be a key itself).
    heights: HashMap<(usize, u32), f32>,
    /// How many flex containers deep we are.
    flex_depth: usize,
    /// The width of the page.
    page_width: f32,
    /// Absolutely positioned boxes waiting for their containing block to
    /// be laid out: see [`Flow::positioned`].
    absolute: Vec<Pending>,
    /// The floats placed so far in the block formatting context being laid
    /// out, which the lines after them wrap around.
    floats: Vec<FloatArea>,
}

/// The used size of a length or percentage, given the containing block's
/// width.
fn resolve(value: LengthPercentage, containing: f32) -> f32 {
    value.resolve(containing)
}

/// As [`resolve`], or `None` for `auto`.
fn resolve_auto(value: LengthPercentageAuto, containing: f32) -> Option<f32> {
    value.resolve(containing)
}

/// The widths across a block box, from CSS 2.1 section 10.3.3.
struct Widths {
    margin_left: f32,
    padding_left: f32,
    content: f32,
}

/// Works out a block box's horizontal margins and content width in a
/// container `containing` pixels wide.
/// See <https://www.w3.org/TR/CSS2/visudet.html#blockwidth>
fn block_widths(style: &ComputedStyle, containing: f32) -> Widths {
    let [_, margin_right, _, margin_left] = style.margin;
    let mut margin_left = resolve_auto(margin_left, containing);
    let margin_right = resolve_auto(margin_right, containing);
    let padding_left = resolve(style.padding[3], containing).max(0.0);
    let padding_right = resolve(style.padding[1], containing).max(0.0);
    // With `box-sizing: border-box`, the widths include the padding (and
    // the border, which we don't draw yet), so take it off to get the
    // content width. It can't go below 0.
    let content_width = |width: f32| match style.box_sizing {
        BoxSizing::ContentBox => width,
        BoxSizing::BorderBox => (width - padding_left - padding_right).max(0.0),
    };
    let mut width = resolve_auto(style.width, containing).map(content_width);

    // `max-width` and then `min-width` limit the width, whether it was set
    // or worked out; `min-width` wins if they disagree. A limited width
    // is then used as if it had been set.
    // See https://www.w3.org/TR/CSS2/visudet.html#min-max-widths
    let auto_width = containing
        - margin_left.unwrap_or(0.0)
        - margin_right.unwrap_or(0.0)
        - padding_left
        - padding_right;
    if let Some(max) = style
        .max_width
        .map(|max| content_width(resolve(max, containing)))
        && width.unwrap_or(auto_width) > max
    {
        width = Some(max);
    }
    // (The default minimum, 0, changes nothing, even where padding leaves
    // a negative width to fill.)
    let min = content_width(resolve(style.min_width, containing));
    if min > 0.0 && width.unwrap_or(auto_width) < min {
        width = Some(min);
    }

    let content = match width {
        // The width fills what the margins and padding leave.
        None => {
            containing
                - margin_left.unwrap_or(0.0)
                - margin_right.unwrap_or(0.0)
                - padding_left
                - padding_right
        }
        Some(width) => {
            // The margins take up what is left: both `auto` centres the
            // box. If neither is `auto`, the right margin gives way.
            let rest = containing - width - padding_left - padding_right;
            match (margin_left, margin_right) {
                (None, None) => margin_left = Some((rest / 2.0).max(0.0)),
                (None, Some(right)) => margin_left = Some(rest - right),
                (Some(_), _) => {}
            }
            width
        }
    };
    Widths {
        margin_left: margin_left.unwrap_or(0.0),
        padding_left,
        content: content.max(0.0),
    }
}

impl Flow<'_> {
    /// Lays out block-level box `id`, whose container's content box starts
    /// at `x` and is `containing` pixels wide, with its border box's top at
    /// `y`. Its text is inside text in `parent_text`, and in link
    /// `parent_link` if that is set. Returns its border box's height.
    fn block(
        &mut self,
        id: BoxId,
        x: f32,
        containing: f32,
        y: f32,
        parent_text: TextStyle,
        parent_link: Option<usize>,
    ) -> f32 {
        if self.is_table(id) {
            return self.table_block(id, x, containing, y, parent_text, parent_link);
        }
        let tree = self.tree;
        self.block_styled(
            id,
            &tree.get(id).style,
            x,
            containing,
            y,
            parent_text,
            parent_link,
        )
    }

    /// As [`Flow::block`], for a table: it is as wide as its columns need,
    /// if it can be. (A function of its own, as it copies the style, which
    /// is big: `block` is called for every level of nesting, and a copy
    /// there would take room on the stack at each level.)
    fn table_block(
        &mut self,
        id: BoxId,
        x: f32,
        containing: f32,
        y: f32,
        parent_text: TextStyle,
        parent_link: Option<usize>,
    ) -> f32 {
        let style = self.table_style(id, self.tree.get(id).style.clone(), containing);
        self.block_styled(id, &style, x, containing, y, parent_text, parent_link)
    }

    /// As [`Flow::block`], but with `style` in place of the box's own,
    /// for its margins, padding and width.
    #[allow(clippy::too_many_arguments)]
    fn block_styled(
        &mut self,
        id: BoxId,
        style: &ComputedStyle,
        x: f32,
        containing: f32,
        y: f32,
        parent_text: TextStyle,
        parent_link: Option<usize>,
    ) -> f32 {
        let layout_box = self.tree.get(id);
        // A link that is a block (or holds blocks) covers all the text in it.
        let link = layout_box.link.or(parent_link);
        let widths = block_widths(style, containing);
        let border_x = x + widths.margin_left;
        let content_x = border_x + widths.padding_left;
        let (padding_top, padding_bottom) = snap_padding(
            resolve(style.padding[0], containing).max(0.0),
            resolve(style.padding[2], containing).max(0.0),
        );
        let padding_right = resolve(style.padding[1], containing).max(0.0);
        let content_y = y + padding_top;
        let text = text_style(style, &parent_text);
        let starts = Starts {
            lines: self.lines.len(),
            borders: self.borders.len(),
            absolute: self.absolute.len(),
        };

        let markers_before = self.markers.len();
        if let Some(marker) = &layout_box.marker {
            let marker_style = TextStyle {
                underline: false,
                line_through: false,
                background: None,
                ..text
            };
            self.markers.push(Marker {
                text: marker.clone(),
                content_x,
                style: marker_style,
            });
        }

        // A box that lays out its content on its own holds its floats.
        let outer_floats = self
            .is_formatting_root(id, style)
            .then(|| self.start_context());
        let mut content_height = self.content(id, content_x, widths.content, content_y, text, link);
        if let Some(outer) = outer_floats {
            content_height = self.end_context(outer, content_y, content_height);
        }

        // An empty box at its end that clears floats (`::after`, in a
        // "clearfix") makes it as tall as the floats in it.
        if let Some(clear) = self.clearance(style.clear_after) {
            content_height = content_height.max(clear - content_y);
        }

        // A list item whose marker found no line: if it is empty, the
        // marker gets a line of its own; otherwise (an item holding only a
        // rule, say) it is dropped, rather than land on a later line.
        if self.markers.len() > markers_before {
            if content_height == 0.0 {
                self.line(id, content_x, widths.content, content_y, Vec::new());
                content_height = LINE_HEIGHT;
            } else {
                self.markers.truncate(markers_before);
            }
        }

        let height = padding_top + content_height + padding_bottom;
        let rect = Rect {
            x: border_x,
            y,
            width: widths.padding_left + widths.content + padding_right,
            height,
        };
        self.rects[id.index()] = Some(rect);
        let content = Placed {
            x: content_x,
            y: content_y,
            text,
            link,
        };
        self.positioned(id, style, rect, content, starts);
        height
    }

    /// Lays out what is inside box `id`, in a content box starting at `x`
    /// and `y` and `width` pixels wide, and returns its height: a rule, a
    /// table's rows, a flex container's items, blocks, or lines of text.
    fn content(
        &mut self,
        id: BoxId,
        x: f32,
        width: f32,
        y: f32,
        text: TextStyle,
        link: Option<usize>,
    ) -> f32 {
        let tree = self.tree;
        let layout_box = tree.get(id);
        // An image is as tall as its width makes it.
        if let Some(image) = &layout_box.image
            && image.size.is_some()
            && layout_box.kind != BoxKind::Inline
        {
            return image.height_at(width);
        }
        match layout_box.kind {
            BoxKind::Rule => LINE_HEIGHT,
            _ if self.is_table(id) => self.table(id, x, width, y, text, link),
            _ if self.is_flex_or_grid(id) => self.flex(id, x, width, y, text, link),
            _ if layout_box
                .children
                .iter()
                .any(|&child| tree.get(child).kind.is_block_level()) =>
            {
                self.block_children(id, x, width, y, text, link)
            }
            _ => self.inline_content(id, x, width, y, text, link),
        }
    }

    /// Lays out the block-level children of `parent`, from `y` down, and
    /// returns the height they take, with the margins between them.
    fn block_children(
        &mut self,
        parent: BoxId,
        x: f32,
        width: f32,
        y: f32,
        text: TextStyle,
        link: Option<usize>,
    ) -> f32 {
        let tree = self.tree;
        let children = &tree.get(parent).children;
        let top_through = self.top_collapses_through(parent);
        let bottom_through = self.bottom_collapses_through(parent);

        let mut cursor = y;
        let mut pending = Strut::default();
        for (index, &child) in children.iter().enumerate() {
            // The first child's top margin may have joined the parent's.
            if !(index == 0 && top_through) {
                pending = pending.join(self.collapsed_top(child, width));
            }
            let mut child_y = cursor + pending.value();
            // Below the floats it clears.
            // See https://www.w3.org/TR/CSS2/visuren.html#flow-control
            if let Some(clear) = self.clearance(tree.get(child).style.clear) {
                child_y = child_y.max(clear);
            }
            let (child_x, child_width, child_y) = self.beside_floats(child, x, width, child_y);
            let height = self.block(child, child_x, child_width, child_y, text, link);
            if height == 0.0 && self.is_collapse_through(child) {
                // An empty box: its margins collapse with those after it.
                pending = pending.join(self.collapsed_bottom(child, width));
                continue;
            }
            cursor = child_y + height;
            pending = self.collapsed_bottom(child, width);
        }
        // The last child's bottom margin may join the parent's.
        if !bottom_through {
            cursor += pending.value();
        }
        cursor - y
    }

    /// Whether a box's top margin adjoins its first child's: it has no top
    /// padding, and its content is blocks.
    fn top_collapses_through(&self, id: BoxId) -> bool {
        let layout_box = self.tree.get(id);
        !self.independent[id.index()]
            && margins_collapse_into(layout_box.style.display)
            && is_zero(layout_box.style.padding[0])
            && layout_box
                .children
                .first()
                .is_some_and(|&child| self.tree.get(child).kind.is_block_level())
    }

    /// Whether a box's bottom margin adjoins its last child's.
    fn bottom_collapses_through(&self, id: BoxId) -> bool {
        let layout_box = self.tree.get(id);
        !self.independent[id.index()]
            && margins_collapse_into(layout_box.style.display)
            && is_zero(layout_box.style.padding[2])
            && layout_box
                .children
                .last()
                .is_some_and(|&child| self.tree.get(child).kind.is_block_level())
    }

    /// Whether an empty box lets margins collapse through it: it has no
    /// padding above or below.
    fn is_collapse_through(&self, id: BoxId) -> bool {
        let style = &self.tree.get(id).style;
        is_zero(style.padding[0]) && is_zero(style.padding[2])
    }

    /// A box's top margin, with those of its first descendants that adjoin
    /// it.
    fn collapsed_top(&self, id: BoxId, containing: f32) -> Strut {
        let layout_box = self.tree.get(id);
        let own = resolve_auto(layout_box.style.margin[0], containing).unwrap_or(0.0);
        let mut strut = Strut::of(own);
        if self.top_collapses_through(id)
            && let Some(&first) = layout_box.children.first()
        {
            strut = strut.join(self.collapsed_top(first, containing));
        }
        strut
    }

    /// A box's bottom margin, with those of its last descendants that
    /// adjoin it.
    fn collapsed_bottom(&self, id: BoxId, containing: f32) -> Strut {
        let layout_box = self.tree.get(id);
        let own = resolve_auto(layout_box.style.margin[2], containing).unwrap_or(0.0);
        let mut strut = Strut::of(own);
        if self.bottom_collapses_through(id) {
            // The last child's, and through it, if it is empty (laid out
            // with no height, as a box holding only a float is), those of
            // the children before it.
            for &child in layout_box.children.iter().rev() {
                strut = strut.join(self.collapsed_bottom(child, containing));
                let empty = self.is_collapse_through(child)
                    && self.rects[child.index()].is_some_and(|rect| rect.height == 0.0);
                if !empty {
                    break;
                }
                strut = strut.join(self.collapsed_top(child, containing));
            }
        }
        strut
    }

    /// Lays out the inline content of block box `id` (its text and inline
    /// boxes) in lines from `y` down, in a content box starting at `x` and
    /// `width` pixels wide, in link `link` if that is set. Returns the
    /// height of the lines.
    fn inline_content(
        &mut self,
        id: BoxId,
        x: f32,
        width: f32,
        y: f32,
        text: TextStyle,
        link: Option<usize>,
    ) -> f32 {
        let tree = self.tree;
        let layout_box = tree.get(id);
        let mut collector = InlineCollector::new(text);
        for &child in &layout_box.children {
            collector.add_box(tree, child, text, link);
        }
        let InlineCollector {
            text: content,
            runs,
            inline_starts,
            floats,
            ..
        } = collector;

        // Each line asks for its room, beside the floats there. The floats
        // in the text are placed first, as the line they are in starts.
        // One in the middle of a line goes on it once the line is broken,
        // if there is room beside its text, which moves along; otherwise
        // (and so do those after it in the line) on the line after.
        let mut floats = floats.into_iter().peekable();
        // The bottom of floats too wide to float, laid out as blocks.
        let mut bottom = y;
        let mut rooms: Vec<Room> = Vec::new();
        let mut line_y = y;
        // Where the line before started in the text, and its top.
        let mut previous: Option<(usize, f32)> = None;
        // The floats that came in the line before, from `previous` (where
        // it started in the text, and its top) to `end`: on it, if there is
        // room. Returns those that go below it.
        let in_line_before = |flow: &mut Flow,
                              floats: &mut Peekable<IntoIter<InlineFloat>>,
                              rooms: &mut Vec<Room>,
                              previous: Option<(usize, f32)>,
                              end: usize| {
            let mut below = Vec::new();
            let Some((start, previous_y)) = previous else {
                return below;
            };
            let line = content.get(start..end.min(content.len())).unwrap_or("");
            let used = display_width(&expand_tabs(line.trim_end()));
            while let Some(float) = floats.next_if(|float| float.at < end) {
                let on_line = below.is_empty()
                    && rooms.last_mut().is_some_and(|room| {
                        flow.float_on_line(float, x, width, previous_y, room, used)
                    });
                if !on_line {
                    below.push(float);
                }
            }
            below
        };
        let ranges = line_ranges(&content, layout_box.style.white_space, &mut |at| {
            let below = in_line_before(self, &mut floats, &mut rooms, previous, at);
            for float in below {
                if let Some(float_bottom) = self.float(float, x, width, line_y) {
                    bottom = bottom.max(float_bottom);
                }
            }
            while let Some(float) = floats.next_if(|float| float.at <= at) {
                if let Some(float_bottom) = self.float(float, x, width, line_y) {
                    bottom = bottom.max(float_bottom);
                }
            }
            let room = self.room(x, width, line_y);
            rooms.push(room);
            previous = Some((at, line_y));
            line_y += LINE_HEIGHT;
            room.line_room()
        });
        // Those in the last line, and after it.
        let below = in_line_before(self, &mut floats, &mut rooms, previous, content.len() + 1);
        for float in below.into_iter().chain(floats) {
            if let Some(float_bottom) = self.float(float, x, width, line_y) {
                bottom = bottom.max(float_bottom);
            }
        }

        let mut line_y = y;
        let mut placed = Vec::new();
        for ((range, wraps), room) in ranges.into_iter().zip(rooms) {
            let mut line_runs = runs_on_line(&content, &runs, range.clone());
            let used: usize = line_runs
                .last()
                .map_or(0, |(column, run)| column + display_width(&run.text));
            let left_over = room.columns.saturating_sub(used);
            // `text-align` moves the line along by the room left over, or
            // (for `justify`) spreads it between the words. The last line
            // of a paragraph, and one before a forced break, is not
            // justified. See https://www.w3.org/TR/css-text-3/#text-align-property
            let mut spread = Spread::NONE;
            let offset = match layout_box.style.text_align {
                TextAlign::Start => 0,
                TextAlign::Justify => {
                    if wraps {
                        spread = Spread::new(left_over, count_gaps(&content[range.clone()]));
                        line_runs = spread.apply(line_runs);
                    }
                    0
                }
                TextAlign::End => left_over,
                TextAlign::Center => left_over / 2,
            };
            let offset = offset as f32 * CELL_WIDTH;
            let text_runs: Vec<TextRun> = line_runs
                .into_iter()
                .map(|(column, run)| TextRun {
                    x: room.x + offset + column as f32 * CELL_WIDTH,
                    text: run.text.replace('\u{a0}', " "),
                    ..run
                })
                .collect();
            self.line(id, room.x, room.width, line_y, text_runs);
            placed.push((range, line_y, room.x + offset, spread));
            line_y += LINE_HEIGHT;
        }

        // Where each inline box's content starts.
        for (inline, offset) in inline_starts {
            let found = placed
                .iter()
                .find(|(range, _, _, _)| offset < range.end)
                .or(placed.last());
            if let Some((range, line_y, align, spread)) = found {
                let before = &content[range.start..offset.clamp(range.start, range.end)];
                let column =
                    display_width(&expand_tabs(before)) + spread.extra_before(count_gaps(before));
                // (An image in the line is as wide as the room for it.)
                let width = tree
                    .get(inline)
                    .image
                    .as_ref()
                    .map_or(0.0, |image| image.columns() as f32 * CELL_WIDTH);
                self.rects[inline.index()] = Some(Rect {
                    x: align + column as f32 * CELL_WIDTH,
                    y: *line_y,
                    width,
                    height: LINE_HEIGHT,
                });
            }
        }
        (line_y - y).max(bottom - y)
    }

    /// Adds a line, with any list markers waiting for one.
    fn line(&mut self, container: BoxId, x: f32, width: f32, y: f32, mut runs: Vec<TextRun>) {
        let markers: Vec<TextRun> = std::mem::take(&mut self.markers)
            .into_iter()
            .map(|marker| {
                // The marker hangs just before the item's content. With no
                // room there, it goes past the left edge of the page, and
                // whoever draws it cuts it off, as browsers do.
                // See https://www.w3.org/TR/css-lists-3/#list-style-position-property
                let marker_width = display_width(&marker.text) as f32 * CELL_WIDTH;
                TextRun {
                    x: marker.content_x - marker_width,
                    text: marker.text,
                    style: marker.style,
                    link: None,
                }
            })
            .collect();
        if !markers.is_empty() {
            let mut all = markers;
            all.append(&mut runs);
            runs = all;
        }
        self.lines.push(LineBox {
            container,
            rect: Rect {
                x,
                y,
                width,
                height: LINE_HEIGHT,
            },
            runs,
        });
    }
}

/// Whether the margins of a box with this `display` can collapse with those
/// of its children. Tables and their parts lay out their content on their
/// own (they are "block formatting contexts"), so they can't.
/// See <https://www.w3.org/TR/CSS2/box.html#collapsing-margins>
fn margins_collapse_into(display: Display) -> bool {
    !matches!(
        display,
        Display::Table
            | Display::InlineTable
            | Display::TableRowGroup
            | Display::TableHeaderGroup
            | Display::TableFooterGroup
            | Display::TableRow
            | Display::TableCell
            | Display::TableCaption
            | Display::Flex
            | Display::Grid
    )
}

/// Whether a padding is zero.
fn is_zero(value: LengthPercentage) -> bool {
    match value {
        LengthPercentage::Px(amount) | LengthPercentage::Percent(amount) => amount == 0.0,
        LengthPercentage::Calc { px, percent } => px == 0.0 && percent == 0.0,
        // Zero whatever it is measured against, as `min(0px, 10%)` is for
        // a padding, which can't be negative.
        LengthPercentage::Clamp { .. } => {
            value.resolve(0.0) <= 0.0 && value.resolve(f32::MAX) <= 0.0
        }
    }
}

/// A style and link that apply from a place in the collected text.
#[derive(Debug, Clone, Copy, PartialEq)]
struct RunStart {
    start: usize,
    style: TextStyle,
    link: Option<usize>,
}

/// Collects the inline content of a block into one string, with spaces
/// collapsed as `white-space` says, and notes where each style and link
/// starts in it.
struct InlineCollector {
    text: String,
    /// In order; the first starts at 0.
    runs: Vec<RunStart>,
    /// Whether a space should go before the next text. Runs of whitespace
    /// in HTML collapse into one space.
    pending_space: bool,
    /// The style and link of the whitespace that `pending_space` stands for.
    pending_space_style: (TextStyle, Option<usize>),
    /// Whether the line may break at that space: not if it only stands for
    /// an inline box's side space, which glues it to its neighbour.
    pending_space_breaks: bool,
    /// Where each inline box's content starts in `text`.
    inline_starts: Vec<(BoxId, usize)>,
    /// The floats in it, in order.
    floats: Vec<InlineFloat>,
}

/// A float in inline content.
#[derive(Debug, Clone, Copy)]
struct InlineFloat {
    /// Its box.
    id: BoxId,
    /// Where it is in the collected text.
    at: usize,
    /// The style of the text around it, and the link it is in.
    text: TextStyle,
    link: Option<usize>,
}

impl InlineCollector {
    fn new(style: TextStyle) -> InlineCollector {
        InlineCollector {
            text: String::new(),
            runs: vec![RunStart {
                start: 0,
                style,
                link: None,
            }],
            pending_space: false,
            pending_space_style: (style, None),
            pending_space_breaks: true,
            inline_starts: Vec::new(),
            floats: Vec::new(),
        }
    }

    /// Adds an inline-level box and what is inside it. `text` is the style
    /// of the text around it and `link` the link it is in, if any.
    fn add_box(&mut self, tree: &BoxTree, id: BoxId, text: TextStyle, link: Option<usize>) {
        let layout_box = tree.get(id);
        match &layout_box.kind {
            BoxKind::Text(content) => {
                self.add_text(content, layout_box.style.white_space, text, link);
            }
            BoxKind::Generated(content) => {
                self.add_text(content, WhiteSpace::Normal, text, link);
            }
            BoxKind::LineBreak => {
                self.pending_space = false;
                self.text.push('\n');
            }
            BoxKind::Inline => {
                let style = text_style(&layout_box.style, &text);
                let link = layout_box.link.or(link);
                if has_side_space(&layout_box.style, 3) {
                    self.side_space(text, link);
                }
                // If a collapsed space is waiting, it will go before the
                // box's content, so the content starts after it.
                let space =
                    if self.pending_space && !self.text.is_empty() && !self.text.ends_with('\n') {
                        self.pending_space_char().len_utf8()
                    } else {
                        0
                    };
                self.inline_starts.push((id, self.text.len() + space));
                for &child in &layout_box.children {
                    self.add_box(tree, child, style, link);
                }
                if has_side_space(&layout_box.style, 1) {
                    self.side_space(text, link);
                }
            }
            // Floats are laid out on their own, where they are in the text.
            BoxKind::Float => self.floats.push(InlineFloat {
                id,
                at: self.text.len(),
                text,
                link,
            }),
            // Block-level boxes are never inside inline content.
            BoxKind::Block | BoxKind::AnonymousBlock | BoxKind::Rule => {}
        }
    }

    /// Notes some whitespace that collapses: one space will go before the
    /// next text, unless it starts a line. The first whitespace in a run is
    /// the one kept, with its style.
    fn collapsible_space(&mut self, style: TextStyle, link: Option<usize>) {
        self.side_space(style, link);
        self.pending_space_breaks = true;
    }

    /// Notes an inline box's side space: as [`Self::collapsible_space`],
    /// but the line breaks there only if there is whitespace there too.
    fn side_space(&mut self, style: TextStyle, link: Option<usize>) {
        if !self.pending_space {
            self.pending_space = true;
            self.pending_space_style = (style, link);
            self.pending_space_breaks = false;
        }
    }

    /// The character the waiting space is: a no-break space (drawn as a
    /// space) if the line may not break there.
    fn pending_space_char(&self) -> char {
        if self.pending_space_breaks {
            ' '
        } else {
            '\u{a0}'
        }
    }

    /// Adds the collapsed space that is waiting, if any, before more text.
    /// There is no space at the start of a block or of a line. The space
    /// keeps the style of the text it was in.
    fn push_pending_space(&mut self) {
        if self.pending_space && !self.text.is_empty() && !self.text.ends_with('\n') {
            let (space_style, space_link) = self.pending_space_style;
            self.mark(space_style, space_link);
            self.text.push(self.pending_space_char());
        }
        self.pending_space = false;
    }

    /// Notes that what comes next is in `style`, in `link`.
    fn mark(&mut self, style: TextStyle, link: Option<usize>) {
        let start = self.text.len();
        let next = RunStart { start, style, link };
        match self.runs.last_mut() {
            Some(last) if last.style == style && last.link == link => {}
            // Nothing was added in the last style: replace it.
            Some(last) if last.start == start => *last = next,
            _ => self.runs.push(next),
        }
    }

    /// Adds text, following `white-space`.
    /// See <https://www.w3.org/TR/css-text-3/#white-space-phase-1>
    fn add_text(
        &mut self,
        content: &str,
        white_space: WhiteSpace,
        style: TextStyle,
        link: Option<usize>,
    ) {
        let keep_spaces = keeps_spaces(white_space);
        let keep_newlines = keep_spaces || white_space == WhiteSpace::PreLine;
        for ch in content.chars() {
            if keep_spaces {
                match ch {
                    '\n' => {
                        // A collapsed space would end the line: it goes.
                        self.pending_space = false;
                        self.text.push(ch);
                    }
                    // Drop control characters (including \r), so a page
                    // cannot send escape sequences to the terminal.
                    _ if ch.is_control() && ch != '\t' => {}
                    _ => {
                        self.push_pending_space();
                        self.mark(style, link);
                        self.text.push(ch);
                    }
                }
                continue;
            }
            if ch == '\n' && keep_newlines {
                // `pre-line`: the line break stays, and spaces around it go.
                self.pending_space = false;
                self.text.push('\n');
                continue;
            }
            // Collapse runs of HTML whitespace into one space.
            // See https://html.spec.whatwg.org/multipage/infrastructure.html#space-characters
            if matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
                self.collapsible_space(style, link);
                continue;
            }
            if ch.is_control() {
                continue;
            }
            self.push_pending_space();
            self.mark(style, link);
            self.text.push(ch);
        }
    }
}

/// Whether an inline box's margin, border and padding on `side` (1 for
/// the right, 3 for the left) come to half a cell or more, and so make a
/// space between its content and what is beside it. The space collapses
/// with whitespace there, so words stay one cell apart. A box with a
/// background has none: its colour sets it apart (as inline code), and a
/// space beside punctuation reads badly. Nor does one with a background
/// image, whose padding is room for the image (as Wikipedia's external
/// link icons), which is not drawn. Percentages count as nothing.
fn has_side_space(style: &ComputedStyle, side: usize) -> bool {
    if style.background_color.alpha > 0 || style.background_image {
        return false;
    }
    let margin = resolve_auto(style.margin[side], 0.0).unwrap_or(0.0);
    let border = if style.has_border(side) {
        style.border_width[side]
    } else {
        0.0
    };
    let padding = resolve(style.padding[side], 0.0).max(0.0);
    margin + border + padding >= CELL_WIDTH / 2.0
}

/// Where each line of a block's collected `text` is: it is split at line
/// breaks (ignoring one at the very end), and each part is wrapped to the
/// room `room` gives each line, unless `white-space` says not to. `room`
/// is called once for each line, in order, with where the line starts.
fn line_ranges(
    text: &str,
    white_space: WhiteSpace,
    room: &mut dyn FnMut(usize) -> LineRoom,
) -> Vec<(Range<usize>, bool)> {
    if text.is_empty() {
        return Vec::new();
    }
    let wraps = wraps(white_space);
    let text = text.strip_suffix('\n').unwrap_or(text);
    let mut ranges = Vec::new();
    let mut start = 0;
    for part in text.split('\n') {
        let part_range = start..start + part.len();
        start = part_range.end + 1;
        if !wraps {
            room(part_range.start);
            ranges.push((part_range, false));
            continue;
        }
        // Collapsed text has single spaces only, which `keep_spaces`
        // treats just the same, so it can always be on.
        let wrapped = wrap_ranges_with(part, true, &mut |at| room(part_range.start + at));
        if wrapped.is_empty() {
            // An empty line, or one with only spaces.
            room(part_range.start);
            ranges.push((part_range.start..part_range.start, false));
        }
        let count = wrapped.len();
        for (index, line) in wrapped.into_iter().enumerate() {
            let range = part_range.start + line.start..part_range.start + line.end;
            ranges.push((range, index + 1 < count));
        }
    }
    ranges
}

/// The runs of text on the line `range` of `text`, each with the column it
/// starts at. Spaces at the end of the line are left out.
fn runs_on_line(text: &str, runs: &[RunStart], range: Range<usize>) -> Vec<(usize, TextRun)> {
    let line = &text[range.clone()];
    // Tabs expand to the next multiple of 8 columns from the line's start;
    // expanding a beginning of the line gives a beginning of the expanded
    // line, so byte positions can be found by expanding prefixes.
    // (Non-breaking spaces stay as they are, so that `Spread` can tell them
    // from spaces between words; the caller turns them into spaces.)
    let expanded = expand_tabs(line);
    let visible = expanded.trim_end().len();
    let expanded_position = |to: usize| expand_tabs(&line[..to - range.start]).len().min(visible);

    let mut result = Vec::new();
    for (index, run) in runs.iter().enumerate() {
        let end = runs.get(index + 1).map_or(text.len(), |next| next.start);
        let start = run.start.max(range.start);
        let end = end.min(range.end);
        if start >= end {
            continue;
        }
        let (from, to) = (expanded_position(start), expanded_position(end));
        if from >= to {
            continue;
        }
        let column = display_width(&expanded[..from]);
        result.push((
            column,
            TextRun {
                x: 0.0,
                text: expanded[from..to].to_string(),
                style: run.style,
                link: run.link,
            },
        ));
    }
    result
}

/// Whether `c` is a space between words (a tab counts, in preformatted text).
fn is_space(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// The number of gaps between words in `text`: places where spaces follow
/// something that is not a space. Spaces at the start of `text` (indentation)
/// are not gaps, and non-breaking spaces are part of their word.
fn count_gaps(text: &str) -> usize {
    let mut gaps = 0;
    let mut previous: Option<char> = None;
    for c in text.chars() {
        if is_space(c) && previous.is_some_and(|p| !is_space(p)) {
            gaps += 1;
        }
        previous = Some(c);
    }
    gaps
}

/// How a justified line shares out its spare columns between its gaps:
/// each gap gets `each` more columns, and the first `left_over` gaps get
/// one more than that. (A terminal can't widen a space by a fraction of
/// a cell, so the extra columns go to the gaps on the left.)
#[derive(Debug, Clone, Copy, PartialEq)]
struct Spread {
    each: usize,
    left_over: usize,
}

impl Spread {
    /// No extra space at all.
    const NONE: Spread = Spread {
        each: 0,
        left_over: 0,
    };

    /// Shares `room` spare columns between `gaps` gaps.
    fn new(room: usize, gaps: usize) -> Spread {
        if gaps == 0 {
            return Spread::NONE;
        }
        Spread {
            each: room / gaps,
            left_over: room % gaps,
        }
    }

    /// The extra columns the gap numbered `gap` (from 0) gets.
    fn extra(self, gap: usize) -> usize {
        self.each + usize::from(gap < self.left_over)
    }

    /// The extra columns in total before the text after `gaps` gaps.
    fn extra_before(self, gaps: usize) -> usize {
        gaps * self.each + gaps.min(self.left_over)
    }

    /// Widens the gaps in a line's runs (each with the column it starts
    /// at) by adding spaces to them. The spaces take the style of the
    /// run they are added to, so an underlined link stays underlined
    /// across a widened gap.
    fn apply(self, runs: Vec<(usize, TextRun)>) -> Vec<(usize, TextRun)> {
        if self == Spread::NONE {
            return runs;
        }
        let mut gaps = 0;
        let mut previous: Option<char> = None;
        runs.into_iter()
            .map(|(column, run)| {
                let column = column + self.extra_before(gaps);
                let mut text = String::with_capacity(run.text.len());
                for c in run.text.chars() {
                    if is_space(c) && previous.is_some_and(|p| !is_space(p)) {
                        text.extend(std::iter::repeat_n(' ', self.extra(gaps)));
                        gaps += 1;
                    }
                    text.push(c);
                    previous = Some(c);
                }
                (column, TextRun { text, ..run })
            })
            .collect()
    }
}

/// The text style of a box with computed style `style`, whose parent's text
/// is in `parent`.
fn text_style(style: &ComputedStyle, parent: &TextStyle) -> TextStyle {
    let visible = |color: Rgba| color.alpha > 0;
    // A background is drawn behind an inline element's text, and the text
    // of the inline elements in it. Block backgrounds are drawn as boxes.
    let background = if is_block_level(style.display) {
        None
    } else {
        Some(style.background_color)
            .filter(|color| visible(*color))
            .or(parent.background)
    };
    let line = style.text_decoration_line;
    TextStyle {
        color: style.color,
        background,
        bold: style.font_weight >= 600,
        italic: style.font_style == style::FontStyle::Italic,
        // Lines go through the text of every descendant too.
        // See https://www.w3.org/TR/css-text-decor-3/#line-decoration
        underline: parent.underline || line.underline,
        line_through: parent.line_through || line.line_through,
    }
}

/// Whether text with this `white-space` is wrapped to fit.
fn wraps(white_space: WhiteSpace) -> bool {
    !matches!(white_space, WhiteSpace::Pre | WhiteSpace::Nowrap)
}

/// Replaces tabs with spaces, to the next multiple of 8 columns.
fn expand_tabs(line: &str) -> String {
    let mut out = String::new();
    let mut column = 0;
    for ch in line.chars() {
        if ch == '\t' {
            let spaces = 8 - column % 8;
            out.push_str(&" ".repeat(spaces));
            column += spaces;
        } else {
            out.push(ch);
            column += display_width(ch.encode_utf8(&mut [0; 4]));
        }
    }
    out
}

/// Whether `white-space` keeps spaces as they are (rather than collapsing
/// them).
fn keeps_spaces(white_space: WhiteSpace) -> bool {
    matches!(
        white_space,
        WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces
    )
}
