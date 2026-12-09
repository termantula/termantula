//! Drawing SVG images into pixels, with `resvg`.

use image::{DynamicImage, RgbaImage};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{self, ImageHrefResolver, Options, Resolvers, Tree};

/// How many times its natural size a small SVG is drawn, so that it stays
/// sharp when the terminal shows it larger than that (as it does on a
/// screen with more pixels per cell than Termantula assumes).
const OVERSAMPLE: f32 = 4.0;

/// Whether `bytes` look like an SVG document: XML text with an `<svg`
/// element near the start.
pub(crate) fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
    let text = head.trim_start_matches(['\u{feff}', ' ', '\t', '\n', '\r']);
    text.starts_with('<') && text.contains("<svg")
}

/// Draws an SVG document into an image no wider or taller than
/// `max_side`, and gives its natural width and height in CSS pixels.
pub(crate) fn render(bytes: &[u8], max_side: u32) -> Result<(DynamicImage, u32, u32), String> {
    // Images inside the SVG may only come from `data:` URLs: the default
    // would read any path on this computer.
    let resolvers = Resolvers {
        image_href: ImageHrefResolver {
            resolve_data: ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_: &str, _: &Options, _: &Resolvers| None),
        },
    };
    let tree = Tree::from_data(bytes, &Options::default(), &resolvers)
        .map_err(|error: usvg::Error| error.to_string())?;
    let size = tree.size();
    let (width, height) = (size.width(), size.height());
    if !(width.is_finite() && height.is_finite() && width >= 1.0 && height >= 1.0) {
        return Err("the SVG has no size".to_string());
    }
    let scale = (max_side as f32 / width.max(height)).min(OVERSAMPLE);
    let pixels = |side: f32| ((side * scale).round() as u32).clamp(1, max_side);
    let mut pixmap = Pixmap::new(pixels(width), pixels(height))
        .ok_or_else(|| "the SVG is too large to draw".to_string())?;
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let (pixmap_width, pixmap_height) = (pixmap.width(), pixmap.height());
    let image = RgbaImage::from_raw(pixmap_width, pixmap_height, pixmap.take_demultiplied())
        .ok_or_else(|| "the SVG could not be drawn".to_string())?;
    Ok((
        DynamicImage::ImageRgba8(image),
        width.round() as u32,
        height.round() as u32,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12">
        <rect width="12" height="12" fill="red"/></svg>"#;

    #[test]
    fn svg_documents_are_recognised() {
        assert!(looks_like_svg(SQUARE.as_bytes()));
        assert!(looks_like_svg(
            b"\xef\xbb\xbf<?xml version=\"1.0\"?>\n<!-- A logo -->\n<svg/>"
        ));
        assert!(!looks_like_svg(b"<html><body>Not found</body></html>"));
        assert!(!looks_like_svg(b"\x89PNG\r\n"));
    }

    #[test]
    fn an_svg_is_drawn_sharper_than_its_natural_size() {
        let (image, width, height) = render(SQUARE.as_bytes(), 2048).expect("render");
        assert_eq!((width, height), (24, 12));
        assert_eq!((image.width(), image.height()), (96, 48));
        let image = image.to_rgba8();
        // The red square on the left, nothing on the right.
        assert_eq!(image.get_pixel(10, 10).0, [255, 0, 0, 255]);
        assert_eq!(image.get_pixel(90, 10).0[3], 0);
    }

    #[test]
    fn a_large_svg_is_drawn_smaller() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4000 1000"/>"#;
        let (image, width, height) = render(svg.as_bytes(), 2048).expect("render");
        assert_eq!((width, height), (4000, 1000));
        assert_eq!((image.width(), image.height()), (2048, 512));
    }

    #[test]
    fn an_svg_cannot_read_local_files() {
        let folder = std::env::temp_dir().join(format!("termantula-svg-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("temp folder");
        let inner = folder.join("inner.svg");
        std::fs::write(&inner, SQUARE).expect("write");
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12">
            <image href="{}" width="24" height="12"/></svg>"#,
            inner.display()
        );
        let (image, _, _) = render(svg.as_bytes(), 2048).expect("render");
        assert_eq!(image.to_rgba8().get_pixel(10, 10).0[3], 0);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn broken_svgs_are_errors() {
        assert!(render(b"<svg", 2048).is_err());
        assert!(render(b"<svg xmlns='http://www.w3.org/2000/svg' width='0'/>", 2048).is_err());
    }
}
