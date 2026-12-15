//! `MutationObserver`: pages hearing of changes to the tree, once the
//! script making them has finished.

use dom::Document;
use termantula_script::{Level, Scripts};

/// What the console was told when `script` ran on `html`, errors marked
/// `!`.
fn console(html: &str, script: &str) -> Vec<String> {
    let mut document = Document::parse_with_scripting(html, true);
    let mut scripts = Scripts::new().expect("engine");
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

/// A script that logs each record an observer hears, compactly.
const LOG: &str = "
    const names = (nodes) => [...nodes].map((n) => n.nodeName).join('+') || '-';
    const log = (records, observer) => {
      console.log('heard', records.length, observer instanceof MutationObserver);
      for (const r of records) {
        console.log(r.type, r.target.nodeName, names(r.addedNodes), names(r.removedNodes),
          r.previousSibling?.nodeName ?? null, r.nextSibling?.nodeName ?? null,
          r.attributeName, r.oldValue);
      }
    };";

#[test]
fn changes_to_children_are_heard_after_the_script() {
    assert_eq!(
        console(
            "<ul id=list><li>one</li></ul><p id=p></p>",
            &format!(
                "{LOG}
                 const list = document.getElementById('list');
                 new MutationObserver(log).observe(list, {{ childList: true }});
                 const li = document.createElement('li');
                 list.appendChild(li);
                 list.removeChild(list.firstChild);
                 list.innerHTML = '<li>a</li><li>b</li>';
                 // Not observed: another element.
                 document.getElementById('p').append('x');
                 console.log('script done');"
            )
        ),
        [
            "script done",
            "heard 3 true",
            "childList UL LI - LI null null null",
            "childList UL - LI null LI null null",
            "childList UL LI+LI LI null null null null",
        ]
    );
}

#[test]
fn moving_a_node_is_heard_where_it_left_and_where_it_went() {
    assert_eq!(
        console(
            "<div id=a><b>x</b></div><div id=b></div>",
            &format!(
                "{LOG}
                 new MutationObserver(log).observe(document.body, {{ childList: true, subtree: true }});
                 document.getElementById('b').append(document.querySelector('b'));"
            )
        ),
        [
            "heard 2 true",
            "childList DIV - B null null null null",
            "childList DIV B - null null null null",
        ]
    );
}

#[test]
fn attribute_and_text_changes_are_heard_with_old_values() {
    assert_eq!(
        console(
            "<div id=d class=a title=t><p>text</p></div>",
            &format!(
                "{LOG}
                 const d = document.getElementById('d');
                 new MutationObserver(log).observe(d, {{
                   attributeFilter: ['class'], attributeOldValue: true,
                   characterDataOldValue: true, subtree: true,
                 }});
                 d.classList.add('b');
                 d.title = 'not heard: filtered out';
                 d.removeAttribute('class');
                 d.removeAttribute('class');
                 d.querySelector('p').firstChild.data = 'new';"
            )
        ),
        [
            "heard 3 true",
            "attributes DIV - - null null class a",
            "attributes DIV - - null null class a b",
            "characterData #text - - null null null text",
        ]
    );
}

#[test]
fn observers_can_take_records_and_disconnect() {
    assert_eq!(
        console(
            "<div id=d></div>",
            "const d = document.getElementById('d');
             const observer = new MutationObserver(() => console.log('not called'));
             observer.observe(d, { attributes: true });
             d.id = 'e';
             const taken = observer.takeRecords();
             console.log(taken.length, taken[0].attributeName, taken[0].oldValue);
             d.id = 'f';
             observer.disconnect();
             d.id = 'g';
             const late = new MutationObserver((records) => { throw new Error('in callback'); });
             late.observe(d, { attributes: true });
             d.id = 'h';
             for (const options of [{}, { attributeOldValue: true, attributes: false }]) {
               try { observer.observe(d, options); } catch (e) { console.log(e.name); }
             }
             try { new MutationObserver(); } catch (e) { console.log(e.name); }",
        ),
        [
            "1 id null",
            "TypeError",
            "TypeError",
            "TypeError",
            "!Error: in callback"
        ]
    );
}
