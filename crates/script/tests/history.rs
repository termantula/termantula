//! `history`: pages adding places to the tab's history (`pushState`),
//! hearing `popstate` when you go back to them, and moving through it;
//! and `structuredClone`, which copies their states.

use dom::Document;
use termantula_script::{Level, PageRequest, Scripts};
use url::Url;

/// A page at <https://example.com/dir/page>, and its scripts' engine, once
/// `script` has run.
fn page(script: &str) -> (Document, Scripts) {
    let mut document = Document::parse_with_scripting("<p>Page</p>", true);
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

fn url(text: &str) -> Url {
    Url::parse(text).expect("URL")
}

#[test]
fn push_state_adds_a_place_without_loading() {
    let (_, mut scripts) = page(
        "history.pushState({ page: 2 }, '', 'two?x=1');
         console.log(location.href, history.state.page, document.URL);
         history.replaceState(null, '');
         console.log(location.href, history.state);
         history.pushState('three', '', '#three');
         history.back();
         history.go(-2);
         history.forward();
         try { history.pushState(null, '', 'https://other.example/'); }
         catch (e) { console.log(e.name, location.pathname); }
         try { history.pushState(() => 1, ''); } catch (e) { console.log(e.name); }",
    );
    assert_eq!(
        console(&mut scripts),
        [
            "https://example.com/dir/two?x=1 2 https://example.com/dir/two?x=1",
            "https://example.com/dir/two?x=1 null",
            "SecurityError /dir/two",
            "DataCloneError",
        ]
    );
    assert_eq!(
        scripts.take_page_requests(),
        [
            PageRequest::History {
                url: url("https://example.com/dir/two?x=1"),
                state: 1,
                replace: false,
            },
            PageRequest::History {
                url: url("https://example.com/dir/two?x=1"),
                state: 2,
                replace: true,
            },
            PageRequest::History {
                url: url("https://example.com/dir/two?x=1#three"),
                state: 3,
                replace: false,
            },
            PageRequest::Traverse(-1),
            PageRequest::Traverse(-2),
            PageRequest::Traverse(1),
        ]
    );
}

#[test]
fn going_back_to_a_place_fires_popstate_with_its_state() {
    let (mut document, mut scripts) = page(
        "const state = { items: [1, 2], when: new Date(0) };
         history.pushState(state, '', 'list');
         // The state is a copy: changing the object later changes nothing.
         state.items.push(3);
         history.pushState(null, '', 'list#end');
         addEventListener('popstate', (e) => console.log('popstate',
             e instanceof PopStateEvent, JSON.stringify(e.state), e.state === history.state,
             location.pathname + location.hash));
         addEventListener('hashchange', () => console.log('hashchange'));
         console.log(history.length);",
    );
    // The browser hadn't said: the place on screen was the first.
    assert_eq!(console(&mut scripts), ["3"]);
    scripts.set_history(3, 2);
    // Back to the place `list` made: its state, and the fragment changed.
    scripts.moved_within(&url("https://example.com/dir/list"), Some(1), &mut document);
    // Back to where the page started, which has no state.
    scripts.moved_within(&url("https://example.com/dir/page"), None, &mut document);
    let _ = scripts.run(
        "console.log(history.length, history.state)",
        "test.js",
        &mut document,
    );
    assert_eq!(
        console(&mut scripts),
        [
            "popstate true {\"items\":[1,2],\"when\":\"1970-01-01T00:00:00.000Z\"} true /dir/list",
            "hashchange",
            "popstate true null true /dir/page",
            "3 null",
        ]
    );
}

#[test]
fn structured_clone_copies_what_can_be_copied() {
    let (_, mut scripts) = page(
        "const original = { n: 1, list: [1, { deep: true }], map: new Map([['k', new Set([1])]]),
           date: new Date(5), bytes: new Uint8Array([1, 2]) };
         original.self = original;
         const copy = structuredClone(original);
         console.log(copy !== original, copy.self === copy, copy.list[1].deep,
           copy.map.get('k').has(1), copy.date.getTime(), copy.bytes[1],
           copy.list !== original.list);
         for (const bad of [() => 1, document.body, Symbol('s')]) {
           try { structuredClone(bad); } catch (e) { console.log(e.name); }
         }",
    );
    assert_eq!(
        console(&mut scripts),
        [
            "true true true true 5 2 true",
            "DataCloneError",
            "DataCloneError",
            "DataCloneError"
        ]
    );
}
