//! A tab: one page on screen, how it is scrolled, the selected link, and
//! the tab's history.

use std::time::{Duration, Instant};

use engine::{Navigation, NodeId, Page};
use layout::ScreenColors;
use paint::{DisplayList, Grid};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use url::Url;

use crate::colors::{Background, DEFAULT_PAGE_BACKGROUND, terminal_style};
use crate::history::{Direction, History, Place, Position};
use crate::images::{Images, Key, Status};
use crate::search::{self, Match};

mod controls;

pub(crate) use controls::{Choice, Edit};

/// How the selected link looks, on top of its own style.
/// What the status bar says of something that only works with JavaScript,
/// where it is off.
pub(crate) const NEEDS_JS: &str = "This needs JavaScript: press J to turn it on for this site";

const SELECTED_STYLE: Style = Style::new().add_modifier(Modifier::REVERSED);

/// How the current search match looks: dark on yellow, like link hints.
const CURRENT_MATCH_STYLE: Style = Style::new()
    .fg(ratatui::style::Color::Black)
    .bg(ratatui::style::Color::Yellow);

/// How the other search matches look, on top of their own style.
const MATCH_STYLE: Style = Style::new().add_modifier(Modifier::REVERSED);

/// A search on the page (`/`).
struct Search {
    query: String,
    /// Where it is found, top to bottom.
    matches: Vec<Match>,
    /// The match `n` and `N` move from, as an index in `matches`.
    current: Option<usize>,
}

/// How a cell is highlighted, besides its own style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Highlight {
    None,
    SelectedLink,
    Match,
    CurrentMatch,
}

/// What a tab asks the browser to do after an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Nothing more.
    Done,
    /// Show this in the status bar.
    Message(String),
    /// Load a page, then hand it to [`Tab::loaded`].
    Load(Request),
    /// Ask for a text field's new value in the bottom prompt, then hand it
    /// to [`Tab::set_value`].
    Edit(Edit),
    /// Show a `<select>`'s options to choose from, then hand the choice to
    /// [`Tab::choose_option`].
    Choose(Choice),
}

/// A page to load for a tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Request {
    /// A URL, or a local file's path, as `engine::load` takes.
    pub(crate) address: String,
    /// For a form sent with POST, what to send.
    pub(crate) post: Option<engine::Post>,
    /// Who asked for it: you, or the page with the link or form. This
    /// decides which `SameSite` cookies are sent.
    pub(crate) initiator: engine::Initiator,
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
    /// A new page that takes the place of the one on screen in the
    /// history, as `location.replace` asks, so Back skips it.
    Replace,
}

/// One page on screen and its history.
pub(crate) struct Tab {
    /// Names the tab for as long as it is open, unlike its place in the tab
    /// bar, which changes as tabs open and close. Loads are matched up with
    /// their tab by it.
    pub(crate) id: u64,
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
    /// The link that Enter follows (or the form control it uses), as an
    /// index in `page.links`.
    pub(crate) selected: Option<usize>,
    /// Where Back and Forward go.
    history: History,
    /// The last search on this page, if any.
    search: Option<Search>,
    /// The width the page is painted at, in cells.
    width: u16,
    /// How many rows of the page fit on screen.
    height: usize,
    /// The size media queries are tested against.
    viewport: engine::Viewport,
    /// Whether the page's images are shown.
    images_shown: bool,
    /// The terminal's colours (see [`Page::set_screen_colors`]).
    screen: ScreenColors,
    /// The images the page waits for, to lay it out again when each has
    /// loaded (or failed to).
    waiting_images: Vec<Url>,
    /// The images in `page`: each at a size, and its top-left corner's row
    /// and column.
    image_places: Vec<(Key, usize, usize)>,
    /// When the page's timers last ran, to run a background tab's no more
    /// than once a second.
    timers_ran: Instant,
    /// Whether the page's scripts may have asked to go somewhere while
    /// hearing that it moved within itself (`popstate`): the browser asks
    /// on its next turn, as it does for timers, rather than at once, so a
    /// page that moves on each move doesn't loop.
    navigation_waiting: bool,
}

/// How often the timers of a page in a tab you aren't looking at may run.
/// Browsers slow such tabs down the same way, to save work.
const BACKGROUND_TIMERS: Duration = Duration::from_secs(1);

impl Tab {
    /// A tab named `id` showing `content`, painted `width` cells wide with
    /// `height` rows on screen, and styled for `viewport`, with its images
    /// if `images_shown`. The [`Outcome`] says if the URL's `#fragment`
    /// could not be found.
    /// The `sessionStorage` of the tab: its page's.
    pub(crate) fn session_storage(&self) -> &engine::Storage {
        self.content.session_storage()
    }

    pub(crate) fn new(
        id: u64,
        mut content: Page,
        width: u16,
        height: usize,
        viewport: engine::Viewport,
        images_shown: bool,
        screen: ScreenColors,
    ) -> (Tab, Outcome) {
        content.resize(viewport);
        content.set_images_shown(images_shown);
        content.set_screen_colors(screen.clone());
        let page = content.paint(usize::from(width));
        let grid = Grid::new(&page);
        let url = content.url.clone();
        let mut tab = Tab {
            id,
            rows: grid.lines().len(),
            page,
            grid,
            history: History::new(Place::top(url.clone())),
            search: None,
            url,
            content,
            scroll: 0,
            selected: None,
            width,
            height,
            viewport,
            images_shown,
            screen,
            waiting_images: Vec::new(),
            timers_ran: Instant::now(),
            image_places: Vec::new(),
            navigation_waiting: false,
        };
        tab.history_changed();
        tab.wait_for_images();
        tab.image_places = image_places(&tab.page);
        let outcome = tab.jump_to_fragment();
        (tab, outcome)
    }

    /// Shows a loaded page. A new page goes into the history after the one
    /// on screen; a page from the history goes back to its place there.
    pub(crate) fn loaded(&mut self, kind: LoadKind, content: Page) -> Outcome {
        match kind {
            // (The browser makes new tabs; one handed to a tab replaces its page.)
            LoadKind::New | LoadKind::NewTab => self.open(content),
            LoadKind::Replace => self.replace(content),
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
        content.set_images_shown(self.images_shown);
        content.set_screen_colors(self.screen.clone());
        let url = content.url.clone();
        let old = std::mem::replace(&mut self.content, content);
        self.history.push_page(Place::top(url.clone()), old);
        self.history_changed();
        self.url = url;
        self.scroll = 0;
        self.selected = None;
        // A search belongs to the page it was made on.
        self.search = None;
        self.wait_for_images();
        self.rerender();
        self.jump_to_fragment()
    }

    /// Shows a new page in place of the one on screen in the history.
    fn replace(&mut self, mut content: Page) -> Outcome {
        content.resize(self.viewport);
        content.set_images_shown(self.images_shown);
        content.set_screen_colors(self.screen.clone());
        let url = content.url.clone();
        self.content = content;
        self.history.replace_page(Place::top(url.clone()));
        self.history_changed();
        self.url = url;
        self.scroll = 0;
        self.selected = None;
        self.search = None;
        self.wait_for_images();
        self.rerender();
        self.jump_to_fragment()
    }

    /// Shows `content`, a page from the history, at `place`, which is at
    /// `position` in the history.
    fn show_page(&mut self, mut content: Page, place: Place, position: Position) -> Outcome {
        self.save_place();
        // The terminal may have been resized since.
        content.resize(self.viewport);
        // A page loaded again has its images hidden, as every new page does.
        content.set_images_shown(self.images_shown);
        content.set_screen_colors(self.screen.clone());
        let old = std::mem::replace(&mut self.content, content);
        self.history.go(position, Some(old));
        self.history_changed();
        self.url = place.url;
        self.search = None;
        // It was in the history: some of its images may have loaded since.
        self.wait_for_images();
        self.rerender();
        self.scroll = place.scroll.min(self.max_scroll());
        self.selected = place.selected.filter(|&link| link < self.page.links.len());
        Outcome::Done
    }

    /// Loads the page on screen again, to show in its place, at the same
    /// place in it. A page that answers a form is not: loading it again
    /// would not send the form.
    pub(crate) fn reload(&mut self) -> Outcome {
        if self.content.posted {
            return Outcome::Message(
                "This page is the answer to a form, so it can't be loaded again".to_string(),
            );
        }
        self.save_place();
        // Where the page is now, if its scripts moved it (`pushState`).
        Outcome::Load(Request {
            address: self.content.address().to_string(),
            post: None,
            initiator: engine::Initiator::User,
            kind: LoadKind::History(self.history.position()),
        })
    }

    /// Whether the page on screen ran its scripts.
    pub(crate) fn scripting(&self) -> bool {
        self.content.scripting()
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
        self.go_to(target)
    }

    /// Goes `steps` places back (if negative) or forward in the history,
    /// as the page's scripts asked (`history.go`); 0 loads the page again.
    /// If the history doesn't go that far, nothing happens, as in other
    /// browsers.
    pub(crate) fn traverse(&mut self, steps: i64) -> Outcome {
        if steps == 0 {
            return self.reload();
        }
        match self.history.target_by(steps) {
            Some(target) => self.go_to(target),
            None => Outcome::Done,
        }
    }

    /// Goes to `target` in the history: another place on this page, or
    /// another page.
    fn go_to(&mut self, target: Position) -> Outcome {
        let Some(place) = self.history.place_at(target).cloned() else {
            return Outcome::Done;
        };
        if self.history.is_on_this_page(target) {
            self.save_place();
            self.history.go(target, None);
            self.history_changed();
            self.tell_moved(&place.url, place.state);
            self.url = place.url;
            self.scroll = place.scroll.min(self.max_scroll());
            self.selected = place.selected;
            return Outcome::Done;
        }
        match self.history.take_page(target) {
            Some(content) => self.show_page(content, place, target),
            None => Outcome::Load(Request {
                address: place.url.to_string(),
                post: None,
                initiator: engine::Initiator::User,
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
            state: None,
        });
    }

    /// Tells the page how many places the history has now, for its
    /// scripts' `history.length`.
    fn history_changed(&mut self) {
        let (length, index) = (self.history.len(), self.history.index());
        self.content.set_history(length, index);
    }

    /// Adds the places the page's scripts made with `pushState` to the
    /// history, or changes the one on screen (`replaceState`). The page
    /// stays where it is: only its address changes.
    fn apply_history_changes(&mut self) {
        let changes = self.content.take_history_changes();
        if changes.is_empty() {
            return;
        }
        for change in changes {
            if change.replace {
                self.history
                    .change_place(change.url.clone(), Some(change.state));
            } else {
                self.save_place();
                self.history.push_place(Place {
                    url: change.url.clone(),
                    scroll: self.scroll,
                    selected: self.selected,
                    state: Some(change.state),
                });
            }
            self.url = change.url;
        }
        self.history_changed();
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
    pub(crate) fn draw(
        &self,
        frame: &mut Frame,
        area: Rect,
        background: Background,
        images: &Images,
    ) {
        let visible: Vec<Line> = (self.scroll..self.rows)
            .take(usize::from(area.height))
            .map(|index| self.styled_line(index, background))
            .collect();
        frame.render_widget(Paragraph::new(visible), area);
        // Over the blank cells left for them.
        for (key, row, column) in self.visible_images() {
            images.draw(frame, area, key, *row as i64 - self.scroll as i64, *column);
        }
    }

    /// The images on screen (if any part of them is), with their top-left
    /// corners on the page.
    pub(crate) fn visible_images(&self) -> impl Iterator<Item = &(Key, usize, usize)> {
        let screen = self.scroll..self.scroll + self.height;
        self.image_places.iter().filter(move |(key, row, _)| {
            *row < screen.end && row + usize::from(key.rows) > screen.start
        })
    }

    /// The images in the page, at the sizes they are drawn at.
    pub(crate) fn image_keys(&self) -> impl Iterator<Item = &Key> {
        self.image_places.iter().map(|(key, _, _)| key)
    }

    /// Notes that the page's images are all still to come (if they are
    /// shown), when the page changes.
    fn wait_for_images(&mut self) {
        self.waiting_images = if self.images_shown {
            self.content.image_sources()
        } else {
            Vec::new()
        };
    }

    /// Lays the page out again with the images that have loaded (or failed
    /// to) since the last time, if there are any. Ones never asked for are
    /// fetched. The part of the page on screen stays there, even if images
    /// above it change size.
    pub(crate) fn update_images(&mut self, images: &mut Images) {
        if self.waiting_images.is_empty() {
            return;
        }
        let page_url = self.content.url.clone();
        let mut changed = Vec::new();
        for url in std::mem::take(&mut self.waiting_images) {
            let changes = match images.status(&url, &page_url) {
                Status::Waiting => {
                    self.waiting_images.push(url);
                    continue;
                }
                Status::Failed => self.content.image_failed(&url),
                Status::Loaded(width, height) => self.content.image_loaded(&url, width, height),
            };
            if changes {
                changed.push(url);
            }
        }
        if changed.is_empty() {
            return;
        }
        let first_row = |places: &[(Key, usize, usize)]| {
            places
                .iter()
                .filter(|(key, _, _)| changed.contains(&key.url))
                .map(|(_, row, _)| *row)
                .min()
        };
        // The rows above the first changed image are the same before and
        // after; it is in the new page if it loaded, the old if it failed.
        let before = first_row(&self.image_places);
        let (old_rows, old_scroll) = (self.rows, self.scroll);
        self.rerender();
        let first = before
            .into_iter()
            .chain(first_row(&self.image_places))
            .min();
        if first.is_some_and(|row| row < old_scroll) {
            // It changed above the screen: move with what is on screen.
            let moved = (old_scroll + self.rows).saturating_sub(old_rows);
            self.scroll = moved.min(self.max_scroll());
        }
    }

    /// What to show in the status bar: the selected link's address, or
    /// what the selected form control is, or else the page's address.
    pub(crate) fn status_address(&self) -> String {
        match self
            .selected
            .and_then(|selected| self.page.links.get(selected))
        {
            Some(link) => match &link.target {
                paint::Target::Url { url, .. } => url.clone(),
                paint::Target::Control(node) => self.describe_control(*node),
            },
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

        // The search matches on this row, and which is current.
        let (matches, current): (&[Match], Option<Match>) = match &self.search {
            Some(search) => (
                &search.matches,
                search
                    .current
                    .and_then(|index| search.matches.get(index).copied()),
            ),
            None => (&[], None),
        };
        let row_matches: Vec<Match> = matches
            .iter()
            .filter(|found| found.row == index)
            .copied()
            .collect();
        let highlight = |column: usize| {
            let in_match =
                |found: &Match| found.row == index && (found.start..found.end).contains(&column);
            if current.as_ref().is_some_and(in_match) {
                Highlight::CurrentMatch
            } else if row_matches.iter().any(in_match) {
                Highlight::Match
            } else if cells[column].link.is_some() && cells[column].link == self.selected {
                Highlight::SelectedLink
            } else {
                Highlight::None
            }
        };
        // Matches can run past the trailing blanks, so draw up to their end.
        let used = row_matches
            .iter()
            .map(|found| found.end.min(cells.len()))
            .fold(used, usize::max);
        let page_background = self.page.canvas.unwrap_or(DEFAULT_PAGE_BACKGROUND);

        // Runs of cells that look the same become one span.
        let mut spans = Vec::new();
        let mut start = 0;
        while start < used {
            let first = &cells[start];
            let kind = highlight(start);
            let mut end = start;
            let mut text = String::new();
            while end < used && cells[end].style == first.style && highlight(end) == kind {
                text.push_str(&cells[end].symbol);
                end += 1;
            }
            let style = terminal_style(&first.style, background, page_background);
            let style = match kind {
                Highlight::None => style,
                Highlight::SelectedLink => style.patch(SELECTED_STYLE),
                Highlight::Match => style.patch(MATCH_STYLE),
                Highlight::CurrentMatch => style.patch(CURRENT_MATCH_STYLE),
            };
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
        self.image_places = image_places(&self.page);
        self.grid = Grid::new(&self.page);
        self.rows = self.grid.lines().len();
        self.scroll = self.scroll.min(self.max_scroll());
        // A change to a form control can show or hide links.
        self.selected = self.selected.filter(|&link| link < self.page.links.len());
        // The text may have wrapped differently: find the matches again.
        if let Some(search) = &mut self.search {
            search.matches = search::find(&self.grid, self.rows, &search.query);
            search.current = search
                .current
                .map(|index| index.min(search.matches.len().saturating_sub(1)))
                .filter(|_| !search.matches.is_empty());
        }
    }

    /// `/`: finds `query` on the page and shows the first match at or
    /// below the top of the screen (or the first on the page, if none is).
    pub(crate) fn search(&mut self, query: &str) -> Outcome {
        let matches = search::find(&self.grid, self.rows, query);
        let first = matches
            .iter()
            .position(|found| found.row >= self.scroll)
            .or(if matches.is_empty() { None } else { Some(0) });
        self.search = Some(Search {
            query: query.to_string(),
            matches,
            current: None,
        });
        match first {
            Some(index) => self.show_match(index, false),
            None => Outcome::Message(format!("Not found: {query}")),
        }
    }

    /// The last search's text, for `/` then Enter to search again.
    pub(crate) fn last_search(&self) -> Option<&str> {
        self.search.as_ref().map(|search| search.query.as_str())
    }

    /// `n` and `N`: moves to the next or previous match, wrapping around
    /// at the ends.
    pub(crate) fn next_match(&mut self, forward: bool) -> Outcome {
        let Some(search) = &self.search else {
            return Outcome::Message("Press / to search".to_string());
        };
        let count = search.matches.len();
        if count == 0 {
            return Outcome::Message(format!("Not found: {}", search.query));
        }
        let (index, wrapped) = match (search.current, forward) {
            (None, _) => (0, false),
            (Some(current), true) => ((current + 1) % count, current + 1 == count),
            (Some(current), false) => ((current + count - 1) % count, current == 0),
        };
        self.show_match(index, wrapped)
    }

    /// Makes match `index` the current one and scrolls it into view, a
    /// couple of lines down from the top if it was off screen.
    fn show_match(&mut self, index: usize, wrapped: bool) -> Outcome {
        let Some(search) = &mut self.search else {
            return Outcome::Done;
        };
        let Some(found) = search.matches.get(index).copied() else {
            return Outcome::Done;
        };
        search.current = Some(index);
        let count = search.matches.len();
        if found.row < self.scroll || found.row >= self.scroll + self.height {
            self.scroll = found.row.saturating_sub(2).min(self.max_scroll());
        }
        let wrapped = if wrapped { " (wrapped around)" } else { "" };
        Outcome::Message(format!("Match {} of {count}{wrapped}", index + 1))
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

    /// Enter: follows the selected link, or uses the selected form control.
    pub(crate) fn follow_selected(&mut self) -> Outcome {
        if let Some(node) = self.selected_control() {
            let go_on = self.click(node);
            if let Some(outcome) = self.take_navigation() {
                return outcome;
            }
            if !go_on {
                return Outcome::Done;
            }
            return self.use_control(node);
        }
        let target = match self.selected_link() {
            Ok(target) => target,
            Err(message) => return Outcome::Message(message),
        };
        if let Some(node) = self.selected.and_then(|link| self.link_node(link)) {
            let go_on = self.click(node);
            // Its listeners may have sent a form instead.
            if let Some(outcome) = self.take_navigation() {
                return outcome;
            }
            if !go_on {
                return Outcome::Done;
            }
        }
        // `javascript:` links are for their click listeners: running the
        // link's own code is not supported yet.
        if target.scheme() == "javascript" {
            return if self.scripting() {
                Outcome::Done
            } else {
                Outcome::Message(NEEDS_JS.to_string())
            };
        }

        // A link to another place on this page (`#history`) just scrolls.
        if target.fragment().is_some() && same_document(&target, &self.url) {
            return self.move_within_page(target, false);
        }
        Outcome::Load(Request {
            address: target.to_string(),
            post: None,
            initiator: engine::Initiator::Page(self.url.clone()),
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

    /// The element link `link` (an index in the page's links) is: the
    /// `<a>`, or the form control.
    fn link_node(&self, link: usize) -> Option<NodeId> {
        match self.page.links.get(link)?.target {
            paint::Target::Url { node, .. } | paint::Target::Control(node) => Some(node),
        }
    }

    /// Tells the page's scripts you clicked `node`, and draws the page
    /// again if they changed it, keeping the same link selected. Returns
    /// whether to go on to do what the click does: false if they
    /// cancelled it.
    fn click(&mut self, node: NodeId) -> bool {
        let clicked = self.content.click(node);
        if clicked.changed {
            self.redraw_changed_page();
        }
        clicked.go_on
    }

    /// Draws the page again after its scripts changed it, keeping the same
    /// link selected, wherever it is now.
    fn redraw_changed_page(&mut self) {
        let selected = self.selected.and_then(|link| self.link_node(link));
        self.rerender();
        self.selected = selected.and_then(|selected| {
            (0..self.page.links.len()).find(|&link| self.link_node(link) == Some(selected))
        });
    }

    /// How long until the page has timers to run (see
    /// [`Tab::run_timers`]): `None` if it has none. If the tab isn't the
    /// one on screen (`shown`), at most once a second.
    pub(crate) fn next_timer(&mut self, shown: bool) -> Option<Duration> {
        if self.navigation_waiting {
            return Some(Duration::ZERO);
        }
        let wait = self.content.next_timer()?;
        if shown {
            return Some(wait);
        }
        let throttled =
            (self.timers_ran + BACKGROUND_TIMERS).saturating_duration_since(Instant::now());
        Some(wait.max(throttled))
    }

    /// Runs the page's timers that are due, if it's their time (see
    /// [`Tab::next_timer`]), and draws the page again if they changed it.
    /// If they sent a form, says what to do about it.
    pub(crate) fn run_timers(&mut self, shown: bool) -> Option<Outcome> {
        if self.next_timer(shown) != Some(Duration::ZERO) {
            return None;
        }
        if std::mem::take(&mut self.navigation_waiting)
            && let Some(outcome) = self.take_navigation()
        {
            return Some(outcome);
        }
        self.timers_ran = Instant::now();
        if self.content.run_timers() {
            self.redraw_changed_page();
        }
        self.take_navigation()
    }

    /// The number that tells the page on screen from every other (see
    /// [`Page::id`]).
    pub(crate) fn page_id(&self) -> u64 {
        self.content.id()
    }

    /// The requests the page's scripts have made since the last time, for
    /// the browser to send.
    pub(crate) fn take_fetches(&mut self) -> Vec<engine::FetchRequest> {
        self.content.take_fetches()
    }

    /// Hands the page the answer to its scripts' request `id`, draws it
    /// again if they changed it, and says what to do if they then sent a
    /// form.
    pub(crate) fn fetched(
        &mut self,
        id: u64,
        answer: Result<engine::Response, engine::FetchError>,
    ) -> Option<Outcome> {
        if self.content.fetched(id, answer) {
            self.redraw_changed_page();
        }
        self.take_navigation()
    }

    /// What to do about where the page's scripts asked to go, if they
    /// asked: load a form's answer (or say why it can't be sent), load
    /// another address, move within the page, or load it again.
    pub(crate) fn take_navigation(&mut self) -> Option<Outcome> {
        self.apply_history_changes();
        Some(match self.content.take_navigation()? {
            Navigation::Form(result) => self.send(result),
            Navigation::Go { url, replace } => {
                if url.fragment().is_some() && same_document(&url, &self.url) {
                    self.move_within_page(url, replace)
                } else {
                    Outcome::Load(Request {
                        address: url.to_string(),
                        post: None,
                        initiator: engine::Initiator::Page(self.url.clone()),
                        kind: if replace {
                            LoadKind::Replace
                        } else {
                            LoadKind::New
                        },
                    })
                }
            }
            Navigation::Reload => self.reload(),
            Navigation::Traverse(steps) => self.traverse(steps),
        })
    }

    /// Moves to another place on the page on screen, `url` (with a
    /// `#fragment`), and scrolls there. It is a new place in the history,
    /// or with `replace`, takes the place of the one on screen. The page's
    /// scripts hear `hashchange`.
    fn move_within_page(&mut self, url: Url, replace: bool) -> Outcome {
        self.save_place();
        if replace {
            self.history.save(Place::top(url.clone()));
        } else {
            self.history.push_place(Place::top(url.clone()));
        }
        self.history_changed();
        self.url = url.clone();
        self.selected = None;
        self.tell_moved(&url, None);
        self.jump_to_fragment()
    }

    /// Tells the page's scripts the page has moved within itself, to
    /// `url`, a place with the state numbered `state` if it has one, and
    /// draws it again if they changed it. Where they ask to go is taken
    /// on the browser's next turn.
    fn tell_moved(&mut self, url: &Url, state: Option<u64>) {
        if self.content.moved_within(url, state) {
            self.redraw_changed_page();
        }
        self.navigation_waiting = true;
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
        let Some(address) = self.page.links.get(selected).and_then(|link| link.url()) else {
            return Err("That is a form field, not a link".to_string());
        };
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

/// The images in `page`, each at its size in cells, with its top-left
/// corner's row and column. Those with addresses that aren't URLs are left
/// out.
fn image_places(page: &DisplayList) -> Vec<(Key, usize, usize)> {
    page.items
        .iter()
        .filter_map(|item| match item {
            paint::Item::Image { area, url } => {
                let key = Key {
                    url: Url::parse(url).ok()?,
                    columns: u16::try_from(area.width).ok()?,
                    rows: u16::try_from(area.height).ok()?,
                };
                Some((key, area.row, area.column))
            }
            _ => None,
        })
        .collect()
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
