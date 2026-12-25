//! Scripts that scripts add: the native functions elements.js runs them
//! with when a `<script>` is put into the document, or loads them with
//! when it has a `src`.
//! See <https://html.spec.whatwg.org/multipage/scripting.html#prepare-the-script-element>

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use net::{Credentials, Destination, Mode, Redirect, Request};
use rquickjs::promise::PromiseState;
use rquickjs::{Ctx, Function, Module, Object, prelude::Opt};

use crate::dom::{Shared, node};
use crate::{FetchRequest, ScriptKind, lock};

thread_local! {
    /// The parser waiting for the script running on this thread, while one
    /// is (see [`crate::Scripts::run_in_parser`]), for `document.write`.
    ///
    /// A thread-local variable is one each thread has its own of. The
    /// parser can't be kept with the rest of what scripts share: that is
    /// sent between threads with the page, and html5ever's parser can't
    /// be. A script runs on the thread that asked for it, so this lends
    /// the parser to it there.
    pub(crate) static PARSER: RefCell<Option<dom::Parser>> = const { RefCell::new(None) };
}

/// What `document.write` did with its text.
const WRITTEN: u8 = 0;
/// It was ignored: an external script (`<script src>`) that the parser
/// isn't waiting for wrote it, so there was nowhere for it to go.
const IGNORED: u8 = 1;
/// There was nowhere for it to go: the page has been parsed.
const NO_PARSER: u8 = 2;

/// Runs `source`, from `name` (for errors), as a script of `kind`.
///
/// A classic script isn't strict unless it asks to be, and its top-level
/// declarations are global. A module is strict, and its declarations are
/// its own; the modules it imports are fetched as it is declared (see
/// modules.rs). An error either kind doesn't catch is thrown, for the
/// caller to report.
/// See <https://html.spec.whatwg.org/multipage/webappapis.html#run-a-module-script>
pub(crate) fn evaluate(
    ctx: &Ctx<'_>,
    source: &str,
    name: &str,
    kind: ScriptKind,
) -> rquickjs::Result<()> {
    match kind {
        ScriptKind::Classic => {
            let mut options = rquickjs::context::EvalOptions::default();
            options.strict = false;
            options.filename = Some(name.to_string());
            ctx.eval_with_options::<(), _>(source, options)
        }
        ScriptKind::Module => {
            let module = Module::declare(ctx.clone(), name, source)?;
            crate::modules::set_meta_url(&module, name)?;
            let (_, promise) = module.eval()?;
            // What it throws rejects the promise: thrown here instead, as
            // a classic script's error would be. (`result` marks the
            // rejection handled, so it isn't reported a second time.) It
            // is still waiting only if it uses `await` at its top level.
            match promise.state() {
                PromiseState::Rejected => promise.result::<()>().unwrap_or(Ok(())),
                PromiseState::Pending | PromiseState::Resolved => Ok(()),
            }
        }
    }
}

/// Adds the functions for running scripts to `functions`.
pub(crate) fn install<'js>(
    ctx: &Ctx<'js>,
    functions: &Object<'js>,
    shared: &Arc<Shared>,
) -> rquickjs::Result<()> {
    // Whether element `id` is a `<script>` the parser made (and runs).
    let s = Arc::clone(shared);
    functions.set(
        "isParserInserted",
        Function::new(ctx.clone(), move |id: u32| -> bool {
            let document = lock(&s.document);
            node(&document, id).is_some_and(|id| document.is_parser_inserted(id))
        })?,
    )?;

    // Whether `<script>` `id` has been taken up to run already.
    let s = Arc::clone(shared);
    functions.set(
        "isScriptStarted",
        Function::new(ctx.clone(), move |id: u32| -> bool {
            let document = lock(&s.document);
            node(&document, id).is_some_and(|id| document.is_script_started(id))
        })?,
    )?;

    // Notes that `<script>` `id` has been taken up to run.
    let s = Arc::clone(shared);
    functions.set(
        "markScriptStarted",
        Function::new(ctx.clone(), move |id: u32| {
            let mut document = lock(&s.document);
            if let Some(id) = node(&document, id) {
                document.mark_script_started(id);
            }
        })?,
    )?;

    // Makes `<script>` `id` (or none) `document.currentScript`.
    let s = Arc::clone(shared);
    functions.set(
        "setCurrentScript",
        Function::new(ctx.clone(), move |id: Option<u32>| {
            let current = id.and_then(|id| node(&lock(&s.document), id));
            *lock(&s.current_script) = current;
        })?,
    )?;

    // Runs `source` as a script of its own, as the page's scripts are, from
    // `name` (for errors): a module if `module`, otherwise a classic script,
    // whose top-level declarations are global. An error it doesn't catch is
    // thrown, for the caller to report. `external` if it came from a file of
    // its own (`src`).
    let s = Arc::clone(shared);
    functions.set(
        "runScript",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>,
                  source: String,
                  name: String,
                  external: Opt<bool>,
                  module: Opt<bool>|
                  -> rquickjs::Result<()> {
                let external = external.0.unwrap_or(false);
                let kind = if module.0.unwrap_or(false) {
                    ScriptKind::Module
                } else {
                    ScriptKind::Classic
                };
                if external {
                    s.external_scripts.fetch_add(1, Ordering::Relaxed);
                }
                let result = evaluate(&ctx, &source, &name, kind);
                if external {
                    s.external_scripts.fetch_sub(1, Ordering::Relaxed);
                }
                result
            },
        )?,
    )?;

    // `document.write`: parses `text` where the parser waits for the
    // running script, if it does. See WRITTEN and the rest above for the
    // answers.
    // See https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#document-write-steps
    let s = Arc::clone(shared);
    functions.set(
        "write",
        Function::new(ctx.clone(), move |text: String| -> u8 {
            PARSER.with(|slot| match slot.borrow_mut().as_mut() {
                Some(parser) => {
                    // The document is lent to the scripts: the parser
                    // has it back while it parses, then the scripts.
                    let mut document = lock(&s.document);
                    std::mem::swap(&mut *document, parser.document());
                    parser.write(&text);
                    std::mem::swap(&mut *document, parser.document());
                    s.touched();
                    WRITTEN
                }
                None if s.external_scripts.load(Ordering::Relaxed) > 0 => IGNORED,
                None => NO_PARSER,
            })
        })?,
    )?;

    // Asks the browser for the script at `url` (resolved already), as a
    // `<script src>` does: with the page's cookies, and from any origin.
    // Returns the request's number, for `internals.fetched`, or `None` if
    // the page has no address yet or `url` isn't valid.
    let s = Arc::clone(shared);
    functions.set(
        "loadScript",
        Function::new(ctx.clone(), move |url: String| -> Option<u64> {
            let url = url::Url::parse(&url).ok()?;
            let page = lock(&s.urls).as_ref()?.page.clone();
            let id = s.next_fetch.fetch_add(1, Ordering::Relaxed);
            let request = Request {
                method: "GET".to_string(),
                url,
                headers: Vec::new(),
                body: None,
                page,
                mode: Mode::NoCors,
                credentials: Credentials::Include,
                redirect: Redirect::Follow,
                destination: Destination::Script,
            };
            lock(&s.fetches).push(FetchRequest { id, request });
            lock(&s.script_loads).insert(id);
            Some(id)
        })?,
    )?;
    Ok(())
}
