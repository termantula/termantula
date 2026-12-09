//! Images (`<img>`, and inline `<svg>`), as layout sees them: boxes of a size, with the
//! address of what to draw in them. Fetching and decoding them, and
//! drawing them, are for whoever shows the page.

use std::collections::{HashMap, HashSet};

use dom::{Attribute, Document, Element, NodeId};
use style::{ComputedStyle, LengthPercentageAuto, Paint, Rgba, Styles};

use crate::flow::{CELL_WIDTH, LINE_HEIGHT};

/// What layout knows of a page's images.
#[derive(Debug, Clone, Default)]
pub struct Images {
    /// Whether images are shown. When they aren't (as with `--dump`), each
    /// is shown as its `alt` text.
    pub shown: bool,
    /// The natural size, in CSS pixels across and down, of each image that
    /// has loaded, by its `src` as written in the page.
    pub sizes: HashMap<String, (f32, f32)>,
    /// The `src` of each image that could not be loaded or decoded. Each
    /// is shown as its `alt` text, as if images weren't shown.
    pub failed: HashSet<String>,
    /// The colour that text is shown in when the page leaves it to the
    /// terminal, if known: for drawing inline SVGs in `currentColor`.
    /// (`None`: black, as in a browser.)
    pub text_color: Option<Rgba>,
}

/// An image in the box tree.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageBox {
    /// Its address, as written in the page's `src` attribute.
    pub src: String,
    /// Its size in CSS pixels, across and down, if it is known: from CSS,
    /// its `width` and `height` attributes, or the image once loaded.
    /// Until then, the image is shown as its `alt` text.
    pub size: Option<(f32, f32)>,
}

impl ImageBox {
    /// How tall it is when it is `width` pixels wide: in proportion,
    /// unless its height is set.
    pub(crate) fn height_at(&self, width: f32) -> f32 {
        match self.size {
            Some((natural_width, natural_height)) if natural_width > 0.0 => {
                natural_height * width / natural_width
            }
            _ => 0.0,
        }
    }

    /// Whether it fits in a line of text: no taller than a row (and a
    /// half, as it is rounded to one). It is then a few cells in the line,
    /// like a wide character, rather than a block of its own.
    pub(crate) fn fits_in_a_line(&self) -> bool {
        self.size
            .is_some_and(|(_, height)| height <= LINE_HEIGHT * 1.5)
    }

    /// How many columns it takes in a line of text.
    pub(crate) fn columns(&self) -> usize {
        self.size.map_or(0, |(width, _)| {
            (width / CELL_WIDTH).round().max(1.0) as usize
        })
    }
}

/// The size an image with style `style` is drawn at, in CSS pixels, if it
/// can be known, given its `natural` size if it has loaded. A width given
/// as a percentage is resolved in layout: the width here is then the
/// natural one, for the proportions.
/// See https://www.w3.org/TR/CSS2/visudet.html#inline-replaced-width
pub(crate) fn image_size(style: &ComputedStyle, natural: Option<(f32, f32)>) -> Option<(f32, f32)> {
    let px = |value: LengthPercentageAuto| match value {
        LengthPercentageAuto::Px(px) => Some(px),
        LengthPercentageAuto::Auto
        | LengthPercentageAuto::Percent(_)
        | LengthPercentageAuto::Calc { .. } => None,
    };
    let width = px(style.width);
    let height = px(style.height);
    let size = match (width, height, natural) {
        (Some(width), Some(height), _) => (width, height),
        // One side set: the other in proportion.
        (Some(width), None, Some((natural_width, natural_height))) if natural_width > 0.0 => {
            (width, width * natural_height / natural_width)
        }
        (None, Some(height), Some((natural_width, natural_height))) if natural_height > 0.0 => {
            (height * natural_width / natural_height, height)
        }
        (None, None, Some(natural)) => natural,
        _ => return None,
    };
    let (width, height) = size;
    (width.is_finite() && height.is_finite() && width >= 0.0 && height >= 0.0).then_some(size)
}

/// An inline `<svg>` element `id`, as the address of an SVG image: a
/// `data:` URL of its markup. The `fill`, `stroke` and `color` the page's
/// stylesheets give its elements are written into it, as attributes; text
/// whose `color` is the terminal's own is taken to be `text_color`, for
/// `currentColor`. The symbols its `<use>` elements show from elsewhere in
/// the page are copied into it.
pub(crate) fn svg_source(
    document: &Document,
    styles: &Styles,
    id: NodeId,
    text_color: Option<Rgba>,
) -> String {
    let attributes = |node: NodeId| {
        let mut attributes = Vec::new();
        let Some(style) = styles.get(node) else {
            return attributes;
        };
        // What the element would inherit anyway, written on its parent (or
        // for the `<svg>`, nothing yet).
        let parent = document
            .node(node)
            .parent()
            .filter(|_| node != id)
            .and_then(|parent| styles.get(parent));
        let mut add = |name: &str, value: String| {
            attributes.push(Attribute {
                name: name.to_string(),
                value,
            });
        };
        let color = if node == id {
            style.color.or(text_color)
        } else {
            style.color
        };
        if let Some(color) = color
            && parent.is_none_or(|parent| parent.color != style.color)
        {
            add("color", Paint::Color(color).as_svg());
        }
        if let Some(fill) = style.fill
            && parent.is_none_or(|parent| parent.fill != style.fill)
        {
            add("fill", fill.as_svg());
        }
        if let Some(stroke) = style.stroke
            && parent.is_none_or(|parent| parent.stroke != style.stroke)
        {
            add("stroke", stroke.as_svg());
        }
        attributes
    };
    let xml = document.outer_xml(id, &attributes, &used_from_outside(document, id));
    let mut url = String::from("data:image/svg+xml,");
    for byte in xml.bytes() {
        if byte.is_ascii_alphanumeric() || b" -._~!$'()*+,;=:@/?".contains(&byte) {
            url.push(char::from(byte));
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

/// The elements outside element `id` that `<use href="#…">` elements in it
/// refer to, such as the `<symbol>`s of an icon sprite.
fn used_from_outside(document: &Document, id: NodeId) -> Vec<NodeId> {
    let inside = |mut node: NodeId| loop {
        if node == id {
            return true;
        }
        match document.node(node).parent() {
            Some(parent) => node = parent,
            None => return false,
        }
    };
    let mut used = Vec::new();
    let mut stack = vec![id];
    while let Some(node) = stack.pop() {
        if let Some(element) = document.node(node).as_element()
            && element.name() == "use"
            && let Some(target) = element
                .attribute("href")
                .and_then(|href| href.strip_prefix('#'))
                .and_then(|target| document.element_by_id(target))
            && !inside(target)
            && !used.contains(&target)
        {
            used.push(target);
        }
        stack.extend(document.node(node).children());
    }
    used
}

/// The size an inline `<svg>` asks for, in CSS pixels: from its `width`
/// and `height` attributes, or its `viewBox`. With neither, the default
/// size of a replaced element, 300 by 150.
///
/// A browser makes an `<svg>` with a `viewBox` and no size as wide as its
/// container; here it is the size of its `viewBox`, as most are icons.
/// See https://svgwg.org/svg2-draft/geometry.html#Sizing
pub(crate) fn svg_size(element: &Element) -> (f32, f32) {
    let length = |name: &str| {
        let value = element.attribute(name)?.trim();
        let number = value.strip_suffix("px").unwrap_or(value).trim();
        number
            .parse::<f32>()
            .ok()
            .filter(|n| n.is_finite() && *n >= 0.0)
    };
    let view_box = element.attribute("viewBox").and_then(|value| {
        let numbers: Vec<f32> = value
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|part| !part.is_empty())
            .map(|part| part.parse::<f32>().ok())
            .collect::<Option<_>>()?;
        match numbers[..] {
            [_, _, width, height]
                if width > 0.0 && height > 0.0 && width.is_finite() && height.is_finite() =>
            {
                Some((width, height))
            }
            _ => None,
        }
    });
    match (length("width"), length("height"), view_box) {
        (Some(width), Some(height), _) => (width, height),
        (Some(width), None, Some((view_width, view_height))) => {
            (width, width * view_height / view_width)
        }
        (None, Some(height), Some((view_width, view_height))) => {
            (height * view_width / view_height, height)
        }
        (Some(width), None, None) => (width, 150.0),
        (None, Some(height), None) => (300.0, height),
        (None, None, Some(view_box)) => view_box,
        (None, None, None) => (300.0, 150.0),
    }
}
