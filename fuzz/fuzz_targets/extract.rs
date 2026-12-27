//! Any HTML loaded as a page (without its scripts or linked files), then
//! its main content extracted as Markdown, text and JSON.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let html = String::from_utf8_lossy(data);
    let Ok(url) = url::Url::parse("https://example.com/dir/page.html") else {
        return;
    };
    let mut page = engine::Page::from_html(&html, url, engine::viewport_for_cells(80, 24));
    for format in [
        engine::ExtractFormat::Markdown,
        engine::ExtractFormat::Text,
        engine::ExtractFormat::Json,
    ] {
        let _ = page.extract(format);
    }
});
