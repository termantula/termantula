//! Tests for images (`<img>`): their boxes, when images are shown.

mod common;

use common::{lay_out_with_images, rect_in, screen, screen_of};
use termantula_layout::Images;

/// Images shown, with these natural sizes, by `src`.
fn shown(sizes: &[(&str, (f32, f32))]) -> Images {
    Images {
        shown: true,
        sizes: sizes
            .iter()
            .map(|&(src, size)| (src.to_string(), size))
            .collect(),
        ..Images::default()
    }
}

#[test]
fn without_images_an_image_is_its_alt_text() {
    let html =
        "<p style='margin: 0'>A <img src=a.png alt='big spider' width=160 height=80> here</p>";
    assert_eq!(screen(html, 320.0), ["A big spider here"]);
}

#[test]
fn its_size_can_come_from_its_attributes() {
    // A box that size, before it has loaded: taller than a line, so a
    // block of its own.
    let html =
        "<p style='margin: 0'>Before <img id=i src=a.png alt=Spider width=160 height=80> after</p>";
    let (document, layout) = lay_out_with_images(html, 320.0, &shown(&[]));
    let image = rect_in(&document, &layout, "i");
    assert_eq!(
        (image.x, image.y, image.width, image.height),
        (0.0, 16.0, 160.0, 80.0)
    );
    assert_eq!(screen_of(&layout), ["Before", "", "", "", "", "", "after"]);
}

#[test]
fn an_image_of_unknown_size_is_its_alt_text_until_it_loads() {
    let html = "<p style='margin: 0'><img id=i src=a.png alt=Spider></p>";
    let (_, layout) = lay_out_with_images(html, 320.0, &shown(&[]));
    assert_eq!(screen_of(&layout), ["Spider"]);
    let (document, layout) = lay_out_with_images(html, 320.0, &shown(&[("a.png", (96.0, 48.0))]));
    let image = rect_in(&document, &layout, "i");
    assert_eq!((image.width, image.height), (96.0, 48.0));
}

#[test]
fn it_keeps_its_proportions() {
    // Narrowed by `max-width`, and from one side set in CSS.
    let html = "<img id=a src=a.png style='max-width: 100%'>\
                <img id=b src=a.png style='width: 80px'>\
                <img id=c src=a.png style='width: 50%'>";
    let (document, layout) = lay_out_with_images(html, 320.0, &shown(&[("a.png", (640.0, 320.0))]));
    let size = |id| {
        let rect = rect_in(&document, &layout, id);
        (rect.width, rect.height)
    };
    assert_eq!(size("a"), (320.0, 160.0));
    assert_eq!(size("b"), (80.0, 40.0));
    assert_eq!(size("c"), (160.0, 80.0));
}

#[test]
fn a_small_image_sits_in_its_line_of_text() {
    let html = "<p style='margin: 0'>An <img id=i src=icon.png width=16 height=16> icon</p>";
    let (document, layout) = lay_out_with_images(html, 320.0, &shown(&[]));
    let icon = rect_in(&document, &layout, "i");
    assert_eq!((icon.x, icon.y, icon.width), (24.0, 0.0, 16.0));
    // Two cells of room in the line, which the image is drawn over.
    assert_eq!(screen_of(&layout), ["An    icon"]);
}

#[test]
fn a_floated_image_has_text_beside_it() {
    let html = "<img id=i src=a.png width=80 height=32 style='float: left'>\
                <p style='margin: 0'>Text beside the image</p>";
    let (document, layout) = lay_out_with_images(html, 320.0, &shown(&[]));
    let image = rect_in(&document, &layout, "i");
    assert_eq!(
        (image.x, image.y, image.width, image.height),
        (0.0, 0.0, 80.0, 32.0)
    );
    assert_eq!(screen_of(&layout), ["          Text beside the image"]);
}

#[test]
fn an_image_too_small_to_draw_is_left_out() {
    let html = "<p style='margin: 0'>A<img src=pixel.gif width=1 height=1 alt=''>B</p>";
    let (_, layout) = lay_out_with_images(html, 320.0, &shown(&[]));
    assert_eq!(screen_of(&layout), ["AB"]);
}
