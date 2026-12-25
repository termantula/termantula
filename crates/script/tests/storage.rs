//! `localStorage` and `sessionStorage`: text pages keep in the browser,
//! for their origin. The expected results are what browsers give.

use dom::Document;
use termantula_script::{Level, Scripts};
use url::Url;

/// Runs `script` on a page at `address` whose storage is `local` and
/// `session`, and returns what the console was told, errors marked `!`.
fn run_at(
    address: &str,
    local: &net::Storage,
    session: &net::Storage,
    script: &str,
) -> Vec<String> {
    let mut document = Document::parse_with_scripting("<p>Page</p>", true);
    let mut scripts = Scripts::new().expect("engine");
    let url = Url::parse(address).expect("URL");
    scripts.set_url(&url, &url);
    scripts.set_storage(local.clone(), session.clone());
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

/// Runs `script` on <https://example.com/page> with fresh storage.
fn run(script: &str) -> Vec<String> {
    let fresh = net::Storage::in_memory;
    run_at("https://example.com/page", &fresh(), &fresh(), script)
}

#[test]
fn items_are_set_read_and_removed() {
    assert_eq!(
        run("localStorage.setItem('theme', 'dark');
             localStorage.setItem('count', 3);
             console.log(localStorage.getItem('theme'), typeof localStorage.getItem('count'),
               localStorage.getItem('missing'), localStorage.length);
             console.log(localStorage.key(0), localStorage.key(1), localStorage.key(2));
             localStorage.removeItem('theme');
             console.log(localStorage.length, localStorage.getItem('theme'));
             localStorage.clear();
             console.log(localStorage.length);
             console.log(localStorage instanceof Storage, window.localStorage === localStorage,
               localStorage !== sessionStorage);"),
        [
            "dark string null 2",
            "count theme null",
            "1 null",
            "0",
            "true true true"
        ]
    );
}

#[test]
fn items_are_properties_too() {
    assert_eq!(
        run("localStorage.theme = 'light';
             localStorage['a b'] = { toString: () => 'object' };
             console.log(localStorage.getItem('theme'), localStorage['a b'], localStorage.nothing);
             console.log('theme' in localStorage, 'nothing' in localStorage, 'getItem' in localStorage);
             console.log(Object.keys(localStorage).join(), JSON.stringify(localStorage));
             delete localStorage.theme;
             console.log(localStorage.getItem('theme'));
             // Storage's own members win when read; setting one stores an item.
             localStorage.setItem('length', 'stored');
             console.log(localStorage.length, localStorage.getItem('length'));
             localStorage.getItem = 'x';
             console.log(typeof localStorage.getItem, localStorage.getItem('getItem'));"),
        [
            "light object undefined",
            "true false true",
            "a b,theme {\"a b\":\"object\",\"theme\":\"light\"}",
            "null",
            "2 stored",
            "function x"
        ]
    );
}

#[test]
fn bad_calls_throw_as_in_browsers() {
    assert_eq!(
        run("for (const call of [
               () => localStorage.getItem(),
               () => localStorage.setItem('only key'),
               () => Storage.prototype.getItem.call({}, 'a'),
               () => new Storage(),
               () => localStorage.setItem('big', 'x'.repeat(5 * 1024 * 1024)),
             ]) {
               try { call(); console.log('ok'); } catch (e) { console.log(e.name); }
             }
             console.log(localStorage.length);"),
        [
            "TypeError",
            "TypeError",
            "TypeError",
            "TypeError",
            "QuotaExceededError",
            "0"
        ]
    );
}

#[test]
fn pages_of_one_origin_share_their_items_and_others_cant_see_them() {
    let local = net::Storage::in_memory();
    let session = net::Storage::in_memory();
    run_at(
        "https://example.com/one",
        &local,
        &session,
        "localStorage.shared = 'yes'; sessionStorage.tab = 'this tab';",
    );
    assert_eq!(
        run_at(
            "https://example.com/two",
            &local,
            &session,
            "console.log(localStorage.shared, sessionStorage.tab);",
        ),
        ["yes this tab"]
    );
    assert_eq!(
        run_at(
            "https://other.example/",
            &local,
            &session,
            "console.log(localStorage.length, sessionStorage.length);",
        ),
        ["0 0"]
    );
    // Another tab has its own sessionStorage.
    assert_eq!(
        run_at(
            "https://example.com/three",
            &local,
            &net::Storage::in_memory(),
            "console.log(localStorage.shared, sessionStorage.tab);",
        ),
        ["yes undefined"]
    );
}

#[test]
fn pages_without_an_origin_may_not_use_storage() {
    let fresh = net::Storage::in_memory;
    assert_eq!(
        run_at(
            "data:text/html,page",
            &fresh(),
            &fresh(),
            "try { localStorage; } catch (e) { console.log(e.name); }
             try { sessionStorage; } catch (e) { console.log(e.name); }
             console.log('localStorage' in window);",
        ),
        ["SecurityError", "SecurityError", "true"]
    );
}

#[test]
fn text_that_isnt_unicode_is_kept_with_replacement_characters() {
    assert_eq!(
        run("localStorage.setItem('k\\uD800', 'x\\uDC00y');
             console.log(localStorage.getItem('k\\uFFFD') === 'x\\uFFFDy', localStorage.length);"),
        ["true 1"]
    );
}
