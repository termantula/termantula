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
mod tests;
