//! Snapshot tests: every `.html` file in `tests/pages/` is laid out and
//! painted at 80 columns, and its computed styles are dumped (using its `<style>`
//! elements; linked stylesheets are not loaded). These are compared with
//! saved snapshots in `tests/pages/snapshots/`: `<name>.snap` for the text,
//! `<name>-text-styles.snap` for how each part of the text looks (colours,
//! bold, underline...), `<name>-styles.snap` for every element's
//! computed style, and `<name>-layout.snap` for the layout: each block box's
//! position and size in CSS pixels, and the lines of text in it.
//!
//! Saved copies of real sites live in `tests/pages/real/` (see its README).
//! Each starts with a `<!-- termantula-fixture url=... -->` comment naming
//! the page it was saved from, which is used as the base URL. Their
//! stylesheets were inlined when they were saved. Their snapshots are in
//! `tests/pages/real/snapshots/`, with `<name>-extract.snap` for the main
//! content as `--extract` gives it.
//!
//! Pages run their scripts, and their timers for a second (without
//! waiting), as `--dump` does, unless they have a
//! `<!-- termantula-fixture js=off -->` comment, as with `--js off`.
//!
//! When the output changes on purpose, update the snapshots and review the
//! diff: `cargo insta review` (from `cargo install cargo-insta`), or
//! `INSTA_UPDATE=always cargo test` and then `git diff`.

use std::path::{Path, PathBuf};

use engine::Page;
use url::Url;

/// The width every page is rendered at.
const WIDTH: usize = 80;

#[test]
fn pages_match_their_snapshots() {
    let pages = html_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pages"));
    assert!(!pages.is_empty(), "no .html files found in tests/pages");

    for page in pages {
        let name = file_name(&page);
        // Render as if the page came from a web server, so that relative
        // links resolve the same on every machine. (A file:// URL would
        // include the path to this checkout.)
        let base =
            Url::parse(&format!("https://example.com/pages/{name}.html")).expect("valid base URL");
        check_page(&page, base, "pages/snapshots", false);
    }
}

#[test]
fn real_pages_match_their_snapshots() {
    let pages = html_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pages/real"));
    assert!(
        !pages.is_empty(),
        "no .html files found in tests/pages/real"
    );

    for page in pages {
        let html = std::fs::read_to_string(&page).expect("read page");
        let base = fixture_url(&html)
            .unwrap_or_else(|| panic!("{} has no termantula-fixture url", page.display()));
        check_page(&page, base, "pages/real/snapshots", true);
    }
}

/// Renders `page` at [`WIDTH`] columns and compares its text, text styles,
/// computed styles and layout with the snapshots in `snapshot_dir`
/// (relative to `tests/`), and, if `extract`, its main content as
/// `--extract` gives it.
fn check_page(page: &Path, base: Url, snapshot_dir: &str, extract: bool) {
    let name = file_name(page);
    let html = std::fs::read_to_string(page).expect("read page");
    let viewport = engine::Viewport {
        scripting: !html.contains("<!-- termantula-fixture js=off -->"),
        ..engine::viewport_for_cells(WIDTH, 24)
    };
    let mut loaded = Page::from_html(&html, base, viewport);
    // As `--dump` does. (Fixtures make no requests: tests never use the
    // network.)
    let client = engine::Client::new().expect("client");
    loaded.settle(std::time::Duration::from_secs(1), &client);
    assert!(
        loaded
            .console
            .iter()
            .all(|message| message.level != engine::Level::Error),
        "{name}: {:?}",
        loaded.console
    );
    let painted = loaded.paint(WIDTH);
    let text = painted.dump();
    let text_styles = painted.dump_styles();
    let styles = loaded.styles.dump(&loaded.document);
    let layout = loaded.layout(WIDTH).dump(&loaded.document);
    let markdown = loaded.extract(engine::ExtractFormat::Markdown);
    let plain = loaded.extract(engine::ExtractFormat::Text);
    let json = loaded.extract(engine::ExtractFormat::Json);
    // No text from a page reaches the output as control characters, which
    // a terminal would act on (success test G in docs/GOALS.md).
    for (what, output) in [
        ("text", &text),
        ("text styles", &text_styles),
        ("extraction", &markdown),
        ("text extraction", &plain),
        ("JSON extraction", &json),
    ] {
        let control = output
            .chars()
            .find(|&c| c.is_control() && c != '\n' && c != '\t');
        assert!(control.is_none(), "{name}: {what} has {control:?}");
    }
    let extracted = extract.then_some(markdown);

    let mut settings = insta::Settings::clone_current();
    settings.set_snapshot_path(snapshot_dir);
    settings.set_prepend_module_to_snapshot(false);
    settings.set_input_file(page);
    settings.bind(|| {
        insta::assert_snapshot!(name, text);
        insta::assert_snapshot!(format!("{name}-text-styles"), text_styles);
        insta::assert_snapshot!(format!("{name}-styles"), styles);
        insta::assert_snapshot!(format!("{name}-layout"), layout);
        if let Some(extracted) = extracted {
            insta::assert_snapshot!(format!("{name}-extract"), extracted);
        }
    });
}

/// The page's file name without `.html`.
fn file_name(page: &Path) -> &str {
    page.file_stem()
        .and_then(|stem| stem.to_str())
        .expect("page file names are UTF-8")
}

/// The URL a saved real page came from, read from its first line:
/// `<!-- termantula-fixture url=https://... saved=... -->`.
fn fixture_url(html: &str) -> Option<Url> {
    let first_line = html.lines().next()?;
    let rest = first_line.strip_prefix("<!-- termantula-fixture url=")?;
    let url = rest.split_whitespace().next()?;
    Url::parse(url).ok()
}

/// The `.html` files directly inside `dir`, sorted by name.
fn html_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("read tests/pages")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "html")
        })
        .collect();
    files.sort();
    files
}
