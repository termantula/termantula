//! `render` (in `termantula-render`) and the engine's `Page` take separate
//! paths from HTML to text: this checks that they agree on every test page,
//! so neither drifts from the other.

use std::path::{Path, PathBuf};

use termantula_engine::{Page, RenderOptions, render, viewport_for_cells};
use url::Url;

/// The `.html` files in `tests/pages` and `tests/pages/real`.
fn test_pages() -> Vec<PathBuf> {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/pages");
    let mut pages = Vec::new();
    for dir in [tests.clone(), tests.join("real")] {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) => panic!("can't read {}: {error}", dir.display()),
        };
        pages.extend(
            entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| {
                    path.extension()
                        .is_some_and(|extension| extension == "html")
                }),
        );
    }
    pages.sort();
    pages
}

#[test]
fn render_gives_the_same_text_and_links_as_a_page() {
    let pages = test_pages();
    assert!(pages.len() > 20, "found only {} test pages", pages.len());
    for path in pages {
        let html = match std::fs::read_to_string(&path) {
            Ok(html) => html,
            Err(error) => panic!("can't read {}: {error}", path.display()),
        };
        let Ok(url) = Url::parse("https://example.com/pages/page.html") else {
            panic!("bad test URL");
        };
        let page = Page::from_html(&html, url.clone(), viewport_for_cells(80, 24));
        let rendered = render(&html, &url, &RenderOptions::default().columns(80));
        let name = path.display();

        // A page's dump is its text, then its links' addresses.
        let dump = page.paint(80).dump();
        let mut expected = rendered.text();
        if let Some(last) = rendered.links().last() {
            if !expected.is_empty() {
                expected.push('\n');
            }
            expected.push_str("References\n\n");
            let width = last.number.to_string().len();
            for link in rendered.links() {
                expected.push_str(&format!("  {:>width$}. {}\n", link.number, link.url));
            }
        }
        assert!(dump == expected, "{name}: render and Page differ");
        assert_eq!(rendered.title(), page.title().as_deref(), "{name}");
    }
}
