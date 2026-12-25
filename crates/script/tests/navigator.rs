//! `navigator`: what the browser tells pages about itself.

use dom::Document;
use termantula_script::{FetchRequest, Level, Scripts};
use url::Url;

/// Runs `script` on a page at <https://example.com/page>, and returns its
/// engine.
fn page(script: &str) -> Scripts {
    let mut document = Document::parse_with_scripting("<p>Page</p>", true);
    let mut scripts = Scripts::new().expect("engine");
    let url = Url::parse("https://example.com/page").expect("URL");
    scripts.set_url(&url, &url);
    let _ = scripts.run(script, "test.js", &mut document);
    scripts
}

/// What the console was told, errors marked `!`.
fn console(scripts: &mut Scripts) -> Vec<String> {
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
fn navigator_says_what_the_browser_is() {
    let mut scripts = page(
        "console.log(navigator.userAgent === window.navigator.userAgent, navigator instanceof Navigator);
         console.log(navigator.userAgent);
         console.log(navigator.language, navigator.languages.join(), Object.isFrozen(navigator.languages));
         console.log(navigator.onLine, navigator.cookieEnabled, navigator.webdriver,
             navigator.maxTouchPoints, navigator.javaEnabled(), navigator.appName);
         console.log(navigator.hardwareConcurrency >= 1, typeof navigator.platform);
         // Pages test for what browsers have before using it.
         console.log('serviceWorker' in navigator, 'userAgentData' in navigator);
         try { new Navigator(); } catch (e) { console.log(e.name); }",
    );
    assert_eq!(
        console(&mut scripts),
        [
            "true true".to_string(),
            net::USER_AGENT.to_string(),
            "en-US en-US,en true".to_string(),
            "true true false 0 false Netscape".to_string(),
            "true string".to_string(),
            "false false".to_string(),
            "TypeError".to_string(),
        ]
    );
}

#[test]
fn a_beacon_is_sent_in_the_background() {
    let mut scripts = page("console.log(navigator.sendBeacon('/log', 'clicked'));");
    assert_eq!(console(&mut scripts), ["true"]);
    let fetches = scripts.take_fetches();
    let [FetchRequest { request, .. }] = fetches.as_slice() else {
        panic!("one request, not {}", fetches.len());
    };
    assert_eq!(request.method, "POST");
    assert_eq!(request.url.as_str(), "https://example.com/log");
    assert_eq!(request.body.as_deref(), Some(&b"clicked"[..]));
    assert_eq!(request.credentials, net::Credentials::Include);
}
