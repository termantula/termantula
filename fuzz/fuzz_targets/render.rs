//! Any HTML, with its inline styles, rendered offline to text: parsing,
//! the cascade, layout and paint. The first byte picks the width.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((&width, html)) = data.split_first() else {
        return;
    };
    // Pages are text; bytes that aren't UTF-8 are replaced, as a browser
    // decoding the page would.
    let html = String::from_utf8_lossy(html);
    let Ok(base) = url::Url::parse("https://example.com/dir/page.html") else {
        return;
    };
    // 1 to 256 columns: narrow widths are where layout is squeezed.
    let columns = usize::from(width) + 1;
    let rendered = render::render(
        &html,
        &base,
        &render::RenderOptions::default().columns(columns),
    );
    let _ = rendered.text();
});
