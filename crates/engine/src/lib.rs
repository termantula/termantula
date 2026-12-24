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
mod render;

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
pub use extract::Format as ExtractFormat;
pub use form::{Submission, SubmitError};
pub use js::JsSettings;
pub use loader::{Load, Loaded, Loader, Ticket};
pub use net::{Client, FetchError, Initiator, Post, Response, Storage};
pub use net::{DEFAULT_SEARCH_URL, address_from_input, default_cookie_file, default_storage_file};
pub use page_thread::{Frame, PageHandle, Reply, Request, Spawner, Timers, Update, View};
pub use render::{RenderOptions, Rendered, RenderedLink, Span, SpanStyle, render};
pub use script::{FetchRequest, Level, Message};
pub use style::Viewport;
use url::Url;

mod fetching;
mod images;
mod input;
mod script_tasks;

use fetching::{describe, error_chain, fetch_all, load_imports, may_load, may_load_image};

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
        print: false,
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
        client: client.clone(),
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

    /// A number for this page that no other page has, which stays the same
    /// for as long as it lives: to know which page an answer to a request
    /// (see [`Page::take_fetches`]) is for.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Where the page is now: its `url`, unless it has moved within itself
    /// (to a `#fragment`, or by its scripts' `pushState`).
    pub fn address(&self) -> &Url {
        &self.address
    }

    /// Whether the page's scripts ran: whether [`JsSettings`] allowed them
    /// for its site when it loaded. If so, `<noscript>` is hidden and
    /// `@media (scripting)` matches.
    pub fn scripting(&self) -> bool {
        self.viewport.scripting
    }

    /// Sets the colours of the screen the page is shown on, for inline
    /// SVGs: their colours are made readable on it, as text is. Unset,
    /// they are the page's own.
    pub fn set_screen_colors(&mut self, screen: layout::ScreenColors) {
        self.images.screen = Some(screen);
    }

    /// The page's title: the text of its first `<title>` element, with
    /// runs of whitespace made single spaces and control characters taken
    /// out. `None` if there is no title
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
                let mut title = text.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
                // A terminal showing the title would act on these.
                title.retain(|c| !c.is_control());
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

    /// The page's main content in `format`: what the page marks as its
    /// main content, without navigation, sidebars, or what is hidden on
    /// the screen or in print.
    pub fn extract(&mut self, format: ExtractFormat) -> String {
        // The page styled again as if printed: sites hide edit links,
        // feedback forms and sidebars there.
        let print = Viewport {
            print: true,
            ..self.viewport
        };
        let sheets = self.current_sheets();
        let print_styles = style::compute_styles(&self.document, &sheets, &print);
        let base = paint::document_base_url(&self.document, &self.address);
        let source = extract::Source {
            document: &self.document,
            styles: &self.styles,
            print_styles: Some(&print_styles),
            base: &base,
            url: &self.address,
        };
        match format {
            ExtractFormat::Markdown => extract::markdown(&source),
            ExtractFormat::Text => extract::text(&source),
            ExtractFormat::Json => extract::json(&source, self.title().as_deref()),
        }
    }
}

#[cfg(test)]
mod tests;
