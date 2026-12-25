//! Modules importing others: `import` statements and `import()`, with
//! each module's code fetched when it is imported.

use std::sync::{Arc, Mutex};

use dom::Document;
use termantula_script::{Level, ScriptKind, Scripts};
use url::Url;

/// Runs `module`, from <https://example.com/app/main.js>, on a page at
/// <https://example.com/app/page> whose modules are `files` (a path and its
/// code each), then what it left waiting. Returns what the console was
/// told (errors marked `!`, first lines only) and the URLs requested.
fn run(module: &str, files: &[(&str, &str)]) -> (Vec<String>, Vec<String>) {
    let mut document = Document::parse_with_scripting("<p id=p>", true);
    let mut scripts = Scripts::new().expect("engine");
    let page = Url::parse("https://example.com/app/page").expect("URL");
    scripts.set_url(&page, &page);
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, code)| (format!("https://example.com{path}"), code.to_string()))
        .collect();
    let requested = Arc::new(Mutex::new(Vec::new()));
    let noted = Arc::clone(&requested);
    scripts.set_module_sender(Arc::new(move |request: &net::Request| {
        let url = request.url.to_string();
        noted.lock().expect("lock").push(url.clone());
        // A slow server.
        if url.ends_with("slow.js") {
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        assert_eq!(request.mode, net::Mode::Cors);
        let code = files
            .iter()
            .find(|(path, _)| *path == url)
            .map(|(_, code)| code.clone());
        Ok(net::Response {
            kind: net::ResponseType::Basic,
            url: request.url.clone(),
            redirected: false,
            status: if code.is_some() { 200 } else { 404 },
            status_text: String::new(),
            headers: vec![("content-type".to_string(), "text/javascript".to_string())],
            body: code.unwrap_or_default().into_bytes(),
        })
    }));
    let element = document.element_by_id("p").expect("element");
    let _ = scripts.run_external(
        element,
        module,
        "https://example.com/app/main.js",
        ScriptKind::Module,
        &mut document,
    );
    scripts.run_timers(&mut document);
    let console = scripts
        .take_messages()
        .into_iter()
        .map(|message| match message.level {
            Level::Error => format!("!{}", message.first_line()),
            _ => message.text,
        })
        .collect();
    let requested = requested.lock().expect("lock").clone();
    (console, requested)
}

#[test]
fn modules_import_others_by_relative_and_full_urls() {
    let (console, requested) = run(
        "import { name } from './lib/name.js';
         import shout from '/shared/shout.js';
         console.log(shout(name));",
        &[
            (
                "/app/lib/name.js",
                "export { name } from '../../shared/value.js';",
            ),
            ("/shared/value.js", "export const name = 'ferris';"),
            (
                "/shared/shout.js",
                "export default (text) => text.toUpperCase() + '!';",
            ),
        ],
    );
    assert_eq!(console, ["FERRIS!"]);
    // Each fetched once, though two import it.
    assert_eq!(
        requested,
        [
            "https://example.com/app/lib/name.js",
            "https://example.com/shared/value.js",
            "https://example.com/shared/shout.js",
        ]
    );
}

#[test]
fn import_loads_a_module_while_the_page_runs() {
    // As webpack loads a chunk: the promise settles with the module.
    let (console, _) = run(
        "console.log('first');
         import('./chunk.js')
             .then((chunk) => console.log(chunk.answer()))
             .then(() => import('./missing.js'))
             .catch((error) => console.log('failed', error.name));",
        &[("/app/chunk.js", "export const answer = () => 42;")],
    );
    assert_eq!(console, ["first", "42", "failed TypeError"]);
}

#[test]
fn bare_names_are_not_modules() {
    // Without an import map, `'lit'` names no file, as in browsers.
    let (console, requested) = run("import { html } from 'lit'; console.log(html);", &[]);
    assert_eq!(console.len(), 1);
    assert!(
        console[0].starts_with("!") && console[0].contains("lit"),
        "{console:?}"
    );
    assert!(requested.is_empty());
}

#[test]
fn the_time_a_module_takes_to_arrive_is_not_the_scripts() {
    // A timer may run for 100 ms; the module takes 300 ms to arrive.
    let (console, _) = run(
        // Some work after it arrives, so that the time limit is looked at.
        "setTimeout(() => import('./slow.js').then((slow) => {
             let sum = 0;
             for (let i = 0; i < 200000; i++) sum += i;
             console.log(slow.done, sum > 0);
         }), 0);",
        &[("/app/slow.js", "export const done = 'arrived';")],
    );
    assert_eq!(console, ["arrived true"]);
}

#[test]
fn modules_know_where_they_are_from() {
    let (console, _) = run(
        "import { from } from './m.js'; console.log(import.meta.url, from);",
        &[("/app/m.js", "export const from = import.meta.url;")],
    );
    assert_eq!(
        console,
        ["https://example.com/app/main.js https://example.com/app/m.js"]
    );
}
