//! Tests for images (`<img>` and inline `<svg>`): their boxes, when images
//! are shown.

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

/// The `src` of each image in `layout`, in order.
fn image_sources(layout: &termantula_layout::PageLayout) -> Vec<String> {
    let mut sources = Vec::new();
    let mut stack: Vec<termantula_layout::BoxId> = layout.tree.root().into_iter().collect();
    while let Some(id) = stack.pop() {
        let layout_box = layout.tree.get(id);
        if let Some(image) = &layout_box.image {
            sources.push(image.src.clone());
        }
        stack.extend(layout_box.children.iter().rev());
    }
    sources
}

#[test]
fn an_inline_svg_is_an_image_of_its_markup() {
    let html = "<p style='margin: 0; color: #f00'>An \
                <svg id=s viewBox='0 0 24 24' width=16><use href='#dot'/></svg> icon</p>\
                <svg style='display: none'><symbol id=dot><circle r=1 /></symbol></svg>";
    let (document, layout) = lay_out_with_images(html, 320.0, &shown(&[]));
    // As wide as it says, as tall as its `viewBox` makes it: in the line.
    let icon = rect_in(&document, &layout, "s");
    assert_eq!(
        (icon.x, icon.y, icon.width, icon.height),
        (24.0, 0.0, 16.0, 16.0)
    );
    assert_eq!(screen_of(&layout), ["An    icon"]);
    // Drawn in the text's colour, with the symbol it uses.
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" color=\"rgba(255,0,0,1)\" id=\"s\" \
               viewBox=\"0 0 24 24\" width=\"16\"><use href=\"#dot\"/><defs>\
               <symbol id=\"dot\"><circle r=\"1\"/></symbol></defs></svg>";
    let sources = image_sources(&layout);
    assert_eq!(sources.len(), 1);
    let encoded = sources[0]
        .strip_prefix("data:image/svg+xml,")
        .expect("a data: URL");
    // What a URL can't hold, or would read as its end, is escaped.
    assert!(!encoded.contains(['<', '>', '"', '#']), "{encoded}");
    let decoded = url_decoded(encoded);
    assert_eq!(decoded, svg);
}

#[test]
fn an_inline_svg_is_painted_as_the_page_says() {
    // BBC's logo and icons: `fill` from the stylesheet, in `currentColor`,
    // which is the terminal's own text colour.
    let html = "<style>.icon { fill: currentcolor } .icon .dot { fill: #00f; stroke: none }</style>\
                <p><svg class=icon viewBox='0 0 24 24' width=16>\
                <g><path d='M0 0h24'/><circle class=dot r=1 /></g></svg></p>";
    let images = Images {
        text_color: Some(termantula_layout::Rgba {
            red: 229,
            green: 229,
            blue: 229,
            alpha: 255,
        }),
        ..shown(&[])
    };
    let (_, layout) = lay_out_with_images(html, 320.0, &images);
    let sources = image_sources(&layout);
    let encoded = sources[0]
        .strip_prefix("data:image/svg+xml,")
        .expect("a data: URL");
    // Written where it is set, and inherited from there inside the SVG.
    assert_eq!(
        url_decoded(encoded),
        "<svg xmlns=\"http://www.w3.org/2000/svg\" color=\"rgba(229,229,229,1)\" \
         fill=\"currentColor\" class=\"icon\" viewBox=\"0 0 24 24\" width=\"16\">\
         <g><path d=\"M0 0h24\"/><circle fill=\"rgba(0,0,255,1)\" stroke=\"none\" \
         class=\"dot\" r=\"1\"/></g></svg>"
    );
}

#[test]
fn without_images_an_inline_svg_is_left_out() {
    let html = "<p style='margin: 0'>An <svg viewBox='0 0 24 24' width=16></svg> icon</p>";
    assert_eq!(screen(html, 320.0), ["An icon"]);
}

#[test]
fn an_inline_svg_without_a_size_is_300_by_150() {
    let html = "<svg id=s></svg>";
    let (document, layout) = lay_out_with_images(html, 640.0, &shown(&[]));
    let svg = rect_in(&document, &layout, "s");
    assert_eq!((svg.width, svg.height), (300.0, 150.0));
}

/// `text` with each `%XX` turned back into its byte.
fn url_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).expect("hex");
            out.push(u8::from_str_radix(hex, 16).expect("hex"));
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).expect("UTF-8")
}
