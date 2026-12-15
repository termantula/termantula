//! A tab: one page on screen, how it is scrolled, the selected link, and
//! the tab's history.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use engine::{
    ControlInfo, FetchRequest, Navigation, NodeId, Page, PageHandle, Reply, Spawner, Timers, View,
};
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
mod drawing;
mod find;
mod links;
mod navigation;

use drawing::first_row;
use navigation::same_document;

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

/// What a tab does once its page has answered a request: the rest of
/// what you asked for, which waits for the page's scripts.
#[derive(Debug)]
enum After {
    /// Nothing more.
    Nothing,
    /// Go where the page's scripts asked to, if they did.
    Navigation,
    /// After a click: unless the page's scripts cancelled it, or sent the
    /// page somewhere, do what it does.
    Clicked(Then),
    /// Send the form a submit button sends (its [`Reply::Submission`]).
    SubmitButton,
    /// Send the form Enter in a text field sends, if it sends one, unless
    /// its listeners already sent the page somewhere.
    SubmitField,
    /// The page was painted for a new size: keep roughly the same part of
    /// it on screen.
    Resized {
        /// How many rows it had before.
        old_rows: usize,
        /// Whether it was scrolled to the bottom.
        was_at_bottom: bool,
    },
    /// The page was laid out with images that arrived: keep what is on
    /// screen there, even if images above it changed size.
    Images {
        /// The images.
        changed: Vec<Url>,
        /// The row of the first of them, before.
        before: Option<usize>,
        /// How many rows the page had, and how it was scrolled, before.
        old_rows: usize,
        old_scroll: usize,
    },
    /// The page came back from the history, painted again: scroll back to
    /// where it was.
    Place {
        scroll: usize,
        selected: Option<usize>,
    },
    /// Wait for the images the page shows (its [`Reply::ImageSources`]).
    ImageSources,
}

/// What a click on a link or a form control goes on to do.
#[derive(Debug)]
enum Then {
    /// Follow the link to this address.
    Link(Url),
    /// Use the control (see [`Tab::use_control`]).
    Control(NodeId),
}

/// One page on screen and its history.
pub(crate) struct Tab {
    /// Names the tab for as long as it is open, unlike its place in the tab
    /// bar, which changes as tabs open and close. Loads are matched up with
    /// their tab by it.
    pub(crate) id: u64,
    /// The loaded page, running on a thread of its own.
    content: PageHandle,
    /// Starts the pages this tab loads on threads of their own.
    spawner: Spawner,
    /// The page's title, as of its last frame.
    page_title: Option<String>,
    /// The form controls among the page's links, as of its last frame.
    controls: HashMap<NodeId, ControlInfo>,
    /// Where the page's scripts last asked to go, until the tab acts on
    /// it (see [`Tab::take_navigation`]).
    navigation: Option<Navigation>,
    /// The requests the page's scripts have made, until the browser takes
    /// them to send.
    fetches: Vec<FetchRequest>,
    /// The requests sent to the page that it hasn't answered yet, by
    /// number, each with what to do once it has.
    waiting: Vec<(u64, After)>,
    /// What the tab asks for now that the page has answered, for the
    /// browser to act on (see [`Tab::poll`]).
    later: Vec<Outcome>,
    /// Whether the page was last told it is on screen (see
    /// [`Tab::set_shown`]): `None` if it hasn't been told yet.
    shown: Option<bool>,
    /// The page's address. Unlike `content.url()`, it changes when a `#id`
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
    /// The terminal's colours (see [`engine::Page::set_screen_colors`]).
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

/// How often the timers of a page in a tab you aren't looking at may run,
/// when timers are run by hand (see [`Spawner::manual`]). Browsers slow
/// such tabs down the same way, to save work.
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

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        id: u64,
        content: Page,
        width: u16,
        height: usize,
        viewport: engine::Viewport,
        images_shown: bool,
        screen: ScreenColors,
        spawner: Spawner,
    ) -> (Tab, Outcome) {
        let view = View {
            viewport,
            columns: usize::from(width),
            images_shown,
        };
        let content = spawner.spawn(content, view, screen.clone(), Timers::Running);
        let url = content.url().clone();
        let mut tab = Tab {
            id,
            rows: 0,
            page: DisplayList::default(),
            grid: Grid::new(&DisplayList::default()),
            history: History::new(Place::top(url.clone())),
            search: None,
            url,
            content,
            spawner,
            page_title: None,
            controls: HashMap::new(),
            navigation: None,
            fetches: Vec::new(),
            waiting: Vec::new(),
            later: Vec::new(),
            shown: None,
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
        tab.apply_updates(None);
        tab.history_changed();
        tab.wait_for_images();
        let outcome = tab.jump_to_fragment();
        (tab, outcome)
    }

    /// How the page is to be shown: at the tab's size, with or without
    /// images.
    fn view(&self) -> View {
        View {
            viewport: self.viewport,
            columns: usize::from(self.width),
            images_shown: self.images_shown,
        }
    }

    /// Moves `content`, a page just loaded, onto a thread of its own, set
    /// up to be shown in this tab.
    fn spawn(&self, content: Page) -> PageHandle {
        self.spawner
            .spawn(content, self.view(), self.screen.clone(), Timers::Running)
    }

    /// Asks the page to do `request`, waits for its answer, and shows what
    /// changed. `None` if the page can't answer. Only for pages whose
    /// timers run only when asked: others are never waited for.
    fn call(&mut self, request: engine::Request) -> Option<Reply> {
        let reply = self.content.call(request);
        self.apply_updates(None);
        reply
    }

    /// Asks the page to do `request`, and to do `after` once it has
    /// answered. If it has already (as it always has when its timers run
    /// only when asked), what that asks for is returned; otherwise
    /// [`Outcome::Done`], and what it asks for comes later, from
    /// [`Tab::poll`].
    fn send_then(&mut self, request: engine::Request, after: After) -> Outcome {
        let number = self.content.send(request);
        self.waiting.push((number, after));
        self.apply_updates(Some(number)).unwrap_or(Outcome::Done)
    }

    /// Shows what the page has told since the last time: draws its new
    /// frame, adds the places its scripts made to the history, keeps
    /// where they asked to go and the requests they made, and goes on
    /// with what waited for its answers. What the answer to request
    /// `number` asks for is returned; what others ask for is kept for
    /// [`Tab::poll`].
    fn apply_updates(&mut self, number: Option<u64>) -> Option<Outcome> {
        let mut answer = None;
        for update in self.content.updates() {
            if let Some(frame) = update.frame {
                self.show_frame(*frame);
            }
            self.apply_history_changes(update.history);
            if update.navigation.is_some() {
                self.navigation = update.navigation;
            }
            self.fetches.extend(update.fetches);
            let Some((answered, reply)) = update.reply else {
                continue;
            };
            let Some(index) = self.waiting.iter().position(|(n, _)| *n == answered) else {
                continue;
            };
            let (_, after) = self.waiting.remove(index);
            let outcome = self.go_on(after, reply);
            if Some(answered) == number {
                answer = outcome;
            } else {
                // `Done` asks for nothing.
                self.later
                    .extend(outcome.filter(|outcome| *outcome != Outcome::Done));
            }
        }
        answer
    }

    /// Does `after`, now that the page has answered with `reply`, and
    /// returns what it asks for, if anything.
    fn go_on(&mut self, after: After, reply: Reply) -> Option<Outcome> {
        match after {
            After::Nothing => None,
            After::Navigation => self.take_navigation(),
            After::Clicked(then) => {
                // Its listeners may have sent a form instead.
                if let Some(outcome) = self.take_navigation() {
                    return Some(outcome);
                }
                if !matches!(reply, Reply::Clicked(true)) {
                    return None;
                }
                Some(match then {
                    Then::Link(target) => self.follow(target),
                    Then::Control(node) => self.use_control(node),
                })
            }
            After::SubmitButton => Some(match reply {
                Reply::Submission(Some(result)) => self.send(result),
                _ => Outcome::Message("This button is not in a form".to_string()),
            }),
            After::SubmitField => {
                // Its `change` listeners may have sent the form already,
                // or the page somewhere else.
                if let Some(outcome) = self.take_navigation() {
                    return Some(outcome);
                }
                match reply {
                    Reply::Submission(Some(result)) => Some(self.send(result)),
                    _ => None,
                }
            }
            After::Resized {
                old_rows,
                was_at_bottom,
            } => {
                self.scroll = if was_at_bottom {
                    self.max_scroll()
                } else {
                    (self.scroll * self.rows / old_rows.max(1)).min(self.max_scroll())
                };
                None
            }
            After::Images {
                changed,
                before,
                old_rows,
                old_scroll,
            } => {
                let first = before
                    .into_iter()
                    .chain(first_row(&self.image_places, &changed))
                    .min();
                if first.is_some_and(|row| row < old_scroll) {
                    // It changed above the screen: move with what is on
                    // screen.
                    let moved = (self.scroll + self.rows).saturating_sub(old_rows);
                    self.scroll = moved.min(self.max_scroll());
                }
                None
            }
            After::Place { scroll, selected } => {
                self.scroll = scroll.min(self.max_scroll());
                self.selected = selected.filter(|&link| link < self.page.links.len());
                None
            }
            After::ImageSources => {
                if let Reply::ImageSources(sources) = reply {
                    self.waiting_images = sources;
                }
                None
            }
        }
    }

    /// Shows what the page has told since the last time (see
    /// [`Tab::apply_updates`]), and returns what the tab now asks for:
    /// the rest of what you asked for, which waited for the page, and
    /// where its scripts asked to go.
    pub(crate) fn poll(&mut self) -> Vec<Outcome> {
        self.apply_updates(None);
        let mut outcomes = std::mem::take(&mut self.later);
        outcomes.extend(self.take_navigation());
        outcomes
    }

    /// Tells the page whether it is on screen, so it runs its timers as
    /// often as they ask, or at most once a second.
    pub(crate) fn set_shown(&mut self, shown: bool) {
        if self.shown != Some(shown) {
            self.shown = Some(shown);
            self.content.set_timers(if shown {
                Timers::Running
            } else {
                Timers::Throttled
            });
        }
    }

    /// Puts `content` on screen in place of the page there, which is
    /// returned, with its timers paused.
    fn swap_content(&mut self, content: PageHandle) -> PageHandle {
        let mut old = std::mem::replace(&mut self.content, content);
        old.set_timers(Timers::Paused);
        // The new page hasn't been told yet whether it is on screen, and
        // what waited for the old one's answers is dropped.
        self.shown = None;
        self.waiting.clear();
        self.navigation = None;
        self.navigation_waiting = false;
        old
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
                    let content = self.spawn(content);
                    self.show_page(content, place, position)
                }
                // The history changed while the page loaded: show it as new.
                None => self.open(content),
            },
        }
    }

    /// Shows a new page, after the one on screen in the history.
    fn open(&mut self, content: Page) -> Outcome {
        self.save_place();
        let content = self.spawn(content);
        let url = content.url().clone();
        let old = self.swap_content(content);
        self.history.push_page(Place::top(url.clone()), old);
        self.history_changed();
        self.url = url;
        self.scroll = 0;
        self.selected = None;
        // A search belongs to the page it was made on.
        self.search = None;
        self.apply_updates(None);
        self.wait_for_images();
        self.jump_to_fragment()
    }

    /// Shows a new page in place of the one on screen in the history.
    fn replace(&mut self, content: Page) -> Outcome {
        let content = self.spawn(content);
        let url = content.url().clone();
        // The page it replaces is forgotten: dropping it ends its thread.
        drop(self.swap_content(content));
        self.history.replace_page(Place::top(url.clone()));
        self.history_changed();
        self.url = url;
        self.scroll = 0;
        self.selected = None;
        self.search = None;
        self.apply_updates(None);
        self.wait_for_images();
        self.jump_to_fragment()
    }

    /// Shows `content`, a page from the history, at `place`, which is at
    /// `position` in the history.
    fn show_page(&mut self, content: PageHandle, place: Place, position: Position) -> Outcome {
        self.save_place();
        let old = self.swap_content(content);
        self.history.go(position, Some(old));
        self.history_changed();
        self.url = place.url;
        self.search = None;
        self.selected = None;
        // The terminal may have been resized since, and images shown: it
        // is painted again for how the tab is now, then scrolled back to
        // where it was.
        self.send_then(
            engine::Request::View(self.view()),
            After::Place {
                scroll: place.scroll,
                selected: place.selected,
            },
        );
        // It was in the history: some of its images may have loaded since.
        self.wait_for_images();
        Outcome::Done
    }

    /// Loads the page on screen again, to show in its place, at the same
    /// place in it. A page that answers a form is not: loading it again
    /// would not send the form.
    pub(crate) fn reload(&mut self) -> Outcome {
        if self.content.posted() {
            return Outcome::Message(
                "This page is the answer to a form, so it can't be loaded again".to_string(),
            );
        }
        self.save_place();
        // Where the page is now, if its scripts moved it (`pushState`).
        Outcome::Load(Request {
            address: self.url.to_string(),
            post: None,
            initiator: engine::Initiator::User,
            kind: LoadKind::History(self.history.position()),
        })
    }

    /// Whether the page on screen ran its scripts.
    pub(crate) fn scripting(&self) -> bool {
        self.content.scripting()
    }

    /// How long until the page has timers to run (see
    /// [`Tab::run_timers`]): `None` if it has none. If the tab isn't the
    /// one on screen (`shown`), at most once a second.
    pub(crate) fn next_timer(&mut self, shown: bool) -> Option<Duration> {
        if self.navigation_waiting {
            return Some(Duration::ZERO);
        }
        // Otherwise the page runs its own timers.
        if !self.content.manual_timers() {
            return None;
        }
        let Some(Reply::NextTimer(wait)) = self.call(engine::Request::NextTimer) else {
            return None;
        };
        let wait = wait?;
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
        // Otherwise the page runs its own timers.
        if !self.content.manual_timers() {
            return None;
        }
        self.timers_ran = Instant::now();
        self.call(engine::Request::RunTimers);
        self.take_navigation()
    }

    /// How long the page has been busy for, running its scripts or being
    /// laid out, if it is.
    pub(crate) fn busy_for(&self) -> Option<Duration> {
        self.content.busy_for()
    }

    /// The number that tells the page on screen from every other (see
    /// [`engine::Page::id`]).
    pub(crate) fn page_id(&self) -> u64 {
        self.content.id()
    }

    /// The requests the page's scripts have made since the last time, for
    /// the browser to send.
    pub(crate) fn take_fetches(&mut self) -> Vec<engine::FetchRequest> {
        std::mem::take(&mut self.fetches)
    }

    /// Hands the page the answer to its scripts' request `id`, draws it
    /// again if they changed it, and says what to do if they then sent a
    /// form.
    pub(crate) fn fetched(
        &mut self,
        id: u64,
        answer: Result<engine::Response, engine::FetchError>,
    ) -> Option<Outcome> {
        match self.send_then(engine::Request::Fetched(id, answer), After::Navigation) {
            Outcome::Done => None,
            outcome => Some(outcome),
        }
    }

    /// The page's title, or its address if it has none.
    pub(crate) fn title(&self) -> String {
        self.page_title
            .clone()
            .unwrap_or_else(|| self.url.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::drawing::drawn_over;
    use super::navigation::percent_decode;
    use super::*;

    #[test]
    fn images_drawn_over_are_found_by_their_first_cell() {
        let url = Url::parse("https://example.com/a.png").expect("a URL");
        let key = |columns, rows| Key {
            url: url.clone(),
            columns,
            rows,
        };
        // 10 columns by 4 rows, from row 2 and column 5.
        let placeholder = (key(10, 4), 2, 5);
        let over = [&placeholder];
        assert!(drawn_over((2, 5), &over));
        assert!(drawn_over((5, 14), &over));
        assert!(!drawn_over((6, 5), &over));
        assert!(!drawn_over((2, 15), &over));
        assert!(!drawn_over((1, 5), &over));
        assert!(!drawn_over((2, 5), &[]));
    }

    /// A tab 40 cells wide and `height` rows high showing `html`, with its
    /// scripts running if `scripting`, whose page holds on to what it is
    /// asked until [`answer`] (see [`Spawner::held`]).
    fn held_tab(html: &str, height: usize, scripting: bool) -> Tab {
        let viewport = engine::Viewport {
            scripting,
            ..engine::viewport_for_cells(40, height)
        };
        let url = Url::parse("https://example.com/").expect("valid URL");
        let page = Page::from_html(html, url, viewport);
        let screen = crate::Background::Dark.screen_colors();
        Tab::new(
            1,
            page,
            40,
            height,
            viewport,
            false,
            screen,
            Spawner::held(),
        )
        .0
    }

    /// Lets the tab's page answer what it was asked, and what the tab asks
    /// it then, and returns what the tab asks the browser for.
    fn answer(tab: &mut Tab) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        while tab.content.release() {
            outcomes.extend(tab.poll());
        }
        outcomes
    }

    fn row(tab: &Tab, index: usize) -> String {
        tab.grid.lines().get(index).cloned().unwrap_or_default()
    }

    #[test]
    fn clicks_are_followed_once_the_page_answers() {
        let mut tab = held_tab(
            "<a href=/next id=a>Next</a>\
             <script>document.getElementById('a').onclick = () => {}</script>",
            5,
            true,
        );
        tab.select_next();
        // Its scripts haven't heard the click yet: nothing happens.
        assert_eq!(tab.follow_selected(), Outcome::Done);
        let outcomes = answer(&mut tab);
        let [Outcome::Load(request)] = outcomes.as_slice() else {
            panic!("expected a load, got {outcomes:?}");
        };
        assert_eq!(request.address, "https://example.com/next");
    }

    #[test]
    fn a_click_its_scripts_cancel_is_not_followed() {
        let mut tab = held_tab(
            "<p id=out>Waiting</p><p><a href=/next id=a>Next</a></p>\
             <script>document.getElementById('a').onclick = (e) => {\
               e.preventDefault(); document.getElementById('out').textContent = 'Stopped';\
             }</script>",
            5,
            true,
        );
        tab.select_next();
        assert_eq!(tab.follow_selected(), Outcome::Done);
        assert_eq!(row(&tab, 0), "Waiting");
        assert_eq!(answer(&mut tab), Vec::new());
        assert_eq!(row(&tab, 0), "Stopped");
        assert_eq!(tab.selected, Some(0), "the link stays selected");
    }

    #[test]
    fn a_form_is_sent_once_the_page_has_worked_it_out() {
        let mut tab = held_tab(
            "<form action=/search><input name=q value=spiders><button>Go</button></form>",
            5,
            false,
        );
        tab.select_next();
        tab.select_next();
        assert_eq!(tab.follow_selected(), Outcome::Done);
        let outcomes = answer(&mut tab);
        let [Outcome::Load(request)] = outcomes.as_slice() else {
            panic!("expected a load, got {outcomes:?}");
        };
        assert_eq!(request.address, "https://example.com/search?q=spiders");
    }

    #[test]
    fn a_resized_page_keeps_its_place_when_it_is_painted_again() {
        // 30 lines, each two lines at half the width.
        let html: String = (0..30)
            .map(|n| format!("<div>Line {n:02} with some more words</div>"))
            .collect();
        let mut tab = held_tab(&html, 10, false);
        tab.scroll_down(10);
        assert_eq!((tab.rows, tab.scroll), (30, 10));
        tab.resize(20, 10, engine::viewport_for_cells(20, 10));
        // Until the page is painted again, it is drawn as it was.
        assert_eq!((tab.rows, tab.scroll), (30, 10));
        answer(&mut tab);
        assert_eq!((tab.rows, tab.scroll), (60, 20));
        assert_eq!(row(&tab, 20), "Line 10 with some");
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("a%20b%E2%80%93c"), "a b–c");
        // Bad escapes are left as they are.
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
        assert_eq!(percent_decode("%+4"), "%+4");
    }
}
