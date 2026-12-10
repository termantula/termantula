//! Requests from scripts (`fetch`, `XMLHttpRequest`): the native functions
//! fetch.js builds them on, which leave each request for the browser to
//! send (see [`crate::Scripts::take_fetches`]), and the answer as scripts
//! see it once it has come (see [`crate::Scripts::fetched`]).

use std::sync::Arc;
use std::sync::atomic::Ordering;

use net::{Credentials, Destination, Mode, Redirect, Request, Response, ResponseType};
use rquickjs::{ArrayBuffer, Ctx, Function, Object};

use crate::dom::Shared;
use crate::lock;

/// The JavaScript for `fetch`, `XMLHttpRequest` and their kin.
pub(crate) const FETCH_JS: &str = include_str!("fetch.js");

/// A request a page's script made, for the browser to send, with the
/// number its answer is to be handed back with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchRequest {
    /// The request's number, for [`crate::Scripts::fetched`].
    pub id: u64,
    /// The request.
    pub request: Request,
}

/// Adds the functions for requests to `functions`.
pub(crate) fn install<'js>(
    ctx: &Ctx<'js>,
    functions: &Object<'js>,
    shared: &Arc<Shared>,
) -> rquickjs::Result<()> {
    // `url` resolved against the page's base URL, as links are; `None` if
    // it isn't a valid URL.
    let s = Arc::clone(shared);
    functions.set(
        "resolveUrl",
        Function::new(ctx.clone(), move |url: String| -> Option<String> {
            let urls = lock(&s.urls);
            let resolved = match &*urls {
                Some(urls) => urls.base.join(&url),
                None => url::Url::parse(&url),
            };
            resolved.ok().map(String::from)
        })?,
    )?;

    // Leaves a request for the browser and returns its number, or `None`
    // if its URL isn't valid. Without a page address (see
    // `Scripts::set_url`), it is made from `about:blank`, whose origin is
    // no other's.
    let s = Arc::clone(shared);
    functions.set(
        "fetch",
        Function::new(
            ctx.clone(),
            move |method: String,
                  url: String,
                  names: Vec<String>,
                  values: Vec<String>,
                  body: Option<Vec<u8>>,
                  modes: Vec<String>|
                  -> Option<u64> {
                let url = url::Url::parse(&url).ok()?;
                let page = match &*lock(&s.urls) {
                    Some(urls) => urls.page.clone(),
                    None => url::Url::parse("about:blank").ok()?,
                };
                // The request's mode, credentials mode and redirect mode.
                let mode = |index: usize| modes.get(index).map_or("", String::as_str);
                let id = s.next_fetch.fetch_add(1, Ordering::Relaxed);
                let request = Request {
                    method,
                    url,
                    headers: names.into_iter().zip(values).collect(),
                    body,
                    page,
                    mode: match mode(0) {
                        "same-origin" => Mode::SameOrigin,
                        "no-cors" => Mode::NoCors,
                        _ => Mode::Cors,
                    },
                    credentials: match mode(1) {
                        "omit" => Credentials::Omit,
                        "include" => Credentials::Include,
                        _ => Credentials::SameOrigin,
                    },
                    redirect: match mode(2) {
                        "error" => Redirect::Error,
                        "manual" => Redirect::Manual,
                        _ => Redirect::Follow,
                    },
                    destination: Destination::Empty,
                };
                lock(&s.fetches).push(FetchRequest { id, request });
                Some(id)
            },
        )?,
    )?;

    functions.set(
        "encodeUtf8",
        Function::new(
            ctx.clone(),
            |ctx: Ctx<'js>, text: String| -> rquickjs::Result<ArrayBuffer<'js>> {
                ArrayBuffer::new(ctx, text.into_bytes())
            },
        )?,
    )?;

    functions.set(
        "decodeUtf8",
        Function::new(ctx.clone(), |bytes: Vec<u8>| -> String {
            String::from_utf8_lossy(&bytes).into_owned()
        })?,
    )?;

    // As `decodeUtf8`, but `null` if the bytes aren't valid UTF-8.
    functions.set(
        "decodeUtf8Strict",
        Function::new(ctx.clone(), |bytes: Vec<u8>| -> Option<String> {
            String::from_utf8(bytes).ok()
        })?,
    )?;

    Ok(())
}

/// The answer as scripts see it: an object with what fetch.js's Response
/// is made from.
pub(crate) fn answer_object<'js>(
    ctx: &Ctx<'js>,
    response: &Response,
) -> rquickjs::Result<Object<'js>> {
    let object = Object::new(ctx.clone())?;
    let kind = match response.kind {
        ResponseType::Basic => "basic",
        ResponseType::Cors => "cors",
        ResponseType::Opaque => "opaque",
        ResponseType::OpaqueRedirect => "opaqueredirect",
    };
    object.set("type", kind)?;
    // Scripts don't see where an opaque answer came from.
    let url = match response.kind {
        ResponseType::Basic | ResponseType::Cors => response.url.as_str(),
        ResponseType::Opaque | ResponseType::OpaqueRedirect => "",
    };
    object.set("url", url)?;
    object.set("redirected", response.redirected)?;
    object.set("status", response.status)?;
    object.set("statusText", response.status_text.as_str())?;
    let headers: Vec<Vec<String>> = response
        .headers
        .iter()
        .map(|(name, value)| vec![name.clone(), value.clone()])
        .collect();
    object.set("headers", headers)?;
    object.set("text", String::from_utf8_lossy(&response.body).into_owned())?;
    object.set("bytes", ArrayBuffer::new_copy(ctx.clone(), &response.body)?)?;
    object.set("size", response.body.len())?;
    Ok(object)
}
