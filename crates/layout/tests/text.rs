//! Tests for `render_text`: HTML in, plain text out.

use termantula_dom::Document;
use termantula_layout::{TextPage, render_text};
use url::Url;

/// Renders `html` at `width` columns, as if loaded from https://example.com/dir/page.
fn render(html: &str, width: usize) -> TextPage {
    let base = Url::parse("https://example.com/dir/page").expect("valid URL");
    render_text(&Document::parse(html), &base, width)
}

/// Renders `html` at 40 columns and returns just the text.
fn text(html: &str) -> String {
    render(html, 40).lines.join("\n")
}

#[test]
fn paragraphs_are_separated_by_a_blank_line() {
    assert_eq!(text("<p>One</p><p>Two</p>"), "One\n\nTwo");
}

#[test]
fn divs_start_new_lines_without_blank_lines() {
    assert_eq!(text("<div>One</div><div>Two</div>"), "One\nTwo");
}

#[test]
fn inline_elements_flow_with_the_text() {
    assert_eq!(
        text("<p>Some <b>bold</b> and <i>it</i>alic</p>"),
        "Some bold and italic"
    );
}

#[test]
fn whitespace_is_collapsed() {
    assert_eq!(text("<p>  lots \n\n of\t  space  </p>"), "lots of space");
}

#[test]
fn text_is_wrapped_to_the_width() {
    let page = render("<p>The quick brown fox jumps over the lazy dog.</p>", 20);
    assert_eq!(
        page.lines,
        ["The quick brown fox", "jumps over the lazy", "dog."]
    );
}

#[test]
fn head_script_and_style_are_not_shown() {
    let html = "<html><head><title>Title</title><style>p { color: red }</style>\
                <script>alert(1)</script></head>\
                <body><p>Visible</p><script>var x = 1;</script></body></html>";
    assert_eq!(text(html), "Visible");
}

#[test]
fn hidden_elements_are_not_shown() {
    assert_eq!(
        text("<p>A</p><p hidden>B</p><dialog>C</dialog><p>D</p>"),
        "A\n\nD"
    );
}

#[test]
fn noscript_content_is_shown() {
    assert_eq!(text("<noscript><p>No JS</p></noscript>"), "No JS");
}

#[test]
fn links_are_numbered_and_resolved() {
    let page = render(
        r#"<p>See <a href="/about">about</a>, <a href="other">other</a>
           and <a href="https://rust-lang.org/">Rust</a>. <a>Not a link</a>.</p>"#,
        80,
    );
    assert_eq!(
        page.lines,
        ["See [1]about, [2]other and [3]Rust. Not a link."]
    );
    let urls: Vec<&str> = page.links.iter().map(|link| link.url.as_str()).collect();
    assert_eq!(
        urls,
        [
            "https://example.com/about",
            "https://example.com/dir/other",
            "https://rust-lang.org/",
        ]
    );
}

#[test]
fn base_element_changes_how_links_resolve() {
    let page = render(
        r#"<head><base href="https://docs.example.org/v2/"></head><a href="intro">x</a>"#,
        80,
    );
    assert_eq!(page.links[0].url, "https://docs.example.org/v2/intro");
}

#[test]
fn dump_lists_the_links_at_the_end() {
    let page = render(r#"<p>Go <a href="/a">here</a>.</p>"#, 80);
    assert_eq!(
        page.dump(),
        "Go [1]here.\n\nReferences\n\n  1. https://example.com/a\n"
    );
}

#[test]
fn top_level_headings_are_underlined() {
    assert_eq!(
        text("<h1>Title</h1><p>Text</p><h2>Section</h2><h3>Sub</h3>"),
        "Title\n=====\n\nText\n\nSection\n-------\n\nSub"
    );
}

#[test]
fn unordered_lists_have_bullets() {
    assert_eq!(text("<ul><li>One<li>Two</ul>"), "  * One\n  * Two");
}

#[test]
fn ordered_lists_are_numbered_from_start() {
    assert_eq!(
        text(r#"<ol><li>a<li>b</ol><ol start="9"><li>c<li>d</ol>"#),
        "  1. a\n  2. b\n\n  9. c\n  10. d"
    );
}

#[test]
fn nested_lists_are_indented() {
    assert_eq!(
        text("<ul><li>Fruit<ul><li>Apple<li>Pear</ul></li><li>Veg</ul>"),
        "  * Fruit\n      * Apple\n      * Pear\n  * Veg"
    );
}

#[test]
fn list_items_wrap_under_their_text() {
    let page = render("<ul><li>one two three four five six</li></ul>", 16);
    assert_eq!(
        page.lines,
        ["  * one two", "    three four", "    five six"]
    );
}

#[test]
fn empty_list_items_still_show_their_marker() {
    assert_eq!(text("<ul><li></li><li>x</ul>"), "  *\n  * x");
}

#[test]
fn line_breaks() {
    assert_eq!(text("<p>a<br>b<br><br>c</p>"), "a\nb\n\nc");
}

#[test]
fn preformatted_text_keeps_its_spacing() {
    assert_eq!(
        text("<p>Code:</p><pre>fn main() {\n\tprintln!(\"hi\");\n}\n</pre><p>Done</p>"),
        "Code:\n\nfn main() {\n        println!(\"hi\");\n}\n\nDone"
    );
}

#[test]
fn preformatted_text_is_not_wrapped() {
    let long = "x".repeat(60);
    assert_eq!(text(&format!("<pre>{long}</pre>")), long);
}

#[test]
fn blockquotes_are_indented() {
    assert_eq!(
        text("<p>He said:</p><blockquote>Hello</blockquote>"),
        "He said:\n\n    Hello"
    );
}

#[test]
fn horizontal_rules_span_the_width() {
    let page = render("<p>a</p><hr><p>b</p>", 10);
    assert_eq!(page.lines, ["a", "", "──────────", "", "b"]);
}

#[test]
fn images_show_their_alt_text() {
    assert_eq!(
        text(r#"<p><img src="x.png" alt="A cat"> sleeping</p>"#),
        "A cat sleeping"
    );
}

#[test]
fn closed_details_show_only_the_summary() {
    assert_eq!(
        text("<details><summary>More</summary>Hidden</details>"),
        "More"
    );
    assert_eq!(
        text("<details open><summary>More</summary>Shown</details>"),
        "More\nShown"
    );
}

#[test]
fn table_cells_are_separated_by_spaces() {
    assert_eq!(
        text("<table><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table>"),
        "a b\nc d"
    );
}

#[test]
fn svg_is_skipped() {
    assert_eq!(
        text("<p>Icon:<svg><title>circle</title></svg> done</p>"),
        "Icon: done"
    );
}

#[test]
fn control_characters_are_removed() {
    // An escape sequence that would turn a terminal's text red.
    assert_eq!(text("<p>safe\u{1b}[31mtext</p>"), "safe[31mtext");
    assert_eq!(text("<pre>a\u{1b}[2Jb\r\n</pre>"), "a[2Jb");
}

#[test]
fn non_breaking_spaces_are_shown_as_spaces() {
    assert_eq!(text("<p>a&nbsp;b</p>"), "a b");
}

#[test]
fn no_blank_lines_at_the_start_or_end() {
    assert_eq!(text("<p></p><p>x</p><p></p>"), "x");
}

#[test]
fn wide_characters_wrap_by_display_width() {
    let page = render("<p>日本語のテキストです</p>", 10);
    assert_eq!(page.lines, ["日本語のテ", "キストです"]);
}
