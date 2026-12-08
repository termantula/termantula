//! The browser: the tab on screen, the status bar, and what keys do.

use engine::Page;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Alignment, Constraint, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::colors::Background;
use crate::history::Direction;
use crate::prompt::{Prompt, PromptResult};
use crate::tab::{LoadKind, Outcome, Request, Tab};

/// The keys, as shown in the status bar.
const KEY_HELP: &str = "tab/enter links  o open  H/L back/fwd  q quit";

/// The URL bar's label.
const OPEN_LABEL: &str = "Open: ";

/// What the event loop should do after a key press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Action {
    Continue,
    Quit,
    /// Load this page and show it with [`Browser::loaded`].
    Load(Request),
}

/// The whole screen: a tab, and a status bar on the bottom row (or the URL
/// bar, while it is open).
pub(crate) struct Browser {
    /// The tab on screen.
    tab: Tab,
    /// The URL bar, while it is open. It takes the status bar's place.
    prompt: Option<Prompt>,
    /// Whether the terminal is dark or light, which page colours are
    /// adjusted for.
    background: Background,
    /// A message for the status bar, such as an error. Cleared by the next key.
    message: Option<String>,
    /// The terminal's size, in cells.
    width: u16,
    height: u16,
}

impl Browser {
    /// Creates a browser showing `content`, for a terminal of the given size
    /// and background.
    pub(crate) fn new(content: Page, width: u16, height: u16, background: Background) -> Browser {
        let (tab, outcome) = Tab::new(content, width, page_height(height), viewport(width, height));
        let mut browser = Browser {
            tab,
            prompt: None,
            background,
            message: None,
            width,
            height,
        };
        browser.apply(outcome);
        browser
    }

    /// Shows a page loaded for a [`Request`] of the given kind.
    pub(crate) fn loaded(&mut self, kind: LoadKind, content: Page) {
        self.message = None;
        let outcome = self.tab.loaded(kind, content);
        self.apply(outcome);
    }

    /// Sets the status bar message, until the next key press.
    pub(crate) fn set_message(&mut self, message: String) {
        self.message = Some(message);
    }

    /// Handles one key press.
    pub(crate) fn handle_key(&mut self, key: KeyEvent) -> Action {
        self.message = None;
        if let Some(prompt) = &mut self.prompt {
            return match prompt.handle_key(key) {
                PromptResult::Editing => Action::Continue,
                PromptResult::Cancelled => {
                    self.prompt = None;
                    Action::Continue
                }
                PromptResult::Submitted(text) => {
                    self.prompt = None;
                    if text.trim().is_empty() {
                        return Action::Continue;
                    }
                    Action::Load(Request {
                        address: engine::address_from_input(&text),
                        kind: LoadKind::New,
                    })
                }
            };
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let tab = &mut self.tab;
        let outcome = match key.code {
            // Raw mode turns off the usual Ctrl-C, so handle it ourselves.
            KeyCode::Char('c') if control => return Action::Quit,
            KeyCode::Char('q') | KeyCode::Esc => return Action::Quit,

            KeyCode::Char('j') | KeyCode::Down => {
                tab.scroll_down(1);
                Outcome::Done
            }
            KeyCode::Char('k') | KeyCode::Up => {
                tab.scroll_up(1);
                Outcome::Done
            }
            KeyCode::Char(' ') | KeyCode::PageDown => {
                tab.scroll_down(tab.page_step());
                Outcome::Done
            }
            KeyCode::Char('b') | KeyCode::PageUp => {
                tab.scroll_up(tab.page_step());
                Outcome::Done
            }
            KeyCode::Home => {
                tab.scroll_to_top();
                Outcome::Done
            }
            KeyCode::Char('G') | KeyCode::End => {
                tab.scroll_to_bottom();
                Outcome::Done
            }

            KeyCode::Tab => tab.select_next(),
            KeyCode::BackTab => tab.select_previous(),
            KeyCode::Enter => tab.follow_selected(),
            KeyCode::Char('H') | KeyCode::Backspace => tab.go(Direction::Back),
            KeyCode::Char('L') => tab.go(Direction::Forward),

            // The URL bar: empty, or holding this page's address to edit.
            KeyCode::Char('o') => {
                self.prompt = Some(Prompt::new(OPEN_LABEL, String::new()));
                Outcome::Done
            }
            KeyCode::Char('O') => {
                self.prompt = Some(Prompt::new(OPEN_LABEL, tab.url.to_string()));
                Outcome::Done
            }
            _ => Outcome::Done,
        };
        self.apply(outcome)
    }

    /// Acts on what a tab asked for.
    fn apply(&mut self, outcome: Outcome) -> Action {
        match outcome {
            Outcome::Done => Action::Continue,
            Outcome::Message(message) => {
                self.message = Some(message);
                Action::Continue
            }
            Outcome::Load(request) => Action::Load(request),
        }
    }

    /// Repaints for a new terminal size.
    pub(crate) fn resize(&mut self, width: u16, height: u16) {
        self.width = width;
        self.height = height;
        self.tab
            .resize(width, page_height(height), viewport(width, height));
    }

    /// Draws the tab and, on the bottom row, the URL bar or the status bar.
    pub(crate) fn draw(&self, frame: &mut Frame) {
        let [page_area, status_area] =
            Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(frame.area());
        self.tab.draw(frame, page_area, self.background);
        if let Some(prompt) = &self.prompt {
            prompt.draw(frame, status_area);
            return;
        }

        // The left of the status bar: a message, or else the selected link's
        // address, or else the page's.
        let left = match &self.message {
            Some(message) => message.clone(),
            None => self.tab.status_address(),
        };
        // The key help goes when there isn't room for it and the address.
        let mut right = format!(" {}  {} ", self.tab.position(), KEY_HELP);
        if left.width() + 1 + right.width() > usize::from(status_area.width) {
            right = format!(" {} ", self.tab.position());
        }
        let status_style = Style::new().add_modifier(Modifier::REVERSED);
        frame.render_widget(
            Paragraph::new(format!(" {left}")).style(status_style),
            status_area,
        );
        // Drawn second, so if the left part is long the right-hand side wins.
        frame.render_widget(
            Paragraph::new(right)
                .style(status_style)
                .alignment(Alignment::Right),
            status_area,
        );
    }
}

/// How many rows of a terminal `height` rows high show the page: all but
/// the status bar.
fn page_height(height: u16) -> usize {
    usize::from(height.saturating_sub(1))
}

/// The viewport for a terminal of this size, which `@media` rules are
/// tested against.
fn viewport(width: u16, height: u16) -> engine::Viewport {
    engine::viewport_for_cells(usize::from(width), usize::from(height))
}

#[cfg(test)]
mod tests {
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
        viewer.handle_key(KeyEvent::new(code, KeyModifiers::NONE))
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
        assert_eq!(viewer.tab.scroll, 0);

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
        assert_eq!(viewer.tab.scroll, 0);
        assert!(screen(&viewer)[4].contains("All"));
    }

    #[test]
    fn q_escape_and_ctrl_c_quit() {
        let mut viewer = Browser::new(lines_page(2), 100, 5, Background::Dark);
        assert_eq!(press(&mut viewer, KeyCode::Char('j')), Action::Continue);
        assert_eq!(press(&mut viewer, KeyCode::Char('q')), Action::Quit);
        assert_eq!(press(&mut viewer, KeyCode::Esc), Action::Quit);
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(viewer.handle_key(ctrl_c), Action::Quit);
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
        assert_eq!(viewer.tab.selected, None);

        press(&mut viewer, KeyCode::Tab);
        assert_eq!(viewer.tab.selected, Some(0));
        press(&mut viewer, KeyCode::Tab);
        assert_eq!(viewer.tab.selected, Some(1));
        press(&mut viewer, KeyCode::Tab);
        assert_eq!(viewer.tab.selected, Some(0));
        press(&mut viewer, KeyCode::BackTab);
        assert_eq!(viewer.tab.selected, Some(1));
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
        assert_eq!(viewer.tab.selected, Some(16));

        // Going past the last link wraps to the first and scrolls up to it.
        for _ in 0..4 {
            press(&mut viewer, KeyCode::Tab);
        }
        assert_eq!(viewer.tab.selected, Some(0));
        assert_eq!(viewer.tab.scroll, 0);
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
        assert_eq!(viewer.tab.url, url());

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
        assert_eq!(viewer.tab.url.path(), "/other");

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
                kind: LoadKind::New
            })
        );
        assert!(screen(&viewer)[4].contains("tab/enter links"), "closed");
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
        assert_eq!(viewer.tab.scroll, 0);
        assert_eq!(viewer.tab.selected, Some(0));

        // And forward goes to the end again.
        press(&mut viewer, KeyCode::Char('L'));
        assert!(screen(&viewer).iter().any(|row| row == "The end"));
        assert_eq!(viewer.tab.url.fragment(), Some("end"));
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
}
