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

mod drawing;
mod keys;
mod loading;

use drawing::page_height;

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
}

/// The viewport for a terminal of this size, which `@media` rules are
/// tested against.
fn viewport(width: u16, height: u16) -> engine::Viewport {
    engine::viewport_for_cells(usize::from(width), usize::from(height))
}

#[cfg(test)]
mod tests;
