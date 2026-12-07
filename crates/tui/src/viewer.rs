//! The page viewer: what is on screen, and how keys move it.

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Alignment, Constraint, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use termantula_dom::Document;
use termantula_layout::{TextPage, render_text};
use url::Url;

/// The keys, as shown in the status bar.
const KEY_HELP: &str = "j/k scroll  space/b page  q quit";

/// What the event loop should do after a key press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Continue,
    Quit,
}

/// A page on screen, and how far down it is scrolled.
///
/// The `'a` is a lifetime: a `Viewer` borrows the document and URL (to
/// re-render the page when the window is resized), so it must not outlive
/// them. Rust checks this at compile time.
pub(crate) struct Viewer<'a> {
    document: &'a Document,
    url: &'a Url,
    /// The page rendered at the current terminal width.
    page: TextPage,
    /// The index of the first line on screen.
    scroll: usize,
    /// The terminal's size, in cells.
    width: u16,
    height: u16,
}

impl<'a> Viewer<'a> {
    /// Creates a viewer for `document`, for a terminal of the given size.
    pub(crate) fn new(document: &'a Document, url: &'a Url, width: u16, height: u16) -> Self {
        Viewer {
            document,
            url,
            page: render_text(document, url, usize::from(width)),
            scroll: 0,
            width,
            height,
        }
    }

    /// Handles one key press.
    pub(crate) fn handle_key(&mut self, key: KeyEvent) -> Action {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            // Raw mode turns off the usual Ctrl-C, so handle it ourselves.
            KeyCode::Char('c') if control => return Action::Quit,
            KeyCode::Char('q') | KeyCode::Esc => return Action::Quit,

            KeyCode::Char('j') | KeyCode::Down => self.scroll_down(1),
            KeyCode::Char('k') | KeyCode::Up => self.scroll_up(1),
            KeyCode::Char(' ') | KeyCode::PageDown => self.scroll_down(self.page_step()),
            KeyCode::Char('b') | KeyCode::PageUp => self.scroll_up(self.page_step()),
            KeyCode::Home => self.scroll = 0,
            KeyCode::Char('G') | KeyCode::End => self.scroll = self.max_scroll(),
            _ => {}
        }
        Action::Continue
    }

    /// Re-renders the page for a new terminal size, keeping roughly the same
    /// part of the page on screen.
    pub(crate) fn resize(&mut self, width: u16, height: u16) {
        let old_len = self.page.lines.len().max(1);
        let was_at_bottom = self.scroll > 0 && self.scroll >= self.max_scroll();
        if width != self.width {
            self.page = render_text(self.document, self.url, usize::from(width));
        }
        self.width = width;
        self.height = height;
        // The same fraction of the way down the page as before.
        self.scroll = if was_at_bottom {
            self.max_scroll()
        } else {
            (self.scroll * self.page.lines.len() / old_len).min(self.max_scroll())
        };
    }

    /// Draws the visible lines and, on the bottom row, the status bar.
    pub(crate) fn draw(&self, frame: &mut Frame) {
        let [text_area, status_area] =
            Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(frame.area());

        let visible: Vec<Line> = self
            .page
            .lines
            .iter()
            .skip(self.scroll)
            .take(usize::from(text_area.height))
            .map(|line| Line::raw(line.as_str()))
            .collect();
        frame.render_widget(Paragraph::new(visible), text_area);

        let status_style = Style::new().add_modifier(Modifier::REVERSED);
        let right = format!(" {}  {} ", self.position(), KEY_HELP);
        let left = format!(" {}", self.url);
        frame.render_widget(Paragraph::new(left).style(status_style), status_area);
        // Drawn second, so if the URL is long the right-hand side wins.
        frame.render_widget(
            Paragraph::new(right)
                .style(status_style)
                .alignment(Alignment::Right),
            status_area,
        );
    }

    /// Where we are in the page, like `Top`, `Bot`, `All` or `42%`.
    fn position(&self) -> String {
        if self.max_scroll() == 0 {
            "All".to_string()
        } else if self.scroll == 0 {
            "Top".to_string()
        } else if self.scroll >= self.max_scroll() {
            "Bot".to_string()
        } else {
            format!("{}%", self.scroll * 100 / self.max_scroll())
        }
    }

    /// How many rows show page text (the last row is the status bar).
    fn text_height(&self) -> usize {
        usize::from(self.height.saturating_sub(1))
    }

    /// How far a page down moves: a screenful, less one line of overlap.
    fn page_step(&self) -> usize {
        self.text_height().saturating_sub(1).max(1)
    }

    /// The furthest we can scroll: until the last line is at the bottom.
    fn max_scroll(&self) -> usize {
        self.page.lines.len().saturating_sub(self.text_height())
    }

    fn scroll_down(&mut self, lines: usize) {
        self.scroll = (self.scroll + lines).min(self.max_scroll());
    }

    fn scroll_up(&mut self, lines: usize) {
        self.scroll = self.scroll.saturating_sub(lines);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    /// A page with `count` paragraphs, "Line 1" to "Line <count>", one per line.
    fn lines_page(count: usize) -> Document {
        let html: String = (1..=count)
            .map(|n| format!("<div>Line {n}</div>"))
            .collect();
        Document::parse(&html)
    }

    fn url() -> Url {
        Url::parse("https://example.com/").expect("valid URL")
    }

    fn press(viewer: &mut Viewer, code: KeyCode) -> Action {
        viewer.handle_key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    /// Draws the viewer on a fake terminal and returns the screen as text.
    fn screen(viewer: &Viewer) -> Vec<String> {
        let backend = TestBackend::new(viewer.width, viewer.height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        terminal.draw(|frame| viewer.draw(frame)).expect("draw");
        let buffer = terminal.backend().buffer();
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

    #[test]
    fn shows_the_top_of_the_page_and_a_status_bar() {
        let (document, url) = (lines_page(10), url());
        // 5 rows: 4 for text and 1 for the status bar.
        let viewer = Viewer::new(&document, &url, 60, 5);
        let screen = screen(&viewer);

        assert_eq!(screen[..4], ["Line 1", "Line 2", "Line 3", "Line 4"]);
        assert!(screen[4].contains("https://example.com/"), "{}", screen[4]);
        assert!(screen[4].contains("Top"), "{}", screen[4]);
    }

    #[test]
    fn j_and_k_scroll_by_one_line() {
        let (document, url) = (lines_page(10), url());
        let mut viewer = Viewer::new(&document, &url, 60, 5);

        press(&mut viewer, KeyCode::Char('j'));
        press(&mut viewer, KeyCode::Down);
        assert_eq!(screen(&viewer)[0], "Line 3");

        press(&mut viewer, KeyCode::Char('k'));
        assert_eq!(screen(&viewer)[0], "Line 2");
    }

    #[test]
    fn scrolling_stops_at_the_ends() {
        let (document, url) = (lines_page(10), url());
        let mut viewer = Viewer::new(&document, &url, 60, 5);

        press(&mut viewer, KeyCode::Up);
        assert_eq!(viewer.scroll, 0);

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
        let (document, url) = (lines_page(20), url());
        let mut viewer = Viewer::new(&document, &url, 60, 5);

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
        let (document, url) = (lines_page(20), url());
        let mut viewer = Viewer::new(&document, &url, 60, 5);

        press(&mut viewer, KeyCode::End);
        assert_eq!(screen(&viewer)[3], "Line 20");
        press(&mut viewer, KeyCode::Home);
        assert_eq!(screen(&viewer)[0], "Line 1");
        press(&mut viewer, KeyCode::Char('G'));
        assert_eq!(screen(&viewer)[3], "Line 20");
    }

    #[test]
    fn short_pages_do_not_scroll() {
        let (document, url) = (lines_page(2), url());
        let mut viewer = Viewer::new(&document, &url, 60, 5);
        press(&mut viewer, KeyCode::Char(' '));
        assert_eq!(viewer.scroll, 0);
        assert!(screen(&viewer)[4].contains("All"));
    }

    #[test]
    fn q_escape_and_ctrl_c_quit() {
        let (document, url) = (lines_page(2), url());
        let mut viewer = Viewer::new(&document, &url, 60, 5);
        assert_eq!(press(&mut viewer, KeyCode::Char('j')), Action::Continue);
        assert_eq!(press(&mut viewer, KeyCode::Char('q')), Action::Quit);
        assert_eq!(press(&mut viewer, KeyCode::Esc), Action::Quit);
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(viewer.handle_key(ctrl_c), Action::Quit);
    }

    #[test]
    fn resizing_rewraps_the_text() {
        let document = Document::parse("<p>one two three four five six seven eight</p>");
        let url = url();
        let mut viewer = Viewer::new(&document, &url, 40, 5);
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
        let (document, url) = (lines_page(20), url());
        let mut viewer = Viewer::new(&document, &url, 60, 5);
        press(&mut viewer, KeyCode::End);

        viewer.resize(60, 8);
        assert_eq!(screen(&viewer)[6], "Line 20");
        viewer.resize(60, 4);
        assert_eq!(screen(&viewer)[2], "Line 20");
    }

    #[test]
    fn wide_characters_are_drawn_in_two_cells() {
        let document = Document::parse("<p>日本語 text</p>");
        let url = url();
        let viewer = Viewer::new(&document, &url, 20, 3);
        // Each character takes two cells; the second shows as a blank here.
        // So "語" is followed by its blank cell and then the real space.
        assert_eq!(screen(&viewer)[0], "日 本 語  text");
    }
}
