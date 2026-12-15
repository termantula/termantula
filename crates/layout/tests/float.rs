//! Tests for floats (`float: left` and `right`) and `clear`.

mod common;

use common::{rect, screen};

#[test]
fn text_wraps_beside_a_left_float() {
    let html = "<div style='float: left; width: 80px'>Side<br>bar</div>\
                <p style='margin: 0'>one two three four five six seven eight nine ten \
                eleven twelve thirteen fourteen fifteen sixteen seventeen</p>";
    assert_eq!(
        screen(html, 320.0),
        [
            "Side      one two three four five six",
            "bar       seven eight nine ten eleven",
            "twelve thirteen fourteen fifteen sixteen",
            "seventeen",
        ]
    );
}

#[test]
fn text_wraps_beside_a_right_float() {
    let html = "<p style='margin: 0'><span id=note style='float: right'>Note</span>\
                one two three four five six seven eight nine</p>";
    // As wide as its text, at the right edge.
    let note = rect(html, 320.0, "note");
    assert_eq!((note.x, note.y, note.width), (288.0, 0.0, 32.0));
    assert_eq!(
        screen(html, 320.0),
        ["one two three four five six seven   Note", "eight nine"]
    );
}

#[test]
fn floats_go_side_by_side_until_there_is_no_room() {
    let html = "<div id=a style='float: left; width: 120px'>A</div>\
                <div id=b style='float: left; width: 120px'>B</div>\
                <div id=c style='float: left; width: 120px'>C</div>";
    let [a, b, c] = ["a", "b", "c"].map(|id| rect(html, 320.0, id));
    assert_eq!((a.x, a.y), (0.0, 0.0));
    assert_eq!((b.x, b.y), (120.0, 0.0));
    // No room left beside them: below.
    assert_eq!((c.x, c.y), (0.0, 16.0));
}

#[test]
fn clear_goes_below_floats() {
    let html = "<div style='float: left'>A<br>B<br>C</div>\
                <p id=next style='clear: left; margin: 0'>Below</p>";
    assert_eq!(rect(html, 320.0, "next").y, 48.0);
    // A right float isn't cleared by `clear: left`.
    let html = "<div style='float: right'>A<br>B<br>C</div>\
                <p id=next style='clear: left; margin: 0'>Beside</p>";
    assert_eq!(rect(html, 320.0, "next").y, 0.0);
}

#[test]
fn a_float_wider_than_half_its_container_is_a_block() {
    // The text would be squeezed beside it: it goes below.
    let html = "<div id=wide style='float: right; width: 200px'>Wide</div>\
                <p style='margin: 0'>Text</p>";
    let wide = rect(html, 320.0, "wide");
    assert_eq!((wide.x, wide.y, wide.width), (0.0, 0.0, 200.0));
    assert_eq!(screen(html, 320.0), ["Wide", "Text"]);
}

#[test]
fn a_wide_float_that_fits_beside_other_floats_floats() {
    // An RFC's header: labels and values, each a float. The value is wider
    // than half the page, but it fits beside its label, and no text is
    // squeezed beside it.
    let html = "<style>dl { margin: 0 } dt { float: left; width: 8em; clear: left }\
                dd { float: left; margin: 0 0 0 1em }</style>\
                <dl><dt>Stream:</dt><dd id=wide>Internet Engineering Task Force</dd>\
                <dt>RFC:</dt><dd>9309</dd></dl>";
    let wide = rect(html, 480.0, "wide");
    assert_eq!((wide.x, wide.y), (144.0, 0.0));
    assert_eq!(
        screen(html, 480.0),
        [
            "Stream:           Internet Engineering Task Force",
            "RFC:              9309"
        ]
    );
}

#[test]
fn a_float_can_hold_blocks() {
    let html = "<div style='float: left; width: 96px'><p style='margin: 0'>First</p>\
                <p style='margin: 0'>Second</p></div><p style='margin: 0'>Beside it</p>";
    assert_eq!(screen(html, 320.0), ["First       Beside it", "Second"]);
}

#[test]
fn some_boxes_grow_to_hold_their_floats() {
    // `overflow: hidden`, and a "clearfix": an `::after` box that clears.
    for html in [
        "<div id=box style='overflow: hidden'><div style='float: left'>A<br>B</div></div>",
        "<style>.cf::after { content: ''; display: table; clear: both }</style>\
         <div id=box class=cf><div style='float: left'>A<br>B</div></div>",
        "<div id=box style='display: flow-root'><div style='float: left'>A<br>B</div></div>",
    ] {
        assert_eq!(rect(html, 320.0, "box").height, 32.0, "{html}");
    }
    // Others don't: the float hangs out of it.
    let html = "<div id=box><div style='float: left'>A<br>B</div></div>";
    assert_eq!(rect(html, 320.0, "box").height, 0.0);
}

#[test]
fn a_table_beside_a_float_is_narrowed() {
    // A table can't go under a float, as text wraps around it: it goes
    // beside it.
    let html = "<div style='float: left; width: 80px'>Side<br>bar</div>\
                <table id=table><tr><td>Cell</td></tr></table>";
    let table = rect(html, 320.0, "table");
    assert_eq!((table.x, table.y), (80.0, 0.0));
}

#[test]
fn a_float_in_the_middle_of_a_line_goes_on_it_if_there_is_room() {
    let html = "<p style='margin: 0'>one two <span style='float: right'>R</span>three \
                four five six seven eight nine ten</p><p style='margin: 0'>Next</p>";
    assert_eq!(
        screen(html, 320.0),
        [
            "one two three four five six seven eightR",
            "nine ten",
            "Next"
        ]
    );
    // A left float moves the line's text along. Discourse's post number,
    // floated inside the date: "1 December 2".
    let html = "<div><span style='display: inline-block'>December 2\
                <span style='float: left; margin-right: 8px'>1</span></span></div>";
    assert_eq!(screen(html, 320.0), ["1 December 2"]);
    // No room beside the line's text: below it.
    let html = "<p style='margin: 0'>one two three four five six seven eight\
                <span style='float: right'>Right</span> nine</p>";
    assert_eq!(
        screen(html, 320.0),
        [
            "one two three four five six seven eight",
            "nine                               Right"
        ]
    );
}

#[test]
fn a_word_too_wide_beside_a_float_goes_below_it() {
    let html = "<div style='float: left; width: 200px'>Side</div>\
                <p style='margin: 0'>Pneumonoultramicroscopicsilicovolcanoconiosis</p>";
    assert_eq!(
        screen(html, 480.0),
        ["Side", "Pneumonoultramicroscopicsilicovolcanoconiosis"]
    );
}

#[test]
fn a_float_in_an_inline_block_stays_beside_its_text() {
    // Discourse's post meta: the author, then the date with the post
    // number floated inside it. The number floats to the left edge of the
    // date's inline-block, not of the whole line.
    let html = "<div>Ann <span style='display: inline-block'>December 2\
                <span style='float: left; margin-right: 8px'>1</span></span></div>";
    assert_eq!(screen(html, 320.0), ["Ann 1 December 2"]);
    // A right float goes at the end of its text.
    let html = "<div>Ann <span style='display: inline-block'><span style='float: right'>\
                1</span>December 2</span> later</div>";
    assert_eq!(screen(html, 320.0), ["Ann December 2 1 later"]);
}
