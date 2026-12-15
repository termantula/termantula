//! Timers: setTimeout, setInterval and requestAnimationFrame, on the page's
//! clock, which the tests move on with `skip` rather than waiting.

use std::time::Duration;

use dom::Document;
use termantula_script::{Level, Scripts};

/// The engine with `script` run on an empty page.
fn start(script: &str) -> (Document, Scripts) {
    let mut document = Document::parse_with_scripting("", true);
    let mut scripts = Scripts::new().expect("engine");
    scripts.run(script, "test.js", &mut document).expect("runs");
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

/// Moves the clock on by `ms` and runs what is due.
fn after(ms: u64, document: &mut Document, scripts: &mut Scripts) {
    scripts.skip(Duration::from_millis(ms));
    scripts.run_timers(document);
}

fn ms(duration: Option<Duration>) -> Option<u128> {
    duration.map(|duration| duration.as_millis())
}

#[test]
fn timeouts_run_when_due_in_order() {
    let (mut document, mut scripts) = start(
        "setTimeout(() => console.log('later'), 200);
         setTimeout((a, b) => console.log('soon', a + b), 100, 1, 2);
         setTimeout(\"console.log('from a string')\", 100);
         const cleared = setTimeout(() => console.log('never'), 50);
         clearTimeout(cleared);",
    );
    assert!(
        console(&mut scripts).is_empty(),
        "nothing runs during the script"
    );
    // About 100 ms to go (a little less, as time passes).
    let wait = ms(scripts.next_timer()).expect("a timer");
    assert!((90..=100).contains(&wait), "{wait}");

    after(100, &mut document, &mut scripts);
    assert_eq!(console(&mut scripts), ["soon 3", "from a string"]);
    after(100, &mut document, &mut scripts);
    assert_eq!(console(&mut scripts), ["later"]);
    assert_eq!(scripts.next_timer(), None);
}

#[test]
fn intervals_repeat_until_cleared() {
    let (mut document, mut scripts) = start(
        "let n = 0;
         const id = setInterval(() => { n++; console.log('tick', n); if (n === 3) clearInterval(id) }, 50);",
    );
    for _ in 0..5 {
        after(50, &mut document, &mut scripts);
    }
    assert_eq!(console(&mut scripts), ["tick 1", "tick 2", "tick 3"]);
    assert_eq!(scripts.next_timer(), None);
}

#[test]
fn a_timer_set_by_a_timer_waits_for_the_next_turn() {
    // Otherwise `setTimeout(again, 0)` would never let the browser go.
    let (mut document, mut scripts) = start(
        "let n = 0;
         const again = () => { console.log('run', ++n); setTimeout(again, 0) };
         setTimeout(again, 0);",
    );
    scripts.run_timers(&mut document);
    assert_eq!(console(&mut scripts), ["run 1"]);
    assert_eq!(ms(scripts.next_timer()), Some(0));
    scripts.run_timers(&mut document);
    assert_eq!(console(&mut scripts), ["run 2"]);
}

#[test]
fn deeply_nested_timers_wait_at_least_4_ms() {
    let (mut document, mut scripts) = start(
        "const again = () => setTimeout(again, 0);
         setTimeout(again, 0);",
    );
    // Levels 1 to 5 may have no delay; after that, 4 ms.
    for _ in 0..5 {
        assert_eq!(ms(scripts.next_timer()), Some(0));
        scripts.run_timers(&mut document);
    }
    let wait = ms(scripts.next_timer()).expect("a timer");
    assert!((3..=4).contains(&wait), "{wait}");
}

#[test]
fn animation_frames_come_together_with_a_time() {
    let (mut document, mut scripts) = start(
        "requestAnimationFrame((t) => console.log('a', typeof t, t <= performance.now()));
         requestAnimationFrame(() => console.log('b'));
         const cancelled = requestAnimationFrame(() => console.log('never'));
         cancelAnimationFrame(cancelled);",
    );
    scripts.run_timers(&mut document);
    assert_eq!(console(&mut scripts), ["a number true", "b"]);
    assert_eq!(scripts.next_timer(), None);

    // The next frame is a 60th of a second after that one.
    scripts
        .run(
            "requestAnimationFrame(() => console.log('c'))",
            "more.js",
            &mut document,
        )
        .expect("runs");
    let wait = ms(scripts.next_timer()).expect("a frame");
    assert!((10..=17).contains(&wait), "{wait}");
    after(17, &mut document, &mut scripts);
    assert_eq!(console(&mut scripts), ["c"]);
}

#[test]
fn a_timer_that_throws_does_not_stop_the_others() {
    let (mut document, mut scripts) = start(
        "setTimeout(() => { throw new Error('bad timer') }, 10);
         setTimeout(() => console.log('fine'), 10);",
    );
    after(10, &mut document, &mut scripts);
    assert_eq!(console(&mut scripts), ["!Error: bad timer", "fine"]);
}

#[test]
fn a_slow_interval_is_stopped_for_good() {
    let (mut document, mut scripts) = start(
        "setInterval(() => { while (true) {} }, 10);
         setTimeout(() => console.log('still runs'), 20);",
    );
    after(10, &mut document, &mut scripts);
    assert_eq!(
        console(&mut scripts),
        ["!stopped: ran for longer than 100 ms"]
    );
    // The interval is gone, so the timeout has its turn.
    after(10, &mut document, &mut scripts);
    assert_eq!(console(&mut scripts), ["still runs"]);
    assert_eq!(scripts.next_timer(), None);
}

#[test]
fn timers_change_the_document() {
    let (mut document, mut scripts) =
        start("setTimeout(() => document.body.append('Later text'), 1000);");
    assert!(!scripts.take_changed());
    after(1000, &mut document, &mut scripts);
    assert!(scripts.take_changed());
    assert!(document.dump().contains("\"Later text\""));
}

#[test]
fn idle_callbacks_run_once_timers_have() {
    let (mut document, mut scripts) = start(
        "requestIdleCallback((deadline) => console.log('idle', deadline.didTimeout,
             deadline.timeRemaining() > 0, deadline.timeRemaining() <= 50));
         const cancelled = requestIdleCallback(() => console.log('never'));
         cancelIdleCallback(cancelled);
         console.log('script');",
    );
    assert_eq!(console(&mut scripts), ["script"]);
    after(0, &mut document, &mut scripts);
    assert_eq!(console(&mut scripts), ["idle false true true"]);
}
