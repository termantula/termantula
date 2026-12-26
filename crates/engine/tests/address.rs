//! A page loaded from one place can be given another address, as a saved
//! copy of a web page is: its links then resolve against that.

use termantula_engine::{ExtractFormat, Page, viewport_for_cells};
use url::Url;

fn url(text: &str) -> Url {
    match Url::parse(text) {
        Ok(url) => url,
        Err(error) => panic!("bad test URL {text}: {error}"),
    }
}

#[test]
fn links_resolve_against_the_address_given() {
    let html = "<main><p><a href=next>Next</a> and <a href=#top>top</a></p></main>";
    let mut page = Page::from_html(
        html,
        url("file:///home/me/saved/post.html"),
        viewport_for_cells(80, 24),
    );
    page.set_address(url("https://blog.example/2026/post/"));

    assert_eq!(page.url.as_str(), "https://blog.example/2026/post/");
    let dump = page.paint(80).dump();
    assert!(
        dump.contains("1. https://blog.example/2026/post/next"),
        "{dump}"
    );
    assert!(
        dump.contains("2. https://blog.example/2026/post/#top"),
        "{dump}"
    );
    let markdown = page.extract(ExtractFormat::Markdown);
    assert!(
        markdown.contains("[Next](https://blog.example/2026/post/next)"),
        "{markdown}"
    );
    // A link to a place in the page itself stays one.
    assert!(!markdown.contains("file:"), "{markdown}");
}
