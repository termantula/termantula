//! The styles of painted text (colours, bold, italic and lines), as
//! `dump_styles` shows them. These began as the tests of the old text
//! renderer.

use dom::Document;
use layout::layout_page;
use style::{Rgba, StyleSource, Stylesheet, Viewport, compute_styles, style_sources};
use termantula_paint::{DisplayList, paint};
use url::Url;

fn render(html: &str, width: usize) -> DisplayList {
    let document = Document::parse(html);
    let sheets: Vec<Stylesheet> = style_sources(&document)
        .into_iter()
        .filter_map(|source| match source {
            StyleSource::Inline { css, media } => Some(Stylesheet::parse_for_media(&css, &media)),
            StyleSource::Link { .. } => None,
        })
        .collect();
    let styles = compute_styles(&document, &sheets, &Viewport::default());
    let layout = layout_page(&document, &styles, width as f32 * layout::CELL_WIDTH);
    let base = Url::parse("https://example.com/").expect("valid URL");
    paint(&layout, &document, &base)
}

/// The styled stretches of a page, as `dump_styles` shows them.
fn styles(html: &str) -> String {
    render(html, 80).dump_styles()
}

/// The style of the first cell of `row` that has text in it.
fn style_at(html: &str, row: usize) -> layout::TextStyle {
    let grid = termantula_paint::Grid::new(&render(html, 80));
    grid.row(row)
        .iter()
        .find(|cell| cell.symbol != " ")
        .map(|cell| cell.style)
        .unwrap_or_default()
}

fn rgb(red: u8, green: u8, blue: u8) -> Option<Rgba> {
    Some(Rgba {
        red,
        green,
        blue,
        alpha: 255,
    })
}

#[test]
fn plain_text_has_no_styled_spans() {
    assert_eq!(styles("<p>Just text, <span>even in a span</span>.</p>"), "");
}

#[test]
fn bold_italic_and_lines() {
    assert_eq!(
        styles("<p>a <b>bold</b> <i>italic</i> <u>under</u> <s>struck</s> b</p>"),
        "1:3 \"bold\"  bold\n\
         1:8 \"italic\"  italic\n\
         1:15 \"under\"  underline\n\
         1:21 \"struck\"  line-through\n"
    );
}

#[test]
fn nested_styles_combine() {
    assert_eq!(
        styles("<p><b>bold <i>both</i></b></p>"),
        "1:1 \"bold \"  bold\n\
         1:6 \"both\"  bold italic\n"
    );
}

#[test]
fn collapsed_spaces_take_the_style_of_the_text_before_them() {
    // The space between "a" and the link is not underlined.
    assert_eq!(
        styles("<p>a <a href=/x>link</a> b</p>"),
        "1:3 \"[1]link\"  #0000ee underline\n"
    );
}

#[test]
fn colours_come_from_css() {
    assert_eq!(
        styles(
            "<style>p { color: #333 } em { color: rgb(200, 0, 0) } a { color: var(--c, teal) }</style>\
             <p>Grey <em>red</em> <a href=/>teal</a></p>"
        ),
        "1:1 \"Grey \"  #333333\n\
         1:6 \"red\"  #c80000 italic\n\
         1:9 \" \"  #333333\n\
         1:10 \"[1]teal\"  #008080 underline\n"
    );
}

#[test]
fn inline_backgrounds_are_drawn_over_block_backgrounds() {
    // The <div>'s background fills its whole width, behind its text.
    let page = render(
        "<style>div { background: navy } code { background: #eee } mark { background: yellow }</style>\
         <div>Run <code>cargo <mark>test</mark></code> now</div>",
        20,
    );
    assert_eq!(
        page.dump_styles(),
        "1:1 \"Run \"  on #000080\n\
         1:5 \"cargo \"  on #eeeeee\n\
         1:11 \"test\"  on #ffff00\n\
         1:15 \" now  \"  on #000080\n"
    );
}

#[test]
fn decoration_lines_go_through_descendants() {
    // `text-decoration` is not inherited, but the line is drawn through
    // the child's text anyway, even when the child says `none`.
    assert_eq!(
        styles(
            "<p style='text-decoration: underline'>a <span style='text-decoration: none'>b</span></p>"
        ),
        "1:1 \"a b\"  underline\n"
    );
}

#[test]
fn styles_follow_text_onto_wrapped_lines() {
    let page = render("<p>one <b>two three four</b> five</p>", 12);
    assert_eq!(
        page.dump_styles(),
        "1:5 \"two\"  bold\n\
         2:1 \"three four\"  bold\n",
        "the space at the end of row 1 is not drawn, so not styled"
    );
}

#[test]
fn spans_count_columns_not_bytes() {
    // Each of 日本 is two columns.
    assert_eq!(styles("<p>日本 <b>語</b></p>"), "1:6 \"語\"  bold\n");
}

#[test]
fn indented_and_list_text_is_offset_by_the_indent() {
    assert_eq!(
        styles("<ul><li><b>item</b></li></ul><blockquote><i>quote</i></blockquote>"),
        "1:6 \"item\"  bold\n\
         3:6 \"quote\"  italic\n"
    );
}

#[test]
fn headings_are_bold() {
    assert_eq!(
        style_at("<h3>Title</h3>", 0),
        layout::TextStyle {
            bold: true,
            ..layout::TextStyle::default()
        }
    );
}

#[test]
fn the_top_headings_are_underlined() {
    // A terminal has one size of text, so the built-in stylesheet underlines
    // h1 and h2 instead.
    assert_eq!(
        styles("<h1>One</h1><h2>Two</h2><h3>Three</h3>"),
        "1:1 \"One\"  bold underline\n\
         3:1 \"Two\"  bold underline\n\
         5:1 \"Three\"  bold\n"
    );
}

#[test]
fn page_colours_inherit_to_the_text() {
    assert_eq!(
        style_at("<body style='color: #202122'><p>text</p>", 0).color,
        rgb(0x20, 0x21, 0x22)
    );
}

#[test]
fn preformatted_text_keeps_its_styles() {
    assert_eq!(
        styles("<pre>let <b>x</b>\n\tsay <i>hi</i></pre>"),
        "1:5 \"x\"  bold\n\
         2:13 \"hi\"  italic\n"
    );
}
