//! The browser: its tabs, the tab bar and status bar, and what keys do.

use std::collections::HashMap;
use std::time::Duration;

use engine::{JsSettings, Page};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::colors::Background;
use crate::hints::{Hints, Typed};
use crate::history::Direction;
use crate::images::{Done, Images, Job};
use crate::menu::{Menu, MenuResult};
use crate::palette::{self, ColorDepth};
use crate::prompt::{Prompt, PromptResult};
use crate::tab::{LoadKind, Outcome, Request, Tab};

/// The keys, as shown in the status bar.
const KEY_HELP: &str = "f/tab/enter links  / find  o open  t tab  H/L back/fwd  q quit";

/// The URL bar's label.
const OPEN_LABEL: &str = "Open: ";

/// How long a page must be busy before the status bar says so.
const BUSY_AFTER: Duration = Duration::from_millis(500);

/// How often the screen is drawn again while the page on screen is busy,
/// to keep the status bar's count of seconds up to date.
const BUSY_REDRAW: Duration = Duration::from_millis(250);
/// The URL bar's label when it opens a new tab.
const NEW_TAB_LABEL: &str = "Open in new tab: ";

/// How the status bar and the tab bar look.
const BAR_STYLE: Style = Style::new().add_modifier(Modifier::REVERSED);
/// How the tab on screen looks in the tab bar: unlike the others, not
/// reversed, so it stands out.
const ACTIVE_TAB_STYLE: Style = Style::new().add_modifier(Modifier::BOLD);

/// How link hint labels look: dark on yellow, like a sticky note.
const HINT_STYLE: Style = Style::new()
    .fg(ratatui::style::Color::Black)
    .bg(ratatui::style::Color::Yellow)
    .add_modifier(Modifier::BOLD);

/// What the event loop should do after a key press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    Continue,
    Quit,
    /// Start loading this page, and hand the result to
    /// [`Browser::finished`] with the ticket.
    Load(engine::Ticket, Request),
}

/// What a key press asks for, before a load is given a ticket.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Action {
    Continue,
    Quit,
    Load(Request),
}

/// A page being loaded in the background.
struct Pending {
    ticket: engine::Ticket,
    /// The [`Tab::id`] of the tab it is for (for a new tab, the tab it was
    /// opened from).
    tab: u64,
    kind: LoadKind,
    address: String,
    /// Whether it is a form being sent.
    post: bool,
}

/// The search prompt's label.
const SEARCH_LABEL: &str = "/";

/// A prompt on the bottom row, and what it is for.
struct BottomPrompt {
    prompt: Prompt,
    purpose: Purpose,
}

/// What a bottom-row prompt is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Purpose {
    /// Editing a text field: set it to the text typed.
    Edit { node: engine::NodeId },
    /// The URL bar: load the address typed, in this tab or a new one.
    Open { new_tab: bool },
    /// `/`: find the text typed on the page.
    Search,
}

/// The whole screen: the tab bar on the top row (once there are two tabs),
/// the tab on screen, and the status bar on the bottom row (or the URL bar,
/// while it is open).
pub(crate) struct Browser {
    /// The open tabs, in the order shown in the tab bar. Never empty.
    tabs: Vec<Tab>,
    /// The index in `tabs` of the tab on screen.
    active: usize,
    /// The URL bar or search prompt, while it is open. It takes the status
    /// bar's place.
    prompt: Option<BottomPrompt>,
    /// The link hints, while they are on screen (after `f` or `F`).
    hints: Option<Hints>,
    /// A `<select>`'s menu, while it is open.
    menu: Option<Menu>,
    /// Whether `g` was pressed, waiting for the key after it (`gg`, `gt`).
    pending_g: bool,
    /// Whether the terminal is dark or light, which page colours are
    /// adjusted for.
    background: Background,
    /// A message for the status bar, such as an error. Cleared by the next key.
    message: Option<String>,
    /// The terminal's size, in cells.
    width: u16,
    height: u16,
    /// What text typed in the URL bar that isn't an address is searched
    /// with: a URL with `%s` for the query.
    search_url: String,
    /// Pages being loaded, oldest first.
    pending: Vec<Pending>,
    /// Loads that are no longer wanted, for the event loop to cancel.
    cancelled: Vec<engine::Ticket>,
    /// Loads that pages asked for themselves, such as a form their scripts
    /// sent, for the event loop to start.
    started: Vec<(engine::Ticket, Request)>,
    /// The requests pages' scripts made that are being sent: for each
    /// ticket, the [`Page::id`] of the page and the request's number.
    fetches: HashMap<engine::Ticket, (u64, u64)>,
    /// The next load's ticket number.
    next_ticket: u64,
    /// The next new tab's [`Tab::id`].
    next_tab_id: u64,
    /// The images of the pages in the tabs.
    images: Images,
    /// How many colours the terminal shows.
    color_depth: ColorDepth,
    /// Which sites' scripts run.
    js: JsSettings,
    /// Starts each tab's pages on threads of their own.
    spawner: engine::Spawner,
}

impl Browser {
    /// Creates a browser showing `content` in one tab, for a terminal of the
    /// given size and background, without images. Its pages' timers run
    /// only when asked (see [`engine::Spawner::manual`]).
    #[cfg(test)]
    pub(crate) fn new(content: Page, width: u16, height: u16, background: Background) -> Browser {
        Browser::with_images(
            content,
            width,
            height,
            background,
            None,
            engine::Spawner::manual(),
        )
    }

    /// Creates a browser showing `content` in one tab, for a terminal of the
    /// given size and background, drawing images with `picker` (or showing
    /// their `alt` text, if it is `None`). Its pages run on threads
    /// `spawner` starts.
    pub(crate) fn with_images(
        content: Page,
        width: u16,
        height: u16,
        background: Background,
        picker: Option<ratatui_image::picker::Picker>,
        spawner: engine::Spawner,
    ) -> Browser {
        let images = Images::new(picker);
        let (tab, outcome) = Tab::new(
            0,
            content,
            width,
            page_height(height, 1),
            viewport(width, height),
            images.shown(),
            background.screen_colors(),
            spawner.clone(),
        );
        let mut browser = Browser {
            tabs: vec![tab],
            active: 0,
            prompt: None,
            hints: None,
            menu: None,
            pending_g: false,
            background,
            message: None,
            width,
            height,
            search_url: engine::DEFAULT_SEARCH_URL.to_string(),
            pending: Vec::new(),
            cancelled: Vec::new(),
            started: Vec::new(),
            fetches: HashMap::new(),
            next_ticket: 0,
            next_tab_id: 1,
            images,
            color_depth: ColorDepth::TrueColor,
            js: JsSettings::default(),
            spawner,
        };
        browser.apply(outcome);
        // Its scripts may have sent a form as it loaded.
        if let Some(outcome) = browser.tabs[0].take_navigation() {
            browser.navigate(0, outcome);
        }
        browser
    }

    /// The tab on screen.
    fn tab(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    /// Shows a page loaded for the [`Command::Load`] with `ticket`, or
    /// `error` if it failed. A load that is no longer wanted (cancelled, or
    /// for a tab since closed) is ignored.
    pub(crate) fn finished(&mut self, ticket: engine::Ticket, result: Result<Page, String>) {
        let Some(index) = self.pending.iter().position(|load| load.ticket == ticket) else {
            return;
        };
        let load = self.pending.remove(index);
        let Some(tab) = self.tabs.iter().position(|tab| tab.id == load.tab) else {
            return;
        };
        match result {
            Ok(content) => self.show_loaded(tab, load.kind, content),
            // Said even if the tab isn't on screen, so it isn't missed.
            Err(error) => self.message = Some(error),
        }
    }

    /// Shows a loaded page in the tab at `index` in `tabs`, or, for
    /// [`LoadKind::NewTab`], in a new tab after it.
    fn show_loaded(&mut self, index: usize, kind: LoadKind, content: Page) {
        let on_screen = index == self.active;
        let outcome = if kind == LoadKind::NewTab {
            let tab_count = self.tabs.len() + 1;
            let (tab, outcome) = Tab::new(
                self.next_tab_id,
                content,
                self.width,
                page_height(self.height, tab_count),
                viewport(self.width, self.height),
                self.images.shown(),
                self.background.screen_colors(),
                self.spawner.clone(),
            );
            self.next_tab_id += 1;
            self.tabs.insert(index + 1, tab);
            // The new tab comes on screen if it was opened from the tab on
            // screen. Otherwise the tab on screen stays, though its place in
            // `tabs` moves along if the new tab went before it.
            if index <= self.active {
                self.active += 1;
            }
            outcome
        } else {
            self.tabs[index].loaded(kind, content)
        };
        // The tab bar may have just come, taking a row from the page.
        self.fit_active_tab();
        if on_screen {
            self.message = None;
            self.apply(outcome);
        }
        // Its scripts may have sent a form as it loaded, as pages that
        // pass you on to another site do.
        let shown = if kind == LoadKind::NewTab {
            index + 1
        } else {
            index
        };
        if let Some(outcome) = self.tabs[shown].take_navigation() {
            self.navigate(shown, outcome);
        }
    }

    /// Acts on what the page in the tab at `index` asked for by itself: a
    /// page to load (into that tab), or a message, which is shown if the
    /// tab is on screen.
    fn navigate(&mut self, index: usize, outcome: Outcome) {
        match outcome {
            Outcome::Load(request) => {
                let ticket = self.start_load_in(self.tabs[index].id, &request);
                self.started.push((ticket, request));
            }
            Outcome::Message(message) if index == self.active => self.message = Some(message),
            _ => {}
        }
    }

    /// The requests the pages' scripts have made since the last time, in
    /// every tab, each with a ticket, for the event loop to send. Their
    /// answers go to [`Browser::fetched`].
    pub(crate) fn take_fetches(&mut self) -> Vec<(engine::Ticket, engine::FetchRequest)> {
        let mut fetches = Vec::new();
        for tab in &mut self.tabs {
            let page = tab.page_id();
            for fetch in tab.take_fetches() {
                let ticket = engine::Ticket(self.next_ticket);
                self.next_ticket += 1;
                self.fetches.insert(ticket, (page, fetch.id));
                fetches.push((ticket, fetch));
            }
        }
        fetches
    }

    /// Hands the answer to the request with `ticket` (see
    /// [`Browser::take_fetches`]) to the page that made it, if it is still
    /// on screen in its tab. (Pages in a tab's history are paused.)
    pub(crate) fn fetched(
        &mut self,
        ticket: engine::Ticket,
        answer: Result<engine::Response, engine::FetchError>,
    ) {
        let Some((page, id)) = self.fetches.remove(&ticket) else {
            return;
        };
        let Some(index) = self.tabs.iter().position(|tab| tab.page_id() == page) else {
            return;
        };
        if let Some(outcome) = self.tabs[index].fetched(id, answer) {
            self.navigate(index, outcome);
        }
    }

    /// The `sessionStorage` store for the load with `ticket`: that of the
    /// page on screen in its tab, or a new one for a new tab, as in
    /// browsers, where a tab opened from another starts with its own.
    pub(crate) fn session_for(&self, ticket: engine::Ticket) -> engine::Storage {
        let Some(load) = self.pending.iter().find(|load| load.ticket == ticket) else {
            return engine::Storage::in_memory();
        };
        if load.kind == LoadKind::NewTab {
            return engine::Storage::in_memory();
        }
        self.tabs
            .iter()
            .find(|tab| tab.id == load.tab)
            .map_or_else(engine::Storage::in_memory, |tab| {
                tab.session_storage().clone()
            })
    }

    /// The loads pages have asked for since the last time, each with its
    /// ticket, for the event loop to start.
    pub(crate) fn take_started(&mut self) -> Vec<(engine::Ticket, Request)> {
        std::mem::take(&mut self.started)
    }

    /// Shows a page loaded for a [`Request`] of the given kind, for the tab
    /// on screen, as if it had been loaded in the background.
    #[cfg(test)]
    pub(crate) fn loaded(&mut self, kind: LoadKind, content: Page) {
        self.show_loaded(self.active, kind, content);
    }

    /// Records a load for the tab on screen and gives it a ticket. A load
    /// into the tab replaces any it was already waiting for; a load into a
    /// new tab doesn't, nor is it replaced.
    fn start_load(&mut self, request: &Request) -> engine::Ticket {
        self.start_load_in(self.tabs[self.active].id, request)
    }

    /// Records a load for the tab with [`Tab::id`] `tab`, as
    /// [`Browser::start_load`] does for the tab on screen.
    fn start_load_in(&mut self, tab: u64, request: &Request) -> engine::Ticket {
        if request.kind != LoadKind::NewTab {
            self.cancel_loads(|load| load.tab == tab && load.kind != LoadKind::NewTab);
        }
        let ticket = engine::Ticket(self.next_ticket);
        self.next_ticket += 1;
        self.pending.push(Pending {
            ticket,
            tab,
            kind: request.kind,
            address: request.address.clone(),
            post: request.post.is_some(),
        });
        ticket
    }

    /// Forgets the pending loads `which` picks, and hands them to the event
    /// loop to cancel. Says whether there were any.
    fn cancel_loads(&mut self, which: impl Fn(&Pending) -> bool) -> bool {
        let before = self.cancelled.len();
        let cancelled = &mut self.cancelled;
        self.pending.retain(|load| {
            if which(load) {
                cancelled.push(load.ticket);
                false
            } else {
                true
            }
        });
        self.cancelled.len() > before
    }

    /// The loads that are no longer wanted, for the event loop to cancel.
    pub(crate) fn take_cancelled(&mut self) -> Vec<engine::Ticket> {
        std::mem::take(&mut self.cancelled)
    }

    /// The newest load the tab on screen is waiting for, if any.
    fn active_load(&self) -> Option<&Pending> {
        let tab = self.tabs[self.active].id;
        self.pending.iter().rev().find(|load| load.tab == tab)
    }

    /// Sets what text typed in the URL bar that isn't an address is
    /// searched with: a URL with `%s` for the query.
    pub(crate) fn set_search_url(&mut self, search_url: String) {
        self.search_url = search_url;
    }

    /// Sets how many colours the terminal shows. With fewer than all, each
    /// is drawn as the nearest it does show.
    pub(crate) fn set_color_depth(&mut self, depth: ColorDepth) {
        self.color_depth = depth;
    }

    /// Sets which sites' scripts run, for pages loaded from now on.
    pub(crate) fn set_js(&mut self, js: JsSettings) {
        self.js = js;
    }

    /// Which sites' scripts run, for the page loads the browser asks for.
    pub(crate) fn js(&self) -> &JsSettings {
        &self.js
    }

    /// How long until a tab's page has timers to run: `None` if none has.
    /// Then call [`Browser::run_timers`].
    pub(crate) fn next_timer(&mut self) -> Option<Duration> {
        let active = self.active;
        // Pages in tabs off screen run their timers less often.
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            tab.set_shown(index == active);
        }
        // While the page on screen is busy, the status bar counts the
        // seconds.
        let busy = self.tabs[active].busy_for().map(|_| BUSY_REDRAW);
        self.tabs
            .iter_mut()
            .enumerate()
            .filter_map(|(index, tab)| tab.next_timer(index == active))
            .chain(busy)
            .min()
    }

    /// Runs the timers that are due in every tab's page. A form they send
    /// is loaded (see [`Browser::take_started`]).
    pub(crate) fn run_timers(&mut self) {
        let active = self.active;
        let mut asked = Vec::new();
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            if let Some(outcome) = tab.run_timers(index == active) {
                asked.push((index, outcome));
            }
        }
        for (index, outcome) in asked {
            self.navigate(index, outcome);
        }
    }

    /// Shows what every tab's page has told since the last time, and acts
    /// on what the tabs then ask for (see [`Tab::poll`]): the rest of what
    /// you asked for, which waited for the page, and where their scripts
    /// asked to go.
    pub(crate) fn page_updates(&mut self) {
        let mut asked = Vec::new();
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            for outcome in tab.poll() {
                asked.push((index, outcome));
            }
        }
        for (index, outcome) in asked {
            self.act_later(index, outcome);
        }
    }

    /// Acts on what the tab at `index` asks for after its page answered
    /// late. A text field to edit or a menu to choose from opens only in
    /// the tab on screen, and only if nothing else has opened since.
    fn act_later(&mut self, index: usize, outcome: Outcome) {
        match outcome {
            Outcome::Edit(_) | Outcome::Choose(_) => {
                let free = self.prompt.is_none() && self.menu.is_none() && self.hints.is_none();
                if index == self.active && free {
                    self.apply(outcome);
                }
            }
            outcome => self.navigate(index, outcome),
        }
    }

    /// Sets the status bar message, until the next key press.
    pub(crate) fn set_message(&mut self, message: String) {
        self.message = Some(message);
    }

    /// Handles one key press.
    pub(crate) fn handle_key(&mut self, key: KeyEvent) -> Command {
        match self.key(key) {
            Action::Continue => Command::Continue,
            Action::Quit => Command::Quit,
            Action::Load(request) => {
                let ticket = self.start_load(&request);
                Command::Load(ticket, request)
            }
        }
    }

    /// Works out what a key press asks for.
    fn key(&mut self, key: KeyEvent) -> Action {
        self.message = None;
        if self.prompt.is_some() {
            return self.prompt_key(key);
        }
        if self.hints.is_some() {
            return self.hint_key(key);
        }
        if let Some(menu) = &mut self.menu {
            match menu.handle_key(key) {
                MenuResult::Open => {}
                MenuResult::Cancelled => self.menu = None,
                MenuResult::Chosen { select, option } => {
                    self.menu = None;
                    let outcome = self.tab().choose_option(select, option);
                    return self.apply(outcome);
                }
            }
            return Action::Continue;
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);

        // The second key of `gg`, `gt` or `gT`. Any other key just cancels
        // the `g`.
        if std::mem::take(&mut self.pending_g) {
            match key.code {
                KeyCode::Char('g') => self.tab().scroll_to_top(),
                KeyCode::Char('t') => self.switch_tab(1),
                KeyCode::Char('T') => self.switch_tab(self.tabs.len() - 1),
                _ => {}
            }
            return Action::Continue;
        }

        // Esc stops the tab on screen loading, if it is; otherwise it quits.
        if key.code == KeyCode::Esc {
            let tab = self.tabs[self.active].id;
            if self.cancel_loads(|load| load.tab == tab) {
                self.message = Some("Stopped loading".to_string());
                return Action::Continue;
            }
        }

        let tab = &mut self.tabs[self.active];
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
            KeyCode::Char('g') => {
                self.pending_g = true;
                Outcome::Done
            }

            KeyCode::Tab => tab.select_next(),
            KeyCode::BackTab => tab.select_previous(),
            // Most terminals send Shift-Enter as plain Enter, so `T` does the
            // same.
            KeyCode::Enter if shift => self.open_link_in_new_tab(),
            KeyCode::Char('T') => self.open_link_in_new_tab(),
            KeyCode::Enter => tab.follow_selected(),
            KeyCode::Char('H') | KeyCode::Backspace => tab.go(Direction::Back),
            KeyCode::Char('L') => tab.go(Direction::Forward),

            // The URL bar: empty, or holding this page's address to edit.
            KeyCode::Char('o') => self.open_url_bar(String::new(), false),
            KeyCode::Char('O') => {
                let address = tab.url.to_string();
                self.open_url_bar(address, false)
            }
            KeyCode::Char('t') => self.open_url_bar(String::new(), true),
            KeyCode::Char('x') => self.close_tab(),
            KeyCode::Char('/') => {
                self.prompt = Some(BottomPrompt {
                    prompt: Prompt::new(SEARCH_LABEL, String::new()),
                    purpose: Purpose::Search,
                });
                Outcome::Done
            }
            KeyCode::Char('n') => tab.next_match(true),
            KeyCode::Char('N') => tab.next_match(false),
            KeyCode::Char('f') => self.show_hints(false),
            KeyCode::Char('F') => self.show_hints(true),
            KeyCode::Char('r') => tab.reload(),
            KeyCode::Char('J') => return self.toggle_js(),
            _ => Outcome::Done,
        };
        self.apply(outcome)
    }

    /// Turns the scripts of the site on screen on or off, remembering the
    /// choice, and loads the page again to show the difference.
    fn toggle_js(&mut self) -> Action {
        let tab = &mut self.tabs[self.active];
        let url = tab.url.clone();
        let run = !tab.scripting();
        let outcome = tab.reload();
        self.js.set(&url, run);
        let site = match url.host_str() {
            Some(host) => host.to_string(),
            None => "local files".to_string(),
        };
        let mut message = format!("JavaScript {} for {site}", if run { "on" } else { "off" });
        if let Err(error) = self.js.save() {
            message.push_str(&format!(" (not saved for next time: {error})"));
        }
        // A page that can't be loaded again says why instead.
        let action = self.apply(outcome);
        if self.message.is_none() {
            self.message = Some(message);
        }
        action
    }

    /// Handles a key while the URL bar or search prompt is open.
    fn prompt_key(&mut self, key: KeyEvent) -> Action {
        let Some(bar) = &mut self.prompt else {
            return Action::Continue;
        };
        match bar.prompt.handle_key(key) {
            PromptResult::Editing => Action::Continue,
            PromptResult::Cancelled => {
                self.prompt = None;
                Action::Continue
            }
            PromptResult::Submitted(text) => {
                let purpose = bar.purpose;
                self.prompt = None;
                match purpose {
                    Purpose::Edit { node } => {
                        let outcome = self.tab().set_value(node, &text);
                        self.apply(outcome)
                    }
                    Purpose::Open { .. } if text.trim().is_empty() => Action::Continue,
                    Purpose::Open { new_tab } => Action::Load(Request {
                        address: engine::address_from_input(&text, &self.search_url),
                        post: None,
                        initiator: engine::Initiator::User,
                        kind: if new_tab {
                            LoadKind::NewTab
                        } else {
                            LoadKind::New
                        },
                    }),
                    Purpose::Search => {
                        // An empty search repeats the last one, as in vim.
                        let query = match self.tab().last_search() {
                            Some(last) if text.is_empty() => last.to_string(),
                            _ => text,
                        };
                        if query.is_empty() {
                            return Action::Continue;
                        }
                        let outcome = self.tab().search(&query);
                        self.apply(outcome)
                    }
                }
            }
        }
    }

    /// `f` or `F`: labels the links on screen, to follow one (in a new tab
    /// for `F`) by typing its label.
    fn show_hints(&mut self, new_tab: bool) -> Outcome {
        let links = self.tab().visible_links();
        if links.is_empty() {
            return Outcome::Message("No links on screen".to_string());
        }
        self.hints = Some(Hints::new(links, new_tab));
        Outcome::Done
    }

    /// Handles a key while link hints are on screen.
    fn hint_key(&mut self, key: KeyEvent) -> Action {
        let Some(hints) = &mut self.hints else {
            return Action::Continue;
        };
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => self.hints = None,
            KeyCode::Char('c') if control => self.hints = None,
            KeyCode::Backspace => hints.backspace(),
            KeyCode::Char(letter) if !control => {
                if let Typed::Link(link) = hints.type_letter(letter) {
                    let new_tab = hints.new_tab;
                    self.hints = None;
                    // Select the link and follow it as Enter would, so that
                    // coming back selects it again.
                    self.tab().select_link(link);
                    let outcome = if new_tab {
                        self.open_link_in_new_tab()
                    } else {
                        self.tab().follow_selected()
                    };
                    return self.apply(outcome);
                }
            }
            _ => {}
        }
        Action::Continue
    }

    /// Opens the URL bar holding `text`, to load what is typed in this tab
    /// or a new one.
    fn open_url_bar(&mut self, text: String, new_tab: bool) -> Outcome {
        let label = if new_tab { NEW_TAB_LABEL } else { OPEN_LABEL };
        self.prompt = Some(BottomPrompt {
            prompt: Prompt::new(label, text),
            purpose: Purpose::Open { new_tab },
        });
        Outcome::Done
    }

    /// `T`: opens the selected link in a new tab.
    fn open_link_in_new_tab(&mut self) -> Outcome {
        let page = self.tab().url.clone();
        match self.tab().selected_link() {
            Ok(url) => Outcome::Load(Request {
                address: url.to_string(),
                post: None,
                initiator: engine::Initiator::Page(page),
                kind: LoadKind::NewTab,
            }),
            Err(message) => Outcome::Message(message),
        }
    }

    /// `x`: closes the tab on screen, unless it is the last one.
    fn close_tab(&mut self) -> Outcome {
        if self.tabs.len() == 1 {
            return Outcome::Message("This is the last tab (q quits)".to_string());
        }
        let closed = self.tabs.remove(self.active);
        self.cancel_loads(|load| load.tab == closed.id);
        // The tab after it takes its place, or the one before at the end.
        self.active = self.active.min(self.tabs.len() - 1);
        self.fit_active_tab();
        Outcome::Done
    }

    /// Moves `steps` tabs to the right, wrapping around.
    fn switch_tab(&mut self, steps: usize) {
        self.active = (self.active + steps) % self.tabs.len();
        self.fit_active_tab();
    }

    /// Fits the tab on screen to the room it has, which changes with the
    /// terminal's size and when the tab bar comes or goes. (Tabs not on
    /// screen are fitted when they come on screen, to save repainting
    /// them all.)
    fn fit_active_tab(&mut self) {
        let (width, height, tab_count) = (self.width, self.height, self.tabs.len());
        self.tab().resize(
            width,
            page_height(height, tab_count),
            viewport(width, height),
        );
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
            Outcome::Edit(edit) => {
                let prompt = if edit.secret {
                    Prompt::secret(&edit.label, edit.text)
                } else {
                    Prompt::new(&edit.label, edit.text)
                };
                self.prompt = Some(BottomPrompt {
                    prompt,
                    purpose: Purpose::Edit { node: edit.node },
                });
                Action::Continue
            }
            Outcome::Choose(choice) => {
                if choice.options.is_empty() {
                    self.message = Some("This menu has no options".to_string());
                } else {
                    self.menu = Some(Menu::new(choice));
                }
                Action::Continue
            }
        }
    }

    /// Lays out again the pages whose images have loaded, and asks for
    /// the images on screen to be made ready to draw. The work this makes
    /// is in [`Browser::take_image_jobs`].
    pub(crate) fn update_images(&mut self) {
        if !self.images.shown() {
            return;
        }
        for tab in &mut self.tabs {
            tab.update_images(&mut self.images);
        }
        let tab = &self.tabs[self.active];
        for (key, _, _) in tab.visible_images() {
            self.images.want(key);
        }
        // Only the sizes the tabs' pages are drawn at are kept.
        let wanted = self
            .tabs
            .iter()
            .flat_map(Tab::image_keys)
            .cloned()
            .collect();
        self.images.keep_encoded(&wanted);
    }

    /// Images to fetch, decode or encode, for the event loop to hand to
    /// the workers.
    pub(crate) fn take_image_jobs(&mut self) -> Vec<Job> {
        self.images.take_jobs()
    }

    /// Notes an image job the workers have done. (Pages are laid out with
    /// it by the next [`Browser::update_images`].)
    pub(crate) fn image_done(&mut self, done: Done) {
        self.images.done(done);
    }

    /// Repaints for a new terminal size.
    pub(crate) fn resize(&mut self, width: u16, height: u16) {
        self.width = width;
        self.height = height;
        self.fit_active_tab();
    }

    /// Draws the tab bar (with two tabs or more), the tab on screen and, on
    /// the bottom row, the URL bar or the status bar.
    pub(crate) fn draw(&self, frame: &mut Frame) {
        self.draw_screen(frame);
        if self.color_depth == ColorDepth::Palette256 {
            palette::reduce_to_256(frame.buffer_mut());
        }
    }

    /// Draws everything [`Browser::draw`] does, in 24-bit colour.
    fn draw_screen(&self, frame: &mut Frame) {
        let tab_bar_height = u16::from(self.tabs.len() > 1);
        let [tab_bar_area, page_area, status_area] = Layout::vertical([
            Constraint::Length(tab_bar_height),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        if tab_bar_height > 0 {
            self.draw_tab_bar(frame, tab_bar_area);
        }
        let tab = &self.tabs[self.active];
        tab.draw(frame, page_area, self.background, &self.images);
        if let Some(hints) = &self.hints {
            draw_hints(frame, page_area, hints);
        }
        if let Some(menu) = &self.menu {
            menu.draw(frame, page_area);
        }
        if let Some(bar) = &self.prompt {
            bar.prompt.draw(frame, status_area);
            return;
        }

        // The left of the status bar: a message, or else the selected link's
        // address, or else the page's.
        let left = match (&self.message, &self.hints) {
            (Some(message), _) => message.clone(),
            (None, _) if self.menu.is_some() => {
                "↑ ↓ and Enter to choose, Esc to cancel".to_string()
            }
            (None, Some(hints)) if hints.new_tab => {
                format!("Open link in new tab: {}", hints.typed)
            }
            (None, Some(hints)) => format!("Follow link: {}", hints.typed),
            (None, None) => match self.active_load() {
                Some(load) if load.post => {
                    format!("Sending form to {} ... (Esc to stop)", load.address)
                }
                Some(load) => format!("Loading {} ... (Esc to stop)", load.address),
                None => tab.status_address(),
            },
        };
        // The key help goes when there isn't room for it and the address.
        let js = if tab.scripting() { "JS  " } else { "" };
        let busy = busy_label(tab.busy_for());
        let mut right = format!(" {busy}{js}{}  {} ", tab.position(), KEY_HELP);
        if left.width() + 1 + right.width() > usize::from(status_area.width) {
            right = format!(" {busy}{js}{} ", tab.position());
        }
        frame.render_widget(
            Paragraph::new(format!(" {left}")).style(BAR_STYLE),
            status_area,
        );
        // Drawn second, so if the left part is long the right-hand side wins.
        frame.render_widget(
            Paragraph::new(right)
                .style(BAR_STYLE)
                .alignment(Alignment::Right),
            status_area,
        );
    }

    /// Draws the tab bar: each tab's number and title, sharing the width.
    fn draw_tab_bar(&self, frame: &mut Frame, area: Rect) {
        let each = usize::from(area.width) / self.tabs.len();
        let spans: Vec<Span> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let label = fit(&format!(" {} {} ", index + 1, tab.title()), each);
                let style = if index == self.active {
                    ACTIVE_TAB_STYLE
                } else {
                    BAR_STYLE
                };
                Span::styled(label, style)
            })
            .collect();
        frame.render_widget(Paragraph::new(Line::from(spans)).style(BAR_STYLE), area);
    }
}

/// Draws the labels of the hints still showing over the page in `area`,
/// each where its link starts.
fn draw_hints(frame: &mut Frame, area: Rect, hints: &Hints) {
    for hint in hints.showing() {
        let (Ok(row), Ok(column)) = (u16::try_from(hint.row), u16::try_from(hint.column)) else {
            continue;
        };
        if row >= area.height || column >= area.width {
            continue;
        }
        let label_area = Rect {
            x: area.x + column,
            y: area.y + row,
            width: (area.width - column).min(u16::try_from(hint.label.len()).unwrap_or(u16::MAX)),
            height: 1,
        };
        let label = Span::styled(hint.label.to_uppercase(), HINT_STYLE);
        frame.render_widget(Paragraph::new(Line::from(label)), label_area);
    }
}

/// `text` cut to at most `width` columns, ending in `…` if it was cut, and
/// padded with spaces to `width`.
fn fit(text: &str, width: usize) -> String {
    let mut fitted = String::new();
    let mut used = 0;
    if text.width() <= width {
        fitted.push_str(text);
        used = text.width();
    } else if width > 0 {
        for c in text.chars() {
            let char_width = c.width().unwrap_or(0);
            // Leave room for the `…` and a space after it.
            if used + char_width + 2 > width {
                break;
            }
            fitted.push(c);
            used += char_width;
        }
        fitted.push('…');
        used += 1;
    }
    fitted.extend(std::iter::repeat_n(' ', width.saturating_sub(used)));
    fitted
}

/// How many rows of a terminal `height` rows high show the page: all but
/// the status bar, and the tab bar when there is more than one tab.
fn page_height(height: u16, tab_count: usize) -> usize {
    let bars = if tab_count > 1 { 2 } else { 1 };
    usize::from(height).saturating_sub(bars)
}

/// What the status bar says of a page that has been `busy` for so long,
/// if it has been long enough to say: `Busy`, then `Busy 3s` and so on.
fn busy_label(busy: Option<Duration>) -> String {
    match busy {
        Some(busy) if busy >= BUSY_AFTER => match busy.as_secs() {
            0 => "Busy  ".to_string(),
            seconds => format!("Busy {seconds}s  "),
        },
        _ => String::new(),
    }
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
        let mut viewer = viewer(
            "<input type=checkbox> <input type=radio name=r checked> <input type=radio name=r>",
        );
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
        let mut viewer = viewer(
            "<form><input name=a value=x> <input name=b required> <button>Go</button></form>",
        );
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
        let html = "<body><noscript>No scripts</noscript><script>document.body.append('Scripts ran')</script>";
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
}
