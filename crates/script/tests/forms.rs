//! Form controls: their properties as scripts see them, and the events
//! from changing them.

use dom::{Document, NodeId};
use termantula_script::{Level, PageRequest, Scripts};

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

fn run(html: &str, script: &str) -> Vec<String> {
    console(&mut page(html, script).1)
}

/// The element with `id`.
fn by_id(document: &Document, id: &str) -> NodeId {
    document.element_by_id(id).expect("the element")
}

#[test]
fn text_fields_have_values() {
    let (document, mut scripts) = page(
        "<form id=f><input id=t value=start><textarea id=a>Some\ntext</textarea>\
         <input type=hidden id=h value=secret></form>",
        "const t = document.getElementById('t');
         console.log(t instanceof HTMLInputElement, t.type, t.value, t.defaultValue);
         t.value = 'typed';
         console.log(t.value, t.defaultValue, t.getAttribute('value'));
         const a = document.getElementById('a');
         console.log(a.value.replace('\\n', ' '), a.type);
         a.value = 'new';
         const h = document.getElementById('h');
         h.value = 'changed';
         console.log(h.getAttribute('value'), t.form.id, t.form.elements.length);",
    );
    assert_eq!(
        console(&mut scripts),
        [
            "true text start start",
            "typed start start",
            "Some text textarea",
            "changed f 3"
        ]
    );
    // The browser sees what scripts set.
    assert_eq!(document.value(by_id(&document, "t")), "typed");
    assert_eq!(document.value(by_id(&document, "a")), "new");
}

#[test]
fn checkboxes_and_radios_are_checked() {
    let lines = run(
        "<input type=checkbox id=c><input type=radio name=r id=r1 checked><input type=radio name=r id=r2>",
        "const c = document.getElementById('c');
         console.log(c.checked, c.value, c.defaultChecked);
         c.checked = true;
         const [r1, r2] = [document.getElementById('r1'), document.getElementById('r2')];
         r2.checked = true;
         console.log(c.checked, r1.checked, r2.checked);",
    );
    assert_eq!(lines, ["false on false", "true false true"]);
}

#[test]
fn selects_have_options() {
    let (document, mut scripts) = page(
        "<select id=s><option>One<option value=2 selected>Two<option>Three</select>",
        "const s = document.getElementById('s');
         console.log(s.type, s.length, s.selectedIndex, s.value, s.options[0].text);
         s.value = 'Three';
         console.log(s.selectedIndex, s.selectedOptions[0].text);
         s.selectedIndex = 0;
         console.log(s.value, s.options[1].selected, s.options[1].index);",
    );
    assert_eq!(
        console(&mut scripts),
        ["select-one 3 1 2 One", "2 Three", "One false 1"]
    );
    let first = document.select_options(by_id(&document, "s"))[0].node;
    assert!(document.option_selected(first));
}

#[test]
fn clicking_a_checkbox_checks_it_first() {
    let (mut document, mut scripts) = page(
        "<input type=checkbox id=c><input type=checkbox id=no>",
        "const log = (e) => console.log(e.type, e.target.id, e.target.checked);
         for (const type of ['click', 'input', 'change']) document.addEventListener(type, log);
         document.getElementById('no').addEventListener('click', (e) => e.preventDefault());",
    );
    let c = by_id(&document, "c");
    assert!(scripts.click(c, &mut document));
    assert!(document.checked(c));
    // A cancelled click puts it back, with no change.
    let no = by_id(&document, "no");
    assert!(!scripts.click(no, &mut document));
    assert!(!document.checked(no));
    assert_eq!(
        console(&mut scripts),
        [
            "click c true",
            "input c true",
            "change c true",
            "click no true"
        ]
    );
}

#[test]
fn clicking_the_checked_radio_changes_nothing() {
    let (mut document, mut scripts) = page(
        "<input type=radio name=r id=a checked><input type=radio name=r id=b>",
        "document.addEventListener('change', (e) => console.log('change', e.target.id));
         document.getElementById('b').addEventListener('click', (e) => {
           if (!window.cancelled) { window.cancelled = true; e.preventDefault(); }
         });",
    );
    let (a, b) = (by_id(&document, "a"), by_id(&document, "b"));
    scripts.click(a, &mut document);
    // Cancelled: `a` is checked again.
    scripts.click(b, &mut document);
    assert!(document.checked(a) && !document.checked(b));
    scripts.click(b, &mut document);
    assert!(!document.checked(a) && document.checked(b));
    assert_eq!(console(&mut scripts), ["change b"]);
}

#[test]
fn script_clicks_toggle_too() {
    let lines = run(
        "<input type=checkbox id=c>",
        "const c = document.getElementById('c');
         c.addEventListener('change', () => console.log('change', c.checked));
         c.click();
         console.log(c.checked);",
    );
    assert_eq!(lines, ["change true", "true"]);
}

#[test]
fn typing_sends_input_and_change() {
    let (mut document, mut scripts) = page(
        "<input id=t><p id=out></p>",
        "const t = document.getElementById('t');
         t.addEventListener('input', (e) => console.log('input', t.value, e instanceof InputEvent));
         t.addEventListener('change', () => document.getElementById('out').textContent = 'You typed ' + t.value);",
    );
    let t = by_id(&document, "t");
    document.set_value(t, "hello");
    scripts.changed(t, &mut document);
    assert_eq!(console(&mut scripts), ["input hello true"]);
    assert!(document.dump().contains("\"You typed hello\""));
}

#[test]
fn clicking_a_submit_button_fires_submit_then_asks_to_send() {
    let (mut document, mut scripts) = page(
        "<form id=f><input name=q value=x><button id=b>Go</button></form>",
        "const f = document.getElementById('f');
         document.getElementById('b').addEventListener('click', () => console.log('click'));
         f.addEventListener('submit', (event) => console.log(
             'submit', event instanceof SubmitEvent, event.submitter.id,
             event.cancelable, event.isTrusted));",
    );
    let (form, button) = (by_id(&document, "f"), by_id(&document, "b"));
    assert!(scripts.click(button, &mut document));
    assert_eq!(console(&mut scripts), ["click", "submit true b true true"]);
    assert_eq!(
        scripts.take_page_requests(),
        [PageRequest::Submit {
            form,
            submitter: Some(button)
        }]
    );
    assert!(scripts.take_page_requests().is_empty());
}

#[test]
fn cancelled_submits_are_not_sent() {
    // Cancelled by the click, by `submit`, or by an `onsubmit` that
    // returns false.
    for script in [
        "document.getElementById('b').onclick = () => false;",
        "document.getElementById('f').addEventListener('submit', (e) => e.preventDefault());",
        "document.getElementById('f').setAttribute('onsubmit', 'return false');",
    ] {
        let (mut document, mut scripts) = page(
            "<form id=f><button id=b>Go</button><button id=n type=button>No</button></form>",
            script,
        );
        scripts.click(by_id(&document, "b"), &mut document);
        // A plain button sends nothing either.
        scripts.click(by_id(&document, "n"), &mut document);
        assert_eq!(console(&mut scripts), Vec::<String>::new(), "{script}");
        assert!(scripts.take_page_requests().is_empty(), "{script}");
    }
}

#[test]
fn required_fields_stop_a_submit_before_its_event() {
    let (mut document, mut scripts) = page(
        "<form id=f><input id=t required><input type=submit id=b></form>",
        "const f = document.getElementById('f');
         f.addEventListener('submit', () => console.log('submit'));
         document.getElementById('t').addEventListener('invalid', () => console.log('invalid'));
         console.log(f.checkValidity());",
    );
    let (field, button) = (by_id(&document, "t"), by_id(&document, "b"));
    scripts.click(button, &mut document);
    // `checkValidity()` fires `invalid` too, but reports nothing.
    assert_eq!(console(&mut scripts), ["invalid", "false", "invalid"]);
    assert_eq!(scripts.take_page_requests(), [PageRequest::Invalid(field)]);
}

#[test]
fn a_cancelled_invalid_event_is_not_reported() {
    // As Modernizr tests for form validation: a hidden form whose field
    // cancels `invalid`, and a click on its button.
    let (document, mut scripts) = page(
        "<form><input id=a required><input id=b required><input id=c required><button>Go</button></form>",
        "for (const id of ['a', 'b', 'c']) {
             document.getElementById(id).addEventListener('invalid', (event) => {
                 console.log(id);
                 if (id !== 'b') event.preventDefault();
             });
         }
         document.querySelector('button').click();
         document.getElementById('b').value = 'filled';
         console.log(document.forms[0].reportValidity());
         document.getElementById('b').value = '';
         document.getElementById('b').oninvalid = () => false;
         console.log(document.forms[0].reportValidity());",
    );
    // Every invalid field hears it; the first one not cancelled is the one
    // reported.
    // A handler that returns false cancels it too.
    assert_eq!(
        console(&mut scripts),
        ["a", "b", "c", "a", "c", "false", "a", "b", "c", "false"]
    );
    assert_eq!(
        scripts.take_page_requests(),
        [PageRequest::Invalid(by_id(&document, "b"))]
    );
}

#[test]
fn scripts_can_send_forms() {
    let (document, mut scripts) = page(
        "<form id=f><input id=t required><button id=b>Go</button></form><button id=x>X</button>",
        "const f = document.forms[0];
         f.addEventListener('submit', (event) => console.log('submit', event.submitter?.id));
         f.submit();
         f.requestSubmit();
         document.getElementById('t').value = 'filled';
         f.requestSubmit();
         f.requestSubmit(document.getElementById('b'));
         try { f.requestSubmit(document.getElementById('x')); } catch (e) { console.log(e.name); }
         try { f.requestSubmit(f); } catch (e) { console.log(e.name); }",
    );
    let (form, field, button) = (
        by_id(&document, "f"),
        by_id(&document, "t"),
        by_id(&document, "b"),
    );
    // `submit()` skips the event and the check; `requestSubmit()` does both.
    assert_eq!(
        console(&mut scripts),
        ["submit undefined", "submit b", "NotFoundError", "TypeError"]
    );
    assert_eq!(
        scripts.take_page_requests(),
        [
            PageRequest::Submit {
                form,
                submitter: None
            },
            PageRequest::Invalid(field),
            PageRequest::Submit {
                form,
                submitter: None
            },
            PageRequest::Submit {
                form,
                submitter: Some(button)
            },
        ]
    );
}

#[test]
fn a_submit_listener_cannot_submit_again() {
    let (mut document, mut scripts) = page(
        "<form id=f><button id=b>Go</button></form>",
        "const f = document.getElementById('f');
         f.addEventListener('submit', () => { console.log('submit'); f.requestSubmit(); });",
    );
    let form = by_id(&document, "f");
    scripts.submit(form, &mut document);
    assert_eq!(console(&mut scripts), ["submit"]);
    assert_eq!(
        scripts.take_page_requests(),
        [PageRequest::Submit {
            form,
            submitter: None
        }]
    );
}

#[test]
fn reset_buttons_and_reset_fire_reset() {
    let (mut document, mut scripts) = page(
        "<form id=f><input id=t value=start><input type=reset id=r></form>",
        "const f = document.getElementById('f');
         const t = document.getElementById('t');
         let cancel = true;
         f.onreset = (event) => { console.log('reset', event.cancelable); return !cancel; };
         t.value = 'typed';
         f.reset();
         console.log(t.value);
         cancel = false;
         f.reset();
         console.log(t.value);
         t.value = 'again';",
    );
    assert_eq!(
        console(&mut scripts),
        ["reset true", "typed", "reset true", "start"]
    );
    let field = by_id(&document, "t");
    assert_eq!(document.value(field), "again");
    scripts.click(by_id(&document, "r"), &mut document);
    assert_eq!(console(&mut scripts), ["reset true"]);
    assert_eq!(document.value(field), "start");
    assert!(scripts.take_changed());
}
