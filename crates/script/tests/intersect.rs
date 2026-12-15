//! `IntersectionObserver`: until scripts can see layout, every element
//! observed is reported once as wholly in view, after the script.

use std::time::Duration;

use dom::Document;
use termantula_script::{Level, Scripts};

/// What the console was told when `script` ran, then after the timers
/// that were due ran, errors marked `!`.
fn console(html: &str, script: &str) -> Vec<String> {
    let mut document = Document::parse_with_scripting(html, true);
    let mut scripts = Scripts::new().expect("engine");
    let _ = scripts.run(script, "test.js", &mut document);
    scripts.skip(Duration::from_millis(1));
    scripts.run_timers(&mut document);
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
fn observed_elements_are_reported_in_view_after_the_script() {
    assert_eq!(
        console(
            "<img id=a><img id=b><img id=c>",
            "const observer = new IntersectionObserver((entries, o) => {
               console.log('heard', entries.length, o === observer);
               for (const e of entries) {
                 console.log(e.target.id, e.isIntersecting, e.intersectionRatio,
                   e instanceof IntersectionObserverEntry);
               }
             }, { threshold: [0.5, 0] });
             console.log(observer.thresholds.join(), observer.rootMargin, observer.root);
             for (const id of ['a', 'b', 'c', 'a']) observer.observe(document.getElementById(id));
             observer.unobserve(document.getElementById('b'));
             console.log('script done');",
        ),
        [
            "0,0.5 0px 0px 0px 0px null",
            "script done",
            "heard 2 true",
            "a true 1 true",
            "c true 1 true",
        ]
    );
}

#[test]
fn bad_arguments_throw() {
    assert_eq!(
        console(
            "",
            "for (const make of [
               () => new IntersectionObserver(),
               () => new IntersectionObserver(() => {}, { threshold: 2 }),
               () => new IntersectionObserver(() => {}).observe('x'),
             ]) {
               try { make(); console.log('made'); } catch (e) { console.log(e.name); }
             }
             const o = new IntersectionObserver(() => console.log('never'));
             o.observe(document.body);
             o.disconnect();",
        ),
        ["TypeError", "RangeError", "TypeError"]
    );
}
