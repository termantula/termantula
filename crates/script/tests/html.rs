//! Scripts reading and writing HTML: `innerHTML`, `outerHTML` and
//! `insertAdjacentHTML`. The expected results are what browsers give.

use dom::Document;
use termantula_script::{Level, Scripts};

/// Runs `script` on `html` (a page whose scripts run), returning the
/// document afterwards, what the console was told (errors marked `!`),
/// and whether the document changed.
fn run(html: &str, script: &str) -> (Document, Vec<String>, bool) {
    let mut document = Document::parse_with_scripting(html, true);
    let mut scripts = Scripts::new().expect("engine");
    let _ = scripts.run(script, "test.js", &mut document);
    let console = scripts
        .take_messages()
        .into_iter()
        .map(|message| match message.level {
            Level::Error => format!("!{}", message.text),
            _ => message.text,
        })
        .collect();
    let changed = scripts.take_changed();
    (document, console, changed)
}

/// What the console was told.
fn console(html: &str, script: &str) -> Vec<String> {
    run(html, script).1
}

#[test]
fn inner_and_outer_html_can_be_read() {
    assert_eq!(
        console(
            "<div id=d><p class=x>a &amp; b<br></p><!--c--></div>",
            "const d = document.getElementById('d');
             console.log(d.innerHTML);
             console.log(d.outerHTML);
             console.log(document.body.firstChild.firstChild.innerHTML);",
        ),
        [
            "<p class=\"x\">a &amp; b<br></p><!--c-->",
            "<div id=\"d\"><p class=\"x\">a &amp; b<br></p><!--c--></div>",
            "a &amp; b<br>",
        ]
    );
}

#[test]
fn setting_inner_html_replaces_the_contents() {
    let (document, console, changed) = run(
        "<ul id=list><li id=old>old</li></ul>",
        "const list = document.getElementById('list');
         const old = document.getElementById('old');
         list.innerHTML = '<li>one<li class=two>two';
         console.log(list.children.length, list.lastChild.className, old.parentNode);
         console.log(list.querySelector('.two').textContent, document.getElementById('old'));
         list.innerHTML = null;
         console.log(list.childNodes.length, JSON.stringify(list.innerHTML));
         list.innerHTML = 5;
         console.log(list.textContent);",
    );
    assert_eq!(console, ["2 two null", "two null", "0 \"\"", "5"]);
    assert!(changed);
    let list = document.element_by_id("list").expect("list");
    assert_eq!(document.inner_html(list), "5");
}

#[test]
fn scripts_set_with_inner_html_dont_run_but_their_elements_work() {
    assert_eq!(
        console(
            "<body><div id=d></div>",
            "const d = document.getElementById('d');
             d.innerHTML = '<script>console.log(\"ran\")</script><img onerror=\"console.log(1)\"><button>Go</button>';
             console.log(d.children.length, d.lastChild instanceof HTMLButtonElement);
             // Moved elsewhere, it still doesn't run.
             document.body.appendChild(d.firstChild);
             // Text set into a script element by innerHTML runs, as it
             // would with textContent.
             const s = document.createElement('script');
             document.body.appendChild(s);
             s.innerHTML = 'console.log(\"from innerHTML of a script\")';",
        ),
        ["3 true", "from innerHTML of a script"]
    );
}

#[test]
fn outer_html_replaces_the_element() {
    let (document, console, _) = run(
        "<div id=box><p id=p>old</p></div>",
        "const p = document.getElementById('p');
         p.outerHTML = '<h2>new</h2><p>two</p>';
         console.log(p.parentNode, document.getElementById('box').innerHTML);
         // Without a parent, nothing happens.
         p.outerHTML = '<i>gone</i>';
         console.log(p.outerHTML);
         try { document.documentElement.outerHTML = 'x'; } catch (e) { console.log(e.name); }",
    );
    assert_eq!(
        console,
        [
            "null <h2>new</h2><p>two</p>",
            "<p id=\"p\">old</p>",
            "NoModificationAllowedError",
        ]
    );
    let box_ = document.element_by_id("box").expect("box");
    assert_eq!(document.inner_html(box_), "<h2>new</h2><p>two</p>");
}

#[test]
fn insert_adjacent_html_puts_html_around_and_inside() {
    assert_eq!(
        console(
            "<div id=box><p id=p>middle</p></div>",
            "const p = document.getElementById('p');
             p.insertAdjacentHTML('beforebegin', '<i>1</i>');
             p.insertAdjacentHTML('afterBegin', '<b>2</b> ');
             p.insertAdjacentHTML('beforeend', ' <b>3</b>');
             p.insertAdjacentHTML('AFTEREND', '<i>4</i>');
             console.log(document.getElementById('box').innerHTML);
             // Parsed as it would be where it goes: in a table, a row.
             document.body.insertAdjacentHTML('beforeend', '<table id=t></table>');
             document.getElementById('t').insertAdjacentHTML('afterbegin', '<tr><td>x');
             console.log(document.getElementById('t').innerHTML);
             try { p.insertAdjacentHTML('inside', 'x'); } catch (e) { console.log(e.name); }
             try { document.documentElement.insertAdjacentHTML('afterend', 'x'); }
             catch (e) { console.log(e.name); }",
        ),
        [
            "<i>1</i><p id=\"p\"><b>2</b> middle <b>3</b></p><i>4</i>",
            "<tbody><tr><td>x</td></tr></tbody>",
            "SyntaxError",
            "NoModificationAllowedError",
        ]
    );
}
