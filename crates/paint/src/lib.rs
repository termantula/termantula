//! The painter: turns a laid-out page ([`PageLayout`]) into a
//! [`DisplayList`], the list of things to draw, in character cells.
//!
//! Layout works in CSS pixels. Here positions are snapped to cells (8 pixels
//! wide, 16 high), so every frontend draws the same thing. The display list
//! knows nothing about terminals: the terminal viewer is one frontend, and
//! `termantula --dump` another. Both draw it through a [`Grid`].

mod grid;

use std::collections::HashMap;

use dom::{Document, NodeId};
use layout::{
    BorderLine, BoxId, BoxKind, CELL_WIDTH, LINE_HEIGHT, LineBox, PageLayout, Rect, TextStyle,
};
use unicode_segmentation::UnicodeSegmentation;
use url::Url;

pub use grid::{Cell, Grid};
pub use layout::Rgba;

/// A page ready to draw: what to paint, in order, and what a viewer needs to
/// move around it (its links and `#id` targets).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DisplayList {
    /// The things to draw, in order: a later item covers an earlier one.
    pub items: Vec<Item>,
    /// How many rows high the page is.
    pub rows: usize,
    /// How many columns wide the page was laid out. Some text, such as a
    /// long line in a `<pre>`, can go further.
    pub columns: usize,
    /// What can be selected on the page, in document order: its links and
    /// form controls.
    pub links: Vec<Link>,
    /// The row each element `id` (and `<a name>`) is on, for links to a
    /// place in the page such as `#history`.
    pub anchors: HashMap<String, usize>,
    /// The page's own background colour, which CSS paints across the whole
    /// canvas, or `None` if the page sets none (browsers then use white).
    /// It is not among the items: a frontend draws its own background
    /// there, and can draw the other backgrounds by how much they stand out
    /// from this one.
    pub canvas: Option<Rgba>,
}

/// One thing to draw.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A rectangle filled with a colour, such as a block's background.
    Fill {
        /// Where.
        area: CellRect,
        /// The colour.
        color: Rgba,
    },
    /// A stretch of text on one row, all in one style.
    Text {
        /// The row, counting from 0 at the top of the page.
        row: usize,
        /// The column it starts at. Columns are cells, so a wide character
        /// takes two.
        column: usize,
        /// The text. It has no tabs or control characters.
        text: String,
        /// How it looks.
        style: TextStyle,
        /// The link it is part of, as an index in [`DisplayList::links`].
        link: Option<usize>,
    },
    /// An image, drawn by whoever shows the page in the cells of `area`.
    /// (A [`Grid`] of text leaves them as they are.)
    Image {
        /// The cells it covers.
        area: CellRect,
        /// Its address.
        url: String,
    },
}

/// A rectangle of cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellRect {
    /// The leftmost column.
    pub column: usize,
    /// The top row.
    pub row: usize,
    /// How many columns wide.
    pub width: usize,
    /// How many rows high.
    pub height: usize,
}

/// Something on the page that can be selected: a link (`<a href="...">`)
/// or a form control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// What it is.
    pub target: Target,
    /// Where its text (including its `[n]`) is. Usually one span, but a link
    /// that wraps onto the next line has one per line.
    pub spans: Vec<Span>,
}

/// What a [`Link`] is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A link.
    Url {
        /// The `<a>` element.
        node: NodeId,
        /// Where it goes: an absolute URL if the `href` could be resolved
        /// against the page's address, otherwise the `href` as written.
        url: String,
        /// Its number, shown as `[n]` before its text.
        number: usize,
    },
    /// A form control: the element.
    Control(NodeId),
}

impl Link {
    /// Where the link goes, if it is a link rather than a form control.
    pub fn url(&self) -> Option<&str> {
        match &self.target {
            Target::Url { url, .. } => Some(url),
            Target::Control(_) => None,
        }
    }
}

/// A stretch of one row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// The row.
    pub row: usize,
    /// The first column.
    pub start: usize,
    /// The column just after the end.
    pub end: usize,
}

/// Paints a laid-out page. `document` is the document it was laid out from,
/// and `page_url` the address it was loaded from, which relative links are
/// resolved against (or its `<base href>`, if it has one).
pub fn paint(layout: &PageLayout, document: &Document, page_url: &Url) -> DisplayList {
    let tree = &layout.tree;
    let top = Top::of(layout);
    // The items of each layer: the normal flow first, then each positioned
    // box (with what is in it) in turn, drawn over what came before.
    // See https://www.w3.org/TR/CSS2/zindex.html (step 8)
    let ordered = boxes_in_order(layout);
    let mut layer_of = vec![0; tree.len()];
    let mut layers = 1;
    for &(id, layer) in &ordered {
        layer_of[id.index()] = layer;
        layers = layers.max(layer + 1);
    }
    // Each layer's items, in groups: a line's text goes together.
    let mut items: Vec<Vec<Vec<Item>>> = vec![Vec::new(); layers];

    // Backgrounds come first, so text is drawn on top of them. Parents come
    // before children, so a child's background covers its parent's.
    // See https://www.w3.org/TR/CSS2/zindex.html (steps 1 to 4)
    let canvas = canvas_boxes(layout, document);
    let canvas_color = canvas
        .iter()
        .map(|&id| tree.get(id).style.background_color)
        .find(|color| color.alpha > 0);
    for &(id, layer) in &ordered {
        let layout_box = tree.get(id);
        let color = layout_box.style.background_color;
        let is_block = layout_box.kind.is_block_level() || layout_box.kind == BoxKind::Float;
        if !is_block || color.alpha == 0 || canvas.contains(&id) {
            continue;
        }
        if let Some(area) = layout.rect(id).and_then(|rect| top.area(rect))
            && area.width > 0
            && area.height > 0
        {
            items[layer].push(vec![Item::Fill { area, color }]);
        }
    }

    // Images, over their backgrounds.
    let base = document_base_url(document, page_url);
    for &(id, layer) in &ordered {
        let Some(image) = &tree.get(id).image else {
            continue;
        };
        if image.size.is_none() {
            continue;
        }
        // Placed as text is, at the nearest row and column, so an image
        // in a line of text is on its row; and as many whole cells as it
        // is big, so it keeps its shape.
        let Some(rect) = layout.rect(id) else {
            continue;
        };
        let row = top.row(rect.y);
        let area = CellRect {
            column: snap_column(rect.x),
            row,
            width: (rect.width / CELL_WIDTH).round().max(1.0) as usize,
            height: ((rect.height / LINE_HEIGHT).round().max(1.0) as usize)
                .min(MAX_ROWS.saturating_sub(row)),
        };
        if area.height > 0
            && snap_row(rect.y) >= top.skipped
            && let Ok(url) = base.join(&image.src)
        {
            items[layer].push(vec![Item::Image {
                area,
                url: url.to_string(),
            }]);
        }
    }

    // Horizontal rules: a line of `─` across the box.
    for &(id, layer) in &ordered {
        let layout_box = tree.get(id);
        if layout_box.kind != BoxKind::Rule {
            continue;
        }
        if let Some(rect) = layout.rect(id) {
            let width = snap_rect(rect).width;
            if width > 0 && top.row(rect.y) < MAX_ROWS {
                items[layer].push(vec![Item::Text {
                    row: top.row(rect.y),
                    column: snap_column(rect.x),
                    text: "─".repeat(width),
                    style: TextStyle {
                        color: layout_box.style.color,
                        ..TextStyle::default()
                    },
                    link: None,
                }]);
            }
        }
    }

    // Tables' lines, each in its table's layer.
    for (layer, layer_items) in items.iter_mut().enumerate() {
        let borders = layout
            .borders
            .iter()
            .filter(|border| layer_of.get(border.owner.index()).copied().unwrap_or(0) == layer);
        layer_items.extend(
            border_items(borders, top)
                .into_iter()
                .map(|item| vec![item]),
        );
    }

    // The text.
    let columns = (layout.width / CELL_WIDTH).floor().max(0.0) as usize;
    for line in layout
        .lines
        .iter()
        .filter(|line| on_page(line, layout.width))
    {
        let row = top.row(line.rect.y);
        if row >= MAX_ROWS {
            continue;
        }
        let layer = layer_of.get(line.container.index()).copied().unwrap_or(0);
        let mut group = Vec::new();
        for run in &line.runs {
            // Text left of the page (a list marker with no room) is cut off.
            let (column, text) = clip_left((run.x / CELL_WIDTH).round(), &run.text);
            // So is text that starts right of it (placed there to hide it).
            if text.is_empty() || (layer > 0 && column >= columns.max(1)) {
                continue;
            }
            group.push(Item::Text {
                row,
                column,
                text,
                style: run.style,
                link: run.link,
            });
        }
        items[layer].push(group);
    }
    let items = without_collisions(items);

    let mut links: Vec<Link> = tree
        .links
        .iter()
        .map(|target| Link {
            target: match target {
                layout::Target::Link { node, href, number } => Target::Url {
                    node: *node,
                    url: match base.join(href) {
                        Ok(url) => url.to_string(),
                        Err(_) => href.clone(),
                    },
                    number: *number,
                },
                layout::Target::Control(id) => Target::Control(*id),
            },
            spans: Vec::new(),
        })
        .collect();
    for item in &items {
        if let Item::Text {
            row,
            column,
            text,
            link: Some(link),
            ..
        } = item
            && let Some(link) = links.get_mut(*link)
        {
            let end = column + layout::display_width(text);
            match link.spans.last_mut() {
                // Runs of one link next to each other, in different styles,
                // make one span.
                Some(last) if last.row == *row && last.end == *column => last.end = end,
                _ => link.spans.push(Span {
                    row: *row,
                    start: *column,
                    end,
                }),
            }
        }
    }

    DisplayList {
        items,
        rows: top.rows(layout),
        columns,
        links,
        anchors: anchors(layout, document, top),
        canvas: canvas_color,
    }
}

/// The most rows a page is painted with. Anything below is left out: a
/// page's own offsets (`top: 999999999px`) would otherwise make millions of
/// blank rows. A long Wikipedia article is about 1,200.
pub const MAX_ROWS: usize = 50_000;

/// Which ways a line goes from the middle of a cell.
const UP: u8 = 1;
const DOWN: u8 = 2;
const LEFT: u8 = 4;
const RIGHT: u8 = 8;

/// The box-drawing character for a cell with lines going the ways in
/// `arms`, which indexes this table: `arms` 10 is `DOWN | RIGHT`, a top
/// left corner. A line that goes only one way is drawn straight through.
const BOX_CHARS: [char; 16] = [
    ' ', '│', '│', '│', '─', '┘', '┐', '┤', '─', '└', '┌', '├', '─', '┴', '┬', '┼',
];

/// The text items that draw tables' lines. Each cell a line passes
/// through gets the character for the ways lines go from it, so lines
/// that meet make a corner or a junction.
fn border_items<'a>(borders: impl Iterator<Item = &'a BorderLine>, top: Top) -> Vec<Item> {
    // For each cell: the ways lines go, and the colour of the last line.
    let mut cells: HashMap<(usize, usize), (u8, Option<Rgba>)> = HashMap::new();
    for border in borders {
        let row = top.row(border.y);
        let column = snap_column(border.x);
        // Where its last cell is, snapped as its first is.
        let length = if border.vertical {
            top.row(border.y + border.length - LINE_HEIGHT) + 1 - row
        } else {
            snap_column(border.x + border.length - CELL_WIDTH) + 1 - column
        };
        if row >= MAX_ROWS {
            continue;
        }
        let length = if border.vertical {
            length.min(MAX_ROWS - row)
        } else {
            length
        };
        let length = length.max(1);
        for step in 0..length {
            let (at, before, after) = if border.vertical {
                ((row + step, column), UP, DOWN)
            } else {
                ((row, column + step), LEFT, RIGHT)
            };
            let mut arms = 0;
            if step > 0 {
                arms |= before;
            }
            if step + 1 < length {
                arms |= after;
            }
            // A line one cell long (the side of an empty row) points
            // down or right, into what comes after it.
            if length == 1 {
                arms = after;
            }
            let cell = cells.entry(at).or_insert((0, None));
            cell.0 |= arms;
            cell.1 = border.color;
        }
    }
    let mut cells: Vec<_> = cells.into_iter().collect();
    cells.sort_by_key(|&(at, _)| at);
    cells
        .into_iter()
        .map(|((row, column), (arms, color))| Item::Text {
            row,
            column,
            text: BOX_CHARS[usize::from(arms & 15)].to_string(),
            style: TextStyle {
                color,
                ..TextStyle::default()
            },
            link: None,
        })
        .collect()
}

/// The URL that relative links are resolved against: the `href` of the
/// first `<base>` element, if there is one, otherwise `page_url`, the
/// address the page was loaded from.
/// See <https://html.spec.whatwg.org/multipage/urls-and-fetching.html#document-base-url>
pub fn document_base_url(document: &Document, page_url: &Url) -> Url {
    let mut stack = vec![document.root()];
    while let Some(id) = stack.pop() {
        let node = document.node(id);
        if let Some(element) = node.as_element()
            && element.is_html()
            && element.name() == "base"
            && let Some(href) = element.attribute("href")
            && let Ok(url) = page_url.join(href)
        {
            return url;
        }
        stack.extend(node.children().iter().rev());
    }
    page_url.clone()
}

/// The row each `id` (and `<a name>`) is on. An element whose box was not
/// placed, such as an empty inline box in an empty block, is on the row of
/// the next box that was; at the end of the page, on the last row.
/// See <https://html.spec.whatwg.org/multipage/browsing-the-web.html#find-a-potential-indicated-element>
fn anchors(layout: &PageLayout, document: &Document, top: Top) -> HashMap<String, usize> {
    let tree = &layout.tree;
    // In document order: the name (if any) and row (if placed) of each box.
    let mut found: Vec<(Option<&str>, Option<usize>)> = Vec::new();
    for &(id, _) in &boxes_in_order(layout) {
        let layout_box = tree.get(id);
        let name = layout_box
            .node
            .and_then(|node| document.node(node).as_element())
            .and_then(|element| {
                let old_style_name = if element.name() == "a" {
                    element.attribute("name")
                } else {
                    None
                };
                element.attribute("id").or(old_style_name)
            })
            .filter(|name| !name.is_empty());
        found.push((name, layout.rect(id).map(|rect| top.row(rect.y))));
    }

    let last_row = top.rows(layout).saturating_sub(1);
    let mut anchors = HashMap::new();
    let mut next_row = last_row;
    // Backwards, so the next placed row is known.
    for (name, row) in found.into_iter().rev() {
        if let Some(row) = row {
            // An empty box after the last line can be past the end.
            next_row = row.min(last_row);
        }
        if let Some(name) = name {
            // The first element with an id wins; going backwards, that is
            // the last one seen.
            anchors.insert(name.to_string(), next_row);
        }
    }
    anchors
}

/// The boxes whose background is the page's own, which CSS paints across the
/// whole canvas: the root element's, or if it has none, the `<body>`'s.
/// Here the terminal's background stands in for the canvas (the viewer
/// adjusts colours to be readable on it), so these are not painted.
/// See <https://www.w3.org/TR/CSS2/colors.html#background>
fn canvas_boxes(layout: &PageLayout, document: &Document) -> Vec<BoxId> {
    let tree = &layout.tree;
    let Some(root) = tree.root() else {
        return Vec::new();
    };
    let mut canvas = vec![root];
    if tree.get(root).style.background_color.alpha == 0 {
        let body = tree.get(root).children.iter().copied().find(|&child| {
            tree.get(child)
                .node
                .and_then(|node| document.node(node).as_element())
                .is_some_and(|element| element.is_html() && element.name() == "body")
        });
        canvas.extend(body);
    }
    canvas
}

/// The layer the floats in the normal flow are drawn in, with what is in
/// them: after the normal flow, as their backgrounds cover those of the
/// blocks they are over.
/// See <https://www.w3.org/TR/CSS2/zindex.html> (step 5)
const FLOAT_LAYER: usize = 1;

/// Every box of the page, in document order (parents before children),
/// each with the layer it is drawn in: 0 for the normal flow,
/// [`FLOAT_LAYER`] for floats, and a new one for each absolutely
/// positioned box, with what is in it. (A box's positioned boxes come after
/// its children.)
fn boxes_in_order(layout: &PageLayout) -> Vec<(BoxId, usize)> {
    /// Marks a positioned box, to get a new layer.
    const NEW: usize = usize::MAX;
    let tree = &layout.tree;
    let mut order = Vec::with_capacity(tree.len());
    let mut layers = FLOAT_LAYER;
    // A stack rather than recursion, so deep trees cannot overflow it.
    let mut stack: Vec<(BoxId, usize)> = tree.root().into_iter().map(|id| (id, 0)).collect();
    while let Some((id, layer)) = stack.pop() {
        let layer = if layer == NEW {
            layers += 1;
            layers
        } else if layer == 0 && tree.get(id).kind == BoxKind::Float {
            FLOAT_LAYER
        } else {
            layer
        };
        order.push((id, layer));
        // Pushed in reverse, positioned boxes first, so they come off the
        // stack in order, the children first.
        let layout_box = tree.get(id);
        let positioned = layout_box.positioned.iter().rev();
        stack.extend(positioned.map(|&(_, positioned)| (positioned, NEW)));
        stack.extend(
            layout_box
                .children
                .iter()
                .rev()
                .map(|&child| (child, layer)),
        );
    }
    order
}

/// The items of every layer, in order, but for what a positioned box would
/// draw over letters already there: each of its backgrounds and lines of
/// text is left out if it would cover one. Letters mixed together can't be
/// read, and in a terminal they mix far more than in a browser: labels
/// squeezed side by side, each wider than its place, say. And a box over
/// the page's text hides what it is there to show.
fn without_collisions(layers: Vec<Vec<Vec<Item>>>) -> Vec<Item> {
    let mut written: HashMap<usize, Vec<bool>> = HashMap::new();
    let mut kept = Vec::new();
    for (layer, groups) in layers.into_iter().enumerate() {
        for group in groups {
            // The cells the group covers, and those it puts letters in
            // (spaces don't count).
            let mut covered: Vec<(usize, usize)> = Vec::new();
            let mut letters: Vec<(usize, usize)> = Vec::new();
            for item in &group {
                match item {
                    Item::Fill { area, .. } | Item::Image { area, .. } => {
                        for row in area.row..area.row + area.height {
                            covered
                                .extend((area.column..area.column + area.width).map(|c| (row, c)));
                        }
                    }
                    Item::Text {
                        row, column, text, ..
                    } => {
                        let mut at = *column;
                        for grapheme in text.graphemes(true) {
                            let width = layout::display_width(grapheme);
                            if !grapheme.trim().is_empty() {
                                letters.extend((at..at + width).map(|cell| (*row, cell)));
                            }
                            at += width;
                        }
                    }
                }
            }
            let is_written = |&(row, cell): &(usize, usize)| {
                written
                    .get(&row)
                    .is_some_and(|cells| cells.get(cell).copied().unwrap_or(false))
            };
            if layer > FLOAT_LAYER && covered.iter().chain(&letters).any(is_written) {
                continue;
            }
            for (row, cell) in letters {
                let cells = written.entry(row).or_default();
                if cells.len() <= cell {
                    cells.resize(cell + 1, false);
                }
                cells[cell] = true;
            }
            kept.extend(group);
        }
    }
    kept
}

/// Whether a line has text on the page, rather than all above it or left
/// or right of it: text placed there (`left: -9999px`) is meant to be
/// hidden.
fn on_page(line: &LineBox, width: f32) -> bool {
    line.rect.y + LINE_HEIGHT / 2.0 >= 0.0
        && line.runs.iter().any(|run| {
            let end = run.x + layout::display_width(&run.text) as f32 * CELL_WIDTH;
            end > 0.0 && run.x < width
        })
}

/// Where the painted page starts: at its first row of text (or rule, or
/// image). Blank rows
/// above it are left out, as in a terminal they only waste room. (They come
/// from margins: the first paragraph's top margin collapses through
/// `<body>` to the top of the page.)
#[derive(Debug, Clone, Copy)]
struct Top {
    /// How many rows are left out.
    skipped: usize,
}

impl Top {
    fn of(layout: &PageLayout) -> Top {
        // Rules and images are drawn, as text is.
        let rules = boxes_in_order(layout)
            .into_iter()
            .map(|(id, _)| id)
            .filter(|&id| {
                let layout_box = layout.tree.get(id);
                layout_box.kind == BoxKind::Rule || layout_box.image.is_some()
            })
            .filter_map(|id| layout.rect(id))
            .map(|rect| snap_row(rect.y));
        let lines = layout
            .lines
            .iter()
            .filter(|line| on_page(line, layout.width))
            .map(|line| snap_row(line.rect.y));
        let borders = layout.borders.iter().map(|border| snap_row(border.y));
        Top {
            skipped: rules.chain(lines).chain(borders).min().unwrap_or(0),
        }
    }

    /// The row at `y` CSS pixels.
    fn row(self, y: f32) -> usize {
        snap_row(y).saturating_sub(self.skipped)
    }

    /// The cells a rectangle covers, at least partly, or `None` if it is all
    /// in the rows left out.
    fn area(self, rect: Rect) -> Option<CellRect> {
        let area = snap_rect(rect);
        let bottom = area.row + area.height;
        if bottom <= self.skipped {
            return None;
        }
        let row = area.row.max(self.skipped);
        let bottom = bottom.min(self.skipped + MAX_ROWS);
        if bottom <= row {
            return None;
        }
        Some(CellRect {
            row: row - self.skipped,
            height: bottom - row,
            ..area
        })
    }

    /// How many rows the page is.
    fn rows(self, layout: &PageLayout) -> usize {
        let all = (layout.height / LINE_HEIGHT).ceil().max(0.0) as usize;
        all.saturating_sub(self.skipped).min(MAX_ROWS)
    }
}

/// The column at `x` CSS pixels.
fn snap_column(x: f32) -> usize {
    (x / CELL_WIDTH).round().max(0.0) as usize
}

/// Text that starts at column `column`, which may be left of the page (below
/// 0), with the part left of the page cut off: where it starts, and what is
/// left of it. Half a wide character becomes a space.
fn clip_left(column: f32, text: &str) -> (usize, String) {
    if column >= 0.0 {
        return (column as usize, text.to_string());
    }
    let cut = (-column) as usize;
    let mut dropped = 0;
    for (index, grapheme) in text.grapheme_indices(true) {
        if dropped >= cut {
            let spaces = " ".repeat(dropped - cut);
            return (0, spaces + &text[index..]);
        }
        dropped += layout::display_width(grapheme);
    }
    (0, " ".repeat(dropped.saturating_sub(cut)))
}

/// The row at `y` CSS pixels.
fn snap_row(y: f32) -> usize {
    (y / LINE_HEIGHT).round().max(0.0) as usize
}

/// The cells a rectangle covers, at least partly.
fn snap_rect(rect: Rect) -> CellRect {
    let left = (rect.x / CELL_WIDTH).floor().max(0.0) as usize;
    let top = (rect.y / LINE_HEIGHT).floor().max(0.0) as usize;
    let right = ((rect.x + rect.width) / CELL_WIDTH).ceil().max(0.0) as usize;
    let bottom = ((rect.y + rect.height) / LINE_HEIGHT).ceil().max(0.0) as usize;
    CellRect {
        column: left,
        row: top,
        width: right.saturating_sub(left),
        height: bottom.saturating_sub(top),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_left_of_the_page_is_cut_off() {
        assert_eq!(clip_left(3.0, "ab"), (3, "ab".to_string()));
        assert_eq!(clip_left(-2.0, "10. "), (0, ". ".to_string()));
        assert_eq!(clip_left(-4.0, "10. "), (0, String::new()));
        assert_eq!(clip_left(-9.0, "* "), (0, String::new()));
        // Half of 日 is left of the page: the other half is a space.
        assert_eq!(clip_left(-1.0, "日x"), (0, " x".to_string()));
    }
}
