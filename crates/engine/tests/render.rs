//! Tests for rendering HTML at hand to text, through the public API only,
//! as a program that embeds the engine uses it.

use termantula_engine::{RenderOptions, RenderedLink, render};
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
