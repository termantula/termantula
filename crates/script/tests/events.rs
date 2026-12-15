//! Events: listeners, dispatch through the tree, handlers, and the events
//! the browser sends (load, click).

use dom::{Document, NodeId};
use termantula_script::{Level, Scripts};

/// A page with `html` and its scripts' engine, once `script` has run.
fn page(html: &str, script: &str) -> (Document, Scripts) {
    let mut document = Document::parse_with_scripting(html, true);
    let mut scripts = Scripts::new().expect("engine");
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

/// Runs `script` on `html`, returning what the console was told.
fn run(html: &str, script: &str) -> Vec<String> {
    console(&mut page(html, script).1)
}

/// The first element called `name`.
fn element(document: &Document, name: &str) -> NodeId {
    (0..document.len())
        .filter_map(|index| document.node_id(index))
        .find(|&id| {
            document
                .node(id)
                .as_element()
                .is_some_and(|element| element.name() == name)
        })
        .expect("the element")
}

#[test]
fn events_capture_then_bubble() {
    let lines = run(
        "<div><p><b>x</b></p></div>",
        "const log = (where) => (e) => console.log(where, e.eventPhase, e.target.tagName,
             e.currentTarget === window ? 'window' : e.currentTarget.nodeName);
         const b = document.querySelector('b');
         for (const target of [window, document, document.querySelector('div'), b]) {
           target.addEventListener('ping', log('capture'), true);
           target.addEventListener('ping', log('bubble'));
         }
         console.log(b.dispatchEvent(new Event('ping', { bubbles: true })));
         // Without `bubbles`, only capturing and the target itself.
         b.dispatchEvent(new Event('ping'));",
    );
    assert_eq!(
        lines,
        [
            "capture 1 B window",
            "capture 1 B #document",
            "capture 1 B DIV",
            "capture 2 B B",
            "bubble 2 B B",
            "bubble 3 B DIV",
            "bubble 3 B #document",
            "bubble 3 B window",
            "true",
            "capture 1 B window",
            "capture 1 B #document",
            "capture 1 B DIV",
            "capture 2 B B",
            "bubble 2 B B",
        ]
    );
}

#[test]
fn listeners_can_stop_and_cancel() {
    let lines = run(
        "<p>x</p>",
        "const p = document.querySelector('p');
         p.addEventListener('go', (e) => { e.stopPropagation(); console.log('first') });
         p.addEventListener('go', () => console.log('second'));
         p.addEventListener('go', (e) => e.preventDefault());
         document.body.addEventListener('go', () => console.log('not reached'));
         const cancelable = new Event('go', { bubbles: true, cancelable: true });
         console.log(p.dispatchEvent(cancelable), cancelable.defaultPrevented);
         // Not cancelable: preventDefault does nothing.
         console.log(p.dispatchEvent(new Event('go', { bubbles: true })));

         const q = document.body;
         q.addEventListener('now', (e) => { e.stopImmediatePropagation(); console.log('one') });
         q.addEventListener('now', () => console.log('two'));
         q.dispatchEvent(new Event('now'));",
    );
    assert_eq!(
        lines,
        [
            "first",
            "second",
            "false true",
            "first",
            "second",
            "true",
            "one"
        ]
    );
}

#[test]
fn listener_options_are_followed() {
    let lines = run(
        "<p>x</p>",
        "const p = document.querySelector('p');
         const twice = () => console.log('added twice, runs once');
         p.addEventListener('a', twice);
         p.addEventListener('a', twice);
         p.addEventListener('a', () => console.log('once'), { once: true });
         p.addEventListener('a', (e) => { e.preventDefault(); console.log('passive') }, { passive: true });
         const removed = () => console.log('removed');
         p.addEventListener('a', removed);
         p.removeEventListener('a', removed);
         p.addEventListener('a', { handleEvent(e) { console.log('object', e.type) } });
         const event = new Event('a', { cancelable: true });
         p.dispatchEvent(event);
         console.log(event.defaultPrevented);
         p.dispatchEvent(new Event('a'));",
    );
    assert_eq!(
        lines,
        [
            "added twice, runs once",
            "once",
            "passive",
            "object a",
            "false",
            "added twice, runs once",
            "passive",
            "object a",
        ]
    );
}

#[test]
fn a_listener_that_throws_does_not_stop_the_others() {
    let lines = run(
        "<p>x</p>",
        "const p = document.querySelector('p');
         p.addEventListener('a', () => { throw new TypeError('oops') });
         p.addEventListener('a', () => console.log('still runs'));
         p.dispatchEvent(new Event('a'));
         console.log('and so does the script');",
    );
    // Reported at once, as browsers do.
    assert_eq!(
        lines,
        ["!TypeError: oops", "still runs", "and so does the script"]
    );
}

#[test]
fn handlers_are_listeners_too() {
    let lines = run(
        "<button onclick=\"console.log('attribute', this.tagName, event.type)\">x</button>\
         <a href=/ onclick='return false'>y</a>",
        "const button = document.querySelector('button');
         button.click();
         console.log(typeof button.onclick);
         button.onclick = () => console.log('property');
         button.click();
         button.onclick = null;
         button.click();
         const link = document.querySelector('a');
         const event = new MouseEvent('click', { cancelable: true });
         link.dispatchEvent(event);
         console.log('cancelled by returning false:', event.defaultPrevented);",
    );
    assert_eq!(
        lines,
        [
            "attribute BUTTON click",
            "function",
            "property",
            "cancelled by returning false: true"
        ]
    );
}

#[test]
fn custom_events_carry_details() {
    let lines = run(
        "",
        "addEventListener('note', (e) => console.log(e.detail.text, e instanceof Event, e.isTrusted));
         dispatchEvent(new CustomEvent('note', { detail: { text: 'hi' } }));",
    );
    assert_eq!(lines, ["hi true false"]);
}

#[test]
fn the_page_hears_that_it_has_loaded() {
    let (mut document, mut scripts) = page(
        "<body onload=\"console.log('body onload')\">",
        "document.addEventListener('DOMContentLoaded', (e) => console.log(e.type, e.isTrusted));
         window.addEventListener('load', () => console.log('load listener'));
         // Load events at the document don't reach the window.
         document.addEventListener('load', () => console.log('not this one'));",
    );
    scripts.interactive(&mut document).expect("interactive");
    scripts.parsed(&mut document).expect("parsed");
    scripts.loaded(&mut document).expect("loaded");
    assert_eq!(
        console(&mut scripts),
        ["DOMContentLoaded true", "body onload", "load listener"]
    );
}

#[test]
fn ready_state_follows_the_page_loading() {
    let (mut document, mut scripts) = page(
        "<body>",
        "console.log(document.readyState);
         document.onreadystatechange = () => console.log('now', document.readyState);
         document.addEventListener('DOMContentLoaded', () => console.log('DOMContentLoaded'));
         window.addEventListener('load', () => console.log('load'));",
    );
    scripts.interactive(&mut document).expect("interactive");
    scripts.parsed(&mut document).expect("parsed");
    scripts.loaded(&mut document).expect("loaded");
    assert_eq!(
        console(&mut scripts),
        [
            "loading",
            "now interactive",
            "DOMContentLoaded",
            "now complete",
            "load"
        ]
    );
}

#[test]
fn current_script_is_the_running_script_element() {
    let mut document = Document::parse_with_scripting(
        "<script id=first></script><script id=second></script>",
        true,
    );
    let mut scripts = Scripts::new().expect("engine");
    let second = document.element_by_id("second").expect("second");
    let _ = scripts.run_element(
        second,
        "console.log(document.currentScript.id);
         setTimeout(() => console.log(document.currentScript));",
        "test.js",
        &mut document,
    );
    let _ = scripts.run(
        "console.log(document.currentScript)",
        "test.js",
        &mut document,
    );
    scripts.run_timers(&mut document);
    assert_eq!(console(&mut scripts), ["second", "null", "null"]);
}

#[test]
fn clicks_reach_listeners_and_can_be_cancelled() {
    let (mut document, mut scripts) = page(
        "<p><a href=/a>A</a> <a href=/b>B</a></p>",
        "let clicks = 0;
         document.addEventListener('click', (e) => {
           clicks++;
           console.log('clicked', e.target.textContent, e.isTrusted, e instanceof MouseEvent);
           if (e.target.textContent === 'B') e.preventDefault();
           e.target.textContent += clicks;
         });",
    );
    let a = element(&document, "a");
    assert!(scripts.click(a, &mut document), "not cancelled");
    assert!(scripts.take_changed());
    let b = document
        .node(document.node(a).parent().expect("p"))
        .children()[2];
    assert!(!scripts.click(b, &mut document), "cancelled");
    assert_eq!(
        console(&mut scripts),
        ["clicked A true true", "clicked B true true"]
    );
    let dump = document.dump();
    assert!(dump.contains("\"A1\"") && dump.contains("\"B2\""), "{dump}");
}

#[test]
fn a_slow_click_listener_is_stopped_quickly() {
    let (mut document, mut scripts) = page(
        "<p>x</p>",
        "document.querySelector('p').addEventListener('click', () => { while (true) {} });",
    );
    let p = element(&document, "p");
    let start = std::time::Instant::now();
    // Stopped, so nothing cancelled it.
    assert!(scripts.click(p, &mut document));
    assert!(start.elapsed() < std::time::Duration::from_secs(1));
    // The page still works afterwards.
    scripts
        .run("console.log('still alive')", "after.js", &mut document)
        .expect("runs");
    assert_eq!(
        console(&mut scripts),
        ["!stopped: ran for longer than 100 ms", "still alive"]
    );
}
