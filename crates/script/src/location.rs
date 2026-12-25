//! Addresses as scripts see them: the native functions `URL`,
//! `URLSearchParams` and `location` are built on (see location.js), with
//! the URL standard's parsing from the `url` crate, and the requests that
//! take the page somewhere else; and the page's cookies
//! (`document.cookie`).
//! See <https://url.spec.whatwg.org/#api>

use std::sync::Arc;

use rquickjs::{Ctx, Function, Object};
use url::{Url, form_urlencoded, quirks};

use crate::dom::{PageRequest, Shared};
use crate::lock;

/// The JavaScript for `URL`, `URLSearchParams` and `location`.
pub(crate) const LOCATION_JS: &str = include_str!("location.js");

/// The parts of `url` scripts see, in the order location.js expects:
/// href, origin, protocol, username, password, host, hostname, port,
/// pathname, search, hash.
fn parts(url: &Url) -> Vec<String> {
    [
        quirks::href(url).to_string(),
        quirks::origin(url),
        quirks::protocol(url).to_string(),
        quirks::username(url).to_string(),
        quirks::password(url).to_string(),
        quirks::host(url).to_string(),
        quirks::hostname(url).to_string(),
        quirks::port(url).to_string(),
        quirks::pathname(url).to_string(),
        quirks::search(url).to_string(),
        quirks::hash(url).to_string(),
    ]
    .into()
}

/// Adds the functions for addresses to `functions`.
pub(crate) fn install<'js>(
    ctx: &Ctx<'js>,
    functions: &Object<'js>,
    shared: &Arc<Shared>,
) -> rquickjs::Result<()> {
    // The parts of `input` (see `parts`), resolved against `base` if it is
    // given; `None` if either isn't a valid URL.
    functions.set(
        "parseUrl",
        Function::new(
            ctx.clone(),
            |input: String, base: Option<String>| -> Option<Vec<String>> {
                let base = match base {
                    Some(base) => Some(Url::parse(&base).ok()?),
                    None => None,
                };
                let url = Url::options().base_url(base.as_ref()).parse(&input).ok()?;
                Some(parts(&url))
            },
        )?,
    )?;

    // The address `href` with its part `part` (such as "pathname") set to
    // `value`, as the URL standard's setters do: a value that can't be
    // used leaves it as it was.
    functions.set(
        "setUrlPart",
        Function::new(
            ctx.clone(),
            |href: String, part: String, value: String| -> Option<String> {
                let mut url = Url::parse(&href).ok()?;
                // The setters that can fail leave the URL as it was.
                let _ = match part.as_str() {
                    "href" => quirks::set_href(&mut url, &value).map_err(|_| ()),
                    "protocol" => quirks::set_protocol(&mut url, &value),
                    "username" => quirks::set_username(&mut url, &value),
                    "password" => quirks::set_password(&mut url, &value),
                    "host" => quirks::set_host(&mut url, &value),
                    "hostname" => quirks::set_hostname(&mut url, &value),
                    "port" => quirks::set_port(&mut url, &value),
                    "pathname" => {
                        quirks::set_pathname(&mut url, &value);
                        Ok(())
                    }
                    "search" => {
                        quirks::set_search(&mut url, &value);
                        Ok(())
                    }
                    "hash" => {
                        quirks::set_hash(&mut url, &value);
                        Ok(())
                    }
                    _ => Err(()),
                };
                Some(url.into())
            },
        )?,
    )?;

    // A query string (without its `?`) as names and values, decoded.
    functions.set(
        "parseQuery",
        Function::new(ctx.clone(), |query: String| -> Vec<Vec<String>> {
            form_urlencoded::parse(query.as_bytes())
                .map(|(name, value)| vec![name.into_owned(), value.into_owned()])
                .collect()
        })?,
    )?;

    // Names and values as a query string, encoded as forms are.
    functions.set(
        "serializeQuery",
        Function::new(ctx.clone(), |names: Vec<String>, values: Vec<String>| {
            let mut serializer = form_urlencoded::Serializer::new(String::new());
            for (name, value) in names.iter().zip(&values) {
                serializer.append_pair(name, value);
            }
            serializer.finish()
        })?,
    )?;

    // The page's address, or `about:blank` before the browser has said.
    let s = Arc::clone(shared);
    functions.set(
        "pageUrl",
        Function::new(ctx.clone(), move || -> String {
            lock(&s.urls)
                .as_ref()
                .map_or_else(|| "about:blank".to_string(), |urls| urls.page.to_string())
        })?,
    )?;

    // Asks the browser to go to `href` (an absolute URL), in place of the
    // page in the history if `replace`. `javascript:` URLs are ignored.
    let s = Arc::clone(shared);
    functions.set(
        "navigate",
        Function::new(ctx.clone(), move |href: String, replace: bool| {
            if let Ok(url) = Url::parse(&href)
                && url.scheme() != "javascript"
            {
                lock(&s.requests).push(PageRequest::Go { url, replace });
            }
        })?,
    )?;

    // `pushState` and `replaceState`: the page's address becomes `href`
    // (which location.js has checked is of the same origin), and the
    // browser is asked to add a place to its history there, or with
    // `replace` to change the place on screen, with the state numbered
    // `state`.
    let s = Arc::clone(shared);
    functions.set(
        "setHistory",
        Function::new(
            ctx.clone(),
            move |href: String, state: f64, replace: bool| {
                let Ok(url) = Url::parse(&href) else {
                    return;
                };
                if let Some(urls) = lock(&s.urls).as_mut() {
                    // Without a `<base>`, the base URL is the address.
                    if urls.base == urls.page {
                        urls.base = url.clone();
                    }
                    urls.page = url.clone();
                }
                // Numbers from location.js are whole and not negative.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let state = state as u64;
                // A new place drops those ahead of the one on screen.
                if !replace {
                    let mut history = lock(&s.history);
                    let (_, index) = *history;
                    *history = (index + 2, index + 1);
                }
                lock(&s.requests).push(PageRequest::History {
                    url,
                    state,
                    replace,
                });
            },
        )?,
    )?;

    // How many places the tab's history has.
    let s = Arc::clone(shared);
    functions.set(
        "historyLength",
        Function::new(ctx.clone(), move || -> usize { lock(&s.history).0.max(1) })?,
    )?;

    // `history.go(steps)`: asks the browser to move through its history.
    let s = Arc::clone(shared);
    functions.set(
        "traverse",
        Function::new(ctx.clone(), move |steps: i32| {
            lock(&s.requests).push(PageRequest::Traverse(i64::from(steps)));
        })?,
    )?;

    // `document.cookie`: the page's cookies but the `HttpOnly` ones, or
    // nothing if the browser has given no cookies.
    let s = Arc::clone(shared);
    functions.set(
        "cookie",
        Function::new(ctx.clone(), move || -> String {
            let cookies = lock(&s.cookies);
            let urls = lock(&s.urls);
            match (&*cookies, &*urls) {
                (Some(cookies), Some(urls)) => cookies.for_script(&urls.page),
                _ => String::new(),
            }
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "setCookie",
        Function::new(ctx.clone(), move |text: String| {
            let cookies = lock(&s.cookies);
            let urls = lock(&s.urls);
            if let (Some(cookies), Some(urls)) = (&*cookies, &*urls) {
                cookies.set_from_script(&urls.page, &text);
            }
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "reload",
        Function::new(ctx.clone(), move || {
            lock(&s.requests).push(PageRequest::Reload);
        })?,
    )?;

    Ok(())
}
