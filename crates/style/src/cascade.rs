//! The cascade: deciding which declarations apply to each element, and
//! working out every element's computed style.
//!
//! See <https://www.w3.org/TR/css-cascade-4/>

use std::collections::HashMap;
use std::rc::Rc;

use dom::{Document, NodeData, NodeId};

use crate::custom::{self, CustomProperties};
use crate::flex::FlexStyle;
use crate::grid::GridStyle;
use crate::index::{AncestorKeys, Entry, SelectorIndex};
use crate::selector::PseudoClass;

use crate::{
    BorderStyle, BoxSizing, CaptionSide, Clear, Color, ContentPart, CssWideKeyword, Declaration,
    Display, Float, FontStyle, FontWeight, LayerPath, LengthPercentage, LengthPercentageAuto,
    ListStyleType, MEDIUM_BORDER, Overflow, Paint, Position, Property, Rgba, Rule, Specificity,
    Stylesheet, TRANSPARENT, TextAlign, TextDecorationLine, Translation, UserSelect, Value,
    VerticalAlign, Viewport, Visibility, WhiteSpace, parse_declarations,
};

/// The built-in stylesheet every page starts with.
const USER_AGENT_CSS: &str = include_str!("ua.css");

/// The rules the browser adds to its stylesheet for a page in quirks mode
/// (see [`Document::is_quirks_mode`]). Old pages lay out with tables, and
/// a table doesn't inherit its parent's font or alignment: a `<center>`
/// around one centres it but not its text.
/// See <https://html.spec.whatwg.org/multipage/rendering.html#tables-2> and
/// <https://html.spec.whatwg.org/multipage/rendering.html#flow-content-3>
const QUIRKS_CSS: &str = "
table {
  font-weight: initial; font-style: initial; font-variant: initial;
  font-size: initial; line-height: initial; white-space: initial;
  text-align: initial;
}
form { margin-bottom: 1em; }
";

/// The style of one element after the cascade: a value for every property
/// we support.
///
/// It is `PartialEq` but not `Eq`, as lengths are `f32`s, and a
/// floating-point NaN is not equal to itself.
#[derive(Debug, Clone, PartialEq)]
pub struct ComputedStyle {
    /// How the element is laid out. Not inherited.
    pub display: Display,
    /// How spaces and line breaks in its text are handled. Inherited.
    pub white_space: WhiteSpace,
    /// The text colour, or `None` for the default text colour: the
    /// terminal's own foreground, unless the page sets one. Inherited.
    pub color: Option<Rgba>,
    /// The background colour. Not inherited (but transparent, by default,
    /// so the parent's background shows through).
    pub background_color: Rgba,
    /// Whether it has a background image (`url()` or a gradient), which is
    /// not drawn. Not inherited.
    pub background_image: bool,
    /// The font weight, from 1 to 1000; 400 is normal and 700 is bold.
    /// Inherited.
    pub font_weight: u16,
    /// Italic or not. Inherited.
    pub font_style: FontStyle,
    /// Lines to draw on the text. Not inherited, but a line drawn by an
    /// element also goes through its descendants' text; that is up to
    /// whoever draws the text.
    pub text_decoration_line: TextDecorationLine,
    /// The margins, in [`Side::ALL`](crate::Side::ALL) order: top, right, bottom, left. Not
    /// inherited.
    pub margin: [LengthPercentageAuto; 4],
    /// The paddings, in [`Side::ALL`](crate::Side::ALL) order. Not inherited.
    pub padding: [LengthPercentage; 4],
    /// The width of the content box. Not inherited.
    pub width: LengthPercentageAuto,
    /// The height of the content box. Only images use it so far. Not
    /// inherited.
    pub height: LengthPercentageAuto,
    /// The largest the content box's width may be (`None`: no limit). Not
    /// inherited.
    pub max_width: Option<LengthPercentage>,
    /// The smallest the content box's width may be. Not inherited.
    pub min_width: LengthPercentage,
    /// Whether the widths above include the padding and border. Not
    /// inherited.
    pub box_sizing: BoxSizing,
    /// How lines of text line up. Inherited.
    pub text_align: TextAlign,
    /// Which side of its table a caption goes on. Inherited.
    pub caption_side: CaptionSide,
    /// The marker before a list item. Inherited.
    pub list_style_type: ListStyleType,
    /// Whether the element is shown. Inherited.
    pub visibility: Visibility,
    /// Whether its text can be selected. Not inherited: `none` applies to
    /// what is in the element too, as its descendants' `auto` follows it.
    pub user_select: UserSelect,
    /// How the box is placed. Not inherited.
    pub position: Position,
    /// How opaque the element is, from 0 (invisible) to 1. Not inherited
    /// (but an invisible element's children are invisible too).
    pub opacity: f32,
    /// `top`, `right`, `bottom` and `left`, in [`Side::ALL`](crate::Side::ALL)
    /// order: where a positioned box goes. Not inherited.
    pub inset: [LengthPercentageAuto; 4],
    /// Which side the box floats to, if any. Not inherited.
    pub float: Float,
    /// Which floats the box goes below. Not inherited.
    pub clear: Clear,
    /// `overflow-x` and `overflow-y`. Not inherited.
    pub overflow: [Overflow; 2],
    /// The `clear` of the element's `::after` box, if it has one. Pages
    /// put an empty box there that clears floats (a "clearfix"), so the
    /// element grows to hold the floats in it. (`::after` boxes aren't
    /// made yet, but this is what that one does.)
    pub clear_after: Clear,
    /// `content`, for a `::before` or `::after` box: `None` makes no box.
    /// Not inherited.
    pub content: Option<Vec<ContentPart>>,
    /// The style of the element's `::before` box, if it has one: its
    /// `content` isn't `none` and its `display` isn't `none`.
    pub before: Option<Box<ComputedStyle>>,
    /// The style of its `::after` box, likewise.
    pub after: Option<Box<ComputedStyle>>,
    /// Whether the element is "visually hidden": absolutely positioned
    /// and cut down to a pixel, there only for screen readers. Its
    /// `position` and `width` are then put back to normal, for when it is
    /// shown (see layout). Not inherited.
    pub visually_hidden: bool,
    /// Whether `clip` cuts the element down to nothing (it does only if
    /// it is absolutely positioned). Not inherited.
    pub clip_empty: bool,
    /// Whether `clip-path` cuts the element down to nothing. Not
    /// inherited.
    pub clip_path_empty: bool,
    /// Whether the element is positioned (`absolute` or `fixed`) and
    /// moved out of its place by a `transform` of its whole width or
    /// height: an off-screen menu, waiting to slide in. Not inherited.
    pub translated_away: bool,
    /// How far `transform` moves the element. Not inherited.
    pub translation: Translation,
    /// `fill`, for SVG shapes, if a stylesheet sets it (otherwise their
    /// own attributes say). Inherited.
    pub fill: Option<Paint>,
    /// `stroke`, likewise. Inherited.
    pub stroke: Option<Paint>,
    /// Where a table cell's content goes in its row. Not inherited.
    pub vertical_align: VerticalAlign,
    /// Each border's style: top, right, bottom and left. Not inherited.
    pub border_style: [BorderStyle; 4],
    /// Each border's width, in pixels. Not inherited.
    pub border_width: [f32; 4],
    /// Each border's colour. Not inherited.
    pub border_color: [Color; 4],
    /// The flexbox properties, and the gaps. Not inherited.
    pub flex: FlexStyle,
    /// The grid properties, or `None` if they all have their initial
    /// value, as they do for nearly every element. They take a lot of
    /// room, so they are kept apart (in a `Box`); [`ComputedStyle::grid`]
    /// reads them either way. Not inherited.
    pub grid: Option<Box<GridStyle>>,
}

/// The grid properties' initial values, to borrow.
static INITIAL_GRID: GridStyle = GridStyle::INITIAL;

impl ComputedStyle {
    /// The grid properties.
    pub fn grid(&self) -> &GridStyle {
        self.grid.as_deref().unwrap_or(&INITIAL_GRID)
    }

    /// The grid properties, to change.
    fn grid_mut(&mut self) -> &mut GridStyle {
        self.grid
            .get_or_insert_with(|| Box::new(GridStyle::INITIAL))
    }

    /// Whether the border on `side` (0 to 3: top, right, bottom, left) is
    /// drawn: it has a style and some width.
    pub fn has_border(&self, side: usize) -> bool {
        self.border_style[side].is_drawn() && self.border_width[side] > 0.0
    }

    /// The colour of the border on `side`, or `None` for the default text
    /// colour.
    pub fn border_color(&self, side: usize) -> Option<Rgba> {
        match self.border_color[side] {
            Color::Rgba(rgba) => Some(rgba),
            Color::CurrentColor => self.color,
        }
    }
}

impl ComputedStyle {
    /// The style an element has when no rule applies to it, and that of the
    /// root element's (nonexistent) parent: every property's initial value.
    pub const INITIAL: ComputedStyle = ComputedStyle {
        display: Display::Inline,
        white_space: WhiteSpace::Normal,
        color: None,
        background_color: TRANSPARENT,
        background_image: false,
        font_weight: 400,
        font_style: FontStyle::Normal,
        text_decoration_line: TextDecorationLine {
            underline: false,
            overline: false,
            line_through: false,
        },
        margin: [LengthPercentageAuto::Px(0.0); 4],
        padding: [LengthPercentage::Px(0.0); 4],
        width: LengthPercentageAuto::Auto,
        height: LengthPercentageAuto::Auto,
        max_width: None,
        min_width: LengthPercentage::Px(0.0),
        box_sizing: BoxSizing::ContentBox,
        text_align: TextAlign::Start,
        caption_side: CaptionSide::Top,
        list_style_type: ListStyleType::Disc,
        visibility: Visibility::Visible,
        user_select: UserSelect::Auto,
        position: Position::Static,
        opacity: 1.0,
        inset: [LengthPercentageAuto::Auto; 4],
        float: Float::None,
        clear: Clear::None,
        overflow: [Overflow::Visible; 2],
        clear_after: Clear::None,
        content: None,
        before: None,
        after: None,
        visually_hidden: false,
        clip_empty: false,
        clip_path_empty: false,
        translated_away: false,
        translation: Translation {
            by_its_size: false,
            x_px: 0.0,
            y_px: 0.0,
        },
        fill: None,
        stroke: None,
        vertical_align: VerticalAlign::Baseline,
        border_style: [BorderStyle::None; 4],
        border_width: [MEDIUM_BORDER; 4],
        border_color: [Color::CurrentColor; 4],
        flex: FlexStyle::INITIAL,
        grid: None,
    };
}

/// The computed style of every element in a document.
///
/// It is a side table to the document: a `Vec` with one slot per node,
/// indexed by [`NodeId::index`], like the document's own list of nodes.
#[derive(Debug, Clone)]
pub struct Styles {
    /// `None` for nodes that are not elements, and for elements outside the
    /// tree (such as the contents of a `<template>`).
    styles: Vec<Option<ComputedStyle>>,
}

impl Styles {
    /// The computed style of `node`, if it is an element in the tree.
    pub fn get(&self, node: NodeId) -> Option<&ComputedStyle> {
        self.styles.get(node.index()).and_then(Option::as_ref)
    }

    /// A readable, indented list of the document's elements (in the flat
    /// tree, with shadow trees in place of their hosts' children) and their
    /// styles, for debugging and tests. Each element shows its `display`,
    /// and any other property that is not at its initial value.
    pub fn dump(&self, document: &Document) -> String {
        let mut out = String::new();
        let mut stack = vec![(document.root(), 0)];
        while let Some((id, depth)) = stack.pop() {
            let node = document.node(id);
            let mut child_depth = depth;
            if let (Some(element), Some(style)) = (node.as_element(), self.get(id)) {
                out.push_str(&"  ".repeat(depth));
                out.push_str(element.name());
                if let Some(element_id) = element.attribute("id") {
                    out.push('#');
                    out.push_str(element_id);
                }
                out.push_str("  ");
                out.push_str(&describe(style));
                out.push('\n');
                child_depth = depth + 1;
            }
            for &child in document.flat_children(id).iter().rev() {
                stack.push((child, child_depth));
            }
        }
        out
    }
}

/// A style as CSS-like text, leaving out properties at their initial value
/// (except `display`).
fn describe(style: &ComputedStyle) -> String {
    let initial = ComputedStyle::INITIAL;
    let mut parts = vec![format!("display: {}", style.display.as_css())];
    if style.white_space != initial.white_space {
        parts.push(format!("white-space: {}", style.white_space.as_css()));
    }
    if let Some(color) = style.color {
        parts.push(format!("color: {}", hex(color)));
    }
    if style.background_color != initial.background_color {
        parts.push(format!("background-color: {}", hex(style.background_color)));
    }
    if style.background_image {
        parts.push("background-image: yes".to_string());
    }
    if style.font_weight != initial.font_weight {
        parts.push(format!("font-weight: {}", style.font_weight));
    }
    if style.font_style == FontStyle::Italic {
        parts.push("font-style: italic".to_string());
    }
    let line = style.text_decoration_line;
    if line != initial.text_decoration_line {
        let mut lines = Vec::new();
        if line.underline {
            lines.push("underline");
        }
        if line.overline {
            lines.push("overline");
        }
        if line.line_through {
            lines.push("line-through");
        }
        parts.push(format!("text-decoration-line: {}", lines.join(" ")));
    }
    if style.margin != initial.margin {
        let sides: Vec<String> = style.margin.iter().map(|&side| auto_css(side)).collect();
        parts.push(format!("margin: {}", sides.join(" ")));
    }
    if style.padding != initial.padding {
        let sides: Vec<String> = style.padding.iter().map(|&side| length_css(side)).collect();
        parts.push(format!("padding: {}", sides.join(" ")));
    }
    if style.width != initial.width {
        parts.push(format!("width: {}", auto_css(style.width)));
    }
    if style.height != initial.height {
        parts.push(format!("height: {}", auto_css(style.height)));
    }
    if let Some(max_width) = style.max_width {
        parts.push(format!("max-width: {}", length_css(max_width)));
    }
    if style.min_width != initial.min_width {
        parts.push(format!("min-width: {}", length_css(style.min_width)));
    }
    if style.box_sizing != initial.box_sizing {
        parts.push(format!("box-sizing: {}", style.box_sizing.as_css()));
    }
    if style.text_align != initial.text_align {
        parts.push(format!("text-align: {}", style.text_align.as_css()));
    }
    if style.caption_side != initial.caption_side {
        parts.push(format!("caption-side: {}", style.caption_side.as_css()));
    }
    if style.list_style_type != initial.list_style_type {
        parts.push(format!(
            "list-style-type: {}",
            style.list_style_type.as_css()
        ));
    }
    if style.visibility != initial.visibility {
        parts.push(format!("visibility: {}", style.visibility.as_css()));
    }
    if style.user_select != initial.user_select {
        parts.push(format!("user-select: {}", style.user_select.as_css()));
    }
    if style.position != initial.position {
        parts.push(format!("position: {}", style.position.as_css()));
    }
    if style.float != initial.float {
        parts.push(format!("float: {}", style.float.as_css()));
    }
    if style.clear != initial.clear {
        parts.push(format!("clear: {}", style.clear.as_css()));
    }
    if style.clear_after != initial.clear_after {
        parts.push(format!("::after clear: {}", style.clear_after.as_css()));
    }
    for (name, pseudo) in [("before", &style.before), ("after", &style.after)] {
        if let Some(content) = pseudo.as_ref().and_then(|pseudo| pseudo.content.as_ref()) {
            let parts_css: Vec<String> = content.iter().map(|part| part.as_css()).collect();
            parts.push(format!("::{name} content: {}", parts_css.join(" ")));
        }
    }
    if style.overflow != initial.overflow {
        let [x, y] = style.overflow;
        parts.push(format!("overflow: {} {}", x.as_css(), y.as_css()));
    }
    if style.opacity != initial.opacity {
        parts.push(format!("opacity: {}", style.opacity));
    }
    if style.inset != initial.inset {
        let sides: Vec<String> = style.inset.iter().map(|&side| auto_css(side)).collect();
        parts.push(format!("inset: {}", sides.join(" ")));
    }
    if style.vertical_align != initial.vertical_align {
        parts.push(format!("vertical-align: {}", style.vertical_align.as_css()));
    }
    // Only the borders that are drawn.
    for (side, name) in ["top", "right", "bottom", "left"].into_iter().enumerate() {
        if style.has_border(side) {
            let color = match style.border_color[side] {
                Color::Rgba(rgba) => hex(rgba),
                Color::CurrentColor => "currentcolor".to_string(),
            };
            parts.push(format!(
                "border-{name}: {} {} {color}",
                length_css(LengthPercentage::Px(style.border_width[side])),
                style.border_style[side].as_css(),
            ));
        }
    }
    parts.extend(style.flex.describe());
    parts.extend(style.grid().describe());
    parts.join("; ")
}

/// A length or percentage as CSS, like `16px` or `50%`.
fn length_css(value: LengthPercentage) -> String {
    value.to_css()
}

/// A length, percentage or `auto` as CSS.
fn auto_css(value: LengthPercentageAuto) -> String {
    value
        .non_auto()
        .map_or_else(|| "auto".to_string(), LengthPercentage::to_css)
}

/// A colour as `#rrggbb`, or `#rrggbbaa` if it is not opaque.
fn hex(color: Rgba) -> String {
    let Rgba {
        red,
        green,
        blue,
        alpha,
    } = color;
    if alpha == 255 {
        format!("#{red:02x}{green:02x}{blue:02x}")
    } else {
        format!("#{red:02x}{green:02x}{blue:02x}{alpha:02x}")
    }
}

/// Where a page's stylesheet comes from, and the media it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StyleSource {
    /// A `<style>` element.
    Inline {
        /// The CSS.
        css: String,
        /// Its `media` attribute (empty if there is none): parse the CSS
        /// with [`Stylesheet::parse_for_media`].
        media: String,
    },
    /// A `<link rel=stylesheet>` element.
    Link {
        /// The `href`, as written in the page. The caller resolves it
        /// against the page's URL and fetches it.
        href: String,
        /// Its `media` attribute (empty if there is none).
        media: String,
    },
}

/// The page's stylesheets, in document order (which is the order they
/// apply in): `<style>` elements and `<link rel=stylesheet>` elements.
pub fn style_sources(document: &Document) -> Vec<StyleSource> {
    style_sources_with_owners(document)
        .into_iter()
        .map(|(_, source)| source)
        .collect()
}

/// As [`style_sources`], with the element each comes from: its owner.
pub fn style_sources_with_owners(document: &Document) -> Vec<(NodeId, StyleSource)> {
    let mut sources = Vec::new();
    for id in elements_in_order(document) {
        let Some(element) = document.node(id).as_element() else {
            continue;
        };
        if !element.is_html() {
            continue;
        }
        let media = element.attribute("media").unwrap_or("").to_string();
        match element.name() {
            "style" => {
                // The CSS is the element's text.
                let css: String = document
                    .node(id)
                    .children()
                    .iter()
                    .filter_map(|&child| document.node(child).as_text())
                    .collect();
                sources.push((id, StyleSource::Inline { css, media }));
            }
            "link" => {
                // `rel` is a list of words, such as `rel="stylesheet preload"`.
                // An alternate stylesheet is off unless the user picks it.
                let rel = element.attribute("rel").unwrap_or("").to_ascii_lowercase();
                let words: Vec<&str> = rel.split_ascii_whitespace().collect();
                if words.contains(&"stylesheet")
                    && !words.contains(&"alternate")
                    && let Some(href) = element.attribute("href")
                    && !href.trim().is_empty()
                {
                    sources.push((
                        id,
                        StyleSource::Link {
                            href: href.trim().to_string(),
                            media,
                        },
                    ));
                }
            }
            _ => {}
        }
    }
    sources
}

/// Works out the computed style of every element, for a page shown in
/// `viewport` (which `@media` rules are tested against).
///
/// `author` is the page's own stylesheets in document order (see
/// [`style_sources`]); the built-in user-agent stylesheet comes before them,
/// and each element's `style` attribute after.
pub fn compute_styles(document: &Document, author: &[Stylesheet], viewport: &Viewport) -> Styles {
    // Each tree's rules: the document's, then those of each set of
    // shadow-tree stylesheets.
    let order = styling_order(document);
    let shadow_sheets = ShadowSheets::new(document, &order);
    let mut cascades = vec![Cascade::new(document, author, viewport)];
    cascades.extend(
        shadow_sheets
            .sets
            .iter()
            .map(|sheets| Cascade::new(document, sheets, viewport)),
    );
    let mut styles = vec![None; document.len()];
    // Which of `cascades` each element's tree uses.
    let mut tree_of: Vec<usize> = vec![0; document.len()];

    // Custom properties, kept like an arena: a list of sets, and for each
    // node the index of its set in the list. Most elements declare none, so
    // they share their parent's set instead of copying it. Index 0 is the
    // empty set, for the root element's parent.
    let mut custom_sets: Vec<CustomProperties> = vec![CustomProperties::new()];
    let mut custom_set_of: Vec<usize> = vec![0; document.len()];
    // The ancestors' ids, classes and tags that each element's children
    // have (see `AncestorKeys`), for elements with children: shared by
    // them, and made from the parent's.
    let mut child_keys: Vec<Option<Rc<AncestorKeys>>> = vec![None; document.len()];
    let no_ancestors = Rc::new(AncestorKeys::default());

    // Parents come before their children, in the flat tree too (see
    // `styling_order`), so each parent's style is ready when its children
    // need to inherit from it.
    for (id, root) in order {
        let tree = match root {
            Some(root) => shadow_sheets.cascade_of(root),
            None => 0,
        };
        if let Some(slot) = tree_of.get_mut(id.index()) {
            *slot = tree;
        }
        let Some(cascade) = cascades.get(tree) else {
            continue;
        };
        let dom_parent = document.node(id).parent();
        // A shadow host's child goes where its slot is, and inherits from
        // it. One that no slot shows isn't drawn; it inherits from the
        // host, as it would in other browsers if a slot came to show it.
        let slot = dom_parent
            .filter(|&parent| document.shadow_root(parent).is_some())
            .and_then(|_| document.assigned_slot(id));
        let parent_id = match dom_parent.and_then(|parent| document.shadow(parent)) {
            Some(shadow) => Some(shadow.host()),
            None => slot.or(dom_parent),
        };

        // Rules from other trees that reach this element: `:host` rules
        // of its own shadow tree, and `::slotted()` rules of its slot's.
        let mut outer = Vec::new();
        if let Some(shadow_root) = document.shadow_root(id)
            && let Some(inner) = cascades.get(shadow_sheets.cascade_of(shadow_root))
            && inner.has_host_rules
        {
            outer.push(Scope {
                cascade: inner,
                ancestors: &no_ancestors,
                reach: Reach::Host,
            });
        }
        if let Some(slot) = slot
            && let Some(inner) = tree_of
                .get(slot.index())
                .and_then(|&tree| cascades.get(tree))
            && !inner.slotted.is_empty()
        {
            outer.push(Scope {
                cascade: inner,
                ancestors: &no_ancestors,
                reach: Reach::Slotted,
            });
        }

        // Borrowed, not copied: the borrow ends before this element's
        // style is stored below.
        let parent = parent_id.and_then(|parent| styles.get(parent.index())?.as_ref());
        let parent_set = parent_id
            .and_then(|parent| custom_set_of.get(parent.index()).copied())
            .unwrap_or(0);
        let empty = CustomProperties::new();
        let inherited = custom_sets.get(parent_set).unwrap_or(&empty);
        // Selectors look up the element's own tree, so its ancestors are
        // those in its tree.
        let ancestors = dom_parent
            .and_then(|parent| child_keys.get(parent.index())?.clone())
            .unwrap_or_else(|| Rc::clone(&no_ancestors));
        let (style, declared) =
            cascade.style_of(document, id, parent, inherited, &ancestors, &outer);
        if let Some(element) = document.node(id).as_element()
            && !document.node(id).children().is_empty()
            && let Some(slot) = child_keys.get_mut(id.index())
        {
            *slot = Some(Rc::new(ancestors.with(element)));
        }
        let set = match declared {
            Some(custom) => {
                custom_sets.push(custom);
                custom_sets.len() - 1
            }
            None => parent_set,
        };
        if let Some(slot) = custom_set_of.get_mut(id.index()) {
            *slot = set;
        }
        if let Some(slot) = styles.get_mut(id.index()) {
            *slot = Some(style);
        }
    }
    Styles { styles }
}

/// The stylesheets of the document's shadow trees: the `<style>` elements
/// in each, which apply only in that tree. Trees with the same stylesheets,
/// as every copy of a component has, share one set, parsed once.
struct ShadowSheets {
    /// Each different set of stylesheets.
    sets: Vec<Vec<Stylesheet>>,
    /// The index in `sets` of each shadow root's set.
    set_of: HashMap<NodeId, usize>,
}

impl ShadowSheets {
    /// Those of the shadow roots in `order` (see [`styling_order`]).
    fn new(document: &Document, order: &[(NodeId, Option<NodeId>)]) -> ShadowSheets {
        let mut sheets = ShadowSheets {
            sets: Vec::new(),
            set_of: HashMap::new(),
        };
        // The stylesheets of each root, as (css, media) pairs, in order.
        let mut sources: HashMap<NodeId, Vec<(String, String)>> = HashMap::new();
        for &(id, root) in order {
            let Some(root) = root else {
                continue;
            };
            let list = sources.entry(root).or_default();
            let Some(element) = document.node(id).as_element() else {
                continue;
            };
            if element.is_html() && element.name() == "style" {
                let css: String = document
                    .node(id)
                    .children()
                    .iter()
                    .filter_map(|&child| document.node(child).as_text())
                    .collect();
                let media = element.attribute("media").unwrap_or("").to_string();
                list.push((css, media));
            }
        }
        let mut by_sources: HashMap<Vec<(String, String)>, usize> = HashMap::new();
        for &(_, root) in order {
            let Some(root) = root else {
                continue;
            };
            if sheets.set_of.contains_key(&root) {
                continue;
            }
            let list = sources.remove(&root).unwrap_or_default();
            let index = match by_sources.get(&list) {
                Some(&index) => index,
                None => {
                    let parsed = list
                        .iter()
                        .map(|(css, media)| Stylesheet::parse_for_media(css, media))
                        .collect();
                    sheets.sets.push(parsed);
                    by_sources.insert(list, sheets.sets.len() - 1);
                    sheets.sets.len() - 1
                }
            };
            sheets.set_of.insert(root, index);
        }
        sheets
    }

    /// The index in the list of cascades (the document's first, then one
    /// for each set) of shadow root `root`'s.
    fn cascade_of(&self, root: NodeId) -> usize {
        self.set_of.get(&root).map_or(0, |&set| set + 1)
    }
}

/// The elements of the document and of the shadow trees in it, each with
/// its tree's shadow root (`None` for the document's own tree), in an
/// order where each comes after its parent in the flat tree: a shadow
/// host, then its shadow tree, then its own children, which the shadow
/// tree's slots show. Skips `<template>` contents, which are not part of
/// the page.
fn styling_order(document: &Document) -> Vec<(NodeId, Option<NodeId>)> {
    let mut found = Vec::new();
    let mut stack = vec![(document.root(), None)];
    while let Some((id, root)) = stack.pop() {
        let node = document.node(id);
        if matches!(node.data(), NodeData::Element(_)) {
            found.push((id, root));
        }
        // Children are pushed in reverse so the first is visited first.
        stack.extend(node.children().iter().rev().map(|&child| (child, root)));
        // And the shadow root last, so that it is visited before them.
        if let Some(shadow_root) = document.shadow_root(id) {
            stack.push((shadow_root, Some(shadow_root)));
        }
    }
    found
}

/// The computed style of `element` alone, as [`compute_styles`] would
/// give it, but working out only its ancestors' styles, which it inherits
/// from, rather than every element's: quicker when one is wanted.
/// `None` if the element isn't in the document.
pub fn compute_style(
    document: &Document,
    author: &[Stylesheet],
    viewport: &Viewport,
    element: NodeId,
) -> Option<ComputedStyle> {
    // The element and its ancestors, from the root element down.
    let mut chain = Vec::new();
    let mut id = element;
    loop {
        match document.node(id).data() {
            NodeData::Element(_) => chain.push(id),
            NodeData::Document => break,
            _ => return None,
        }
        id = document.node(id).parent()?;
    }
    if id != document.root() {
        return None;
    }
    let cascade = Cascade::new(document, author, viewport);
    let mut parent: Option<ComputedStyle> = None;
    let mut custom = CustomProperties::new();
    let mut ancestors = AncestorKeys::default();
    for &id in chain.iter().rev() {
        let (style, declared) =
            cascade.style_of(document, id, parent.as_ref(), &custom, &ancestors, &[]);
        if let Some(element) = document.node(id).as_element() {
            ancestors = ancestors.with(element);
        }
        if let Some(declared) = declared {
            custom = declared;
        }
        parent = Some(style);
    }
    parent
}

/// The browser's own stylesheet, parsed once.
fn user_agent_sheet() -> &'static Stylesheet {
    static SHEET: std::sync::OnceLock<Stylesheet> = std::sync::OnceLock::new();
    SHEET.get_or_init(|| Stylesheet::parse(USER_AGENT_CSS))
}

/// The browser's extra rules for pages in quirks mode, parsed once.
fn quirks_sheet() -> &'static Stylesheet {
    static SHEET: std::sync::OnceLock<Stylesheet> = std::sync::OnceLock::new();
    SHEET.get_or_init(|| Stylesheet::parse(QUIRKS_CSS))
}

/// The rules that apply at a viewport, ready to style elements with.
struct Cascade<'a> {
    /// Every rule that applies, with whether it is the page's, in order.
    /// Worked out once, not for every element.
    rules: Vec<(&'a Rule, bool)>,
    /// Each rule's cascade layer's place in the cascade: later layers win
    /// (see [`layer_ranks`]).
    layers: Vec<u32>,
    /// Their selectors for elements, filed by what they require.
    index: SelectorIndex<'a>,
    /// Those for `::before` boxes.
    before_index: SelectorIndex<'a>,
    /// Those for `::after` boxes.
    after_index: SelectorIndex<'a>,
    /// The `::slotted()` selectors, which style elements in another tree.
    slotted: Vec<Entry>,
    /// Whether any selector has `:host` in it, which styles an element in
    /// another tree.
    has_host_rules: bool,
    /// The screen, for lengths in viewport units such as `vw`.
    viewport: Viewport,
}

/// How the rules of a tree reach an element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// The element is in the tree.
    Own,
    /// The element is the tree's shadow host: `:host` rules.
    Host,
    /// The element is shown by a slot in the tree: `::slotted()` rules.
    Slotted,
}

/// The rules of one tree, as they reach an element.
#[derive(Clone, Copy)]
struct Scope<'s, 'a> {
    cascade: &'s Cascade<'a>,
    /// The ids, classes and tags of the element's ancestors in the tree.
    ancestors: &'s AncestorKeys,
    reach: Reach,
}

impl<'a> Cascade<'a> {
    /// The rules of the browser's stylesheet (for `document`, which may be
    /// in quirks mode) and the page's `author` stylesheets that apply at
    /// `viewport`.
    fn new(document: &Document, author: &'a [Stylesheet], viewport: &Viewport) -> Cascade<'a> {
        let quirks = document.is_quirks_mode().then(quirks_sheet);
        let sheets = std::iter::once(user_agent_sheet())
            .chain(quirks)
            .map(|sheet| (sheet, false))
            .chain(author.iter().map(|sheet| (sheet, true)));
        let rules: Vec<(&Rule, bool)> = sheets
            .flat_map(|(sheet, is_author)| sheet.rules.iter().map(move |rule| (rule, is_author)))
            .filter(|(rule, _)| rule.media_matches(viewport))
            .collect();
        let ranks = layer_ranks(author);
        let unlayered = ranks.get(&Vec::new()).copied().unwrap_or(0);
        let layers = rules
            .iter()
            .map(|(rule, _)| ranks.get(&rule.layer).copied().unwrap_or(unlayered))
            .collect();
        let mut slotted = Vec::new();
        let mut has_host_rules = false;
        for (rule_index, (rule, _)) in rules.iter().enumerate() {
            for (selector_index, selector) in rule.selectors.iter().enumerate() {
                if selector.slotted.is_some() {
                    slotted.push((rule_index as u32, selector_index as u32));
                }
                has_host_rules |= selector.steps.iter().any(|step| {
                    step.compound
                        .pseudo_classes
                        .iter()
                        .any(|pseudo_class| matches!(pseudo_class, PseudoClass::Host(_)))
                });
            }
        }
        Cascade {
            layers,
            index: SelectorIndex::new(&rules, None),
            before_index: SelectorIndex::new(&rules, Some("before")),
            after_index: SelectorIndex::new(&rules, Some("after")),
            rules,
            slotted,
            has_host_rules,
            viewport: *viewport,
        }
    }

    /// The index of the selectors for `pseudo_element`, or for elements.
    fn index(&self, pseudo_element: Option<&str>) -> &SelectorIndex<'a> {
        match pseudo_element {
            Some("before") => &self.before_index,
            Some("after") => &self.after_index,
            _ => &self.index,
        }
    }

    /// The style of element `id`, whose parent's style is `parent` (`None`
    /// for the root element) and who inherits the custom properties
    /// `inherited`; and the custom properties it has, if it declares any
    /// (else it has those it inherits). `ancestors` are its ancestors' ids,
    /// classes and tags, to rule out selectors quickly. `outer` are the
    /// rules of other trees that reach it.
    fn style_of(
        &self,
        document: &Document,
        id: NodeId,
        parent: Option<&ComputedStyle>,
        inherited: &CustomProperties,
        ancestors: &AncestorKeys,
        outer: &[Scope],
    ) -> (ComputedStyle, Option<CustomProperties>) {
        let mut scopes = vec![Scope {
            cascade: self,
            ancestors,
            reach: Reach::Own,
        }];
        scopes.extend_from_slice(outer);
        let initial = ComputedStyle::INITIAL;
        let is_root = parent.is_none();
        let parent = parent.unwrap_or(&initial);

        let style_attribute = document
            .node(id)
            .as_element()
            .and_then(|element| element.attribute("style"))
            .map(parse_declarations)
            .unwrap_or_default();
        let hints = crate::hints::hints(document, id);
        let declarations = cascade(document, id, &scopes, &hints, &style_attribute, None);

        let declared: Vec<(&str, &str)> = declarations
            .iter()
            .filter_map(|declaration| match &declaration.value {
                Value::Custom { name, css } => Some((name.as_str(), css.as_str())),
                _ => None,
            })
            .collect();
        let own = (!declared.is_empty()).then(|| custom::resolve(&declared, inherited));
        let custom = own.as_ref().unwrap_or(inherited);

        let mut style = compute(&declarations, parent, custom, &self.viewport);
        if is_root {
            // The root element is always a block box.
            // See https://www.w3.org/TR/css-display-3/#transformations
            style.display = blockify(style.display);
        }
        let before = pseudo_style(document, id, &scopes, &style, custom, "before");
        let after = pseudo_style(document, id, &scopes, &style, custom, "after");
        if let Some(after) = &after
            && after.display != Display::None
        {
            style.clear_after = after.clear;
        }
        let makes_box =
            |pseudo: &ComputedStyle| pseudo.content.is_some() && pseudo.display != Display::None;
        style.before = before.filter(|pseudo| makes_box(pseudo)).map(Box::new);
        style.after = after.filter(|pseudo| makes_box(pseudo)).map(Box::new);
        (style, own)
    }
}

/// The style of element `id`'s `::before` or `::after` (`name`), if any
/// rule of `scopes` is for it. It inherits from the element's `style`.
/// See <https://www.w3.org/TR/css-pseudo-4/#generated-content>
fn pseudo_style(
    document: &Document,
    id: NodeId,
    scopes: &[Scope],
    style: &ComputedStyle,
    custom: &CustomProperties,
    name: &str,
) -> Option<ComputedStyle> {
    let none = scopes
        .iter()
        .all(|scope| scope.reach == Reach::Slotted || scope.cascade.index(Some(name)).is_empty());
    if none {
        return None;
    }
    let declarations = cascade(document, id, scopes, &[], &[], Some(name));
    if declarations.is_empty() {
        return None;
    }
    let mut pseudo = compute(&declarations, style, custom, &scopes[0].cascade.viewport);
    // An absolutely positioned or floated one is block-level, as an
    // element is.
    if pseudo.position.is_out_of_flow() || pseudo.float != Float::None {
        pseudo.display = blockify(pseudo.display);
    }
    Some(pseudo)
}

/// Where a declaration comes from, in increasing order of priority.
/// See <https://www.w3.org/TR/css-cascade-4/#cascade-origin>
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Origin {
    /// Normal declarations of the browser's own stylesheet.
    UserAgent,
    /// The page's presentational hints, such as `<td align="right">`:
    /// the page's, but beaten by any of its rules.
    /// See <https://www.w3.org/TR/css-cascade-4/#preshint>
    PresentationalHint,
    /// Normal declarations of the page.
    Author,
    /// `!important` declarations of the page.
    AuthorImportant,
    /// `!important` declarations of the browser's stylesheet (none yet).
    UserAgentImportant,
}

/// The order of precedence of one declaration: whichever is greater wins.
/// The fields are compared in order, as `derive(Ord)` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Precedence {
    origin: Origin,
    /// For declarations from different trees (a shadow tree's rules for
    /// its host, or for the elements its slots show): normal ones from the
    /// element's own tree win, and `!important` ones from the other tree.
    /// See <https://drafts.csswg.org/css-cascade-5/#cascade-context>
    context: bool,
    /// Whether it comes from a `style` attribute, which beats any selector.
    style_attribute: bool,
    /// Its cascade layer's place: for normal declarations, later layers
    /// win, and rules in no layer beat them all; for `!important` ones,
    /// it is the other way round.
    layer: u32,
    specificity: Specificity,
    /// The position in the stylesheets: later wins.
    order: usize,
}

/// The declarations that apply to `element`, sorted from lowest to highest
/// precedence, so that applying them in order leaves the winner in place.
/// `scopes` are the rules that apply at this viewport, from the element's
/// own tree and any others that reach it; `hints` holds the declarations
/// its HTML attributes stand for, and `style_attribute` those of its
/// `style` attribute. With `pseudo_element`, they are those for that
/// pseudo-element of the element instead (`after` for `::after`).
///
/// The `'a` says that the declarations returned are borrowed from the
/// rules and the attribute's declarations passed in.
fn cascade<'a>(
    document: &Document,
    element: NodeId,
    scopes: &[Scope<'_, 'a>],
    hints: &'a [Declaration],
    style_attribute: &'a [Declaration],
    pseudo_element: Option<&str>,
) -> Vec<&'a Declaration> {
    // `context` is true for the element's own tree's normal declarations
    // and for other trees' important ones (see `Precedence`).
    let context = |own: bool, important: bool| own != important;
    let mut found: Vec<(Precedence, &Declaration)> = hints
        .iter()
        .map(|declaration| {
            let precedence = Precedence {
                origin: Origin::PresentationalHint,
                context: true,
                style_attribute: false,
                layer: 0,
                specificity: Specificity::default(),
                order: 0,
            };
            (precedence, declaration)
        })
        .collect();
    let mut order_end = 0;
    for scope in scopes {
        let Scope {
            cascade: Cascade { rules, layers, .. },
            ancestors,
            reach,
        } = *scope;
        order_end = order_end.max(rules.len());
        let own = reach == Reach::Own;
        let selector_at = |(rule_index, selector): Entry| {
            let (rule, _) = rules.get(rule_index as usize)?;
            rule.selectors.get(selector as usize)
        };
        // The rules with a selector that matches, with its specificity.
        // Most candidates don't match, so only those that do are put in
        // rule order.
        let mut matched: Vec<(u32, Specificity)> = match reach {
            Reach::Own | Reach::Host => {
                let index = scope.cascade.index(pseudo_element);
                let candidates = document
                    .node(element)
                    .as_element()
                    .map(|data| index.candidates(data))
                    .unwrap_or_default();
                candidates
                    .into_iter()
                    .filter(|&entry| index.may_match(entry, ancestors))
                    .filter_map(|entry| {
                        let selector = selector_at(entry)?;
                        let matches = match (reach, pseudo_element) {
                            (Reach::Host, _) => {
                                selector.matches_host(document, element, pseudo_element)
                            }
                            (_, None) => selector.matches(document, element),
                            (_, Some(name)) => {
                                selector.matches_pseudo_element(document, element, name)
                            }
                        };
                        matches.then(|| (entry.0, selector.specificity()))
                    })
                    .collect()
            }
            Reach::Slotted if pseudo_element.is_none() => scope
                .cascade
                .slotted
                .iter()
                .filter_map(|&entry| {
                    let selector = selector_at(entry)?;
                    selector
                        .matches_slotted(document, element)
                        .then(|| (entry.0, selector.specificity()))
                })
                .collect(),
            Reach::Slotted => Vec::new(),
        };
        // If several selectors of a rule match, the most specific one
        // counts: sorted, it comes last among that rule's, and the others
        // are dropped.
        matched.sort_unstable();
        matched.reverse();
        matched.dedup_by_key(|(rule_index, _)| *rule_index);
        for (rule_index, specificity) in matched {
            let Some(&(rule, is_author)) = rules.get(rule_index as usize) else {
                continue;
            };
            let rank = layers.get(rule_index as usize).copied().unwrap_or(0);
            for declaration in &rule.declarations {
                let precedence = Precedence {
                    origin: origin(is_author, declaration.important),
                    context: context(own, declaration.important),
                    style_attribute: false,
                    layer: if declaration.important {
                        u32::MAX - rank
                    } else {
                        rank
                    },
                    specificity,
                    order: rule_index as usize + 1,
                };
                found.push((precedence, declaration));
            }
        }
    }
    for declaration in style_attribute {
        let precedence = Precedence {
            origin: origin(true, declaration.important),
            context: context(true, declaration.important),
            style_attribute: true,
            layer: 0,
            specificity: Specificity::default(),
            order: order_end,
        };
        found.push((precedence, declaration));
    }

    // A stable sort: declarations with equal precedence (from the same
    // rule) keep their order, so the later one still wins.
    found.sort_by_key(|(precedence, _)| *precedence);
    found
        .into_iter()
        .map(|(_, declaration)| declaration)
        .collect()
}

/// The place in the cascade of each of the page's cascade layers, by its
/// path, with the place of rules in no layer under the empty path. Layers
/// are in the order they are first named, across the stylesheets in order;
/// a layer's own rules come after those of the layers inside it, and rules
/// in no layer come last of all. Later places win.
/// See <https://drafts.csswg.org/css-cascade-5/#layer-ordering>
fn layer_ranks(sheets: &[Stylesheet]) -> HashMap<LayerPath, u32> {
    /// A layer, with the layers inside it in the order they were named.
    #[derive(Default)]
    struct Layer {
        name: String,
        inside: Vec<Layer>,
    }
    let mut root = Layer::default();
    for path in sheets.iter().flat_map(|sheet| &sheet.layers) {
        let mut layer = &mut root;
        for name in path {
            let index = match layer.inside.iter().position(|inner| &inner.name == name) {
                Some(index) => index,
                None => {
                    layer.inside.push(Layer {
                        name: name.clone(),
                        inside: Vec::new(),
                    });
                    layer.inside.len() - 1
                }
            };
            layer = &mut layer.inside[index];
        }
    }
    // Numbered inner layers first, then the layer itself.
    fn number(layer: &Layer, path: &mut LayerPath, ranks: &mut HashMap<LayerPath, u32>) {
        for inner in &layer.inside {
            path.push(inner.name.clone());
            number(inner, path, ranks);
            path.pop();
        }
        let next = u32::try_from(ranks.len()).unwrap_or(u32::MAX);
        ranks.insert(path.clone(), next);
    }
    let mut ranks = HashMap::new();
    number(&root, &mut Vec::new(), &mut ranks);
    ranks
}

/// The origin of a declaration.
fn origin(is_author: bool, important: bool) -> Origin {
    match (is_author, important) {
        (false, false) => Origin::UserAgent,
        (true, false) => Origin::Author,
        (true, true) => Origin::AuthorImportant,
        (false, true) => Origin::UserAgentImportant,
    }
}

/// Works out the computed style from the declarations that apply, sorted
/// from lowest to highest precedence, the parent's style, and the element's
/// custom properties (for `var()`).
fn compute(
    declarations: &[&Declaration],
    parent: &ComputedStyle,
    custom: &CustomProperties,
    viewport: &Viewport,
) -> ComputedStyle {
    // Start from the defaults: inherited properties take the parent's
    // value, the others their initial value.
    let initial = ComputedStyle::INITIAL;
    let mut style = ComputedStyle {
        white_space: parent.white_space,
        color: parent.color,
        font_weight: parent.font_weight,
        font_style: parent.font_style,
        text_align: parent.text_align,
        caption_side: parent.caption_side,
        list_style_type: parent.list_style_type,
        visibility: parent.visibility,
        fill: parent.fill,
        stroke: parent.stroke,
        ..initial
    };

    // Each declaration overrides the ones before it. `color` goes first, as
    // `currentcolor` in other properties refers to it.
    let colours = declarations
        .iter()
        .filter(|declaration| affects(declaration, Property::Color));
    let others = declarations
        .iter()
        .filter(|declaration| !affects(declaration, Property::Color));
    for declaration in colours.chain(others) {
        match &declaration.value {
            Value::Unparsed {
                name,
                property,
                css,
            } => match custom::parse_unparsed(name, css, custom, viewport) {
                Some(value) => apply(&mut style, &value, parent),
                // Invalid once the variables are in: as if `unset`.
                // See https://www.w3.org/TR/css-variables-1/#invalid-at-computed-value-time
                None => apply_keyword(&mut style, *property, CssWideKeyword::Unset, parent),
            },
            value => apply(&mut style, value, parent),
        }
    }
    // An element is "visually hidden", there for screen readers, when it
    // is absolutely positioned and cut down to a pixel wide or high (with
    // `overflow`), or to nothing with `clip`, or when `clip-path` cuts it
    // down to nothing. Its text often says what an icon means, which we
    // can't draw, so where layout shows it, it is in the normal flow, as
    // wide as it needs.
    let tiny =
        |length: LengthPercentageAuto| matches!(length, LengthPercentageAuto::Px(px) if px <= 1.0);
    let out_of_flow = style.position.is_out_of_flow();
    // A `transform` matters here only on a positioned box: one in the flow
    // moved by its size is still on the page, just elsewhere.
    // Moved by its whole size: a percentage of 100 or more, or as many
    // pixels as its width or height (mdBook's sidebar).
    let moved = style.translation;
    let at_least = |px: f32, size: LengthPercentageAuto| matches!(size, LengthPercentageAuto::Px(size) if px > 0.0 && px >= size);
    style.translated_away = out_of_flow
        && (moved.by_its_size
            || at_least(moved.x_px, style.width)
            || at_least(moved.y_px, style.height));
    if (out_of_flow
        && (tiny(style.width)
            || (tiny(style.height) && style.overflow.iter().any(|o| *o != Overflow::Visible))
            || style.clip_empty))
        || style.clip_path_empty
    {
        style.visually_hidden = true;
        if out_of_flow {
            style.position = Position::Static;
            style.width = LengthPercentageAuto::Auto;
        }
    }
    // An absolutely positioned box is block-level, whatever its
    // `display`.
    // See https://www.w3.org/TR/CSS2/visuren.html#dis-pos-flo
    // An absolutely positioned box doesn't float, and a floated one is
    // block-level too.
    if style.position.is_out_of_flow() {
        style.float = Float::None;
    }
    if (style.position.is_out_of_flow() || style.float != Float::None)
        && style.display != Display::Contents
    {
        style.display = blockify(style.display);
    }
    style
}

/// Applies one parsed value to `style`.
fn apply(style: &mut ComputedStyle, value: &Value, parent: &ComputedStyle) {
    match value {
        Value::Display(display) => style.display = *display,
        Value::WhiteSpace(white_space) => style.white_space = *white_space,
        Value::Color(Color::Rgba(rgba)) => style.color = Some(*rgba),
        // `color: currentcolor` means the inherited colour.
        Value::Color(Color::CurrentColor) => style.color = parent.color,
        Value::BackgroundImage(image) => style.background_image = *image,
        Value::Background(color, image) => {
            style.background_image = *image;
            apply(style, &Value::BackgroundColor(*color), parent);
        }
        Value::BackgroundColor(Color::Rgba(rgba)) => style.background_color = *rgba,
        Value::BackgroundColor(Color::CurrentColor) => {
            // With the default text colour, we cannot know the
            // terminal's actual colour: leave the background clear.
            style.background_color = style.color.unwrap_or(TRANSPARENT);
        }
        Value::FontWeight(weight) => {
            style.font_weight = resolve_weight(*weight, parent.font_weight);
        }
        Value::FontStyle(font_style) => style.font_style = *font_style,
        Value::TextDecorationLine(line) => style.text_decoration_line = *line,
        Value::Margin(side, value) => style.margin[side.index()] = *value,
        Value::Margins(values) => style.margin = *values,
        Value::Padding(side, value) => style.padding[side.index()] = *value,
        Value::Paddings(values) => style.padding = *values,
        Value::Width(width) => style.width = *width,
        Value::Height(height) => style.height = *height,
        Value::MaxWidth(max_width) => style.max_width = *max_width,
        Value::MinWidth(min_width) => style.min_width = *min_width,
        Value::BoxSizing(box_sizing) => style.box_sizing = *box_sizing,
        Value::TextAlign(text_align) => style.text_align = *text_align,
        Value::CaptionSide(side) => style.caption_side = *side,
        Value::ListStyleType(kind) => style.list_style_type = *kind,
        Value::Content(content) => style.content = content.clone(),
        Value::Visibility(visibility) => style.visibility = *visibility,
        Value::UserSelect(user_select) => style.user_select = *user_select,
        Value::Position(position) => style.position = *position,
        Value::Float(float) => style.float = *float,
        Value::Clear(clear) => style.clear = *clear,
        Value::OverflowX(overflow) => style.overflow[0] = *overflow,
        Value::OverflowY(overflow) => style.overflow[1] = *overflow,
        Value::Overflows(overflow) => style.overflow = *overflow,
        Value::Opacity(opacity) => style.opacity = *opacity,
        Value::Clip(empty) => style.clip_empty = *empty,
        Value::ClipPath(empty) => style.clip_path_empty = *empty,
        Value::Transform(translation) => style.translation = *translation,
        Value::Fill(paint) => style.fill = Some(*paint),
        Value::Stroke(paint) => style.stroke = Some(*paint),
        Value::Inset(side, value) => style.inset[side.index()] = *value,
        Value::Insets(values) => style.inset = *values,
        Value::VerticalAlign(align) => style.vertical_align = *align,
        Value::Border(border) => {
            for side in 0..4 {
                if let Some(border_style) = border.styles[side] {
                    style.border_style[side] = border_style;
                }
                if let Some(width) = border.widths[side] {
                    style.border_width[side] = width;
                }
                if let Some(color) = border.colors[side] {
                    style.border_color[side] = color;
                }
            }
        }
        Value::Flex(flex) => flex.apply_to(&mut style.flex),
        Value::Grid(grid) => grid.apply_to(style.grid_mut()),
        Value::Keyword(property, keyword) => {
            apply_keyword(style, *property, *keyword, parent);
        }
        // Custom properties were dealt with before, and `Unparsed` values
        // are parsed before they get here.
        Value::Custom { .. } | Value::Unparsed { .. } => {}
    }
}

/// Whether a declaration sets `property`.
fn affects(declaration: &Declaration, property: Property) -> bool {
    match &declaration.value {
        Value::Color(_) => property == Property::Color,
        Value::Keyword(keyword_property, _) => *keyword_property == property,
        Value::Unparsed {
            property: unparsed_property,
            ..
        } => *unparsed_property == property,
        _ => false,
    }
}

/// Applies `inherit`, `initial` or `unset` to one property.
fn apply_keyword(
    style: &mut ComputedStyle,
    property: Property,
    keyword: CssWideKeyword,
    parent: &ComputedStyle,
) {
    let inherited_by_default = matches!(
        property,
        Property::WhiteSpace
            | Property::Color
            | Property::FontWeight
            | Property::FontStyle
            | Property::TextAlign
            | Property::CaptionSide
            | Property::ListStyleType
            | Property::Visibility
            | Property::Fill
            | Property::Stroke
    );
    let inherit = match keyword {
        CssWideKeyword::Inherit => true,
        CssWideKeyword::Initial => false,
        CssWideKeyword::Unset => inherited_by_default,
    };
    let from = if inherit {
        parent
    } else {
        &ComputedStyle::INITIAL
    };
    match property {
        Property::Display => style.display = from.display,
        Property::WhiteSpace => style.white_space = from.white_space,
        Property::Color => style.color = from.color,
        Property::BackgroundColor => style.background_color = from.background_color,
        Property::BackgroundImage => style.background_image = from.background_image,
        Property::Background => {
            style.background_color = from.background_color;
            style.background_image = from.background_image;
        }
        Property::FontWeight => style.font_weight = from.font_weight,
        Property::FontStyle => style.font_style = from.font_style,
        Property::TextDecorationLine => style.text_decoration_line = from.text_decoration_line,
        Property::Margin(side) => style.margin[side.index()] = from.margin[side.index()],
        Property::Margins => style.margin = from.margin,
        Property::Padding(side) => style.padding[side.index()] = from.padding[side.index()],
        Property::Paddings => style.padding = from.padding,
        Property::Width => style.width = from.width,
        Property::Height => style.height = from.height,
        Property::MaxWidth => style.max_width = from.max_width,
        Property::MinWidth => style.min_width = from.min_width,
        Property::BoxSizing => style.box_sizing = from.box_sizing,
        Property::TextAlign => style.text_align = from.text_align,
        Property::CaptionSide => style.caption_side = from.caption_side,
        Property::ListStyleType => style.list_style_type = from.list_style_type,
        Property::Content => style.content = from.content.clone(),
        Property::Visibility => style.visibility = from.visibility,
        Property::UserSelect => style.user_select = from.user_select,
        Property::Position => style.position = from.position,
        Property::Float => style.float = from.float,
        Property::Clear => style.clear = from.clear,
        Property::OverflowX => style.overflow[0] = from.overflow[0],
        Property::OverflowY => style.overflow[1] = from.overflow[1],
        Property::Overflows => style.overflow = from.overflow,
        Property::Opacity => style.opacity = from.opacity,
        Property::Clip => style.clip_empty = from.clip_empty,
        Property::ClipPath => style.clip_path_empty = from.clip_path_empty,
        Property::Transform => style.translation = from.translation,
        Property::Fill => style.fill = from.fill,
        Property::Stroke => style.stroke = from.stroke,
        Property::Inset(side) => style.inset[side.index()] = from.inset[side.index()],
        Property::Insets => style.inset = from.inset,
        Property::VerticalAlign => style.vertical_align = from.vertical_align,
        Property::Flex(property) => property.copy_from(&from.flex).apply_to(&mut style.flex),
        Property::Grid(property) => property.copy_from(from.grid()).apply_to(style.grid_mut()),
        Property::Border(border) => {
            for side in (0..4).filter(|&side| border.sides[side]) {
                if border.style {
                    style.border_style[side] = from.border_style[side];
                }
                if border.width {
                    style.border_width[side] = from.border_width[side];
                }
                if border.color {
                    style.border_color[side] = from.border_color[side];
                }
            }
        }
    }
}

/// The numeric weight for a `font-weight` value, given the parent's weight.
/// See <https://www.w3.org/TR/css-fonts-4/#relative-weights>
fn resolve_weight(weight: FontWeight, parent: u16) -> u16 {
    match weight {
        FontWeight::Weight(weight) => weight,
        FontWeight::Bolder => match parent {
            0..350 => 400,
            350..550 => 700,
            550..750 => 900,
            _ => parent.max(900),
        },
        FontWeight::Lighter => match parent {
            0..100 => parent,
            100..550 => 100,
            550..750 => 400,
            _ => 700,
        },
    }
}

/// The block-level version of a `display` value, for the root element.
fn blockify(display: Display) -> Display {
    match display {
        Display::Inline | Display::InlineBlock => Display::Block,
        Display::InlineFlex => Display::Flex,
        Display::InlineGrid => Display::Grid,
        Display::InlineTable => Display::Table,
        // Table parts and `contents` become plain blocks at the root.
        Display::TableRowGroup
        | Display::TableHeaderGroup
        | Display::TableFooterGroup
        | Display::TableRow
        | Display::TableCell
        | Display::TableColumnGroup
        | Display::TableColumn
        | Display::TableCaption
        | Display::Contents => Display::Block,
        other => other,
    }
}

/// The document's elements, each before its children (document order).
/// Skips `<template>` contents, which are not part of the page.
fn elements_in_order(document: &Document) -> Vec<NodeId> {
    let mut found = Vec::new();
    let mut stack = vec![document.root()];
    while let Some(id) = stack.pop() {
        let node = document.node(id);
        if matches!(node.data(), NodeData::Element(_)) {
            found.push(id);
        }
        // Children are pushed in reverse so the first is visited first.
        stack.extend(node.children().iter().rev());
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A typo in ua.css would silently drop a rule or a declaration.
    #[test]
    fn user_agent_stylesheet_parses_completely() {
        let sheet = Stylesheet::parse(USER_AGENT_CSS);
        // Count `{` and `;` outside comments.
        let mut css = String::new();
        let mut rest = USER_AGENT_CSS;
        while let Some(start) = rest.find("/*") {
            css.push_str(&rest[..start]);
            rest = rest[start..]
                .split_once("*/")
                .map_or("", |(_, after)| after);
        }
        css.push_str(rest);
        // An `@media` block holds rules, but isn't one.
        let blocks = css.matches('{').count() - css.matches("@media").count();
        assert_eq!(sheet.rules.len(), blocks, "a rule failed to parse");
        let declarations: usize = sheet.rules.iter().map(|rule| rule.declarations.len()).sum();
        assert_eq!(
            declarations,
            css.matches(';').count(),
            "a declaration failed to parse"
        );
    }

    #[test]
    fn bolder_and_lighter_follow_the_spec_table() {
        assert_eq!(resolve_weight(FontWeight::Bolder, 100), 400);
        assert_eq!(resolve_weight(FontWeight::Bolder, 400), 700);
        assert_eq!(resolve_weight(FontWeight::Bolder, 700), 900);
        assert_eq!(resolve_weight(FontWeight::Bolder, 950), 950);
        assert_eq!(resolve_weight(FontWeight::Lighter, 50), 50);
        assert_eq!(resolve_weight(FontWeight::Lighter, 400), 100);
        assert_eq!(resolve_weight(FontWeight::Lighter, 700), 400);
        assert_eq!(resolve_weight(FontWeight::Lighter, 900), 700);
    }

    /// Styling one element gives what styling them all gives it, on about
    /// 100 elements spread through each test page (with its `<style>`
    /// elements).
    #[test]
    fn one_elements_style_is_the_same_as_when_all_are_styled() {
        let folders = ["../../tests/pages", "../../tests/pages/real"];
        let mut checked = 0;
        for folder in folders {
            let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(folder);
            let entries = std::fs::read_dir(&folder).expect("test pages");
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("html") {
                    continue;
                }
                let html = std::fs::read_to_string(&path).expect("readable page");
                let document = Document::parse(&html);
                let sheets: Vec<Stylesheet> = style_sources(&document)
                    .into_iter()
                    .filter_map(|source| match source {
                        StyleSource::Inline { css, media } => {
                            Some(Stylesheet::parse_for_media(&css, &media))
                        }
                        StyleSource::Link { .. } => None,
                    })
                    .collect();
                let viewport = Viewport::default();
                let all = compute_styles(&document, &sheets, &viewport);
                let elements = elements_in_order(&document);
                let step = (elements.len() / 100).max(1);
                for &id in elements.iter().step_by(step) {
                    let one = compute_style(&document, &sheets, &viewport, id);
                    assert_eq!(one.as_ref(), all.get(id), "{} {id:?}", path.display());
                    checked += 1;
                }
            }
        }
        assert!(checked > 500, "only {checked} elements");
    }
}
