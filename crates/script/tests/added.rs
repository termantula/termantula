//! Scripts that scripts put into the page: run at once if they are in the
//! page itself, or fetched and run when they arrive.

use dom::Document;
use net::{Credentials, Destination, Mode, Response, ResponseType};
use termantula_script::{Level, Scripts};
use url::Url;

/// A page with `html` at <https://example.com/dir/page>, and its scripts'
/// engine, once `script` has run.
fn page(html: &str, script: &str) -> (Document, Scripts) {
    let mut document = Document::parse_with_scripting(html, true);
    let mut scripts = Scripts::new().expect("engine");
    let url = Url::parse("https://example.com/dir/page").expect("URL");
    scripts.set_url(&url, &url);
    let _ = scripts.run(script, "test.js", &mut document);
    (document, scripts)
}

/// What the console was told since the last time, errors marked `!`.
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

/// An answer from another origin, as a no-cors request for a script gets.
fn script(url: &str, status: u16, body: &str) -> Response {
    Response {
        kind: ResponseType::Opaque,
        url: Url::parse(url).expect("URL"),
        redirected: false,
        status,
        status_text: String::new(),
        headers: Vec::new(),
        body: body.as_bytes().to_vec(),
    }
}

#[test]
fn a_script_in_the_page_itself_runs_as_it_is_put_in() {
    let (_, mut scripts) = page(
        "<body><div id=d></div>",
        "const d = document.getElementById('d');
         const make = (text) => {
           const s = document.createElement('script');
           s.text = text;
           return s;
         };
         console.log('before');
         d.appendChild(make('let shared = 1; console.log(\"ran\", document.currentScript.parentNode.id);'));
         console.log('after', shared, document.currentScript);
         // An error in it is reported, but doesn't stop this script.
         d.append(make('throw new Error(\"oops\")'));
         console.log('still here');
         // Not in the document: it waits until it is.
         const loose = document.createElement('div');
         loose.append(make('console.log(\"now in the page\")'));
         console.log('not yet');
         d.append(loose);
         // Another type is data, not a script.
         d.append(Object.assign(make('nope'), { type: 'text/template' }));",
    );
    assert_eq!(
        console(&mut scripts),
        [
            "before",
            "ran d",
            "after 1 null",
            "!Error: oops",
            "still here",
            "not yet",
            "now in the page"
        ]
    );
}

#[test]
fn a_script_runs_once_whatever_happens_to_it_later() {
    let (_, mut scripts) = page(
        "<body><script id=old>/* the parser's */</script><div id=d></div>",
        "const d = document.getElementById('d');
         // The parser's own scripts are the parser's to run.
         const old = document.getElementById('old');
         old.textContent = 'console.log(\"never\")';
         d.append(old);
         // An empty script waits for its text.
         const s = document.createElement('script');
         d.append(s);
         console.log('empty');
         s.textContent = 'console.log(\"ran once\")';
         s.textContent = 'console.log(\"never again\")';
         document.body.append(s);",
    );
    assert_eq!(console(&mut scripts), ["empty", "ran once"]);
}

#[test]
fn scripts_with_a_src_are_fetched_by_the_browser() {
    let (mut document, mut scripts) = page(
        "<body>",
        "const add = (src) => {
           const s = document.createElement('script');
           s.src = src;
           s.onload = () => console.log('load', src);
           s.onerror = () => console.log('error', src);
           document.body.append(s);
           return s;
         };
         console.log(add('https://cdn.example/a.js').async);
         add('/missing.js');",
    );
    let loads = scripts.take_script_loads();
    assert_eq!(loads.len(), 2);
    let request = &loads[0].request;
    assert_eq!(request.url.as_str(), "https://cdn.example/a.js");
    assert_eq!(request.destination, Destination::Script);
    assert_eq!(request.mode, Mode::NoCors);
    assert_eq!(request.credentials, Credentials::Include);
    assert!(scripts.take_fetches().is_empty(), "taken already");

    scripts.fetched(
        loads[1].id,
        &Ok(script("https://example.com/missing.js", 404, "Not found")),
        &mut document,
    );
    scripts.fetched(
        loads[0].id,
        &Ok(script(
            "https://cdn.example/a.js",
            200,
            "var fromA = 'a'; console.log('a runs', document.currentScript.src);",
        )),
        &mut document,
    );
    let _ = scripts.run("console.log(fromA)", "test.js", &mut document);
    assert_eq!(
        console(&mut scripts),
        [
            "true",
            "error /missing.js",
            "a runs https://cdn.example/a.js",
            "load https://cdn.example/a.js",
            "a"
        ]
    );
}

#[test]
fn scripts_not_async_run_in_the_order_they_were_added() {
    let (mut document, mut scripts) = page(
        "<body>",
        "for (const name of ['first', 'second', 'third']) {
           const s = document.createElement('script');
           s.src = name + '.js';
           s.async = name === 'third';
           document.body.append(s);
         }",
    );
    let loads = scripts.take_script_loads();
    // The second arrives first, but waits for the first; the third is
    // async, so it runs when it arrives.
    for (index, name) in [(1, "second"), (2, "third"), (0, "first")] {
        let url = format!("https://example.com/dir/{name}.js");
        let answer = script(&url, 200, &format!("console.log('{name}')"));
        scripts.fetched(loads[index].id, &Ok(answer), &mut document);
    }
    assert_eq!(console(&mut scripts), ["third", "first", "second"]);
}

#[test]
fn modules_that_scripts_add_run_as_modules() {
    let (mut document, mut scripts) = page(
        "<body>",
        "const add = (properties, text) => {
           const s = Object.assign(document.createElement('script'), properties);
           if (text) s.text = text;
           document.body.append(s);
         };
         add({ type: 'module' }, 'let own = 1; console.log(\"inline module\", document.currentScript)');
         console.log('not yet', typeof own);
         // For browsers without modules: not run.
         add({ noModule: true }, 'console.log(\"nomodule\")');
         add({ type: 'module', src: 'm.js' });",
    );
    // A module in the page itself runs soon, not at once.
    scripts.run_timers(&mut document);
    let loads = scripts.take_script_loads();
    assert_eq!(loads.len(), 1);
    let answer = script(
        "https://example.com/dir/m.js",
        200,
        "console.log('file module', this, document.currentScript)",
    );
    scripts.fetched(loads[0].id, &Ok(answer), &mut document);
    let _ = scripts.run("console.log(typeof own)", "test.js", &mut document);
    assert_eq!(
        console(&mut scripts),
        [
            "not yet undefined",
            "inline module null",
            "file module undefined null",
            "undefined"
        ]
    );
}
