//! Tests for normal flow layout: block widths and positions, margin
//! collapsing, lines of text, alignment and list markers.

use dom::{Document, NodeId};
use style::{StyleSource, Stylesheet, Viewport, compute_styles, style_sources};
use termantula_layout::{BoxId, PageLayout, Rect, layout_page};

/// `html` laid out 640 pixels (80 columns) wide.
fn lay_out(html: &str) -> (Document, PageLayout) {
    lay_out_at(html, 640.0)
}

fn lay_out_at(html: &str, width: f32) -> (Document, PageLayout) {
    let document = Document::parse(html);
    let sheets: Vec<Stylesheet> = style_sources(&document)
        .into_iter()
        .filter_map(|source| match source {
            StyleSource::Inline { css, media } => Some(Stylesheet::parse_for_media(&css, &media)),
            StyleSource::Link { .. } => None,
        })
        .collect();
    let styles = compute_styles(&document, &sheets, &Viewport::default());
    let layout = layout_page(&document, &styles, width);
    (document, layout)
}

/// The box made for the element with this `id` attribute.
fn box_of(document: &Document, layout: &PageLayout, id: &str) -> BoxId {
    let node = find(document, id);
    let mut stack: Vec<BoxId> = layout.tree.root().into_iter().collect();
    while let Some(box_id) = stack.pop() {
        if layout.tree.get(box_id).node == Some(node) {
            return box_id;
        }
        stack.extend(layout.tree.get(box_id).children.iter().copied());
    }
    panic!("no box for #{id}")
}

fn find(document: &Document, wanted: &str) -> NodeId {
    let mut stack = vec![document.root()];
    while let Some(id) = stack.pop() {
        let node = document.node(id);
        if node
            .as_element()
            .is_some_and(|element| element.attribute("id") == Some(wanted))
        {
            return id;
        }
        stack.extend(node.children().iter().rev());
    }
    panic!("no element #{wanted}");
}

/// The rectangle of the element with this `id`, as (x, y, width, height).
fn rect(html: &str, id: &str) -> (f32, f32, f32, f32) {
    let (document, layout) = lay_out(html);
    let Rect {
        x,
        y,
        width,
        height,
    } = layout
        .rect(box_of(&document, &layout, id))
        .unwrap_or_else(|| panic!("#{id} was not placed"));
    (x, y, width, height)
}

/// The page's lines, as text from the left edge, with their y positions.
fn lines(html: &str) -> Vec<(f32, String)> {
    lines_at(html, 640.0)
}

fn lines_at(html: &str, width: f32) -> Vec<(f32, String)> {
    let (_, layout) = lay_out_at(html, width);
    layout
        .lines
        .iter()
        .map(|line| {
            let mut text = String::new();
            for run in &line.runs {
                let column = (run.x / 8.0) as usize;
                while text.chars().count() < column {
                    text.push(' ');
                }
                text.push_str(&run.text);
            }
            (line.rect.y, text.trim_end().to_string())
        })
        .collect()
}

#[test]
fn blocks_fill_the_width_and_stack() {
    let html = "<div id=a>one</div><div id=b>two<br>lines</div>";
    assert_eq!(rect(html, "a"), (0.0, 0.0, 640.0, 16.0));
    assert_eq!(rect(html, "b"), (0.0, 16.0, 640.0, 32.0));
}

#[test]
fn margins_and_padding_take_room() {
    let html = "<div id=a style='margin: 16px 80px; padding: 16px 8px'>text</div>";
    assert_eq!(rect(html, "a"), (80.0, 16.0, 480.0, 48.0));
    assert_eq!(lines(html), [(32.0, format!("{}text", " ".repeat(11)))]);
}

#[test]
fn widths_and_auto_margins() {
    assert_eq!(
        rect(
            "<div id=a style='width: 320px; margin: 0 auto'>x</div>",
            "a"
        ),
        (160.0, 0.0, 320.0, 16.0),
        "auto margins centre the box"
    );
    assert_eq!(
        rect(
            "<div id=a style='width: 50%; margin-left: auto'>x</div>",
            "a"
        ),
        (320.0, 0.0, 320.0, 16.0)
    );
    assert_eq!(
        rect(
            "<div id=a style='width: 100px; margin-left: 10px; margin-right: 10px'>x</div>",
            "a"
        ),
        (10.0, 0.0, 100.0, 16.0),
        "over-constrained: the right margin gives way"
    );
    assert_eq!(
        rect(
            "<div id=a style='max-width: 400px; margin: 0 auto'>x</div>",
            "a"
        ),
        (120.0, 0.0, 400.0, 16.0),
        "max-width limits an auto width"
    );
    assert_eq!(
        rect(
            "<div id=a style='width: 100px; min-width: 200px'>x</div>",
            "a"
        ),
        (0.0, 0.0, 200.0, 16.0),
        "min-width raises a set width"
    );
    assert_eq!(
        rect("<div id=a style='width: 10%; min-width: 50%'>x</div>", "a"),
        (0.0, 0.0, 320.0, 16.0)
    );
    assert_eq!(
        rect("<div id=a style='min-width: 800px'>x</div>", "a"),
        (0.0, 0.0, 800.0, 16.0),
        "min-width can make a box wider than its container"
    );
    assert_eq!(
        rect(
            "<div id=a style='min-width: 200px; margin: 0 auto'>x</div>",
            "a"
        ),
        (0.0, 0.0, 640.0, 16.0),
        "an auto width that is already wide enough stays"
    );
    assert_eq!(
        rect(
            "<div id=a style='max-width: 100px; min-width: 200px; margin: 0 auto'>x</div>",
            "a"
        ),
        (220.0, 0.0, 200.0, 16.0),
        "min-width wins over max-width"
    );
    assert_eq!(
        rect("<div id=a style='width: 50%; padding: 0 10%'>x</div>", "a"),
        (0.0, 0.0, 448.0, 16.0),
        "percentages are of the container's width; width is the content box"
    );
}

#[test]
fn border_box_widths_include_the_padding() {
    assert_eq!(
        rect(
            "<div id=a style='box-sizing: border-box; width: 50%; padding: 0 10%'>x</div>",
            "a"
        ),
        (0.0, 0.0, 320.0, 16.0)
    );
    assert_eq!(
        rect(
            "<div id=a style='box-sizing: border-box; width: 100px; padding: 0 80px'>x</div>",
            "a"
        ),
        (0.0, 0.0, 160.0, 16.0),
        "the content can't be narrower than nothing"
    );
    assert_eq!(
        rect(
            "<div id=a style='box-sizing: border-box; max-width: 400px; padding: 0 40px; margin: 0 auto'>x</div>",
            "a"
        ),
        (120.0, 0.0, 400.0, 16.0),
        "max-width measures the border box too"
    );
    assert_eq!(
        rect(
            "<div id=a style='box-sizing: border-box; min-width: 800px; padding: 0 100px'>x</div>",
            "a"
        ),
        (0.0, 0.0, 800.0, 16.0),
        "and so does min-width"
    );
    assert_eq!(
        rect(
            "<div id=a style='box-sizing: border-box; padding: 0 40px'>x</div>",
            "a"
        ),
        (0.0, 0.0, 640.0, 16.0),
        "an auto width fills the container either way"
    );
}

#[test]
fn sibling_margins_collapse() {
    let html = "<p id=a>a</p><p id=b style='margin-top: 32px'>b</p><div id=c style='margin-top: -32px'>c</div>";
    assert_eq!(rect(html, "a").1, 16.0, "the first p's top margin");
    assert_eq!(rect(html, "b").1, 64.0, "max(16, 32) between them, not 48");
    assert_eq!(rect(html, "c").1, 80.0 - 16.0, "16 and -32 make -16");
}

#[test]
fn parent_and_child_margins_collapse_unless_padding_separates_them() {
    let html = "<div id=outer style='margin-top: 32px'><p id=inner>x</p></div>";
    assert_eq!(
        rect(html, "outer").1,
        32.0,
        "the child's 16px margin joins the parent's 32px"
    );
    assert_eq!(rect(html, "inner").1, 32.0);

    let html = "<div id=outer style='margin-top: 32px; padding-top: 16px'><p id=inner>x</p></div>";
    assert_eq!(rect(html, "outer").1, 32.0);
    assert_eq!(rect(html, "inner").1, 32.0 + 16.0 + 16.0);
}

#[test]
fn empty_blocks_let_margins_through() {
    let html = "<p id=a>a</p><div style='margin: 32px 0'></div><p id=b>b</p>";
    assert_eq!(
        rect(html, "b").1,
        16.0 + 16.0 + 32.0,
        "16, 32, 32 and 16 make 32"
    );
}

#[test]
fn margins_pass_through_an_empty_last_child() {
    // GitHub's headings: `<div><h2>…</h2><a class=anchor>`, the link
    // floated, in an empty box after the heading. The heading's margin
    // still comes before the paragraph after the div.
    let html = "<div><h2 style='margin: 0 0 32px'>Title</h2>\
                <a href=#t style='float: left'></a></div><p id=next style='margin: 0'>Text</p>";
    assert_eq!(rect(html, "next").1, 16.0 + 32.0);
}

#[test]
fn text_wraps_at_the_content_width() {
    assert_eq!(
        lines("<div style='width: 120px'>one two three four</div>"),
        [
            (0.0, "one two three".to_string()),
            (16.0, "four".to_string())
        ]
    );
    // Never narrower than 10 columns, so the text stays readable.
    assert_eq!(
        lines("<div style='width: 8px'>abc defghi jklm</div>"),
        [(0.0, "abc defghi".to_string()), (16.0, "jklm".to_string())]
    );
}

#[test]
fn spaces_collapse_across_inline_boxes() {
    assert_eq!(
        lines("<p>  a  <b> bold </b> <i> c</i>  </p>"),
        [(16.0, "a bold c".to_string())]
    );
}

#[test]
fn an_inline_box_keeps_its_side_space_apart_from_its_neighbours() {
    // Half a cell (4px) or more of margin, border and padding on a side
    // makes a space, as Read the Docs' line numbers need.
    assert_eq!(
        lines(
            "<pre><span style='padding: 0 5px'>1</span>version: 2\n\
             <span style='padding: 0 5px'>2</span>build:</pre>"
        ),
        [
            (16.0, "1 version: 2".to_string()),
            (32.0, "2 build:".to_string())
        ]
    );
    assert_eq!(
        lines(
            "<p>a<b style='margin-right: 1em'>b</b>c<i style='border-left: 4px solid'>d</i>\
             e<u style='padding-left: 3px'>f</u></p>"
        ),
        [(16.0, "ab c def".to_string())]
    );
    // It merges with a space already there, so words stay one cell apart.
    assert_eq!(
        lines("<p>use <code style='padding: 0 0.4em'>x</code> here</p>"),
        [(16.0, "use x here".to_string())]
    );
    // A background sets the box apart instead, as inline code's does.
    assert_eq!(
        lines("<p>get <code style='background: #eee; padding: 0 6px'>rustup</code>, then</p>"),
        [(16.0, "get rustup, then".to_string())]
    );
    // The line does not break there: the space glues the box to its
    // neighbour.
    assert_eq!(
        lines_at(
            "<p>abcdef <i>ghi</i><b style='margin-left: 8px'>j</b></p>",
            80.0
        ),
        [(16.0, "abcdef".to_string()), (32.0, "ghi j".to_string())]
    );
}

#[test]
fn a_collapsed_space_stays_before_preformatted_text() {
    // As rustdoc styles inline code: `white-space: pre-wrap`.
    assert_eq!(
        lines(
            "<p>Serde's <code style='white-space: pre-wrap'>Serialize</code> and \
             <span style='white-space: pre'>  two</span></p>"
        ),
        [(16.0, "Serde's Serialize and   two".to_string())]
    );
    // A collapsed space before a kept line break would end the line: it goes.
    assert_eq!(
        lines("<p>a <span style='white-space: pre-line'>\nb</span></p>"),
        [(16.0, "a".to_string()), (32.0, "b".to_string())]
    );
}

#[test]
fn preformatted_text() {
    assert_eq!(
        lines("<pre>a\tb\n  c  \n\n</pre>"),
        [
            (16.0, "a       b".to_string()),
            (32.0, "  c".to_string()),
            (48.0, String::new()),
        ]
    );
}

#[test]
fn line_breaks() {
    assert_eq!(
        lines("<div>a<br><br>b<br></div>"),
        [
            (0.0, "a".to_string()),
            (16.0, String::new()),
            (32.0, "b".to_string())
        ]
    );
}

#[test]
fn text_align() {
    assert_eq!(
        lines("<div style='text-align: center; width: 80px'>abcd</div>"),
        [(0.0, "   abcd".to_string())],
        "10 columns, 4 used: 3 on the left"
    );
    assert_eq!(
        lines("<div style='text-align: right; width: 80px'>abcd</div>"),
        [(0.0, "      abcd".to_string())]
    );
    assert_eq!(
        lines("<center>ab</center>")[0].1.len(),
        39 + 2,
        "the built-in stylesheet centres <center>"
    );
}

#[test]
fn styles_change_in_the_right_place_after_a_non_breaking_space() {
    let (_, layout) = lay_out("<p>1&nbsp;cm <b>bold</b> after</p>");
    let runs: Vec<(f32, &str)> = layout.lines[0]
        .runs
        .iter()
        .map(|run| (run.x, run.text.as_str()))
        .collect();
    assert_eq!(runs, [(0.0, "1 cm "), (40.0, "bold"), (72.0, " after")]);
}

#[test]
fn justified_lines_fill_the_width() {
    // 12 columns. The first line is 11 wide with 3 gaps, so the one spare
    // column goes to the first gap. The last line is not justified.
    let justify = |body: &str| {
        lines(&format!(
            "<div style='text-align: justify; width: 96px'>{body}</div>"
        ))
    };
    assert_eq!(
        justify("aa bb cc dd eeeee"),
        [
            (0.0, "aa  bb cc dd".to_string()),
            (16.0, "eeeee".to_string())
        ]
    );
    assert_eq!(
        justify("aa bb cc ddd eeeee"),
        [
            (0.0, "aa bb cc ddd".to_string()),
            (16.0, "eeeee".to_string())
        ],
        "a full line stays as it is"
    );
    assert_eq!(
        justify("aaaaaaa bb cc"),
        [(0.0, "aaaaaaa   bb".to_string()), (16.0, "cc".to_string())],
        "one gap takes all the room"
    );
    assert_eq!(
        justify("aa bb<br>cc"),
        [(0.0, "aa bb".to_string()), (16.0, "cc".to_string())],
        "a line before a forced break is not justified"
    );
    assert_eq!(
        justify("aaaaaaaaaaaaaaa"),
        [(0.0, "aaaaaaaaaaaa".to_string()), (16.0, "aaa".to_string())],
        "a line with no gaps stays at the start"
    );
    assert_eq!(
        justify("aa&nbsp;bb cc dd eeeee"),
        [
            (0.0, "aa bb  cc dd".to_string()),
            (16.0, "eeeee".to_string())
        ],
        "a non-breaking space is part of its word"
    );
}

#[test]
fn justified_preformatted_text_keeps_its_indentation() {
    assert_eq!(
        lines(
            "<div style='text-align: justify; width: 96px; white-space: pre-wrap'>  aa bb cc dd</div>"
        ),
        [(0.0, "  aa  bb  cc".to_string()), (16.0, "dd".to_string())]
    );
}

#[test]
fn justified_gaps_keep_the_style_of_their_text() {
    let (document, layout) = lay_out(
        "<div style='text-align: justify; width: 96px'><a href=/x>aa bb</a> <b id=b>cc</b> dd eeeee</div>",
    );
    let first: Vec<(f32, &str)> = layout.lines[0]
        .runs
        .iter()
        .map(|run| (run.x, run.text.as_str()))
        .collect();
    // "[1]aa bb cc" is 11 columns with 2 gaps. The link's gap widens
    // inside the link's run, so its underline carries on across it.
    assert_eq!(first, [(0.0, "[1]aa  bb"), (72.0, " "), (80.0, "cc")]);
    // Inline boxes after a widened gap move along with their text.
    let b = layout
        .rect(box_of(&document, &layout, "b"))
        .expect("#b is placed");
    assert_eq!(b.x, 80.0);
}

#[test]
fn list_markers_hang_before_the_first_line() {
    assert_eq!(
        lines("<ul><li>one</li><li><p>para</p></li><li></li></ul><ol start=9><li>nine<li>ten</ol>"),
        [
            (16.0, "   * one".to_string()),
            (48.0, "   * para".to_string()),
            (80.0, "   *".to_string()),
            (112.0, "  9. nine".to_string()),
            (128.0, " 10. ten".to_string()),
        ]
    );
    // A nested list's first item shares a line with its parent's marker.
    assert_eq!(
        lines("<ul><li><ul><li>inner</li></ul></li></ul>"),
        [(16.0, "   *    o inner".to_string())]
    );
}

#[test]
fn links_holding_blocks_cover_their_text() {
    let (_, layout) = lay_out("<a href=/story><h3>Headline</h3><p>Summary <b>text</b></p></a>");
    let links: Vec<Vec<(&str, Option<usize>)>> = layout
        .lines
        .iter()
        .map(|line| {
            line.runs
                .iter()
                .map(|run| (run.text.as_str(), run.link))
                .collect()
        })
        .collect();
    assert_eq!(
        links,
        [
            vec![("[1]Headline", Some(0))],
            vec![("Summary ", Some(0)), ("text", Some(0))],
        ]
    );
}

#[test]
fn markers_with_no_room_start_left_of_the_page() {
    let (_, layout) = lay_out("<p style='display: list-item'>x</p>");
    let runs: Vec<(f32, &str)> = layout.lines[0]
        .runs
        .iter()
        .map(|run| (run.x, run.text.as_str()))
        .collect();
    assert_eq!(runs, [(-16.0, "* "), (0.0, "x")]);
}

#[test]
fn runs_keep_styles_and_links() {
    let (_, layout) = lay_out("<p>a <a href=/x><b>bold</b> link</a></p>");
    let runs: Vec<(f32, &str, bool, Option<usize>)> = layout.lines[0]
        .runs
        .iter()
        .map(|run| (run.x, run.text.as_str(), run.style.bold, run.link))
        .collect();
    assert_eq!(
        runs,
        [
            (0.0, "a ", false, None),
            (16.0, "[1]", false, Some(0)),
            (40.0, "bold", true, Some(0)),
            (72.0, " link", false, Some(0)),
        ]
    );
}

#[test]
fn inline_boxes_know_where_they_start() {
    let html = "<p>first line text that wraps <span id=s>here</span></p>";
    let (document, layout) = lay_out_at(html, 160.0);
    let span = layout
        .rect(box_of(&document, &layout, "s"))
        .expect("placed");
    // "first line text that" fills the first line's 20 columns, and
    // "wraps here" is on the second.
    assert_eq!(
        (span.x, span.y),
        (48.0, 32.0),
        "column 6 of the second line"
    );
}

#[test]
fn rules_take_a_line() {
    let html = "<p>a</p><hr id=r><p>b</p>";
    assert_eq!(rect(html, "r"), (0.0, 48.0, 640.0, 16.0));
}

#[test]
fn page_height_includes_the_last_margin() {
    let (_, layout) = lay_out("<p>a</p>");
    assert_eq!(layout.height, 48.0);
    let (_, layout) = lay_out("");
    assert_eq!(layout.height, 0.0);
}

#[test]
fn wide_characters_take_two_columns() {
    let (_, layout) = lay_out("<p>日本 <b>語</b></p>");
    let bold = &layout.lines[0].runs[1];
    assert_eq!((bold.x, bold.text.as_str()), (40.0, "語"));
}

/// The lines of `html`, laid out `width` pixels wide, as text.
fn text_at(html: &str, width: f32) -> Vec<String> {
    lines_at(html, width)
        .into_iter()
        .map(|(_, text)| text)
        .collect()
}

#[test]
fn table_columns_are_as_wide_as_their_content() {
    let html = "<table><tr><td>Spider<td>8<td>legs\
                <tr><td>Cat<td>4<td>legs, and whiskers</table>";
    // (Each cell's text is a line of its own.)
    assert_eq!(
        text_at(html, 640.0),
        [
            "Spider",
            "       8",
            "         legs",
            "Cat",
            "       4",
            "         legs, and whiskers",
        ]
    );
    // The table is as wide as its columns and the gaps between them.
    assert_eq!(
        rect(&format!("<table id=t>{}", &html[7..]), "t"),
        (0.0, 0.0, 27.0 * 8.0, 32.0)
    );
}

#[test]
fn table_columns_share_the_width_when_text_must_wrap() {
    // 20 columns: "Name" needs 4, and the long cell gets the rest.
    let html = "<table><tr><td>Name<td>a long description of the thing</table>";
    assert_eq!(
        text_at(html, 160.0),
        [
            "Name",
            "     a long",
            "     description of",
            "     the thing"
        ]
    );
}

#[test]
fn table_cells_wrap_narrower_than_other_text() {
    // Text outside tables keeps at least 10 columns; in a 5-column cell,
    // it wraps to 5.
    let html = "<table><tr><td>xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\
                <td>aa bb cc</table>";
    let lines = text_at(html, 360.0);
    assert_eq!(
        lines[1..],
        [
            "                                        aa bb",
            "                                        cc"
        ]
    );
}

#[test]
fn table_cells_span_rows_and_columns() {
    let html = "<table>\
                <tr><td rowspan=2 id=tall>A<br>B<br>C<td>one<td>two\
                <tr><td colspan=2 id=wide>one and two</table>";
    // The tall cell makes the second row taller. The wide cell needs 11
    // columns, so the two it spans grow from 3 to 5.
    assert_eq!(rect(html, "tall"), (0.0, 0.0, 8.0, 48.0));
    assert_eq!(rect(html, "wide"), (16.0, 16.0, 88.0, 32.0));
    assert_eq!(
        text_at(html, 640.0),
        ["A", "B", "C", "  one", "        two", "  one and two"]
    );
}

#[test]
fn table_header_rows_go_first_and_footer_rows_last() {
    let html = "<table><caption>Title</caption>\
                <tfoot><tr><td>foot</tfoot>\
                <tbody><tr><td>body</tbody>\
                <thead><tr><td>head</thead>\
                <caption style='caption-side: bottom'>Below</caption></table>";
    let mut lines = lines(html);
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let text: Vec<&str> = lines.iter().map(|(_, text)| text.trim()).collect();
    assert_eq!(text, ["Title", "head", "body", "foot", "Below"]);
}

#[test]
fn table_rows_are_as_tall_as_their_tallest_cell() {
    let html = "<table><tr id=row><td id=short>a<td>b<br>c<br>d</table><p id=after>after";
    assert_eq!(rect(html, "row"), (0.0, 0.0, 24.0, 48.0));
    // Cells fill their row.
    assert_eq!(rect(html, "short"), (0.0, 0.0, 8.0, 48.0));
    assert_eq!(rect(html, "after").1, 64.0);
}

#[test]
fn tables_with_a_width_share_the_room_out() {
    let html = "<table id=t style='width: 100%'><tr><td id=a>aa<td id=b>bbbbbb</table>";
    assert_eq!(rect(html, "t").2, 640.0);
    // 79 columns after the gap: in proportion to 2 and 6.
    assert_eq!(rect(html, "a").2, 20.0 * 8.0);
    assert_eq!(rect(html, "b").2, 59.0 * 8.0);
}

#[test]
fn table_cell_padding_is_rounded_to_whole_lines() {
    let html = "<table><tr><td style='padding: 4px 8px'>a<td>b</table>";
    // The cell is 3 columns wide: "a" between a column of padding each
    // side.
    assert_eq!(text_at(html, 640.0), [" a", "    b"]);
}

#[test]
fn tables_nest() {
    let html = "<table><tr><td>outer<td><table><tr><td>in<td>ner</table></table>";
    assert_eq!(text_at(html, 640.0), ["outer", "      in", "         ner"]);
}

#[test]
fn a_table_with_only_text_is_a_block() {
    let html = "<div style='display: table'>just text</div>";
    assert_eq!(text_at(html, 640.0), ["just text"]);
}

#[test]
fn tables_have_at_most_a_thousand_columns() {
    let html = format!(
        "<table><tr>{}<td id=far>far</table>",
        "<td colspan=1000>a".repeat(3)
    );
    // The first cell takes all the columns; the others are not shown.
    let (document, layout) = lay_out(&html);
    assert_eq!(layout.rect(box_of(&document, &layout, "far")), None);
    assert_eq!(text_at(&html, 640.0), ["a"]);
}

#[test]
fn table_columns_that_no_cell_starts_in_are_dropped() {
    // A common way to say "all the columns".
    let html = "<table id=t><tr><td colspan=100>all<tr><td>a<td>b</table>";
    assert_eq!(rect(html, "t").2, 3.0 * 8.0);
    assert_eq!(text_at(html, 640.0), ["all", "a", "  b"]);
}

#[test]
fn table_lines_take_a_column_or_a_line() {
    let html = "<table id=t border=1><tr><td id=a>a<td id=b>b\
                <tr><td id=c>c<td>d</table>";
    // A frame line on each side, and one between the columns.
    assert_eq!(rect(html, "a"), (8.0, 16.0, 8.0, 16.0));
    assert_eq!(rect(html, "b"), (24.0, 16.0, 8.0, 16.0));
    // A line between the rows.
    assert_eq!(rect(html, "c"), (8.0, 48.0, 8.0, 16.0));
    assert_eq!(rect(html, "t"), (0.0, 0.0, 40.0, 80.0));
    let (_, layout) = lay_out(html);
    // The frame's four sides, then each cell's.
    assert_eq!(layout.borders.len(), 4 + 4 * 4);
    assert!(layout.borders.iter().all(|line| line.length >= 16.0));
}

#[test]
fn very_deep_nesting_lays_out() {
    // Layout works through the tree recursively; the box tree's depth is
    // capped so this fits on a test thread's stack.
    let html = format!(
        "{}deep{}",
        "<div><table><tr><td>".repeat(200),
        "</table></div>".repeat(200)
    );
    assert_eq!(
        text_at(&html, 640.0).last().map(String::as_str),
        Some("deep")
    );
}

#[test]
fn table_cells_are_aligned_vertically_in_their_row() {
    let html = "<table><tr><td>1<br>2<br>3<br>4<br>5\
                <td>middle<td valign=top>top<td style='vertical-align: bottom'>bottom\
                <td valign=baseline>baseline</table>";
    let lines = lines(html);
    let y_of = |text: &str| {
        lines
            .iter()
            .find(|(_, line)| line.trim() == text)
            .map(|(y, _)| *y)
    };
    // Five lines: the middle is the third (two lines of room above).
    assert_eq!(y_of("middle"), Some(32.0));
    assert_eq!(y_of("top"), Some(0.0));
    assert_eq!(y_of("bottom"), Some(64.0));
    assert_eq!(y_of("baseline"), Some(0.0));
}

#[test]
fn table_cells_with_percentage_widths_get_that_share() {
    let html = "<table width=100%><tr><td id=a width=25%>a<td id=b>b</table>";
    // 79 columns after the gap: a quarter is 20 (19.75, rounded).
    assert_eq!(rect(html, "a").2, 20.0 * 8.0);
    assert_eq!(rect(html, "b").2, 59.0 * 8.0);
}

#[test]
fn centred_tables_and_cell_alignment() {
    let html = "<table align=center><tr><td align=right>wide cell<tr><td align=right>x</table>";
    assert_eq!(
        text_at(html, 640.0),
        [
            "                                   wide cell",
            "                                           x"
        ]
    );
}

#[test]
fn visually_hidden_links_are_left_out_but_hidden_text_is_kept() {
    let html = "<style>.sr { position: absolute; width: 1px; height: 1px; overflow: hidden; \
                clip: rect(0 0 0 0) } .h { position: absolute; height: 1px; overflow: hidden }</style>\
                <a class=sr href=#main>Skip to content</a>\
                <ul class=h><li><a href=/help>Accessibility help</a></ul>\
                <p><a href=/><svg></svg><span class=sr>Home</span></a> 1<span class=sr>+</span>1/2</p>";
    // The skip links go, as in browsers. Hidden text stays: a link's label
    // (here for an icon we can't draw), and Wikipedia's `+` in fractions.
    assert_eq!(lines(html), [(16.0, "[1]Home 1+1/2".to_string())]);
}

#[test]
fn links_clipped_away_are_left_out() {
    // go.dev hides its skip link with `clip` alone; others use
    // `clip-path`. A clip that leaves something shows it.
    let html = "<style>.go { position: absolute; top: 12px; overflow: hidden; clip: rect(0 0 0 0) }\
                .inset { position: absolute; clip-path: inset(50%) }\
                .circle { clip-path: circle(0) } .poly { clip-path: polygon(0 0, 0 0, 0 0) }\
                .shown { position: absolute; clip: rect(0, 40px, 16px, 0) }</style>\
                <a class=go href=#main> Skip to Main Content </a>\
                <a class=inset href=#nav>Skip to navigation</a>\
                <p><a class=circle href=/a>A</a> <span class=poly>hidden text</span> \
                <a class=shown href=/b>B</a></p>";
    assert_eq!(
        lines(html),
        [
            (16.0, "hidden text".to_string()),
            (16.0, "[1]B".to_string())
        ]
    );
}

#[test]
fn a_menu_moved_off_by_its_width_in_pixels_is_left_out() {
    // mdBook's sidebar, until its button slides it in: moved by its width
    // (and a little more), in a `calc()` of lengths. A box moved by less
    // than its width stays.
    let html = "<style>:root { --width: 300px }\
                .sidebar { position: fixed; left: 0; top: 0; width: var(--width);\
                  transform: translateX(calc(0px - var(--width) - 6px)) }\
                .near { position: absolute; top: 0; width: 100px; transform: translateX(-50px) }\
                </style><nav class=sidebar>Contents</nav><p>Text</p><div class=near>Near</div>";
    let shown: Vec<String> = lines(html).into_iter().map(|(_, line)| line).collect();
    assert!(
        !shown.iter().any(|line| line.contains("Contents")),
        "{shown:?}"
    );
    assert!(shown.iter().any(|line| line.contains("Near")), "{shown:?}");
}

#[test]
fn viewport_units_are_shares_of_the_screen() {
    // 640 by 384 pixels: an 80 by 24 terminal.
    let html = "<style>:root { --side: min(300px, 80vw) }</style>\
                <div id=half style='width: 50vw'>a</div>\
                <div id=side style='width: var(--side)'>b</div>\
                <div id=calc style='width: calc(100vw - 2em)'>c</div>\
                <div id=small style='width: max(10vmin, 1px)'>d</div>";
    assert_eq!(rect(html, "half").2, 320.0);
    assert_eq!(rect(html, "side").2, 300.0);
    assert_eq!(rect(html, "calc").2, 608.0);
    assert_eq!(rect(html, "small").2, 38.4);
    // mdBook's sidebar, moved off by its width in a `calc()`.
    let html = "<style>:root { --sidebar-width: min(300px, 80vw) }\
                .sidebar { position: fixed; left: 0; width: var(--sidebar-width);\
                  transform: translateX(calc(0px - var(--sidebar-width) - 8px)) }</style>\
                <nav class=sidebar>Contents</nav><p>Text</p>";
    let shown: Vec<String> = lines(html).into_iter().map(|(_, line)| line).collect();
    assert_eq!(shown, ["Text"]);
}

#[test]
fn a_menu_moved_off_the_screen_is_left_out() {
    // go.dev's navigation drawer, until its button slides it in. A box in
    // the flow, or one moved by less than its size, stays.
    let html = "<style>.drawer { position: fixed; right: 0; transform: translateX(100%) }\
                .open { transform: translateX(0) }\
                .modal { position: absolute; top: 32px; transform: translate(-50%, -50%) }</style>\
                <aside class=drawer><a href=/learn>Learn</a></aside>\
                <p style='transform: translateY(-100%)'>In the flow</p>\
                <div class=modal>Centred</div>";
    assert_eq!(
        lines(html),
        [
            (16.0, "In the flow".to_string()),
            (32.0, "Centred".to_string())
        ]
    );
    let opened = html.replace("class=drawer", "class='drawer open'");
    let opened = lines(&opened);
    assert!(
        opened.iter().any(|(_, line)| line.trim() == "[1]Learn"),
        "{opened:?}"
    );
}

#[test]
fn before_and_after_boxes_hold_their_content() {
    let html = "<style>\
        .cs li { display: inline } .cs li::after { content: ', ' }\
        .cs li:last-child::after { content: none }\
        .icon::before { content: '\\f101' } .t::before { content: attr(title) ': ' }\
        .b::after { content: '(below)'; display: block }\
        .abs::after { content: 'x'; position: absolute } .gone::before { content: 'x'; display: none }\
        input::before { content: 'x' }\
        </style>\
        <ul class=cs style='padding: 0'><li>Alef</li><li>BETA</li><li>CLU</li></ul>\
        <p><span class=icon></span>icon <span class=t title=Note>text</span> <q>quoted</q> \
        <span class=abs>abs</span><span class=gone>gone</span></p>\
        <div class=b>above</div>";
    // An icon font's character, an absolutely positioned decoration and a
    // replaced element's `::before` give nothing.
    assert_eq!(
        lines(html),
        [
            (16.0, "Alef, BETA, CLU".to_string()),
            (48.0, "icon Note: text “quoted” absgone".to_string()),
            (80.0, "above".to_string()),
            (96.0, "(below)".to_string()),
        ]
    );
}

#[test]
fn table_cells_are_as_narrow_as_lists_with_separators_allow() {
    // As Wikipedia's infobox: its lists are separated by `::after` commas.
    // Without them, the items would be one long word, too wide for the
    // table, which would run off the page.
    let html = "<style>.cs li { display: inline } .cs li::after { content: ', ' }</style>\
        <table style='float: right; width: 160px'><tr><th>Influenced<td>\
        <ul class=cs style='padding: 0; margin: 0'><li>Alef</li><li>BETA</li><li>CLU</li>\
        <li>Haskell</li><li>Erlang</li></ul></table><p>text";
    let (_, layout) = lay_out_at(html, 640.0);
    for line in &layout.lines {
        assert!(line.rect.x + line.rect.width <= 640.0, "{line:?}");
    }
}

#[test]
fn calc_mixes_lengths_and_percentages() {
    // 100% of 640px, less 4em; a margin of half, less 128px.
    let html = "<div id=d style='width: calc(100% - 4em); margin-left: calc(50% - 128px)'>x</div>";
    let (x, _, width, _) = rect(html, "d");
    assert_eq!((x, width), (192.0, 576.0));
    // A padding can't be negative: one that comes to less is 0.
    let html = "<div id=d style='padding-left: calc(5% - 64px)'><p id=p>x</p></div>";
    assert_eq!(rect(html, "p").0, 0.0);
}

#[test]
fn min_max_and_clamp_take_percentages_of_the_container() {
    // Of 640px: 300px is less than 100%; 100% - 2rem less than 40rem.
    let html = "<div id=d style='width: min(100%, 300px)'>x</div>";
    assert_eq!(rect(html, "d").2, 300.0);
    let html = "<div id=d style='width: min(100% - 2rem, 40rem)'>x</div>";
    assert_eq!(rect(html, "d").2, 608.0);
    // 10% is 64px, less than the lower bound; the margin is 10%.
    let html =
        "<div id=d style='width: clamp(100px, 10%, 200px); margin-left: max(10%, 8px)'>x</div>";
    let (x, _, width, _) = rect(html, "d");
    assert_eq!((x, width), (64.0, 100.0));
}

#[test]
fn a_hidden_label_in_a_box_sized_for_an_icon_has_room() {
    // Lobsters' logo: a link the size of its background image, which we
    // don't draw, holding only a label for screen readers. The label
    // stands in for the logo, so the box is as wide as it needs.
    let html = "<style>.sr { position: absolute; width: 1px; height: 1px; overflow: hidden; \
                clip-path: inset(50%) } \
                .logo { display: block; width: 1rem; height: 1rem }</style>\
                <div style='display: flex'><h1 style='margin: 0; flex-shrink: 0'>\
                <a class=logo href=/><b class=sr>Lobsters</b></a></h1>\
                <nav><a href=/active>Active</a></nav></div>";
    // On one row: the logo, then the menu beside it.
    assert_eq!(
        lines(html),
        [
            (0.0, "[1]Lobsters".to_string()),
            (0.0, "           [2]Active".to_string())
        ]
    );
}

#[test]
fn a_link_number_stays_out_of_an_icon_in_a_flex_link() {
    // BBC's "More" button: a flex link whose first item is an icon.
    let html = "<a href=#more style='display: flex'>\
                <span style='width: 16px'><svg viewBox='0 0 32 32' width=1em height=1em></svg></span>\
                More</a>";
    // The icon's two columns (not drawn here), then the number beside the
    // text, as the item with text holds it.
    assert_eq!(lines(html), [(0.0, "  [1]More".to_string())]);
}

#[test]
fn hidden_text_shown_is_set_apart_from_the_words_beside_it() {
    // BBC's byline: "By" is for screen readers, which read the two
    // elements as two words.
    let html = "<style>.sr { position: absolute; width: 1px; height: 1px; overflow: hidden; \
                clip-path: inset(50%) }</style>\
                <p><span class=sr>By</span><span>Vicky Wong</span></p>\
                <p>One <span class=sr>two</span> three</p>";
    assert_eq!(
        lines(html),
        [
            (16.0, "By Vicky Wong".to_string()),
            (48.0, "One two three".to_string())
        ]
    );
}

#[test]
fn a_bordered_table_after_text_does_not_overflow() {
    // Found by fuzzing: the top border of a table that follows text, and
    // holds only an empty table, has no column to end in, and working out
    // its last column went below zero.
    let html = "<style>figure { border-top: solid; display: table }</style>\
                text<figure><table></table></figure>";
    let _ = lay_out(html);
}

#[test]
fn a_word_too_wide_for_the_screen_is_cut_in_a_table_cell() {
    // As on DuckDuckGo's results: one long URL in a cell would make its
    // column, and so every snippet in it, wider than the screen. Like a
    // word in a paragraph, it is cut at the edge instead.
    let url = "example.org/a-very-long-path/that-goes-on/and-on/past-the-edge.html";
    let html = format!(
        "<table><tr><td>1.<td>A snippet that has enough words in it to wrap.\
         <tr><td><td>{url}</table>"
    );
    let lines = text_at(&html, 320.0);
    assert!(
        lines.iter().all(|line| line.chars().count() <= 40),
        "{lines:#?}"
    );
    assert_eq!(
        lines
            .concat()
            .replace(' ', "")
            .matches("past-the-edge")
            .count(),
        1
    );
}
