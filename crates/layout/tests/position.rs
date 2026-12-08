//! Tests for positioned boxes: `position: relative`, `absolute` and
//! `fixed`.

mod common;

use common::{rect, screen};

#[test]
fn an_absolute_box_is_out_of_the_flow() {
    let html = "<p id=before style='margin: 0'>Before</p>\
                <p id=away style='position: absolute; margin: 0'>Away</p>\
                <p id=after style='margin: 0'>After</p>";
    // `After` takes the room `Away` would have had, and `Away` is placed
    // where it would have been: on the same row.
    assert_eq!(rect(html, 320.0, "after").y, 16.0);
    assert_eq!(rect(html, 320.0, "away").y, 16.0);
}

#[test]
fn placed_by_its_offsets_in_its_positioned_ancestor() {
    let html = "<div id=box style='position: relative; margin-left: 80px; width: 160px'>\
                <p>Line one</p><p>Line two</p>\
                <span id=badge style='position: absolute; top: 0; right: 0'>NEW</span></div>";
    let badge = rect(html, 320.0, "badge");
    let container = rect(html, 320.0, "box");
    // At the top right of the box: as wide as its text.
    assert_eq!(badge.width, 24.0);
    assert_eq!(badge.x, container.x + container.width - 24.0);
    assert_eq!(badge.y, container.y);
}

#[test]
fn placed_from_the_bottom() {
    let html = "<div id=box style='position: relative'>\
                <p style='margin: 0'>One</p><p style='margin: 0'>Two</p><p style='margin: 0'>Three</p>\
                <div id=foot style='position: absolute; bottom: 0; left: 80px'>Foot</div></div>";
    let foot = rect(html, 320.0, "foot");
    assert_eq!((foot.x, foot.y), (80.0, 32.0));
    assert_eq!(screen(html, 320.0), ["One", "Two", "Three     Foot"]);
}

#[test]
fn an_absolute_box_without_offsets_stays_where_it_would_have_been() {
    let html = "<div style='position: relative'><p id=a style='margin: 0'>First</p>\
                <div id=menu style='position: absolute; background: #eee'>Menu item</div>\
                <p style='margin: 0'>Second</p></div>";
    let menu = rect(html, 320.0, "menu");
    // Below `First`, over `Second`, which moved up into its place.
    assert_eq!((menu.x, menu.y), (0.0, 16.0));
    assert_eq!(screen(html, 320.0), ["First", "Menu item"]);
}

#[test]
fn an_absolute_box_in_a_line_of_text_does_not_break_it() {
    let html = "<p style='margin: 0'>Some <span style='position: absolute; left: 160px; top: 32px'>\
                tip</span>text here</p>";
    assert_eq!(
        screen(html, 320.0),
        ["Some text here", "", "                    tip"]
    );
}

#[test]
fn visually_hidden_text_stays_in_the_text() {
    // Screen-reader text, often what an icon means, is kept where it is.
    let html = "<p style='margin: 0'>4<span style='position: absolute; width: 1px; height: 1px; \
                overflow: hidden'>+</span>1/2 inches</p>";
    assert_eq!(screen(html, 320.0), ["4+1/2 inches"]);
}

#[test]
fn invisible_elements_are_left_out() {
    let html = "<p style='margin: 0'>Menu<input type=checkbox style='opacity: 0'> \
                <span style='opacity: 0.5'>shown</span></p>";
    assert_eq!(screen(html, 320.0), ["Menu shown"]);
}

#[test]
fn relative_moves_a_box_and_what_is_in_it() {
    let html = "<p id=moved style='position: relative; left: 16px; top: 32px; margin: 0'>Moved</p>\
                <p style='margin: 0'>Next</p>";
    let moved = rect(html, 320.0, "moved");
    assert_eq!((moved.x, moved.y), (16.0, 32.0));
    // The next paragraph stays where it was.
    assert_eq!(screen(html, 320.0), ["", "Next", "  Moved"]);
}

#[test]
fn fixed_boxes_are_placed_in_the_page() {
    let html = "<div style='position: relative; margin-top: 64px'>\
                <div id=bar style='position: fixed; top: 0; left: 0'>Cookies?</div>\
                <p>Page</p></div>";
    let bar = rect(html, 320.0, "bar");
    assert_eq!((bar.x, bar.y), (0.0, 0.0));
}

#[test]
fn sticky_boxes_keep_their_distance_from_the_top() {
    // At the top of the page, moved down to `top`; further down, left
    // where they are (until the page scrolls, which it doesn't here).
    let html = "<div id=bar style='position: sticky; top: 32px'>Bar</div>\
                <p id=later style='position: sticky; top: 0; margin: 0'>Later</p>";
    assert_eq!(rect(html, 320.0, "bar").y, 32.0);
    assert_eq!(rect(html, 320.0, "later").y, 16.0);
}
