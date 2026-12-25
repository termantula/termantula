//! Whole pages painted as text: HTML in, rows of text out. These began as
//! the tests of the old text renderer, and check that the box tree, layout
//! and painting together still show pages as they should.

use dom::Document;
use style::{StyleSource, Stylesheet, Viewport, compute_styles, style_sources};
use termantula_paint::{DisplayList, Grid, paint};
use url::Url;

/// A painted page: its display list, the grid it draws, and the grid's rows
/// of text.
struct Painted {
    list: DisplayList,
    grid: Grid,
    lines: Vec<String>,
}

/// Paints `html` `width` columns wide, as if loaded from
/// <https://example.com/dir/page>, styled by the built-in stylesheet and its
/// `<style>` elements.
fn render(html: &str, width: usize) -> Painted {
    render_with(html, width, &layout::Images::default())
}

/// As [`render`], with images as `images` says: shown, as in the viewer,
/// or not, as in a dump.
fn render_with(html: &str, width: usize, images: &layout::Images) -> Painted {
    let base = Url::parse("https://example.com/dir/page").expect("valid URL");
    let document = Document::parse(html);
    let sheets: Vec<Stylesheet> = style_sources(&document)
        .into_iter()
        .filter_map(|source| match source {
            StyleSource::Inline { css, media } => Some(Stylesheet::parse_for_media(&css, &media)),
            StyleSource::Link { .. } => None,
        })
        .collect();
    let styles = compute_styles(&document, &sheets, &Viewport::default());
    let layout = layout::layout_page_with_images(
        &document,
        &styles,
        width as f32 * layout::CELL_WIDTH,
        images,
    );
    let list = paint(&layout, &document, &base);
    let grid = Grid::new(&list);
    let lines = grid.lines();
    Painted { list, grid, lines }
}

/// Paints `html` 40 columns wide and returns just the text.
fn text(html: &str) -> String {
    render(html, 40).lines.join("\n")
}

#[test]
fn paragraphs_are_separated_by_a_blank_line() {
    assert_eq!(text("<p>One</p><p>Two</p>"), "One\n\nTwo");
}

#[test]
fn divs_start_new_lines_without_blank_lines() {
    assert_eq!(text("<div>One</div><div>Two</div>"), "One\nTwo");
}

#[test]
fn inline_elements_flow_with_the_text() {
    assert_eq!(
        text("<p>Some <b>bold</b> and <i>it</i>alic</p>"),
        "Some bold and italic"
    );
}

#[test]
fn whitespace_is_collapsed() {
    assert_eq!(text("<p>  lots \n\n of\t  space  </p>"), "lots of space");
}

#[test]
fn text_is_wrapped_to_the_width() {
    let page = render("<p>The quick brown fox jumps over the lazy dog.</p>", 20);
    assert_eq!(
        page.lines,
        ["The quick brown fox", "jumps over the lazy", "dog."]
    );
}

#[test]
fn head_script_and_style_are_not_shown() {
    let html = "<html><head><title>Title</title><style>p { color: red }</style>\
                <script>alert(1)</script></head>\
                <body><p>Visible</p><script>var x = 1;</script></body></html>";
    assert_eq!(text(html), "Visible");
}

#[test]
fn hidden_elements_are_not_shown() {
    assert_eq!(
        text("<p>A</p><p hidden>B</p><dialog>C</dialog><p>D</p>"),
        "A\n\nD"
    );
}

#[test]
fn noscript_content_is_shown() {
    assert_eq!(text("<noscript><p>No JS</p></noscript>"), "No JS");
}

#[test]
fn links_whose_content_is_all_hidden_get_no_number() {
    // A heading's permalink icon, hidden until hovered (as on GitHub):
    // browsers show nothing, so it gets no number and isn't a link to
    // select. The links after it are numbered from 1.
    let page = render(
        r##"<style>.icon { visibility: hidden }</style>
           <h2>Title<a href="#title"><svg class="icon"></svg></a></h2>
           <p><a href="#gone"><span style="display: none">Hidden</span> </a>See
           <a href="/about">about</a>.</p>"##,
        80,
    );
    assert_eq!(page.lines, ["Title", "", "See [1]about."]);
    let urls: Vec<&str> = page
        .list
        .links
        .iter()
        .filter_map(|link| link.url())
        .collect();
    assert_eq!(urls, ["https://example.com/about"]);
}

#[test]
fn icon_links_are_numbered_where_their_icon_is_drawn() {
    // A link that is only an SVG icon: the viewer draws the icon, so the
    // link keeps its number, to be selected; a dump draws no images, so
    // there is nothing to number.
    let html = r#"<p><a href="/"><svg width="16" height="16"></svg></a> Home</p>"#;
    assert_eq!(text(html), "Home");
    let document = Document::parse(html);
    let styles = compute_styles(&document, &[], &Viewport::default());
    let images = layout::Images {
        shown: true,
        ..Default::default()
    };
    let layout = layout::layout_page_with_images(&document, &styles, 320.0, &images);
    let base = Url::parse("https://example.com/dir/page").expect("valid URL");
    let list = paint(&layout, &document, &base);
    let urls: Vec<&str> = list.links.iter().filter_map(|link| link.url()).collect();
    assert_eq!(urls, ["https://example.com/"]);
}

#[test]
fn buttons_that_show_nothing_are_left_out_of_dumps() {
    // An icon-only button: a dump draws no icons, and its scripts don't
    // run, so there is nothing to show or use.
    let page = render(
        r#"<p>Menu <button><span style="display: none">Open</span></button>
           <button aria-label="Search"><svg width="16" height="16"></svg></button>
           <button></button> <button>Go</button> <a href="/">Home</a></p>"#,
        40,
    );
    assert_eq!(page.lines, ["Menu [Go] [1]Home"]);
    // The "Go" button and the link: nothing to select in the others.
    assert_eq!(page.list.links.len(), 2);
}

#[test]
fn buttons_that_show_nothing_show_their_name_in_the_viewer() {
    let images = layout::Images {
        shown: true,
        ..Default::default()
    };
    let page = render_with(
        r#"<p><button aria-label="Open menu"></button>
           <button aria-labelledby="l"><span id="l" hidden>Toggle sidebar</span></button>
           <button title="Search the site"><span style="display: block"></span></button>
           <button></button></p>
           <p><x-button><template shadowrootmode="open"><button aria-labelledby="label">
             <span id="label" hidden><slot></slot></span></button></template>Sidebar</x-button></p>"#,
        60,
        &images,
    );
    assert_eq!(
        page.lines,
        [
            "[Open menu] [Toggle sidebar] [Search the site] []",
            "",
            "[Sidebar]"
        ]
    );
    assert_eq!(page.list.links.len(), 5);
}

#[test]
fn labels_with_hidden_content_are_left_alone() {
    // A label standing in for its hidden checkbox is selectable too, but
    // has no number to take back.
    let page = render(
        r#"<p><label><input type="checkbox" style="display: none"><span style="display: none">Menu</span></label> <a href="/">Go</a></p>"#,
        80,
    );
    assert_eq!(page.lines, ["[1]Go"]);
}

#[test]
fn empty_links_keep_their_number() {
    // A link with no content at all may be drawn by its stylesheet (an
    // icon as a background image, which Termantula doesn't draw), so it
    // keeps its number, to be followed.
    assert_eq!(text(r#"<p>Share: <a href="/share"></a></p>"#), "Share: [1]");
}

#[test]
fn links_are_numbered_and_resolved() {
    let page = render(
        r#"<p>See <a href="/about">about</a>, <a href="other">other</a>
           and <a href="https://rust-lang.org/">Rust</a>. <a>Not a link</a>.</p>"#,
        80,
    );
    assert_eq!(
        page.lines,
        ["See [1]about, [2]other and [3]Rust. Not a link."]
    );
    let urls: Vec<&str> = page
        .list
        .links
        .iter()
        .filter_map(|link| link.url())
        .collect();
    assert_eq!(
        urls,
        [
            "https://example.com/about",
            "https://example.com/dir/other",
            "https://rust-lang.org/",
        ]
    );
}

#[test]
fn base_element_changes_how_links_resolve() {
    let page = render(
        r#"<head><base href="https://docs.example.org/v2/"></head><a href="intro">x</a>"#,
        80,
    );
    assert_eq!(
        page.list.links[0].url(),
        Some("https://docs.example.org/v2/intro")
    );
}

#[test]
fn dump_lists_the_links_at_the_end() {
    let page = render(r#"<p>Go <a href="/a">here</a>.</p>"#, 80);
    assert_eq!(
        page.list.dump(),
        "Go [1]here.\n\nReferences\n\n  1. https://example.com/a\n"
    );
}

#[test]
fn headings_have_blank_lines_around_them() {
    // The top two are underlined: see `page_styles.rs`.
    assert_eq!(
        text("<h1>Title</h1><p>Text</p><h2>Section</h2><h3>Sub</h3>"),
        "Title\n\nText\n\nSection\n\nSub"
    );
}

#[test]
fn unordered_lists_have_bullets() {
    // The list's 40px of padding is 5 columns; the marker hangs in it.
    assert_eq!(text("<ul><li>One<li>Two</ul>"), "   * One\n   * Two");
}

#[test]
fn ordered_lists_are_numbered_from_start() {
    assert_eq!(
        text(r#"<ol><li>a<li>b</ol><ol start="9"><li>c<li>d</ol>"#),
        "  1. a\n  2. b\n\n  9. c\n 10. d",
        "markers end where the item's text starts"
    );
}

#[test]
fn nested_lists_are_indented() {
    assert_eq!(
        text("<ul><li>Fruit<ul><li>Apple<li>Pear</ul></li><li>Veg</ul>"),
        "   * Fruit\n        o Apple\n        o Pear\n   * Veg"
    );
}

#[test]
fn list_items_wrap_under_their_text() {
    let page = render("<ul><li>one two three four five six</li></ul>", 16);
    assert_eq!(
        page.lines,
        ["   * one two", "     three four", "     five six"]
    );
}

#[test]
fn empty_list_items_still_show_their_marker() {
    assert_eq!(text("<ul><li></li><li>x</ul>"), "   *\n   * x");
}

#[test]
fn line_breaks() {
    assert_eq!(text("<p>a<br>b<br><br>c</p>"), "a\nb\n\nc");
}

#[test]
fn preformatted_text_keeps_its_spacing() {
    assert_eq!(
        text("<p>Code:</p><pre>fn main() {\n\tprintln!(\"hi\");\n}\n</pre><p>Done</p>"),
        "Code:\n\nfn main() {\n        println!(\"hi\");\n}\n\nDone"
    );
}

#[test]
fn preformatted_text_is_not_wrapped() {
    let long = "x".repeat(60);
    assert_eq!(text(&format!("<pre>{long}</pre>")), long);
}

#[test]
fn blockquotes_are_indented() {
    assert_eq!(
        text("<p>He said:</p><blockquote>Hello</blockquote>"),
        "He said:\n\n     Hello"
    );
}

#[test]
fn horizontal_rules_span_the_width() {
    let page = render("<p>a</p><hr><p>b</p>", 10);
    assert_eq!(page.lines, ["a", "", "──────────", "", "b"]);
}

#[test]
fn images_show_their_alt_text() {
    assert_eq!(
        text(r#"<p><img src="x.png" alt="A cat"> sleeping</p>"#),
        "A cat sleeping"
    );
}

#[test]
fn closed_details_show_only_the_summary() {
    assert_eq!(
        text("<details><summary>More</summary>Hidden</details>"),
        "More"
    );
    assert_eq!(
        text("<details open><summary>More</summary>Shown</details>"),
        "More\nShown"
    );
}

#[test]
fn table_cells_are_separated_by_spaces() {
    assert_eq!(
        text("<table><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table>"),
        "a b\nc d"
    );
}

#[test]
fn svg_is_skipped() {
    assert_eq!(
        text("<p>Icon:<svg><title>circle</title></svg> done</p>"),
        "Icon: done"
    );
}

#[test]
fn control_characters_are_removed() {
    // An escape sequence that would turn a terminal's text red.
    assert_eq!(text("<p>safe\u{1b}[31mtext</p>"), "safe[31mtext");
    assert_eq!(text("<pre>a\u{1b}[2Jb\r\n</pre>"), "a[2Jb");
}

#[test]
fn non_breaking_spaces_are_shown_as_spaces() {
    assert_eq!(text("<p>a&nbsp;b</p>"), "a b");
}

#[test]
fn no_blank_lines_at_the_start_or_end() {
    assert_eq!(text("<p></p><p>x</p><p></p>"), "x");
}

#[test]
fn wide_characters_wrap_by_display_width() {
    let page = render("<p>日本語のテキストです</p>", 10);
    assert_eq!(page.lines, ["日本語のテ", "キストです"]);
}

/// The text a link covers on screen: each of its spans, cut out of its row.
fn link_text(page: &Painted, link: usize) -> Vec<String> {
    page.list.links[link]
        .spans
        .iter()
        .map(|span| {
            let cells = page.grid.row(span.row);
            cells[span.start..span.end.min(cells.len())]
                .iter()
                .map(|cell| cell.symbol.as_str())
                .collect()
        })
        .collect()
}

#[test]
fn link_positions_cover_the_marker_and_text() {
    let page = render(r#"<p>See <a href="/a">the about page</a> now.</p>"#, 80);
    assert_eq!(link_text(&page, 0), ["[1]the about page"]);
    assert_eq!(page.list.links[0].spans[0].row, 0);
    assert_eq!(page.list.links[0].spans[0].start, 4);
}

#[test]
fn a_wrapped_link_has_one_span_per_line() {
    let page = render(
        r#"<p>Some text <a href="/a">a long link text</a> after</p>"#,
        18,
    );
    assert_eq!(page.lines, ["Some text [1]a", "long link text", "after"]);
    assert_eq!(link_text(&page, 0), ["[1]a", "long link text"]);
}

#[test]
fn link_positions_count_indents_and_wide_characters() {
    let page = render(r#"<ul><li>日本 <a href="/a">link</a></li></ul>"#, 80);
    assert_eq!(page.lines, ["   * 日本 [1]link"]);
    // The item's text starts at column 5, and "日本 " is 5 columns, so the
    // link starts at column 10.
    assert_eq!(page.list.links[0].spans[0].start, 10);
    assert_eq!(link_text(&page, 0), ["[1]link"]);
}

#[test]
fn links_containing_blocks_cover_every_block() {
    let page = render(
        r#"<a href="/story"><h3>Headline</h3><p>Summary text</p></a>"#,
        80,
    );
    assert_eq!(link_text(&page, 0), ["[1]Headline", "Summary text"]);
}

#[test]
fn several_links_on_one_line() {
    let page = render(r#"<a href="/1">one</a> | <a href="/2">two</a>"#, 80);
    assert_eq!(link_text(&page, 0), ["[1]one"]);
    assert_eq!(link_text(&page, 1), ["[2]two"]);
}

#[test]
fn links_in_preformatted_text() {
    let page = render("<pre>\tx <a href=\"/a\">y</a></pre>", 80);
    assert_eq!(page.lines, ["        x [1]y"]);
    assert_eq!(page.list.links[0].spans[0].start, 10);
}

#[test]
fn anchors_record_the_line_of_each_id() {
    let page = render(
        r#"<p id="intro">Intro</p><h2 id="history">History</h2>
           <p>Text with <span id="inline">an inline</span> id.</p>
           <a name="old-style"></a><p>Old</p>"#,
        80,
    );
    assert_eq!(
        page.lines,
        [
            "Intro",
            "",
            "History",
            "",
            "Text with an inline id.",
            "",
            "Old"
        ]
    );
    assert_eq!(page.list.anchors.get("intro"), Some(&0));
    assert_eq!(page.list.anchors.get("history"), Some(&2));
    assert_eq!(page.list.anchors.get("inline"), Some(&4));
    assert_eq!(page.list.anchors.get("old-style"), Some(&6));
    assert_eq!(page.list.anchors.get("missing"), None);
}

#[test]
fn an_id_in_the_middle_of_a_wrapped_paragraph_is_on_its_line() {
    let page = render(r#"<p>one two three four <b id="here">five</b> six</p>"#, 10);
    assert_eq!(page.lines, ["one two", "three four", "five six"]);
    assert_eq!(page.list.anchors.get("here"), Some(&2));
}

#[test]
fn the_first_element_with_an_id_wins() {
    let page = render(r#"<p id="x">one</p><p id="x">two</p>"#, 80);
    assert_eq!(page.list.anchors.get("x"), Some(&0));
}

// What the page's CSS changes. `display` and `white-space` come from the
// computed style, so the page's own rules apply, as in other browsers.

#[test]
fn css_display_none_hides_elements() {
    assert_eq!(
        text(
            "<style>.ad { display: none }</style><p>Text</p><div class=ad>Buy now</div><p>More</p>"
        ),
        "Text\n\nMore"
    );
}

#[test]
fn css_can_show_what_the_browser_hides() {
    // As in other browsers: hidden by default, but only by CSS.
    assert_eq!(
        text("<style>[hidden] { display: block }</style><p hidden>Shown</p>"),
        "Shown"
    );
    assert_eq!(
        text("<style>head, title { display: block }</style><title>Title</title><p>Body</p>"),
        "Title\n\nBody"
    );
}

#[test]
fn css_display_block_and_inline() {
    assert_eq!(
        text("<style>span { display: block }</style><p>a<span>b</span>c</p>"),
        "a\nb\nc"
    );
    assert_eq!(
        text("<style>p, div { display: inline }</style><p>One</p> <div>two</div>"),
        "One two"
    );
}

#[test]
fn inline_list_items_have_no_markers() {
    // A common navigation menu. The list itself is still indented by its
    // padding, as in browsers.
    assert_eq!(
        text(
            "<style>nav li { display: inline }</style>\
              <nav><ul><li>Home</li> <li>About</li> <li>Blog</li></ul></nav>"
        ),
        "     Home About Blog"
    );
}

#[test]
fn any_list_item_gets_a_marker() {
    assert_eq!(
        text(
            "<style>.item { display: list-item; margin-left: 2ch }</style>\
             <div class=item>One</div><div class=item>Two</div>"
        ),
        "* One\n* Two"
    );
    // With no room before the item, the marker is past the left edge of the
    // page, as in browsers.
    assert_eq!(
        text("<style>div { display: list-item }</style><div>One</div>"),
        "One"
    );
}

#[test]
fn css_table_cells_are_separated_by_spaces() {
    assert_eq!(
        text(
            "<style>.row { display: table-row } .cell { display: table-cell }</style>\
              <div class=row><div class=cell>a</div><div class=cell>b</div></div>\
              <div class=row><div class=cell>c</div><div class=cell>d</div></div>"
        ),
        "a b\nc d"
    );
}

#[test]
fn a_block_link_shows_its_number_on_its_own_line() {
    let page = render(
        "<p>Before</p><style>a { display: block }</style><a href=/x>Card</a>",
        40,
    );
    assert_eq!(page.lines, ["Before", "", "[1]Card"]);
    assert_eq!(page.list.links[0].spans[0].row, 2);
}

#[test]
fn a_link_holding_a_block_shows_its_number_on_the_first_line() {
    // Wikipedia's contents: `<a><div>Overview</div></a>`.
    let page = render(
        "<a href=/x><div><span style=display:none>1</span> <span>Overview</span></div></a>\
         <a href=/y><div><div>Deep</div><div>Two</div></div></a>",
        40,
    );
    assert_eq!(page.lines, ["[1]Overview", "[2]Deep", "Two"]);
    assert_eq!(page.list.links[1].spans[0].row, 1);
}

#[test]
fn empty_pseudo_elements_take_their_room_in_flex_containers() {
    // MDN's breadcrumb: a chevron drawn with a mask image, between items.
    let page = render(
        "<style>ol { display: flex; list-style: none; margin: 0; padding: 0 }\
         li { display: flex } li:not(:last-child)::after { content: \"\"; width: 1.25rem }\
         span::after { content: \"\"; width: 5rem }</style>\
         <ol><li><a href=/a>Web</a></li><li><a href=/b>HTML</a></li></ol>\
         <p><span>Inline</span>.</p>",
        40,
    );
    assert_eq!(page.lines, ["[1]Web   [2]HTML", "", "Inline."]);
}

#[test]
fn equal_gaps_make_equal_blank_lines() {
    // Half a line (8px) is a blank line wherever it falls, rather than
    // one or none as the rows round.
    assert_eq!(
        text(
            "<style>p { margin: 0 0 8px } div { padding-top: 8px }</style>\
             <p>A</p><p>B</p><p>C</p><div>D</div><p>E</p>"
        ),
        "A\n\nB\n\nC\n\n\nD\nE"
    );
    // Half a line above and below is one line, not two: below the text.
    assert_eq!(
        text("<div style='padding: 8px 0'>Boxed</div><p style='margin: 0'>After</p>"),
        "Boxed\n\nAfter"
    );
}

#[test]
fn emoji_images_are_shown_as_emoji() {
    // Discourse's emoji: an image marked `emoji`, with its shortcode as
    // `alt`. A custom one, or an image not marked as emoji, keeps its
    // `alt` text.
    let html = r#"<p>Thanks <img class="emoji" alt=":slight_smile:" src="/e.png" width="20" height="20">
        and <img class="emoji emoji-custom" alt=":ferris_happy:" src="/f.png">
        and <img alt=":smile:" src="/s.png"></p>"#;
    assert_eq!(text(html), "Thanks 🙂 and :ferris_happy: and :smile:");
    // In the viewer too, where images are shown: a character reads better
    // than a picture a cell or two wide.
    let images = layout::Images {
        shown: true,
        ..Default::default()
    };
    let page = render_with(html, 40, &images);
    assert!(
        page.lines[0].starts_with("Thanks 🙂 and"),
        "{:?}",
        page.lines
    );
    // GitHub's codes, and Unicode's names, as Discourse's newer codes are.
    let html = r#"<img class="emoji" alt=":+1:"><img class="emoji" alt=":grinning_face:">
        <img class="emoji" alt=":germany:"><img class="emoji" alt=":côte_d_ivoire:">"#;
    assert_eq!(text(html), "👍😀 🇩🇪🇨🇮");
}

#[test]
fn white_space_pre_in_css() {
    assert_eq!(
        text("<style>.code { white-space: pre }</style><div class=code>  a   b\n    c</div>"),
        "  a   b\n    c"
    );
}

#[test]
fn white_space_normal_on_pre_collapses() {
    assert_eq!(
        text("<style>pre { white-space: normal }</style><pre>  a   b\n  c</pre>"),
        "a b c"
    );
}

#[test]
fn white_space_pre_wrap_keeps_spaces_and_wraps() {
    let page = render(
        "<style>div { white-space: pre-wrap }</style><div>  one  two three four\nfive</div>",
        12,
    );
    assert_eq!(page.lines, ["  one  two", "three four", "five"]);
}

#[test]
fn white_space_pre_line_keeps_line_breaks_only() {
    assert_eq!(
        text("<style>div { white-space: pre-line }</style><div>one   two  \n   three</div>"),
        "one two\nthree"
    );
}

#[test]
fn white_space_nowrap_does_not_wrap() {
    let page = render(
        "<style>div { white-space: nowrap }</style><div>one   two three four five</div>",
        10,
    );
    assert_eq!(page.lines, ["one two three four five"]);
}

#[test]
fn white_space_is_inherited() {
    assert_eq!(
        text("<style>div { white-space: pre }</style><div><span>  a\n  b</span></div>"),
        "  a\n  b"
    );
}

#[test]
fn marks_go_beside_the_label_of_a_column_of_an_icon_and_a_label() {
    // As rustdoc's toolbar: each item an icon (an empty `::before`) above
    // its label. The link's number and the button's brackets go around the
    // label, not on lines of their own.
    let page = render(
        r#"<style>
             .item { display: flex; flex-direction: column; align-items: center; width: 80px }
             .item::before { content: ""; display: block; width: 18px; height: 16px }
           </style>
           <div style="display: flex">
             <a class="item" href="/search"><span>Search</span></a>
             <button class="item"><span>Summary</span></button>
           </div>"#,
        40,
    );
    let shown: Vec<&str> = page
        .lines
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect();
    assert_eq!(shown, ["[1]Search [Summary]"]);
}

#[test]
fn marks_go_beside_text_in_flex_links_and_buttons() {
    // Text straight in the container, and a `::before` with text first.
    let page = render(
        r#"<style>.f { display: flex } .f.t::before { content: "»" }</style>
           <p><a class=f href=/a>Plain</a></p>
           <p><a class="f t" href=/b><span>After</span></a></p>
           <p><button class=f>Go</button></p>"#,
        40,
    );
    let shown: Vec<&str> = page
        .lines
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(shown, ["[1]Plain", "[2]»After", "[Go]"]);
}

#[test]
fn a_buttons_brackets_pass_over_an_icon_above_its_text() {
    // MDN's compatibility table: each cell a button holding a column of an
    // icon (with text only for screen readers) above the version.
    let page = render(
        r#"<style>
             button { display: grid; width: 48px }
             .col { display: flex; flex-direction: column; align-items: center }
             abbr { display: inline-block; width: 16px; height: 16px }
             abbr span { display: none }
           </style>
           <button><div class=col><div><abbr><span>Full support</span></abbr></div><div>12</div></div></button>"#,
        40,
    );
    let shown: Vec<&str> = page
        .lines
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(shown, ["[12]"]);
}

#[test]
fn a_buttons_brackets_hug_text_with_spaces_around_it() {
    let page = render(
        "<style>button { display: grid; width: 48px }</style>\
         <button><div><div> </div><div>\n  <span> 12 </span>\n</div></div></button>",
        40,
    );
    let shown: Vec<&str> = page
        .lines
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(shown, ["[12]"]);
}
