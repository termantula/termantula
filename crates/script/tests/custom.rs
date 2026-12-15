//! Custom elements: `customElements`, upgrades and lifecycle callbacks.
//! The expected results are what browsers give.

use dom::Document;
use termantula_script::{Level, Scripts};

/// What the console was told after `script` ran on `html`, errors marked
/// `!`, and the document.
fn run(html: &str, script: &str) -> (Vec<String>, Document) {
    let mut document = Document::parse_with_scripting(html, true);
    let mut scripts = Scripts::new().expect("engine");
    let _ = scripts.run(script, "test.js", &mut document);
    let console = scripts
        .take_messages()
        .into_iter()
        .map(|message| match message.level {
            Level::Error => format!("!{}", message.first_line()),
            _ => message.text,
        })
        .collect();
    (console, document)
}

fn console(html: &str, script: &str) -> Vec<String> {
    run(html, script).0
}

/// A class that logs each callback, defined as `name`.
const LOGGING: &str = "
    const log = [];
    class Logging extends HTMLElement {
        static observedAttributes = ['size'];
        constructor() { super(); log.push('constructed ' + this.id); }
        connectedCallback() { log.push('connected ' + this.id); }
        disconnectedCallback() { log.push('disconnected ' + this.id); }
        attributeChangedCallback(name, oldValue, newValue) {
            log.push(`${name} ${oldValue} -> ${newValue} on ${this.id}`);
        }
    }
    const flush = () => { console.log(log.join(', ')); log.length = 0; };
";

#[test]
fn defining_upgrades_the_elements_in_the_page() {
    assert_eq!(
        console(
            "<my-box id=a size=2></my-box><div><my-box id=b></my-box></div><other-box id=c></other-box>",
            &format!(
                "{LOGGING}
                 const a = document.getElementById('a');
                 console.log(a instanceof HTMLElement, a instanceof Logging, a.constructor.name);
                 customElements.define('my-box', Logging);
                 flush();
                 console.log(a instanceof Logging, document.getElementById('c') instanceof Logging);
                 console.log(customElements.get('my-box') === Logging,
                     customElements.getName(Logging), customElements.get('nope'));"
            ),
        ),
        [
            "true false HTMLElement",
            // In tree order: attributes first, then connected.
            "constructed a, size null -> 2 on a, connected a, constructed b, connected b",
            "true false",
            "true my-box undefined",
        ]
    );
}

#[test]
fn callbacks_follow_the_element_in_and_out_of_the_page() {
    assert_eq!(
        console(
            "<div id=place></div>",
            &format!(
                "{LOGGING}
                 customElements.define('my-box', Logging);
                 const made = document.createElement('my-box');
                 made.id = 'm';
                 flush();
                 const place = document.getElementById('place');
                 place.append(made);
                 made.setAttribute('size', '3');
                 made.setAttribute('other', 'x');
                 made.removeAttribute('size');
                 flush();
                 // Moving it disconnects and connects it again.
                 document.body.append(made);
                 flush();
                 made.remove();
                 flush();
                 // Made by `new`, and by innerHTML.
                 const direct = new Logging();
                 console.log(direct.localName, direct.isConnected, direct instanceof Logging);
                 place.innerHTML = '<my-box id=inner size=1></my-box>';
                 flush();
                 place.textContent = '';
                 flush();"
            ),
        ),
        [
            "constructed ",
            "connected m, size null -> 3 on m, size 3 -> null on m",
            "disconnected m, connected m",
            "disconnected m",
            "my-box false true",
            // `new` constructs at once; innerHTML upgrades the element it
            // made, attributes and all.
            "constructed , constructed inner, size null -> 1 on inner, connected inner",
            "disconnected inner",
        ]
    );
}

#[test]
fn copies_and_detached_trees_are_upgraded_but_not_connected() {
    assert_eq!(
        console(
            "<my-box id=a></my-box>",
            &format!(
                "{LOGGING}
                 customElements.define('my-box', Logging);
                 flush();
                 const copy = document.getElementById('a').cloneNode();
                 console.log(copy instanceof Logging);
                 const holder = document.createElement('div');
                 holder.innerHTML = '<my-box id=d></my-box>';
                 flush();
                 document.body.append(holder);
                 flush();"
            ),
        ),
        [
            "constructed a, connected a",
            "true",
            "constructed a, constructed d",
            "connected d",
        ]
    );
}

#[test]
fn errors_in_constructors_and_callbacks_are_reported() {
    assert_eq!(
        console(
            "<bad-box></bad-box><noisy-box></noisy-box>",
            "customElements.define('bad-box', class extends HTMLElement {
                 constructor() { super(); throw new Error('broken'); }
             });
             console.log(document.querySelector('bad-box') instanceof HTMLElement,
                 document.querySelector('bad-box').constructor.name);
             customElements.define('noisy-box', class extends HTMLElement {
                 connectedCallback() { throw new Error('noisy'); }
             });
             console.log('still running');",
        ),
        [
            "!Error: broken",
            "true HTMLElement",
            "!Error: noisy",
            "still running",
        ]
    );
}

#[test]
fn define_checks_its_arguments() {
    assert_eq!(
        console(
            "",
            "class A extends HTMLElement {}
             const attempt = (name, constructor) => {
                 try { customElements.define(name, constructor); return 'ok'; }
                 catch (error) { return error.name; }
             };
             console.log(attempt('a-b', A), attempt('a-b', class extends HTMLElement {}),
                 attempt('c-d', A), attempt('nodash', class extends HTMLElement {}),
                 attempt('Up-per', class extends HTMLElement {}),
                 attempt('font-face', class extends HTMLElement {}), attempt('e-f', 5));
             try { new HTMLElement(); } catch (error) { console.log(error.name); }
             try { new (class extends HTMLElement {})(); } catch (error) { console.log(error.name); }
             customElements.define('x-button', class extends HTMLButtonElement {}, { extends: 'button' });
             console.log(typeof customElements.get('x-button'));",
        ),
        [
            "ok NotSupportedError NotSupportedError SyntaxError SyntaxError SyntaxError TypeError",
            "TypeError",
            "TypeError",
            "function",
        ]
    );
}

#[test]
fn when_defined_waits_for_the_definition() {
    assert_eq!(
        console(
            "",
            "customElements.whenDefined('late-box').then((c) => console.log('defined', c.name));
             customElements.whenDefined('nodash').catch((error) => console.log(error.name));
             console.log('before');
             customElements.define('late-box', class Late extends HTMLElement {});
             customElements.whenDefined('late-box').then((c) => console.log('again', c.name));",
        ),
        ["before", "SyntaxError", "defined Late", "again Late"]
    );
}

#[test]
fn elements_get_internals() {
    assert_eq!(
        console(
            "<form><field-box></field-box></form>",
            "customElements.define('field-box', class extends HTMLElement {
                 static formAssociated = true;
                 constructor() { super(); this.internals = this.attachInternals(); }
             });
             const field = document.querySelector('field-box');
             const internals = field.internals;
             internals.setFormValue('v');
             internals.setValidity({ valueMissing: true }, 'Fill it in');
             internals.states.add('busy');
             console.log(internals.form.localName, internals.validity.valid,
                 internals.validationMessage, internals.states.has('busy'));
             try { field.attachInternals(); } catch (error) { console.log(error.name); }
             try { document.createElement('div').attachInternals(); } catch (error) { console.log(error.name); }",
        ),
        [
            "form false Fill it in true",
            "NotSupportedError",
            "NotSupportedError"
        ]
    );
}

#[test]
fn defined_elements_match_defined() {
    let (console, _) = run(
        "<my-box></my-box><later-box></later-box><p></p>",
        "customElements.define('my-box', class extends HTMLElement {});
         console.log(document.querySelectorAll(':defined').length,
             document.querySelector('later-box').matches(':not(:defined)'),
             document.querySelector('my-box').matches(':defined'));",
    );
    // html, head, body, p and my-box.
    assert_eq!(console, ["5 true true"]);
}
