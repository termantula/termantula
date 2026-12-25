//! JavaScript for Termantula: runs a page's scripts.
//!
//! The rest of Termantula sees only the types here ([`Scripts`],
//! [`Message`], [`ScriptError`], [`PageRequest`], [`FetchRequest`]), never the JavaScript engine underneath
//! (QuickJS, through the `rquickjs` crate). Changing engines means
//! changing this crate alone.
//!
//! Scripts from the web are untrusted, so each run has limits: on memory,
//! on how deep calls go, and on time, so an endless loop is stopped
//! rather than freezing the browser.

mod crypto;
mod dom;
mod fetch;
mod location;
mod modules;
mod navigator;
mod rendering;
mod running;
mod sheets;
mod storage;
mod view;

pub use dom::PageRequest;
pub use fetch::FetchRequest;
pub use modules::ModuleSender;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ::dom::{Document, NodeId};
use std::time::{Duration, Instant};

use url::Url;

use rquickjs::{CatchResultExt, CaughtError, Context, Ctx, Function, Object, Runtime, Value};

/// The most memory a page's scripts may use together: 256 MiB.
const MEMORY_LIMIT: usize = 256 * 1024 * 1024;

/// How much stack the engine may use for calls in scripts: enough for
/// deep recursion in real code, well within the thread's stack.
const STACK_LIMIT: usize = 1024 * 1024;

/// How long one script may run before it is stopped, and the listeners
/// for the page having loaded, which often do a script's work.
const TIME_LIMIT: Duration = Duration::from_secs(2);

/// How long the listeners for one event, such as a click, and the timers
/// due at once, may run, unless [`Scripts::set_event_time_limit`] says
/// otherwise. A dump waits for them, so this is much shorter.
const EVENT_TIME_LIMIT: Duration = Duration::from_millis(100);

/// The property a rejected promise is marked with, to know it again if a
/// handler is added later.
const REJECTION_MARK: &str = "__termantula_rejection";

/// The timers: `setTimeout` and the like (see timers.js).
const TIMERS_JS: &str = include_str!("timers.js");

/// Elements' own classes, with their attributes as properties (see
/// elements.js).
const ELEMENTS_JS: &str = include_str!("elements.js");

/// Form controls' classes, and what clicking a checkbox does (see
/// forms.js).
const FORMS_JS: &str = include_str!("forms.js");

/// `customElements` (see custom.js).
const CUSTOM_JS: &str = include_str!("custom.js");

/// `history` and `structuredClone` (see history.js).
const HISTORY_JS: &str = include_str!("history.js");

/// `MutationObserver` (see observe.js).
const OBSERVE_JS: &str = include_str!("observe.js");
/// `getComputedStyle` and the sizes of elements (see rendering.rs).
const RENDERING_JS: &str = include_str!("rendering.js");
/// `ResizeObserver` (see resize.js).
const RESIZE_JS: &str = include_str!("resize.js");
/// `TextEncoder`, `TextDecoder`, `Blob`, `File` and `FormData` (see
/// encoding.js).
const ENCODING_JS: &str = include_str!("encoding.js");
/// `IntersectionObserver`, an approximation until scripts see layout.
const INTERSECT_JS: &str = include_str!("intersect.js");

/// How many messages a page's console keeps; older ones are dropped.
const MAX_MESSAGES: usize = 1000;

/// What the console is told, with the global functions it is told through.
/// The page can't see these: they are taken off the global object once
/// `console` has them.
const PRELUDE: &str = r#"
(() => {
    const send = globalThis.__termantula_console;
    delete globalThis.__termantula_console;
    const text = (values) => values.map((value) => {
        if (typeof value === "string") return value;
        if (value instanceof Error) {
            // With where it was thrown, as browsers show it.
            const stack = typeof value.stack === "string" ? value.stack.trimEnd() : "";
            return stack ? String(value) + "\n" + stack : String(value);
        }
        try {
            const json = JSON.stringify(value);
            return json === undefined ? String(value) : json;
        } catch (_) {
            return String(value);
        }
    }).join(" ");
    const console = {};
    for (const [name, level] of [
        ["log", 0], ["info", 0], ["debug", 0], ["warn", 1], ["error", 2],
    ]) {
        console[name] = (...values) => send(level, text(values));
    }
    globalThis.console = console;
    globalThis.window = globalThis;
    globalThis.self = globalThis;
})();
"#;

/// How serious a console message is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// `console.log`, `console.info` and `console.debug`.
    Log,
    /// `console.warn`.
    Warn,
    /// `console.error`, and errors scripts don't catch.
    Error,
}

/// A message on the page's console.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// How serious it is.
    pub level: Level,
    /// What it says.
    pub text: String,
}

impl Message {
    /// What it says on its first line: for an error, its name and message
    /// without the stack of where it was thrown, which is on the lines below.
    pub fn first_line(&self) -> &str {
        self.text.lines().next().unwrap_or_default()
    }
}

/// Why a script did not run to the end.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScriptError {
    /// The engine could not be started.
    #[error("could not start JavaScript: {0}")]
    Setup(String),
    /// The script threw an error it did not catch, or could not be parsed.
    /// The message is as the engine gives it, such as
    /// `ReferenceError: x is not defined`.
    #[error("{0}")]
    Uncaught(String),
    /// The script ran for longer than allowed (this long), and was stopped.
    #[error("stopped: ran for longer than {} ms", .0.as_millis())]
    TooSlow(Duration),
}

/// Stops a page's scripts from another thread (see [`Scripts::stopper`]).
/// Cheap to clone.
#[derive(Debug, Clone)]
pub struct Stopper(Arc<AtomicBool>);

impl Stopper {
    /// Stops the page's scripts, for good.
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// What kind of script a `<script>` holds: a classic script, or a module
/// (`type="module"`).
/// See <https://html.spec.whatwg.org/multipage/webappapis.html#concept-script>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptKind {
    /// A classic script: not strict unless it asks to be, and its
    /// top-level declarations are global.
    Classic,
    /// A module: strict, with declarations of its own, and able to import
    /// others (see [`Scripts::set_module_sender`]).
    Module,
}

/// What [`Scripts::run_lent`] runs.
#[derive(Debug, Clone, Copy)]
enum Work<'a> {
    /// The answer to the request with this number: what the page may see
    /// of it, or why there is none.
    Fetched {
        id: u64,
        answer: &'a Result<net::Response, String>,
    },
    /// A script, with where it came from, and what kind it is.
    Script {
        source: &'a str,
        name: &'a str,
        kind: ScriptKind,
    },
    /// The listeners for the page having been parsed.
    Interactive,
    /// The listeners for its deferred scripts having run.
    Parsed,
    /// The listeners for the page having loaded.
    Loaded,
    /// A simple event, of this type, at the node with this id.
    Fire(u32, &'a str),
    /// The viewport has changed size: `change` at media query lists, then
    /// `resize`.
    Resized,
    /// The listeners for a click on the node with this id.
    Click(u32),
    /// `input` and then `change`, at the node with this id.
    Changed(u32),
    /// The page has moved within itself, from one address to another
    /// (with a new `#fragment`): `hashchange`.
    Moved {
        old: &'a str,
        new: &'a str,
        state: Option<u64>,
    },
    /// Sending the form with this id, with no button: `submit`, then the
    /// request to send it.
    Submit(u32),
    /// The timers and animation frame callbacks that are due.
    Timers,
}

/// The page's clock, which timers go by: the time since the page's
/// scripts started, plus any time skipped (see [`Scripts::skip`]).
struct Clock {
    start: Instant,
    skipped: Duration,
}

impl Clock {
    /// The time on the clock.
    fn now(&self) -> Duration {
        self.start.elapsed() + self.skipped
    }
}

/// A page's JavaScript: the global environment its scripts share, and what
/// they have written to the console. It is kept for as long as the page,
/// for its event listeners.
pub struct Scripts {
    // The context is dropped before the runtime it belongs to: fields are
    // dropped in the order they are declared.
    context: Context,
    /// Kept for as long as the context: it is what the context runs in.
    _runtime: Runtime,
    /// When the script running now must stop by, read by the engine's
    /// interrupt handler.
    deadline: Arc<Mutex<Instant>>,
    /// Whether the page's scripts are to stop for good (see
    /// [`Scripts::stopper`]), also read by the interrupt handler.
    stopped: Arc<AtomicBool>,
    /// How long listeners and timers may run (see
    /// [`Scripts::set_event_time_limit`]).
    event_limit: Duration,
    /// What scripts have written to the console, oldest first.
    messages: Arc<Mutex<Vec<Message>>>,
    /// Promises rejected with nothing yet to handle them: a number each is
    /// marked with, and what to log for it.
    rejections: Arc<Mutex<Vec<(u64, String)>>>,
    /// The document while it is lent to scripts, for the DOM functions.
    shared: Arc<dom::Shared>,
    /// The page's clock, for timers.
    clock: Arc<Mutex<Clock>>,
}

impl Scripts {
    /// A fresh environment for a page's scripts.
    pub fn new() -> Result<Scripts, ScriptError> {
        let setup = |error: rquickjs::Error| ScriptError::Setup(error.to_string());
        let runtime = Runtime::new().map_err(setup)?;
        runtime.set_memory_limit(MEMORY_LIMIT);
        runtime.set_max_stack_size(STACK_LIMIT);
        let deadline = Arc::new(Mutex::new(Instant::now() + TIME_LIMIT));
        let handler_deadline = Arc::clone(&deadline);
        let stopped = Arc::new(AtomicBool::new(false));
        let handler_stopped = Arc::clone(&stopped);
        // The engine calls this now and then while a script runs; `true`
        // stops it.
        runtime.set_interrupt_handler(Some(Box::new(move || {
            handler_stopped.load(Ordering::Relaxed) || Instant::now() > *lock(&handler_deadline)
        })));
        let messages: Arc<Mutex<Vec<Message>>> = Arc::new(Mutex::new(Vec::new()));
        // A promise rejected with nothing to handle it is noted, and
        // forgotten if a handler is added later on. Those still unhandled
        // when the script's callbacks have run are logged (see `run`).
        // Each is marked with a number, to know it again.
        let rejections: Arc<Mutex<Vec<(u64, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let tracked = Arc::clone(&rejections);
        let next = Mutex::new(0u64);
        runtime.set_host_promise_rejection_tracker(Some(Box::new(
            move |_ctx, promise, reason, handled| {
                let Some(promise) = promise.as_object() else {
                    return;
                };
                if handled {
                    if let Ok(id) = promise.get::<_, u64>(REJECTION_MARK) {
                        lock(&tracked).retain(|(known, _)| *known != id);
                    }
                    return;
                }
                let id = {
                    let mut next = lock(&next);
                    *next += 1;
                    *next
                };
                if promise.set(REJECTION_MARK, id).is_ok() {
                    let text = console_text(reason);
                    let value = text.strip_prefix("uncaught ").unwrap_or(&text);
                    lock(&tracked).push((id, format!("uncaught (in promise) {value}")));
                }
            },
        )));
        let context = Context::full(&runtime).map_err(setup)?;
        let console_messages = Arc::clone(&messages);
        let error_messages = Arc::clone(&messages);
        let shared = Arc::new(dom::Shared::default());
        // What a module imports is fetched when it is imported.
        runtime.set_loader(
            modules::ModuleResolver {
                shared: Arc::clone(&shared),
            },
            modules::ModuleLoader {
                shared: Arc::clone(&shared),
                deadline: Arc::clone(&deadline),
                loaded: 0,
            },
        );
        let clock = Arc::new(Mutex::new(Clock {
            start: Instant::now(),
            skipped: Duration::ZERO,
        }));
        let timer_clock = Arc::clone(&clock);
        context.with(|ctx| {
            // Set up in a closure, so `?` stops at its end, where an
            // exception can be described.
            let installed = (|| {
                let send = Function::new(ctx.clone(), move |level: i32, text: String| {
                    let level = match level {
                        1 => Level::Warn,
                        2 => Level::Error,
                        _ => Level::Log,
                    };
                    push(&console_messages, Message { level, text });
                })?;
                ctx.globals().set("__termantula_console", send)?;
                ctx.eval::<(), _>(PRELUDE)?;
                dom::install(&ctx, &shared)?;
                // For errors callbacks throw, which don't stop the script
                // or event they ran for: written to the console at once.
                let report = Function::new(ctx.clone(), move |error: Value| {
                    let text = console_text(error);
                    let level = Level::Error;
                    push(&error_messages, Message { level, text });
                })?;
                let native: Object = ctx.globals().get("__termantula_dom")?;
                native.set("report", report)?;
                // What the DOM script gives back is for the browser alone
                // (see `internal`), so it is kept in the runtime, where
                // pages can't reach it.
                let internals: Object = ctx.eval(dom::DOM_JS)?;
                let now = Function::new(ctx.clone(), move || -> f64 {
                    lock(&timer_clock).now().as_secs_f64() * 1000.0
                })?;
                let timers: Function = ctx.eval(TIMERS_JS)?;
                timers.call::<_, ()>((internals.clone(), now))?;
                let elements: Function = ctx.eval(ELEMENTS_JS)?;
                elements.call::<_, ()>((internals.clone(),))?;
                let forms: Function = ctx.eval(FORMS_JS)?;
                forms.call::<_, ()>((internals.clone(),))?;
                let custom: Function = ctx.eval(CUSTOM_JS)?;
                custom.call::<_, ()>((internals.clone(),))?;
                let observers: Function = ctx.eval(OBSERVE_JS)?;
                observers.call::<_, ()>((internals.clone(),))?;
                let intersections: Function = ctx.eval(INTERSECT_JS)?;
                intersections.call::<_, ()>((internals.clone(),))?;
                let addresses: Function = ctx.eval(location::LOCATION_JS)?;
                addresses.call::<_, ()>((internals.clone(),))?;
                let history: Function = ctx.eval(HISTORY_JS)?;
                history.call::<_, ()>((internals.clone(),))?;
                let encoding: Function = ctx.eval(ENCODING_JS)?;
                encoding.call::<_, ()>((internals.clone(),))?;
                let requests: Function = ctx.eval(fetch::FETCH_JS)?;
                requests.call::<_, ()>((internals.clone(),))?;
                let viewport: Function = ctx.eval(view::VIEW_JS)?;
                viewport.call::<_, ()>((internals.clone(),))?;
                let navigator: Function = ctx.eval(navigator::NAVIGATOR_JS)?;
                navigator.call::<_, ()>((internals.clone(),))?;
                let random: Function = ctx.eval(crypto::CRYPTO_JS)?;
                random.call::<_, ()>((internals.clone(),))?;
                let cssom: Function = ctx.eval(sheets::CSSOM_JS)?;
                cssom.call::<_, ()>((internals.clone(),))?;
                let rendering: Function = ctx.eval(RENDERING_JS)?;
                rendering.call::<_, ()>((internals.clone(),))?;
                let resize: Function = ctx.eval(RESIZE_JS)?;
                resize.call::<_, ()>((internals.clone(),))?;
                let storage: Function = ctx.eval(storage::STORAGE_JS)?;
                storage.call::<_, ()>((internals.clone(),))?;
                match ctx.store_userdata(internals) {
                    Ok(_) => Ok(()),
                    Err(_) => Err(rquickjs::Error::Unknown),
                }
            })();
            installed
                .catch(&ctx)
                .map_err(|error| ScriptError::Setup(describe(error).to_string()))
        })?;
        Ok(Scripts {
            context,
            _runtime: runtime,
            deadline,
            stopped,
            event_limit: EVENT_TIME_LIMIT,
            messages,
            rejections,
            shared,
            clock,
        })
    }

    /// Lets listeners for an event, and the timers due at once, run for
    /// `limit` before they are stopped, rather than 100 ms: for a page
    /// that runs on a thread of its own, which nothing waits for.
    pub fn set_event_time_limit(&mut self, limit: Duration) {
        self.event_limit = limit;
    }

    /// Something another thread can stop the page's scripts with: the one
    /// running is stopped at once, and every one after it as soon as it
    /// starts. For a page that is closed while its scripts are busy.
    pub fn stopper(&self) -> Stopper {
        Stopper(Arc::clone(&self.stopped))
    }

    /// Runs a script on `document`, `name` being where it came from (for
    /// error messages), such as the page's address. An error it doesn't
    /// catch is returned, and also written to the console, as browsers do.
    /// Whether it changed the document is told by
    /// [`Scripts::take_changed`].
    ///
    /// The scripts' `document` is the same from one run to the next (they
    /// keep their objects for its nodes), so pass the same document each
    /// time.
    pub fn run(
        &mut self,
        source: &str,
        name: &str,
        document: &mut Document,
    ) -> Result<(), ScriptError> {
        let work = Work::Script {
            source,
            name,
            kind: ScriptKind::Classic,
        };
        self.lend(document, work, TIME_LIMIT).map(|_| ())
    }

    /// Runs the script in `element`, a `<script>` in `document`, as
    /// [`Scripts::run`] does, with `document.currentScript` being
    /// `element` while it runs.
    pub fn run_element(
        &mut self,
        element: NodeId,
        source: &str,
        name: &str,
        document: &mut Document,
    ) -> Result<(), ScriptError> {
        *lock(&self.shared.current_script) = Some(element);
        let result = self.run(source, name, document);
        *lock(&self.shared.current_script) = None;
        result
    }

    /// Runs the script in `element`, a `<script>` the parser has just
    /// finished, as [`Scripts::run_element`] does, while `parser` waits
    /// for it, so that what it writes with `document.write` is parsed
    /// there. The document is the parser's. Returns the parser, to go on.
    pub fn run_in_parser(
        &mut self,
        element: NodeId,
        source: &str,
        name: &str,
        mut parser: ::dom::Parser,
    ) -> ::dom::Parser {
        let mut document = std::mem::take(parser.document());
        running::PARSER.with(|slot| *slot.borrow_mut() = Some(parser));
        // An error is on the console already.
        let _ = self.run_element(element, source, name, &mut document);
        let parser = running::PARSER.with(|slot| slot.borrow_mut().take());
        // Always there: only this puts it there and takes it away.
        let mut parser = parser.unwrap_or_else(|| ::dom::Parser::new("", true));
        *parser.document() = document;
        parser
    }

    /// Runs `source`, the script of `kind` in `element`, from `url` (the
    /// page's, if it is the element's own text), when the parser isn't
    /// waiting for it: it is `async` or `defer`, or a module. What it
    /// writes with `document.write` is ignored, as browsers do. A classic
    /// script runs as [`Scripts::run_element`] does; a module, with
    /// `document.currentScript` being `null`.
    pub fn run_external(
        &mut self,
        element: NodeId,
        source: &str,
        url: &str,
        kind: ScriptKind,
        document: &mut Document,
    ) -> Result<(), ScriptError> {
        self.shared.external_scripts.fetch_add(1, Ordering::Relaxed);
        let result = match kind {
            ScriptKind::Classic => self.run_element(element, source, url, document),
            ScriptKind::Module => {
                let work = Work::Script {
                    source,
                    name: url,
                    kind,
                };
                self.lend(document, work, TIME_LIMIT).map(|_| ())
            }
        };
        self.shared.external_scripts.fetch_sub(1, Ordering::Relaxed);
        result
    }

    /// Tells the page it has been parsed, before its deferred scripts
    /// run: `document.readyState` becomes `interactive`, and
    /// `readystatechange` fires. A listener's error is written to the
    /// console; one that runs for too long stops the rest.
    pub fn interactive(&mut self, document: &mut Document) -> Result<(), ScriptError> {
        self.lend(document, Work::Interactive, TIME_LIMIT)
            .map(|_| ())
    }

    /// Tells the page, after [`Scripts::interactive`], that its deferred
    /// scripts have run: the `DOMContentLoaded` event fires. Errors are
    /// treated as there.
    pub fn parsed(&mut self, document: &mut Document) -> Result<(), ScriptError> {
        self.lend(document, Work::Parsed, TIME_LIMIT).map(|_| ())
    }

    /// Tells the page it has loaded, after [`Scripts::parsed`], once what
    /// it links to has loaded too: `document.readyState` becomes
    /// `complete` and the window's `load` event fires (after
    /// `readystatechange`).
    pub fn loaded(&mut self, document: &mut Document) -> Result<(), ScriptError> {
        self.lend(document, Work::Loaded, TIME_LIMIT).map(|_| ())
    }

    /// Tells the scripts the size of their viewport, and what media
    /// queries ask about it, for `matchMedia` and `innerWidth`; the
    /// default is an 80×24 terminal's. To change it later, use
    /// [`Scripts::resize`].
    pub fn set_viewport(&mut self, viewport: style::Viewport) {
        *lock(&self.shared.viewport) = viewport;
        lock(&self.shared.rendering).forget();
    }

    /// Gives the scripts the CSS of the page's linked stylesheets, by their
    /// `<link>` elements, once the browser has loaded them: with the
    /// page's `<style>` elements, they are what `getComputedStyle` and the
    /// sizes of elements go by, and `document.styleSheets` holds. Until
    /// then, there are only the `<style>` elements.
    pub fn set_linked_stylesheets(&mut self, linked: HashMap<NodeId, String>) {
        let mut rendering = lock(&self.shared.rendering);
        rendering.sheets.set_linked(linked);
        rendering.forget();
    }

    /// Gives the scripts the stylesheets the page's stylesheets import with
    /// `@import`, loaded (with their own imports in them), by the element
    /// each importing stylesheet comes from, and then by the `@import`'s URL
    /// as written. Give them before [`Scripts::set_linked_stylesheets`].
    pub fn set_imported_stylesheets(&mut self, imported: HashMap<NodeId, sheets::Imported>) {
        let mut rendering = lock(&self.shared.rendering);
        rendering.sheets.set_imported(imported);
        rendering.forget();
    }

    /// The page's stylesheets as they stand, in order, for styling it: its
    /// `<style>` elements and loaded linked stylesheets, with the rules its
    /// scripts added to them and took away, and those its scripts added.
    pub fn stylesheets(&mut self, document: &Document) -> Arc<Vec<style::Stylesheet>> {
        lock(&self.shared.rendering).sheets.list(document)
    }

    /// Tells the scripts what the browser knows of the page's images: whether
    /// they are shown, and the sizes of those loaded, which the sizes of
    /// elements depend on.
    pub fn set_images(&mut self, images: layout::Images) {
        let mut rendering = lock(&self.shared.rendering);
        rendering.images = images;
        rendering.forget();
    }

    /// Tells the scripts their viewport has changed to `viewport`: media
    /// query lists whose answer changed hear `change`, then the window
    /// hears `resize`. Their listeners may run for at most 100 ms (see
    /// [`Scripts::set_event_time_limit`]).
    pub fn resize(&mut self, viewport: style::Viewport, document: &mut Document) {
        self.set_viewport(viewport);
        let _ = self.lend(document, Work::Resized, self.event_limit);
    }

    /// Fires a simple event of type `kind` (one that doesn't bubble and
    /// can't be cancelled) at `node`, such as `load` at a `<script>` that
    /// has run. Its listeners may run for at most 100 ms (see
    /// [`Scripts::set_event_time_limit`]).
    pub fn fire(&mut self, node: NodeId, kind: &str, document: &mut Document) {
        let work = Work::Fire(dom::index(node), kind);
        let _ = self.lend(document, work, self.event_limit);
    }

    /// Tells the page you clicked `node`: the `click` event. Returns
    /// whether the browser should go on to do what the click does, such as
    /// following a link: false if a listener cancelled it. Listeners'
    /// errors are written to the console.
    pub fn click(&mut self, node: NodeId, document: &mut Document) -> bool {
        let work = Work::Click(dom::index(node));
        self.lend(document, work, self.event_limit).unwrap_or(true)
    }

    /// Tells the page you changed form field `node`: typed in it, or chose
    /// one of its options. (Clicking a checkbox is [`Scripts::click`].)
    /// Its `input` and `change` listeners run, for at most 100 ms (see
    /// [`Scripts::set_event_time_limit`]).
    pub fn changed(&mut self, node: NodeId, document: &mut Document) {
        let work = Work::Changed(dom::index(node));
        let _ = self.lend(document, work, self.event_limit);
    }

    /// Asks to send form `form` as pressing Enter in one of its fields does
    /// when it has no submit button: its controls are checked, its
    /// `submit` listeners run (for at most 100 ms, or as
    /// [`Scripts::set_event_time_limit`] says) and may cancel it, and
    /// then the request is among [`Scripts::take_page_requests`].
    pub fn submit(&mut self, form: NodeId, document: &mut Document) {
        let work = Work::Submit(dom::index(form));
        let _ = self.lend(document, work, self.event_limit);
    }

    /// Tells the scripts where their page is: `page`, its address, which
    /// their requests come from (its origin decides which other sites
    /// they may read), and `base`, which relative URLs are resolved
    /// against. Until this is called, their requests come from
    /// `about:blank`, which may read no site that doesn't allow every one.
    pub fn set_url(&mut self, page: &Url, base: &Url) {
        *lock(&self.shared.urls) = Some(dom::PageUrls {
            page: page.clone(),
            base: base.clone(),
        });
    }

    /// Gives the scripts what fetches the code of the modules their
    /// modules import (`import`, `import()`), at once. Until then, a
    /// module that imports another fails.
    pub fn set_module_sender(&mut self, sender: ModuleSender) {
        *lock(&self.shared.module_sender) = Some(sender);
    }

    /// Gives the scripts the browser's cookies, for `document.cookie` on
    /// their page (see [`Scripts::set_url`]). Until then, it is always
    /// empty, and setting it does nothing.
    pub fn set_cookies(&mut self, cookies: net::Cookies) {
        *lock(&self.shared.cookies) = Some(cookies);
    }

    /// Gives the scripts the stores for `localStorage` (the browser's,
    /// shared by every tab) and `sessionStorage` (the tab's). Until then,
    /// each is kept only while these scripts run.
    pub fn set_storage(&mut self, local: net::Storage, session: net::Storage) {
        *lock(&self.shared.storage) = [local, session];
    }

    /// Tells the scripts their page has moved to another place in its
    /// history, at `url`: one a `#fragment` link made, or `pushState`,
    /// when you go Back or Forward to it or follow the link. Their
    /// `location` follows; `history.state` becomes the state numbered
    /// `state` (from [`PageRequest::History`]), or `null`; and they hear
    /// `popstate`, then `hashchange` if the `#fragment` changed, for at
    /// most 100 ms in all.
    /// See <https://html.spec.whatwg.org/multipage/browsing-the-web.html#updating-the-document>
    pub fn moved_within(&mut self, url: &Url, state: Option<u64>, document: &mut Document) {
        let old = {
            let mut urls = lock(&self.shared.urls);
            let Some(urls) = urls.as_mut() else {
                return;
            };
            // Without a `<base>`, the base URL is the address.
            if urls.base == urls.page {
                urls.base = url.clone();
            }
            std::mem::replace(&mut urls.page, url.clone())
        };
        let (old, new) = (old.to_string(), url.to_string());
        let work = Work::Moved {
            old: &old,
            new: &new,
            state,
        };
        let _ = self.lend(document, work, self.event_limit);
    }

    /// Tells the scripts how many places the tab's history has, for
    /// `history.length`, and how many come before the one on screen (so
    /// that `pushState` can tell the length it makes).
    pub fn set_history(&mut self, length: usize, index: usize) {
        *lock(&self.shared.history) = (length, index);
    }

    /// The requests scripts have made since the last time (`fetch`,
    /// `XMLHttpRequest`, and scripts they added: `<script src>`), oldest
    /// first, for the browser to send with [`net::Client::send`]. Hand
    /// each answer back with [`Scripts::fetched`].
    pub fn take_fetches(&mut self) -> Vec<FetchRequest> {
        std::mem::take(&mut *lock(&self.shared.fetches))
    }

    /// Of the requests scripts have made, only those for scripts they
    /// added (`<script src>`, [`net::Destination::Script`]), oldest first;
    /// the others are left for [`Scripts::take_fetches`]. A page that is
    /// loading waits for these before its `load` event.
    pub fn take_script_loads(&mut self) -> Vec<FetchRequest> {
        let mut fetches = lock(&self.shared.fetches);
        fetches
            .extract_if(.., |fetch| {
                fetch.request.destination == net::Destination::Script
            })
            .collect()
    }

    /// Hands the scripts the answer to their request `id` (see
    /// [`Scripts::take_fetches`]), or why there is none, which is written to
    /// the console. Their promises are settled, and their listeners run,
    /// for at most 100 ms (see [`Scripts::set_event_time_limit`]); a script
    /// that was asked for runs, for at most 2
    /// seconds.
    pub fn fetched(
        &mut self,
        id: u64,
        answer: &Result<net::Response, String>,
        document: &mut Document,
    ) {
        if let Err(reason) = answer {
            push(
                &self.messages,
                Message {
                    level: Level::Error,
                    text: reason.clone(),
                },
            );
        }
        // A script that arrives may run as long as one in the page.
        let limit = if lock(&self.shared.script_loads).remove(&id) {
            TIME_LIMIT
        } else {
            self.event_limit
        };
        let _ = self.lend(document, Work::Fetched { id, answer }, limit);
    }

    /// What scripts have asked the browser to do since the last time,
    /// oldest first: send a form (`form.submit()`, a click on a submit
    /// button), or go somewhere (`location.href = ...`). Only the browser
    /// can.
    pub fn take_page_requests(&mut self) -> Vec<PageRequest> {
        std::mem::take(&mut *lock(&self.shared.requests))
    }

    /// How long until the next timer (`setTimeout`, `setInterval`) or
    /// animation frame is due: zero if one is due now, `None` if none is
    /// waiting.
    pub fn next_timer(&mut self) -> Option<Duration> {
        *lock(&self.deadline) = Instant::now() + EVENT_TIME_LIMIT;
        let due: Option<f64> = self
            .context
            .with(|ctx| internal(&ctx, "nextDue", ()).ok())
            .flatten();
        let due = due.filter(|due| due.is_finite())?;
        let now = lock(&self.clock).now().as_secs_f64() * 1000.0;
        Some(Duration::from_secs_f64((due - now).max(0.0) / 1000.0))
    }

    /// Runs the timers that are due, and the animation frame callbacks if
    /// a frame is due, on `document`. Their errors are written to the
    /// console. Together they may run for 100 ms (see
    /// [`Scripts::set_event_time_limit`]); one that runs longer is
    /// stopped, and its timer cleared.
    pub fn run_timers(&mut self, document: &mut Document) {
        let _ = self.lend(document, Work::Timers, self.event_limit);
    }

    /// Moves the page's clock on by `time`, as if that much time had
    /// passed, without waiting. Then more timers may be due.
    pub fn skip(&mut self, time: Duration) {
        lock(&self.clock).skipped += time;
    }

    /// Runs `work` with `document` lent to the DOM functions, then takes
    /// it back.
    fn lend(
        &mut self,
        document: &mut Document,
        work: Work<'_>,
        limit: Duration,
    ) -> Result<bool, ScriptError> {
        *lock(&self.shared.document) = std::mem::take(document);
        // The browser, or the parser, may have changed it since scripts
        // last saw it.
        lock(&self.shared.rendering).forget();
        let result = self.run_lent(work, limit);
        *document = std::mem::take(&mut *lock(&self.shared.document));
        result
    }

    /// Whether scripts have changed the document since the last time this
    /// was asked.
    pub fn take_changed(&mut self) -> bool {
        self.shared.changed.swap(false, Ordering::Relaxed)
    }

    /// Runs `work` on the document lent to it, for at most `limit`. A
    /// script gives true; an event, whether it was not cancelled.
    fn run_lent(&mut self, work: Work<'_>, limit: Duration) -> Result<bool, ScriptError> {
        *lock(&self.deadline) = Instant::now() + limit;
        let deadline = Arc::clone(&self.deadline);
        let messages = Arc::clone(&self.messages);
        let result = self.context.with(|ctx| {
            // Custom elements the parser made since scripts last ran get
            // their classes first (see custom.js).
            let caught_up = internal::<Value>(&ctx, "catchUp", ());
            let outcome = match work {
                _ if caught_up.is_err() => caught_up.map(|_| true),
                Work::Script { source, name, kind } => {
                    running::evaluate(&ctx, source, name, kind).map(|()| true)
                }
                Work::Resized => internal::<Value>(&ctx, "resized", ()).map(|_| true),
                Work::Interactive => internal::<Value>(&ctx, "interactive", ()).map(|_| true),
                Work::Parsed => internal::<Value>(&ctx, "parsed", ()).map(|_| true),
                Work::Loaded => internal::<Value>(&ctx, "loaded", ()).map(|_| true),
                Work::Fire(id, kind) => internal::<Value>(&ctx, "fire", (id, kind)).map(|_| true),
                Work::Click(id) => internal::<bool>(&ctx, "click", (id,)),
                Work::Timers => internal::<Value>(&ctx, "runDue", ()).map(|_| true),
                Work::Changed(id) => internal::<Value>(&ctx, "changed", (id,)).map(|_| true),
                Work::Submit(id) => internal::<Value>(&ctx, "requestSubmit", (id,)).map(|_| true),
                Work::Moved { old, new, state } => {
                    // Numbers of states stay well within a JavaScript
                    // number's whole numbers.
                    #[allow(clippy::cast_precision_loss)]
                    let state = state.map(|state| state as f64);
                    internal::<Value>(&ctx, "moved", (old, new, state)).map(|_| true)
                }
                Work::Fetched { id, answer } => {
                    let answer = match answer {
                        Ok(response) => fetch::answer_object(&ctx, response).map(Value::from),
                        Err(_) => Ok(Value::new_null(ctx.clone())),
                    };
                    answer.and_then(|answer| {
                        internal::<Value>(&ctx, "fetched", (id, answer)).map(|_| true)
                    })
                }
            };
            // Where an error was thrown, for the console.
            let mut stack = None;
            let result = match outcome.catch(&ctx) {
                Ok(go_on) => Ok(go_on),
                // The interrupt handler stopped it.
                Err(_) if Instant::now() > *lock(&deadline) => Err(ScriptError::TooSlow(limit)),
                Err(error) => {
                    stack = match &error {
                        CaughtError::Exception(exception) => stack_of(exception.as_value()),
                        CaughtError::Value(value) => stack_of(value),
                        CaughtError::Error(_) => None,
                    };
                    Err(describe(error))
                }
            };
            if let (Err(ScriptError::TooSlow(_)), Work::Timers) = (&result, &work) {
                // Clear the timer that was too slow, with time to do so.
                *lock(&deadline) = Instant::now() + EVENT_TIME_LIMIT;
                let _ = internal::<Value>(&ctx, "stopRunning", ());
            }
            // Reported at once, before what the script left waiting runs.
            if let Err(error) = &result {
                push(
                    &messages,
                    Message {
                        level: Level::Error,
                        text: with_stack(error.to_string(), stack),
                    },
                );
            }
            // Then what it left waiting, such as promise callbacks. One
            // that throws is logged, and the rest still run.
            while let Err(failed) = ctx.drain_jobs() {
                if Instant::now() > *lock(&deadline) {
                    break;
                }
                let text = match failed.into_value(&ctx) {
                    Ok(value) => console_text(value),
                    Err(error) => error.to_string(),
                };
                push(
                    &messages,
                    Message {
                        level: Level::Error,
                        text,
                    },
                );
            }
            result
        });
        for (_, text) in std::mem::take(&mut *lock(&self.rejections)) {
            push(
                &self.messages,
                Message {
                    level: Level::Error,
                    text,
                },
            );
        }
        result
    }

    /// The console's messages since the last time, oldest first.
    pub fn take_messages(&mut self) -> Vec<Message> {
        std::mem::take(&mut *lock(&self.messages))
    }
}

impl std::fmt::Debug for Scripts {
    /// Only says what it is: what is inside is the engine's.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Scripts").finish_non_exhaustive()
    }
}

/// Calls the function `name` of what the DOM script gave the browser (see
/// dom.js) with `args`.
fn internal<'js, R: rquickjs::FromJs<'js>>(
    ctx: &Ctx<'js>,
    name: &str,
    args: impl rquickjs::function::IntoArgs<'js>,
) -> rquickjs::Result<R> {
    let internals = match ctx.userdata::<Object>() {
        Some(internals) => internals.clone(),
        None => return Err(rquickjs::Error::Unknown),
    };
    let function: Function = internals.get(name)?;
    function.call(args)
}

/// A caught error as one line, such as `TypeError: x is not a function`.
fn describe(error: CaughtError<'_>) -> ScriptError {
    match error {
        CaughtError::Exception(exception) => describe_value(exception.into_value()),
        CaughtError::Value(value) => describe_value(value),
        CaughtError::Error(error) => ScriptError::Uncaught(error.to_string()),
    }
}

/// A thrown value as the console shows it: [`describe_value`]'s line, then
/// the stack of where it was thrown, if it is an error that has one.
fn console_text(value: rquickjs::Value<'_>) -> String {
    let stack = stack_of(&value);
    with_stack(describe_value(value).to_string(), stack)
}

/// `line`, then `stack` on the lines below it, if there is one.
fn with_stack(line: String, stack: Option<String>) -> String {
    match stack {
        Some(stack) => format!("{line}\n{stack}"),
        None => line,
    }
}

/// The stack of an error `value`, as the engine writes it: one line for
/// each call, such as `    at f (https://example.com/a.js:1:20)`.
fn stack_of(value: &rquickjs::Value<'_>) -> Option<String> {
    let stack: String = value.as_object()?.get("stack").ok()?;
    let stack = stack.trim_end();
    (!stack.is_empty()).then(|| stack.to_string())
}

/// A thrown value as one line: an error's name and message, or the value.
fn describe_value(value: rquickjs::Value<'_>) -> ScriptError {
    let text = match value.as_exception() {
        Some(exception) => {
            let message = exception.message().unwrap_or_default();
            let name: Option<String> = exception.get("name").ok();
            match name {
                Some(name) if !name.is_empty() => format!("{name}: {message}"),
                _ => message,
            }
        }
        None => format!(
            "uncaught {}",
            value
                .as_string()
                .and_then(|text| text.to_string().ok())
                .unwrap_or_else(|| value.type_name().to_string())
        ),
    };
    ScriptError::Uncaught(text)
}

/// Adds a message to the console, without control characters other than
/// line breaks and tabs, dropping the oldest message if it is full.
fn push(messages: &Mutex<Vec<Message>>, mut message: Message) {
    // Control characters other than line breaks and tabs are taken out: a
    // terminal showing the message would act on them (an escape sequence
    // can change its title or colours).
    message
        .text
        .retain(|c| !c.is_control() || c == '\n' || c == '\t');
    let mut messages = lock(messages);
    if messages.len() >= MAX_MESSAGES {
        messages.remove(0);
    }
    messages.push(message);
}

/// Locks a mutex. One whose holder panicked is used as it is: what it holds
/// is a time or a list, never left half-changed.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(source: &str) -> (Result<(), ScriptError>, Vec<Message>) {
        let mut scripts = Scripts::new().expect("engine");
        let result = scripts.run(source, "test.js", &mut Document::default());
        (result, scripts.take_messages())
    }

    fn log(text: &str) -> Message {
        Message {
            level: Level::Log,
            text: text.to_string(),
        }
    }

    #[test]
    fn console_messages_are_kept() {
        let (result, messages) = run(
            "console.log('hello', 1 + 1, {a: [1]}); console.warn('careful'); \
             console.error(new TypeError('bad'))",
        );
        assert_eq!(result, Ok(()));
        assert_eq!(
            messages,
            [
                log("hello 2 {\"a\":[1]}"),
                Message {
                    level: Level::Warn,
                    text: "careful".to_string()
                },
                // An error with where it was made, as browsers show it.
                Message {
                    level: Level::Error,
                    text: "TypeError: bad\n    at <eval> (test.js:1:83)".to_string()
                },
            ]
        );
    }

    #[test]
    fn scripts_share_their_globals() {
        let mut scripts = Scripts::new().expect("engine");
        let mut document = Document::default();
        for (source, name) in [
            ("var count = 1; function more() { count++ }", "a.js"),
            ("more(); console.log(count, window.count)", "b.js"),
            // The plumbing is out of sight.
            (
                "console.log(typeof __termantula_console, typeof __termantula_dom)",
                "c.js",
            ),
        ] {
            scripts.run(source, name, &mut document).expect(name);
        }
        assert_eq!(
            scripts.take_messages(),
            [log("2 2"), log("undefined undefined")]
        );
    }

    #[test]
    fn uncaught_errors_are_returned_and_logged() {
        let (result, messages) = run("console.log('before'); missing(); console.log('after')");
        let expected = "ReferenceError: missing is not defined";
        assert_eq!(result, Err(ScriptError::Uncaught(expected.to_string())));
        assert_eq!(messages[0], log("before"));
        // On the console, with where it was thrown below.
        assert_eq!(
            messages[1].text,
            format!("{expected}\n    at <eval> (test.js:1:24)")
        );
        assert_eq!(messages[1].first_line(), expected);
        assert_eq!(messages.len(), 2);

        let (result, _) = run("throw 'just a string'");
        assert_eq!(
            result,
            Err(ScriptError::Uncaught("uncaught just a string".to_string()))
        );
        let (result, _) = run("this is not JavaScript");
        assert!(
            matches!(result, Err(ScriptError::Uncaught(message)) if message.starts_with("SyntaxError"))
        );
    }

    #[test]
    fn scripts_are_not_strict() {
        // Assigning to an undeclared name makes a global, outside strict
        // mode.
        let (result, messages) = run("undeclared = 5; console.log(undeclared)");
        assert_eq!(result, Ok(()));
        assert_eq!(messages, [log("5")]);
    }

    #[test]
    fn promise_callbacks_run() {
        let (_, messages) = run("Promise.resolve(3).then((n) => console.log('then', n)); \
             Promise.resolve().then(() => { throw new Error('in a callback') }); \
             Promise.resolve().then(() => console.log('still runs'))");
        // The rejection is reported once the callbacks have all run.
        assert_eq!(messages[0], log("then 3"));
        assert_eq!(messages[1], log("still runs"));
        assert_eq!(
            messages[2].first_line(),
            "uncaught (in promise) Error: in a callback"
        );
        assert_eq!(messages[2].level, Level::Error);
    }

    #[test]
    fn an_uncaught_error_is_logged_before_promise_callbacks() {
        let (_, messages) = run("Promise.resolve().then(() => console.log('later')); missing()");
        let texts: Vec<&str> = messages
            .iter()
            .map(|message| message.first_line())
            .collect();
        assert_eq!(texts, ["ReferenceError: missing is not defined", "later"]);
    }

    #[test]
    fn rejections_nothing_handles_are_logged() {
        let (_, messages) =
            run("Promise.reject('no'); Promise.reject(new RangeError('handled')).catch(() => {})");
        assert_eq!(
            messages,
            [Message {
                level: Level::Error,
                text: "uncaught (in promise) no".to_string()
            }]
        );
    }

    #[test]
    fn scripts_can_move_between_threads() {
        // A page is loaded on one thread and shown on another.
        fn is_send<T: Send>(_: &T) {}
        let scripts = Scripts::new().expect("engine");
        is_send(&scripts);
    }

    #[test]
    fn endless_loops_are_stopped() {
        let start = Instant::now();
        let mut scripts = Scripts::new().expect("engine");
        assert_eq!(
            scripts.run("while (true) {}", "loop.js", &mut Document::default()),
            Err(ScriptError::TooSlow(TIME_LIMIT))
        );
        assert!(start.elapsed() < TIME_LIMIT * 3);
        // The next script gets its own time.
        scripts
            .run("console.log('next')", "next.js", &mut Document::default())
            .expect("runs");
        assert_eq!(scripts.take_messages().last(), Some(&log("next")));
    }

    #[test]
    fn deep_recursion_is_an_error_not_a_crash() {
        let (result, _) = run("function down(n) { return down(n + 1) + 1 } down(0)");
        assert!(
            matches!(&result, Err(ScriptError::Uncaught(message)) if message.contains("RangeError") || message.contains("stack")),
            "{result:?}"
        );
    }

    #[test]
    fn memory_is_limited() {
        let (result, _) = run("let a = []; while (true) a.push(new Array(100000).fill(1))");
        assert!(result.is_err());
    }

    #[test]
    fn the_console_keeps_the_newest_messages() {
        let (_, messages) = run("for (let i = 0; i < 1500; i++) console.log(i)");
        assert_eq!(messages.len(), MAX_MESSAGES);
        assert_eq!(messages[0], log("500"));
    }
}
