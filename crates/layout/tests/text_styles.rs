//! Tests for the styles of rendered text: colours, bold, italic and lines.

use dom::Document;
use style::{Rgba, StyleSource, Stylesheet, Viewport, compute_styles, style_sources};
use termantula_layout::{Span, TextPage, TextStyle, render_text};
use url::Url;

fn render(html: &str, width: usize) -> TextPage {
    let document = Document::parse(html);
    let sheets: Vec<Stylesheet> = style_sources(&document)
        .into_iter()
        .filter_map(|source| match source {
            StyleSource::Inline { css, media } => Some(Stylesheet::parse_for_media(&css, &media)),
            StyleSource::Link { .. } => None,
        })
        .collect();
    let styles = compute_styles(&document, &sheets, &Viewport::default());
    let base = Url::parse("https://example.com/").expect("valid URL");
    render_text(&document, &styles, &base, width)
}

/// The styled stretches of a page, as `dump_styles` shows them.
fn styles(html: &str) -> String {
    render(html, 80).dump_styles()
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
    let page = render("<p>Just text, <span>even in a span</span>.</p>", 80);
    assert!(page.styled.is_empty());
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
fn inline_backgrounds_are_kept_and_block_backgrounds_are_not_yet() {
    assert_eq!(
        styles(
            "<style>div { background: navy } code { background: #eee } mark { background: yellow }</style>\
             <div>Run <code>cargo <mark>test</mark></code> now</div>"
        ),
        "1:5 \"cargo \"  on #eeeeee\n\
         1:11 \"test\"  on #ffff00\n"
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
    assert_eq!(page.lines, ["one two", "three four", "five"]);
    let spans: Vec<Span> = page.styled.iter().map(|styled| styled.span).collect();
    assert_eq!(
        spans,
        [
            Span {
                line: 0,
                start: 4,
                end: 7
            },
            Span {
                line: 1,
                start: 0,
                end: 10
            },
        ],
        "the space at the end of line 1 is trimmed, so not styled"
    );
}

#[test]
fn spans_count_columns_not_bytes() {
    let page = render("<p>日本 <b>語</b></p>", 80);
    assert_eq!(page.styled.len(), 1);
    let span = page.styled[0].span;
    assert_eq!(
        (span.start, span.end),
        (5, 7),
        "each of 日本 is two columns"
    );
}

#[test]
fn indented_and_list_text_is_offset_by_the_indent() {
    assert_eq!(
        styles("<ul><li><b>item</b></li></ul><blockquote><i>quote</i></blockquote>"),
        "1:5 \"item\"  bold\n\
         3:5 \"quote\"  italic\n"
    );
}

#[test]
fn headings_are_bold() {
    let page = render("<h3>Title</h3>", 80);
    assert_eq!(
        page.styled[0].style,
        TextStyle {
            bold: true,
            ..TextStyle::default()
        }
    );
}

#[test]
fn page_colours_inherit_to_the_text() {
    let page = render("<body style='color: #202122'><p>text</p>", 80);
    assert_eq!(page.styled[0].style.color, rgb(0x20, 0x21, 0x22));
}

#[test]
fn preformatted_text_keeps_its_styles() {
    assert_eq!(
        styles("<pre>let <b>x</b>\n\tsay <i>hi</i></pre>"),
        "1:5 \"x\"  bold\n\
         2:13 \"hi\"  italic\n"
    );
}
