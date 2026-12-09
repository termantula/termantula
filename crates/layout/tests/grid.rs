//! Tests for grid layout.

mod common;

use common::{rect, screen};

#[test]
fn items_fill_the_columns_in_rows() {
    let html = "<div style='display: grid; grid-template-columns: 1fr 1fr 1fr'>\
                <p>One<p>Two<p>Three<p>Four</div>";
    // At 240 pixels, each column is 80: 10 columns of text. The
    // paragraphs' margins don't collapse in a grid, so rows are 3 lines.
    assert_eq!(
        screen(html, 240.0),
        ["", "One       Two       Three", "", "", "Four"]
    );
}

#[test]
fn fixed_and_flexible_tracks() {
    let html = "<style>div { display: grid; grid-template-columns: 80px 1fr 2fr }</style>\
                <div><span>A</span><span>B</span><span>C</span></div>";
    // 320 pixels: 80 for the first, then 80 and 160.
    assert_eq!(screen(html, 320.0), ["A         B         C"]);
}

#[test]
fn gaps_go_between_tracks() {
    let html = "<div style='display: grid; grid-template-columns: repeat(2, 80px); \
                gap: 16px 8px'><span>A</span><span>B</span><span>C</span></div>";
    assert_eq!(screen(html, 320.0), ["A          B", "", "C"]);
}

#[test]
fn as_many_columns_as_fit() {
    let html = "<div style='display: grid; \
                grid-template-columns: repeat(auto-fill, minmax(96px, 1fr))'>\
                <span>A</span><span>B</span><span>C</span><span>D</span></div>";
    // 320 pixels fit three columns of 96 or more: 106⅔ each, so `C` is
    // at 213⅓, nearest column 27.
    assert_eq!(screen(html, 320.0), ["A            B             C", "D"]);
    // 200 fit two, of 100.
    assert_eq!(screen(html, 200.0), ["A            B", "C            D"]);
}

#[test]
fn items_placed_by_line_number_and_span() {
    let html = "<style>div { display: grid; grid-template-columns: repeat(4, 64px) }\
                #wide { grid-column: 2 / span 3 } #last { grid-column: -2; grid-row: 1 }</style>\
                <div><span id=first>First</span><span id=wide>Wide</span>\
                <span id=last>Last</span></div>";
    let first = rect(html, 320.0, "first");
    let wide = rect(html, 320.0, "wide");
    let last = rect(html, 320.0, "last");
    // `#last` is placed first, in row 1 column 4, so `#first` goes
    // before it, and `#wide` has no room left in row 1.
    assert_eq!((last.x, last.y, last.width), (192.0, 0.0, 64.0));
    assert_eq!((first.x, first.y, first.width), (0.0, 0.0, 64.0));
    assert_eq!((wide.x, wide.y, wide.width), (64.0, 16.0, 192.0));
}

#[test]
fn named_areas() {
    let html = r#"<style>
        .page { display: grid; grid-template-columns: 80px 1fr;
                grid-template-areas: "head head" "side main" }
        header { grid-area: head } nav { grid-area: side } main { grid-area: main }
        </style>
        <div class=page><main>Main text</main><nav>Menu</nav><header>Title</header></div>"#;
    assert_eq!(screen(html, 320.0), ["Title", "Menu      Main text"]);
}

#[test]
fn auto_rows_and_column_flow() {
    let html = "<div style='display: grid; grid-auto-flow: column; \
                grid-template-rows: auto auto; grid-auto-columns: 64px'>\
                <span>A</span><span>B</span><span>C</span></div>";
    assert_eq!(screen(html, 320.0), ["A       C", "B"]);
}

#[test]
fn text_wraps_in_its_cell_and_rows_are_as_tall_as_their_tallest_item() {
    let html = "<div style='display: grid; grid-template-columns: 1fr 1fr'>\
                <div id=a>one two three four</div><div id=b>short</div>\
                <div id=c>next row</div></div>";
    // 10 columns each.
    assert_eq!(
        screen(html, 160.0),
        ["one two   short", "three four", "next row"]
    );
    // `#b` is stretched to the height of its row.
    assert_eq!(rect(html, 160.0, "b").height, 32.0);
}

#[test]
fn justify_and_align_in_cells() {
    let html = "<style>div { display: grid; grid-template-columns: 160px; \
                justify-items: center } #end { justify-self: end }</style>\
                <div><span>Mid</span><span id=end>End</span></div>";
    // `Mid` is 24 pixels in 160: 68 from the start, nearest column 9.
    assert_eq!(
        screen(html, 320.0),
        ["         Mid", "                 End"]
    );
}

#[test]
fn a_grid_in_a_table_cell_is_as_wide_as_its_content() {
    let html = "<table><tr><td><div style='display: grid; \
                grid-template-columns: auto auto; column-gap: 8px'>\
                <span>Name</span><span>Value</span></div></td><td>X</td></tr></table>";
    assert_eq!(screen(html, 640.0), ["Name Value X"]);
}

#[test]
fn very_deeply_nested_grid_containers_lay_out() {
    let html = format!(
        "{}text{}",
        "<div style='display: grid'>".repeat(500),
        "</div>".repeat(500)
    );
    assert_eq!(screen(&html, 320.0), ["text"]);
}

#[test]
fn calc_in_grid_columns_is_of_the_container() {
    let html = "<div style='display: grid; grid-template-columns: calc(25% + 20px) 1fr'>\
                <div id=a>a</div><div id=b>b</div></div>";
    assert_eq!(rect(html, 320.0, "a").width, 100.0);
    assert_eq!(rect(html, 320.0, "b").x, 100.0);
}
