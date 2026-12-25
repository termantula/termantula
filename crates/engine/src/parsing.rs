//! Parsing a page and running its scripts as the parser reaches them, as
//! browsers do. A script in the page itself runs at once. One from
//! elsewhere (`<script src>`) is fetched, and the parser waits for it,
//! unless it is `defer`, then it runs once the page is parsed, in order
//! with the others, or `async`, then it runs as soon as it arrives.
//! Modules (`type="module"`) are deferred unless they are `async`, whether
//! they are in the page or from elsewhere.
//! See <https://html.spec.whatwg.org/multipage/scripting.html#prepare-the-script-element>

use std::thread::{self, Scope, ScopedJoinHandle};

use dom::{Document, NodeId};
use script::ScriptKind;
use url::Url;

/// A fetched script's text, or why it couldn't be fetched.
type Fetched = Result<String, String>;

/// A script fetched from `url`, as the answer to a script's request for
/// it. Only its text is used.
fn script_answer(url: Url, text: String) -> net::Response {
    net::Response {
        kind: net::ResponseType::Basic,
        url,
        redirected: false,
        status: 200,
        status_text: "OK".to_string(),
        headers: Vec::new(),
        body: text.into_bytes(),
    }
}

/// What the browser keeps for pages, which their scripts use.
pub(crate) struct Kept {
    /// The cookies, for `document.cookie`.
    pub(crate) cookies: net::Cookies,
    /// The browser's `localStorage`.
    pub(crate) local: net::Storage,
    /// The `sessionStorage` of the tab the page is in.
    pub(crate) session: net::Storage,
    /// What fetches the modules its modules import.
    pub(crate) client: net::Client,
}

/// What fetches the code of the modules a page's modules import, with
/// `client`, at once: from the web, or from files if the page is a file.
fn module_sender(client: net::Client) -> script::ModuleSender {
    std::sync::Arc::new(move |request: &net::Request| {
        if !crate::fetching::may_load(&request.page, &request.url) {
            return Err(format!("a page at {} can't load it", request.page));
        }
        client
            .send(request)
            .map_err(|error| crate::fetching::describe(&error))
    })
}

/// Parses `html`, the page at `page`, running each of its scripts as the
/// parser reaches its end: a script sees the page as far as it has been
/// parsed, and the parser goes on from what it leaves. Scripts from
/// elsewhere are fetched with `fetch`. Once the page is parsed and its
/// deferred scripts have run, it hears `DOMContentLoaded`; then its
/// `async` scripts that haven't arrived yet run.
///
/// The engine is returned, to tell the page when it has loaded, unless it
/// couldn't be started. Scripts that couldn't be fetched, and an engine
/// that couldn't be started, are in `warnings`. `viewport` is for
/// `matchMedia` and `innerWidth`, and `kept` is what the browser keeps for
/// pages (see [`Kept`]).
pub(crate) fn parse_running_scripts<F>(
    html: &str,
    page: &Url,
    viewport: style::Viewport,
    kept: Option<Kept>,
    fetch: &F,
    warnings: &mut Vec<String>,
) -> (Document, Option<script::Scripts>)
where
    F: Fn(&Url) -> Fetched + Sync,
{
    let mut parser = dom::Parser::new(html, true);
    let mut engine = match script::Scripts::new() {
        Ok(engine) => engine,
        Err(error) => {
            warnings.push(error.to_string());
            return (parser.finish(), None);
        }
    };
    engine.set_viewport(viewport);
    if let Some(kept) = kept {
        engine.set_cookies(kept.cookies);
        engine.set_storage(kept.local, kept.session);
        engine.set_module_sender(module_sender(kept.client));
    }
    let mut runner = Runner {
        engine: &mut engine,
        page,
        warnings,
    };

    // `defer` and `async` scripts are fetched on threads of their own while
    // the parser goes on. A scope lets those threads borrow `fetch`: they
    // all end before `thread::scope` returns.
    let document = thread::scope(|scope| {
        let mut deferred = Vec::new();
        let mut waiting = Vec::new();
        while let Some(element) = parser.next_script() {
            let from_file = |kind| Waiter::Element {
                element,
                kind,
                external: true,
            };
            match plan(parser.document(), element, page) {
                None => {}
                // These run while the parser waits, so it is lent to them,
                // for `document.write`, and given back.
                Some(Plan::Inline(source)) => {
                    parser = runner.run_in_parser(parser, element, &source, page.as_str());
                }
                Some(Plan::Blocking(url)) => {
                    let fetched = fetch(&url);
                    // Those that arrived while the parser waited run first.
                    runner.run_arrived(&mut waiting, parser.document());
                    parser = runner.finish_in_parser(parser, element, &url, fetched);
                }
                Some(Plan::Deferred(url, kind)) => {
                    deferred.push(Pending::start(scope, from_file(kind), url, fetch));
                }
                Some(Plan::Async(url, kind)) => {
                    waiting.push(Pending::start(scope, from_file(kind), url, fetch));
                }
                Some(Plan::InlineModule { source, run_async }) => {
                    let pending = Pending {
                        waiter: Waiter::Element {
                            element,
                            kind: ScriptKind::Module,
                            external: false,
                        },
                        url: page.clone(),
                        fetching: Fetching::Done(Ok(source)),
                    };
                    if run_async {
                        waiting.push(pending);
                    } else {
                        deferred.push(pending);
                    }
                }
                Some(Plan::Failed(reason)) => runner.fail(element, &reason, parser.document()),
            }
            // Scripts that scripts added, and those that have arrived.
            runner.start_loads(scope, fetch, &mut waiting);
            runner.run_arrived(&mut waiting, parser.document());
            runner.start_loads(scope, fetch, &mut waiting);
        }

        // The end of parsing: deferred scripts, in order, then
        // `DOMContentLoaded`, then the `async` scripts still to come.
        // See https://html.spec.whatwg.org/multipage/parsing.html#the-end
        let mut document = parser.finish();
        let _ = runner.engine.interactive(&mut document);
        for pending in deferred {
            // Wait for it, then run first those that arrived meanwhile.
            let fetched = pending.fetching.wait();
            runner.run_arrived(&mut waiting, &mut document);
            let arrived = Pending {
                fetching: Fetching::Done(fetched),
                ..pending
            };
            runner.complete(arrived, &mut document);
            runner.start_loads(scope, fetch, &mut waiting);
        }
        runner.set_url(&document);
        let _ = runner.engine.parsed(&mut document);
        // The rest, and those they add, before `load`; in the order they
        // were found, as they are fetched at the same time, browsers may
        // run them in that order too.
        runner.start_loads(scope, fetch, &mut waiting);
        while !waiting.is_empty() {
            runner.complete(waiting.remove(0), &mut document);
            runner.start_loads(scope, fetch, &mut waiting);
        }
        document
    });
    // The page is styled once it has been parsed, so with what the scripts
    // changed already.
    engine.take_changed();
    (document, Some(engine))
}

/// What a `<script>` the parser has just finished asks for.
enum Plan {
    /// Run this, its text, now.
    Inline(String),
    /// Fetch the script at this URL and run it, while the parser waits.
    Blocking(Url),
    /// Fetch it while the parser goes on, and run it, as a script of this
    /// kind, once the page is parsed (`defer`, or a module).
    Deferred(Url, ScriptKind),
    /// Fetch it while the parser goes on, and run it, as a script of this
    /// kind, when it arrives (`async`).
    Async(Url, ScriptKind),
    /// Run this, its text, as a module: once the page is parsed, or if
    /// `run_async`, as soon as the parser has a moment.
    InlineModule { source: String, run_async: bool },
    /// It can't be fetched, for this reason: its `error` event fires.
    Failed(String),
}

/// What `element`, a `<script>` the parser has just finished, asks for, if
/// anything: scripts and modules still in the document run. Data blocks
/// (such as `type="application/ld+json"`) don't, and nor do classic
/// scripts marked `nomodule`, which are for browsers without modules.
/// See <https://html.spec.whatwg.org/multipage/scripting.html#prepare-the-script-element>
fn plan(document: &Document, element: NodeId, page: &Url) -> Option<Plan> {
    let script = document.node(element).as_element()?;
    let kind = script_kind(script.attribute("type"))?;
    if !script.is_html()
        || !document.is_inclusive_ancestor(document.root(), element)
        || (kind == ScriptKind::Classic && script.attribute("nomodule").is_some())
    {
        return None;
    }
    let run_async = script.attribute("async").is_some();
    let Some(src) = script.attribute("src") else {
        let source: String = document
            .node(element)
            .children()
            .iter()
            .filter_map(|&child| document.node(child).as_text())
            .collect();
        return Some(match kind {
            ScriptKind::Classic => Plan::Inline(source),
            ScriptKind::Module => Plan::InlineModule { source, run_async },
        });
    };
    // Resolved against the page's `<base href>`, as parsed so far.
    let base = paint::document_base_url(document, page);
    let url = match base.join(src.trim()) {
        _ if src.trim().is_empty() => return Some(Plan::Failed("no address".to_string())),
        Err(_) => return Some(Plan::Failed(format!("{src} is not a valid URL"))),
        Ok(url) => url,
    };
    if !crate::may_load(page, &url) {
        let reason = format!("{} scripts are not allowed on this page", url.scheme());
        return Some(Plan::Failed(reason));
    }
    // `async` wins over `defer`; a module is deferred anyway.
    Some(if run_async {
        Plan::Async(url, kind)
    } else if script.attribute("defer").is_some() || kind == ScriptKind::Module {
        Plan::Deferred(url, kind)
    } else {
        Plan::Blocking(url)
    })
}

/// The kind of script a `<script>` with this `type` attribute holds, if it
/// is one: a module (`module`), or a classic script (no type, an empty
/// one, or a JavaScript MIME type). Anything else is a data block.
/// See <https://html.spec.whatwg.org/multipage/scripting.html#prepare-the-script-element>
fn script_kind(kind: Option<&str>) -> Option<ScriptKind> {
    let Some(kind) = kind.map(str::trim) else {
        return Some(ScriptKind::Classic);
    };
    if kind.eq_ignore_ascii_case("module") {
        return Some(ScriptKind::Module);
    }
    is_javascript(kind).then_some(ScriptKind::Classic)
}

/// Whether `kind`, a `type` attribute, says a classic script: empty, or a
/// JavaScript MIME type.
/// See <https://mimesniff.spec.whatwg.org/#javascript-mime-type>
fn is_javascript(kind: &str) -> bool {
    const JAVASCRIPT: [&str; 16] = [
        "application/ecmascript",
        "application/javascript",
        "application/x-ecmascript",
        "application/x-javascript",
        "text/ecmascript",
        "text/javascript",
        "text/javascript1.0",
        "text/javascript1.1",
        "text/javascript1.2",
        "text/javascript1.3",
        "text/javascript1.4",
        "text/javascript1.5",
        "text/jscript",
        "text/livescript",
        "text/x-ecmascript",
        "text/x-javascript",
    ];
    kind.is_empty()
        || JAVASCRIPT
            .iter()
            .any(|known| known.eq_ignore_ascii_case(kind))
}

/// A script being fetched while the page loads.
struct Pending<'scope> {
    /// What it is for.
    waiter: Waiter,
    /// Where it comes from.
    url: Url,
    /// Its fetch.
    fetching: Fetching<'scope>,
}

impl<'scope> Pending<'scope> {
    /// Starts fetching `url` with `fetch`, for `waiter`, on a thread in
    /// `scope`.
    fn start<'env, F>(
        scope: &'scope Scope<'scope, 'env>,
        waiter: Waiter,
        url: Url,
        fetch: &'env F,
    ) -> Pending<'scope>
    where
        F: Fn(&Url) -> Fetched + Sync,
    {
        let address = url.clone();
        let started = thread::Builder::new()
            .name("termantula-script".to_string())
            .spawn_scoped(scope, move || fetch(&address));
        let fetching = match started {
            Ok(handle) => Fetching::Running(handle),
            // Without a thread, fetch it now.
            Err(_) => Fetching::Done(fetch(&url)),
        };
        Pending {
            waiter,
            url,
            fetching,
        }
    }
}

/// What a script being fetched is for.
#[derive(Clone, Copy)]
enum Waiter {
    /// A `<script>` the parser found that it doesn't wait for (`defer`,
    /// `async`, or a module), holding a script of `kind`: from a file of
    /// its own (`src`) if `external`, otherwise its own text.
    Element {
        element: NodeId,
        kind: ScriptKind,
        external: bool,
    },
    /// A request a script made, for a `<script src>` it added (see
    /// [`script::Scripts::take_script_loads`]), by number.
    Request(u64),
}

/// A script's fetch: on its thread, or done.
enum Fetching<'scope> {
    /// Still on its thread, which may have finished.
    Running(ScopedJoinHandle<'scope, Fetched>),
    /// Done.
    Done(Fetched),
}

impl Fetching<'_> {
    /// Whether it has arrived (or failed), so [`Fetching::wait`] won't
    /// wait.
    fn arrived(&self) -> bool {
        match self {
            Fetching::Running(handle) => handle.is_finished(),
            Fetching::Done(_) => true,
        }
    }

    /// Waits for it, and returns it.
    fn wait(self) -> Fetched {
        match self {
            Fetching::Running(handle) => handle
                .join()
                .unwrap_or_else(|_| Err("the fetch failed".to_string())),
            Fetching::Done(fetched) => fetched,
        }
    }
}

/// Runs a page's scripts as they come.
struct Runner<'a> {
    /// The page's engine.
    engine: &'a mut script::Scripts,
    /// The page's address.
    page: &'a Url,
    /// Where scripts that couldn't be fetched are noted.
    warnings: &'a mut Vec<String>,
}

impl Runner<'_> {
    /// Tells the engine the page's address and base URL, which can change
    /// as the page is parsed (`<base href>`).
    fn set_url(&mut self, document: &Document) {
        let base = paint::document_base_url(document, self.page);
        self.engine.set_url(self.page, &base);
    }

    /// Runs `source`, the script in `element`, from `name` (for errors),
    /// while `parser` waits for it: what it writes is parsed there.
    /// Returns the parser, to go on.
    fn run_in_parser(
        &mut self,
        mut parser: dom::Parser,
        element: NodeId,
        source: &str,
        name: &str,
    ) -> dom::Parser {
        self.set_url(parser.document());
        self.engine.run_in_parser(element, source, name, parser)
    }

    /// Runs the script in `element` fetched from `url` while `parser` waits
    /// for it, then fires `load` at it; or, if it couldn't be fetched,
    /// fires `error`. Returns the parser, to go on.
    fn finish_in_parser(
        &mut self,
        parser: dom::Parser,
        element: NodeId,
        url: &Url,
        fetched: Fetched,
    ) -> dom::Parser {
        let mut parser = match fetched {
            Ok(source) => self.run_in_parser(parser, element, &source, url.as_str()),
            Err(error) => {
                let mut parser = parser;
                self.fail(element, &format!("{url}: {error}"), parser.document());
                return parser;
            }
        };
        self.engine.fire(element, "load", parser.document());
        parser
    }

    /// Runs the script of `kind` in `element`, from `url`, which the
    /// parser isn't waiting for (`async`, `defer` or a module). If it came
    /// from a file of its own (`external`), then fires `load` at it; or, if
    /// it couldn't be fetched, fires `error`.
    fn finish(
        &mut self,
        (element, kind, external): (NodeId, ScriptKind, bool),
        url: &Url,
        fetched: Fetched,
        document: &mut Document,
    ) {
        match fetched {
            Ok(source) => {
                self.set_url(document);
                // An error is on the console already.
                let _ = self
                    .engine
                    .run_external(element, &source, url.as_str(), kind, document);
                if external {
                    self.engine.fire(element, "load", document);
                }
            }
            Err(error) => self.fail(element, &format!("{url}: {error}"), document),
        }
    }

    /// Notes that the script in `element` couldn't be fetched, and why,
    /// and fires `error` at it.
    fn fail(&mut self, element: NodeId, reason: &str, document: &mut Document) {
        self.warnings.push(format!("skipped script {reason}"));
        self.engine.fire(element, "error", document);
    }

    /// Waits for `pending`, then runs it, or tells the scripts that asked
    /// for it.
    fn complete(&mut self, pending: Pending<'_>, document: &mut Document) {
        let fetched = pending.fetching.wait();
        match pending.waiter {
            Waiter::Element {
                element,
                kind,
                external,
            } => self.finish((element, kind, external), &pending.url, fetched, document),
            Waiter::Request(id) => {
                let answer = match fetched {
                    Ok(text) => Ok(script_answer(pending.url, text)),
                    Err(error) => Err(format!("could not load script {}: {error}", pending.url)),
                };
                self.set_url(document);
                self.engine.fetched(id, &answer, document);
            }
        }
    }

    /// Runs the scripts among `waiting` that have arrived, and leaves the
    /// rest.
    fn run_arrived(&mut self, waiting: &mut Vec<Pending<'_>>, document: &mut Document) {
        for pending in waiting.extract_if(.., |pending| pending.fetching.arrived()) {
            self.complete(pending, document);
        }
    }

    /// Starts fetching, on threads in `scope`, the scripts the page's
    /// scripts have added since the last time, adding them to `waiting`.
    fn start_loads<'scope, 'env, F>(
        &mut self,
        scope: &'scope Scope<'scope, 'env>,
        fetch: &'env F,
        waiting: &mut Vec<Pending<'scope>>,
    ) where
        F: Fn(&Url) -> Fetched + Sync,
    {
        for load in self.engine.take_script_loads() {
            let url = load.request.url;
            let waiter = Waiter::Request(load.id);
            if crate::may_load(self.page, &url) {
                waiting.push(Pending::start(scope, waiter, url, fetch));
            } else {
                let reason = format!("{} scripts are not allowed on this page", url.scheme());
                waiting.push(Pending {
                    waiter,
                    url,
                    fetching: Fetching::Done(Err(reason)),
                });
            }
        }
    }
}
