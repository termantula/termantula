//! Tests for rendering HTML at hand to text, through the public API only,
//! as a program that embeds the engine uses it.

use termantula_render::{RenderOptions, RenderedLink, render};
use url::Url;

fn base() -> Url {
    match Url::parse("https://example.org/feed/") {
        Ok(url) => url,
        Err(error) => panic!("bad test URL: {error}"),
    }
}

#[test]
fn html_is_wrapped_to_the_columns_asked_for() {
    let options = RenderOptions::default().columns(20);
    let rendered = render(
        "<title>Item</title><p>One two three four five six seven</p>",
        &base(),
        &options,
    );
    assert_eq!(rendered.title(), Some("Item"));
    assert_eq!(rendered.text(), "One two three four\nfive six seven\n");
}

#[test]
fn links_are_numbered_and_resolved_against_the_base() {
    let rendered = render(
        "<p>See <a href=post>the post</a> and <a href='https://rust-lang.org/'>Rust</a>.</p>",
        &base(),
        &RenderOptions::default(),
    );
    assert_eq!(rendered.text(), "See [1]the post and [2]Rust.\n");
    assert_eq!(
        rendered.links(),
        [
            RenderedLink {
                number: 1,
                url: "https://example.org/feed/post".to_string()
            },
            RenderedLink {
                number: 2,
                url: "https://rust-lang.org/".to_string()
            },
        ]
    );
}

#[test]
fn scripts_do_not_run_and_escapes_are_left_out() {
    let rendered = render(
        "<p id=p>Safe\u{1b}[2J text</p>\
         <script>document.getElementById('p').textContent = 'changed'</script>",
        &base(),
        &RenderOptions::default(),
    );
    assert_eq!(rendered.text(), "Safe[2J text\n");
}

#[test]
fn the_html_styles_apply_but_linked_files_are_not_fetched() {
    // The address can't be reached: if it were fetched, the test would
    // hang or fail, not just leave it out.
    let rendered = render(
        "<link rel=stylesheet href='http://192.0.2.1/x.css'>\
         <style>.hidden { display: none }</style>\
         <p>Shown</p><p class=hidden>Hidden</p><img src='http://192.0.2.1/x.png' alt=Picture>",
        &base(),
        &RenderOptions::default(),
    );
    assert!(
        rendered.text().starts_with("Shown\n"),
        "{}",
        rendered.text()
    );
    assert!(!rendered.text().contains("Hidden"));
}

#[test]
fn empty_html_gives_no_text() {
    let rendered = render("", &base(), &RenderOptions::default().columns(0));
    assert_eq!(rendered.text(), "");
    assert_eq!(rendered.title(), None);
    assert!(rendered.links().is_empty());
}

#[test]
fn lines_give_the_text_as_styled_spans() {
    let rendered = render(
        "<p>Plain <b>bold</b> <em>it</em> <a href=x>link</a> <s>gone</s> <u>under</u>  </p>",
        &base(),
        &RenderOptions::default(),
    );
    let line = &rendered.lines()[0];
    let joined: String = line.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(format!("{joined}\n"), rendered.text());
    let find = |text: &str| match line.iter().find(|span| span.text == text) {
        Some(span) => span.style,
        None => panic!("no span {text:?} in {line:?}"),
    };
    assert!(find("bold").bold);
    assert!(find("it").italic);
    assert!(find("gone").line_through);
    assert!(find("under").underline);
    // The link's number is part of it.
    assert_eq!(find("[1]link").link, Some(1));
    assert_eq!(find("Plain ").link, None);
    assert!(!find("Plain ").bold);
    // No spaces at the end of the line.
    assert!(line.last().is_some_and(|span| span.text == "under"));
}

#[test]
fn blank_lines_have_no_spans() {
    let rendered = render("<p>one</p><p>two</p>", &base(), &RenderOptions::default());
    assert_eq!(rendered.text(), "one\n\ntwo\n");
    assert!(rendered.lines()[1].is_empty());
}
