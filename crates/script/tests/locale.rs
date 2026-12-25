//! Locales: there is no `Intl`, so scripts that check for it fall back,
//! and the locale methods of numbers, dates and strings are QuickJS's own,
//! which ignore the locale.

use dom::Document;
use termantula_script::{Level, Scripts};
use url::Url;

/// What the console was told after `script` ran on a page at
/// <https://example.com/page>, errors marked `!`.
fn console_after(script: &str) -> Vec<String> {
    let mut document = Document::parse_with_scripting("<p>Page</p>", true);
    let mut scripts = Scripts::new().expect("engine");
    let url = Url::parse("https://example.com/page").expect("URL");
    scripts.set_url(&url, &url);
    let _ = scripts.run(script, "test.js", &mut document);
    scripts
        .take_messages()
        .into_iter()
        .map(|message| match message.level {
            Level::Error => format!("!{}", message.first_line()),
            _ => message.text,
        })
        .collect()
}

#[test]
fn there_is_no_intl_so_scripts_can_fall_back() {
    let console = console_after(
        "console.log(typeof Intl, 'Intl' in globalThis);
         const format = typeof Intl === 'undefined' ? (n) => String(n) : null;
         console.log(format(1234.5));",
    );
    assert_eq!(console, ["undefined false", "1234.5"]);
}

#[test]
fn locale_methods_work_without_a_locale() {
    let console = console_after(
        "console.log((1234.5).toLocaleString(), (1234.5).toLocaleString('de-DE'), (10n).toLocaleString());
         const date = new Date(Date.UTC(2026, 11, 15, 12, 0));
         // The day depends on the time zone, so only the shape is checked.
         console.log(/^\\d{1,2}\\/\\d{1,2}\\/\\d{4}$/.test(date.toLocaleDateString()));
         console.log(typeof date.toLocaleTimeString(), typeof date.toLocaleString());
         console.log(['b', 'a', 'B'].sort((p, q) => p.localeCompare(q)).join(), 'a'.localeCompare('b'));",
    );
    // Numbers have no group separators, and strings compare by code
    // unit, so capitals come first.
    assert_eq!(
        console,
        ["1234.5 1234.5 10", "true", "string string", "B,a,b -1"]
    );
}
