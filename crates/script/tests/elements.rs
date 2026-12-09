//! Elements' own classes, and their attributes as properties.

use dom::Document;
use termantula_script::{Level, Scripts};
use url::Url;

/// What `script` writes to the console on a page with `html` at
/// https://example.com/dir/page (base https://example.com/base/), errors
/// marked `!`.
fn run(html: &str, script: &str) -> (Vec<String>, Document) {
    let mut document = Document::parse_with_scripting(html, true);
    let mut scripts = Scripts::new().expect("engine");
    let page = Url::parse("https://example.com/dir/page").expect("URL");
    let base = Url::parse("https://example.com/base/").expect("URL");
    scripts.set_url(&page, &base);
    let _ = scripts.run(script, "test.js", &mut document);
    let console = scripts
        .take_messages()
        .into_iter()
        .map(|message| match message.level {
            Level::Error => format!("!{}", message.text),
            _ => message.text,
        })
        .collect();
    (console, document)
}

#[test]
fn addresses_read_in_full_and_set_their_attribute() {
    let (console, document) = run(
        "<a id=a href='../x?y#z' target=_blank>A</a><a id=none>B</a>\
         <link id=l rel=stylesheet><script id=s src=//cdn.example/s.js async></script>\
         <img id=i src='http://[bad' alt=Pic><base id=b href=/elsewhere/>",
        "const $ = (id) => document.getElementById(id);
         console.log($('a').href, $('a').target, String($('a')), $('a').text);
         console.log(JSON.stringify($('none').href), $('i').src, $('i').alt);
         console.log($('s').src, $('s').async, $('s').defer, $('b').href);
         $('l').href = '/theme.css';
         $('s').defer = true;
         $('s').async = false;
         console.log($('l').getAttribute('href'), $('l').href, $('l').rel);
         console.log([$('a'), $('l'), $('s'), $('i'), $('b')].map((e) => e.constructor.name).join());
         console.log($('a') instanceof HTMLElement, HTMLScriptElement.supports('module'));",
    );
    assert_eq!(
        console,
        [
            "https://example.com/x?y#z _blank https://example.com/x?y#z A",
            "\"\" http://[bad Pic",
            "https://cdn.example/s.js true false https://example.com/elsewhere/",
            "/theme.css https://example.com/theme.css stylesheet",
            "HTMLAnchorElement,HTMLLinkElement,HTMLScriptElement,HTMLImageElement,HTMLBaseElement",
            "true false"
        ]
    );
    let script = document.element_by_id("s").expect("script");
    let script = document.node(script).as_element().expect("element");
    assert_eq!(script.attribute("defer"), Some(""));
    assert_eq!(script.attribute("async"), None);
}

#[test]
fn other_attributes_have_properties_too() {
    let (console, _) = run(
        "<html lang=en><head><title>Old</title>\
         <meta id=m http-equiv=refresh content=5></head>\
         <body><script id=s>let x = 1;</script><p id=p title=Tip dir=rtl>",
        "const $ = (id) => document.getElementById(id);
         console.log($('m').httpEquiv, $('m').content, document.documentElement.lang);
         console.log($('p').title, $('p').dir, $('s').text);
         document.querySelector('title').text = 'New';
         console.log(document.title);",
    );
    assert_eq!(console, ["refresh 5 en", "Tip rtl let x = 1;", "New"]);
}
