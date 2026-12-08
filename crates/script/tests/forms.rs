//! Form controls: their properties as scripts see them, and the events
//! from changing them.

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
            Level::Error => format!("!{}", message.text),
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
