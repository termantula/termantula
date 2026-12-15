use super::drawing::{busy_label, fit};
use super::*;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use url::Url;

/// A page with `count` paragraphs, "Line 1" to "Line <count>", one per line.
fn lines_page(count: usize) -> Page {
    let html: String = (1..=count)
        .map(|n| format!("<div>Line {n}</div>"))
        .collect();
    Page::from_html(&html, url(), engine::Viewport::default())
}

fn url() -> Url {
    Url::parse("https://example.com/page").expect("valid URL")
}

/// A viewer on `html`, in a 100x5 terminal (4 rows of text).
fn viewer(html: &str) -> Browser {
    Browser::new(
        Page::from_html(html, url(), engine::Viewport::default()),
        100,
        5,
        Background::Dark,
    )
}

fn press(viewer: &mut Browser, code: KeyCode) -> Action {
    viewer.key(KeyEvent::new(code, KeyModifiers::NONE))
}

/// Draws the viewer on a fake terminal and returns what is on it.
fn draw(viewer: &Browser) -> Buffer {
    let backend = TestBackend::new(viewer.width, viewer.height);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    terminal.draw(|frame| viewer.draw(frame)).expect("draw");
    terminal.backend().buffer().clone()
}

/// The screen as text, one string per row.
fn screen(viewer: &Browser) -> Vec<String> {
    let buffer = draw(viewer);
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect()
}

// Scrolling.

#[test]
fn shows_the_top_of_the_page_and_a_status_bar() {
    let viewer = Browser::new(lines_page(10), 100, 5, Background::Dark);
    let screen = screen(&viewer);

    assert_eq!(screen[..4], ["Line 1", "Line 2", "Line 3", "Line 4"]);
    assert!(
        screen[4].contains("https://example.com/page"),
        "{}",
        screen[4]
    );
    assert!(screen[4].contains("Top"), "{}", screen[4]);
}

#[test]
fn j_and_k_scroll_by_one_line() {
    let mut viewer = Browser::new(lines_page(10), 100, 5, Background::Dark);

    press(&mut viewer, KeyCode::Char('j'));
    press(&mut viewer, KeyCode::Down);
    assert_eq!(screen(&viewer)[0], "Line 3");

    press(&mut viewer, KeyCode::Char('k'));
    assert_eq!(screen(&viewer)[0], "Line 2");
}

#[test]
fn scrolling_stops_at_the_ends() {
    let mut viewer = Browser::new(lines_page(10), 100, 5, Background::Dark);

    press(&mut viewer, KeyCode::Up);
    assert_eq!(viewer.tabs[viewer.active].scroll, 0);

    // 10 lines on 4 rows: the furthest we can go shows lines 7 to 10.
    for _ in 0..20 {
        press(&mut viewer, KeyCode::Char('j'));
    }
    let screen = screen(&viewer);
    assert_eq!(screen[..4], ["Line 7", "Line 8", "Line 9", "Line 10"]);
    assert!(screen[4].contains("Bot"), "{}", screen[4]);
}

#[test]
fn space_and_b_move_by_a_page() {
    let mut viewer = Browser::new(lines_page(20), 100, 5, Background::Dark);

    // A page is 4 rows less 1 line of overlap.
    press(&mut viewer, KeyCode::Char(' '));
    assert_eq!(screen(&viewer)[0], "Line 4");
    press(&mut viewer, KeyCode::PageDown);
    assert_eq!(screen(&viewer)[0], "Line 7");
    press(&mut viewer, KeyCode::Char('b'));
    assert_eq!(screen(&viewer)[0], "Line 4");
}

#[test]
fn home_and_end_jump_to_the_ends() {
    let mut viewer = Browser::new(lines_page(20), 100, 5, Background::Dark);

    press(&mut viewer, KeyCode::End);
    assert_eq!(screen(&viewer)[3], "Line 20");
    press(&mut viewer, KeyCode::Home);
    assert_eq!(screen(&viewer)[0], "Line 1");
    press(&mut viewer, KeyCode::Char('G'));
    assert_eq!(screen(&viewer)[3], "Line 20");
}

#[test]
fn short_pages_do_not_scroll() {
    let mut viewer = Browser::new(lines_page(2), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::Char(' '));
    assert_eq!(viewer.tabs[viewer.active].scroll, 0);
    assert!(screen(&viewer)[4].contains("All"));
}

#[test]
fn q_escape_and_ctrl_c_quit() {
    let mut viewer = Browser::new(lines_page(2), 100, 5, Background::Dark);
    assert_eq!(press(&mut viewer, KeyCode::Char('j')), Action::Continue);
    assert_eq!(press(&mut viewer, KeyCode::Char('q')), Action::Quit);
    assert_eq!(press(&mut viewer, KeyCode::Esc), Action::Quit);
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(viewer.key(ctrl_c), Action::Quit);
}

#[test]
fn resizing_rewraps_the_text() {
    let document = Page::from_html(
        "<p>one two three four five six seven eight</p>",
        url(),
        engine::Viewport::default(),
    );
    let mut viewer = Browser::new(document, 40, 5, Background::Dark);
    assert_eq!(
        screen(&viewer)[0],
        "one two three four five six seven eight"
    );

    viewer.resize(15, 5);
    assert_eq!(
        screen(&viewer)[..3],
        ["one two three", "four five six", "seven eight"]
    );
}

#[test]
fn resizing_at_the_bottom_stays_at_the_bottom() {
    let mut viewer = Browser::new(lines_page(20), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::End);

    viewer.resize(100, 8);
    assert_eq!(screen(&viewer)[6], "Line 20");
    viewer.resize(100, 4);
    assert_eq!(screen(&viewer)[2], "Line 20");
}

#[test]
fn wide_characters_are_drawn_in_two_cells() {
    let document = Page::from_html("<p>日本語 text</p>", url(), engine::Viewport::default());
    let viewer = Browser::new(document, 20, 3, Background::Dark);
    // Each character takes two cells; the second shows as a blank here.
    // So "語" is followed by its blank cell and then the real space.
    assert_eq!(screen(&viewer)[0], "日 本 語  text");
}

// Links.

const LINKS: &str = r#"<p>Go <a href="/one">one</a> or <a href="two">two</a>.</p>"#;

#[test]
fn links_are_highlighted() {
    let viewer = viewer(LINKS);
    let buffer = draw(&viewer);
    // "Go [1]one or [2]two.": the link starts at column 3. Links are
    // coloured and underlined, by the default stylesheet.
    let link = |x: u16| {
        let style = buffer[(x, 0)].style();
        style.fg.is_some() && style.add_modifier.contains(Modifier::UNDERLINED)
    };
    assert!(!link(2));
    assert!(link(3) && link(8));
    assert!(!link(9));
}

#[test]
fn page_styles_are_drawn() {
    let viewer = viewer(
        "<style>em { color: #ff8800 }</style>\
             <p>a <b>bold</b> <em>orange</em> 日本<s>語x</s></p>",
    );
    let buffer = draw(&viewer);
    let style = |x: u16| buffer[(x, 0)].style();
    // "a bold orange 日本語x"
    assert!(!style(1).add_modifier.contains(Modifier::BOLD));
    assert!(style(2).add_modifier.contains(Modifier::BOLD));
    assert!(style(5).add_modifier.contains(Modifier::BOLD));
    assert!(!style(6).add_modifier.contains(Modifier::BOLD));
    assert_eq!(style(7).fg, Some(ratatui::style::Color::Rgb(0xff, 0x88, 0)));
    assert!(style(7).add_modifier.contains(Modifier::ITALIC));
    // 日本 takes columns 14 to 17, 語 18 and 19, x 20.
    assert!(!style(17).add_modifier.contains(Modifier::CROSSED_OUT));
    assert!(style(18).add_modifier.contains(Modifier::CROSSED_OUT));
    assert!(style(20).add_modifier.contains(Modifier::CROSSED_OUT));
    assert!(!style(21).add_modifier.contains(Modifier::CROSSED_OUT));
}

#[test]
fn a_256_colour_terminal_gets_the_nearest_colours() {
    let mut viewer = viewer(
        "<style>em { color: #ff8800 } code { background: #333366 }</style>\
             <p>a <em>orange</em> <code>x</code></p>",
    );
    viewer.set_color_depth(ColorDepth::Palette256);
    let buffer = draw(&viewer);
    let style = |x: u16| buffer[(x, 0)].style();
    // #ff8800 is nearest (255, 135, 0), 208 in the palette.
    assert_eq!(style(2).fg, Some(ratatui::style::Color::Indexed(208)));
    assert!(style(2).add_modifier.contains(Modifier::ITALIC));
    // Backgrounds and the status bar too: no 24-bit colour is left.
    let rgb = buffer
        .content
        .iter()
        .filter(|cell| {
            [cell.fg, cell.bg]
                .iter()
                .any(|c| matches!(c, ratatui::style::Color::Rgb(..)))
        })
        .count();
    assert_eq!(rgb, 0);
    assert!(matches!(
        style(9).bg,
        Some(ratatui::style::Color::Indexed(_))
    ));
}

#[test]
fn top_headings_are_underlined_and_bold() {
    let viewer = viewer("<h1>Title</h1><h3>Small</h3>");
    let buffer = draw(&viewer);
    assert_eq!(screen(&viewer)[..3], ["Title", "", "Small"]);
    let title = buffer[(0, 0)].style().add_modifier;
    assert!(title.contains(Modifier::BOLD | Modifier::UNDERLINED));
    let small = buffer[(0, 2)].style().add_modifier;
    assert!(small.contains(Modifier::BOLD));
    assert!(!small.contains(Modifier::UNDERLINED));
}

#[test]
fn block_backgrounds_fill_the_row() {
    let viewer = viewer(
        "<div style='background: #003366; color: #001122; width: 80px'>Box</div>\
             <div>Plain</div>",
    );
    let buffer = draw(&viewer);
    // The box is 10 columns wide: every cell of it has the background,
    // the text too, and nothing past it does.
    let background = buffer[(0, 0)].style().bg;
    assert!(background.is_some());
    assert_eq!(buffer[(9, 0)].style().bg, background);
    assert_ne!(buffer[(10, 0)].style().bg, background);
    assert_ne!(buffer[(0, 1)].style().bg, background);
    // The dark text is made readable on it.
    assert_ne!(
        buffer[(0, 0)].style().fg,
        Some(ratatui::style::Color::Rgb(0x00, 0x11, 0x22))
    );
}

#[test]
fn panels_in_the_page_colour_are_not_drawn() {
    use ratatui::style::Color;
    // A white content panel on a white page, as on many sites. The
    // terminal's background stands in for the page's, so the panel
    // has none.
    let viewer = viewer(
        "<style>body { background: white } main { background: #fff }</style>\
             <main>Article</main>",
    );
    let buffer = draw(&viewer);
    // Cells with no background of their own say `Reset`.
    let drawn = |x: u16| matches!(buffer[(x, 0)].style().bg, Some(Color::Rgb(..)));
    assert_eq!(buffer[(0, 0)].symbol(), "A");
    assert!(!drawn(0));
    assert!(!drawn(20));
}

#[test]
fn the_selected_link_keeps_its_own_style_too() {
    let mut viewer = viewer(LINKS);
    press(&mut viewer, KeyCode::Tab);
    let buffer = draw(&viewer);
    let style = buffer[(4, 0)].style();
    assert!(style.add_modifier.contains(Modifier::REVERSED));
    assert!(style.add_modifier.contains(Modifier::UNDERLINED));
    assert!(style.fg.is_some());
    // The other link is not selected.
    assert!(
        !buffer[(13, 0)]
            .style()
            .add_modifier
            .contains(Modifier::REVERSED)
    );
}

#[test]
fn tab_selects_links_in_turn_and_wraps_around() {
    let mut viewer = viewer(LINKS);
    assert_eq!(viewer.tabs[viewer.active].selected, None);

    press(&mut viewer, KeyCode::Tab);
    assert_eq!(viewer.tabs[viewer.active].selected, Some(0));
    press(&mut viewer, KeyCode::Tab);
    assert_eq!(viewer.tabs[viewer.active].selected, Some(1));
    press(&mut viewer, KeyCode::Tab);
    assert_eq!(viewer.tabs[viewer.active].selected, Some(0));
    press(&mut viewer, KeyCode::BackTab);
    assert_eq!(viewer.tabs[viewer.active].selected, Some(1));
}

#[test]
fn the_selected_link_is_shown_reversed_with_its_address() {
    let mut viewer = viewer(LINKS);
    press(&mut viewer, KeyCode::Tab);
    press(&mut viewer, KeyCode::Tab);

    let buffer = draw(&viewer);
    // "[2]two" starts at column 13.
    assert!(
        buffer[(13, 0)]
            .style()
            .add_modifier
            .contains(Modifier::REVERSED)
    );
    assert!(
        !buffer[(3, 0)]
            .style()
            .add_modifier
            .contains(Modifier::REVERSED)
    );
    assert!(screen(&viewer)[4].contains("https://example.com/two"));
}

#[test]
fn tab_starts_from_the_first_link_on_screen_and_scrolls_to_links() {
    let html: String = (1..=20)
        .map(|n| format!(r#"<div><a href="/{n}">Link {n}</a></div>"#))
        .collect();
    let mut viewer = viewer(&html);

    press(&mut viewer, KeyCode::End);
    press(&mut viewer, KeyCode::Tab);
    // Lines 17 to 20 are on screen, so Tab picks link 17.
    assert_eq!(viewer.tabs[viewer.active].selected, Some(16));

    // Going past the last link wraps to the first and scrolls up to it.
    for _ in 0..4 {
        press(&mut viewer, KeyCode::Tab);
    }
    assert_eq!(viewer.tabs[viewer.active].selected, Some(0));
    assert_eq!(viewer.tabs[viewer.active].scroll, 0);
}

#[test]
fn enter_follows_the_selected_link() {
    let mut viewer = viewer(LINKS);
    assert_eq!(press(&mut viewer, KeyCode::Enter), Action::Continue);
    assert!(viewer.message.is_some(), "explains how to select a link");

    press(&mut viewer, KeyCode::Tab);
    assert_eq!(
        press(&mut viewer, KeyCode::Enter),
        Action::Load(Request {
            address: "https://example.com/one".to_string(),
            post: None,
            initiator: engine::Initiator::Page(url()),
            kind: LoadKind::New
        })
    );
}

#[test]
fn backspace_goes_back_to_the_previous_page_and_place() {
    let mut viewer = Browser::new(lines_page(20), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::Char(' '));
    let other = Url::parse("https://example.com/other").expect("valid URL");
    viewer.loaded(
        LoadKind::New,
        Page::from_html("<p>Other page</p>", other, engine::Viewport::default()),
    );
    assert_eq!(screen(&viewer)[0], "Other page");

    press(&mut viewer, KeyCode::Backspace);
    assert_eq!(screen(&viewer)[0], "Line 4");
    assert_eq!(viewer.tabs[viewer.active].url, url());

    press(&mut viewer, KeyCode::Backspace);
    assert!(viewer.message.is_some(), "nothing more to go back to");
}

/// Opens a page with one paragraph saying `text`, at `path`.
fn open(viewer: &mut Browser, path: &str, text: &str) {
    let url = Url::parse("https://example.com")
        .and_then(|base| base.join(path))
        .expect("valid URL");
    viewer.loaded(
        LoadKind::New,
        Page::from_html(&format!("<p>{text}</p>"), url, engine::Viewport::default()),
    );
}

#[test]
fn h_and_l_go_back_and_forward() {
    let mut viewer = Browser::new(lines_page(20), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::Char(' '));
    open(&mut viewer, "/other", "Other page");

    press(&mut viewer, KeyCode::Char('H'));
    assert_eq!(screen(&viewer)[0], "Line 4", "back where we were");
    press(&mut viewer, KeyCode::Char('L'));
    assert_eq!(screen(&viewer)[0], "Other page");
    assert_eq!(viewer.tabs[viewer.active].url.path(), "/other");

    press(&mut viewer, KeyCode::Char('L'));
    assert!(screen(&viewer)[4].contains("Nothing to go forward to"));
}

#[test]
fn following_a_link_after_going_back_drops_the_pages_ahead() {
    let mut viewer = Browser::new(lines_page(2), 100, 5, Background::Dark);
    open(&mut viewer, "/b", "Page b");
    press(&mut viewer, KeyCode::Char('H'));
    open(&mut viewer, "/c", "Page c");
    press(&mut viewer, KeyCode::Char('L'));
    assert!(screen(&viewer)[4].contains("Nothing to go forward to"));
    press(&mut viewer, KeyCode::Char('H'));
    assert_eq!(screen(&viewer)[0], "Line 1");
}

#[test]
fn pages_no_longer_kept_are_loaded_again() {
    let mut viewer = Browser::new(lines_page(20), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::Char(' '));
    // More pages than the history keeps: the first one is dropped.
    for n in 1..=crate::history::KEPT_PAGES {
        open(&mut viewer, &format!("/{n}"), &format!("Page {n}"));
    }
    for _ in 1..crate::history::KEPT_PAGES {
        assert_eq!(press(&mut viewer, KeyCode::Char('H')), Action::Continue);
    }
    assert_eq!(screen(&viewer)[0], "Page 1");

    let Action::Load(request) = press(&mut viewer, KeyCode::Char('H')) else {
        panic!("the first page should be loaded again");
    };
    assert_eq!(request.address, url().to_string());
    assert_eq!(screen(&viewer)[0], "Page 1", "nothing moves until it loads");

    viewer.loaded(request.kind, lines_page(20));
    assert_eq!(screen(&viewer)[0], "Line 4", "back where we were");
    press(&mut viewer, KeyCode::Char('L'));
    assert_eq!(screen(&viewer)[0], "Page 1");
}

fn type_text(viewer: &mut Browser, text: &str) {
    for c in text.chars() {
        press(viewer, KeyCode::Char(c));
    }
}

#[test]
fn o_opens_the_url_bar_and_enter_loads_the_address() {
    let mut viewer = Browser::new(lines_page(20), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::Char('o'));
    // Keys now type into the URL bar instead of scrolling.
    type_text(&mut viewer, "jk example.com/a");
    for _ in 0..3 {
        press(&mut viewer, KeyCode::Home);
        press(&mut viewer, KeyCode::Delete);
    }
    assert_eq!(screen(&viewer)[0], "Line 1");
    assert_eq!(screen(&viewer)[4], "Open: example.com/a");

    assert_eq!(
        press(&mut viewer, KeyCode::Enter),
        Action::Load(Request {
            address: "https://example.com/a".to_string(),
            post: None,
            initiator: engine::Initiator::User,
            kind: LoadKind::New
        })
    );
    assert!(screen(&viewer)[4].contains("tab/enter links"), "closed");
}

#[test]
fn text_in_the_url_bar_that_is_not_an_address_is_searched_for() {
    let mut viewer = Browser::new(lines_page(2), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::Char('o'));
    type_text(&mut viewer, "tarantula moulting");
    assert_eq!(
        press(&mut viewer, KeyCode::Enter),
        Action::Load(Request {
            address: "https://lite.duckduckgo.com/lite/?q=tarantula+moulting".to_string(),
            post: None,
            initiator: engine::Initiator::User,
            kind: LoadKind::New
        })
    );

    viewer.set_search_url("https://search.example/?q=%s".to_string());
    press(&mut viewer, KeyCode::Char('t'));
    type_text(&mut viewer, "spiders");
    assert_eq!(
        press(&mut viewer, KeyCode::Enter),
        Action::Load(Request {
            address: "https://search.example/?q=spiders".to_string(),
            post: None,
            initiator: engine::Initiator::User,
            kind: LoadKind::NewTab
        })
    );
}

#[test]
fn shift_o_edits_the_current_address() {
    let mut viewer = Browser::new(lines_page(2), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::Char('O'));
    assert_eq!(screen(&viewer)[4], "Open: https://example.com/page");
    press(&mut viewer, KeyCode::Backspace);
    type_text(&mut viewer, "s");
    assert_eq!(
        press(&mut viewer, KeyCode::Enter),
        Action::Load(Request {
            address: "https://example.com/pags".to_string(),
            post: None,
            initiator: engine::Initiator::User,
            kind: LoadKind::New
        })
    );
}

#[test]
fn esc_closes_the_url_bar_without_quitting() {
    let mut viewer = Browser::new(lines_page(2), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::Char('o'));
    type_text(&mut viewer, "example.com");
    assert_eq!(press(&mut viewer, KeyCode::Esc), Action::Continue);
    assert!(screen(&viewer)[4].contains("https://example.com/page"));
    // An empty address does nothing either.
    press(&mut viewer, KeyCode::Char('o'));
    assert_eq!(press(&mut viewer, KeyCode::Enter), Action::Continue);
    assert_eq!(press(&mut viewer, KeyCode::Char('q')), Action::Quit);
}

#[test]
fn a_narrow_status_bar_shows_the_address_instead_of_the_keys() {
    let viewer = Browser::new(lines_page(2), 40, 5, Background::Dark);
    assert_eq!(
        screen(&viewer)[4],
        " https://example.com/page           All"
    );
}

/// Opens a page titled `title` in a new tab, with lines "Line 1" to
/// "Line <count>".
fn open_tab(viewer: &mut Browser, title: &str, count: usize) {
    let mut html = format!("<title>{title}</title>");
    html += &(1..=count)
        .map(|n| format!("<div>{title} {n}</div>"))
        .collect::<String>();
    viewer.loaded(
        LoadKind::NewTab,
        Page::from_html(&html, url(), engine::Viewport::default()),
    );
}

#[test]
fn closing_a_tab_ends_its_pages_threads() {
    let mut viewer = viewer("<p>First</p>");
    open_tab(&mut viewer, "Second", 1);
    open(&mut viewer, "/b", "Page b");
    // The first tab's page, and the second's two: one on screen, one
    // kept for Back.
    assert_eq!(viewer.spawner.running(), 3);
    press(&mut viewer, KeyCode::Char('x'));
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while viewer.spawner.running() > 1 {
        assert!(
            std::time::Instant::now() < deadline,
            "threads still running"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn busy_pages_are_shown_after_half_a_second() {
    assert_eq!(busy_label(None), "");
    assert_eq!(busy_label(Some(Duration::from_millis(400))), "");
    assert_eq!(busy_label(Some(Duration::from_millis(600))), "Busy  ");
    assert_eq!(busy_label(Some(Duration::from_millis(3200))), "Busy 3s  ");
}

#[test]
fn t_opens_an_address_in_a_new_tab() {
    let mut viewer = Browser::new(lines_page(2), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::Char('t'));
    type_text(&mut viewer, "example.com");
    assert_eq!(screen(&viewer)[4], "Open in new tab: example.com");
    assert_eq!(
        press(&mut viewer, KeyCode::Enter),
        Action::Load(Request {
            address: "https://example.com".to_string(),
            post: None,
            initiator: engine::Initiator::User,
            kind: LoadKind::NewTab
        })
    );
}

#[test]
fn new_tabs_show_a_tab_bar_and_keep_their_own_history() {
    let mut viewer = Browser::new(lines_page(20), 100, 6, Background::Dark);
    press(&mut viewer, KeyCode::Char('j'));
    open_tab(&mut viewer, "Second", 20);

    let rows = screen(&viewer);
    // The tab bar shares the width: 50 columns each. The page loses a
    // row to it.
    assert_eq!(&rows[0][..50].trim_end(), &" 1 https://example.com/page");
    assert_eq!(rows[0][50..].trim_end(), " 2 Second");
    assert_eq!(rows[1..5], ["Second 1", "Second 2", "Second 3", "Second 4"]);
    // The new tab has a history of its own.
    press(&mut viewer, KeyCode::Char('H'));
    assert!(screen(&viewer)[5].contains("Nothing to go back to"));
}

#[test]
fn gt_and_shift_gt_switch_tabs_and_each_keeps_its_place() {
    let mut viewer = Browser::new(lines_page(20), 100, 6, Background::Dark);
    press(&mut viewer, KeyCode::Char('j'));
    open_tab(&mut viewer, "Second", 2);
    open_tab(&mut viewer, "Third", 2);
    assert_eq!(viewer.active, 2);

    press(&mut viewer, KeyCode::Char('g'));
    press(&mut viewer, KeyCode::Char('t'));
    assert_eq!(viewer.active, 0, "wraps around to the first");
    // The first tab is still scrolled one line down.
    assert_eq!(screen(&viewer)[1], "Line 2");

    press(&mut viewer, KeyCode::Char('g'));
    press(&mut viewer, KeyCode::Char('T'));
    assert_eq!(viewer.active, 2, "and back to the last");
    assert_eq!(screen(&viewer)[1], "Third 1");
}

#[test]
fn new_tabs_open_after_the_one_on_screen() {
    let mut viewer = Browser::new(lines_page(2), 100, 6, Background::Dark);
    open_tab(&mut viewer, "Second", 2);
    press(&mut viewer, KeyCode::Char('g'));
    press(&mut viewer, KeyCode::Char('t'));
    open_tab(&mut viewer, "Between", 2);
    assert_eq!(viewer.active, 1);
    let titles: Vec<String> = viewer.tabs.iter().map(Tab::title).collect();
    assert_eq!(titles, ["https://example.com/page", "Between", "Second"]);
}

#[test]
fn x_closes_a_tab_but_not_the_last() {
    let mut viewer = Browser::new(lines_page(20), 100, 6, Background::Dark);
    open_tab(&mut viewer, "Second", 2);
    press(&mut viewer, KeyCode::Char('x'));
    assert_eq!(viewer.tabs.len(), 1);
    // The tab bar is gone and the page has its row back.
    assert_eq!(
        screen(&viewer)[..5],
        ["Line 1", "Line 2", "Line 3", "Line 4", "Line 5"]
    );

    press(&mut viewer, KeyCode::Char('x'));
    assert_eq!(viewer.tabs.len(), 1);
    assert!(screen(&viewer)[5].contains("last tab"));
}

#[test]
fn closing_the_last_tab_in_the_bar_shows_the_one_before() {
    let mut viewer = Browser::new(lines_page(2), 100, 6, Background::Dark);
    open_tab(&mut viewer, "Second", 2);
    open_tab(&mut viewer, "Third", 2);
    press(&mut viewer, KeyCode::Char('x'));
    assert_eq!(viewer.active, 1);
    assert_eq!(screen(&viewer)[1], "Second 1");
}

#[test]
fn shift_t_opens_the_selected_link_in_a_new_tab() {
    let mut viewer = viewer(LINKS);
    press(&mut viewer, KeyCode::Char('T'));
    assert!(screen(&viewer)[4].contains("Press Tab to select a link"));

    press(&mut viewer, KeyCode::Tab);
    let new_tab = Action::Load(Request {
        address: "https://example.com/one".to_string(),
        post: None,
        initiator: engine::Initiator::Page(url()),
        kind: LoadKind::NewTab,
    });
    assert_eq!(press(&mut viewer, KeyCode::Char('T')), new_tab);
    // Shift-Enter too, in terminals that report it.
    let shift_enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT);
    assert_eq!(viewer.key(shift_enter), new_tab);
}

#[test]
fn gg_goes_to_the_top_and_g_with_another_key_does_nothing() {
    let mut viewer = Browser::new(lines_page(20), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::End);
    press(&mut viewer, KeyCode::Char('g'));
    press(&mut viewer, KeyCode::Char('g'));
    assert_eq!(screen(&viewer)[0], "Line 1");

    press(&mut viewer, KeyCode::Char('g'));
    press(&mut viewer, KeyCode::Char('j'));
    assert_eq!(screen(&viewer)[0], "Line 1", "the j only cancels the g");
    press(&mut viewer, KeyCode::Char('j'));
    assert_eq!(screen(&viewer)[0], "Line 2");
}

#[test]
fn long_tab_titles_are_cut_to_fit() {
    assert_eq!(fit(" 1 Title ", 12), " 1 Title    ");
    assert_eq!(fit(" 1 A long title ", 10), " 1 A lon… ");
    // 日本語 takes 6 columns: only 日 fits before the `…` and its space.
    // (That is 7 columns, padded to 8.)
    assert_eq!(fit(" 1 日本語 ", 8), " 1 日…  ");
    assert_eq!(fit(" 1 Title ", 0), "");
}

#[test]
fn f_labels_the_links_and_typing_a_label_follows_it() {
    let mut viewer = viewer(LINKS);
    press(&mut viewer, KeyCode::Char('f'));
    // "Go [1]one or [2]two.": the labels cover the start of each link.
    assert_eq!(screen(&viewer)[0], "Go S1]one or A2]two.");
    assert!(screen(&viewer)[4].starts_with(" Follow link: "));
    let buffer = draw(&viewer);
    assert_eq!(
        buffer[(3, 0)].style().bg,
        Some(ratatui::style::Color::Yellow)
    );

    assert_eq!(
        press(&mut viewer, KeyCode::Char('a')),
        Action::Load(Request {
            address: "https://example.com/two".to_string(),
            post: None,
            initiator: engine::Initiator::Page(url()),
            kind: LoadKind::New
        })
    );
    // The link is selected, so coming back to the page selects it again.
    assert_eq!(viewer.tabs[viewer.active].selected, Some(1));
    assert_eq!(screen(&viewer)[0], "Go [1]one or [2]two.", "labels gone");
}

#[test]
fn shift_f_follows_a_hint_in_a_new_tab() {
    let mut viewer = viewer(LINKS);
    press(&mut viewer, KeyCode::Char('F'));
    assert!(screen(&viewer)[4].starts_with(" Open link in new tab: "));
    assert_eq!(
        press(&mut viewer, KeyCode::Char('S')),
        Action::Load(Request {
            address: "https://example.com/one".to_string(),
            post: None,
            initiator: engine::Initiator::Page(url()),
            kind: LoadKind::NewTab
        })
    );
}

#[test]
fn esc_puts_the_hints_away_and_other_letters_are_ignored() {
    let mut viewer = viewer(LINKS);
    press(&mut viewer, KeyCode::Char('f'));
    assert_eq!(press(&mut viewer, KeyCode::Char('q')), Action::Continue);
    assert_eq!(press(&mut viewer, KeyCode::Esc), Action::Continue);
    assert_eq!(screen(&viewer)[0], "Go [1]one or [2]two.");
    assert_eq!(press(&mut viewer, KeyCode::Char('q')), Action::Quit);
}

#[test]
fn only_links_on_screen_get_hints() {
    let html: String = (1..=20)
        .map(|n| format!(r#"<div><a href="/{n}">Link {n}</a></div>"#))
        .collect();
    let mut viewer = viewer(&html);
    press(&mut viewer, KeyCode::End);
    press(&mut viewer, KeyCode::Char('f'));
    // Links 17 to 20 are on screen: 4 one-letter labels.
    assert_eq!(screen(&viewer)[0], "S17]Link 17");
    assert_eq!(screen(&viewer)[3], "F20]Link 20");
    assert_eq!(
        press(&mut viewer, KeyCode::Char('d')),
        Action::Load(Request {
            address: "https://example.com/19".to_string(),
            post: None,
            initiator: engine::Initiator::Page(url()),
            kind: LoadKind::New
        })
    );

    let mut viewer = Browser::new(lines_page(2), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::Char('f'));
    assert!(screen(&viewer)[4].contains("No links on screen"));
}

/// Searches for `query` with `/`.
fn search(viewer: &mut Browser, query: &str) {
    press(viewer, KeyCode::Char('/'));
    type_text(viewer, query);
    press(viewer, KeyCode::Enter);
}

#[test]
fn slash_finds_text_and_n_moves_between_matches() {
    use ratatui::style::Color;
    let mut viewer = Browser::new(lines_page(20), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::Char('/'));
    type_text(&mut viewer, "line 1");
    assert!(screen(&viewer)[4].starts_with("/line 1"));
    press(&mut viewer, KeyCode::Enter);

    // "Line 1" and "Line 10" to "Line 19": lower case ignores case.
    assert!(screen(&viewer)[4].contains("Match 1 of 11"));
    let buffer = draw(&viewer);
    assert_eq!(buffer[(0, 0)].style().bg, Some(Color::Yellow));
    assert_eq!(buffer[(5, 0)].style().bg, Some(Color::Yellow));
    assert_ne!(buffer[(6, 0)].style().bg, Some(Color::Yellow));

    // n goes to "Line 10", scrolling it on screen two lines down.
    press(&mut viewer, KeyCode::Char('n'));
    assert!(screen(&viewer)[4].contains("Match 2 of 11"));
    assert_eq!(screen(&viewer)[2], "Line 10");
    let buffer = draw(&viewer);
    assert_eq!(buffer[(0, 2)].style().bg, Some(Color::Yellow));
    // The other matches on screen are reversed.
    let reversed = |row: u16| {
        buffer[(0, row)]
            .style()
            .add_modifier
            .contains(Modifier::REVERSED)
    };
    assert!(reversed(3), "Line 11");
    assert!(!reversed(1), "Line 9 is not a match");

    // N goes back, and past the first wraps around to the last.
    press(&mut viewer, KeyCode::Char('N'));
    assert!(screen(&viewer)[4].contains("Match 1 of 11"));
    assert_eq!(screen(&viewer)[0], "Line 1");
    press(&mut viewer, KeyCode::Char('N'));
    assert!(screen(&viewer)[4].contains("Match 11 of 11 (wrapped around)"));
    assert!(screen(&viewer).iter().any(|row| row == "Line 19"));
}

#[test]
fn search_starts_from_the_top_of_the_screen() {
    let mut viewer = Browser::new(lines_page(20), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::Char(' '));
    press(&mut viewer, KeyCode::Char(' '));
    // Lines 7 to 10 are on screen: the first match from there is 10.
    search(&mut viewer, "Line 1");
    assert!(screen(&viewer)[4].contains("Match 2 of 11"));
    // "LINE" has capitals, so it matches case exactly: the page says "Line".
    search(&mut viewer, "LINE");
    assert!(screen(&viewer)[4].contains("Not found: LINE"));
}

#[test]
fn an_empty_search_repeats_the_last_one() {
    let mut viewer = Browser::new(lines_page(20), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::Char('n'));
    assert!(screen(&viewer)[4].contains("Press / to search"));
    search(&mut viewer, "line 2");
    press(&mut viewer, KeyCode::End);
    search(&mut viewer, "");
    // From the bottom (lines 17 to 20 on screen), "Line 20" is next.
    assert!(screen(&viewer)[4].contains("Match 2 of 2"));
}

#[test]
fn a_new_page_forgets_the_search() {
    let mut viewer = Browser::new(lines_page(20), 100, 5, Background::Dark);
    search(&mut viewer, "line");
    open(&mut viewer, "/other", "Other line");
    press(&mut viewer, KeyCode::Char('n'));
    assert!(screen(&viewer)[4].contains("Press / to search"));
}

#[test]
fn links_within_the_page_scroll_without_loading() {
    let mut html = r##"<p><a href="#end">Skip to the end</a></p>"##.to_string();
    html += &(1..=20)
        .map(|n| format!("<div>Line {n}</div>"))
        .collect::<String>();
    html += r#"<p id="end">The end</p>"#;
    let mut viewer = viewer(&html);

    press(&mut viewer, KeyCode::Tab);
    assert_eq!(press(&mut viewer, KeyCode::Enter), Action::Continue);
    assert!(screen(&viewer).iter().any(|row| row == "The end"));

    // Backspace returns to the link.
    press(&mut viewer, KeyCode::Backspace);
    assert_eq!(viewer.tabs[viewer.active].scroll, 0);
    assert_eq!(viewer.tabs[viewer.active].selected, Some(0));

    // And forward goes to the end again.
    press(&mut viewer, KeyCode::Char('L'));
    assert!(screen(&viewer).iter().any(|row| row == "The end"));
    assert_eq!(viewer.tabs[viewer.active].url.fragment(), Some("end"));
}

#[test]
fn opening_a_page_clears_the_loading_message() {
    let mut viewer = Browser::new(lines_page(2), 100, 5, Background::Dark);
    viewer.set_message("Loading ...".to_string());
    let other = Url::parse("https://example.com/other").expect("valid URL");
    viewer.loaded(
        LoadKind::New,
        Page::from_html("<p>Other</p>", other, engine::Viewport::default()),
    );
    assert!(
        !screen(&viewer)[4].contains("Loading"),
        "{}",
        screen(&viewer)[4]
    );
}

#[test]
fn opening_a_url_with_a_fragment_scrolls_to_it() {
    let mut viewer = Browser::new(lines_page(2), 100, 5, Background::Dark);
    let mut html: String = (1..=20).map(|n| format!("<div>Line {n}</div>")).collect();
    html += r#"<h2 id="notes">Notes</h2>"#;
    let target = Url::parse("https://example.com/other#notes").expect("valid URL");
    viewer.loaded(
        LoadKind::New,
        Page::from_html(&html, target, engine::Viewport::default()),
    );
    assert!(screen(&viewer).iter().any(|row| row == "Notes"));
}

#[test]
fn fragments_with_non_ascii_ids_are_found() {
    // Wikipedia section ids can contain characters like "–", which the
    // URL holds percent-encoded.
    let mut html: String = (1..=20).map(|n| format!("<div>Line {n}</div>")).collect();
    html += r#"<h3 id="2006–2009:_Early_years">Early years</h3>"#;
    let target = Url::parse("https://example.com/page#2006–2009:_Early_years").expect("URL");
    assert_eq!(target.fragment(), Some("2006%E2%80%932009:_Early_years"));

    let viewer = Browser::new(
        Page::from_html(&html, target, engine::Viewport::default()),
        100,
        5,
        Background::Dark,
    );
    assert!(screen(&viewer).iter().any(|row| row == "Early years"));
}

#[test]
fn a_missing_fragment_shows_a_message() {
    let target = Url::parse("https://example.com/page#nowhere").expect("valid URL");
    let mut page = lines_page(2);
    page.url = target;
    let viewer = Browser::new(page, 100, 5, Background::Dark);
    assert!(screen(&viewer)[4].contains("No #nowhere on this page"));
}

#[test]
fn tab_on_a_page_without_links_says_so() {
    let mut viewer = Browser::new(lines_page(2), 100, 5, Background::Dark);
    press(&mut viewer, KeyCode::Tab);
    assert!(screen(&viewer)[4].contains("No links"));
}

// Form controls.

#[test]
fn enter_on_a_text_field_edits_it_in_the_prompt() {
    let mut viewer = viewer("<input name=q value=hi size=6> <a href=/x>x</a>");
    press(&mut viewer, KeyCode::Tab);
    assert!(screen(&viewer)[4].starts_with(" q: Enter to edit"));
    press(&mut viewer, KeyCode::Enter);
    assert_eq!(screen(&viewer)[4], "q: hi");
    type_text(&mut viewer, " there");
    press(&mut viewer, KeyCode::Enter);
    assert_eq!(screen(&viewer)[0], "[hi the] [1]x", "cut to the field");

    // Esc leaves the value as it was.
    press(&mut viewer, KeyCode::Enter);
    press(&mut viewer, KeyCode::Backspace);
    press(&mut viewer, KeyCode::Esc);
    assert_eq!(screen(&viewer)[0], "[hi the] [1]x");
}

#[test]
fn passwords_are_hidden_while_typed() {
    let mut viewer = viewer("<input type=password>");
    press(&mut viewer, KeyCode::Tab);
    press(&mut viewer, KeyCode::Enter);
    type_text(&mut viewer, "abc");
    assert_eq!(screen(&viewer)[4], "Password: ***");
    press(&mut viewer, KeyCode::Enter);
    assert!(screen(&viewer)[0].starts_with("[***"));
}

#[test]
fn read_only_and_disabled_fields_cannot_be_edited() {
    let mut viewer = viewer("<input readonly value=fixed><input disabled>");
    press(&mut viewer, KeyCode::Tab);
    press(&mut viewer, KeyCode::Enter);
    assert!(screen(&viewer)[4].contains("This field is read-only"));
    press(&mut viewer, KeyCode::Tab);
    assert_eq!(
        viewer.tabs[viewer.active].selected,
        Some(0),
        "a disabled field can't be selected"
    );
}

#[test]
fn enter_toggles_checkboxes_and_chooses_radio_buttons() {
    let mut viewer =
        viewer("<input type=checkbox> <input type=radio name=r checked> <input type=radio name=r>");
    assert_eq!(screen(&viewer)[0], "[ ] (*) ( )");
    press(&mut viewer, KeyCode::Tab);
    press(&mut viewer, KeyCode::Enter);
    assert_eq!(screen(&viewer)[0], "[x] (*) ( )");
    press(&mut viewer, KeyCode::Enter);
    assert_eq!(screen(&viewer)[0], "[ ] (*) ( )");
    press(&mut viewer, KeyCode::Tab);
    press(&mut viewer, KeyCode::Tab);
    press(&mut viewer, KeyCode::Enter);
    assert_eq!(screen(&viewer)[0], "[ ] ( ) (*)");
}

#[test]
fn enter_on_a_select_opens_a_menu_of_its_options() {
    let mut viewer = Browser::new(
        Page::from_html(
            "<select><option>One<option disabled>Two<option>Three</select>",
            url(),
            engine::Viewport::default(),
        ),
        40,
        8,
        Background::Dark,
    );
    press(&mut viewer, KeyCode::Tab);
    press(&mut viewer, KeyCode::Enter);
    assert_eq!(
        screen(&viewer)[..6],
        [
            "[One   ▾]",
            "┌───────┐",
            "│  One  │",
            "│  Two  │",
            "│  Three│",
            "└───────┘",
        ]
    );
    assert!(screen(&viewer)[7].contains("Enter to choose"));
    // Down skips the option that can't be chosen.
    press(&mut viewer, KeyCode::Down);
    press(&mut viewer, KeyCode::Enter);
    assert_eq!(screen(&viewer)[..2], ["[Three ▾]", ""]);

    // Esc closes the menu without choosing.
    press(&mut viewer, KeyCode::Enter);
    press(&mut viewer, KeyCode::Up);
    press(&mut viewer, KeyCode::Esc);
    assert_eq!(screen(&viewer)[..2], ["[Three ▾]", ""]);
}

#[test]
fn hints_label_form_controls_too() {
    let mut viewer = viewer("<a href=/one>one</a> <input type=checkbox>");
    press(&mut viewer, KeyCode::Char('f'));
    assert_eq!(screen(&viewer)[0], "S1]one A ]");
    press(&mut viewer, KeyCode::Char('a'));
    assert_eq!(screen(&viewer)[0], "[1]one [x]");
}

#[test]
fn buttons_reset_or_say_what_they_cannot_do() {
    let mut viewer = viewer(
        "<form><input value=a size=3><input type=reset><input type=submit name=go value=Send>\
             <button type=button>JS</button></form>",
    );
    press(&mut viewer, KeyCode::Tab);
    press(&mut viewer, KeyCode::Enter);
    type_text(&mut viewer, "bc");
    press(&mut viewer, KeyCode::Enter);
    assert!(screen(&viewer)[0].starts_with("[abc]"));
    press(&mut viewer, KeyCode::Tab);
    assert!(screen(&viewer)[4].contains("Reset: resets the form"));
    press(&mut viewer, KeyCode::Enter);
    assert!(screen(&viewer)[0].starts_with("[a  ]"));

    press(&mut viewer, KeyCode::Tab);
    assert!(screen(&viewer)[4].contains("Send: sends the form"));
    assert_eq!(
        press(&mut viewer, KeyCode::Enter),
        Action::Load(Request {
            address: "https://example.com/page?go=Send".to_string(),
            post: None,
            initiator: engine::Initiator::Page(url()),
            kind: LoadKind::New,
        })
    );
    press(&mut viewer, KeyCode::Tab);
    press(&mut viewer, KeyCode::Enter);
    assert!(screen(&viewer)[4].contains("needs JavaScript"));
    press(&mut viewer, KeyCode::Char('T'));
    assert!(screen(&viewer)[4].contains("That is a form field, not a link"));
}

#[test]
fn buttons_outside_forms_dont_say_they_send_one() {
    let mut viewer = viewer(
        "<button>Menu</button> <input type=reset value=Clear> \
             <form><button type=button>Plain</button></form>",
    );
    press(&mut viewer, KeyCode::Tab);
    assert!(screen(&viewer)[4].contains("Menu: Enter to press"));
    press(&mut viewer, KeyCode::Tab);
    assert!(screen(&viewer)[4].contains("Clear: Enter to press"));
    press(&mut viewer, KeyCode::Tab);
    assert!(screen(&viewer)[4].contains("Plain: Enter to press"));
}

#[test]
fn submit_buttons_send_their_form() {
    let mut viewer = viewer(
        "<form method=post action=/login><input name=user value=me>\
             <input type=submit value=Log&#32;in></form>",
    );
    press(&mut viewer, KeyCode::Tab);
    press(&mut viewer, KeyCode::Tab);
    assert_eq!(
        press(&mut viewer, KeyCode::Enter),
        Action::Load(Request {
            address: "https://example.com/login".to_string(),
            post: Some(engine::Post {
                body: b"user=me".to_vec(),
                content_type: "application/x-www-form-urlencoded".to_string(),
            }),
            initiator: engine::Initiator::Page(url()),
            kind: LoadKind::New,
        })
    );
}

#[test]
fn enter_in_a_search_box_sends_it() {
    let mut viewer = viewer("<form action=/find><input name=q></form>");
    press(&mut viewer, KeyCode::Tab);
    press(&mut viewer, KeyCode::Enter);
    type_text(&mut viewer, "tarantula");
    assert_eq!(
        press(&mut viewer, KeyCode::Enter),
        Action::Load(Request {
            address: "https://example.com/find?q=tarantula".to_string(),
            post: None,
            initiator: engine::Initiator::Page(url()),
            kind: LoadKind::New,
        })
    );
}

#[test]
fn enter_in_a_form_with_more_fields_only_saves() {
    let mut viewer = viewer("<form><input name=user> <input type=password name=pw></form>");
    press(&mut viewer, KeyCode::Tab);
    press(&mut viewer, KeyCode::Enter);
    type_text(&mut viewer, "me");
    assert_eq!(press(&mut viewer, KeyCode::Enter), Action::Continue);
}

#[test]
fn an_empty_required_field_is_selected_with_a_message() {
    let mut viewer =
        viewer("<form><input name=a value=x> <input name=b required> <button>Go</button></form>");
    for _ in 0..3 {
        press(&mut viewer, KeyCode::Tab);
    }
    assert_eq!(press(&mut viewer, KeyCode::Enter), Action::Continue);
    assert!(screen(&viewer)[4].contains("Fill in b first"));
    assert_eq!(viewer.tabs[viewer.active].selected, Some(1));
}

/// Presses a key as the event loop does, ticket and all.
fn command(viewer: &mut Browser, code: KeyCode) -> Command {
    viewer.handle_key(KeyEvent::new(code, KeyModifiers::NONE))
}

/// Presses Enter on the page's first link, and returns the load's
/// ticket.
fn follow_first_link(viewer: &mut Browser) -> engine::Ticket {
    command(viewer, KeyCode::Tab);
    let Command::Load(ticket, _) = command(viewer, KeyCode::Enter) else {
        panic!("expected a load");
    };
    ticket
}

/// A page loaded into a tab keeps its `sessionStorage` in the tab's
/// store; a page for a new tab starts with an empty one.
#[test]
fn loads_get_their_tabs_session_storage() {
    let mut viewer = viewer(TWO_LINKS);
    let origin = "https://example.com";
    viewer.tabs[0]
        .session_storage()
        .set(origin, "kept", "yes")
        .expect("fits");
    let ticket = follow_first_link(&mut viewer);
    let session = viewer.session_for(ticket);
    assert_eq!(session.get(origin, "kept").as_deref(), Some("yes"));

    command(&mut viewer, KeyCode::Tab);
    let Command::Load(ticket, request) = command(&mut viewer, KeyCode::Char('T')) else {
        panic!("expected a load");
    };
    assert_eq!(request.kind, LoadKind::NewTab);
    assert!(viewer.session_for(ticket).is_empty(origin));
}

/// A page with one paragraph saying `text`, at `path`.
fn text_page(path: &str, text: &str) -> Page {
    let url = Url::parse("https://example.com")
        .and_then(|base| base.join(path))
        .expect("valid URL");
    Page::from_html(&format!("<p>{text}</p>"), url, engine::Viewport::default())
}

const TWO_LINKS: &str = r#"<p><a href="/a">A</a> <a href="/b">B</a></p>"#;

/// A viewer on `html`, with its scripts running.
fn scripted_viewer(html: &str) -> Browser {
    let viewport = engine::Viewport {
        scripting: true,
        ..engine::Viewport::default()
    };
    Browser::new(
        Page::from_html(html, url(), viewport),
        100,
        5,
        Background::Dark,
    )
}

#[test]
fn timers_change_the_page_on_screen() {
    let mut viewer = scripted_viewer(
        "<p id=clock>Starting</p>\
             <script>\
               let ticks = 0;\
               setInterval(() => document.getElementById('clock').textContent = 'Tick ' + ++ticks, 50);\
             </script>",
    );
    assert_eq!(screen(&viewer)[0], "Starting");
    let wait = viewer.next_timer().expect("a timer");
    assert!(wait <= Duration::from_millis(50));
    std::thread::sleep(wait);
    viewer.run_timers();
    assert_eq!(screen(&viewer)[0], "Tick 1");
}

#[test]
fn background_tabs_run_timers_once_a_second() {
    let viewport = engine::Viewport {
        scripting: true,
        ..engine::Viewport::default()
    };
    let page = Page::from_html("<script>setTimeout(() => {}, 0)</script>", url(), viewport);
    let (mut tab, _) = Tab::new(
        1,
        page,
        100,
        4,
        viewport,
        false,
        Background::Dark.screen_colors(),
        engine::Spawner::manual(),
    );
    assert_eq!(tab.next_timer(true), Some(Duration::ZERO));
    let wait = tab.next_timer(false).expect("a timer");
    assert!(wait > Duration::from_millis(900), "{wait:?}");
    // Not run until then.
    tab.run_timers(false);
    assert_eq!(tab.next_timer(true), Some(Duration::ZERO));
    tab.run_timers(true);
    assert_eq!(tab.next_timer(true), None);
}

#[test]
fn enter_clicks_for_the_pages_scripts() {
    let mut viewer = scripted_viewer(
        "<p id=out>Nothing yet</p>\
             <button type=button id=more>More</button> <a href=/away id=away>Away</a>\
             <script>\
               const out = document.getElementById('out');\
               document.getElementById('more').onclick = () => out.textContent = 'Button pressed';\
               document.getElementById('away').addEventListener('click', (e) => {\
                 e.preventDefault();\
                 out.textContent = 'Link stopped';\
               });\
             </script>",
    );
    // The button: its listener changes the page, which is drawn again,
    // with the button still selected.
    command(&mut viewer, KeyCode::Tab);
    assert!(matches!(
        command(&mut viewer, KeyCode::Enter),
        Command::Continue
    ));
    assert_eq!(screen(&viewer)[0], "Button pressed");
    assert_eq!(viewer.tabs[viewer.active].selected, Some(0));
    assert!(!screen(&viewer)[4].contains("JavaScript"));
    // The link: its listener cancels the click, so it isn't followed.
    command(&mut viewer, KeyCode::Tab);
    assert!(matches!(
        command(&mut viewer, KeyCode::Enter),
        Command::Continue
    ));
    assert_eq!(screen(&viewer)[0], "Link stopped");
}

#[test]
fn without_scripts_their_buttons_and_links_say_so() {
    let mut viewer = viewer("<button type=button>B</button> <a href='javascript:go()'>L</a>");
    command(&mut viewer, KeyCode::Tab);
    command(&mut viewer, KeyCode::Enter);
    assert!(screen(&viewer)[4].contains("needs JavaScript: press J"));
    command(&mut viewer, KeyCode::Tab);
    assert!(matches!(
        command(&mut viewer, KeyCode::Enter),
        Command::Continue
    ));
    assert!(screen(&viewer)[4].contains("needs JavaScript: press J"));
}

#[test]
fn r_loads_the_page_again_at_the_same_place() {
    let mut viewer = Browser::new(lines_page(20), 100, 5, Background::Dark);
    for _ in 0..5 {
        command(&mut viewer, KeyCode::Char('j'));
    }
    let Command::Load(ticket, request) = command(&mut viewer, KeyCode::Char('r')) else {
        panic!("expected a load");
    };
    assert_eq!(request.address, "https://example.com/page");
    assert!(matches!(request.kind, LoadKind::History(_)));

    let html: String = (1..=20).map(|n| format!("<div>New {n}</div>")).collect();
    let again = Page::from_html(&html, url(), engine::Viewport::default());
    viewer.finished(ticket, Ok(again));
    assert_eq!(screen(&viewer)[0], "New 6");
    // In place of the old page, not after it in the history.
    command(&mut viewer, KeyCode::Char('H'));
    assert!(screen(&viewer)[4].contains("Nothing to go back to"));
}

#[test]
fn the_answer_to_a_form_is_not_loaded_again() {
    let mut page = lines_page(1);
    page.posted = true;
    let mut viewer = Browser::new(page, 100, 5, Background::Dark);
    assert!(matches!(
        command(&mut viewer, KeyCode::Char('r')),
        Command::Continue
    ));
    assert!(screen(&viewer)[4].contains("answer to a form"));
}

#[test]
fn j_turns_the_sites_scripts_on_and_off() {
    let html =
        "<body><noscript>No scripts</noscript><script>document.body.append('Scripts ran')</script>";
    let mut viewer = viewer(html);
    assert_eq!(screen(&viewer)[0], "No scripts");
    assert!(!screen(&viewer)[4].contains("JS"));

    let Command::Load(ticket, request) = command(&mut viewer, KeyCode::Char('J')) else {
        panic!("expected a load");
    };
    assert!(viewer.js().allows(&url()));
    assert!(screen(&viewer)[4].contains("JavaScript on for example.com"));
    // The event loop loads it with `viewer.js()`, so its scripts run.
    assert_eq!(request.address, url().as_str());
    let scripted = engine::Viewport {
        scripting: true,
        ..engine::Viewport::default()
    };
    viewer.finished(ticket, Ok(Page::from_html(html, url(), scripted)));
    assert_eq!(screen(&viewer)[0], "Scripts ran");
    command(&mut viewer, KeyCode::Char('j'));
    assert!(
        screen(&viewer)[4].contains(" JS  All"),
        "{:?}",
        screen(&viewer)[4]
    );

    command(&mut viewer, KeyCode::Char('J'));
    assert!(!viewer.js().allows(&url()));
    // Other sites keep the default.
    let other = Url::parse("https://example.org/").expect("valid URL");
    assert!(!viewer.js().allows(&other));
    assert!(screen(&viewer)[4].contains("JavaScript off for example.com"));
}

#[test]
fn loads_finish_in_the_background() {
    let mut viewer = viewer(TWO_LINKS);
    let ticket = follow_first_link(&mut viewer);
    let status = screen(&viewer)[4].clone();
    assert!(
        status.contains("Loading https://example.com/a ... (Esc to stop)"),
        "{status}"
    );
    // Keys still work while it loads.
    command(&mut viewer, KeyCode::Char('j'));

    viewer.finished(ticket, Ok(text_page("/a", "Page A")));
    assert_eq!(screen(&viewer)[0], "Page A");
    assert!(!screen(&viewer)[4].contains("Loading"));
}

#[test]
fn a_newer_load_replaces_an_older_one() {
    let mut viewer = viewer(TWO_LINKS);
    let first = follow_first_link(&mut viewer);
    assert!(viewer.take_cancelled().is_empty());
    command(&mut viewer, KeyCode::Tab);
    let Command::Load(second, _) = command(&mut viewer, KeyCode::Enter) else {
        panic!("expected a load");
    };
    assert_ne!(first, second);
    assert_eq!(
        viewer.take_cancelled(),
        vec![first],
        "the first is cancelled"
    );

    // If the first finishes anyway, it is ignored.
    viewer.finished(first, Ok(text_page("/a", "Page A")));
    assert!(screen(&viewer)[0].contains('A') && screen(&viewer)[0].contains('B'));
    viewer.finished(second, Ok(text_page("/b", "Page B")));
    assert_eq!(screen(&viewer)[0], "Page B");
}

#[test]
fn esc_stops_loading_and_then_quits() {
    let mut viewer = viewer(TWO_LINKS);
    let ticket = follow_first_link(&mut viewer);
    assert_eq!(command(&mut viewer, KeyCode::Esc), Command::Continue);
    assert_eq!(viewer.take_cancelled(), vec![ticket]);
    assert!(screen(&viewer)[4].contains("Stopped loading"));
    viewer.finished(ticket, Ok(text_page("/a", "Page A")));
    assert_ne!(screen(&viewer)[0], "Page A", "a stopped load isn't shown");

    assert_eq!(command(&mut viewer, KeyCode::Esc), Command::Quit);
}

#[test]
fn failed_loads_are_reported() {
    let mut viewer = viewer(TWO_LINKS);
    let ticket = follow_first_link(&mut viewer);
    viewer.finished(ticket, Err("could not connect".to_string()));
    assert!(screen(&viewer)[4].contains("could not connect"));
    assert_eq!(screen(&viewer)[0], "[1]A [2]B", "the page stays");
}

#[test]
fn a_load_finishes_in_its_own_tab_even_if_another_is_on_screen() {
    let mut viewer = viewer(TWO_LINKS);
    let ticket = follow_first_link(&mut viewer);
    // Open a second tab and stay on it.
    let Command::Load(new_tab, _) = command(&mut viewer, KeyCode::Char('T')) else {
        panic!("expected a load");
    };
    assert!(
        viewer.take_cancelled().is_empty(),
        "a new tab doesn't cancel"
    );
    viewer.finished(new_tab, Ok(text_page("/b", "Page B")));
    assert_eq!(viewer.active, 1);

    viewer.finished(ticket, Ok(text_page("/a", "Page A")));
    assert_eq!(viewer.active, 1, "the tab on screen stays");
    assert_eq!(screen(&viewer)[1], "Page B");
    assert_eq!(viewer.tabs[0].url.path(), "/a", "the first tab moved on");
}

#[test]
fn a_new_tab_from_a_tab_off_screen_opens_after_it_in_the_background() {
    let mut viewer = viewer(TWO_LINKS);
    command(&mut viewer, KeyCode::Tab);
    let Command::Load(first, _) = command(&mut viewer, KeyCode::Char('T')) else {
        panic!("expected a load");
    };
    viewer.finished(first, Ok(text_page("/a", "Page A")));
    // Back on the first tab, open another link in a new tab, then go
    // to the last tab before it arrives.
    command(&mut viewer, KeyCode::Char('g'));
    command(&mut viewer, KeyCode::Char('T'));
    assert_eq!(viewer.active, 0);
    let Command::Load(second, _) = command(&mut viewer, KeyCode::Char('T')) else {
        panic!("expected a load");
    };
    command(&mut viewer, KeyCode::Char('g'));
    command(&mut viewer, KeyCode::Char('t'));
    assert_eq!(viewer.active, 1);

    viewer.finished(second, Ok(text_page("/b", "Page B")));
    let paths: Vec<&str> = viewer.tabs.iter().map(|tab| tab.url.path()).collect();
    assert_eq!(paths, ["/page", "/b", "/a"], "opened after its tab");
    assert_eq!(viewer.active, 2, "the tab on screen is still /a");
}

#[test]
fn closing_a_tab_cancels_its_loads() {
    let mut viewer = viewer(TWO_LINKS);
    command(&mut viewer, KeyCode::Tab);
    let Command::Load(new_tab, _) = command(&mut viewer, KeyCode::Char('T')) else {
        panic!("expected a load");
    };
    viewer.finished(new_tab, Ok(text_page("/b", "Page B")));
    // Back to the first tab, follow a link, and close the tab before
    // the page arrives.
    command(&mut viewer, KeyCode::Char('g'));
    command(&mut viewer, KeyCode::Char('T'));
    let ticket = follow_first_link(&mut viewer);
    command(&mut viewer, KeyCode::Char('x'));
    assert_eq!(viewer.take_cancelled(), vec![ticket]);
    viewer.finished(ticket, Ok(text_page("/a", "Page A")));
    assert_eq!(viewer.tabs.len(), 1);
    assert_eq!(viewer.tabs[0].url.path(), "/b");
}

#[test]
fn submit_buttons_go_through_the_pages_scripts() {
    let mut viewer = scripted_viewer(
        "<p id=out>Nothing yet</p>\
             <form action=/search><input name=q value=x required>\
             <input type=submit id=go value=Go></form>\
             <script>\
               let stop = true;\
               document.forms[0].onsubmit = () => {\
                 document.getElementById('out').textContent = 'Checked';\
                 const go = !stop;\
                 stop = false;\
                 return go;\
               };\
             </script>",
    );
    // Its listener stops it the first time, and changes the page.
    command(&mut viewer, KeyCode::Tab);
    command(&mut viewer, KeyCode::Tab);
    assert!(matches!(
        command(&mut viewer, KeyCode::Enter),
        Command::Continue
    ));
    assert_eq!(screen(&viewer)[0], "Checked");
    // Then it lets it go.
    match command(&mut viewer, KeyCode::Enter) {
        Command::Load(_, request) => {
            assert_eq!(request.address, "https://example.com/search?q=x");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_required_field_stops_a_scripted_submit() {
    let mut viewer = scripted_viewer(
        "<form><input name=q required><input type=submit value=Go></form><script></script>",
    );
    command(&mut viewer, KeyCode::Tab);
    command(&mut viewer, KeyCode::Tab);
    assert!(matches!(
        command(&mut viewer, KeyCode::Enter),
        Command::Continue
    ));
    assert_eq!(viewer.message.as_deref(), Some("Fill in q first"));
    // The field is selected, to fill in.
    assert_eq!(viewer.tabs[viewer.active].selected, Some(0));
}

#[test]
fn pages_can_send_forms_by_themselves() {
    // From a timer.
    let mut viewer = scripted_viewer(
        "<form action=/later></form>\
             <script>setTimeout(() => document.forms[0].submit(), 0)</script>",
    );
    assert!(viewer.take_started().is_empty());
    viewer.run_timers();
    let started = viewer.take_started();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].1.address, "https://example.com/later?");
    let (timer_ticket, _) = started[0];

    // As the page loads: it is sent once it is on screen.
    let viewport = engine::Viewport {
        scripting: true,
        ..engine::Viewport::default()
    };
    let page = Page::from_html(
        "<body onload='document.forms[0].submit()'><form action=/next></form>",
        url(),
        viewport,
    );
    viewer.loaded(LoadKind::New, page);
    let started = viewer.take_started();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].1.address, "https://example.com/next?");
    // It replaces the load the timer asked for.
    assert_eq!(viewer.take_cancelled(), [timer_ticket]);
}

#[test]
fn choosing_an_option_can_send_the_form() {
    let mut viewer = scripted_viewer(
        "<form action=/sort><select name=by onchange='this.form.submit()'>\
             <option>name<option>date</select></form>",
    );
    press(&mut viewer, KeyCode::Tab);
    press(&mut viewer, KeyCode::Enter);
    press(&mut viewer, KeyCode::Down);
    match press(&mut viewer, KeyCode::Enter) {
        Action::Load(request) => {
            assert_eq!(request.address, "https://example.com/sort?by=date");
        }
        other => panic!("{other:?}"),
    }
}

/// An answer to a request, from the page's own origin, with `body`.
fn answer_with(url: &Url, body: &str) -> engine::Response {
    engine::Response {
        kind: net::ResponseType::Basic,
        url: url.clone(),
        redirected: false,
        status: 200,
        status_text: "OK".to_string(),
        headers: Vec::new(),
        body: body.as_bytes().to_vec(),
    }
}

#[test]
fn answers_go_to_the_page_that_asked() {
    let mut viewer = scripted_viewer(
        "<p id=out>Loading</p>\
             <script>\
               fetch('/count').then((r) => r.text()).then((text) => {\
                 document.getElementById('out').textContent = text + ' spiders';\
               });\
             </script>",
    );
    let fetches = viewer.take_fetches();
    assert_eq!(fetches.len(), 1);
    assert!(viewer.take_fetches().is_empty(), "each is taken once");
    let (ticket, fetch) = &fetches[0];
    assert_eq!(fetch.request.url.as_str(), "https://example.com/count");
    viewer.fetched(*ticket, Ok(answer_with(&fetch.request.url, "Eight")));
    assert_eq!(screen(&viewer)[0], "Eight spiders");

    // An answer for a page that has gone is dropped.
    let mut viewer = scripted_viewer("<p id=out>Old</p><script>fetch('/slow')</script>");
    let (ticket, fetch) = viewer.take_fetches().remove(0);
    viewer.loaded(LoadKind::New, text_page("/new", "New page"));
    viewer.fetched(ticket, Ok(answer_with(&fetch.request.url, "late")));
    assert_eq!(screen(&viewer)[0], "New page");
}

#[test]
fn the_first_page_can_send_a_form_as_it_loads() {
    let mut viewer =
        scripted_viewer("<body onload='document.forms[0].submit()'><form action=/next></form>");
    let started = viewer.take_started();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].1.address, "https://example.com/next?");
}

#[test]
fn location_takes_the_page_somewhere_else() {
    let mut viewer = scripted_viewer(
        "<p>First</p><script>setTimeout(() => location.href = '/second', 0)</script>",
    );
    viewer.run_timers();
    let (_, request) = viewer.take_started().remove(0);
    assert_eq!(request.address, "https://example.com/second");
    assert_eq!(request.kind, LoadKind::New);
    assert_eq!(
        request.initiator,
        engine::Initiator::Page(Url::parse("https://example.com/page").expect("URL"))
    );

    // `replace` takes its place in the history: Back skips it.
    let viewport = engine::Viewport {
        scripting: true,
        ..engine::Viewport::default()
    };
    let redirect = Page::from_html(
        "<p>Redirecting</p><script>location.replace('/final')</script>",
        Url::parse("https://example.com/second").expect("URL"),
        viewport,
    );
    viewer.loaded(LoadKind::New, redirect);
    let (_, request) = viewer.take_started().remove(0);
    assert_eq!(request.kind, LoadKind::Replace);
    viewer.loaded(LoadKind::Replace, text_page("/final", "Final"));
    assert_eq!(screen(&viewer)[0], "Final");
    press(&mut viewer, KeyCode::Char('H'));
    assert_eq!(viewer.tabs[0].url.path(), "/page");
}

#[test]
fn moves_within_the_page_are_heard() {
    // Tall enough for the page, so it doesn't scroll.
    let viewport = engine::Viewport {
        scripting: true,
        ..engine::Viewport::default()
    };
    let tall = |html: &str| {
        Browser::new(
            Page::from_html(html, url(), viewport),
            100,
            20,
            Background::Dark,
        )
    };
    let mut viewer = tall(
        "<p id=out>Top</p><p><a href=#one>One</a></p><p id=one>Part one</p>\
             <script>\
               window.onhashchange = () => document.getElementById('out').textContent = location.hash || 'none';\
             </script>",
    );
    // A link to a place on the page.
    press(&mut viewer, KeyCode::Tab);
    assert_eq!(press(&mut viewer, KeyCode::Enter), Action::Continue);
    assert_eq!(viewer.tabs[0].url.fragment(), Some("one"));
    assert_eq!(screen(&viewer)[0], "#one");
    // Back to where it was.
    press(&mut viewer, KeyCode::Char('H'));
    assert_eq!(viewer.tabs[0].url.fragment(), None);
    assert_eq!(screen(&viewer)[0], "none");
    // From a script: no load, just a move.
    let mut viewer = scripted_viewer(
        "<p id=out>Top</p><script>setTimeout(() => location.hash = 'two', 0);\
               addEventListener('hashchange', (e) => document.getElementById('out').textContent = e.newURL);\
             </script>",
    );
    viewer.run_timers();
    assert!(viewer.take_started().is_empty());
    assert_eq!(viewer.tabs[0].url.fragment(), Some("two"));
    assert_eq!(screen(&viewer)[0], "https://example.com/page#two");
}

#[test]
fn pages_add_places_to_the_history_and_hear_when_you_go_back() {
    let mut viewer = scripted_viewer(
        "<p id=out>Start</p><button id=b>Next</button><a href=page2>Relative</a>\
             <script>\
               let n = 0;\
               document.getElementById('b').onclick = () => {\
                 n++;\
                 history.pushState({ n }, '', 'step' + n);\
                 document.getElementById('out').textContent = 'Step ' + n + ' of ' + history.length;\
               };\
               addEventListener('popstate', (e) => document.getElementById('out').textContent =\
                 'Back at ' + JSON.stringify(e.state) + ' ' + location.pathname);\
             </script>",
    );
    press(&mut viewer, KeyCode::Tab);
    press(&mut viewer, KeyCode::Enter);
    press(&mut viewer, KeyCode::Enter);
    // No load: the page stays, with a new address and two new places.
    assert!(viewer.take_started().is_empty());
    assert_eq!(screen(&viewer)[0], "Step 2 of 3");
    assert_eq!(viewer.tabs[0].url.path(), "/step2");
    // Links on the page now go from its new address.
    press(&mut viewer, KeyCode::Tab);
    assert!(screen(&viewer)[4].contains("https://example.com/page2"));

    press(&mut viewer, KeyCode::Char('H'));
    assert!(viewer.take_started().is_empty());
    assert_eq!(screen(&viewer)[0], "Back at {\"n\":1} /step1");
    press(&mut viewer, KeyCode::Char('H'));
    assert_eq!(screen(&viewer)[0], "Back at null /page");
    press(&mut viewer, KeyCode::Char('L'));
    assert_eq!(screen(&viewer)[0], "Back at {\"n\":1} /step1");
}

#[test]
fn pages_can_go_back_and_forward_themselves() {
    let mut viewer = scripted_viewer(
        "<p id=out>Start</p>\
             <script>\
               history.pushState(1, '', '#one');\
               history.pushState(2, '', '#two');\
               addEventListener('popstate', (e) => {\
                 document.getElementById('out').textContent = 'At ' + e.state;\
                 if (e.state === 2) history.back(); else history.forward();\
               });\
               setTimeout(() => history.go(-2), 0);\
             </script>",
    );
    // Each move it hears, it asks for another: one a turn, no loop.
    assert_eq!(viewer.tabs[0].url.fragment(), Some("two"));
    viewer.run_timers();
    assert_eq!(viewer.tabs[0].url.fragment(), None);
    assert_eq!(screen(&viewer)[0], "At null");
    viewer.run_timers();
    assert_eq!(viewer.tabs[0].url.fragment(), Some("one"));
    assert_eq!(screen(&viewer)[0], "At 1");
    viewer.run_timers();
    assert_eq!(viewer.tabs[0].url.fragment(), Some("two"));
    // Going further than the history goes does nothing.
    let _ = viewer.tabs[0].traverse(5);
    assert_eq!(viewer.tabs[0].url.fragment(), Some("two"));
}
