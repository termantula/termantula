//! Snapshot tests: every `.html` file in `tests/pages/` is rendered as text
//! at 80 columns, and its computed styles are dumped (using its `<style>`
//! elements; linked stylesheets are not loaded). These are compared with
//! saved snapshots in `tests/pages/snapshots/`: `<name>.snap` for the text,
//! `<name>-text-styles.snap` for how each part of the text looks (colours,
//! bold, underline...), `<name>-styles.snap` for every element's
//! computed style, and `<name>-layout.snap` for the layout: each block box's
//! position and size in CSS pixels, and the lines of text in it.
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
        let name = page
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("page file names are UTF-8");
        let html = std::fs::read_to_string(&page).expect("read page");

        // Render as if the page came from a web server, so that relative
        // links resolve the same on every machine. (A file:// URL would
        // include the path to this checkout.)
        let base =
            Url::parse(&format!("https://example.com/pages/{name}.html")).expect("valid base URL");
        let loaded = Page::from_html(&html, base, engine::viewport_for_cells(WIDTH, 24));
        let rendered = loaded.render_text(WIDTH);
        let text = rendered.dump();
        let text_styles = rendered.dump_styles();
        let styles = loaded.styles.dump(&loaded.document);
        let layout = loaded.layout(WIDTH).dump(&loaded.document);

        let mut settings = insta::Settings::clone_current();
        settings.set_snapshot_path("pages/snapshots");
        settings.set_prepend_module_to_snapshot(false);
        settings.set_input_file(&page);
        settings.bind(|| {
            insta::assert_snapshot!(name, text);
            insta::assert_snapshot!(format!("{name}-text-styles"), text_styles);
            insta::assert_snapshot!(format!("{name}-styles"), styles);
            insta::assert_snapshot!(format!("{name}-layout"), layout);
        });
    }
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
