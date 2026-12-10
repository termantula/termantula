//! The engine: everything needed to turn an address into a page ready to
//! show. It fetches the page, parses it, loads its stylesheets and works out
//! every element's style.
//!
//! Frontends (the terminal viewer, `--dump`) use this crate rather than
//! putting the stages together themselves. It never touches the terminal.

mod controls;
mod form;
mod js;
mod loader;
mod page_thread;
mod parsing;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use dom::Document;
use paint::DisplayList;
use style::{StyleSource, Styles, Stylesheet};

pub use controls::ControlInfo;
pub use dom::{ButtonKind, Control, NodeId, SelectOption};
pub use form::{Submission, SubmitError};
pub use js::JsSettings;
pub use loader::{Load, Loaded, Loader, Ticket};
pub use net::{Client, FetchError, Initiator, Post, Response, Storage};
pub use net::{DEFAULT_SEARCH_URL, address_from_input, default_cookie_file, default_storage_file};
pub use page_thread::{Frame, PageHandle, Reply, Request, Spawner, Timers, Update, View};
pub use script::{FetchRequest, Level, Message};
pub use style::Viewport;
use url::Url;

/// How wide one terminal cell is, in CSS pixels. Pages are laid out in
/// CSS pixels, and `@media (min-width: ...)` is tested in them, so a
/// terminal 80 columns wide is a 640 pixel viewport.
pub const CELL_WIDTH: f32 = layout::CELL_WIDTH;
/// How many console messages a page keeps: older ones are dropped.
const MAX_CONSOLE: usize = 1000;

/// How tall one terminal cell is, in CSS pixels: one line of text.
pub const CELL_HEIGHT: f32 = layout::LINE_HEIGHT;

/// The viewport for a terminal area of `columns` × `rows` cells.
pub fn viewport_for_cells(columns: usize, rows: usize) -> Viewport {
    Viewport {
        width: columns as f32 * CELL_WIDTH,
        height: rows as f32 * CELL_HEIGHT,
        scripting: false,
    }
}

/// A loaded page: its document and the computed styles of its elements,
/// and its scripts' engine, if they run.
///
/// It can't be copied (it isn't `Clone`): a page's scripts' engine is one
/// of a kind.
#[derive(Debug)]
pub struct Page {
    /// Where the page came from, after any redirects.
    pub url: Url,
    /// Where the page is now: `url`, unless it has moved within itself
    /// (to a `#fragment`, or by `pushState`). Its links go from here.
    address: Url,
    /// The parsed document.
    pub document: Document,
    /// The computed style of every element in `document`.
    pub styles: Styles,
    /// Problems that did not stop the page loading, such as a stylesheet
    /// that could not be fetched.
    pub warnings: Vec<String>,
    /// Whether the page is the answer to a form sent with POST. Loading
    /// its address again would not send the form, so such a page can't be
    /// loaded again the way others can.
    pub posted: bool,
    /// The page's stylesheets as it loaded, kept to restyle the page when
    /// the viewport changes. If it runs scripts, they keep the sheets as
    /// they stand (see [`Page::current_sheets`]).
    sheets: Arc<Vec<Stylesheet>>,
    /// The viewport `styles` were computed for.
    viewport: Viewport,
    /// Whether images are shown, and the sizes of those loaded.
    images: layout::Images,
    /// What the page's scripts wrote to the console, and the errors they
    /// didn't catch, oldest first, if they ran.
    pub console: Vec<script::Message>,
    /// The scripts' engine, kept for their event listeners. `None` if they
    /// don't run.
    scripts: Option<script::Scripts>,
    /// Where the page's scripts last asked to go, until the viewer takes
    /// it (see [`Page::take_navigation`]).
    navigation: Option<Navigation>,
    /// The requests the page's scripts have made, until the viewer takes
    /// them (see [`Page::take_fetches`]).
    fetches: Vec<FetchRequest>,
    /// The places the page's scripts have added to the history, or
    /// changed, until the viewer takes them (see
    /// [`Page::take_history_changes`]).
    history: Vec<HistoryChange>,
    /// A number no other page has, to know it by (see [`Page::id`]).
    id: u64,
    /// The `sessionStorage` of the tab the page was loaded for (see
    /// [`Page::session_storage`]).
    session: Storage,
}

/// The number the next page gets as its [`Page::id`].
static NEXT_PAGE_ID: AtomicU64 = AtomicU64::new(1);

/// The most requests a dump sends for a page's scripts (see
/// [`Page::settle`]): more is a page that keeps asking.
const MAX_DUMP_FETCHES: usize = 100;

/// Where a page's scripts ask to go, as [`Page::take_navigation`] tells
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Navigation {
    /// Send a form: the request to make, or why it can't be sent.
    Form(Result<Submission, SubmitError>),
    /// Go to `url`, as setting `location.href` does. If only its
    /// `#fragment` differs from the page's address, that is a move within
    /// the page.
    Go {
        /// Where to.
        url: Url,
        /// Whether it takes the place of the page in the history
        /// (`location.replace`), so Back doesn't return to it.
        replace: bool,
    },
    /// Load the page again (`location.reload()`).
    Reload,
    /// Go this many places back (if negative) or forward in the tab's
    /// history (`history.go`, `back` and `forward`); 0 loads the page
    /// again.
    Traverse(i64),
}

/// A place the page's scripts added to the tab's history on this page
/// (`history.pushState`), or a change to the place on screen
/// (`replaceState`), as [`Page::take_history_changes`] gives them. The
/// page's address is its `url` already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryChange {
    /// The place's address.
    pub url: Url,
    /// The number of its state, to give back to [`Page::moved_within`]
    /// when you go back to it.
    pub state: u64,
    /// Whether it changes the place on screen rather than adding one.
    pub replace: bool,
}

/// What came of a click, as [`Page::click`] tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clicked {
    /// Whether to go on to do what the click does (follow the link, check
    /// the box...): false if the page's scripts cancelled it.
    pub go_on: bool,
    /// Whether the scripts changed the page, so it must be drawn again.
    pub changed: bool,
}

/// Loads the page at `address` (a URL or a local file path) with `client`,
/// with its linked stylesheets, and styles it for `viewport`. `initiator`
/// is who asked for it: you, or a page with a link to it. If `js` allows
/// it for the page's site (after any redirects), the page's scripts run
/// once it is styled: those in the page itself, not those with a `src`.
/// They keep `sessionStorage` in `session`, the store of the tab the page
/// is for, and `localStorage` in the client's.
///
/// Fails only if the page itself cannot be fetched. A stylesheet that cannot
/// be loaded is skipped, as browsers do, and noted in [`Page::warnings`].
pub fn load(
    client: &Client,
    address: &str,
    initiator: &Initiator,
    viewport: Viewport,
    js: &JsSettings,
    session: &Storage,
) -> Result<Page, FetchError> {
    let fetched = fetch(client, &Load::Address(address.to_string()), initiator)?;
    Ok(finish_loading(client, fetched, viewport, js, session))
}

/// Sends a form, as worked out by [`Page::submit`], with `client`, and
/// loads the page the server answers with, styled for `viewport`.
/// `initiator` is the page the form is on. Its scripts run if `js` allows,
/// with `session` for `sessionStorage`, as for [`load`].
pub fn load_submission(
    client: &Client,
    submission: &Submission,
    initiator: &Initiator,
    viewport: Viewport,
    js: &JsSettings,
    session: &Storage,
) -> Result<Page, FetchError> {
    let fetched = fetch(client, &Load::Submission(submission.clone()), initiator)?;
    Ok(finish_loading(client, fetched, viewport, js, session))
}

/// A page fetched but not yet parsed: the first half of loading.
struct Fetched {
    document: net::Document,
    /// Whether it is the answer to a form sent with POST.
    posted: bool,
}

/// Fetches what `load` asks for with `client`: the first half of loading.
fn fetch(client: &Client, load: &Load, initiator: &Initiator) -> Result<Fetched, FetchError> {
    let (document, posted) = match load {
        Load::Address(address) => (client.fetch(address, initiator)?, false),
        Load::Submission(Submission { url, post: None }) => {
            (client.fetch(url.as_str(), initiator)?, false)
        }
        Load::Submission(Submission {
            url,
            post: Some(post),
        }) => (client.post(url, post, initiator)?, true),
    };
    Ok(Fetched { document, posted })
}

/// Makes a page from a fetched document, loading its stylesheets with
/// `client`, and running its scripts if `js` allows, with `session` for
/// `sessionStorage`: the second half of loading.
fn finish_loading(
    client: &Client,
    fetched: Fetched,
    viewport: Viewport,
    js: &JsSettings,
    session: &Storage,
) -> Page {
    let Fetched { document, posted } = fetched;
    let page_url = document.url.clone();
    let viewport = Viewport {
        scripting: js.allows(&page_url),
        ..viewport
    };
    let kept = Some(parsing::Kept {
        cookies: client.cookies(),
        local: client.local_storage(),
        session: session.clone(),
    });
    let mut page = Page::new(&document.body, document.url, viewport, kept, |url| {
        client
            .fetch_resource(url, &page_url)
            .map(|stylesheet| stylesheet.body)
            .map_err(|error| error_chain(&error))
    });
    page.posted = posted;
    page
}

impl Page {
    /// Makes a page from HTML that is already at hand, such as a test page,
    /// styled for `viewport`. Only its `<style>` elements and `style`
    /// attributes are used: `<link rel=stylesheet>` files are not fetched.
    /// Its scripts run if `viewport.scripting` says so, but not those from
    /// other files (`<script src>`), which are not fetched either.
    pub fn from_html(html: &str, url: Url, viewport: Viewport) -> Page {
        Page::new(html, url, viewport, None, |_| {
            Err("linked files are not loaded here".to_string())
        })
    }

    /// The `sessionStorage` store the page was loaded with: its tab's,
    /// which the tab's next page is loaded with too. A page made from
    /// HTML at hand has one of its own.
    pub fn session_storage(&self) -> &Storage {
        &self.session
    }

    /// Restyles the page for a new viewport, such as after the terminal was
    /// resized. This is quick when no `@media` rule changes its answer,
    /// which is the usual case: then the styles stay as they are.
    /// Whether the page runs scripts is the page's own, so `viewport`'s
    /// `scripting` is not used.
    pub fn resize(&mut self, viewport: Viewport) {
        let viewport = Viewport {
            scripting: self.viewport.scripting,
            ..viewport
        };
        let sheets = self.current_sheets();
        let changed =
            style::media_state(&sheets, &viewport) != style::media_state(&sheets, &self.viewport);
        let resized = viewport != self.viewport;
        self.viewport = viewport;
        if changed {
            self.styles = style::compute_styles(&self.document, &sheets, &viewport);
        }
        // The page's scripts hear of it too, and may change the page.
        if resized && let Some(engine) = &mut self.scripts {
            engine.resize(viewport, &mut self.document);
            self.after_scripts();
        }
    }

    /// Sets the value of text field or textarea `id`, as if typed. If
    /// that changed it, the page's scripts hear `input` and `change`.
    /// Values don't change any style, so the page is restyled only if the
    /// scripts change it.
    pub fn set_value(&mut self, id: NodeId, value: &str) {
        let before = self.document.value(id);
        self.document.set_value(id, value);
        if self.document.value(id) != before {
            self.changed(id);
        }
    }

    /// Checks or unchecks checkbox or radio button `id` (see
    /// [`Document::set_checked`]), and restyles the page, for `:checked`.
    pub fn set_checked(&mut self, id: NodeId, checked: bool) {
        self.document.set_checked(id, checked);
        self.restyle();
    }

    /// Chooses `option` in `<select>` `select` (see
    /// [`Document::choose_option`]), and restyles the page, for `:checked`.
    /// If that changed which are chosen, the page's scripts hear `input`
    /// and `change`.
    pub fn choose_option(&mut self, select: NodeId, option: NodeId) {
        let chosen = |document: &Document| -> Vec<NodeId> {
            let options = document.select_options(select);
            options
                .iter()
                .filter(|option| option.selected)
                .map(|option| option.node)
                .collect()
        };
        let before = chosen(&self.document);
        self.document.choose_option(select, option);
        self.restyle();
        if chosen(&self.document) != before {
            self.changed(select);
        }
    }

    /// Tells the page's scripts, if they run, that you changed form field
    /// `id`.
    fn changed(&mut self, id: NodeId) {
        if let Some(engine) = &mut self.scripts {
            engine.changed(id, &mut self.document);
            self.after_scripts();
        }
    }

    /// Puts form `form`'s controls back as the page had them, and restyles
    /// the page.
    pub fn reset_form(&mut self, form: NodeId) {
        self.document.reset_form(form);
        self.restyle();
    }

    /// Works out every element's style again, after the document changed.
    fn restyle(&mut self) {
        let sheets = self.current_sheets();
        self.styles = style::compute_styles(&self.document, &sheets, &self.viewport);
    }

    /// The page's stylesheets as they stand: with what its scripts did to
    /// them, if it runs scripts, as they keep them.
    fn current_sheets(&mut self) -> Arc<Vec<Stylesheet>> {
        match &mut self.scripts {
            Some(engine) => engine.stylesheets(&self.document),
            None => Arc::clone(&self.sheets),
        }
    }

    /// Parses `html` and styles it, using `fetch` to get the text of each
    /// linked stylesheet and script from its URL, and runs its scripts if
    /// `viewport.scripting` says so, with what the browser keeps for them:
    /// cookies and storage. Without it, `document.cookie` is empty and
    /// storage lasts only as long as the page.
    fn new(
        html: &str,
        url: Url,
        viewport: Viewport,
        kept: Option<parsing::Kept>,
        fetch: impl Fn(&Url) -> Result<String, String> + Sync,
    ) -> Page {
        let mut warnings = Vec::new();
        let session = kept
            .as_ref()
            .map_or_else(Storage::in_memory, |kept| kept.session.clone());
        // Parse the page, running its scripts as the parser reaches them.
        let (document, scripts) = if viewport.scripting {
            parsing::parse_running_scripts(html, &url, viewport, kept, &fetch, &mut warnings)
        } else {
            (Document::parse_with_scripting(html, false), None)
        };
        // Relative stylesheet links resolve like other links: against the
        // page's <base href>, if it has one.
        let base = paint::document_base_url(&document, &url);

        // Work out which stylesheets to fetch, then fetch them all at once,
        // rather than waiting for each before asking for the next.
        let sources = style::style_sources_with_owners(&document);
        let links: Vec<Url> = sources
            .iter()
            .filter_map(|(_, source)| match source {
                StyleSource::Link { href, .. } => base.join(href).ok(),
                StyleSource::Inline { .. } => None,
            })
            .filter(|link| may_load(&url, link))
            .collect();
        let mut fetched = fetch_all(&links, &fetch).into_iter();

        // Then use them in document order, as the cascade needs.
        let mut sheets = Vec::new();
        // The linked ones' CSS, by their `<link>`, for the scripts.
        let mut linked = HashMap::new();
        // The stylesheets each imports, by its element, for the scripts.
        let mut imported = HashMap::new();
        for (owner, source) in sources {
            // Each stylesheet's own URL, which its `@import`s are relative to.
            let mut sheet_url = base.clone();
            let (css, media) = match source {
                StyleSource::Inline { css, media } => (css, media),
                StyleSource::Link { href, media } => {
                    // The same tests as above, in the same order, so a
                    // link fetched there takes its result from `fetched`.
                    let result = match base.join(&href) {
                        Err(_) => Err("not a valid URL".to_string()),
                        Ok(link) if !may_load(&url, &link) => Err(format!(
                            "{} stylesheets are not allowed on this page",
                            link.scheme()
                        )),
                        Ok(link) => {
                            sheet_url = link;
                            fetched
                                .next()
                                .flatten()
                                .unwrap_or_else(|| Err("not fetched".to_string()))
                        }
                    };
                    match result {
                        Ok(css) => {
                            linked.insert(owner, css.clone());
                            (css, media)
                        }
                        Err(error) => {
                            warnings.push(format!("skipped stylesheet {href}: {error}"));
                            continue;
                        }
                    }
                }
            };
            let sheet = Stylesheet::parse_for_media(&css, &media);
            if sheet.imports.is_empty() {
                sheets.push(sheet);
                continue;
            }
            let mut chain = vec![sheet_url.clone()];
            let loaded = load_imports(&sheet, &sheet_url, &url, &fetch, &mut chain, &mut warnings);
            sheets.push(sheet.with_imports(&media, |href| loaded.get(href)));
            imported.insert(owner, loaded);
        }

        let styles = style::compute_styles(&document, &sheets, &viewport);
        let mut page = Page {
            address: url.clone(),
            url,
            document,
            styles,
            warnings,
            posted: false,
            sheets: Arc::new(sheets),
            viewport,
            images: layout::Images::default(),
            console: Vec::new(),
            scripts: None,
            navigation: None,
            fetches: Vec::new(),
            history: Vec::new(),
            id: NEXT_PAGE_ID.fetch_add(1, Ordering::Relaxed),
            session,
        };
        if let Some(engine) = scripts {
            page.loaded(engine, linked, imported);
        }
        page
    }

    /// Tells the page's scripts, which ran as it was parsed, that it has
    /// loaded, with its stylesheets (`load`), keeping what they write to
    /// the console in [`Page::console`], and keeps their engine, for the
    /// listeners they added. If they changed the page, it is styled again.
    fn loaded(
        &mut self,
        mut engine: script::Scripts,
        linked: HashMap<NodeId, String>,
        imported: HashMap<NodeId, HashMap<String, Stylesheet>>,
    ) {
        let base = paint::document_base_url(&self.document, &self.address);
        engine.set_url(&self.url, &base);
        // They see the page styled and laid out as it is drawn.
        engine.set_imported_stylesheets(imported);
        engine.set_linked_stylesheets(linked);
        engine.set_images(self.images.clone());
        // `DOMContentLoaded` fired when the page was parsed; `load` waited
        // for its stylesheets.
        let _ = engine.loaded(&mut self.document);
        self.scripts = Some(engine);
        self.after_scripts();
    }

    /// Clicks `node`: tells the page's scripts, if they run, and restyles
    /// the page if they changed it. Its listeners may cancel the click, so
    /// check [`Clicked::go_on`] before doing what the click does.
    ///
    /// A checkbox or radio button is checked (or unchecked) by the click
    /// itself, before its listeners hear of it, as the HTML standard says:
    /// if they cancel the click, it is put back.
    pub fn click(&mut self, node: NodeId) -> Clicked {
        let Some(engine) = &mut self.scripts else {
            let toggled = match self.document.control(node) {
                Some(Control::Checkbox) => {
                    let checked = self.document.checked(node);
                    self.set_checked(node, !checked);
                    true
                }
                Some(Control::Radio) => {
                    self.set_checked(node, true);
                    true
                }
                _ => false,
            };
            return Clicked {
                go_on: true,
                changed: toggled,
            };
        };
        let go_on = engine.click(node, &mut self.document);
        let changed = self.after_scripts();
        Clicked { go_on, changed }
    }

    /// How long until the page's next timer (`setTimeout`...) or animation
    /// frame is due: zero if one is due now, `None` if none is waiting or
    /// its scripts don't run. Then call [`Page::run_timers`].
    pub fn next_timer(&mut self) -> Option<Duration> {
        self.scripts.as_mut()?.next_timer()
    }

    /// Runs the page's timers and animation frame callbacks that are due,
    /// and restyles the page if they changed it. Returns whether they did.
    pub fn run_timers(&mut self) -> bool {
        let Some(engine) = &mut self.scripts else {
            return false;
        };
        engine.run_timers(&mut self.document);
        self.after_scripts()
    }

    /// Runs what the page's timers would do in the next `time`, without
    /// waiting for it: the page's clock is moved on to each timer as it
    /// comes due. For a dump, which shows the page once, as it is after
    /// its timers have shown what they are going to. The requests its
    /// scripts make (see [`Page::take_fetches`]) are sent with `client`
    /// as they come, and answered before the clock moves on.
    pub fn settle(&mut self, time: Duration, client: &Client) {
        let mut skipped = Duration::ZERO;
        let mut sent = 0;
        // An interval every 4 ms for a second is 250 runs; more than this
        // is a page that never settles.
        for _ in 0..1000 {
            // Requests are answered first, without moving the clock on,
            // as if the network were very fast.
            let fetches = self.take_fetches();
            if !fetches.is_empty() {
                for FetchRequest { id, request } in fetches {
                    sent += 1;
                    let answer = if sent > MAX_DUMP_FETCHES {
                        Err("too many requests for a dump".to_string())
                    } else {
                        client.send(&request).map_err(|error| describe(&error))
                    };
                    self.answer(id, answer);
                }
                continue;
            }
            let Some(engine) = &mut self.scripts else {
                return;
            };
            let Some(wait) = engine.next_timer() else {
                break;
            };
            skipped += wait;
            if skipped > time {
                break;
            }
            engine.skip(wait);
            engine.run_timers(&mut self.document);
            self.after_scripts();
        }
        self.after_scripts();
    }

    /// Lets the page's listeners for an event, and its timers due at
    /// once, run for `limit` before they are stopped, rather than 100 ms
    /// (see [`script::Scripts::set_event_time_limit`]).
    fn set_event_time_limit(&mut self, limit: Duration) {
        if let Some(engine) = &mut self.scripts {
            engine.set_event_time_limit(limit);
        }
    }

    /// Something another thread can stop the page's scripts with, for
    /// good (see [`script::Scripts::stopper`]); `None` if they don't run.
    fn stopper(&self) -> Option<script::Stopper> {
        self.scripts.as_ref().map(script::Scripts::stopper)
    }

    /// A number for this page that no other page has, which stays the same
    /// for as long as it lives: to know which page an answer to a request
    /// (see [`Page::take_fetches`]) is for.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The requests the page's scripts have made (`fetch`,
    /// `XMLHttpRequest`) since the last time, for the viewer to send, in
    /// the background, with [`Client::send`]. Hand each answer back with
    /// [`Page::fetched`].
    pub fn take_fetches(&mut self) -> Vec<FetchRequest> {
        std::mem::take(&mut self.fetches)
    }

    /// Hands the page's scripts the answer to their request `id` (see
    /// [`Page::take_fetches`]), or the error that stopped it, and restyles
    /// the page if they changed it. Returns whether they did. Then they
    /// may have made more requests, or sent a form
    /// ([`Page::take_navigation`]).
    pub fn fetched(&mut self, id: u64, answer: Result<net::Response, FetchError>) -> bool {
        self.answer(id, answer.map_err(|error| describe(&error)))
    }

    /// [`Page::fetched`], with the error already described.
    fn answer(&mut self, id: u64, answer: Result<net::Response, String>) -> bool {
        let Some(engine) = &mut self.scripts else {
            return false;
        };
        engine.fetched(id, &answer, &mut self.document);
        self.after_scripts()
    }

    /// Keeps what scripts wrote to the console, and restyles the page if
    /// they changed it. Returns whether they did.
    fn after_scripts(&mut self) -> bool {
        let Some(engine) = &mut self.scripts else {
            return false;
        };
        self.console.extend(engine.take_messages());
        // Keep the console from growing without end on a busy page.
        let excess = self.console.len().saturating_sub(MAX_CONSOLE);
        self.console.drain(..excess);
        let requests = engine.take_page_requests();
        self.fetches.extend(engine.take_fetches());
        let changed = engine.take_changed();
        // A later request replaces an earlier one, as a page can only go
        // to one place.
        for request in requests {
            self.navigation = Some(match request {
                script::PageRequest::Submit { form, submitter } => {
                    Navigation::Form(self.submission(form, submitter, false))
                }
                script::PageRequest::Invalid(control) => {
                    Navigation::Form(Err(SubmitError::Required(control)))
                }
                script::PageRequest::Go { url, replace } => Navigation::Go { url, replace },
                script::PageRequest::Reload => Navigation::Reload,
                script::PageRequest::Traverse(steps) => Navigation::Traverse(steps),
                // Not a navigation: the page stays, and every one is kept.
                script::PageRequest::History {
                    url,
                    state,
                    replace,
                } => {
                    self.address = url.clone();
                    self.history.push(HistoryChange {
                        url,
                        state,
                        replace,
                    });
                    continue;
                }
            });
        }
        if changed {
            self.restyle();
        }
        changed
    }

    /// Takes where the page's scripts last asked to go, if they asked: a
    /// form to send (`form.submit()`, or a click on a submit button they
    /// heard), or an address (`location.href = ...`). The viewer should go
    /// there, or say why it can't. (Pages without scripts are sent with
    /// [`Page::submit`].)
    pub fn take_navigation(&mut self) -> Option<Navigation> {
        self.navigation.take()
    }

    /// Moves the page to another place in its history, at `url`: one a
    /// `#fragment` link made (going there, or Back or Forward to it), or
    /// one its scripts made with `pushState`, whose state is numbered
    /// `state` (see [`HistoryChange`]). Its address becomes `url`, and its
    /// scripts hear `popstate`, then `hashchange` if the `#fragment`
    /// changed. Restyles the page if they changed it, and returns whether
    /// they did.
    pub fn moved_within(&mut self, url: &Url, state: Option<u64>) -> bool {
        self.address = url.clone();
        let Some(engine) = &mut self.scripts else {
            return false;
        };
        engine.moved_within(url, state, &mut self.document);
        self.after_scripts()
    }

    /// Where the page is now: its `url`, unless it has moved within itself
    /// (to a `#fragment`, or by its scripts' `pushState`).
    pub fn address(&self) -> &Url {
        &self.address
    }

    /// The places the page's scripts have added to the history, or
    /// changed, since the last time, oldest first.
    pub fn take_history_changes(&mut self) -> Vec<HistoryChange> {
        std::mem::take(&mut self.history)
    }

    /// Tells the page's scripts how many places the tab's history has,
    /// for `history.length`, and how many come before the one on screen.
    pub fn set_history(&mut self, length: usize, index: usize) {
        if let Some(engine) = &mut self.scripts {
            engine.set_history(length, index);
        }
    }

    /// Whether the page's scripts ran: whether [`JsSettings`] allowed them
    /// for its site when it loaded. If so, `<noscript>` is hidden and
    /// `@media (scripting)` matches.
    pub fn scripting(&self) -> bool {
        self.viewport.scripting
    }

    /// Shows the page's images (`shown`), or their `alt` text. They are
    /// not shown at first, as `--dump` draws no images. Shown, an image is
    /// a blank box until it has loaded (see [`Page::image_loaded`]), or
    /// its `alt` text if its size isn't known until then.
    pub fn set_images_shown(&mut self, shown: bool) {
        self.images.shown = shown;
        self.tell_images();
    }

    /// Sets the colours of the screen the page is shown on, for inline
    /// SVGs: their colours are made readable on it, as text is. Unset,
    /// they are the page's own.
    pub fn set_screen_colors(&mut self, screen: layout::ScreenColors) {
        self.images.screen = Some(screen);
    }

    /// Tells the page's scripts what is known of its images, which the
    /// sizes of its elements depend on.
    fn tell_images(&mut self) {
        if let Some(engine) = &mut self.scripts {
            engine.set_images(self.images.clone());
        }
    }

    /// The addresses of the images the page shows, in the order they
    /// appear, each once: those to fetch. (Hidden images are left out, and
    /// so are those the page may not load, such as local files on a web
    /// page.)
    pub fn image_sources(&self) -> Vec<Url> {
        let shown = layout::Images {
            shown: true,
            ..self.images.clone()
        };
        let tree = layout::build_box_tree_with_images(&self.document, &self.styles, &shown);
        let base = paint::document_base_url(&self.document, &self.address);
        let mut sources: Vec<Url> = Vec::new();
        let mut stack: Vec<layout::BoxId> = tree.root().into_iter().collect();
        while let Some(id) = stack.pop() {
            let layout_box = tree.get(id);
            if let Some(image) = &layout_box.image
                && let Ok(url) = base.join(&image.src)
                && may_load_image(&self.url, &url)
                && !sources.contains(&url)
            {
                sources.push(url);
            }
            stack.extend(layout_box.positioned.iter().rev().map(|&(_, id)| id));
            stack.extend(layout_box.children.iter().rev());
        }
        sources
    }

    /// Notes that the image at `url` has loaded, and is `width` by
    /// `height` pixels: the page is laid out with it from now on. Returns
    /// whether that changes anything (it doesn't if this was known).
    pub fn image_loaded(&mut self, url: &Url, width: u32, height: u32) -> bool {
        let size = (width as f32, height as f32);
        let mut newly = Vec::new();
        for (src, elements) in self.images_at(url) {
            self.images.failed.remove(&src);
            if self.images.sizes.insert(src, size) != Some(size) {
                newly.extend(elements);
            }
        }
        self.images_settled(&newly, "load")
    }

    /// Notes that the image at `url` could not be loaded: it is shown as
    /// its `alt` text. Returns whether that changes anything.
    pub fn image_failed(&mut self, url: &Url) -> bool {
        let mut newly = Vec::new();
        for (src, elements) in self.images_at(url) {
            if self.images.failed.insert(src) {
                newly.extend(elements);
            }
        }
        self.images_settled(&newly, "error")
    }

    /// Tells the scripts that the images of `elements` have loaded (`kind`
    /// is `load`) or failed to (`error`), with that event at each. Returns
    /// whether the page changed: if there were any, it is drawn with them.
    /// See https://html.spec.whatwg.org/multipage/images.html#updating-the-image-data
    fn images_settled(&mut self, elements: &[NodeId], kind: &str) -> bool {
        if elements.is_empty() {
            return false;
        }
        self.tell_images();
        if let Some(engine) = &mut self.scripts {
            for &element in elements {
                engine.fire(element, kind, &mut self.document);
            }
            self.after_scripts();
        }
        true
    }

    /// The `src` attributes, as written, of the page's images whose address
    /// is `url`, each with the `<img>` elements that have it.
    fn images_at(&self, url: &Url) -> Vec<(String, Vec<NodeId>)> {
        let base = paint::document_base_url(&self.document, &self.address);
        let document = &self.document;
        let mut found: Vec<(String, Vec<NodeId>)> = Vec::new();
        let mut stack = vec![document.root()];
        while let Some(id) = stack.pop() {
            let node = document.node(id);
            if let Some(element) = node.as_element()
                && element.name() == "img"
                && let Some(src) = element.attribute("src").map(str::trim)
                && base.join(src).as_ref() == Ok(url)
            {
                match found.iter_mut().find(|(known, _)| known == src) {
                    Some((_, elements)) => elements.push(id),
                    None => found.push((src.to_string(), vec![id])),
                }
            }
            stack.extend(node.children().iter().rev());
        }
        found
    }

    /// The page's title: the text of its first `<title>` element, with
    /// runs of whitespace made single spaces. `None` if there is no title
    /// or it is blank.
    /// See https://html.spec.whatwg.org/multipage/dom.html#document.title
    pub fn title(&self) -> Option<String> {
        let document = &self.document;
        let mut stack = vec![document.root()];
        while let Some(id) = stack.pop() {
            let node = document.node(id);
            if let Some(element) = node.as_element()
                && element.is_html()
                && element.name() == "title"
            {
                // Only the title's own text nodes count, as the spec says.
                let text: String = node
                    .children()
                    .iter()
                    .filter_map(|&child| document.node(child).as_text())
                    .collect();
                let title = text.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
                return if title.is_empty() { None } else { Some(title) };
            }
            stack.extend(node.children().iter().rev());
        }
        None
    }

    /// The page laid out `columns` character cells wide, as shown by
    /// `termantula --dump-layout`.
    pub fn layout(&self, columns: usize) -> layout::PageLayout {
        layout::layout_page_with_images(
            &self.document,
            &self.styles,
            columns as f32 * CELL_WIDTH,
            &self.images,
        )
    }

    /// The page laid out `columns` character cells wide and painted: what
    /// to draw, with its links and `#id` targets.
    pub fn paint(&self, columns: usize) -> DisplayList {
        paint::paint(&self.layout(columns), &self.document, &self.url)
    }
}

/// An error and its causes, as one line.
fn error_chain(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        message.push_str(": ");
        message.push_str(&error.to_string());
        cause = error.source();
    }
    message
}

/// How many stylesheets are fetched at once, at most. Browsers open up to
/// six connections to a server at a time.
const PARALLEL_FETCHES: usize = 6;

/// Fetches every URL in `urls` with `fetch`, several at once, and returns
/// the results in the same order as `urls`. A result is `None` only if a
/// fetch panicked.
fn fetch_all<T: Send>(urls: &[Url], fetch: &(impl Fn(&Url) -> T + Sync)) -> Vec<Option<T>> {
    // The index of the next URL for a thread to take.
    let next = AtomicUsize::new(0);
    // Each thread fetches URLs until there are none left, and returns them
    // with their places in `urls`.
    let work = || {
        let mut done = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(url) = urls.get(index) else {
                return done;
            };
            done.push((index, fetch(url)));
        }
    };

    let finished: Vec<(usize, T)> = thread::scope(|scope| {
        // This thread works too, so one fewer is started. A thread that
        // can't be started just leaves more for the others.
        let helpers: Vec<_> = (1..PARALLEL_FETCHES.min(urls.len()))
            .filter_map(|_| {
                thread::Builder::new()
                    .name("termantula-fetch".to_string())
                    .spawn_scoped(scope, work)
                    .ok()
            })
            .collect();
        let mut results = work();
        for helper in helpers {
            // A helper that panicked loses its results, leaving their
            // places empty.
            if let Ok(done) = helper.join() {
                results.extend(done);
            }
        }
        results
    });
    let mut results: Vec<Option<T>> = urls.iter().map(|_| None).collect();
    for (index, result) in finished {
        results[index] = Some(result);
    }
    results
}

/// Whether a page at `page_url` may load a resource from `url`. A page from
/// the web must not read files on this computer: only a local page may load
/// local files.
/// An error and what caused it, on one line, for a page's console: such
/// as `could not fetch https://example.com/: connection refused`.
fn describe(error: &FetchError) -> String {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// Whether a page at `page_url` may show the image at `url`: one it may
/// load, or one carried in a `data:` URL.
fn may_load_image(page_url: &Url, url: &Url) -> bool {
    url.scheme() == "data" || may_load(page_url, url)
}

/// How deep `@import`s may go: a stylesheet importing one that imports
/// another, and so on. Browsers have no limit but loops; this keeps a
/// server making up new stylesheets forever from stopping the page.
const MAX_IMPORT_DEPTH: usize = 8;

/// The stylesheets `sheet` imports with `@import`, fetched relative to
/// `sheet_url`, each with the stylesheets it imports in turn, by the
/// `@import`'s URL as written. `chain` is the URLs of `sheet` and the
/// stylesheets importing it: a stylesheet that imports one of them is
/// left out, so loops end. Those that fail are left out, with a warning.
fn load_imports(
    sheet: &Stylesheet,
    sheet_url: &Url,
    page_url: &Url,
    fetch: &(impl Fn(&Url) -> Result<String, String> + Sync),
    chain: &mut Vec<Url>,
    warnings: &mut Vec<String>,
) -> HashMap<String, Stylesheet> {
    let mut wanted = Vec::new();
    for import in &sheet.imports {
        match sheet_url.join(&import.href) {
            Ok(url) if !may_load(page_url, &url) => warnings.push(format!(
                "skipped stylesheet {}: {} stylesheets are not allowed on this page",
                import.href,
                url.scheme()
            )),
            Ok(url) if chain.contains(&url) || chain.len() >= MAX_IMPORT_DEPTH => {
                warnings.push(format!(
                    "skipped stylesheet {}: imported in a loop",
                    import.href
                ));
            }
            Ok(url) => wanted.push((import.href.clone(), url)),
            Err(_) => warnings.push(format!(
                "skipped stylesheet {}: not a valid URL",
                import.href
            )),
        }
    }
    let urls: Vec<Url> = wanted.iter().map(|(_, url)| url.clone()).collect();
    let fetched = fetch_all(&urls, fetch);
    let mut loaded = HashMap::new();
    for ((href, url), result) in wanted.into_iter().zip(fetched) {
        let css = match result.unwrap_or_else(|| Err("not fetched".to_string())) {
            Ok(css) => css,
            Err(error) => {
                warnings.push(format!("skipped stylesheet {href}: {error}"));
                continue;
            }
        };
        let imported = Stylesheet::parse(&css);
        chain.push(url.clone());
        let inner = load_imports(&imported, &url, page_url, fetch, chain, warnings);
        chain.pop();
        loaded.insert(href, imported.with_imports("", |href| inner.get(href)));
    }
    loaded
}

/// Whether a page at `page_url` may load `url`, such as a stylesheet or
/// script: from the web, or from a file if it is a file itself.
fn may_load(page_url: &Url, url: &Url) -> bool {
    match url.scheme() {
        "http" | "https" => true,
        "file" => page_url.scheme() == "file",
        _ => false,
    }
}

#[cfg(test)]
mod tests;
