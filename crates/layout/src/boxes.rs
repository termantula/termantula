//! The box tree: the boxes CSS generates for a document, before they are
//! given sizes and positions.
//!
//! Each element that is shown gets a box, depending on its `display`: a
//! block box starts on a new line and is as wide as its container, and an
//! inline box flows with the text around it. Text gets text boxes. Some
//! boxes have no element: anonymous block boxes, which wrap inline content
//! that sits next to blocks, and generated text such as link numbers.
//!
//! Like the DOM, the tree is an arena: a `Vec` of boxes addressed by
//! [`BoxId`].
//!
//! See <https://www.w3.org/TR/CSS2/visuren.html#box-gen>

use std::fmt::Write;

use dom::{Document, Element, NodeData, NodeId};

/// How deeply elements may nest before the ones inside are flattened into
/// plain text. Layout works through the tree recursively, so a page nesting
/// thousands of elements could otherwise run out of stack. Chrome caps the
/// depth of its tree at 512 too.
const MAX_DEPTH: usize = 512;
use style::{
    ComputedStyle, ContentPart, Display, Float, LengthPercentageAuto, Styles, Visibility,
    WhiteSpace,
};

use crate::flow::{CELL_WIDTH, LINE_HEIGHT};
use crate::images::{ImageBox, Images, image_size, svg_size, svg_source};

mod controls;

/// The address of a box in a [`BoxTree`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BoxId(usize);

impl BoxId {
    /// The box's position in the tree's list of boxes.
    pub fn index(self) -> usize {
        self.0
    }
}

/// The boxes for a document.
#[derive(Debug, Clone)]
pub struct BoxTree {
    boxes: Vec<LayoutBox>,
    root: Option<BoxId>,
    /// What can be selected on the page, in document order: links, and
    /// form controls. Boxes refer to them by their index here.
    pub links: Vec<Target>,
}

/// Something on the page that can be selected: a link or a form control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A link (`<a href>`).
    Link {
        /// The `<a>` element.
        node: NodeId,
        /// Its `href`, as written.
        href: String,
        /// Its number, shown as `[n]` before it. Links are numbered from 1
        /// in document order.
        number: usize,
    },
    /// A form control that can be used: not hidden or disabled.
    Control(NodeId),
}

/// One box.
#[derive(Debug, Clone)]
pub struct LayoutBox {
    /// What kind of box it is.
    pub kind: BoxKind,
    /// The element (or text node) it was made for, if any.
    pub node: Option<NodeId>,
    /// Its style. Anonymous boxes inherit what can be inherited from their
    /// parent; text boxes have their parent element's style.
    pub style: ComputedStyle,
    /// For a list item: the marker to show before it, such as `* ` or `3. `.
    pub marker: Option<String>,
    /// For a link or form control: its index in [`BoxTree::links`].
    pub link: Option<usize>,
    /// For a table cell: how many columns it spans (`colspan`), at least 1.
    pub colspan: usize,
    /// For a table cell: how many rows it spans (`rowspan`). 0 means to the
    /// end of the table.
    pub rowspan: usize,
    /// The boxes inside it, in order.
    pub children: Vec<BoxId>,
    /// The absolutely positioned (and fixed) boxes inside it, which are not
    /// among its children as they are out of the normal flow: each with
    /// the child it came after, if any, for where it would have been.
    /// (Those inside an inline box are kept by the block around it.)
    pub positioned: Vec<(Option<BoxId>, BoxId)>,
    /// For an image (`<img>`), when images are shown: what to draw, and
    /// how big. (An image whose size isn't known yet holds its `alt`
    /// text.)
    pub image: Option<ImageBox>,
}

/// The kinds of box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoxKind {
    /// A block-level box for an element: `display: block`, `list-item`,
    /// `table` and so on.
    Block,
    /// A block box with no element, wrapping a run of inline content in a
    /// block that also holds blocks.
    AnonymousBlock,
    /// An inline-level box for an element, such as `<span>` or `<a>`.
    Inline,
    /// Text from the document, as written (spaces are dealt with in
    /// layout).
    Text(String),
    /// Text that Termantula adds, such as a link's number `[3]`.
    Generated(String),
    /// A forced line break: `<br>`.
    LineBreak,
    /// A horizontal rule: `<hr>`.
    Rule,
    /// A floated box (`float: left` or `right`): a block box moved to one
    /// side of its container, with the text after it wrapping around it.
    /// It is not block-level, as it doesn't end the line it is in: it sits
    /// in inline content, where it was in the text.
    Float,
}

impl BoxKind {
    /// Whether boxes of this kind are block-level: they stack vertically,
    /// rather than flowing in lines.
    pub fn is_block_level(&self) -> bool {
        matches!(
            self,
            BoxKind::Block | BoxKind::AnonymousBlock | BoxKind::Rule
        )
    }
}

impl BoxTree {
    /// The root box (the `<html>` element's), if anything is shown.
    pub fn root(&self) -> Option<BoxId> {
        self.root
    }

    /// The box with address `id`.
    ///
    /// # Panics
    ///
    /// If `id` is not from this tree.
    pub fn get(&self, id: BoxId) -> &LayoutBox {
        &self.boxes[id.0]
    }

    /// How many boxes there are.
    pub fn len(&self) -> usize {
        self.boxes.len()
    }

    /// Whether there are no boxes at all.
    pub fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }

    /// Every box, in the order they were made (parents before their
    /// children).
    pub fn ids(&self) -> impl Iterator<Item = BoxId> + use<> {
        (0..self.boxes.len()).map(BoxId)
    }

    /// The tree as indented text, for debugging and tests, as printed by
    /// `termantula --dump-layout`.
    pub fn dump(&self, document: &Document) -> String {
        let mut out = String::new();
        let Some(root) = self.root else {
            return out;
        };
        let mut stack = vec![(root, 0)];
        while let Some((id, depth)) = stack.pop() {
            let layout_box = self.get(id);
            out.push_str(&"  ".repeat(depth));
            out.push_str(&self.describe(layout_box, document));
            out.push('\n');
            for &child in layout_box.children.iter().rev() {
                stack.push((child, depth + 1));
            }
        }
        out
    }

    /// One box as a line of text, like `block <p#intro>`.
    pub(crate) fn describe(&self, layout_box: &LayoutBox, document: &Document) -> String {
        let element = layout_box
            .node
            .and_then(|node| document.node(node).as_element())
            .map(|element| match element.attribute("id") {
                Some(id) => format!("<{}#{}>", element.name(), id),
                None => format!("<{}>", element.name()),
            });
        let mut line = match &layout_box.kind {
            BoxKind::Block => format!("block {}", element.unwrap_or_default()),
            BoxKind::AnonymousBlock if layout_box.style.display == Display::Table => {
                "anonymous table".to_string()
            }
            BoxKind::AnonymousBlock => "anonymous block".to_string(),
            BoxKind::Inline => format!("inline {}", element.unwrap_or_default()),
            BoxKind::Text(text) => format!("text {}", quoted(text)),
            BoxKind::Generated(text) => format!("generated {}", quoted(text)),
            BoxKind::LineBreak => "line break".to_string(),
            BoxKind::Rule => "rule".to_string(),
            BoxKind::Float => format!("float {}", element.unwrap_or_default()),
        };
        if let Some(marker) = &layout_box.marker {
            let _ = write!(line, " marker {marker:?}");
        }
        match layout_box.link.and_then(|link| self.links.get(link)) {
            Some(Target::Link { href, number, .. }) => {
                let _ = write!(line, " link {number} {href:?}");
            }
            Some(Target::Control(_)) => line.push_str(" control"),
            None => {}
        }
        if let Some(image) = &layout_box.image {
            let _ = write!(line, " image {:?}", image.src);
        }
        if layout_box.colspan != 1 {
            let _ = write!(line, " colspan {}", layout_box.colspan);
        }
        if layout_box.rowspan != 1 {
            let _ = write!(line, " rowspan {}", layout_box.rowspan);
        }
        line
    }
}

/// Text in quotes, shortened if it is long.
fn quoted(text: &str) -> String {
    const MAX: usize = 60;
    if text.chars().count() > MAX {
        let short: String = text.chars().take(MAX).collect();
        format!("{short:?}...")
    } else {
        format!("{text:?}")
    }
}

/// Builds the box tree for `document`, using its computed `styles`, with
/// images shown as their `alt` text.
pub fn build_box_tree(document: &Document, styles: &Styles) -> BoxTree {
    build_box_tree_with_images(document, styles, &Images::default())
}

/// As [`build_box_tree`], with images as `images` says.
pub fn build_box_tree_with_images(
    document: &Document,
    styles: &Styles,
    images: &Images,
) -> BoxTree {
    let mut builder = Builder {
        document,
        styles,
        images,
        boxes: Vec::new(),
        links: Vec::new(),
        link_count: 0,
        lists: Vec::new(),
        depth: 0,
    };
    // The root element is the document's first element child.
    let root_element = document
        .node(document.root())
        .children()
        .iter()
        .copied()
        .find(|&child| document.node(child).as_element().is_some());
    let root = root_element
        .map(|element| builder.element(element))
        .and_then(|boxes| boxes.first().copied());
    BoxTree {
        boxes: builder.boxes,
        root,
        links: builder.links,
    }
}

/// What [`Builder::start_element`] made of an element.
enum Start {
    /// Its boxes, complete.
    Done(Vec<BoxId>),
    /// Nothing: its children's boxes go in its parent (`display: contents`).
    Contents,
    /// A box, `new`, whose children are still to come; and whether a list
    /// was started for them, to be ended after.
    Fill { new: BoxId, is_list: bool },
}

/// A list we are inside: the number of its next item. Every list counts
/// its items, whatever its markers; `list-style-type` says how a number
/// is shown, if it is.
/// See <https://www.w3.org/TR/css-lists-3/#list-item-counter>
struct List {
    next: i64,
}

/// Builds the tree. The `'a` is the lifetime of the borrowed document and
/// styles.
struct Builder<'a> {
    document: &'a Document,
    styles: &'a Styles,
    boxes: Vec<LayoutBox>,
    links: Vec<Target>,
    /// How many links (`<a href>`) there have been so far.
    link_count: usize,
    /// The lists we are inside, innermost last.
    lists: Vec<List>,
    /// How many elements deep we are.
    depth: usize,
    /// Whether images are shown, and the sizes of those loaded.
    images: &'a Images,
}

impl Builder<'_> {
    /// Adds a box and returns its address.
    fn add(&mut self, layout_box: LayoutBox) -> BoxId {
        self.boxes.push(layout_box);
        BoxId(self.boxes.len() - 1)
    }

    /// A new box with no marker, link or children.
    fn new_box(&mut self, kind: BoxKind, node: Option<NodeId>, style: ComputedStyle) -> BoxId {
        self.add(LayoutBox {
            kind,
            node,
            style,
            marker: None,
            link: None,
            colspan: 1,
            rowspan: 1,
            children: Vec::new(),
            positioned: Vec::new(),
            image: None,
        })
    }

    /// The boxes for an element, to go in its parent: none if it is not
    /// shown, usually one, and for `display: contents` those of its
    /// children.
    fn element(&mut self, id: NodeId) -> Vec<BoxId> {
        self.depth += 1;
        let boxes = if self.depth > MAX_DEPTH {
            self.flattened(id)
        } else {
            self.element_boxes(id)
        };
        self.depth -= 1;
        boxes
    }

    /// The text inside an element nested too deeply, as text boxes, found
    /// without recursion. Hidden elements are still left out.
    fn flattened(&mut self, id: NodeId) -> Vec<BoxId> {
        let mut boxes = Vec::new();
        let mut stack = vec![id];
        while let Some(node) = stack.pop() {
            match self.document.node(node).data() {
                NodeData::Text(text) => {
                    let parent = self.document.flat_parent(node);
                    if let Some(style) = parent.and_then(|parent| self.styles.get(parent)) {
                        let style = style.clone();
                        boxes.push(self.new_box(BoxKind::Text(text.clone()), Some(node), style));
                    }
                }
                NodeData::Element(_) => {
                    let shown = self.styles.get(node).is_some_and(|style| {
                        style.display != Display::None && style.visibility == Visibility::Visible
                    });
                    if shown {
                        stack.extend(self.document.flat_children(node).iter().rev());
                    }
                }
                _ => {}
            }
        }
        boxes
    }

    /// The boxes for an element that is not nested too deeply.
    ///
    /// This, [`Builder::fill`] and [`Builder::children_boxes`] call each
    /// other for every level of nesting, so they hand their work to
    /// functions that return before the recursion: the less these hold
    /// on the stack, the deeper a page can nest.
    fn element_boxes(&mut self, id: NodeId) -> Vec<BoxId> {
        let document = self.document;
        let Some(element) = document.node(id).as_element() else {
            return Vec::new();
        };
        match self.start_element(id, element) {
            Start::Done(boxes) => boxes,
            Start::Contents => self.children_boxes(id, element),
            Start::Fill { new, is_list } => {
                let kept = self.fill(new, id, element);
                if is_list {
                    self.lists.pop();
                }
                if !kept {
                    return Vec::new();
                }
                self.set_apart_if_hidden(new, id)
            }
        }
    }

    /// Box `new`, for element `id`, with a space before or after it if it
    /// is visually hidden text that we show (see
    /// `ComputedStyle::visually_hidden`) and runs into a word there. Screen
    /// readers read it as words of its own, but pages often put no space
    /// between it and the word beside it (BBC's "By" before a byline's
    /// name), as browsers don't show it.
    fn set_apart_if_hidden(&mut self, new: BoxId, id: NodeId) -> Vec<BoxId> {
        let style = &self.boxes[new.0].style;
        if !(self.boxes[new.0].kind == BoxKind::Inline
            && style.visually_hidden
            && matches!(style.white_space, WhiteSpace::Normal | WhiteSpace::Nowrap))
        {
            return vec![new];
        }
        let style = style.clone();
        let document = self.document;
        let text = document.text_content(id);
        let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        // The text just before and after the element, beside it in its
        // parent.
        let siblings = document
            .node(id)
            .parent()
            .map_or(&[][..], |parent| document.node(parent).children());
        let at = siblings
            .iter()
            .position(|&sibling| sibling == id)
            .unwrap_or(0);
        let before = siblings[..at]
            .iter()
            .rev()
            .map(|&sibling| document.text_content(sibling))
            .find(|text| !text.is_empty())
            .and_then(|text| text.chars().last());
        let after = siblings
            .get(at + 1..)
            .unwrap_or(&[])
            .iter()
            .map(|&sibling| document.text_content(sibling))
            .find(|text| !text.is_empty())
            .and_then(|text| text.chars().next());
        let mut boxes = Vec::new();
        if word(before) && word(text.chars().next()) {
            boxes.push(self.new_box(BoxKind::Text(" ".to_string()), None, style.clone()));
        }
        boxes.push(new);
        if word(text.chars().last()) && word(after) {
            boxes.push(self.new_box(BoxKind::Text(" ".to_string()), None, style));
        }
        boxes
    }

    /// Makes the box for an element, if it has one, but not its children.
    fn start_element(&mut self, id: NodeId, element: &Element) -> Start {
        let Some(style) = self.styles.get(id).cloned() else {
            return Start::Done(Vec::new());
        };
        let name = element.name();
        // Columns (`<col>`) are not boxes; their widths and backgrounds
        // aren't used yet.
        if matches!(
            style.display,
            Display::None | Display::TableColumn | Display::TableColumnGroup
        ) {
            return Start::Done(Vec::new());
        }
        // A hidden element is left out, as if it were `display: none`. CSS
        // keeps its room, but sites hide menus and dropdowns with it, along
        // with `height: 0` and `overflow: hidden`, which we don't support:
        // their room would be a big blank gap. (A child that is made
        // `visible` again is left out too.)
        // See https://www.w3.org/TR/css-display-3/#visibility
        if style.visibility != Visibility::Visible {
            return Start::Done(Vec::new());
        }
        // So is a visually hidden one (see `ComputedStyle::visually_hidden`)
        // that is a link or control, or holds one: skip links, and menus
        // for screen readers, which browsers don't show either. Hidden
        // text is kept: it often says what an icon means, or stands for
        // what we can't draw (the `+` in Wikipedia's "1+1/2", which is
        // set as a small fraction).
        if style.visually_hidden && self.holds_controls(id) {
            return Start::Done(Vec::new());
        }
        // So is an invisible one. Sites lay invisible checkboxes over
        // their menu buttons, to open the menus without JavaScript.
        if style.opacity == 0.0 {
            return Start::Done(Vec::new());
        }
        // So is a menu moved off the screen, until it slides in. (Other
        // transforms aren't applied.)
        if style.translated_away {
            return Start::Done(Vec::new());
        }
        if !element.is_html() {
            // An SVG drawing is an image, drawn from its markup. (With
            // images not shown, it is left out: it has no `alt` text.)
            // MathML is shown as its text.
            if name == "svg" {
                if !self.images.shown {
                    return Start::Done(Vec::new());
                }
                let src = svg_source(self.document, self.styles, id, self.images.screen.as_ref());
                let natural = svg_size(element);
                return Start::Done(self.replaced_boxes(id, Some(src), None, Some(natural), style));
            }
            let inline = self.new_box(BoxKind::Inline, Some(id), style);
            return Start::Fill {
                new: inline,
                is_list: false,
            };
        }
        if not_rendered_yet(name) {
            return Start::Done(Vec::new());
        }

        // Form controls are drawn as text. (A `<button>` shows its content,
        // in brackets.)
        if let Some(control) = self.document.control(id)
            && name != "button"
        {
            return Start::Done(self.control_boxes(id, control, style));
        }

        // Elements that are drawn specially, whatever their `display`.
        match name {
            "br" => return Start::Done(vec![self.new_box(BoxKind::LineBreak, Some(id), style)]),
            "hr" => return Start::Done(vec![self.new_box(BoxKind::Rule, Some(id), style)]),
            "img" => return Start::Done(self.image_boxes(id, element, style)),
            _ => {}
        }

        if style.display == Display::Contents {
            // No box of its own: its children go in its parent.
            // See https://www.w3.org/TR/css-display-3/#box-generation
            return Start::Contents;
        }

        let kind = if style.float != Float::None {
            BoxKind::Float
        } else if is_block_level(style.display) {
            BoxKind::Block
        } else {
            // Inline, and for now the atomic inlines (`inline-block`...).
            BoxKind::Inline
        };
        let new = self.new_box(kind, Some(id), style.clone());

        if matches!(name, "td" | "th") {
            self.set_spans(new, element);
        }
        if name == "label" {
            self.add_label(new, id, element);
        }

        // A `<summary>` is a list item only to show a disclosure triangle,
        // which we do not draw yet.
        if style.display == Display::ListItem && name != "summary" {
            // `<li value="5">` is number 5, and those after it count on.
            let value = element
                .attribute("value")
                .and_then(|value| value.trim().parse::<i64>().ok());
            let number = match self.lists.last_mut() {
                Some(list) => {
                    let number = value.unwrap_or(list.next);
                    list.next = number.saturating_add(1);
                    number
                }
                None => value.unwrap_or(1),
            };
            self.boxes[new.0].marker = style.list_style_type.marker(number);
        }

        // The list its children are in, until it is popped.
        let list = match name {
            "ol" => Some(List {
                // `<ol start="5">` starts counting at 5. A bad value means 1.
                next: element
                    .attribute("start")
                    .and_then(|start| start.trim().parse().ok())
                    .unwrap_or(1),
            }),
            "ul" | "menu" | "dir" => Some(List { next: 1 }),
            _ => None,
        };
        let is_list = list.is_some();
        if let Some(list) = list {
            self.lists.push(list);
        }
        Start::Fill { new, is_list }
    }

    /// The box for image `element`, with style `style`: the image, if
    /// images are shown and its size is known, and otherwise its `alt`
    /// text, if it has any. An emoji image is its emoji (see [`emoji`]).
    fn image_boxes(&mut self, id: NodeId, element: &Element, style: ComputedStyle) -> Vec<BoxId> {
        if let Some(emoji) = emoji(element) {
            return self.replaced_boxes(id, None, Some(emoji.to_string()), None, style);
        }
        let src = element
            .attribute("src")
            .map(str::trim)
            .filter(|src| !src.is_empty())
            .map(str::to_string);
        let alt = element
            .attribute("alt")
            .filter(|alt| !alt.is_empty())
            .map(str::to_string);
        self.replaced_boxes(id, src, alt, None, style)
    }

    /// The boxes for element `id`, an image from `src`: the image, or
    /// until it has loaded (or if images aren't shown), its `alt` text.
    /// `natural` is the size it asks for before it has loaded, if it
    /// says.
    fn replaced_boxes(
        &mut self,
        id: NodeId,
        src: Option<String>,
        alt: Option<String>,
        natural: Option<(f32, f32)>,
        mut style: ComputedStyle,
    ) -> Vec<BoxId> {
        let image = src
            .filter(|src| self.images.shown && !self.images.failed.contains(src))
            .map(|src| ImageBox {
                size: image_size(&style, self.images.sizes.get(&src).copied().or(natural)),
                src,
            });
        let floats = style.float != Float::None;
        if let Some(image) = image.clone()
            && let Some((width, height)) = image.size
        {
            // Too small to draw in a cell: a spacer, or a page counting
            // its visitors.
            if width < CELL_WIDTH / 2.0 || height < LINE_HEIGHT / 2.0 {
                return Vec::new();
            }
            let kind = if floats {
                BoxKind::Float
            } else if image.fits_in_a_line() && !is_block_level(style.display) {
                BoxKind::Inline
            } else {
                // Taller than a line: a block of its own.
                BoxKind::Block
            };
            if style.width == LengthPercentageAuto::Auto {
                style.width = LengthPercentageAuto::Px(width);
            }
            let new = self.new_box(kind.clone(), Some(id), style.clone());
            if kind == BoxKind::Inline {
                // Room in the line, which the image is drawn over.
                let room = self.generated(&"\u{a0}".repeat(image.columns()), style);
                self.boxes[new.0].children.push(room);
            }
            self.boxes[new.0].image = Some(image);
            return vec![new];
        }

        // Its `alt` text: until it has loaded, or if images aren't shown.
        if alt.is_none() && image.is_none() {
            return Vec::new();
        }
        let kind = if floats {
            BoxKind::Float
        } else {
            BoxKind::Inline
        };
        let new = self.new_box(kind, Some(id), style.clone());
        if let Some(alt) = alt {
            let text = self.new_box(BoxKind::Text(alt), None, style);
            self.boxes[new.0].children.push(text);
        }
        self.boxes[new.0].image = image;
        vec![new]
    }

    /// Sets how many columns and rows the box `new` of a `<td>` or `<th>`
    /// spans. (A function of its own, as `element_boxes` is on the path of
    /// recursion: the less it holds, the deeper the page can nest.)
    /// See <https://html.spec.whatwg.org/multipage/tables.html#attributes-common-to-td-and-th-elements>
    fn set_spans(&mut self, new: BoxId, element: &Element) {
        let span = |name: &str| {
            element
                .attribute(name)
                .and_then(|value| value.trim().parse::<usize>().ok())
        };
        self.boxes[new.0].colspan = span("colspan").unwrap_or(1).clamp(1, 1000);
        self.boxes[new.0].rowspan = span("rowspan").unwrap_or(1).min(65534);
    }

    /// Whether element `id` is, or holds, a link or form control.
    fn holds_controls(&self, id: NodeId) -> bool {
        let document = self.document;
        let mut stack = vec![id];
        while let Some(node) = stack.pop() {
            if let Some(element) = document.node(node).as_element() {
                let control = match element.name() {
                    "a" => element.attribute("href").is_some(),
                    "button" | "input" | "select" | "textarea" => true,
                    _ => false,
                };
                if control && element.is_html() {
                    return true;
                }
            }
            stack.extend(document.flat_children(node).iter());
        }
        false
    }

    /// Fills in the children of box `new`, made for `element`. Returns
    /// false if the box is to be left out: a button that shows nothing,
    /// when images aren't shown (see [`Builder::keep_button`]).
    fn fill(&mut self, new: BoxId, id: NodeId, element: &Element) -> bool {
        let mut children = self.link_number(new, id, element);
        let number = children.first().copied();
        // The marks made here: those before the content (the number, `[`),
        // and after it (`]`).
        let mut before = children.clone();
        let mut after = Vec::new();
        let button = element.name() == "button" && element.is_html();
        if button {
            self.add_control(new, id);
            let open = self.text_in(new, "[");
            children.push(open);
            before.push(open);
        }
        children.extend(self.pseudo_box(new, element, true));
        children.extend(self.children_boxes(id, element));
        children.extend(self.pseudo_box(new, element, false));
        if button {
            let close = self.text_in(new, "]");
            children.push(close);
            after.push(close);
            if !self.keep_button(new, id, element, &mut children) {
                return false;
            }
        }
        if !before.is_empty() || !after.is_empty() {
            before.retain(|mark| children.contains(mark));
            self.marks_into_items(new, &mut children, &before, &after);
        }
        // Unless it went into an item above.
        if let Some(number) = number
            && children.first() == Some(&number)
        {
            self.drop_hidden_link(new, id, &mut children);
            self.number_into_block(&mut children);
        }
        self.finish(new, children);
        true
    }

    /// Takes back the number of link box `new`, made for element `id`,
    /// whose `children` start with the number `link_number` gave it (call
    /// this only if it gave one), if the page hid all that
    /// is in the link: it has content, but none of it is shown, like a
    /// heading's permalink icon kept hidden until it is hovered. Browsers
    /// show nothing there, so there is nothing to number or select. A link
    /// with no content at all keeps its number, as its stylesheet may draw
    /// it with a background image, which Termantula doesn't draw.
    fn drop_hidden_link(&mut self, new: BoxId, id: NodeId, children: &mut Vec<BoxId>) {
        let Some(index) = self.boxes[new.0].link else {
            return;
        };
        // Only the last link noted can be taken back. Nothing in a link
        // whose content is all hidden notes another, so it is the last.
        let last_numbered = matches!(
            self.links.last(),
            Some(Target::Link { number, .. }) if *number == self.link_count
        );
        if index + 1 != self.links.len() || !last_numbered || children.is_empty() {
            return;
        }
        let document = self.document;
        let has_content = document.flat_children(id).iter().any(|&child| {
            let node = document.node(child);
            node.as_element().is_some()
                || node.as_text().is_some_and(|text| !text.trim().is_empty())
        });
        if !has_content || self.shows_something(&children[1..]) {
            return;
        }
        self.links.pop();
        self.link_count -= 1;
        self.boxes[new.0].link = None;
        children.remove(0);
    }

    /// Whether `boxes`, or what they hold, show anything: text other than
    /// spaces, an image, or a rule.
    fn shows_something(&self, boxes: &[BoxId]) -> bool {
        let mut stack: Vec<BoxId> = boxes.to_vec();
        while let Some(id) = stack.pop() {
            let layout_box = &self.boxes[id.0];
            let shown = match &layout_box.kind {
                BoxKind::Text(text) | BoxKind::Generated(text) => !text.trim().is_empty(),
                BoxKind::Rule => true,
                _ => layout_box.image.is_some(),
            };
            if shown {
                return true;
            }
            stack.extend(layout_box.children.iter());
            stack.extend(layout_box.positioned.iter().map(|&(_, child)| child));
        }
        false
    }

    /// The box of the `::before` (`before`) or `::after` of `element`, whose
    /// box is `parent`, if it has one: its `content` as text, in its style.
    /// Characters from fonts' private areas (icon fonts draw pictures
    /// there) are left out; one that is absolutely positioned is too, as
    /// it is nearly always a decoration. Replaced elements such as images
    /// and form fields have none, as in browsers. One with no text has no
    /// box, unless it is a flex or grid item, which takes its room.
    /// See <https://www.w3.org/TR/css-pseudo-4/#generated-content>
    fn pseudo_box(&mut self, parent: BoxId, element: &Element, before: bool) -> Option<BoxId> {
        let parent_style = &self.boxes[parent.0].style;
        let pseudo = if before {
            parent_style.before.as_deref()
        } else {
            parent_style.after.as_deref()
        }?;
        if pseudo.visibility != Visibility::Visible
            || pseudo.opacity == 0.0
            || pseudo.position.is_out_of_flow()
            || !element.is_html()
            || matches!(
                element.name(),
                "img"
                    | "input"
                    | "textarea"
                    | "select"
                    | "br"
                    | "wbr"
                    | "iframe"
                    | "video"
                    | "audio"
                    | "canvas"
                    | "embed"
                    | "object"
                    | "meter"
                    | "progress"
            )
        {
            return None;
        }
        let mut text = String::new();
        for part in pseudo.content.as_deref().unwrap_or_default() {
            match part {
                ContentPart::Text(part) => text.push_str(part),
                ContentPart::Attribute(name) => {
                    text.push_str(element.attribute(name).unwrap_or(""))
                }
                ContentPart::OpenQuote => text.push('“'),
                ContentPart::CloseQuote => text.push('”'),
            }
        }
        text.retain(|ch| !is_private_use(ch));
        let mut style = pseudo.clone();
        style.before = None;
        style.after = None;
        if text.is_empty() {
            // Nothing to show, but an item of a flex or grid container
            // still takes its room: MDN's breadcrumb separators, drawn
            // with a mask image between the items.
            let in_flex_or_grid = matches!(
                self.boxes[parent.0].style.display,
                Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
            );
            if !in_flex_or_grid || style.display == Display::None {
                return None;
            }
            return Some(self.new_box(BoxKind::Block, None, style));
        }
        let kind = if is_block_level(style.display) {
            BoxKind::Block
        } else {
            BoxKind::Inline
        };
        let text = self.generated(&text, style.clone());
        let new = self.new_box(kind, None, style);
        self.finish(new, vec![text]);
        Some(new)
    }

    /// A box of generated `text`, in the style of box `parent`.
    fn text_in(&mut self, parent: BoxId, text: &str) -> BoxId {
        let style = self.boxes[parent.0].style.clone();
        self.generated(text, style)
    }

    /// For a link, notes it, and returns the box of its number (`[n]`),
    /// which goes before its text.
    fn link_number(&mut self, new: BoxId, node: NodeId, element: &Element) -> Vec<BoxId> {
        if element.name() == "a"
            && let Some(href) = element.attribute("href")
        {
            self.link_count += 1;
            self.links.push(Target::Link {
                node,
                href: href.trim().to_string(),
                number: self.link_count,
            });
            self.boxes[new.0].link = Some(self.links.len() - 1);
            let number = format!("[{}]", self.link_count);
            let style = self.boxes[new.0].style.clone();
            return vec![self.new_box(BoxKind::Generated(number), None, style)];
        }
        Vec::new()
    }

    /// Moves the marks a link or button `new` puts around its content,
    /// `before` it (its number, `[`) and `after` it (`]`), into the first and
    /// last of its `children` that show text, if it is a flex or grid
    /// container. Its children are then its items, side by side or in a
    /// column, such as an icon above a label: a mark of its own would be an
    /// item of its own, on a line of its own, rather than beside the label.
    fn marks_into_items(
        &mut self,
        new: BoxId,
        children: &mut Vec<BoxId>,
        before: &[BoxId],
        after: &[BoxId],
    ) {
        let display = self.boxes[new.0].style.display;
        if !matches!(
            display,
            Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
        ) {
            return;
        }
        let marks = |child: &BoxId| before.contains(child) || after.contains(child);
        let with_text: Vec<BoxId> = children
            .iter()
            .copied()
            .filter(|child| {
                !marks(child) && (self.text_among(&[*child]).0 || self.has_generated_text(*child))
            })
            .collect();
        let (Some(&first), Some(&last)) = (with_text.first(), with_text.last()) else {
            return;
        };
        children.retain(|child| !marks(child));
        // Into a box that holds others; beside text that is an item itself,
        // as that goes in one anonymous item with what is beside it.
        if self.holds_inline_content(first) {
            let first = self.innermost(first, true);
            self.trim_edge(first, true);
            self.boxes[first.0]
                .children
                .splice(0..0, before.iter().copied());
        } else if let Some(at) = children.iter().position(|&child| child == first) {
            children.splice(at..at, before.iter().copied());
        }
        if self.holds_inline_content(last) {
            let last = self.innermost(last, false);
            self.trim_edge(last, false);
            self.boxes[last.0].children.extend(after.iter().copied());
        } else if let Some(at) = children.iter().position(|&child| child == last) {
            children.splice(at + 1..at + 1, after.iter().copied());
        }
    }

    /// Takes away the spaces at the start (`first`) or end of what box `id`
    /// holds, where they collapse (`white-space: normal`), down through its
    /// inline boxes, so that a mark put there is beside its text, as the
    /// spaces would have gone at the start or end of a line.
    fn trim_edge(&mut self, id: BoxId, first: bool) {
        let mut parent = id;
        loop {
            let children = &self.boxes[parent.0].children;
            let edge = if first {
                children.first()
            } else {
                children.last()
            };
            let Some(&edge) = edge else {
                return;
            };
            let edge_box = &mut self.boxes[edge.0];
            let collapses = matches!(
                edge_box.style.white_space,
                WhiteSpace::Normal | WhiteSpace::Nowrap
            );
            match &mut edge_box.kind {
                BoxKind::Text(text) if collapses => {
                    let space = |ch: char| matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{c}');
                    let trimmed = if first {
                        text.trim_start_matches(space)
                    } else {
                        text.trim_end_matches(space)
                    };
                    if !trimmed.is_empty() {
                        *text = trimmed.to_string();
                        return;
                    }
                    // Only spaces: it goes, and the next is looked at.
                    let children = &mut self.boxes[parent.0].children;
                    if first {
                        children.remove(0);
                    } else {
                        children.pop();
                    }
                }
                BoxKind::Inline => parent = edge,
                _ => return,
            }
        }
    }

    /// Whether box `id`, or a box in it, is text that the stylesheet put
    /// there (`::before`, `::after`).
    fn has_generated_text(&self, id: BoxId) -> bool {
        // A list to visit rather than recursion, for deeply nested pages.
        let mut stack = vec![id];
        while let Some(id) = stack.pop() {
            let layout_box = &self.boxes[id.0];
            if matches!(&layout_box.kind, BoxKind::Generated(text) if !text.trim().is_empty()) {
                return true;
            }
            stack.extend(layout_box.children.iter().copied());
        }
        false
    }

    /// Whether `id` is a box that holds others, so marks can go in it: a
    /// block or an inline box, not text.
    fn holds_inline_content(&self, id: BoxId) -> bool {
        matches!(
            self.boxes[id.0].kind,
            BoxKind::Block | BoxKind::AnonymousBlock | BoxKind::Inline
        )
    }

    /// The box whose line is `item`'s first (`first`) or last line of text:
    /// it, or the first or last of its blocks that shows text, and so on,
    /// down to one holding inline content. Blocks without text, such as an
    /// icon above a label, are passed over.
    fn innermost(&self, item: BoxId, first: bool) -> BoxId {
        let mut target = item;
        loop {
            let children = &self.boxes[target.0].children;
            let edge = if first {
                children.first()
            } else {
                children.last()
            };
            if !edge.is_some_and(|&child| self.boxes[child.0].kind.is_block_level()) {
                return target;
            }
            let shows_text = |child: &&BoxId| {
                self.boxes[child.0].kind.is_block_level()
                    && (self.text_among(&[**child]).0 || self.has_generated_text(**child))
            };
            let next = if first {
                children.iter().find(shows_text)
            } else {
                children.iter().rev().find(shows_text)
            };
            match next {
                Some(&child) => target = child,
                None => return target,
            }
        }
    }

    /// Moves a link's number, the first of its `children`, to the start of
    /// the first line of the block the link starts with, if it starts with
    /// one that holds text: Wikipedia's contents, `<a><div>Overview</div></a>`.
    /// The number would otherwise be on a line of its own, above the text.
    fn number_into_block(&mut self, children: &mut Vec<BoxId>) {
        let Some(&number) = children.first() else {
            return;
        };
        if !matches!(self.boxes[number.0].kind, BoxKind::Generated(_)) {
            return;
        }
        let Some(&first) = children[1..]
            .iter()
            .find(|&&child| !self.is_collapsible_space(child))
        else {
            return;
        };
        let mut target = first;
        loop {
            let layout_box = &self.boxes[target.0];
            let flow_block = layout_box.kind == BoxKind::AnonymousBlock
                || (layout_box.kind == BoxKind::Block
                    && layout_box.node.is_some()
                    && layout_box.style.display == Display::Block
                    && !layout_box.style.position.is_out_of_flow());
            if !flow_block {
                return;
            }
            match layout_box.children.first() {
                // Its first child is a block too: the first line is in that.
                Some(&child) if self.boxes[child.0].kind.is_block_level() => target = child,
                Some(_) => break,
                None => return,
            }
        }
        // Not into an icon, where the number would wrap in its few pixels.
        if !self.text_among(&[target]).0 {
            return;
        }
        children.remove(0);
        // Spaces at the start of a line go, so they would not stay after
        // the number.
        let mut held = std::mem::take(&mut self.boxes[target.0].children);
        while held
            .first()
            .is_some_and(|&child| self.is_collapsible_space(child))
        {
            held.remove(0);
        }
        held.insert(0, number);
        self.boxes[target.0].children = held;
    }

    /// Whether `boxes` and what they hold have text that is shown, and
    /// text that is visually hidden (see `ComputedStyle::visually_hidden`),
    /// spaces aside. Link numbers and other generated text don't count.
    fn text_among(&self, boxes: &[BoxId]) -> (bool, bool) {
        let (mut shown, mut hidden) = (false, false);
        let mut stack: Vec<(BoxId, bool)> = boxes.iter().map(|&id| (id, false)).collect();
        while let Some((id, in_hidden)) = stack.pop() {
            let layout_box = &self.boxes[id.0];
            let in_hidden =
                in_hidden || (layout_box.node.is_some() && layout_box.style.visually_hidden);
            if let BoxKind::Text(text) = &layout_box.kind
                && !text.trim().is_empty()
            {
                if in_hidden {
                    hidden = true;
                } else {
                    shown = true;
                }
            }
            stack.extend(layout_box.children.iter().map(|&child| (child, in_hidden)));
            stack.extend(
                layout_box
                    .positioned
                    .iter()
                    .map(|&(_, child)| (child, in_hidden)),
            );
        }
        (shown, hidden)
    }

    /// Gives box `new` its `children`, in anonymous boxes where needed.
    fn finish(&mut self, new: BoxId, children: Vec<BoxId>) {
        // A box whose only text is a label for screen readers, with a
        // width set, is nearly always sized for an icon (a background
        // image) that the label names: Lobsters' logo. We show the label
        // in the icon's place, so the box is as wide as the label needs,
        // as an image shows its `alt` text.
        if self.boxes[new.0].node.is_some()
            && self.boxes[new.0].style.width != LengthPercentageAuto::Auto
            && self.text_among(&children) == (false, true)
        {
            self.boxes[new.0].style.width = LengthPercentageAuto::Auto;
        }
        let style = self.boxes[new.0].style.clone();
        let children = self.take_positioned(new, children);
        let children =
            if self.boxes[new.0].kind == BoxKind::Inline && style.display == Display::InlineBlock {
                self.floats_into_line(children, &style)
            } else {
                children
            };
        let children = self.wrap_table_parts(children, &style);

        // An inline box that holds blocks is treated as a block. (CSS
        // splits it around the blocks instead; that comes later.)
        if self.boxes[new.0].kind == BoxKind::Inline
            && children
                .iter()
                .any(|&child| self.boxes[child.0].kind.is_block_level())
        {
            self.boxes[new.0].kind = BoxKind::Block;
        }

        let children = if self.boxes[new.0].kind == BoxKind::Inline {
            children
        } else if matches!(style.display, Display::Flex | Display::Grid) {
            self.flex_items(children, &style)
        } else {
            self.wrap_inline_runs(children, &style)
        };
        self.boxes[new.0].children = children;
    }

    /// Takes the absolutely positioned boxes out of `children`, the
    /// children of box `new`, into its [`LayoutBox::positioned`], with
    /// those that its inline children hold. Returns the rest.
    fn take_positioned(&mut self, new: BoxId, children: Vec<BoxId>) -> Vec<BoxId> {
        let mut in_flow: Vec<BoxId> = Vec::with_capacity(children.len());
        let mut positioned = std::mem::take(&mut self.boxes[new.0].positioned);
        for child in children {
            let child_box = &mut self.boxes[child.0];
            let is_element = matches!(
                child_box.kind,
                BoxKind::Block | BoxKind::Inline | BoxKind::Float
            ) && child_box.node.is_some();
            if is_element && child_box.style.position.is_out_of_flow() {
                positioned.push((in_flow.last().copied(), child));
                continue;
            }
            if child_box.kind == BoxKind::Inline {
                let held = std::mem::take(&mut child_box.positioned);
                let after = in_flow.last().copied();
                positioned.extend(held.into_iter().map(|(_, id)| (after, id)));
            }
            in_flow.push(child);
        }
        self.boxes[new.0].positioned = positioned;
        in_flow
    }

    /// The boxes for an element's children. A closed `<details>` shows only
    /// its `<summary>`.
    fn children_boxes(&mut self, id: NodeId, element: &Element) -> Vec<BoxId> {
        let closed_details = element.name() == "details" && element.attribute("open").is_none();
        let document = self.document;
        let mut boxes = Vec::new();
        // Those in the flat tree: a shadow host shows its shadow tree, and
        // a slot what is assigned to it.
        for &child in document.flat_children(id).iter() {
            match document.node(child).data() {
                NodeData::Text(text) if !closed_details => {
                    boxes.extend(self.text_box(text, child, id));
                }
                NodeData::Element(child_element) => {
                    // See https://html.spec.whatwg.org/multipage/interactive-elements.html#the-details-element
                    if closed_details && child_element.name() != "summary" {
                        continue;
                    }
                    boxes.extend(self.element(child));
                }
                // Comments and doctypes are not shown.
                _ => {}
            }
        }
        boxes
    }

    /// The box for text node `node`, in element `parent`.
    fn text_box(&mut self, text: &str, node: NodeId, parent: NodeId) -> Option<BoxId> {
        let style = self.styles.get(parent)?.clone();
        Some(self.new_box(BoxKind::Text(text.to_string()), Some(node), style))
    }

    /// Wraps each run of table parts (rows, cells, row groups) that are
    /// not inside a table, such as `<div style="display: table-cell">`s,
    /// in an anonymous table, as CSS does. (Parts that are inside a table
    /// but missing a row, say, are dealt with by table layout.)
    /// See <https://www.w3.org/TR/CSS2/tables.html#anonymous-boxes>
    fn wrap_table_parts(&mut self, children: Vec<BoxId>, parent: &ComputedStyle) -> Vec<BoxId> {
        if is_table_part(parent.display) || parent.display == Display::Table {
            return children;
        }
        if !children
            .iter()
            .any(|&child| is_table_part(self.boxes[child.0].style.display))
        {
            return children;
        }
        let mut result = Vec::new();
        let mut run: Vec<BoxId> = Vec::new();
        for child in children {
            // (Text boxes have their parent's style, so look only at
            // element boxes.)
            let in_run = !matches!(
                self.boxes[child.0].kind,
                BoxKind::Text(_) | BoxKind::Generated(_)
            ) && is_table_part(self.boxes[child.0].style.display);
            if in_run || (!run.is_empty() && self.is_collapsible_space(child)) {
                run.push(child);
                continue;
            }
            self.end_table_run(&mut run, &mut result, parent);
            result.push(child);
        }
        self.end_table_run(&mut run, &mut result, parent);
        result
    }

    /// Wraps `run` in an anonymous table, added to `result`. Spaces at the
    /// end of the run are left outside it.
    fn end_table_run(
        &mut self,
        run: &mut Vec<BoxId>,
        result: &mut Vec<BoxId>,
        parent: &ComputedStyle,
    ) {
        let mut run = std::mem::take(run);
        let mut after = Vec::new();
        while run
            .last()
            .is_some_and(|&last| self.is_collapsible_space(last))
        {
            after.extend(run.pop());
        }
        if !run.is_empty() {
            let style = ComputedStyle {
                display: Display::Table,
                ..anonymous_style(parent)
            };
            let table = self.new_box(BoxKind::AnonymousBlock, None, style.clone());
            let children = self.wrap_inline_runs(run, &style);
            self.boxes[table.0].children = children;
            result.push(table);
        }
        result.extend(after.into_iter().rev());
    }

    /// Puts the floats among `children`, the children of an inline-block
    /// in `style`, into its line: a left float at the start of its text
    /// and a right one at the end, each set apart by a space. We flow an
    /// inline-block as inline, so a float in it would otherwise go to the
    /// edge of the whole line, not of the inline-block, as in browsers.
    /// Only floats that hold no blocks are moved.
    fn floats_into_line(&mut self, children: Vec<BoxId>, style: &ComputedStyle) -> Vec<BoxId> {
        let mut left = Vec::new();
        let mut middle = Vec::new();
        let mut right = Vec::new();
        for child in children {
            let layout_box = &self.boxes[child.0];
            let movable = layout_box.kind == BoxKind::Float
                && !layout_box
                    .children
                    .iter()
                    .any(|&inner| self.boxes[inner.0].kind.is_block_level());
            if !movable {
                middle.push(child);
                continue;
            }
            let side = layout_box.style.float;
            self.boxes[child.0].kind = BoxKind::Inline;
            let space = self.new_box(BoxKind::Text(" ".to_string()), None, style.clone());
            if side == Float::Right {
                right.extend([space, child]);
            } else {
                left.extend([child, space]);
            }
        }
        if left.is_empty() && right.is_empty() {
            return middle;
        }
        left.extend(middle);
        left.extend(right);
        left
    }

    /// If `children` mixes block-level and inline-level boxes, wraps each
    /// run of inline-level boxes in an anonymous block box, so that a block
    /// holds either only blocks or only inline content. Runs that are only
    /// spaces between blocks are dropped.
    /// See <https://www.w3.org/TR/CSS2/visuren.html#anonymous-block-level>
    fn wrap_inline_runs(&mut self, children: Vec<BoxId>, parent: &ComputedStyle) -> Vec<BoxId> {
        let any_blocks = children
            .iter()
            .any(|&child| self.boxes[child.0].kind.is_block_level());
        if !any_blocks {
            return children;
        }
        let mut result = Vec::new();
        let mut run: Vec<BoxId> = Vec::new();
        for child in children {
            if self.boxes[child.0].kind.is_block_level() {
                self.end_run(&mut run, &mut result, parent);
                result.push(child);
            } else {
                run.push(child);
            }
        }
        self.end_run(&mut run, &mut result, parent);
        result
    }

    /// Makes the children of a flex or grid container into its items: each
    /// element becomes block-level, and each run of text between them is wrapped in
    /// an anonymous block, unless it is only spaces.
    /// See <https://www.w3.org/TR/css-flexbox-1/#flex-items> and
    /// <https://www.w3.org/TR/css-grid-1/#grid-items>
    fn flex_items(&mut self, mut children: Vec<BoxId>, parent: &ComputedStyle) -> Vec<BoxId> {
        // A link's number (`[3]`) would be an item of its own, beside the
        // link's text rather than before it, so it goes into the first
        // item instead, if that holds text.
        // (Spaces between them would go anyway, as items can't start
        // with a space.)
        if children
            .first()
            .is_some_and(|&number| matches!(self.boxes[number.0].kind, BoxKind::Generated(_)))
        {
            while children.len() > 1 && self.is_collapsible_space(children[1]) {
                children.remove(1);
            }
        }
        if let [number, first, ..] = children[..]
            && matches!(self.boxes[number.0].kind, BoxKind::Generated(_))
            && self.boxes[first.0].node.is_some()
            // Not into an icon (BBC's "More" button): the number would
            // wrap in its few pixels. It is then an item of its own.
            && self.text_among(&[first]).0
            && !self.boxes[first.0]
                .children
                .iter()
                .any(|&child| self.boxes[child.0].kind.is_block_level())
            && !matches!(
                self.boxes[first.0].kind,
                BoxKind::Text(_) | BoxKind::Rule | BoxKind::LineBreak
            )
        {
            self.boxes[first.0].children.insert(0, number);
            children.remove(0);
        }
        let mut result = Vec::new();
        let mut run: Vec<BoxId> = Vec::new();
        for child in children {
            let layout_box = &mut self.boxes[child.0];
            // (A floated item doesn't float.)
            let element = layout_box.node.is_some()
                && matches!(layout_box.kind, BoxKind::Inline | BoxKind::Float);
            if element {
                // "Blockified": an inline element is laid out as a block.
                layout_box.kind = BoxKind::Block;
            }
            // A list item's marker would hang outside it, over the item
            // before. Lists laid out as rows are menus, nearly always with
            // `list-style: none` (which we don't read yet), so markers go.
            layout_box.marker = None;
            if layout_box.kind.is_block_level() {
                self.end_run(&mut run, &mut result, parent);
                result.push(child);
            } else {
                run.push(child);
            }
        }
        self.end_run(&mut run, &mut result, parent);
        result
    }

    /// Wraps `run` in an anonymous block, added to `result`, unless it is
    /// only collapsible spaces.
    fn end_run(&mut self, run: &mut Vec<BoxId>, result: &mut Vec<BoxId>, parent: &ComputedStyle) {
        let run = std::mem::take(run);
        if run.iter().all(|&child| self.is_collapsible_space(child)) {
            return;
        }
        let style = anonymous_style(parent);
        let anonymous = self.new_box(BoxKind::AnonymousBlock, None, style);
        self.boxes[anonymous.0].children = run;
        result.push(anonymous);
    }

    /// Whether a box is text made only of spaces that collapse away.
    fn is_collapsible_space(&self, id: BoxId) -> bool {
        let layout_box = &self.boxes[id.0];
        match &layout_box.kind {
            BoxKind::Text(text) => {
                matches!(
                    layout_box.style.white_space,
                    WhiteSpace::Normal | WhiteSpace::Nowrap
                ) && text
                    .chars()
                    .all(|ch| matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{c}'))
            }
            _ => false,
        }
    }
}

/// The style of an anonymous box in a box with style `parent`: inherited
/// properties come from the parent, the others are initial.
/// See <https://www.w3.org/TR/CSS2/visuren.html#anonymous>
fn anonymous_style(parent: &ComputedStyle) -> ComputedStyle {
    ComputedStyle {
        display: Display::Block,
        white_space: parent.white_space,
        color: parent.color,
        font_weight: parent.font_weight,
        font_style: parent.font_style,
        text_align: parent.text_align,
        ..ComputedStyle::INITIAL
    }
}

/// HTML elements we cannot show yet, though CSS does not hide them: form
/// fields that hold text (forms come in milestone 3), frames, and the
/// sources of audio and video.
fn not_rendered_yet(name: &str) -> bool {
    matches!(name, "iframe" | "source" | "track")
}

/// Whether a `display` value makes a block-level box: one that starts on a
/// new line, and ends the line after it.
/// Whether `ch` is in one of Unicode's private use areas, where icon fonts
/// put their pictures.
fn is_private_use(ch: char) -> bool {
    matches!(ch, '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..='\u{FFFFD}' | '\u{100000}'..='\u{10FFFD}')
}

/// The emoji that image `element` stands for, if the page marks it as one
/// (`class="emoji"`, as Discourse and GitHub do) and its `alt` text is an
/// emoji's shortcode, such as `:slight_smile:`. A terminal shows the
/// character better than a picture a cell or two wide. (Sites' own emoji,
/// such as a forum's mascot, have codes of their own: they stay images.)
fn emoji(element: &Element) -> Option<&'static str> {
    let marked = element
        .attribute("class")
        .is_some_and(|class| class.split_ascii_whitespace().any(|name| name == "emoji"));
    if !marked {
        return None;
    }
    let code = element
        .attribute("alt")?
        .trim()
        .strip_prefix(':')?
        .strip_suffix(':')?;
    emoji_by_code(code)
}

/// Discourse's names for emoji that have other names in GitHub's list and
/// in Unicode's. (`:)` makes `slight_smile`.)
const EMOJI_ALIASES: [(&str, &str); 2] = [
    ("slight_smile", "slightly_smiling_face"),
    ("slight_frown", "slightly_frowning_face"),
];

/// The emoji with shortcode `code`: GitHub's (`+1`, `tada`), or Unicode's
/// name for it in lower case, with `_` between words (`grinning_face`, and
/// `germany` for its flag), as Discourse's newer codes are.
fn emoji_by_code(code: &str) -> Option<&'static str> {
    let code = EMOJI_ALIASES
        .iter()
        .find(|(alias, _)| *alias == code)
        .map_or(code, |(_, name)| name);
    if let Some(emoji) = emojis::get_by_shortcode(code) {
        return Some(emoji.as_str());
    }
    let flag = format!("flag_{code}");
    emojis::iter()
        .find(|emoji| {
            let name = name_as_code(emoji.name());
            name == code || name == flag
        })
        .map(|emoji| emoji.as_str())
}

/// An emoji's Unicode name (`flag: Côte d’Ivoire`) as a code: lower case,
/// with `_` for each run of other characters than letters and digits
/// (`flag_côte_d_ivoire`).
fn name_as_code(name: &str) -> String {
    let mut code = String::new();
    for ch in name.chars().flat_map(char::to_lowercase) {
        if ch.is_alphanumeric() {
            code.push(ch);
        } else if !code.is_empty() && !code.ends_with('_') {
            code.push('_');
        }
    }
    code.trim_end_matches('_').to_string()
}

pub(crate) fn is_block_level(display: Display) -> bool {
    matches!(
        display,
        Display::Block
            | Display::FlowRoot
            | Display::ListItem
            | Display::Flex
            | Display::Grid
            | Display::Table
            // An inline table should sit in a line of text; for now it is
            // a block.
            | Display::InlineTable
            | Display::TableCell
            | Display::TableRowGroup
            | Display::TableHeaderGroup
            | Display::TableFooterGroup
            | Display::TableRow
            | Display::TableCaption
    )
}

/// Whether a `display` value is part of a table (but not a table itself).
pub(crate) fn is_table_part(display: Display) -> bool {
    matches!(
        display,
        Display::TableRowGroup
            | Display::TableHeaderGroup
            | Display::TableFooterGroup
            | Display::TableRow
            | Display::TableCell
            | Display::TableCaption
    )
}
