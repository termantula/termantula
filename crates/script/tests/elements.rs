//! Elements' own classes, and their attributes as properties.

use dom::Document;
use termantula_script::{Level, Scripts};
use url::Url;

/// What `script` writes to the console on a page with `html` at
/// <https://example.com/dir/page> (base <https://example.com/base/>), errors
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
            Level::Error => format!("!{}", message.first_line()),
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

#[test]
fn dataset_holds_the_data_attributes_in_camel_case() {
    let (console, document) = run(
        "<!DOCTYPE html><html data-dpl-id=7><p id=p data-x=1 data-long-name=2 title=t>",
        "const p = document.getElementById('p');
         console.log(document.documentElement.dataset.dplId, p.dataset.x, p.dataset.longName);
         console.log(JSON.stringify(Object.keys(p.dataset)), 'x' in p.dataset, 'title' in p.dataset);
         p.dataset.newOne = 3;
         delete p.dataset.x;
         console.log(p.getAttribute('data-new-one'), p.hasAttribute('data-x'), p.dataset.x);
         try { p.dataset['bad-name'] = 1; } catch (error) { console.log(error.name); }
         console.log(p.dataset === p.dataset, String(p.dataset));",
    );
    assert_eq!(
        console,
        [
            "7 1 2",
            "[\"x\",\"longName\"] true false",
            "3 false undefined",
            "SyntaxError",
            "true [object DOMStringMap]",
        ]
    );
    let html = document.dump();
    assert!(html.contains("data-new-one=\"3\""), "{html}");
}

#[test]
fn svg_elements_and_the_doctype_have_their_own_classes() {
    let (console, _) = run(
        "<!DOCTYPE html><p id=p><svg id=s data-a=1><circle /></svg>",
        "const svg = document.getElementById('s');
         console.log(svg instanceof SVGElement, svg instanceof HTMLElement, svg instanceof Element);
         console.log(svg.firstChild instanceof SVGElement, svg.dataset.a, typeof svg.onclick);
         const p = document.getElementById('p');
         console.log(p instanceof SVGElement, p instanceof HTMLElement);
         const doctype = document.doctype;
         console.log(doctype instanceof DocumentType, doctype.name, doctype.nodeName, doctype.nodeType);
         console.log(typeof DocumentType.prototype.remove, document.firstChild === doctype);",
    );
    assert_eq!(
        console,
        [
            "true false true",
            "true 1 object",
            "false true",
            "true html html 10",
            "function true",
        ]
    );
}

#[test]
fn a_page_without_a_doctype_has_none() {
    let (console, _) = run("<p>", "console.log(document.doctype);");
    assert_eq!(console, ["null"]);
}

#[test]
fn image_and_option_make_elements() {
    let (console, _) = run(
        "<select id=s></select>",
        "const image = new Image(40, 30.7);
         console.log(image instanceof HTMLImageElement, image.tagName, image.width, image.height,
             image.isConnected, Image.prototype === HTMLImageElement.prototype);
         console.log(new Image().hasAttribute('width'));
         const select = document.getElementById('s');
         select.append(new Option('First', 'a'), new Option('Second', 'b', false, true));
         const [first] = select.options;
         console.log(first instanceof HTMLOptionElement, first.text, first.value, select.value);
         try { Image(); } catch (error) { console.log(error.name); }",
    );
    assert_eq!(
        console,
        [
            "true IMG 40 30 false true",
            "false",
            "true First a b",
            "TypeError"
        ]
    );
}

#[test]
fn links_give_the_parts_of_their_address() {
    let (console, _) = run(
        "<a id=a href='../x?q=1&r=2#top'>a</a><a id=none>b</a><area id=far href='http://u:p@example.org:8080/y'>",
        "const $ = (id) => document.getElementById(id);
         const a = $('a');
         console.log(a.protocol, a.host, a.hostname, a.port, a.pathname, a.search, a.hash, a.origin);
         const far = $('far');
         console.log(far.username, far.password, far.host, far.port, far.origin);
         // Without an address: empty, but `protocol` is ':'.
         console.log(JSON.stringify([$('none').protocol, $('none').host, $('none').search]));
         // Setting a part changes the `href` attribute.
         a.search = '?q=3';
         a.hash = 'end';
         console.log(a.getAttribute('href'));
         $('none').pathname = '/z';
         console.log($('none').hasAttribute('href'));",
    );
    assert_eq!(
        console,
        [
            "https: example.com example.com  /x ?q=1&r=2 #top https://example.com",
            "u p example.org:8080 8080 http://example.org:8080",
            "[\":\",\"\",\"\"]",
            "https://example.com/x?q=3#end",
            "false",
        ]
    );
}

#[test]
fn dialogs_open_and_close() {
    let mut document = Document::parse_with_scripting("<dialog id=d>Hello</dialog>", true);
    let mut scripts = Scripts::new().expect("engine");
    let _ = scripts.run(
        "const d = document.getElementById('d');
         d.addEventListener('close', () => console.log('closed', d.returnValue, d.open));
         console.log(d instanceof HTMLDialogElement, d.open, 'closedBy' in HTMLDialogElement.prototype);
         d.showModal();
         console.log(d.open, d.hasAttribute('open'));
         d.close('done');
         console.log(d.open, d.returnValue);
         d.close('again');
         console.log(d.returnValue);",
        "test.js",
        &mut document,
    );
    // The `close` event comes after, as a task, once.
    scripts.run_timers(&mut document);
    let console: Vec<String> = scripts
        .take_messages()
        .into_iter()
        .map(|message| message.text)
        .collect();
    assert_eq!(
        console,
        [
            "true false false",
            "true true",
            "false done",
            "done",
            "closed done false"
        ]
    );
}

#[test]
fn common_elements_have_their_own_classes() {
    let (console, _) = run(
        "<pre id=pre>x</pre><h2 id=h>t</h2><ul id=ul><li id=li>i</li></ul>\
         <table id=t><tbody id=tb><tr id=tr><td id=td>c</td></tr></tbody></table><section id=s>",
        "const $ = (id) => document.getElementById(id);
         console.log($('pre') instanceof HTMLPreElement, $('h') instanceof HTMLHeadingElement,
             $('ul') instanceof HTMLUListElement, $('li') instanceof HTMLLIElement);
         console.log($('t') instanceof HTMLTableElement, $('tb') instanceof HTMLTableSectionElement,
             $('tr') instanceof HTMLTableRowElement, $('td') instanceof HTMLTableCellElement);
         console.log(document.body instanceof HTMLBodyElement, document.documentElement instanceof HTMLHtmlElement,
             document.createElement('div') instanceof HTMLDivElement, $('pre') instanceof HTMLElement);
         // Elements with no class of their own are HTMLElement.
         console.log($('s').constructor === HTMLElement, Object.prototype.toString.call($('pre')));",
    );
    assert_eq!(
        console,
        [
            "true true true true",
            "true true true true",
            "true true true true",
            "true [object HTMLPreElement]",
        ]
    );
}
