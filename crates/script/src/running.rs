//! Scripts that scripts add: the native functions elements.js runs them
//! with when a `<script>` is put into the document, or loads them with
//! when it has a `src`.
//! See https://html.spec.whatwg.org/multipage/scripting.html#prepare-the-script-element

use std::sync::Arc;
use std::sync::atomic::Ordering;

use net::{Credentials, Destination, Mode, Redirect, Request};
use rquickjs::{Ctx, Function, Object, prelude::Opt};

use crate::dom::{Shared, node};
use crate::{FetchRequest, lock};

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
    // `name` (for errors): its top-level declarations are global. An error
    // it doesn't catch is thrown, for the caller to report.
    functions.set(
        "runScript",
        Function::new(
            ctx.clone(),
            |ctx: Ctx<'js>, source: String, name: Opt<String>| -> rquickjs::Result<()> {
                let mut options = rquickjs::context::EvalOptions::default();
                options.strict = false;
                options.filename = name.0;
                ctx.eval_with_options::<(), _>(source, options)
            },
        )?,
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
