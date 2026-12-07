//! Tests for matching selectors against elements, and for specificity.

use dom::{Document, NodeId};
use termantula_style::{Selector, Specificity};

/// Every element in the document, in document order.
fn elements(document: &Document) -> Vec<NodeId> {
    let mut found = Vec::new();
    let mut stack = vec![document.root()];
    while let Some(id) = stack.pop() {
        let node = document.node(id);
        if node.as_element().is_some() {
            found.push(id);
        }
        stack.extend(node.children().iter().rev());
    }
    found
}

/// The elements of `html` that `selector` matches, named by their `id`
/// attribute (or their tag name if they have none).
fn select(html: &str, selector: &str) -> Vec<String> {
    let document = Document::parse(html);
    let selectors =
        Selector::parse_list(selector).unwrap_or_else(|| panic!("{selector:?} should be valid"));
    elements(&document)
        .into_iter()
        .filter(|&id| selectors.iter().any(|s| s.matches(&document, id)))
        .filter_map(|id| {
            let element = document.node(id).as_element()?;
            Some(
                element
                    .attribute("id")
                    .unwrap_or(element.name())
                    .to_string(),
            )
        })
        .collect()
}

fn specificity(selector: &str) -> (u32, u32, u32) {
    let list = Selector::parse_list(selector).unwrap_or_else(|| panic!("{selector:?}"));
    let Specificity {
        ids,
        classes,
        types,
    } = list[0].specificity();
    (ids, classes, types)
}

const LIST: &str = r#"
<ul id=list>
  <li id=a class="item first">A</li>
  <!-- a comment -->
  <li id=b class=item>B</li>
  <li id=c class="item last">C <span id=s>!</span></li>
</ul>
<p id=p>after</p>
"#;

#[test]
fn matches_type_class_and_id() {
    assert_eq!(select(LIST, "li"), ["a", "b", "c"]);
    assert_eq!(select(LIST, "LI"), ["a", "b", "c"]);
    assert_eq!(select(LIST, ".item"), ["a", "b", "c"]);
    assert_eq!(select(LIST, ".item.last"), ["c"]);
    assert_eq!(
        select(LIST, ".ITEM"),
        Vec::<String>::new(),
        "classes are case-sensitive"
    );
    assert_eq!(select(LIST, "#b"), ["b"]);
    assert_eq!(select(LIST, "li#b.item"), ["b"]);
    assert_eq!(select(LIST, "p#b"), Vec::<String>::new());
    assert_eq!(
        select(LIST, "*"),
        ["html", "head", "body", "list", "a", "b", "c", "s", "p"]
    );
}

#[test]
fn matches_selector_lists() {
    assert_eq!(select(LIST, "#p, #a"), ["a", "p"]);
}

#[test]
fn matches_combinators() {
    assert_eq!(select(LIST, "ul span"), ["s"]);
    assert_eq!(select(LIST, "body span"), ["s"]);
    assert_eq!(select(LIST, "ul > span"), Vec::<String>::new());
    assert_eq!(select(LIST, "ul > li > span"), ["s"]);
    assert_eq!(select(LIST, "#a + li"), ["b"], "comments are skipped");
    assert_eq!(select(LIST, "#a ~ li"), ["b", "c"]);
    assert_eq!(select(LIST, "ul + p"), ["p"]);
    assert_eq!(select(LIST, "li + #a"), Vec::<String>::new());
    // Needs backtracking: the first `div` ancestor found is not the right one.
    let html = "<div class=x><div><p id=t></p></div></div>";
    assert_eq!(select(html, ".x > div p"), ["t"]);
    assert_eq!(select(html, "div.x > p"), Vec::<String>::new());
}

#[test]
fn matches_attributes() {
    let html = r#"
        <a id=1 href="https://example.com/page.html" lang="en-GB" rel="nofollow noopener"></a>
        <a id=2 href="/local" lang="en"></a>
        <a id=3 lang="english" data-x=""></a>
    "#;
    assert_eq!(select(html, "[href]"), ["1", "2"]);
    assert_eq!(select(html, "[HREF]"), ["1", "2"]);
    assert_eq!(select(html, "[href='/local']"), ["2"]);
    assert_eq!(select(html, "[rel~=noopener]"), ["1"]);
    assert_eq!(
        select(html, "[rel~='nofollow noopener']"),
        Vec::<String>::new()
    );
    assert_eq!(select(html, "[lang|=en]"), ["1", "2"]);
    assert_eq!(select(html, "[href^=https]"), ["1"]);
    assert_eq!(select(html, "[href$='.html']"), ["1"]);
    assert_eq!(select(html, "[href*=example]"), ["1"]);
    assert_eq!(select(html, "[href^='']"), Vec::<String>::new());
    assert_eq!(select(html, "[data-x='']"), ["3"]);
    assert_eq!(select(html, "[href*=EXAMPLE]"), Vec::<String>::new());
    assert_eq!(select(html, "[href*=EXAMPLE i]"), ["1"]);
}

#[test]
fn matches_structural_pseudo_classes() {
    assert_eq!(select(LIST, "li:first-child"), ["a"]);
    assert_eq!(select(LIST, "li:last-child"), ["c"]);
    // <html> is the only child of the document, so it counts too.
    assert_eq!(select(LIST, ":only-child"), ["html", "s"]);
    assert_eq!(select(LIST, "li:nth-child(2)"), ["b"]);
    assert_eq!(select(LIST, "li:nth-child(odd)"), ["a", "c"]);
    assert_eq!(select(LIST, "li:nth-child(even)"), ["b"]);
    assert_eq!(select(LIST, "li:nth-child(n+2)"), ["b", "c"]);
    assert_eq!(select(LIST, "li:nth-child(-n+2)"), ["a", "b"]);
    assert_eq!(select(LIST, "li:nth-last-child(1)"), ["c"]);
    assert_eq!(select(LIST, "li:nth-child(999999999n+1)"), ["a"]);
    assert_eq!(select(LIST, ":root"), ["html"]);
    assert_eq!(
        select("<p id=1></p><p id=2><!--x--></p><p id=3> </p>", "p:empty"),
        ["1", "2"]
    );

    let html = "<div><h2 id=h1></h2><p id=p1></p><h2 id=h2></h2><p id=p2></p><em id=e></em></div>";
    assert_eq!(select(html, "p:first-of-type"), ["p1"]);
    assert_eq!(select(html, "h2:last-of-type"), ["h2"]);
    assert_eq!(
        select(html, ":only-of-type"),
        ["html", "head", "body", "div", "e"]
    );
    assert_eq!(select(html, ":nth-of-type(2)"), ["h2", "p2"]);
    assert_eq!(select(html, ":nth-last-of-type(2)"), ["h1", "p1"]);
}

#[test]
fn matches_links_and_user_states() {
    let html = r#"<a id=1 href=x></a><a id=2></a><area id=3 href=y><link id=4 href=z>"#;
    assert_eq!(select(html, ":link"), ["1", "3"]);
    assert_eq!(select(html, ":any-link"), ["1", "3"]);
    assert_eq!(select(html, ":visited"), Vec::<String>::new());
    assert_eq!(select(html, "a:hover"), Vec::<String>::new());
}

#[test]
fn matches_form_states() {
    let html = r#"
        <input id=box type=checkbox checked>
        <input id=radio type=RADIO checked>
        <input id=text checked>
        <button id=off disabled></button>
        <select id=sel><option id=o1 selected></option>
          <optgroup id=g disabled><option id=o2></option></optgroup></select>
        <fieldset id=f disabled>
          <legend id=l><input id=in-legend></legend>
          <input id=in-fieldset>
        </fieldset>
        <p id=para></p>
    "#;
    assert_eq!(select(html, ":checked"), ["box", "radio", "o1"]);
    assert_eq!(
        select(html, ":disabled"),
        ["off", "g", "o2", "f", "in-fieldset"]
    );
    assert_eq!(
        select(html, ":enabled"),
        ["box", "radio", "text", "sel", "o1", "in-legend"]
    );
}

#[test]
fn matches_not_is_and_where() {
    assert_eq!(select(LIST, "li:not(.first)"), ["b", "c"]);
    assert_eq!(select(LIST, "li:not(.first, #c)"), ["b"]);
    assert_eq!(select(LIST, ":is(#a, #p)"), ["a", "p"]);
    assert_eq!(select(LIST, ":where(ul) > :is(.last)"), ["c"]);
    assert_eq!(select(LIST, ":is(ul) :is(span)"), ["s"]);
    // Invalid selectors inside :is() are dropped, not fatal.
    assert_eq!(select(LIST, ":is(#a, :unknown)"), ["a"]);
}

#[test]
fn pseudo_elements_do_not_match_the_element() {
    assert_eq!(select(LIST, "li::before"), Vec::<String>::new());
}

#[test]
fn computes_specificity() {
    assert_eq!(specificity("*"), (0, 0, 0));
    assert_eq!(specificity("li"), (0, 0, 1));
    assert_eq!(specificity("ul li"), (0, 0, 2));
    assert_eq!(specificity("ul li.item"), (0, 1, 2));
    assert_eq!(specificity("#a"), (1, 0, 0));
    assert_eq!(specificity("a[href]:hover"), (0, 2, 1));
    assert_eq!(specificity("p::before"), (0, 0, 2));
    assert_eq!(
        specificity(":not(#a, .b)"),
        (1, 0, 0),
        ":not() takes its most specific argument"
    );
    assert_eq!(specificity(":is(p, .x) span"), (0, 1, 1));
    assert_eq!(specificity(":where(#a .b) span"), (0, 0, 1));
}

#[test]
fn specificity_compares_ids_then_classes_then_types() {
    let s = |selector| Selector::parse_list(selector).unwrap()[0].specificity();
    assert!(s("#a") > s(".a.b.c.d.e.f.g.h.i.j.k"));
    assert!(s(".a") > s("html body div ul li a span"));
    assert!(s("ul li.item") > s("li.item"));
    assert_eq!(s("p.x").cmp(&s(".x p")), std::cmp::Ordering::Equal);
}
