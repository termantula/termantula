//! Images (`<img>`), as layout sees them: boxes of a size, with the
//! address of what to draw in them. Fetching and decoding them, and
//! drawing them, are for whoever shows the page.

use std::collections::{HashMap, HashSet};

use style::{ComputedStyle, LengthPercentageAuto};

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
        LengthPercentageAuto::Auto | LengthPercentageAuto::Percent(_) => None,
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
