//! The viewport as scripts see it: `matchMedia`, `innerWidth` and
//! `innerHeight`, and `resize`.

use dom::Document;
use termantula_script::{Level, Scripts};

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

fn viewport(width: f32, height: f32) -> style::Viewport {
    style::Viewport {
        width,
        height,
        scripting: false,
        print: false,
    }
}

#[test]
fn media_queries_are_answered_for_the_viewport() {
    let mut document = Document::parse_with_scripting("<p>", true);
    let mut scripts = Scripts::new().expect("engine");
    scripts.set_viewport(viewport(800.0, 400.0));
    let _ = scripts.run(
        "console.log(innerWidth, innerHeight);
         for (const query of ['(min-width: 600px)', '(min-width: 900px)', 'print',
                              '(prefers-color-scheme: dark)', '(scripting: enabled)']) {
           const list = matchMedia(query);
           console.log(list.media, list.matches, list instanceof EventTarget);
         }
         try { new MediaQueryList(); } catch (error) { console.log(error.name); }
         try { matchMedia(); } catch (error) { console.log(error.name); }",
        "test.js",
        &mut document,
    );
    assert_eq!(
        console(&mut scripts),
        [
            "800 400",
            "(min-width: 600px) true true",
            "(min-width: 900px) false true",
            "print false true",
            "(prefers-color-scheme: dark) false true",
            "(scripting: enabled) true true",
            "TypeError",
            "TypeError"
        ]
    );
}

#[test]
fn resizing_tells_lists_whose_answer_changed_then_the_window() {
    let mut document = Document::parse_with_scripting("<p>", true);
    let mut scripts = Scripts::new().expect("engine");
    scripts.set_viewport(viewport(800.0, 400.0));
    let _ = scripts.run(
        "const wide = matchMedia('(min-width: 600px)');
         wide.addEventListener('change', (event) =>
           console.log('wide', event.matches, event.media, event instanceof MediaQueryListEvent));
         matchMedia('(min-width: 900px)').addListener((event) => console.log('wider', event.matches));
         matchMedia('(min-height: 100px)').onchange = () => console.log('never: still true');
         addEventListener('resize', () => console.log('resize', innerWidth, wide.matches));",
        "test.js",
        &mut document,
    );
    scripts.resize(viewport(400.0, 400.0), &mut document);
    assert_eq!(
        console(&mut scripts),
        ["wide false (min-width: 600px) true", "resize 400 false"]
    );
    scripts.resize(viewport(1000.0, 400.0), &mut document);
    assert_eq!(
        console(&mut scripts),
        [
            "wide true (min-width: 600px) true",
            "wider true",
            "resize 1000 true"
        ]
    );
}

#[test]
fn the_window_has_a_name_scripts_can_set() {
    let mut document = Document::parse_with_scripting("<p>", true);
    let mut scripts = Scripts::new().expect("engine");
    let _ = scripts.run(
        "console.log(JSON.stringify(window.name), typeof name.match);
         window.name = 42;
         console.log(JSON.stringify(name));
         console.log(JSON.stringify(name.match(/\\d+/)[0]));",
        "test.js",
        &mut document,
    );
    assert_eq!(console(&mut scripts), ["\"\" function", "\"42\"", "\"42\""]);
}

#[test]
fn the_window_is_its_own_top_and_parent() {
    let mut document = Document::parse_with_scripting("<p>", true);
    let mut scripts = Scripts::new().expect("engine");
    let _ = scripts.run(
        "console.log(top === window, parent === window, frames === window, frameElement);
         parent = 5;
         console.log(parent, top === window);",
        "test.js",
        &mut document,
    );
    assert_eq!(console(&mut scripts), ["true true true null", "5 true"]);
}

#[test]
fn the_screen_is_the_size_of_the_viewport() {
    let mut document = Document::parse_with_scripting("<p>", true);
    let mut scripts = Scripts::new().expect("engine");
    scripts.set_viewport(viewport(800.0, 600.0));
    let _ = scripts.run(
        "console.log(screen.width, screen.height, screen.availWidth, screen.colorDepth);
         console.log(screen instanceof Screen, screen === window.screen);",
        "test.js",
        &mut document,
    );
    assert_eq!(console(&mut scripts), ["800 600 800 24", "true true"]);
}
