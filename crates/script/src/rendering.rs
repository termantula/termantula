//! What scripts can see of how the page looks: each element's computed
//! style (`getComputedStyle`), and where its box is (`getBoundingClientRect`
//! and `offsetWidth`...). Both are worked out when a script first asks,
//! with the stylesheets and images the browser has given, as the browser
//! does to draw the page, and kept until the page changes.
//!
//! Layout gives borders no room (the terminal doesn't draw them, except
//! tables' lines), so here, as on screen, an element's border box is its
//! padding box.
//! See <https://drafts.csswg.org/cssom/#resolved-values> and
//! <https://drafts.csswg.org/cssom-view/>

use std::collections::HashMap;
use std::sync::Arc;

use dom::{Document, NodeId};
use layout::{BoxId, PageLayout, Rect};
use rquickjs::{Ctx, Function, Object};
use style::{ComputedStyle, LengthPercentage, LengthPercentageAuto, Styles};

use crate::dom::{Shared, node};
use crate::lock;
use crate::sheets::Sheets;

/// What the browser gives for working out how the page looks, and what
/// was worked out, until the page changes.
#[derive(Default)]
pub(crate) struct Rendering {
    /// The page's stylesheets, as they stand.
    pub(crate) sheets: Sheets,
    /// What layout knows of the page's images.
    pub(crate) images: layout::Images,
    /// The styles of every element, once worked out.
    styles: Option<Arc<Styles>>,
    /// The styles of single elements worked out (with their ancestors')
    /// while the others' weren't needed.
    one_by_one: HashMap<NodeId, Option<Arc<ComputedStyle>>>,
    /// The layout, once worked out, with each element's box.
    layout: Option<Arc<Laid>>,
}

/// The page laid out, with the box of each element that has one.
struct Laid {
    layout: PageLayout,
    boxes: HashMap<NodeId, BoxId>,
}

impl Rendering {
    /// Forgets the styles and layout worked out, as the page or what it
    /// is drawn with has changed.
    pub(crate) fn forget(&mut self) {
        self.sheets.forget();
        self.forget_styles();
    }

    /// Forgets the styles and layout worked out, as a stylesheet changed,
    /// but not which stylesheets the page has.
    pub(crate) fn forget_styles(&mut self) {
        self.styles = None;
        self.one_by_one.clear();
        self.layout = None;
    }
}

/// The page's styles, worked out now if they weren't already.
///
/// Locks are taken in one order, so that two can't wait for each other:
/// the document's (held by the caller), the viewport's (let go at once),
/// then this one's.
fn styles(shared: &Shared, document: &Document) -> Arc<Styles> {
    let viewport = *lock(&shared.viewport);
    let mut rendering = lock(&shared.rendering);
    if let Some(styles) = &rendering.styles {
        return Arc::clone(styles);
    }
    let sheets = rendering.sheets.list(document);
    let styles = Arc::new(style::compute_styles(document, &sheets, &viewport));
    rendering.styles = Some(Arc::clone(&styles));
    styles
}

/// The style of `element`: from the page's styles if they have been
/// worked out, else worked out for it (and its ancestors) alone, which is
/// quicker when a script changes the page and asks again, over and over.
/// `None` if it isn't in the page.
fn style_of(shared: &Shared, document: &Document, element: NodeId) -> Option<Arc<ComputedStyle>> {
    let viewport = *lock(&shared.viewport);
    let mut rendering = lock(&shared.rendering);
    if let Some(styles) = &rendering.styles {
        return styles.get(element).cloned().map(Arc::new);
    }
    if let Some(style) = rendering.one_by_one.get(&element) {
        return style.clone();
    }
    let sheets = rendering.sheets.list(document);
    let style = style::compute_style(document, &sheets, &viewport, element).map(Arc::new);
    rendering.one_by_one.insert(element, style.clone());
    style
}

/// The page laid out, worked out now if it wasn't already.
fn laid_out(shared: &Shared, document: &Document) -> Arc<Laid> {
    if let Some(laid) = &lock(&shared.rendering).layout {
        return Arc::clone(laid);
    }
    let styles = styles(shared, document);
    let width = lock(&shared.viewport).width;
    let mut rendering = lock(&shared.rendering);
    let layout = layout::layout_page_with_images(document, &styles, width, &rendering.images);
    let mut boxes = HashMap::new();
    for id in layout.tree.ids() {
        if let Some(node) = layout.tree.get(id).node {
            boxes.entry(node).or_insert(id);
        }
    }
    let laid = Arc::new(Laid { layout, boxes });
    rendering.layout = Some(Arc::clone(&laid));
    laid
}

/// Where `element`'s box is, with its style, if it has a box that was
/// placed.
fn placed(laid: &Laid, styles: &Styles, element: NodeId) -> Option<(Rect, ComputedStyle)> {
    let id = *laid.boxes.get(&element)?;
    let rect = laid.layout.rect(id)?;
    Some((rect, styles.get(element)?.clone()))
}

/// A length or percentage in pixels, a percentage being of `base`.
fn pixels(value: LengthPercentage, base: f32) -> f32 {
    value.resolve(base)
}

/// The width of the content box of `element`'s parent, which percentages
/// of margins and paddings are of: the page's width for the root.
fn containing_width(laid: &Laid, styles: &Styles, document: &Document, element: NodeId) -> f32 {
    let parent = document.node(element).parent();
    let content = parent.and_then(|parent| {
        let (rect, style) = placed(laid, styles, parent)?;
        let padding: f32 = [1, 3]
            .into_iter()
            .map(|side| pixels(style.padding[side], rect.width).max(0.0))
            .sum();
        Some(rect.width - padding)
    });
    content.unwrap_or(laid.layout.width)
}

/// A number of pixels as CSS text.
fn px(value: f32) -> String {
    format!("{value}px")
}

/// The value `getComputedStyle` gives for `property` of `element`: its
/// computed value, but for sizes, margins and paddings, which are in
/// pixels from layout when the element has a box, as in browsers.
fn resolved(
    shared: &Shared,
    document: &Document,
    element: NodeId,
    property: &str,
) -> Option<String> {
    let style = style_of(shared, document, element)?;
    let computed = style::computed_value(&style, property)?;
    let sizes = matches!(property, "width" | "height");
    let sided = ["margin-", "padding-"]
        .iter()
        .find_map(|prefix| property.strip_prefix(prefix).map(|side| (*prefix, side)));
    if !sizes && sided.is_none() {
        return Some(computed);
    }
    let styles = styles(shared, document);
    let laid = laid_out(shared, document);
    let Some((rect, style)) = placed(&laid, &styles, element) else {
        return Some(computed);
    };
    let base = containing_width(&laid, &styles, document, element);
    let padding: [f32; 4] = std::array::from_fn(|side| pixels(style.padding[side], base).max(0.0));
    if sizes {
        // `width` and `height` don't apply to inline boxes: theirs are
        // `auto`.
        if style.display.as_css() == "inline" {
            return Some("auto".to_string());
        }
        // Layout gives borders no room (the terminal doesn't draw them),
        // so the border box is the padding box.
        let border_box = style.box_sizing.as_css() == "border-box";
        let value = if property == "width" {
            if border_box {
                rect.width
            } else {
                rect.width - padding[1] - padding[3]
            }
        } else if border_box {
            rect.height
        } else {
            rect.height - padding[0] - padding[2]
        };
        return Some(px(value.max(0.0)));
    }
    let (prefix, side) = sided?;
    let index = ["top", "right", "bottom", "left"]
        .iter()
        .position(|&name| name == side)?;
    if prefix == "padding-" {
        return Some(px(padding[index]));
    }
    Some(px(match style.margin[index] {
        LengthPercentageAuto::Px(value) => value,
        LengthPercentageAuto::Percent(percent) => base * percent / 100.0,
        LengthPercentageAuto::Calc { .. } | LengthPercentageAuto::Clamp { .. } => {
            style.margin[index].resolve(base).unwrap_or(0.0)
        }
        // Both side margins `auto` centre the box: each is half the room
        // left. Any other `auto` margin is taken as 0.
        LengthPercentageAuto::Auto
            if (index == 1 || index == 3)
                && style.margin[1] == LengthPercentageAuto::Auto
                && style.margin[3] == LengthPercentageAuto::Auto =>
        {
            ((base - rect.width) / 2.0).max(0.0)
        }
        LengthPercentageAuto::Auto => 0.0,
    }))
}

/// Adds the functions for styles and layout to `functions`.
pub(crate) fn install<'js>(
    ctx: &Ctx<'js>,
    functions: &Object<'js>,
    shared: &Arc<Shared>,
) -> rquickjs::Result<()> {
    // `getComputedStyle(element)[property]`: `None` for a property not
    // known, or an element with no style (one not in the page).
    let s = Arc::clone(shared);
    functions.set(
        "computedStyle",
        Function::new(ctx.clone(), move |id: u32, property: String| {
            let document = lock(&s.document);
            let element = node(&document, id)?;
            resolved(&s, &document, element, &property)
        })?,
    )?;

    functions.set(
        "computedProperties",
        Function::new(ctx.clone(), || -> Vec<String> {
            style::COMPUTED_PROPERTIES
                .iter()
                .map(|name| name.to_string())
                .collect()
        })?,
    )?;

    // Where `id`'s box is, in pixels from the top left of the page: its
    // border box's left, top, width and height. `None` if it has no box.
    let s = Arc::clone(shared);
    functions.set(
        "boxOf",
        Function::new(ctx.clone(), move |id: u32| -> Option<Vec<f64>> {
            let document = lock(&s.document);
            let element = node(&document, id)?;
            let styles = styles(&s, &document);
            let laid = laid_out(&s, &document);
            let (rect, _) = placed(&laid, &styles, element)?;
            Some(
                [rect.x, rect.y, rect.width, rect.height]
                    .into_iter()
                    .map(f64::from)
                    .collect(),
            )
        })?,
    )?;

    // The natural width and height of the image of `id`, an `<img>`, once
    // it has loaded; 0 and 0 if it couldn't be. `None` while it hasn't
    // (or images aren't shown, so it isn't fetched).
    let s = Arc::clone(shared);
    functions.set(
        "imageOf",
        Function::new(ctx.clone(), move |id: u32| -> Option<Vec<f64>> {
            let src = {
                let document = lock(&s.document);
                let element = node(&document, id)?;
                let src = document.node(element).as_element()?.attribute("src")?;
                src.trim().to_string()
            };
            let rendering = lock(&s.rendering);
            let images = &rendering.images;
            if images.failed.contains(&src) {
                return Some(vec![0.0, 0.0]);
            }
            let &(width, height) = images.sizes.get(&src)?;
            Some(vec![f64::from(width), f64::from(height)])
        })?,
    )?;

    // The size of the whole page laid out: its width and height.
    let s = Arc::clone(shared);
    functions.set(
        "pageSize",
        Function::new(ctx.clone(), move || -> Vec<f64> {
            let document = lock(&s.document);
            let laid = laid_out(&s, &document);
            vec![f64::from(laid.layout.width), f64::from(laid.layout.height)]
        })?,
    )?;
    Ok(())
}
