//! Tests for building the box tree.

use dom::Document;
use style::{StyleSource, Stylesheet, Viewport, compute_styles, style_sources};
use termantula_layout::{BoxKind, build_box_tree};

/// The box tree of `html`, dumped, without the `<html>` and `<body>` boxes
/// and with two spaces less indent per level.
fn boxes(html: &str) -> String {
    let document = Document::parse(html);
    let sheets: Vec<Stylesheet> = style_sources(&document)
        .into_iter()
        .filter_map(|source| match source {
            StyleSource::Inline { css, media } => Some(Stylesheet::parse_for_media(&css, &media)),
            StyleSource::Link { .. } => None,
        })
        .collect();
    let styles = compute_styles(&document, &sheets, &Viewport::default());
    let dump = build_box_tree(&document, &styles).dump(&document);
    let mut lines = dump.lines();
    assert_eq!(lines.next(), Some("block <html>"));
    assert_eq!(lines.next(), Some("  block <body>"));
    lines
        .map(|line| format!("{}\n", line.strip_prefix("    ").unwrap_or(line)))
        .collect()
}

#[test]
fn blocks_inlines_and_text() {
    assert_eq!(
        boxes("<p>Hello <b>world</b></p><div>x</div>"),
        "block <p>\n\
         \x20 text \"Hello \"\n\
         \x20 inline <b>\n\
         \x20   text \"world\"\n\
         block <div>\n\
         \x20 text \"x\"\n"
    );
}

#[test]
fn inline_content_next_to_blocks_gets_an_anonymous_block() {
    assert_eq!(
        boxes("<div>before<p>para</p>after <i>it</i></div>"),
        "block <div>\n\
         \x20 anonymous block\n\
         \x20   text \"before\"\n\
         \x20 block <p>\n\
         \x20   text \"para\"\n\
         \x20 anonymous block\n\
         \x20   text \"after \"\n\
         \x20   inline <i>\n\
         \x20     text \"it\"\n"
    );
}

#[test]
fn spaces_between_blocks_make_no_boxes() {
    assert_eq!(
        boxes("<div>\n  <p>a</p>\n  <p>b</p>\n</div>"),
        "block <div>\n\
         \x20 block <p>\n\
         \x20   text \"a\"\n\
         \x20 block <p>\n\
         \x20   text \"b\"\n"
    );
    // In `pre`, spaces count.
    assert!(boxes("<pre> <div>a</div></pre>").contains("anonymous block"));
}

#[test]
fn display_none_and_contents() {
    assert_eq!(
        boxes(
            "<style>.gone { display: none } .see-through { display: contents }</style>\
             <p>a<span class=gone>b</span><span class=see-through>c<b>d</b></span></p>"
        ),
        "block <p>\n\
         \x20 text \"a\"\n\
         \x20 text \"c\"\n\
         \x20 inline <b>\n\
         \x20   text \"d\"\n"
    );
}

#[test]
fn inline_boxes_holding_blocks_become_blocks() {
    assert_eq!(
        boxes("<a href=/x><div>card</div></a>"),
        "block <a> link 1 \"/x\"\n\
         \x20 anonymous block\n\
         \x20   generated \"[1]\"\n\
         \x20 block <div>\n\
         \x20   text \"card\"\n"
    );
}

#[test]
fn list_items_get_markers() {
    assert_eq!(
        boxes("<ol start=3><li>a</li><li>b<ul><li>c</li></ul></li></ol>"),
        "block <ol>\n\
         \x20 block <li> marker \"3. \"\n\
         \x20   text \"a\"\n\
         \x20 block <li> marker \"4. \"\n\
         \x20   anonymous block\n\
         \x20     text \"b\"\n\
         \x20   block <ul>\n\
         \x20     block <li> marker \"o \"\n\
         \x20       text \"c\"\n"
    );
}

#[test]
fn list_style_types_change_the_markers() {
    let html = "<style>.n { list-style: none } .r { list-style: upper-roman inside }</style>\
                <ul class=n><li>a</ul><ol type=a><li>b<li value=5>c<li>d</ol>\
                <ol class=r start=3><li>e</ol><ul><li>f<ul><li>g<ul><li>h</ul></ul></ul>";
    let markers: Vec<String> = boxes(html)
        .lines()
        .filter_map(|line| {
            line.split_once("marker ")
                .map(|(_, marker)| marker.to_string())
        })
        .collect();
    assert_eq!(
        markers,
        [
            "\"a. \"",
            "\"e. \"",
            "\"f. \"",
            "\"III. \"",
            "\"* \"",
            "\"o \"",
            "\"+ \""
        ]
    );
}

#[test]
fn special_elements() {
    assert_eq!(
        boxes("<p>a<br>b<img alt=pic><img src=x.png></p><hr>"),
        "block <p>\n\
         \x20 text \"a\"\n\
         \x20 line break\n\
         \x20 text \"b\"\n\
         \x20 inline <img>\n\
         \x20   text \"pic\"\n\
         rule\n"
    );
}

#[test]
fn closed_details_show_only_their_summary() {
    assert_eq!(
        boxes("<details><summary>More</summary><p>hidden</p></details>"),
        "block <details>\n\
         \x20 block <summary>\n\
         \x20   text \"More\"\n"
    );
    assert!(boxes("<details open><summary>More</summary><p>shown</p></details>").contains("shown"));
}

#[test]
fn unsupported_elements_make_no_boxes() {
    assert_eq!(
        boxes("<p>a<svg><text>drawing</text></svg><iframe></iframe></p>"),
        "block <p>\n\
         \x20 text \"a\"\n"
    );
}

#[test]
fn form_controls_are_drawn_as_text() {
    assert_eq!(
        boxes(
            "<p><input value=hi size=4><input type=hidden value=x><input type=checkbox checked>\
             <button>Go</button><input disabled size=1><a href=/x>x</a></p>"
        ),
        "block <p>\n\
         \x20 inline <input> control\n\
         \x20   generated \"[\"\n\
         \x20   inline \n\
         \x20     generated \"hi\\u{a0}\\u{a0}\"\n\
         \x20   generated \"]\"\n\
         \x20 inline <input> control\n\
         \x20   generated \"[x]\"\n\
         \x20 inline <button> control\n\
         \x20   generated \"[\"\n\
         \x20   text \"Go\"\n\
         \x20   generated \"]\"\n\
         \x20 inline <input>\n\
         \x20   generated \"[\"\n\
         \x20   inline \n\
         \x20     generated \"\\u{a0}\"\n\
         \x20   generated \"]\"\n\
         \x20 inline <a> link 1 \"/x\"\n\
         \x20   generated \"[1]\"\n\
         \x20   text \"x\"\n"
    );
}

#[test]
fn anonymous_boxes_inherit_what_inherits() {
    let document = Document::parse("<div style='color: red; background: blue'>a<p>b</p></div>");
    let styles = compute_styles(&document, &[], &Viewport::default());
    let tree = build_box_tree(&document, &styles);
    let mut stack = vec![tree.root().expect("a root box")];
    let mut found = false;
    while let Some(id) = stack.pop() {
        let layout_box = tree.get(id);
        if layout_box.kind == BoxKind::AnonymousBlock {
            assert!(layout_box.style.color.is_some(), "color inherits");
            assert_eq!(
                layout_box.style.background_color.alpha, 0,
                "backgrounds do not"
            );
            found = true;
        }
        stack.extend(layout_box.children.iter().copied());
    }
    assert!(found);
}

#[test]
fn an_empty_document_still_has_html_and_body() {
    assert_eq!(boxes(""), "");
}

#[test]
fn very_deep_nesting_is_flattened() {
    let depth = 20_000;
    let html = format!(
        "{}deep <b>text</b>{}",
        "<div>".repeat(depth),
        "</div>".repeat(depth)
    );
    let document = Document::parse(&html);
    let styles = compute_styles(&document, &[], &Viewport::default());
    let tree = build_box_tree(&document, &styles);
    // Walk down: the tree stops getting deeper at the cap.
    let mut depth_reached = 0;
    let mut current = tree.root();
    while let Some(id) = current {
        depth_reached += 1;
        current = tree.get(id).children.first().copied();
    }
    assert!(depth_reached < 600, "{depth_reached}");
    let dump = tree.dump(&document);
    assert!(dump.contains("text \"deep \"") && dump.contains("text \"text\""));
}

#[test]
fn table_cells_know_their_spans() {
    // `colspan=0` means 1; `rowspan=0` means "to the end of the group".
    assert_eq!(
        boxes(
            "<table><colgroup><col></colgroup>\
             <tr><td colspan=2 rowspan=0>a<td colspan=0 rowspan=x>b</table>"
        ),
        "block <table>\n\
         \x20 block <tbody>\n\
         \x20   block <tr>\n\
         \x20     block <td> colspan 2 rowspan 0\n\
         \x20       text \"a\"\n\
         \x20     block <td>\n\
         \x20       text \"b\"\n"
    );
}

#[test]
fn table_parts_outside_a_table_get_an_anonymous_table() {
    assert_eq!(
        boxes(
            "<div><span style=display:table-cell>a</span> \
             <span style=display:table-cell>b</span> after</div>"
        ),
        "block <div>\n\
         \x20 anonymous table\n\
         \x20   block <span>\n\
         \x20     text \"a\"\n\
         \x20   block <span>\n\
         \x20     text \"b\"\n\
         \x20 anonymous block\n\
         \x20   text \" after\"\n"
    );
}
