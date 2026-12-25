//! Tests for painting: HTML is styled, laid out and painted, and the
//! display list (or the grid it draws) is checked.

use dom::Document;
use layout::layout_page;
use style::{StyleSource, Stylesheet, Viewport, compute_styles, style_sources};
use termantula_paint::{DisplayList, Grid, Item, MAX_ROWS, Span, paint};
use url::Url;

/// `html` painted `columns` wide, as if loaded from
/// <https://example.com/dir/page>, styled by the built-in stylesheet and its
/// `<style>` elements.
fn paint_at(html: &str, columns: usize) -> DisplayList {
    let document = Document::parse(html);
    let sheets: Vec<Stylesheet> = style_sources(&document)
        .into_iter()
        .filter_map(|source| match source {
            StyleSource::Inline { css, media } => Some(Stylesheet::parse_for_media(&css, &media)),
            StyleSource::Link { .. } => None,
        })
        .collect();
    let styles = compute_styles(&document, &sheets, &Viewport::default());
    let layout = layout_page(&document, &styles, columns as f32 * 8.0);
    let url = Url::parse("https://example.com/dir/page").expect("valid URL");
    paint(&layout, &document, &url)
}

/// The rows of `html` painted 40 columns wide.
fn lines(html: &str) -> Vec<String> {
    Grid::new(&paint_at(html, 40)).lines()
}

#[test]
fn blocks_and_margins_become_rows() {
    assert_eq!(
        lines("<p>One</p><p>Two</p><div>Three</div>"),
        ["One", "", "Two", "", "Three"]
    );
}

#[test]
fn the_page_is_as_many_rows_as_its_layout_is_high() {
    let list = paint_at("<div>a</div><div>b</div>", 40);
    assert_eq!(list.rows, 2);
    assert_eq!(list.columns, 40);
}

#[test]
fn padding_and_markers_are_snapped_to_columns() {
    // 20px of padding is 2.5 columns: text starts at column 3 (2.5 rounds
    // up). The list's 40px of padding is 5 columns, and its markers hang
    // just before the text.
    assert_eq!(
        lines("<div style='padding-left: 20px'>x</div><ul><li>One</ul>"),
        ["   x", "", "   * One"]
    );
}

#[test]
fn rules_cross_their_box() {
    assert_eq!(
        lines("<div style='margin-left: 80px; width: 80px'><hr style='margin: 0'></div>"),
        ["          ──────────"]
    );
}

#[test]
fn links_resolve_against_the_page_address() {
    let list = paint_at(
        r#"<a href="/one">a</a> <a href=" two ">b</a> <a href="http://[bad">c</a>"#,
        40,
    );
    let urls: Vec<&str> = list.links.iter().filter_map(|link| link.url()).collect();
    assert_eq!(
        urls,
        [
            "https://example.com/one",
            "https://example.com/dir/two",
            "http://[bad"
        ]
    );
}

#[test]
fn links_resolve_against_base_href() {
    let list = paint_at(
        r#"<base href="https://other.example/x/"><a href="y">y</a>"#,
        40,
    );
    assert_eq!(list.links[0].url(), Some("https://other.example/x/y"));
}

#[test]
fn a_link_has_one_span_per_row() {
    // "Go [1]a link that wraps": "Go [1]a link" fits in 12 columns.
    let list = paint_at(r#"<p>Go <a href="/x">a <b>link</b> that wraps</a></p>"#, 12);
    assert_eq!(
        list.links[0].spans,
        [
            Span {
                row: 0,
                start: 3,
                end: 12
            },
            Span {
                row: 1,
                start: 0,
                end: 10
            },
        ],
        "runs of one link in different styles join into one span"
    );
}

#[test]
fn anchors_give_the_row_of_their_element() {
    let list = paint_at(
        r#"<p>Top</p>
           <p id="para">Para <span id="inline">inline</span></p>
           <a name="old">old</a><div id="">no name</div>
           <div id="empty"></div><p>After the empty div</p>
           <p id="para">a second #para is ignored</p>
           <div id="last"></div>"#,
        40,
    );
    let row = |name: &str| list.anchors.get(name).copied();
    assert_eq!(row("para"), Some(2));
    assert_eq!(row("inline"), Some(2));
    assert_eq!(row("old"), Some(4));
    assert_eq!(row(""), None);
    // An empty block is placed where it is (it is 0 rows high).
    assert_eq!(row("empty"), Some(6));
    assert_eq!(row("last"), Some(list.rows - 1));
}

#[test]
fn hidden_elements_are_not_anchors() {
    let list = paint_at(r#"<p>x</p><div hidden><p id="secret">s</p></div>"#, 40);
    assert_eq!(list.anchors.get("secret"), None);
}

#[test]
fn text_items_keep_their_style_and_link() {
    let list = paint_at(r#"<p><b>bold</b> <a href="/">x</a></p>"#, 40);
    let texts: Vec<(usize, &str, bool, Option<usize>)> = list
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Text {
                column,
                text,
                style,
                link,
                ..
            } => Some((*column, text.as_str(), style.bold, *link)),
            Item::Fill { .. } | Item::Image { .. } => None,
        })
        .collect();
    assert_eq!(
        texts,
        [
            (0, "bold", true, None),
            (4, " ", false, None),
            (5, "[1]x", false, Some(0))
        ]
    );
}

#[test]
fn dump_lists_the_links_after_the_text() {
    let list = paint_at(r#"<p>See <a href="/a">this</a>.</p>"#, 40);
    assert_eq!(
        list.dump(),
        "See [1]this.\n\nReferences\n\n  1. https://example.com/a\n"
    );
}

#[test]
fn blank_rows_above_the_first_text_are_left_out() {
    // The paragraph's top margin collapses through <body> to the top of the
    // page, but the page starts at its text.
    let list = paint_at(
        r#"<body style="padding-top: 0"><p id="first">First</p>"#,
        40,
    );
    assert_eq!(Grid::new(&list).row_text(0), "First");
    assert_eq!(list.anchors.get("first"), Some(&0));
    assert_eq!(list.rows, 2, "the bottom margin is still there");
}

#[test]
fn markers_with_no_room_are_cut_off_at_the_left_edge() {
    // Browsers hang the marker outside the item, past the edge of the page.
    assert_eq!(
        lines("<ol style='padding-left: 24px' start=9><li>a<li>b</ol>"),
        ["9. a", "0. b"]
    );
}

/// The fills in a display list: area as (column, row, width, height), and
/// colour as `#rrggbb`.
fn fills(list: &DisplayList) -> Vec<((usize, usize, usize, usize), String)> {
    list.items
        .iter()
        .filter_map(|item| match item {
            Item::Fill { area, color } => Some((
                (area.column, area.row, area.width, area.height),
                format!("#{:02x}{:02x}{:02x}", color.red, color.green, color.blue),
            )),
            Item::Text { .. } | Item::Image { .. } => None,
        })
        .collect()
}

#[test]
fn block_backgrounds_fill_the_border_box() {
    // The padding is inside the background; the margin is not.
    let list = paint_at(
        "<p>Before</p>\
         <div style='background: #123456; padding: 16px 8px; margin: 0 24px'>Boxed</div>",
        40,
    );
    assert_eq!(fills(&list), [((3, 2, 34, 3), "#123456".to_string())]);
    let grid = Grid::new(&list);
    assert_eq!(grid.row_text(3), "    Boxed");
    let cell = &grid.row(3)[4];
    assert_eq!(cell.symbol, "B");
    assert!(cell.style.background.is_some(), "the text is on the fill");
}

#[test]
fn backgrounds_come_before_text_and_children_cover_parents() {
    let list = paint_at(
        "<style>div { background: #000011 } p { background: #000022; margin: 0 }</style>\
         <div><p>inner</p>outer</div>",
        20,
    );
    assert_eq!(
        fills(&list),
        [
            ((0, 0, 20, 2), "#000011".to_string()),
            ((0, 0, 20, 1), "#000022".to_string()),
        ]
    );
    let first_text = list
        .items
        .iter()
        .position(|item| matches!(item, Item::Text { .. }));
    assert_eq!(first_text, Some(2));
}

#[test]
fn the_page_background_is_left_to_the_terminal() {
    // The <body>'s background is the canvas's when <html> has none.
    let body = paint_at("<body style='background: #fafafa'><p>x</p>", 20);
    assert_eq!(fills(&body), []);
    assert_eq!(body.canvas.map(|color| color.red), Some(0xfa));
    // When <html> has one, that is the canvas's, and the body is a box.
    let both = paint_at(
        "<html style='background: grey'><body style='background: white; margin: 0'><div>x</div>",
        20,
    );
    assert_eq!(fills(&both), [((0, 0, 20, 1), "#ffffff".to_string())]);
    assert_eq!(both.canvas.map(|color| color.red), Some(0x80));
    // With no background anywhere, the page sets none.
    assert_eq!(paint_at("<p>x</p>", 20).canvas, None);
}

#[test]
fn transparent_and_inline_backgrounds_are_not_fills() {
    let list = paint_at(
        "<div style='background: transparent'>a <code style='background: #eee'>b</code></div>",
        20,
    );
    assert_eq!(fills(&list), [], "inline backgrounds go with the text");
}

#[test]
fn backgrounds_above_the_first_text_are_cut_with_the_rows() {
    // The section's padding is above the first text, and left out with it.
    let list = paint_at(
        "<section style='background: #333; padding-top: 32px'>x</section>",
        10,
    );
    assert_eq!(fills(&list), [((0, 0, 10, 1), "#333333".to_string())]);
}

#[test]
fn table_lines_join_at_corners_and_junctions() {
    let style = "<style>td { border: 1px solid }</style>";
    assert_eq!(
        lines(&format!(
            "{style}<table><tr><td>a<td>b<tr><td colspan=2>wide</table>"
        )),
        // "wide" needs 4 columns, so the first column grows to 2.
        ["┌──┬─┐", "│a │b│", "├──┴─┤", "│wide│", "└────┘"]
    );
    // A cell spanning rows: the line between the rows stops at it. (Its
    // content is in the middle, as cells' is by default.)
    assert_eq!(
        lines(&format!(
            "{style}<table><tr><td rowspan=2>a<td>b<tr><td>c</table>"
        )),
        ["┌─┬─┐", "│ │b│", "│a├─┤", "│ │c│", "└─┴─┘"]
    );
}

#[test]
fn table_lines_go_where_borders_are() {
    // Only under the header: the line crosses the gap between columns.
    assert_eq!(
        lines(
            "<style>th { border-bottom: 1px solid }</style>\
             <table><tr><th>a<th>b<tr><td>c<td>d</table>"
        ),
        ["a b", "───", "c d"]
    );
    // Only a frame.
    assert_eq!(
        lines("<table style='border: 1px solid'><tr><td>a<td>b</table>"),
        ["┌───┐", "│a b│", "└───┘"]
    );
}

#[test]
fn table_border_attribute_draws_lines() {
    assert_eq!(
        lines("<table border=1><tr><td>a<td>b</table><table border=0><tr><td>c</table>"),
        ["┌─┬─┐", "│a│b│", "└─┴─┘", "c"]
    );
}

#[test]
fn table_lines_take_the_border_colour() {
    let list = paint_at(
        "<table><tr><td style='border: 1px solid #ff0000; color: blue'>a</table>",
        40,
    );
    let corner = list.items.iter().find_map(|item| match item {
        Item::Text { text, style, .. } if text == "┌" => Some(style.color),
        _ => None,
    });
    assert_eq!(
        corner,
        Some(Some(layout::Rgba {
            red: 255,
            green: 0,
            blue: 0,
            alpha: 255
        }))
    );
}

#[test]
fn table_cells_and_rows_fill_their_background() {
    let list = paint_at(
        "<table><tr bgcolor=yellow><td>ab<td bgcolor=red>c</table>",
        40,
    );
    let fills: Vec<(termantula_paint::CellRect, (u8, u8, u8))> = list
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Fill { area, color } => Some((*area, (color.red, color.green, color.blue))),
            _ => None,
        })
        .collect();
    let area = |column, width| termantula_paint::CellRect {
        column,
        row: 0,
        width,
        height: 1,
    };
    // The row's, across the gap between cells, then the red cell's on it.
    assert_eq!(
        fills,
        [(area(0, 4), (255, 255, 0)), (area(3, 1), (255, 0, 0))]
    );
}

#[test]
fn positioned_boxes_are_drawn_over_the_normal_flow_where_it_has_no_letters() {
    // The box is laid out before `After`, but drawn after it, over it.
    let html = "<div style='position: relative'><p style='margin: 0'>Underneath</p>\
                <div style='position: absolute; top: 16px; left: 96px; background: #000'>\
                Over</div></div><p style='margin: 0'>After text</p>";
    assert_eq!(lines(html), ["Underneath", "After text  Over"]);
    let list = paint_at(html, 40);
    assert!(
        list.items
            .iter()
            .any(|item| matches!(item, Item::Fill { .. }))
    );
    // Over letters, its background and text are left out.
    let html = html.replace("left: 96px", "left: 32px");
    assert_eq!(lines(&html), ["Underneath", "After text"]);
    let list = paint_at(&html, 40);
    assert!(
        !list
            .items
            .iter()
            .any(|item| matches!(item, Item::Fill { .. }))
    );
}

#[test]
fn text_placed_off_the_page_is_not_drawn() {
    let html = "<p style='position: absolute; top: -9999px'>Up</p>\
                <p style='position: absolute; left: 9999px'>Right</p><p>Here</p>";
    assert_eq!(lines(html), ["Here"]);
}

#[test]
fn a_page_is_painted_with_at_most_max_rows() {
    // Far-off offsets would make millions of blank rows.
    for html in [
        "<p>Near</p><p style='position: absolute; top: 999999999px; \
         background: red'>Far</p>",
        "<p>Near</p><p style='margin-top: 999999999px'>Far</p>",
    ] {
        let list = paint_at(html, 80);
        assert_eq!(list.rows, MAX_ROWS);
        for item in &list.items {
            match item {
                Item::Text { row, .. } => assert!(*row < MAX_ROWS),
                Item::Fill { area, .. } | Item::Image { area, .. } => {
                    assert!(area.row + area.height <= MAX_ROWS)
                }
            }
        }
    }
}

#[test]
fn a_float_is_drawn_over_the_block_it_is_in() {
    // Its lines, and its background, over the block's background.
    let html = "<div style='background: #eeeeee'>\
                <table style='float: left; border: 1px solid; background: #ffffff'>\
                <tr><td>Cell</td></tr></table>Text beside it</div>";
    assert_eq!(lines(html), ["┌────┐Text beside it", "│Cell│", "└────┘"]);
    let list = paint_at(html, 40);
    let fills: Vec<u8> = list
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Fill { color, .. } => Some(color.red),
            Item::Text { .. } | Item::Image { .. } => None,
        })
        .collect();
    assert_eq!(fills, [0xee, 0xff]);
}

#[test]
fn positioned_text_is_not_drawn_over_other_text() {
    // Labels squeezed side by side: those that would land on letters
    // already drawn are left out, rather than mixed in. Spaces don't count.
    let html = "<div style='position: relative'>\
                <span style='position: absolute; left: 0'>First</span>\
                <span style='position: absolute; left: 16px'>Second</span>\
                <span style='position: absolute; left: 64px'>Third</span>\
                <p style='margin: 0'>Line of normal text</p></div>";
    assert_eq!(lines(html), ["Line of normal text"]);
    let html = "<div style='position: relative'>\
                <span style='position: absolute; left: 0'>First</span>\
                <span style='position: absolute; left: 16px'>Second</span>\
                <span style='position: absolute; left: 64px'>Third</span></div>";
    assert_eq!(lines(html), ["First   Third"]);
}
