//! Requests that pages' scripts make (`fetch`, `XMLHttpRequest`), with the
//! rules that keep one site from reading another's answers: CORS.
//! See <https://fetch.spec.whatwg.org/#fetching>
//!
//! A request to the page's own origin always works. One to another origin
//! is sent with an `Origin` header, and its answer is given to the page
//! only if the server allows that origin (`Access-Control-Allow-Origin`).
//! A request that a plain form or link couldn't make (another method, or
//! headers of its own) is asked about first, with a "preflight" `OPTIONS`
//! request. Cookies go to another origin only if the script asks
//! (`credentials: "include"`), and the answer is then given to the page
//! only if the server allows that too.

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use url::{Origin, Url};

use crate::cookies::Context;
use crate::{Client, FetchError, Initiator, MAX_REDIRECTS};

/// The most bytes of an answer to a script that are read: 32 MiB.
pub const MAX_RESPONSE_BYTES: u64 = 32 * 1024 * 1024;

/// Whether a request may go to other origins, and how.
/// See <https://fetch.spec.whatwg.org/#concept-request-mode>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// To any origin, which must allow the page to read the answer (CORS).
    /// What `fetch` and `XMLHttpRequest` use unless told otherwise.
    Cors,
    /// Only to the page's own origin.
    SameOrigin,
    /// To any origin, as a plain link or form could, but the page can't
    /// read an answer from another origin: it gets an empty, "opaque"
    /// one.
    NoCors,
}

/// When cookies are sent with a request, and kept from its answer.
/// See <https://fetch.spec.whatwg.org/#concept-request-credentials-mode>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Credentials {
    /// Never.
    Omit,
    /// Only to the page's own origin. The default.
    SameOrigin,
    /// Always, but another origin's answer must say it allows that.
    Include,
}

/// What to do when the server redirects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Redirect {
    /// Follow it (up to [`MAX_REDIRECTS`]).
    Follow,
    /// Fail.
    Error,
    /// Stop, and give the page an empty answer saying it was redirected
    /// ([`ResponseType::OpaqueRedirect`]).
    Manual,
}

/// What a request is for, which decides what the browser may use of the
/// answer. See <https://fetch.spec.whatwg.org/#concept-request-destination>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    /// A script's own request (`fetch`, `XMLHttpRequest`), which sees only
    /// what the page may see.
    Empty,
    /// A script to run (`<script src>` added by a script). An answer from
    /// another origin is opaque to the page's scripts, but the browser
    /// still runs it, so its status and body are kept.
    Script,
}

/// A request from a page's script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The method, such as `GET` or `POST`.
    pub method: String,
    /// Where it goes.
    pub url: Url,
    /// The headers the script set, as names and values. Those scripts
    /// may not set, such as `Cookie` or `Host`, are left out when it is
    /// sent.
    pub headers: Vec<(String, String)>,
    /// What it sends, if anything.
    pub body: Option<Vec<u8>>,
    /// The page making it: its origin decides what is allowed, and its
    /// site which cookies go.
    pub page: Url,
    /// Whether it may go to other origins.
    pub mode: Mode,
    /// When cookies go with it.
    pub credentials: Credentials,
    /// What to do on a redirect.
    pub redirect: Redirect,
    /// What it is for.
    pub destination: Destination,
}

/// What kind of answer a page got, which says how much of it it may see.
/// See <https://fetch.spec.whatwg.org/#concept-response-type>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseType {
    /// From the page's own origin: all of it but its cookies.
    Basic,
    /// From another origin that allowed the page: its body, and the
    /// headers the server lets pages see.
    Cors,
    /// From another origin, with [`Mode::NoCors`]: nothing.
    Opaque,
    /// A redirect, with [`Redirect::Manual`]: nothing.
    OpaqueRedirect,
}

/// The answer to a [`Request`], with what the page may not see taken out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// What kind of answer it is.
    pub kind: ResponseType,
    /// Where it finally came from, after any redirects.
    pub url: Url,
    /// Whether it took a redirect to get there.
    pub redirected: bool,
    /// The HTTP status, such as 200 or 404; 0 for an opaque answer.
    pub status: u16,
    /// What the status means, such as `Not Found`.
    pub status_text: String,
    /// The headers the page may see, names in lower case, in the order
    /// they came.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

/// Why a request failed: the reason, for the page's console.
fn blocked(url: &Url, reason: impl Into<String>) -> FetchError {
    FetchError::Blocked {
        url: url.to_string(),
        reason: reason.into(),
    }
}

impl Client {
    /// Sends a request a page's script made, following the Fetch
    /// standard's rules for other origins (see the module's description).
    /// An answer with an error status, such as 404, is still an answer;
    /// an error means there was none, or the page may not have it.
    pub fn send(&self, request: &Request) -> Result<Response, FetchError> {
        let mut method =
            normalize_method(&request.method).map_err(|reason| blocked(&request.url, reason))?;
        match request.url.scheme() {
            "http" | "https" => {}
            "file" => return Err(blocked(&request.url, "pages can't read local files")),
            scheme => return Err(FetchError::UnsupportedScheme(scheme.to_string())),
        }
        let mut headers = Vec::new();
        for (name, value) in &request.headers {
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim_matches([' ', '\t', '\r', '\n']);
            if forbidden_header(&name) {
                continue;
            }
            if HeaderName::from_bytes(name.as_bytes()).is_err()
                || latin1(value)
                    .and_then(|bytes| HeaderValue::from_bytes(&bytes).ok())
                    .is_none()
            {
                return Err(blocked(
                    &request.url,
                    format!("`{name}` is not a valid header"),
                ));
            }
            headers.push((name, value.to_string()));
        }
        let mut body = request.body.clone();

        let page_origin = request.page.origin();
        let mut url = request.url.clone();
        // Once a redirect has gone from one other origin to another, the
        // request's origin is sent as `null`: neither knows the page.
        let mut tainted = false;
        // Whether any server along the way was another origin's.
        let mut crossed = false;
        let mut redirects = 0;
        loop {
            let same_origin = !tainted && url.origin() == page_origin;
            if !same_origin {
                crossed = true;
                match request.mode {
                    Mode::SameOrigin => {
                        return Err(blocked(
                            &url,
                            "the request may only go to the page's own site",
                        ));
                    }
                    Mode::NoCors if !matches!(method.as_str(), "GET" | "HEAD" | "POST") => {
                        return Err(blocked(&url, format!("{method} needs CORS")));
                    }
                    _ => {}
                }
            }
            let cors = request.mode == Mode::Cors && !same_origin;
            let credentialed = match request.credentials {
                Credentials::Include => true,
                Credentials::SameOrigin => same_origin,
                Credentials::Omit => false,
            };
            let origin = if tainted {
                "null".to_string()
            } else {
                page_origin.ascii_serialization()
            };
            if cors && needs_preflight(&method, &headers) {
                self.preflight(&url, &origin, &method, &headers, credentialed)?;
            }

            let mut sent = HeaderMap::new();
            for (name, value) in &headers {
                // Checked above.
                if let (Ok(name), Some(Ok(value))) = (
                    HeaderName::from_bytes(name.as_bytes()),
                    latin1(value).map(|bytes| HeaderValue::from_bytes(&bytes)),
                ) {
                    sent.append(name, value);
                }
            }
            if !sent.contains_key(reqwest::header::ACCEPT) {
                sent.insert(reqwest::header::ACCEPT, HeaderValue::from_static("*/*"));
            }
            if (cors || !matches!(method.as_str(), "GET" | "HEAD"))
                && let Ok(value) = HeaderValue::from_str(&origin)
            {
                sent.insert(reqwest::header::ORIGIN, value);
            }
            let initiator = Initiator::Page(request.page.clone());
            let context = Context {
                initiator: &initiator,
                navigation: false,
                safe_method: matches!(method.as_str(), "GET" | "HEAD"),
            };
            if credentialed
                && let Some(cookies) = self.cookies.header(&url, &context)
                && let Ok(value) = HeaderValue::from_str(&cookies)
            {
                sent.insert(reqwest::header::COOKIE, value);
            }
            let http_method = reqwest::Method::from_bytes(method.as_bytes())
                .map_err(|_| blocked(&url, format!("{method} is not a valid method")))?;
            let mut builder = self.http.request(http_method, url.clone()).headers(sent);
            if let Some(body) = &body {
                builder = builder.body(body.clone());
            }
            let response = builder.send().map_err(|source| FetchError::Http {
                url: url.to_string(),
                source,
            })?;
            if credentialed {
                self.cookies.receive(
                    response
                        .headers()
                        .get_all(reqwest::header::SET_COOKIE)
                        .iter(),
                    &url,
                );
            }

            let status = response.status().as_u16();
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|location| location.to_str().ok())
                .map(str::to_string);
            if let (true, Some(location)) =
                (matches!(status, 301 | 302 | 303 | 307 | 308), location)
            {
                if cors {
                    cors_check(response.headers(), &origin, credentialed)
                        .map_err(|reason| blocked(&url, reason))?;
                }
                match request.redirect {
                    Redirect::Follow => {}
                    Redirect::Error => return Err(blocked(&url, "the server redirected")),
                    Redirect::Manual => {
                        return Ok(Response {
                            kind: ResponseType::OpaqueRedirect,
                            url,
                            redirected: redirects > 0,
                            status: 0,
                            status_text: String::new(),
                            headers: Vec::new(),
                            body: Vec::new(),
                        });
                    }
                }
                let next = match url.join(&location) {
                    Ok(next) if matches!(next.scheme(), "http" | "https") => next,
                    _ => {
                        return Err(FetchError::BadRedirect {
                            url: url.to_string(),
                            location,
                        });
                    }
                };
                redirects += 1;
                if redirects > MAX_REDIRECTS {
                    return Err(FetchError::TooManyRedirects {
                        url: request.url.to_string(),
                    });
                }
                // See https://fetch.spec.whatwg.org/#http-redirect-fetch
                if (status == 303 && !matches!(method.as_str(), "GET" | "HEAD"))
                    || (matches!(status, 301 | 302) && method == "POST")
                {
                    method = "GET".to_string();
                    body = None;
                    headers.retain(|(name, _)| {
                        !matches!(
                            name.as_str(),
                            "content-type"
                                | "content-language"
                                | "content-encoding"
                                | "content-location"
                        )
                    });
                }
                if next.origin() != url.origin() && url.origin() != page_origin {
                    tainted = true;
                }
                url = next;
                continue;
            }

            if cors {
                cors_check(response.headers(), &origin, credentialed)
                    .map_err(|reason| blocked(&url, reason))?;
            }
            let kind = if !crossed {
                ResponseType::Basic
            } else if request.mode == Mode::NoCors {
                ResponseType::Opaque
            } else {
                ResponseType::Cors
            };
            let redirected = redirects > 0;
            if kind == ResponseType::Opaque && request.destination == Destination::Empty {
                return Ok(Response {
                    kind,
                    url,
                    redirected,
                    status: 0,
                    status_text: String::new(),
                    headers: Vec::new(),
                    body: Vec::new(),
                });
            }
            let status_text = response
                .status()
                .canonical_reason()
                .unwrap_or_default()
                .to_string();
            let headers = visible_headers(response.headers(), kind, credentialed);
            let body = crate::read_at_most(response, MAX_RESPONSE_BYTES, url.as_str())?;
            return Ok(Response {
                kind,
                url,
                redirected,
                status,
                status_text,
                headers,
                body,
            });
        }
    }

    /// Asks the server at `url` whether a page from `origin` may send it a
    /// `method` request with `headers`: the CORS preflight.
    /// See <https://fetch.spec.whatwg.org/#cors-preflight-fetch>
    fn preflight(
        &self,
        url: &Url,
        origin: &str,
        method: &str,
        headers: &[(String, String)],
        credentialed: bool,
    ) -> Result<(), FetchError> {
        let mut names: Vec<&str> = headers
            .iter()
            .filter(|(name, value)| !safelisted_request_header(name, value))
            .map(|(name, _)| name.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        let mut builder = self
            .http
            .request(reqwest::Method::OPTIONS, url.clone())
            .header(reqwest::header::ACCEPT, "*/*")
            .header(reqwest::header::ORIGIN, origin)
            .header("access-control-request-method", method);
        if !names.is_empty() {
            builder = builder.header("access-control-request-headers", names.join(","));
        }
        let response = builder.send().map_err(|source| FetchError::Http {
            url: url.to_string(),
            source,
        })?;
        let answer = response.headers();
        cors_check(answer, origin, credentialed).map_err(|reason| blocked(url, reason))?;
        if !response.status().is_success() {
            return Err(blocked(
                url,
                format!("its preflight answered HTTP {}", response.status().as_u16()),
            ));
        }
        let list = |name: &str| -> Vec<String> {
            answer
                .get_all(name)
                .iter()
                .filter_map(|value| value.to_str().ok())
                .flat_map(|value| value.split(','))
                .map(|item| item.trim().to_string())
                .filter(|item| !item.is_empty())
                .collect()
        };
        let methods = list("access-control-allow-methods");
        let method_allowed = matches!(method, "GET" | "HEAD" | "POST")
            || methods.iter().any(|allowed| allowed == method)
            || (!credentialed && methods.iter().any(|allowed| allowed == "*"));
        if !method_allowed {
            return Err(blocked(
                url,
                format!("the server doesn't allow {method} from {origin}"),
            ));
        }
        let allowed = list("access-control-allow-headers");
        for name in names {
            let ok = allowed
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(name))
                || (!credentialed
                    && name != "authorization"
                    && allowed.iter().any(|allowed| allowed == "*"));
            if !ok {
                return Err(blocked(
                    url,
                    format!("the server doesn't allow the header `{name}` from {origin}"),
                ));
            }
        }
        Ok(())
    }
}

/// `method` as it is sent: the standard methods in upper case, whatever
/// case they were given in. Methods that can't be used are an error.
/// See <https://fetch.spec.whatwg.org/#concept-method-normalize>
fn normalize_method(method: &str) -> Result<String, String> {
    let upper = method.to_ascii_uppercase();
    if matches!(upper.as_str(), "CONNECT" | "TRACE" | "TRACK") {
        return Err(format!("{method} can't be used"));
    }
    if method.is_empty() || reqwest::Method::from_bytes(method.as_bytes()).is_err() {
        return Err(format!("`{method}` is not a valid method"));
    }
    Ok(
        if matches!(
            upper.as_str(),
            "DELETE" | "GET" | "HEAD" | "OPTIONS" | "POST" | "PUT"
        ) {
            upper
        } else {
            method.to_string()
        },
    )
}

/// Whether scripts may not set header `name` (in lower case): the browser
/// sets it, or it would let a page pass for something it isn't.
/// See <https://fetch.spec.whatwg.org/#forbidden-request-header>
pub fn forbidden_header(name: &str) -> bool {
    matches!(
        name,
        "accept-charset"
            | "accept-encoding"
            | "access-control-request-headers"
            | "access-control-request-method"
            | "connection"
            | "content-length"
            | "cookie"
            | "cookie2"
            | "date"
            | "dnt"
            | "expect"
            | "host"
            | "keep-alive"
            | "origin"
            | "referer"
            | "set-cookie"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
            | "via"
    ) || name.starts_with("proxy-")
        || name.starts_with("sec-")
}

/// Whether a request with this method and these headers must be asked
/// about first, when it goes to another origin: whether it is something a
/// plain form couldn't send.
/// See <https://fetch.spec.whatwg.org/#cors-preflight-fetch-0>
fn needs_preflight(method: &str, headers: &[(String, String)]) -> bool {
    let safelisted_size: usize = headers
        .iter()
        .filter(|(name, value)| safelisted_request_header(name, value))
        .map(|(_, value)| value.len())
        .sum();
    !matches!(method, "GET" | "HEAD" | "POST")
        || safelisted_size > 1024
        || headers
            .iter()
            .any(|(name, value)| !safelisted_request_header(name, value))
}

/// Whether header `name` (in lower case) with `value` is one a plain form
/// could send.
/// See <https://fetch.spec.whatwg.org/#cors-safelisted-request-header>
fn safelisted_request_header(name: &str, value: &str) -> bool {
    if value.len() > 128 {
        return false;
    }
    let unsafe_byte = |byte: u8| {
        (byte < 0x20 && byte != b'\t') || byte == 0x7f || b"\"():<>?@[\\]{}".contains(&byte)
    };
    match name {
        "accept" => !value.bytes().any(unsafe_byte),
        "accept-language" | "content-language" => value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b" *,-.;=".contains(&byte)),
        "content-type" => {
            let essence = value.split(';').next().unwrap_or_default().trim();
            !value.bytes().any(unsafe_byte)
                && [
                    "application/x-www-form-urlencoded",
                    "multipart/form-data",
                    "text/plain",
                ]
                .iter()
                .any(|allowed| essence.eq_ignore_ascii_case(allowed))
        }
        _ => false,
    }
}

/// Whether an answer from another origin lets a page from `origin` read
/// it: `Ok`, or why not.
/// See <https://fetch.spec.whatwg.org/#cors-check>
fn cors_check(headers: &HeaderMap, origin: &str, credentialed: bool) -> Result<(), String> {
    let mut allow = headers.get_all("access-control-allow-origin").iter();
    let (Some(value), None) = (allow.next(), allow.next()) else {
        return Err(format!(
            "the server doesn't allow pages from {origin} to read it"
        ));
    };
    let value = value.to_str().unwrap_or_default().trim();
    if value == "*" && !credentialed {
        return Ok(());
    }
    if value != origin {
        return Err(if value == "*" {
            "the server allows any page to read it, but not with cookies".to_string()
        } else {
            format!("the server doesn't allow pages from {origin} to read it")
        });
    }
    if credentialed
        && headers
            .get("access-control-allow-credentials")
            .and_then(|value| value.to_str().ok())
            != Some("true")
    {
        return Err("the server doesn't allow it to be read with cookies".to_string());
    }
    Ok(())
}

/// The headers of an answer of kind `kind` that the page may see, names in
/// lower case. Never its cookies; from another origin, only those any
/// page may see and those the server lets pages see.
/// See <https://fetch.spec.whatwg.org/#concept-filtered-response-cors>
fn visible_headers(
    headers: &HeaderMap,
    kind: ResponseType,
    credentialed: bool,
) -> Vec<(String, String)> {
    let exposed: Vec<String> = headers
        .get_all("access-control-expose-headers")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(|name| name.trim().to_ascii_lowercase())
        .collect();
    let visible = |name: &str| match kind {
        ResponseType::Basic => true,
        ResponseType::Cors => {
            matches!(
                name,
                "cache-control"
                    | "content-language"
                    | "content-length"
                    | "content-type"
                    | "expires"
                    | "last-modified"
                    | "pragma"
            ) || exposed.iter().any(|exposed| exposed == name)
                || (!credentialed && exposed.iter().any(|exposed| exposed == "*"))
        }
        ResponseType::Opaque | ResponseType::OpaqueRedirect => false,
    };
    headers
        .iter()
        .map(|(name, value)| (name.as_str(), value))
        .filter(|(name, _)| !matches!(*name, "set-cookie" | "set-cookie2") && visible(name))
        .map(|(name, value)| {
            // Header values are bytes; each is read as the character with
            // that number, as browsers do.
            let text = value
                .as_bytes()
                .iter()
                .map(|&byte| char::from(byte))
                .collect();
            (name.to_string(), text)
        })
        .collect()
}

/// `text` as bytes, one per character, if every character fits in one
/// (U+0000 to U+00FF), as header values must.
fn latin1(text: &str) -> Option<Vec<u8>> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).ok())
        .collect()
}

/// The origin of `url`, as a page's `Origin` header would say it: such as
/// `https://example.com`, or `null`.
pub fn origin_of(url: &Url) -> String {
    let origin: Origin = url.origin();
    origin.ascii_serialization()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn methods_are_normalized() {
        assert_eq!(normalize_method("get").as_deref(), Ok("GET"));
        assert_eq!(normalize_method("Patch").as_deref(), Ok("Patch"));
        assert!(normalize_method("trace").is_err());
        assert!(normalize_method("BAD METHOD").is_err());
        assert!(normalize_method("").is_err());
    }

    #[test]
    fn what_a_form_could_send_needs_no_preflight() {
        assert!(!needs_preflight("GET", &[]));
        assert!(!needs_preflight(
            "POST",
            &pairs(&[
                ("content-type", "text/plain;charset=UTF-8"),
                ("accept", "application/json"),
                ("accept-language", "en-GB,en;q=0.9"),
            ])
        ));
        assert!(needs_preflight("PUT", &[]));
        assert!(needs_preflight(
            "POST",
            &pairs(&[("content-type", "application/json")])
        ));
        assert!(needs_preflight(
            "GET",
            &pairs(&[("x-requested-with", "XMLHttpRequest")])
        ));
        assert!(needs_preflight("GET", &pairs(&[("accept", "a(b)")])));
        let long = "a".repeat(129);
        assert!(needs_preflight("GET", &pairs(&[("accept", &long)])));
    }

    #[test]
    fn scripts_cannot_set_the_browsers_headers() {
        for name in [
            "cookie",
            "host",
            "origin",
            "referer",
            "sec-fetch-mode",
            "proxy-authorization",
        ] {
            assert!(forbidden_header(name), "{name}");
        }
        for name in ["content-type", "authorization", "x-custom"] {
            assert!(!forbidden_header(name), "{name}");
        }
    }

    #[test]
    fn the_cors_check() {
        let headers = |list: &[(&'static str, &'static str)]| {
            let mut map = HeaderMap::new();
            for (name, value) in list {
                map.append(*name, HeaderValue::from_static(value));
            }
            map
        };
        let origin = "https://a.example";
        assert!(cors_check(&headers(&[]), origin, false).is_err());
        assert!(
            cors_check(
                &headers(&[("access-control-allow-origin", "*")]),
                origin,
                false
            )
            .is_ok()
        );
        assert!(
            cors_check(
                &headers(&[("access-control-allow-origin", "*")]),
                origin,
                true
            )
            .is_err()
        );
        let exact = [("access-control-allow-origin", "https://a.example")];
        assert!(cors_check(&headers(&exact), origin, false).is_ok());
        assert!(cors_check(&headers(&exact), origin, true).is_err());
        let with_cookies = [
            ("access-control-allow-origin", "https://a.example"),
            ("access-control-allow-credentials", "true"),
        ];
        assert!(cors_check(&headers(&with_cookies), origin, true).is_ok());
        let other = [("access-control-allow-origin", "https://b.example")];
        assert!(cors_check(&headers(&other), origin, false).is_err());
        let twice = [
            ("access-control-allow-origin", "*"),
            ("access-control-allow-origin", "*"),
        ];
        assert!(cors_check(&headers(&twice), origin, false).is_err());
    }
}
