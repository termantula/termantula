//! The page viewer: what is on screen, and how keys move around it.

use engine::Page;
use paint::{DisplayList, Grid};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Alignment, Constraint, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use url::Url;

use crate::colors::{Background, DEFAULT_PAGE_BACKGROUND, terminal_style};

/// The keys, as shown in the status bar.
const KEY_HELP: &str = "tab/enter links  bksp back  q quit";

/// How the selected link looks, on top of its own style.
const SELECTED_STYLE: Style = Style::new().add_modifier(Modifier::REVERSED);

/// What the event loop should do after a key press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Action {
    Continue,
    Quit,
    /// Load this page and show it with [`Viewer::open_page`].
    Open(Url),
}

/// A page we can go back to.
struct PageState {
    content: Page,
    url: Url,
    scroll: usize,
    selected: Option<usize>,
}

/// One step back in the history.
enum HistoryEntry {
    /// A different page. Boxed (kept on the heap) because a whole page is
    /// much bigger than a `Position`, and every entry would otherwise take
    /// up as much room as the biggest kind.
    Page(Box<PageState>),
    /// Another place on the current page, before following a `#id` link.
    Position {
        scroll: usize,
        selected: Option<usize>,
    },
}

/// A page on screen: where it is scrolled to, which link is selected, and
/// the history of pages before it.
pub(crate) struct Viewer {
    /// The loaded page: its document and styles.
    content: Page,
    /// The page's address. Unlike `content.url`, it changes when a `#id`
    /// link moves within the page.
    url: Url,
    /// The page painted at the current terminal width: what to draw, and
    /// its links and `#id` targets.
    page: DisplayList,
    /// `page` drawn into cells.
    grid: Grid,
    /// How many rows of `grid` there are to scroll through: all but the
    /// blank ones at the end.
    rows: usize,
    /// Whether the terminal is dark or light, which page colours are
    /// adjusted for.
    background: Background,
    /// The index of the first line on screen.
    scroll: usize,
    /// The link that Enter follows, as an index in `page.links`.
    selected: Option<usize>,
    /// A message for the status bar, such as an error. Cleared by the next key.
    message: Option<String>,
    /// Where Backspace goes, most recent last.
    history: Vec<HistoryEntry>,
    /// The terminal's size, in cells.
    width: u16,
    height: u16,
}

impl Viewer {
    /// Creates a viewer showing `content`, for a terminal of the given size
    /// and background.
    pub(crate) fn new(
        mut content: Page,
        width: u16,
        height: u16,
        background: Background,
    ) -> Viewer {
        content.resize(viewport(width, height));
        let page = content.paint(usize::from(width));
        let grid = Grid::new(&page);
        let mut viewer = Viewer {
            rows: grid.lines().len(),
            page,
            grid,
            background,
            url: content.url.clone(),
            content,
            scroll: 0,
            selected: None,
            message: None,
            history: Vec::new(),
            width,
            height,
        };
        viewer.jump_to_fragment();
        viewer
    }

    /// Shows a newly loaded page. The current page goes into the history.
    pub(crate) fn open_page(&mut self, mut content: Page) {
        content.resize(viewport(self.width, self.height));
        // `mem::replace` swaps the new page in and hands back the old one,
        // so it can move into the history without being copied.
        let url = content.url.clone();
        let old = PageState {
            content: std::mem::replace(&mut self.content, content),
            url: std::mem::replace(&mut self.url, url),
            scroll: self.scroll,
            selected: self.selected,
        };
        self.history.push(HistoryEntry::Page(Box::new(old)));
        self.scroll = 0;
        self.selected = None;
        self.message = None;
        self.rerender();
        self.jump_to_fragment();
    }

    /// Sets the status bar message, until the next key press.
    pub(crate) fn set_message(&mut self, message: String) {
        self.message = Some(message);
    }

    /// Handles one key press.
    pub(crate) fn handle_key(&mut self, key: KeyEvent) -> Action {
        self.message = None;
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

            KeyCode::Tab => self.select_next(),
            KeyCode::BackTab => self.select_previous(),
            KeyCode::Enter => return self.follow_selected(),
            KeyCode::Backspace => self.back(),
            _ => {}
        }
        Action::Continue
    }

    /// Restyles and re-renders the page for a new terminal size, keeping
    /// roughly the same part of the page on screen. (`@media` rules may
    /// depend on the height as well as the width.)
    pub(crate) fn resize(&mut self, width: u16, height: u16) {
        let old_len = self.rows.max(1);
        let was_at_bottom = self.scroll > 0 && self.scroll >= self.max_scroll();
        let size_changed = (width, height) != (self.width, self.height);
        self.width = width;
        self.height = height;
        if size_changed {
            self.content.resize(viewport(width, height));
            self.rerender();
        }
        self.scroll = if was_at_bottom {
            self.max_scroll()
        } else {
            (self.scroll * self.rows / old_len).min(self.max_scroll())
        };
    }

    /// Draws the visible lines and, on the bottom row, the status bar.
    pub(crate) fn draw(&self, frame: &mut Frame) {
        let [text_area, status_area] =
            Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(frame.area());

        let visible: Vec<Line> = (self.scroll..self.rows)
            .take(usize::from(text_area.height))
            .map(|index| self.styled_line(index))
            .collect();
        frame.render_widget(Paragraph::new(visible), text_area);

        // The left of the status bar: a message, or else the selected link's
        // address, or else the page's.
        let left = match (&self.message, self.selected) {
            (Some(message), _) => message.clone(),
            (None, Some(selected)) => self.page.links[selected].url.clone(),
            (None, None) => self.url.to_string(),
        };
        let right = format!(" {}  {} ", self.position(), KEY_HELP);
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

    /// Row `index` of the page, in the page's styles, with the selected
    /// link highlighted.
    fn styled_line(&self, index: usize) -> Line<'_> {
        let cells = self.grid.row(index);
        // Trailing blank cells in the default style need not be drawn.
        let used = cells
            .iter()
            .rposition(|cell| cell.symbol != " " || cell.style != Default::default())
            .map_or(0, |last| last + 1);

        let is_selected = |cell: &paint::Cell| cell.link.is_some() && cell.link == self.selected;
        let page_background = self.page.canvas.unwrap_or(DEFAULT_PAGE_BACKGROUND);

        // Runs of cells that look the same become one span.
        let mut spans = Vec::new();
        let mut start = 0;
        while start < used {
            let first = &cells[start];
            let selected = is_selected(first);
            let mut end = start;
            let mut text = String::new();
            while end < used
                && cells[end].style == first.style
                && is_selected(&cells[end]) == selected
            {
                text.push_str(&cells[end].symbol);
                end += 1;
            }
            let mut style = terminal_style(&first.style, self.background, page_background);
            if selected {
                style = style.patch(SELECTED_STYLE);
            }
            spans.push(Span::styled(text, style));
            start = end;
        }
        Line::from(spans)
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

    /// Lays out and paints the current document at the current width.
    fn rerender(&mut self) {
        self.page = self.content.paint(usize::from(self.width));
        self.grid = Grid::new(&self.page);
        self.rows = self.grid.lines().len();
        self.scroll = self.scroll.min(self.max_scroll());
    }

    /// The first line a link is on, if it is shown at all.
    fn link_line(&self, link: usize) -> Option<usize> {
        self.page.links[link].spans.first().map(|span| span.row)
    }

    /// Whether any of a link is on screen.
    fn link_is_visible(&self, link: usize) -> bool {
        let screen = self.scroll..self.scroll + self.text_height();
        self.page.links[link]
            .spans
            .iter()
            .any(|span| screen.contains(&span.row))
    }

    /// Tab: selects the next link. If the selected link is off screen,
    /// starts from the first link on screen instead.
    fn select_next(&mut self) {
        let count = self.page.links.len();
        let next = match self.selected {
            Some(selected) if self.link_is_visible(selected) => Some((selected + 1) % count),
            _ => (0..count)
                .find(|&link| self.link_line(link).is_some_and(|line| line >= self.scroll))
                .or(if count > 0 { Some(0) } else { None }),
        };
        self.select(next);
    }

    /// Shift-Tab: selects the previous link, or the last link on screen.
    fn select_previous(&mut self) {
        let count = self.page.links.len();
        let bottom = self.scroll + self.text_height();
        let previous = match self.selected {
            Some(selected) if self.link_is_visible(selected) => {
                Some((selected + count - 1) % count)
            }
            _ => (0..count)
                .rev()
                .find(|&link| self.link_line(link).is_some_and(|line| line < bottom))
                .or(count.checked_sub(1)),
        };
        self.select(previous);
    }

    /// Selects a link and scrolls it into view.
    fn select(&mut self, link: Option<usize>) {
        let Some(link) = link else {
            self.message = Some("No links on this page".to_string());
            return;
        };
        self.selected = Some(link);
        if let Some(line) = self.link_line(link) {
            if line < self.scroll {
                self.scroll = line;
            } else if line >= self.scroll + self.text_height() {
                self.scroll = line + 1 - self.text_height();
            }
            self.scroll = self.scroll.min(self.max_scroll());
        }
    }

    /// Enter: follows the selected link.
    fn follow_selected(&mut self) -> Action {
        let Some(selected) = self.selected else {
            self.message = Some("Press Tab to select a link".to_string());
            return Action::Continue;
        };
        let address = &self.page.links[selected].url;
        let Ok(target) = Url::parse(address) else {
            self.message = Some(format!("Not a valid address: {address}"));
            return Action::Continue;
        };

        // A link to another place on this page (`#history`) just scrolls.
        if target.fragment().is_some() && same_document(&target, &self.url) {
            self.history.push(HistoryEntry::Position {
                scroll: self.scroll,
                selected: self.selected,
            });
            self.url = target;
            self.selected = None;
            self.jump_to_fragment();
            return Action::Continue;
        }
        Action::Open(target)
    }

    /// Backspace: goes back to the previous page or position.
    fn back(&mut self) {
        match self.history.pop() {
            Some(HistoryEntry::Page(state)) => {
                self.content = state.content;
                // The terminal may have been resized since.
                self.content.resize(viewport(self.width, self.height));
                self.url = state.url;
                self.rerender();
                self.scroll = state.scroll.min(self.max_scroll());
                self.selected = state.selected;
            }
            Some(HistoryEntry::Position { scroll, selected }) => {
                self.scroll = scroll.min(self.max_scroll());
                self.selected = selected;
            }
            None => self.message = Some("Nothing to go back to".to_string()),
        }
    }

    /// Scrolls to the element named by the URL's `#fragment`, if it has one.
    /// See https://html.spec.whatwg.org/multipage/browsing-the-web.html#scroll-to-the-fragment-identifier
    fn jump_to_fragment(&mut self) {
        let Some(fragment) = self.url.fragment() else {
            return;
        };
        // Look the id up as written, then percent-decoded (`%E2%80%93` is "–").
        let decoded = percent_decode(fragment);
        let line = self
            .page
            .anchors
            .get(fragment)
            .or_else(|| self.page.anchors.get(&decoded));

        if let Some(&line) = line {
            self.scroll = line.min(self.max_scroll());
        } else if fragment.is_empty() || fragment.eq_ignore_ascii_case("top") {
            self.scroll = 0;
        } else {
            self.message = Some(format!("No #{decoded} on this page"));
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
        self.rows.saturating_sub(self.text_height())
    }

    fn scroll_down(&mut self, lines: usize) {
        self.scroll = (self.scroll + lines).min(self.max_scroll());
    }

    fn scroll_up(&mut self, lines: usize) {
        self.scroll = self.scroll.saturating_sub(lines);
    }
}

/// The viewport for a terminal of this size, which `@media` rules are
/// tested against.
fn viewport(width: u16, height: u16) -> engine::Viewport {
    engine::viewport_for_cells(usize::from(width), usize::from(height))
}

/// Whether two URLs are the same document, ignoring their `#fragment`s.
fn same_document(a: &Url, b: &Url) -> bool {
    let mut a = a.clone();
    let mut b = b.clone();
    a.set_fragment(None);
    b.set_fragment(None);
    a == b
}

/// Decodes `%XX` escapes in a URL fragment, such as `%E2%80%93` for "–".
/// Anything that is not a valid escape is kept as it is.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        // The two characters after a `%`, if they are both hex digits.
        let escape = bytes
            .get(index + 1..index + 3)
            .filter(|hex| hex.iter().all(u8::is_ascii_hexdigit))
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (bytes[index], escape) {
            (b'%', Some(byte)) => {
                decoded.push(byte);
                index += 3;
            }
            (byte, _) => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;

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
    fn viewer(html: &str) -> Viewer {
        Viewer::new(
            Page::from_html(html, url(), engine::Viewport::default()),
            100,
            5,
            Background::Dark,
        )
    }

    fn press(viewer: &mut Viewer, code: KeyCode) -> Action {
        viewer.handle_key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    /// Draws the viewer on a fake terminal and returns what is on it.
    fn draw(viewer: &Viewer) -> Buffer {
        let backend = TestBackend::new(viewer.width, viewer.height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        terminal.draw(|frame| viewer.draw(frame)).expect("draw");
        terminal.backend().buffer().clone()
    }

    /// The screen as text, one string per row.
    fn screen(viewer: &Viewer) -> Vec<String> {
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
        let viewer = Viewer::new(lines_page(10), 100, 5, Background::Dark);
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
        let mut viewer = Viewer::new(lines_page(10), 100, 5, Background::Dark);

        press(&mut viewer, KeyCode::Char('j'));
        press(&mut viewer, KeyCode::Down);
        assert_eq!(screen(&viewer)[0], "Line 3");

        press(&mut viewer, KeyCode::Char('k'));
        assert_eq!(screen(&viewer)[0], "Line 2");
    }

    #[test]
    fn scrolling_stops_at_the_ends() {
        let mut viewer = Viewer::new(lines_page(10), 100, 5, Background::Dark);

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
        let mut viewer = Viewer::new(lines_page(20), 100, 5, Background::Dark);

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
        let mut viewer = Viewer::new(lines_page(20), 100, 5, Background::Dark);

        press(&mut viewer, KeyCode::End);
        assert_eq!(screen(&viewer)[3], "Line 20");
        press(&mut viewer, KeyCode::Home);
        assert_eq!(screen(&viewer)[0], "Line 1");
        press(&mut viewer, KeyCode::Char('G'));
        assert_eq!(screen(&viewer)[3], "Line 20");
    }

    #[test]
    fn short_pages_do_not_scroll() {
        let mut viewer = Viewer::new(lines_page(2), 100, 5, Background::Dark);
        press(&mut viewer, KeyCode::Char(' '));
        assert_eq!(viewer.scroll, 0);
        assert!(screen(&viewer)[4].contains("All"));
    }

    #[test]
    fn q_escape_and_ctrl_c_quit() {
        let mut viewer = Viewer::new(lines_page(2), 100, 5, Background::Dark);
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
        let mut viewer = Viewer::new(document, 40, 5, Background::Dark);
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
        let mut viewer = Viewer::new(lines_page(20), 100, 5, Background::Dark);
        press(&mut viewer, KeyCode::End);

        viewer.resize(100, 8);
        assert_eq!(screen(&viewer)[6], "Line 20");
        viewer.resize(100, 4);
        assert_eq!(screen(&viewer)[2], "Line 20");
    }

    #[test]
    fn wide_characters_are_drawn_in_two_cells() {
        let document = Page::from_html("<p>日本語 text</p>", url(), engine::Viewport::default());
        let viewer = Viewer::new(document, 20, 3, Background::Dark);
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
        assert_eq!(viewer.selected, None);

        press(&mut viewer, KeyCode::Tab);
        assert_eq!(viewer.selected, Some(0));
        press(&mut viewer, KeyCode::Tab);
        assert_eq!(viewer.selected, Some(1));
        press(&mut viewer, KeyCode::Tab);
        assert_eq!(viewer.selected, Some(0));
        press(&mut viewer, KeyCode::BackTab);
        assert_eq!(viewer.selected, Some(1));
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
        assert_eq!(viewer.selected, Some(16));

        // Going past the last link wraps to the first and scrolls up to it.
        for _ in 0..4 {
            press(&mut viewer, KeyCode::Tab);
        }
        assert_eq!(viewer.selected, Some(0));
        assert_eq!(viewer.scroll, 0);
    }

    #[test]
    fn enter_follows_the_selected_link() {
        let mut viewer = viewer(LINKS);
        assert_eq!(press(&mut viewer, KeyCode::Enter), Action::Continue);
        assert!(viewer.message.is_some(), "explains how to select a link");

        press(&mut viewer, KeyCode::Tab);
        let expected = Url::parse("https://example.com/one").expect("valid URL");
        assert_eq!(press(&mut viewer, KeyCode::Enter), Action::Open(expected));
    }

    #[test]
    fn backspace_goes_back_to_the_previous_page_and_place() {
        let mut viewer = Viewer::new(lines_page(20), 100, 5, Background::Dark);
        press(&mut viewer, KeyCode::Char(' '));
        let other = Url::parse("https://example.com/other").expect("valid URL");
        viewer.open_page(Page::from_html(
            "<p>Other page</p>",
            other,
            engine::Viewport::default(),
        ));
        assert_eq!(screen(&viewer)[0], "Other page");

        press(&mut viewer, KeyCode::Backspace);
        assert_eq!(screen(&viewer)[0], "Line 4");
        assert_eq!(viewer.url, url());

        press(&mut viewer, KeyCode::Backspace);
        assert!(viewer.message.is_some(), "nothing more to go back to");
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
        assert_eq!(viewer.scroll, 0);
        assert_eq!(viewer.selected, Some(0));
    }

    #[test]
    fn opening_a_page_clears_the_loading_message() {
        let mut viewer = Viewer::new(lines_page(2), 100, 5, Background::Dark);
        viewer.set_message("Loading ...".to_string());
        let other = Url::parse("https://example.com/other").expect("valid URL");
        viewer.open_page(Page::from_html(
            "<p>Other</p>",
            other,
            engine::Viewport::default(),
        ));
        assert!(
            !screen(&viewer)[4].contains("Loading"),
            "{}",
            screen(&viewer)[4]
        );
    }

    #[test]
    fn opening_a_url_with_a_fragment_scrolls_to_it() {
        let mut viewer = Viewer::new(lines_page(2), 100, 5, Background::Dark);
        let mut html: String = (1..=20).map(|n| format!("<div>Line {n}</div>")).collect();
        html += r#"<h2 id="notes">Notes</h2>"#;
        let target = Url::parse("https://example.com/other#notes").expect("valid URL");
        viewer.open_page(Page::from_html(&html, target, engine::Viewport::default()));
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

        let viewer = Viewer::new(
            Page::from_html(&html, target, engine::Viewport::default()),
            100,
            5,
            Background::Dark,
        );
        assert!(screen(&viewer).iter().any(|row| row == "Early years"));
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("a%20b%E2%80%93c"), "a b–c");
        // Bad escapes are left as they are.
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
        assert_eq!(percent_decode("%+4"), "%+4");
    }

    #[test]
    fn a_missing_fragment_shows_a_message() {
        let target = Url::parse("https://example.com/page#nowhere").expect("valid URL");
        let mut page = lines_page(2);
        page.url = target;
        let viewer = Viewer::new(page, 100, 5, Background::Dark);
        assert!(screen(&viewer)[4].contains("No #nowhere on this page"));
    }

    #[test]
    fn tab_on_a_page_without_links_says_so() {
        let mut viewer = Viewer::new(lines_page(2), 100, 5, Background::Dark);
        press(&mut viewer, KeyCode::Tab);
        assert!(screen(&viewer)[4].contains("No links"));
    }
}
