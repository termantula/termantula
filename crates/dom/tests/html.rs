//! Tests for HTML in and out of a document: `Document::parse_fragment`
//! (what `innerHTML` sets) and `Document::inner_html` / `outer_html`.
//! The expected HTML is what browsers give.

use termantula_dom::{Document, NodeId};

/// Element `id` in `document`.
fn by_id(document: &Document, id: &str) -> NodeId {
    document
        .element_by_id(id)
        .unwrap_or_else(|| panic!("no #{id}"))
}

#[test]
fn inner_and_outer_html_write_the_tree_back_out() {
    let document = Document::parse(
        "<div id=a><p class='x'>a &amp; b<br>c</p><!--note--><img src=i.png alt=\"\"></div>",
    );
    let a = by_id(&document, "a");
    assert_eq!(
        document.inner_html(a),
        "<p class=\"x\">a &amp; b<br>c</p><!--note--><img src=\"i.png\" alt=\"\">"
    );
    assert_eq!(
        document.outer_html(a),
        "<div id=\"a\"><p class=\"x\">a &amp; b<br>c</p><!--note--><img src=\"i.png\" alt=\"\"></div>"
    );
}

#[test]
fn text_and_attributes_are_escaped_except_in_scripts_and_styles() {
    let document = Document::parse(
        "<div id=a title='say \"hi\" & <b>'>1 &lt; 2&nbsp;&gt; 0\
         <script>if (1 < 2 && x) {}</script><style>a > b {}</style></div>",
    );
    assert_eq!(
        document.inner_html(by_id(&document, "a")),
        "1 &lt; 2&nbsp;&gt; 0<script>if (1 < 2 && x) {}</script><style>a > b {}</style>"
    );
    assert_eq!(
        document.outer_html(by_id(&document, "a")).split('>').next(),
        Some("<div id=\"a\" title=\"say &quot;hi&quot; &amp; &lt;b&gt;\"")
    );
}

#[test]
fn a_template_writes_out_its_contents() {
    let document = Document::parse("<template id=t><p>inside</p></template>");
    let template = by_id(&document, "t");
    assert_eq!(document.inner_html(template), "<p>inside</p>");
    assert_eq!(
        document.outer_html(template),
        "<template id=\"t\"><p>inside</p></template>"
    );
}

#[test]
fn a_fragment_is_parsed_outside_the_tree_and_repaired() {
    let mut document = Document::parse("<div id=a>old</div>");
    let before = document.outer_html(document.root());
    let a = by_id(&document, "a");

    let fragment = document.parse_fragment(a, "<p>one<p>two <b>bold</i>");
    assert_eq!(
        document.inner_html(fragment),
        "<p>one</p><p>two <b>bold</b></p>"
    );
    assert_eq!(document.node(fragment).parent(), None);
    // The document itself is as it was: no second <html> left behind.
    assert_eq!(document.outer_html(document.root()), before);
}

#[test]
fn a_fragment_is_parsed_as_it_would_be_inside_its_context() {
    let mut document =
        Document::parse("<textarea id=t></textarea><table id=table></table><div id=d>");
    let in_textarea = document.parse_fragment(by_id(&document, "t"), "<b>not bold</b>");
    assert_eq!(
        document.inner_html(in_textarea),
        "&lt;b&gt;not bold&lt;/b&gt;"
    );
    // A row in a table gets the <tbody> the parser adds; in a div, the
    // table tags are dropped.
    let table = by_id(&document, "table");
    let in_table = document.parse_fragment(table, "<tr><td>x</td></tr>");
    assert_eq!(
        document.inner_html(in_table),
        "<tbody><tr><td>x</td></tr></tbody>"
    );
    let in_div = document.parse_fragment(by_id(&document, "d"), "<tr><td>x</td></tr>");
    assert_eq!(document.inner_html(in_div), "x");
}

#[test]
fn setting_inner_html_replaces_the_contents() {
    let mut document =
        Document::parse("<ul id=list><li>old</li></ul><template id=t><b>old</b></template>");
    let list = by_id(&document, "list");
    let old = document.node(list).children()[0];
    document.set_inner_html(list, "<li>one<li>two");
    assert_eq!(document.inner_html(list), "<li>one</li><li>two</li>");
    assert_eq!(document.node(old).parent(), None);

    let template = by_id(&document, "t");
    document.set_inner_html(template, "<i>new</i>");
    assert_eq!(document.inner_html(template), "<i>new</i>");
    assert!(document.node(template).children().is_empty());
}

#[test]
fn scripts_in_a_fragment_never_run() {
    let mut document = Document::parse("<div id=a></div><script id=page></script>");
    assert!(!document.is_script_started(by_id(&document, "page")));
    let fragment = document.parse_fragment(by_id(&document, "a"), "<script>alert(1)</script>");
    let script = document.node(fragment).children()[0];
    assert!(document.is_script_started(script));
}

#[test]
fn deep_trees_are_written_without_running_out_of_stack() {
    let mut document = Document::default();
    // Built from the inside out, so each insertion is quick: the new div
    // has no ancestors to check.
    let mut inner = document.create_element("div");
    for _ in 1..100_000 {
        let div = document.create_element("div");
        document
            .insert_before(div, inner, None)
            .expect("a div can go in a div");
        inner = div;
    }
    let root = document.root();
    document
        .insert_before(root, inner, None)
        .expect("a div can go in the document");
    let html = document.inner_html(document.root());
    assert_eq!(html.len(), 100_000 * "<div></div>".len());
}
