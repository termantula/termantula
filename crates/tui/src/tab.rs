//! A tab: one page on screen, how it is scrolled, the selected link, and
//! the tab's history.

use engine::Page;
use paint::{DisplayList, Grid};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use url::Url;

use crate::colors::{Background, DEFAULT_PAGE_BACKGROUND, terminal_style};
use crate::history::{Direction, History, Place, Position};

/// How the selected link looks, on top of its own style.
const SELECTED_STYLE: Style = Style::new().add_modifier(Modifier::REVERSED);

/// What a tab asks the browser to do after an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Nothing more.
    Done,
    /// Show this in the status bar.
    Message(String),
    /// Load a page, then hand it to [`Tab::loaded`].
    Load(Request),
}

/// A page to load for a tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Request {
    /// A URL, or a local file's path, as `engine::load` takes.
    pub(crate) address: String,
    pub(crate) kind: LoadKind,
}

/// Why a page is being loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoadKind {
    /// A new page, such as a link's.
    New,
    /// A page in the history that is no longer kept in memory.
    History(Position),
    /// A page for a new tab, which the browser makes.
    NewTab,
}

/// One page on screen and its history.
pub(crate) struct Tab {
    /// The loaded page: its document and styles.
    content: Page,
    /// The page's address. Unlike `content.url`, it changes when a `#id`
    /// link moves within the page.
    pub(crate) url: Url,
    /// The page painted at the current width: what to draw, and its links
    /// and `#id` targets.
    page: DisplayList,
    /// `page` drawn into cells.
    grid: Grid,
    /// How many rows of `grid` there are to scroll through: all but the
    /// blank ones at the end.
    rows: usize,
    /// The index of the first line on screen.
    pub(crate) scroll: usize,
    /// The link that Enter follows, as an index in `page.links`.
    pub(crate) selected: Option<usize>,
    /// Where Back and Forward go.
    history: History,
    /// The width the page is painted at, in cells.
    width: u16,
    /// How many rows of the page fit on screen.
    height: usize,
    /// The size media queries are tested against.
    viewport: engine::Viewport,
}

impl Tab {
    /// A tab showing `content`, painted `width` cells wide with `height`
    /// rows on screen, and styled for `viewport`. The [`Outcome`] says if
    /// the URL's `#fragment` could not be found.
    pub(crate) fn new(
        mut content: Page,
        width: u16,
        height: usize,
        viewport: engine::Viewport,
    ) -> (Tab, Outcome) {
        content.resize(viewport);
        let page = content.paint(usize::from(width));
        let grid = Grid::new(&page);
        let url = content.url.clone();
        let mut tab = Tab {
            rows: grid.lines().len(),
            page,
            grid,
            history: History::new(Place::top(url.clone())),
            url,
            content,
            scroll: 0,
            selected: None,
            width,
            height,
            viewport,
        };
        let outcome = tab.jump_to_fragment();
        (tab, outcome)
    }

    /// Shows a loaded page. A new page goes into the history after the one
    /// on screen; a page from the history goes back to its place there.
    pub(crate) fn loaded(&mut self, kind: LoadKind, content: Page) -> Outcome {
        match kind {
            // (The browser makes new tabs; one handed to a tab replaces its page.)
            LoadKind::New | LoadKind::NewTab => self.open(content),
            LoadKind::History(position) => match self.history.place_at(position) {
                Some(place) => {
                    let place = place.clone();
                    self.show_page(content, place, position)
                }
                // The history changed while the page loaded: show it as new.
                None => self.open(content),
            },
        }
    }

    /// Shows a new page, after the one on screen in the history.
    fn open(&mut self, mut content: Page) -> Outcome {
        self.save_place();
        content.resize(self.viewport);
        let url = content.url.clone();
        let old = std::mem::replace(&mut self.content, content);
        self.history.push_page(Place::top(url.clone()), old);
        self.url = url;
        self.scroll = 0;
        self.selected = None;
        self.rerender();
        self.jump_to_fragment()
    }

    /// Shows `content`, a page from the history, at `place`, which is at
    /// `position` in the history.
    fn show_page(&mut self, mut content: Page, place: Place, position: Position) -> Outcome {
        self.save_place();
        // The terminal may have been resized since.
        content.resize(self.viewport);
        let old = std::mem::replace(&mut self.content, content);
        self.history.go(position, Some(old));
        self.url = place.url;
        self.rerender();
        self.scroll = place.scroll.min(self.max_scroll());
        self.selected = place.selected.filter(|&link| link < self.page.links.len());
        Outcome::Done
    }

    /// Back or Forward: goes to the previous or next place in the history.
    pub(crate) fn go(&mut self, direction: Direction) -> Outcome {
        let Some(target) = self.history.target(direction) else {
            return Outcome::Message(
                match direction {
                    Direction::Back => "Nothing to go back to",
                    Direction::Forward => "Nothing to go forward to",
                }
                .to_string(),
            );
        };
        let Some(place) = self.history.place_at(target).cloned() else {
            return Outcome::Done;
        };
        if self.history.is_on_this_page(target) {
            self.save_place();
            self.history.go(target, None);
            self.url = place.url;
            self.scroll = place.scroll.min(self.max_scroll());
            self.selected = place.selected;
            return Outcome::Done;
        }
        match self.history.take_page(target) {
            Some(content) => self.show_page(content, place, target),
            None => Outcome::Load(Request {
                address: place.url.to_string(),
                kind: LoadKind::History(target),
            }),
        }
    }

    /// Records how the page on screen is scrolled in the history, so that
    /// coming back to it returns to the same place.
    fn save_place(&mut self) {
        self.history.save(Place {
            url: self.url.clone(),
            scroll: self.scroll,
            selected: self.selected,
        });
    }

    /// Repaints the page for a new size, keeping roughly the same part of it
    /// on screen.
    pub(crate) fn resize(&mut self, width: u16, height: usize, viewport: engine::Viewport) {
        let old_rows = self.rows.max(1);
        let was_at_bottom = self.scroll > 0 && self.scroll >= self.max_scroll();
        let changed = (width, height, viewport) != (self.width, self.height, self.viewport);
        self.width = width;
        self.height = height;
        self.viewport = viewport;
        if changed {
            self.content.resize(viewport);
            self.rerender();
        }
        self.scroll = if was_at_bottom {
            self.max_scroll()
        } else {
            (self.scroll * self.rows / old_rows).min(self.max_scroll())
        };
    }

    /// Draws the page's visible lines in `area`, with colours adjusted for
    /// a terminal with `background`.
    pub(crate) fn draw(&self, frame: &mut Frame, area: Rect, background: Background) {
        let visible: Vec<Line> = (self.scroll..self.rows)
            .take(usize::from(area.height))
            .map(|index| self.styled_line(index, background))
            .collect();
        frame.render_widget(Paragraph::new(visible), area);
    }

    /// The address to show in the status bar: the selected link's, or else
    /// the page's.
    pub(crate) fn status_address(&self) -> String {
        match self.selected {
            Some(selected) => self.page.links[selected].url.clone(),
            None => self.url.to_string(),
        }
    }

    /// Row `index` of the page, in the page's styles, with the selected
    /// link highlighted.
    fn styled_line(&self, index: usize, background: Background) -> Line<'_> {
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
            let mut style = terminal_style(&first.style, background, page_background);
            if selected {
                style = style.patch(SELECTED_STYLE);
            }
            spans.push(Span::styled(text, style));
            start = end;
        }
        Line::from(spans)
    }

    /// Where we are in the page, like `Top`, `Bot`, `All` or `42%`.
    pub(crate) fn position(&self) -> String {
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
        let screen = self.scroll..self.scroll + self.height;
        self.page.links[link]
            .spans
            .iter()
            .any(|span| screen.contains(&span.row))
    }

    /// Tab: selects the next link. If the selected link is off screen,
    /// starts from the first link on screen instead.
    pub(crate) fn select_next(&mut self) -> Outcome {
        let count = self.page.links.len();
        let next = match self.selected {
            Some(selected) if self.link_is_visible(selected) => Some((selected + 1) % count),
            _ => (0..count)
                .find(|&link| self.link_line(link).is_some_and(|line| line >= self.scroll))
                .or(if count > 0 { Some(0) } else { None }),
        };
        self.select(next)
    }

    /// Shift-Tab: selects the previous link, or the last link on screen.
    pub(crate) fn select_previous(&mut self) -> Outcome {
        let count = self.page.links.len();
        let bottom = self.scroll + self.height;
        let previous = match self.selected {
            Some(selected) if self.link_is_visible(selected) => {
                Some((selected + count - 1) % count)
            }
            _ => (0..count)
                .rev()
                .find(|&link| self.link_line(link).is_some_and(|line| line < bottom))
                .or(count.checked_sub(1)),
        };
        self.select(previous)
    }

    /// Selects a link and scrolls it into view.
    fn select(&mut self, link: Option<usize>) -> Outcome {
        let Some(link) = link else {
            return Outcome::Message("No links on this page".to_string());
        };
        self.selected = Some(link);
        if let Some(line) = self.link_line(link) {
            if line < self.scroll {
                self.scroll = line;
            } else if line >= self.scroll + self.height {
                self.scroll = line + 1 - self.height;
            }
            self.scroll = self.scroll.min(self.max_scroll());
        }
        Outcome::Done
    }

    /// Enter: follows the selected link.
    pub(crate) fn follow_selected(&mut self) -> Outcome {
        let target = match self.selected_link() {
            Ok(target) => target,
            Err(message) => return Outcome::Message(message),
        };

        // A link to another place on this page (`#history`) just scrolls.
        if target.fragment().is_some() && same_document(&target, &self.url) {
            self.save_place();
            self.history.push_place(Place::top(target.clone()));
            self.url = target;
            self.selected = None;
            return self.jump_to_fragment();
        }
        Outcome::Load(Request {
            address: target.to_string(),
            kind: LoadKind::New,
        })
    }

    /// The links on screen, for link hints: each link's index, and the row
    /// on screen (from 0) and column where it first shows.
    pub(crate) fn visible_links(&self) -> Vec<(usize, usize, usize)> {
        let screen = self.scroll..self.scroll + self.height;
        self.page
            .links
            .iter()
            .enumerate()
            .filter_map(|(index, link)| {
                let span = link.spans.iter().find(|span| screen.contains(&span.row))?;
                Some((index, span.row - self.scroll, span.start))
            })
            .collect()
    }

    /// Selects link `link` (an index in the page's links), without
    /// scrolling.
    pub(crate) fn select_link(&mut self, link: usize) {
        if link < self.page.links.len() {
            self.selected = Some(link);
        }
    }

    /// The selected link's address, or a message saying why there is none.
    pub(crate) fn selected_link(&self) -> Result<Url, String> {
        let Some(selected) = self.selected else {
            return Err("Press Tab to select a link".to_string());
        };
        let address = &self.page.links[selected].url;
        Url::parse(address).map_err(|_| format!("Not a valid address: {address}"))
    }

    /// The page's title, or its address if it has none.
    pub(crate) fn title(&self) -> String {
        self.content.title().unwrap_or_else(|| self.url.to_string())
    }

    /// Scrolls to the element named by the URL's `#fragment`, if it has one.
    /// See https://html.spec.whatwg.org/multipage/browsing-the-web.html#scroll-to-the-fragment-identifier
    fn jump_to_fragment(&mut self) -> Outcome {
        let Some(fragment) = self.url.fragment() else {
            return Outcome::Done;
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
            return Outcome::Message(format!("No #{decoded} on this page"));
        }
        Outcome::Done
    }

    /// How far a page down moves: a screenful, less one line of overlap.
    pub(crate) fn page_step(&self) -> usize {
        self.height.saturating_sub(1).max(1)
    }

    /// The furthest we can scroll: until the last line is at the bottom.
    fn max_scroll(&self) -> usize {
        self.rows.saturating_sub(self.height)
    }

    pub(crate) fn scroll_down(&mut self, lines: usize) {
        self.scroll = (self.scroll + lines).min(self.max_scroll());
    }

    pub(crate) fn scroll_up(&mut self, lines: usize) {
        self.scroll = self.scroll.saturating_sub(lines);
    }

    pub(crate) fn scroll_to_top(&mut self) {
        self.scroll = 0;
    }

    pub(crate) fn scroll_to_bottom(&mut self) {
        self.scroll = self.max_scroll();
    }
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

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("a%20b%E2%80%93c"), "a b–c");
        // Bad escapes are left as they are.
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
        assert_eq!(percent_decode("%+4"), "%+4");
    }
}
