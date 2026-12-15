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
            Level::Error => format!("!{}", message.first_line()),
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

#[test]
fn fragments_gather_nodes_to_insert_at_once() {
    assert_eq!(
        console(
            "<ul id=list><li>last</li></ul>",
            "const list = document.getElementById('list');
             const fragment = document.createDocumentFragment();
             for (const name of ['one', 'two']) {
               const li = document.createElement('li');
               li.textContent = name;
               li.id = name;
               fragment.appendChild(li);
             }
             console.log(fragment.nodeType, fragment instanceof DocumentFragment,
                 fragment.getElementById('two').textContent, fragment.querySelectorAll('li').length);
             list.insertBefore(fragment, list.firstChild);
             console.log(list.textContent, fragment.childNodes.length);
             // A script that comes out of a fragment runs, as it is put in.
             const made = new DocumentFragment();
             const s = document.createElement('script');
             s.textContent = 'console.log(\"ran\")';
             made.append(s);
             document.body.append(made);",
        ),
        ["11 true two 2", "onetwolast 0", "ran"]
    );
}

#[test]
fn nodes_are_cloned() {
    assert_eq!(
        console(
            "<div id=d class=a><p>one</p><input type=checkbox></div>",
            "const d = document.getElementById('d');
             d.querySelector('input').checked = true;
             const shallow = d.cloneNode();
             const deep = d.cloneNode(true);
             console.log(shallow.outerHTML, shallow.parentNode, deep === d);
             console.log(deep.innerHTML, deep.querySelector('input').checked);
             try { document.cloneNode(); } catch (e) { console.log(e.name); }",
        ),
        [
            "<div id=\"d\" class=\"a\"></div> null false",
            "<p>one</p><input type=\"checkbox\"> true",
            "NotSupportedError",
        ]
    );
}

#[test]
fn other_documents_can_be_made_to_parse_html_in() {
    assert_eq!(
        console(
            "<p id=page>page</p>",
            "const other = document.implementation.createHTMLDocument('');
             other.body.innerHTML = '<form></form><form></form><p id=page>other</p>' +
               '<img src=x onerror=\"console.log(1)\"><script>console.log(\"no\")</script>';
             console.log(other.nodeType, other.body.childNodes.length, other.title === '');
             console.log(other.getElementById('page').textContent,
                 document.getElementById('page').textContent);
             const p = other.querySelector('p');
             console.log(p.ownerDocument === other, p.isConnected);
             document.body.append(p);
             console.log(p.ownerDocument === document, p.isConnected,
                 document.querySelectorAll('p').length);",
        ),
        ["9 5 true", "other page", "true false", "true true 2",]
    );
}

/// Next.js compares the head's elements with `isEqualNode` to keep the
/// ones that haven't changed.
#[test]
fn nodes_are_equal_when_their_trees_match() {
    assert_eq!(
        console(
            "<div id=a class=x title=t><b>one</b> two<!--c--></div>\
             <div id=a title=t class=x><b>one</b> two<!--c--></div>\
             <div id=a class=x title=t><b>one</b> two<!--d--></div>",
            "const [a, b, c] = document.querySelectorAll('div');
             console.log(a.isEqualNode(b), b.isEqualNode(a), a.isEqualNode(c));
             console.log(a.isEqualNode(a.cloneNode(true)), a.isEqualNode(a.cloneNode(false)));
             console.log(a.isEqualNode(null), a.isSameNode(a), a.isSameNode(b));
             b.setAttribute('title', 'other');
             console.log(a.isEqualNode(b));
             console.log(a.firstChild.firstChild.isEqualNode(c.firstChild.firstChild));
             console.log(a.firstChild.isEqualNode(document.createTextNode('one')));",
        ),
        [
            "true true false",
            "true false",
            "false true false",
            "false",
            "true",
            "false"
        ]
    );
}

#[test]
fn compat_mode_says_whether_the_page_is_in_quirks_mode() {
    let script = "console.log(document.compatMode)";
    assert_eq!(console("<p>old", script), ["BackCompat"]);
    assert_eq!(console("<!DOCTYPE html><p>new", script), ["CSS1Compat"]);
}

#[test]
fn insert_adjacent_element_and_text_put_nodes_around_and_inside() {
    assert_eq!(
        console(
            "<div id=box><p id=p>middle</p></div><nav id=menu>menu</nav>",
            "const p = document.getElementById('p');
             const box = document.getElementById('box');
             // An element already in the page moves, as Wikipedia's menus do.
             const menu = document.getElementById('menu');
             console.log(box.insertAdjacentElement('beforeend', menu) === menu);
             p.insertAdjacentText('beforeBegin', '<1>');
             p.insertAdjacentText('afterbegin', '2 ');
             p.insertAdjacentElement('afterend', document.createElement('hr'));
             console.log(box.innerHTML);
             console.log(document.body.innerHTML === box.outerHTML);
             // Outside an element with no parent: nothing happens.
             const loose = document.createElement('i');
             console.log(loose.insertAdjacentElement('afterend', p));
             loose.insertAdjacentText('beforebegin', 'x');
             try { p.insertAdjacentElement('inside', loose); } catch (e) { console.log(e.name); }
             try { p.insertAdjacentElement('afterbegin', 'text'); } catch (e) { console.log(e.name); }",
        ),
        [
            "true",
            "&lt;1&gt;<p id=\"p\">2 middle</p><hr><nav id=\"menu\">menu</nav>",
            "true",
            "null",
            "SyntaxError",
            "TypeError",
        ]
    );
}

#[test]
fn templates_keep_their_contents_apart() {
    assert_eq!(
        console(
            "<p>a</p><template id=t><span>z</span></template>",
            "const parsed = document.getElementById('t');
             console.log(parsed.content.firstChild.textContent, parsed.content === parsed.content,
                 parsed instanceof HTMLTemplateElement, parsed.childNodes.length);
             // One made by a script, as docs.rs's toolbar makes one.
             const made = document.createElement('template');
             made.innerHTML = '<b>x</b><i>y</i>';
             console.log(made.content.nodeType, made.content.childNodes.length, made.childNodes.length, made.innerHTML);
             document.body.appendChild(made.content.cloneNode(true));
             console.log(document.body.innerHTML);",
        ),
        [
            "z true true 0",
            "11 2 0 <b>x</b><i>y</i>",
            "<p>a</p><template id=\"t\"><span>z</span></template><b>x</b><i>y</i>",
        ]
    );
}
