//! Tests for `Document::parse`. Most compare `Document::dump()` with the
//! tree a browser would build, following the WHATWG parsing rules.

use termantula_dom::{Document, NodeData, NodeId};

/// Parses `html` and checks that the tree's links are consistent: every
/// child points back to its parent and no node appears twice.
fn parse(html: &str) -> Document {
    let document = Document::parse(html);
    let mut seen = std::collections::HashSet::new();
    let mut stack = vec![document.root()];
    while let Some(id) = stack.pop() {
        assert!(seen.insert(id), "node {id:?} appears twice in the tree");
        for &child in document.node(id).children() {
            assert_eq!(
                document.node(child).parent(),
                Some(id),
                "child {child:?} does not point back to its parent {id:?}"
            );
            stack.push(child);
        }
    }
    document
}

/// Checks that parsing `html` gives the tree in `expected`.
fn assert_tree(html: &str, expected: &str) {
    assert_eq!(parse(html).dump(), expected, "for HTML: {html}");
}

#[test]
fn simple_document() {
    assert_tree(
        "<!DOCTYPE html><html><head><title>Hi</title></head>\
         <body><p class=intro>Hello <b>world</b></p></body></html>",
        r#"#document
  <!DOCTYPE html>
  <html>
    <head>
      <title>
        "Hi"
    <body>
      <p class="intro">
        "Hello "
        <b>
          "world"
"#,
    );
}

#[test]
fn missing_html_head_and_body_are_added() {
    assert_tree(
        "<p>One",
        r#"#document
  <html>
    <head>
    <body>
      <p>
        "One"
"#,
    );
}

#[test]
fn unclosed_paragraphs_are_closed() {
    assert_tree(
        "<p>One<p>Two",
        r#"#document
  <html>
    <head>
    <body>
      <p>
        "One"
      <p>
        "Two"
"#,
    );
}

#[test]
fn misnested_tags_are_repaired() {
    // The "adoption agency algorithm" moves nodes around to fix this:
    // https://html.spec.whatwg.org/multipage/parsing.html#adoption-agency-algorithm
    assert_tree(
        "<p>1<b>2<i>3</b>4</i>5</p>",
        r#"#document
  <html>
    <head>
    <body>
      <p>
        "1"
        <b>
          "2"
          <i>
            "3"
        <i>
          "4"
        "5"
"#,
    );
}

#[test]
fn text_inside_a_table_is_moved_before_it() {
    // "Foster parenting":
    // https://html.spec.whatwg.org/multipage/parsing.html#foster-parent
    assert_tree(
        "<table>oops<tr><td>cell</td></tr></table>",
        r#"#document
  <html>
    <head>
    <body>
      "oops"
      <table>
        <tbody>
          <tr>
            <td>
              "cell"
"#,
    );
}

#[test]
fn foster_parented_text_merges_with_text_before_the_table() {
    assert_tree(
        "before<table>after</table>",
        r#"#document
  <html>
    <head>
    <body>
      "beforeafter"
      <table>
"#,
    );
}

#[test]
fn adjacent_text_is_merged_into_one_node() {
    let document = parse("<p>a&amp;b&lt;c</p>");
    let dump = document.dump();
    assert!(dump.contains(r#""a&b<c""#), "got:\n{dump}");
}

#[test]
fn template_contents_are_kept_out_of_the_tree() {
    let document = parse("<template><p>hidden</p></template>");
    // The <p> lives in a separate fragment, not as a child of <template>.
    let template = find_element(&document, "template").expect("template element");
    assert!(document.node(template).children().is_empty());
    assert!(document.dump().contains("#fragment"));
}

#[test]
fn attributes_can_be_looked_up() {
    let document = parse(r#"<a href="/about" title='About us'>About</a>"#);
    let link = find_element(&document, "a").expect("a element");
    let element = document.node(link).as_element().expect("is an element");

    assert_eq!(element.name(), "a");
    assert!(element.is_html());
    assert_eq!(element.attribute("href"), Some("/about"));
    assert_eq!(element.attribute("title"), Some("About us"));
    assert_eq!(element.attribute("missing"), None);
}

#[test]
fn duplicate_attributes_keep_the_first() {
    let document = parse(r#"<p id="one" id="two">"#);
    let p = find_element(&document, "p").expect("p element");
    let element = document.node(p).as_element().expect("is an element");
    assert_eq!(element.attribute("id"), Some("one"));
}

#[test]
fn second_body_tag_adds_missing_attributes() {
    // Exercises `add_attrs_if_missing`.
    let document = parse(r#"<body class="a"><p>x</p><body class="b" id="c">"#);
    let body = find_element(&document, "body").expect("body element");
    let element = document.node(body).as_element().expect("is an element");
    assert_eq!(element.attribute("class"), Some("a"));
    assert_eq!(element.attribute("id"), Some("c"));
}

#[test]
fn svg_elements_are_not_html() {
    let document = parse("<svg><title>Icon</title></svg>");
    let title = find_element(&document, "title").expect("title element");
    let element = document.node(title).as_element().expect("is an element");
    assert!(!element.is_html());
}

#[test]
fn noscript_content_is_parsed_as_html() {
    // We parse with scripting off, so this is a <p>, not a string of text.
    assert_tree(
        "<noscript><p>Please enable JavaScript</p></noscript>",
        r#"#document
  <html>
    <head>
      <noscript>
    <body>
      <p>
        "Please enable JavaScript"
"#,
    );
}

#[test]
fn comments_are_kept() {
    assert!(parse("<!-- hi --><p>x").dump().contains("<!-- hi -->"));
}

#[test]
fn broken_html_never_panics() {
    // A mix of things real pages get wrong. Each must parse without a panic
    // and give a consistent tree (checked inside `parse`).
    let inputs = [
        "",
        "<",
        "</",
        "<<<>>>",
        "</p></p></div>",
        "<table><tr><td><table><tr><td>deep</table>text</table>more",
        "<b><i><u><s>text</b></i></u></s>",
        "<a><a><a>nested links</a>",
        "<select><option>1<option>2<p>bad</select>",
        "<frameset><frame></frameset>after",
        "<math><annotation-xml encoding=\"text/html\"><p>x</p></annotation-xml></math>",
        "<template><template><td>x</template></template>",
        "<!DOCTYPE><html><html><body><body>",
        "<p>\u{0}null\u{0}</p>",
        "<table><caption><table>x</caption></table>",
        "<b><table><td><i>x</b>y</table>z",
        "<div><b><div><b><div><b>x</div></b></div></b></div>",
        "<ul><li>one<li>two<ul><li>nested</ul>",
        "<form><form><input></form>",
        "<script>if (a < b) { document.write('</p>') }</script>",
    ];
    for html in inputs {
        parse(html);
    }
}

/// The first element called `name`, in document order.
fn find_element(document: &Document, name: &str) -> Option<NodeId> {
    let mut stack = vec![document.root()];
    while let Some(id) = stack.pop() {
        let node = document.node(id);
        if let NodeData::Element(element) = node.data()
            && element.name() == name
        {
            return Some(id);
        }
        // Push children in reverse so they are visited in document order.
        stack.extend(node.children().iter().rev());
    }
    None
}

#[test]
fn node_indexes_are_below_len() {
    let document = parse("<p>a<b>b</b></p>");
    assert!(!document.is_empty());
    assert_eq!(document.root().index(), 0);
    let mut seen = vec![false; document.len()];
    let mut stack = vec![document.root()];
    while let Some(id) = stack.pop() {
        assert!(id.index() < document.len());
        assert!(!seen[id.index()], "each node has its own index");
        seen[id.index()] = true;
        stack.extend(document.node(id).children());
    }
}

#[test]
fn noscript_depends_on_whether_scripts_run() {
    let html = "<head><noscript><p>Hi</p></noscript></head><body><noscript><b>Yo</b></noscript>";
    // Without scripts, its content is HTML. In `<head>`, a `<p>` doesn't
    // belong, so it ends the head and goes in the body.
    assert_eq!(
        Document::parse_with_scripting(html, false).dump(),
        "#document\n  <html>\n    <head>\n      <noscript>\n    <body>\n      <p>\n        \"Hi\"\n      <noscript>\n        <b>\n          \"Yo\"\n"
    );
    // With scripts, it is text.
    assert_eq!(
        Document::parse_with_scripting(html, true).dump(),
        "#document\n  <html>\n    <head>\n      <noscript>\n        \"<p>Hi</p>\"\n    <body>\n      <noscript>\n        \"<b>Yo</b>\"\n"
    );
}

/// A `Parser` stops after each `<script>`, with only what comes before it
/// parsed, and goes on from whatever was changed while it waited.
#[test]
fn the_parser_stops_after_each_script() {
    use termantula_dom::Parser;

    let mut parser = Parser::new(
        "<p>one<script>a</script>two<p>three<script>b</script><p>four",
        true,
    );
    let mut seen = Vec::new();
    while let Some(script) = parser.next_script() {
        let document = parser.document();
        let html = document.node(document.root()).children()[0];
        seen.push((document.text_content(script), document.text_content(html)));
        // As a script might: add text after itself.
        if let Some(parent) = document.node(script).parent() {
            let text = document.create_text("!");
            document.insert_before(parent, text, None).expect("insert");
        }
    }
    assert_eq!(
        seen,
        [
            ("a".to_string(), "onea".to_string()),
            ("b".to_string(), "onea!twothreeb".to_string()),
        ]
    );
    let document = parser.finish();
    let html = document.node(document.root()).children()[0];
    assert_eq!(document.text_content(html), "onea!twothreeb!four");
}

#[test]
fn a_script_cut_off_by_the_end_is_not_given() {
    use termantula_dom::Parser;

    let mut parser = Parser::new("<script>a</script><script>b", true);
    assert!(parser.next_script().is_some());
    assert_eq!(parser.next_script(), None);
    assert_eq!(parser.next_script(), None);
}

/// What `document.write` does through the parser: written text is parsed
/// at once, where the parser waits; a script it ends waits until the
/// script writing has run, and what that script writes comes before the
/// rest of what was written.
#[test]
fn written_text_is_parsed_where_the_parser_waits() {
    use termantula_dom::Parser;

    let mut parser = Parser::new("<p>one<script>1</script><p>end", true);
    let first = parser.next_script().expect("the first script");
    assert_eq!(parser.document().text_content(first), "1");
    // As the first script might write:
    parser.write("<b id=b>bold");
    let html = |parser: &mut Parser| {
        let document = parser.document();
        let html = document.node(document.root()).children()[0];
        document.text_content(html)
    };
    assert_eq!(html(&mut parser), "one1bold", "parsed at once");
    parser.write("</b><script>2</script>after 2 ");
    parser.write("later ");
    assert_eq!(
        html(&mut parser),
        "one1bold2",
        "the rest waits for script 2"
    );

    let second = parser.next_script().expect("the written script");
    assert_eq!(parser.document().text_content(second), "2");
    // Script 2's writing comes before what was written after it.
    parser.write("from 2 ");
    assert_eq!(parser.next_script(), None);
    let document = parser.finish();
    let html = document.node(document.root()).children()[0];
    assert_eq!(
        document.text_content(html),
        "one1bold2from 2 after 2 later end"
    );
}

#[test]
fn pages_without_a_modern_doctype_are_in_quirks_mode() {
    assert!(parse("<p>old").is_quirks_mode());
    assert!(
        parse("<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 3.2 Final//EN\"><p>old").is_quirks_mode()
    );
    assert!(!parse("<!doctype html><p>new").is_quirks_mode());
    // "Limited quirks" is near enough to standards to count as such.
    assert!(
        !parse("<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\" \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd\"><p>")
            .is_quirks_mode()
    );
    // Parsing a fragment for `innerHTML` keeps the document's mode.
    let mut document = parse("<p id=p>old");
    let p = document.element_by_id("p").expect("there is a p");
    document.set_inner_html(p, "<b>new</b>");
    assert!(document.is_quirks_mode());
}
