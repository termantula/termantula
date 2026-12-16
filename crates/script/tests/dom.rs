//! Scripts using the DOM: reading the document, and changing it.

use dom::Document;
use termantula_script::{Level, Scripts};

/// Runs `script` on `html`, returning the document afterwards, what the
/// console was told (errors marked `!`), and whether the document changed.
fn run(html: &str, script: &str) -> (Document, Vec<String>, bool) {
    let mut document = Document::parse(html);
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

/// The `<body>`'s contents afterwards, as a compact tree dump.
fn body_after(html: &str, script: &str) -> String {
    let (document, console, _) = run(html, script);
    let errors: Vec<&String> = console
        .iter()
        .filter(|line| line.starts_with('!'))
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let dump = document.dump();
    let lines: Vec<&str> = dump.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim() == "<body>")
        .expect("a body");
    lines[start + 1..]
        .iter()
        .map(|line| line.trim())
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn the_document_can_be_read() {
    let html = "<title> A  page </title><div id=main class='a b'><p>One</p><p class=b>Two <b>2</b></p></div>";
    assert_eq!(
        console(
            html,
            "console.log(document.title);
             const main = document.getElementById('main');
             console.log(main.tagName, main.id, main.className, main.children.length);
             console.log(document.querySelectorAll('p').length, document.querySelector('.b').tagName);
             console.log(main.querySelector('p.b').textContent);
             console.log(document.body.firstElementChild === main, main.parentNode === document.body);
             console.log(document.documentElement.tagName, document.head.childElementCount);
             console.log(main.classList.contains('b'), main.getAttribute('ID'), main.getAttribute('x'));
             console.log(document.getElementsByClassName('b').length, document.getElementsByTagName('P').length);
             console.log(document.querySelector('b').closest('div') === main, main.matches('#main.a'));
             console.log(main.firstChild.nextSibling.previousSibling === main.firstChild);",
        ),
        [
            "A page",
            "DIV main a b 2",
            "2 DIV",
            "Two 2",
            "true true",
            "HTML 1",
            "true main null",
            "2 2",
            "true true",
            "true",
        ]
    );
}

#[test]
fn nodes_are_made_and_moved() {
    assert_eq!(
        body_after(
            "<ul><li>one</li></ul><p id=p>old</p>",
            "const list = document.querySelector('ul');
             const item = document.createElement('li');
             item.textContent = 'two';
             list.appendChild(item);
             list.prepend('zero');
             document.getElementById('p').remove();
             document.body.append(document.createTextNode('end'));",
        ),
        r#"<ul> "zero" <li> "one" <li> "two" "end""#
    );
}

#[test]
fn attributes_classes_and_styles_are_set() {
    assert_eq!(
        body_after(
            "<p class=a style='color: red'>x</p>",
            "const p = document.querySelector('p');
             p.classList.add('b', 'c');
             p.classList.remove('a');
             p.classList.toggle('c');
             p.id = 'main';
             p.style.display = 'none';
             p.style.color = '';
             p.setAttribute('data-x', 1);
             p.hidden = true;",
        ),
        r#"<p class="b" style="display: none" id="main" data-x="1" hidden=""> "x""#
    );
}

#[test]
fn changes_are_noted() {
    let (_, _, changed) = run("<p>x</p>", "document.querySelector('p').textContent");
    assert!(!changed);
    let (_, _, changed) = run("<p>x</p>", "document.querySelector('p').textContent = 'y'");
    assert!(changed);
}

#[test]
fn mistakes_are_errors_not_crashes() {
    let lines = console(
        "<div><p>x</p></div>",
        "const div = document.querySelector('div');
         const p = div.firstChild;
         try { p.appendChild(div) } catch (e) { console.log(e.name) }
         try { document.body.removeChild(p) } catch (e) { console.log(e.name) }
         try { document.querySelector('###') } catch (e) { console.log(e.name) }
         try { div.appendChild('text') } catch (e) { console.log(e.constructor.name) }
         p.textContent = 'x';
         p.firstChild.appendChild;
         try { p.firstChild.appendChild(div) } catch (e) { console.log(e.name) }",
    );
    assert_eq!(
        lines,
        [
            "HierarchyRequestError",
            "NotFoundError",
            "SyntaxError",
            "TypeError",
            "HierarchyRequestError"
        ]
    );
}

#[test]
fn each_node_has_one_object() {
    assert_eq!(
        console(
            "<p>x</p>",
            "const a = document.querySelector('p'); const b = document.body.firstChild;
             a.expando = 5; console.log(a === b, b.expando, a instanceof Element, a instanceof Node)",
        ),
        ["true 5 true true"]
    );
}

#[test]
fn the_document_is_the_same_between_runs() {
    let mut document = Document::parse("<p>x</p>");
    let mut scripts = Scripts::new().expect("engine");
    scripts
        .run(
            "window.saved = document.querySelector('p'); saved.textContent = 'y'",
            "a.js",
            &mut document,
        )
        .expect("a");
    // Back with the page between runs.
    assert!(document.dump().contains("\"y\""));
    scripts
        .run(
            "console.log(saved.textContent, saved.isConnected)",
            "b.js",
            &mut document,
        )
        .expect("b");
    let messages: Vec<String> = scripts
        .take_messages()
        .into_iter()
        .map(|m| m.text)
        .collect();
    assert_eq!(messages, ["y true"]);
}

#[test]
fn elements_can_be_made_in_other_namespaces() {
    assert_eq!(
        console(
            "<body>",
            "const svg = document.createElementNS('http://www.w3.org/2000/svg', 'linearGradient');
             const div = document.createElementNS('http://www.w3.org/1999/xhtml', 'div');
             console.log(svg.tagName, svg.localName, div.tagName, div instanceof HTMLElement);",
        ),
        ["linearGradient linearGradient DIV true"]
    );
}

#[test]
fn dom_parser_makes_a_document_of_its_own() {
    assert_eq!(
        console(
            "<p>Page</p>",
            "const parsed = new DOMParser().parseFromString(
                 '<!doctype html><title>Parsed</title><p id=x>x<script>console.log(\\'ran\\')</script><b>b</b>',
                 'text/html');
             console.log(parsed instanceof Document, parsed === document, parsed.title,
                 parsed.getElementById('x').id, parsed.querySelector('b').textContent);
             console.log([...parsed.documentElement.children].map((e) => e.tagName).join(),
                 parsed.querySelectorAll('script').length, document.querySelectorAll('b').length);
             const p = parsed.getElementById('x');
             document.body.append(document.adoptNode(p));
             console.log(document.getElementById('x') === p, parsed.querySelectorAll('p').length);
             const xml = new DOMParser().parseFromString('<a><b/></a>', 'application/xml');
             console.log(xml.documentElement.tagName.toLowerCase());
             try { new DOMParser().parseFromString('x', 'text/plain'); }
             catch (error) { console.log(error.name); }",
        ),
        [
            "true false Parsed x b",
            "HEAD,BODY 1 0",
            "true 0",
            "parsererror",
            "TypeError"
        ]
    );
}

#[test]
fn nodes_compare_their_places_in_the_document() {
    assert_eq!(
        console(
            "<div id=a><p id=b>x</p><p id=c>y</p></div>",
            "const [a, b, c] = ['a', 'b', 'c'].map((id) => document.getElementById(id));
             console.log(b.compareDocumentPosition(c), c.compareDocumentPosition(b));
             console.log(a.compareDocumentPosition(b), b.compareDocumentPosition(a));
             console.log(b.compareDocumentPosition(b), b.firstChild.compareDocumentPosition(c));
             const loose = document.createElement('i');
             const apart = b.compareDocumentPosition(loose);
             // Disconnected, in an order that stays the same.
             console.log(apart & 1, apart & 32, (apart & 6) === (6 - (loose.compareDocumentPosition(b) & 6)));
             console.log(Node.DOCUMENT_POSITION_FOLLOWING, b.DOCUMENT_POSITION_CONTAINS);
             console.log(Node.ELEMENT_NODE, Node.TEXT_NODE, document.DOCUMENT_NODE, b.nodeType === Node.ELEMENT_NODE);
             // jQuery sorts elements into document order with it.
             console.log([c, a, b].sort((x, y) => x.compareDocumentPosition(y) & 2 ? 1 : -1).map((e) => e.id).join());",
        ),
        [
            "4 2",
            "20 10",
            "0 4",
            "1 32 true",
            "4 8",
            "1 3 9 true",
            "a,b,c",
        ]
    );
}

#[test]
fn elements_list_their_attributes() {
    assert_eq!(
        console(
            "<p id=p class='a b' data-x=1>x</p>",
            "const p = document.getElementById('p');
             const list = p.attributes;
             console.log(list.length, list[0].name, list.item(1).value, list[3]);
             console.log([...list].map((attr) => attr.nodeName + '=' + attr.value).join(' '));
             // As highlight.js copies an element's tags.
             console.log([].map.call(list, (attr) => attr.name).join());
             console.log(list.getNamedItem('CLASS').value, list.getNamedItem('nope'), list['data-x'].value);
             const attr = list.getNamedItem('id');
             console.log(attr.ownerElement === p, attr.nodeType, attr instanceof Attr, list instanceof NamedNodeMap);
             attr.value = 'q';
             console.log(p.id);
             list.removeNamedItem('data-x');
             console.log(p.hasAttribute('data-x'), p.attributes.length);
             console.log(p.hasAttributes(), document.createElement('i').hasAttributes());
             try { list.removeNamedItem('nope') } catch (e) { console.log(e.name) }",
        ),
        [
            "3 id a b undefined",
            "id=p class=a b data-x=1",
            "id,class,data-x",
            "a b null 1",
            "true 2 true true",
            "q",
            "false 2",
            "true false",
            "NotFoundError",
        ]
    );
}

#[test]
fn the_scrolling_element_is_the_root_or_in_quirks_mode_the_body() {
    assert_eq!(
        console(
            "<!DOCTYPE html><p>x</p>",
            "console.log(document.scrollingElement === document.documentElement, document.scrollingElement.scrollTop);",
        ),
        ["true 0"]
    );
    assert_eq!(
        console(
            "<p>x</p>",
            "console.log(document.compatMode, document.scrollingElement === document.body);",
        ),
        ["BackCompat true"]
    );
}

#[test]
fn nodes_find_their_element_siblings() {
    assert_eq!(
        console(
            "<div id=d><a>1</a> text <!--c--><b>2</b></div>",
            "const d = document.getElementById('d');
             const [a, b] = d.children;
             console.log(a.nextElementSibling === b, b.previousElementSibling === a);
             console.log(a.previousElementSibling, b.nextElementSibling);
             // A text node has them too.
             console.log(a.nextSibling.nextElementSibling === b, a.nextSibling.previousElementSibling === a);
             console.log('nextElementSibling' in document);",
        ),
        ["true true", "null null", "true true", "false"]
    );
}

#[test]
fn tree_walkers_visit_nodes_in_order() {
    assert_eq!(
        console(
            "<div id=r><p>a<!--c--><b>b</b></p><i>i</i></div>",
            "const root = document.getElementById('r');
             const name = (node) => node === null ? 'null' : node.nodeName;
             // Elements and comments (1 + 128), as Lit walks its templates.
             const walker = document.createTreeWalker(root, 129);
             const seen = [];
             while (walker.nextNode()) seen.push(name(walker.currentNode));
             console.log(seen.join(' '));
             console.log(name(walker.previousNode()), name(walker.parentNode()), name(walker.parentNode()));
             // Every node, with a filter that skips <b> but not what is in it.
             const all = document.createTreeWalker(root, NodeFilter.SHOW_ALL,
                 (node) => node.nodeName === 'B' ? NodeFilter.FILTER_SKIP : NodeFilter.FILTER_ACCEPT);
             const order = [];
             for (let node = all.nextNode(); node; node = all.nextNode()) order.push(name(node));
             console.log(order.join(' '));
             // Text only, with an object as the filter.
             const text = document.createTreeWalker(root, NodeFilter.SHOW_TEXT,
                 { acceptNode: (node) => node.data === 'b' ? 2 : 1 });
             console.log(name(text.firstChild()), text.currentNode.data, name(text.nextSibling()), text.currentNode.data);
             const fromP = document.createTreeWalker(root.firstChild, NodeFilter.SHOW_ELEMENT);
             console.log(name(fromP.firstChild()), name(fromP.nextSibling()), name(fromP.lastChild()));
             walker.currentNode = root.lastChild;
             console.log(name(walker.previousSibling()), walker.root === root, walker.whatToShow);",
        ),
        [
            "P #comment B I",
            "B P DIV",
            "P #text #comment #text I #text",
            "#text a #text i",
            "B null null",
            "P true 129",
        ]
    );
}

#[test]
fn documents_make_comments() {
    assert_eq!(
        console(
            "<p id=p>x</p>",
            "const comment = document.createComment('note');
             document.getElementById('p').append(comment, document.createComment(''));
             console.log(comment.nodeType, comment.data, comment instanceof Comment);
             console.log(document.getElementById('p').innerHTML);",
        ),
        ["8 note true", "x<!--note--><!---->"]
    );
}

#[test]
fn console_messages_have_no_control_characters() {
    // A terminal would act on them: this one sets its window's title.
    let script = r#"console.log("logged\x1b]0;evil\x07 and\ttab\nnext\x9b");
        throw new Error("thrown\x1b[2J");"#;
    let console = console("", script);
    assert_eq!(console[0], "logged]0;evil and\ttab\nnext");
    assert!(console[1].starts_with("!Error: thrown[2J"), "{console:?}");
}
