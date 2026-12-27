//! Tests for flex layout.

mod common;

use common::{rect, screen};

#[test]
fn items_go_side_by_side_as_wide_as_their_content() {
    let html = "<div style='display: flex'><span>One</span><b>Two</b> loose text</div>";
    assert_eq!(screen(html, 320.0), ["OneTwoloose text"]);
}

#[test]
fn gaps_and_growing() {
    let html = "<style>div { display: flex; gap: 8px } .grow { flex-grow: 1 }</style>\
                <div><span class=grow>Logo</span><a>Docs</a><a>About</a></div>";
    assert_eq!(
        screen(html, 320.0),
        ["Logo                          Docs About"]
    );
}

#[test]
fn items_share_the_room_and_wrap_their_text() {
    // `flex: 1` gives each item half: 20 columns.
    let html = "<style>div { display: flex; gap: 8px } p { flex: 1; margin: 0 }</style>\
                <div><p>The first column has quite a lot of text</p><p>Second</p></div>";
    assert_eq!(
        screen(html, 328.0),
        ["The first column has Second", "quite a lot of text"]
    );
}

#[test]
fn justify_content() {
    let row = |justify: &str| {
        let html = format!(
            "<div style='display: flex; justify-content: {justify}'><i>a</i><i>b</i></div>"
        );
        screen(&html, 80.0).remove(0)
    };
    assert_eq!(row("flex-start"), "ab");
    assert_eq!(row("flex-end"), "        ab");
    assert_eq!(row("center"), "    ab");
    assert_eq!(row("space-between"), "a        b");
    assert_eq!(row("space-evenly"), "   a  b");
}

#[test]
fn columns_stack_and_reverse() {
    let html = "<div style='display: flex; flex-direction: column-reverse'>\
                <i>first</i><i>second</i></div>";
    assert_eq!(screen(html, 320.0), ["second", "first"]);
}

#[test]
fn order_rearranges_items() {
    let html = "<div style='display: flex; gap: 8px'><i style='order: 2'>a</i><i>b</i>\
                <i style='order: -1'>c</i><i>d</i></div>";
    assert_eq!(screen(html, 320.0), ["c b d a"]);
}

#[test]
fn items_wrap_onto_new_lines() {
    let html = "<div style='display: flex; flex-wrap: wrap; gap: 0 8px'>\
                <i>alpha</i><i>beta</i><i>gamma</i><i>delta</i></div>";
    assert_eq!(screen(html, 120.0), ["alpha beta", "gamma delta"]);
}

#[test]
fn items_are_stretched_to_the_tallest_unless_aligned() {
    let html = "<div style='display: flex'><p id=a style='margin: 0'>one<br>two<br>three</p>\
                <p id=b style='margin: 0'>short</p>\
                <p id=c style='margin: 0; align-self: center'>mid</p></div>";
    let a = rect(html, 320.0, "a");
    let b = rect(html, 320.0, "b");
    let c = rect(html, 320.0, "c");
    assert_eq!((a.y, a.height), (0.0, 48.0));
    assert_eq!((b.y, b.height), (0.0, 48.0), "stretched");
    assert_eq!((c.y, c.height), (16.0, 16.0), "centred");
}

#[test]
fn item_widths_and_percentages() {
    let html = "<div style='display: flex; padding: 0 16px'>\
                <p id=a style='width: 25%; margin: 0; flex-shrink: 0'>a</p>\
                <p id=b style='width: 100px; padding: 0 8px; margin: 0 16px'>b</p></div>";
    let a = rect(html, 640.0, "a");
    let b = rect(html, 640.0, "b");
    assert_eq!((a.x, a.width), (16.0, 152.0), "25% of the content box");
    assert_eq!((b.x, b.width), (184.0, 116.0), "width plus padding");
}

#[test]
fn margins_inside_items_do_not_collapse_through_them() {
    let html = "<div style='display: flex'><div id=item><p style='margin: 16px 0'>text</p>\
                </div></div>";
    let item = rect(html, 320.0, "item");
    assert_eq!((item.y, item.height), (0.0, 48.0));
    assert_eq!(screen(html, 320.0), ["", "text"]);
}

#[test]
fn flex_containers_nest() {
    let html = "<style>.row { display: flex; gap: 8px } .col { display: flex; \
                flex-direction: column }</style>\
                <div class=row><div class=col><b>Name</b><i>Ada</i></div>\
                <div class=col><b>Born</b><i>1815</i></div></div>";
    assert_eq!(screen(html, 320.0), ["Name Born", "Ada  1815"]);
}

#[test]
fn items_shrink_but_not_below_their_longest_word() {
    let html = "<div style='display: flex; gap: 8px'>\
                <p style='margin: 0'>extraordinarily long words</p>\
                <p style='margin: 0'>tiny</p></div>";
    assert_eq!(
        screen(html, 168.0),
        ["extraordinarily  tiny", "long words"],
        "the first item gets its longest word, the second shrinks"
    );
}

#[test]
fn list_items_in_a_row_lose_their_markers() {
    let html = "<ul style='display: flex; gap: 8px; margin: 0; padding: 0'>\
                <li>Home</li><li>News</li></ul>";
    assert_eq!(screen(html, 320.0), ["Home News"]);
}

#[test]
fn links_in_a_flex_row_keep_their_numbers() {
    let html = "<nav style='display: flex; gap: 8px'><a href=/a>A</a><a href=/b>B</a></nav>";
    assert_eq!(screen(html, 320.0), ["[1]A [2]B"]);
}

#[test]
fn a_link_number_goes_into_the_first_item() {
    // As in Wikipedia's language list: the link is a flex container.
    let html = "<a href=/be style='display: flex; align-items: center; width: 96px'>\
                \n  <span>Беларуская (тарашкевіца)</span></a>";
    assert_eq!(screen(html, 320.0), ["[1]Беларуская", "(тарашкевіца)"]);
}

#[test]
fn very_deeply_nested_flex_containers_lay_out() {
    // Hundreds of levels would run out of stack; past a limit, flex
    // containers are laid out as blocks. (Tests run on threads with
    // less stack than the program's main thread.)
    let depth = 500;
    let html = format!(
        "<style>div {{ display: flex; gap: 8px }}</style>{}deep{}",
        "<div><b>item</b>".repeat(depth),
        "</div>".repeat(depth)
    );
    let rows = screen(&html, 640.0);
    assert!(rows[0].starts_with("item item item"), "{:?}", rows[0]);
    assert!(rows.iter().any(|row| row.contains("deep")));
}

#[test]
fn items_with_fractional_padding_keep_their_text_on_one_line() {
    // As the BBC's menu: 7.2px of padding each side makes the item 46.4px
    // wide. Rounded to 46, its text would have too little room.
    let html = "<div style='display: flex'><span style='padding: 0 7.2px'>Home</span>\
                <span style='padding: 0 7.2px'>World</span></div>";
    assert_eq!(screen(html, 320.0), [" Home  World"]);
}

#[test]
fn items_placed_at_fractions_of_a_pixel_keep_their_text_on_one_line() {
    // As the BBC's top menu: shared out in sevenths, the second item is
    // 55.99999px wide rather than 56, which must still hold its 7 columns.
    let html = "<style>ul { display: flex; padding: 0 0 0 8px; margin: 0; width: 600px; \
                justify-content: space-around; gap: 6px; list-style: none }\
                li { display: block; min-width: 48px; text-align: center }\
                a { display: inline-flex; white-space: nowrap; min-width: 44px }</style>\
                <ul><li><a href=/1>Home</a><li><a href=/2>News</a><li><a href=/3>Sport</a>\
                <li><a href=/4>Earth</a><li><a href=/5>Reel</a><li><a href=/6>Worklife</a>\
                <li><a href=/7>Travel</a></ul>";
    assert_eq!(screen(html, 640.0).len(), 1);
}

#[test]
fn calc_in_a_flex_item_is_of_the_container() {
    let html = "<div style='display: flex'>\
                <div id=a style='flex: 0 0 calc(50% - 16px)'>a</div>\
                <div id=b style='width: calc(25% + 8px); margin-left: calc(5% - 16px)'>b</div></div>";
    let a = rect(html, 320.0, "a");
    let b = rect(html, 320.0, "b");
    assert_eq!((a.x, a.width), (0.0, 144.0));
    assert_eq!((b.x, b.width), (144.0, 88.0));
}

#[test]
fn min_in_a_flex_item_is_of_the_container() {
    let html = "<div style='display: flex'>\
                <div id=a style='flex: 0 0 min(50%, 100px)'>a</div>\
                <div id=b style='width: max(25%, 10px)'>b</div></div>";
    let a = rect(html, 320.0, "a");
    let b = rect(html, 320.0, "b");
    assert_eq!((a.x, a.width), (0.0, 100.0));
    assert_eq!((b.x, b.width), (100.0, 80.0));
}

#[test]
fn a_gap_wider_than_any_screen_does_not_overflow() {
    // Found by fuzzing: a gap this wide made its column count overflow
    // when the flex container's widths were added up.
    let html = "<div style='display: flex'>\
                <div style='display: flex; gap: 777777777777777777776px'><a>a</a><b>b</b></div>\
                </div>";
    let (_, layout) = common::lay_out(html, 320.0);
    let runs: Vec<_> = layout.lines.iter().flat_map(|line| &line.runs).collect();
    let first = runs.iter().find(|run| run.text == "a");
    assert_eq!(first.map(|run| run.x), Some(0.0), "{runs:?}");
}
