//! Networking for Termantula: fetching documents over HTTP(S), following
//! redirects, and reading local files for tests; and the requests pages'
//! scripts make, with CORS.
//!
//! This is the first stage of the pipeline: `net → dom → style → layout →
//! paint → tui`. It depends on no other Termantula crate.

mod cookies;
mod data_url;
mod request;
mod storage;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use url::Url;

pub use cookies::{Cookies, Initiator, data_folder, default_cookie_file, write_privately};
pub use request::{
    Credentials, Destination, MAX_RESPONSE_BYTES, Mode, Redirect, Request, Response, ResponseType,
    forbidden_header, origin_of,
};
pub use storage::{QuotaExceeded, STORAGE_QUOTA, Storage, default_storage_file, storage_origin};

/// How many redirects in a row are followed, as in Firefox and Chrome
/// (which follow 20).
pub const MAX_REDIRECTS: usize = 20;

/// The most bytes of an image that are read: 16 MiB. A larger one is not
/// shown.
pub const MAX_IMAGE_BYTES: u64 = 16 * 1024 * 1024;

/// The image formats Termantula can decode, for the `Accept` header, so
/// servers that can choose send one of them (not AVIF, say).
const IMAGE_TYPES: &str = "image/png,image/jpeg,image/gif,image/webp,image/bmp,image/svg+xml,image/x-icon;q=0.9,*/*;q=0.5";

/// How long to wait for a server before giving up.
const TIMEOUT: Duration = Duration::from_secs(30);

/// A document that has been fetched, ready to be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    /// Where the document finally came from, after any redirects.
    /// Relative links in the page are resolved against this URL.
    pub url: Url,
    /// The document's text, decoded to UTF-8.
    pub body: String,
}

/// A body to send with a POST request, such as a form's data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Post {
    /// The bytes to send.
    pub body: Vec<u8>,
    /// What they are, for the `Content-Type` header, such as
    /// `application/x-www-form-urlencoded`.
    pub content_type: String,
}

/// Everything that can go wrong while fetching a document.
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    /// The address was neither a valid URL nor a path to a file.
    #[error("not a valid URL or file path: {0}")]
    InvalidAddress(String),

    /// The URL uses a scheme we cannot fetch, such as `ftp:` or `mailto:`.
    #[error("unsupported URL scheme `{0}:`")]
    UnsupportedScheme(String),

    /// A local file could not be read.
    #[error("could not read {path}")]
    File {
        /// The path we tried to read.
        path: String,
        /// The underlying error from the operating system.
        #[source]
        source: std::io::Error,
    },

    /// The HTTP request failed: no connection, a TLS error or a timeout.
    #[error("could not fetch {url}")]
    Http {
        /// The URL we tried to fetch.
        url: String,
        /// The underlying error from the HTTP client.
        #[source]
        source: reqwest::Error,
    },

    /// A server redirected more than [`MAX_REDIRECTS`] times in a row,
    /// perhaps in a loop.
    #[error("{url} redirected too many times")]
    TooManyRedirects {
        /// The URL first asked for.
        url: String,
    },

    /// A server redirected to an address that is not valid, or not
    /// `http:` or `https:`.
    #[error("{url} redirected to {location}, which can't be loaded")]
    BadRedirect {
        /// The URL that redirected.
        url: String,
        /// Where it redirected to, as the server wrote it.
        location: String,
    },

    /// The HTTP client could not be set up.
    #[error("could not start the HTTP client")]
    Setup(#[source] reqwest::Error),

    /// What was fetched was larger than the most that is read (see
    /// [`MAX_IMAGE_BYTES`]).
    #[error("{url} is too large")]
    TooLarge {
        /// The URL fetched, after any redirects.
        url: String,
    },

    /// A page's script may not make this request, or not read its answer,
    /// for the reason given (see [`Client::send`]).
    #[error("{url} was blocked: {reason}")]
    Blocked {
        /// The URL asked for, or redirected to.
        url: String,
        /// Why.
        reason: String,
    },

    /// The server answered with an error status such as 404 or 500.
    #[error("{url} returned HTTP {status}")]
    Status {
        /// The URL that returned the error, after any redirects.
        url: String,
        /// The HTTP status code.
        status: u16,
    },
}

/// What the browser calls itself, in the `User-Agent` header of every
/// request, and to scripts as `navigator.userAgent`.
pub const USER_AGENT: &str = concat!("termantula/", env!("CARGO_PKG_VERSION"));

/// What fetches documents: an HTTP client, with its cookies. Fetches made
/// with one client share cookies, and reuse its connections to a server.
/// It also holds what sites keep with `localStorage`, which, like
/// cookies, belongs to the browser rather than to one page or tab. A
/// clone is the same client: it shares the cookies, storage and
/// connections.
#[derive(Clone)]
pub struct Client {
    http: reqwest::blocking::Client,
    cookies: Arc<cookies::Jar>,
    /// Where the cookies are kept between runs, if anywhere.
    cookie_file: Option<PathBuf>,
    /// `localStorage`, for every origin.
    storage: Storage,
}

impl Client {
    /// A client whose cookies are kept only while it exists.
    pub fn new() -> Result<Client, FetchError> {
        Client::with_jar(cookies::Jar::new(), None)
    }

    /// A client with the cookies saved in `file` (see
    /// [`Client::save_cookies`]), and a warning if they could not be read.
    /// A file that does not exist yet is no cookies.
    pub fn with_cookie_file(file: PathBuf) -> Result<(Client, Option<String>), FetchError> {
        let (jar, warning) = cookies::Jar::load(&file);
        Ok((Client::with_jar(jar, Some(file))?, warning))
    }

    /// The client with `localStorage` kept in `file` between runs (see
    /// [`Client::save_storage`]), and a warning if it could not be read.
    /// Without this, it is kept only while the client exists.
    pub fn with_storage_file(self, file: PathBuf) -> (Client, Option<String>) {
        let (storage, warning) = Storage::load(file);
        (Client { storage, ..self }, warning)
    }

    fn with_jar(jar: cookies::Jar, cookie_file: Option<PathBuf>) -> Result<Client, FetchError> {
        // Redirects are followed here rather than by reqwest, so that each
        // one gets the cookies its `SameSite` allows.
        let http = reqwest::blocking::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(FetchError::Setup)?;
        Ok(Client {
            http,
            cookies: Arc::new(jar),
            cookie_file,
            storage: Storage::in_memory(),
        })
    }

    /// Fetches a page to show, from a URL or a local file. `initiator` is
    /// who asked for it: you, or a page with a link to it.
    ///
    /// `address` can be:
    /// - an `http://` or `https://` URL; redirects are followed,
    /// - a `file://` URL,
    /// - a path to a local file, such as `tests/pages/basic.html`.
    pub fn fetch(&self, address: &str, initiator: &Initiator) -> Result<Document, FetchError> {
        match Url::parse(address) {
            // A Windows path such as `C:\\page.html` also parses as a URL,
            // with the one-letter scheme `c`. No real URL scheme is one
            // letter long.
            Ok(url) if url.scheme().len() > 1 => self.fetch_url(
                url,
                None,
                &cookies::Context {
                    initiator,
                    navigation: true,
                    safe_method: true,
                },
            ),
            // Not a URL, so treat it as a path to a local file.
            _ => fetch_file(Path::new(address)),
        }
    }

    /// Fetches something the page at `page` uses, such as a stylesheet.
    pub fn fetch_resource(&self, url: &Url, page: &Url) -> Result<Document, FetchError> {
        let initiator = Initiator::Page(page.clone());
        self.fetch_url(
            url.clone(),
            None,
            &cookies::Context {
                initiator: &initiator,
                navigation: false,
                safe_method: true,
            },
        )
    }

    /// Fetches an image the page at `page` shows, as bytes: at most
    /// [`MAX_IMAGE_BYTES`] of them, or else [`FetchError::TooLarge`].
    pub fn fetch_image(&self, url: &Url, page: &Url) -> Result<Vec<u8>, FetchError> {
        let initiator = Initiator::Page(page.clone());
        let context = cookies::Context {
            initiator: &initiator,
            navigation: false,
            safe_method: true,
        };
        match url.scheme() {
            "http" | "https" => {
                let (url, response) =
                    self.fetch_http_response(url.clone(), None, Some(IMAGE_TYPES), &context)?;
                read_at_most(response, MAX_IMAGE_BYTES, url.as_str())
            }
            "file" => {
                let path = url
                    .to_file_path()
                    .map_err(|()| FetchError::InvalidAddress(url.to_string()))?;
                let file = std::fs::File::open(&path).map_err(|source| FetchError::File {
                    path: path.display().to_string(),
                    source,
                })?;
                read_at_most(file, MAX_IMAGE_BYTES, url.as_str())
            }
            "data" => {
                let (_, bytes) = data_url::decode(url)
                    .ok_or_else(|| FetchError::InvalidAddress(url.to_string()))?;
                if bytes.len() as u64 > MAX_IMAGE_BYTES {
                    return Err(FetchError::TooLarge {
                        url: url.to_string(),
                    });
                }
                Ok(bytes)
            }
            scheme => Err(FetchError::UnsupportedScheme(scheme.to_string())),
        }
    }

    /// Sends `post` to `url`, for a form on the page `initiator` names (or
    /// for you), and fetches the page the server answers with, following
    /// redirects. A redirect after a POST is fetched with GET, as browsers
    /// do, except a 307 or 308, which sends the POST again.
    ///
    /// A `file:` URL can't take a POST: the file is read as with
    /// [`Client::fetch`].
    pub fn post(
        &self,
        url: &Url,
        post: &Post,
        initiator: &Initiator,
    ) -> Result<Document, FetchError> {
        self.fetch_url(
            url.clone(),
            Some(post),
            &cookies::Context {
                initiator,
                navigation: true,
                safe_method: false,
            },
        )
    }

    /// A handle on the client's cookies, for a page's scripts
    /// (`document.cookie`).
    pub fn cookies(&self) -> Cookies {
        Cookies(Arc::clone(&self.cookies))
    }

    /// Saves the cookies that last beyond this run to the client's cookie
    /// file, if it has one and they changed. Cookies that end when the
    /// browser closes (those with no expiry date) are not saved.
    pub fn save_cookies(&self) -> std::io::Result<()> {
        match &self.cookie_file {
            Some(file) => self.cookies.save(file),
            None => Ok(()),
        }
    }

    /// What sites keep with `localStorage`, for pages' scripts.
    pub fn local_storage(&self) -> Storage {
        self.storage.clone()
    }

    /// Saves `localStorage` to the client's storage file, if it has one and
    /// anything changed.
    pub fn save_storage(&self) -> std::io::Result<()> {
        self.storage.save()
    }

    /// Fetches a document from a parsed URL, choosing how by its scheme,
    /// and sending `post` if there is one.
    fn fetch_url(
        &self,
        url: Url,
        post: Option<&Post>,
        context: &cookies::Context,
    ) -> Result<Document, FetchError> {
        let fragment = url.fragment().map(str::to_string);
        let mut document = match url.scheme() {
            "http" | "https" => self.fetch_http(url, post, context)?,
            "file" => match url.to_file_path() {
                Ok(path) => fetch_file(&path)?,
                Err(()) => return Err(FetchError::InvalidAddress(url.to_string())),
            },
            scheme => return Err(FetchError::UnsupportedScheme(scheme.to_string())),
        };

        // The `#fragment` is never sent to the server, so the final URL does
        // not have it. Keep the one we were asked for, as browsers do, so the
        // page can scroll to it. A redirect to a URL with its own fragment
        // wins.
        // See https://fetch.spec.whatwg.org/#concept-response-location-url
        if document.url.fragment().is_none() {
            document.url.set_fragment(fragment.as_deref());
        }
        Ok(document)
    }

    /// Fetches a document over HTTP(S), following redirects, with a GET
    /// request, or a POST if there is a `post` to send.
    /// See <https://fetch.spec.whatwg.org/#http-redirect-fetch>
    fn fetch_http(
        &self,
        first: Url,
        post: Option<&Post>,
        context: &cookies::Context,
    ) -> Result<Document, FetchError> {
        let (url, response) = self.fetch_http_response(first, post, None, context)?;
        // `text()` decodes the body using the charset in the Content-Type
        // header, falling back to UTF-8. Invalid bytes become U+FFFD (�).
        let body = response.text().map_err(|source| FetchError::Http {
            url: url.to_string(),
            source,
        })?;
        Ok(Document { url, body })
    }

    /// Sends a request as [`Client::fetch_http`] does, with `accept` as
    /// its `Accept` header if given, and returns the final URL and the
    /// successful response, whose body is still to be read.
    fn fetch_http_response(
        &self,
        first: Url,
        mut post: Option<&Post>,
        accept: Option<&str>,
        context: &cookies::Context,
    ) -> Result<(Url, reqwest::blocking::Response), FetchError> {
        let mut url = first.clone();
        let mut redirects = 0;
        let response = loop {
            // Turns a `reqwest::Error` into our own error type, remembering
            // the URL.
            let http_error = |source| FetchError::Http {
                url: url.to_string(),
                source,
            };
            let hop = cookies::Context {
                safe_method: post.is_none(),
                ..*context
            };
            let mut request = match post {
                Some(post) => self
                    .http
                    .post(url.clone())
                    .header(reqwest::header::CONTENT_TYPE, &post.content_type)
                    .body(post.body.clone()),
                None => self.http.get(url.clone()),
            };
            if let Some(accept) = accept {
                request = request.header(reqwest::header::ACCEPT, accept);
            }
            if let Some(cookies) = self.cookies.header(&url, &hop) {
                request = request.header(reqwest::header::COOKIE, cookies);
            }
            let response = request.send().map_err(http_error)?;
            self.cookies.receive(
                response
                    .headers()
                    .get_all(reqwest::header::SET_COOKIE)
                    .iter(),
                &url,
            );

            let status = response.status().as_u16();
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|location| location.to_str().ok());
            let (true, Some(location)) = (matches!(status, 301 | 302 | 303 | 307 | 308), location)
            else {
                break response;
            };
            let next = match url.join(location) {
                Ok(next) if matches!(next.scheme(), "http" | "https") => next,
                _ => {
                    return Err(FetchError::BadRedirect {
                        url: url.to_string(),
                        location: location.to_string(),
                    });
                }
            };
            redirects += 1;
            if redirects > MAX_REDIRECTS {
                return Err(FetchError::TooManyRedirects {
                    url: first.to_string(),
                });
            }
            // A POST becomes a GET after a redirect, except a 307 or 308.
            if !matches!(status, 307 | 308) {
                post = None;
            }
            url = next;
        };

        let status = response.status();
        if !status.is_success() {
            return Err(FetchError::Status {
                url: url.to_string(),
                status: status.as_u16(),
            });
        }
        Ok((url, response))
    }
}

/// Fetches a document from a URL or a local file, with a client of its
/// own (see [`Client::fetch`]).
pub fn fetch(address: &str) -> Result<Document, FetchError> {
    Client::new()?.fetch(address, &Initiator::User)
}

/// The search engine used for text typed in the address bar that is not
/// an address: DuckDuckGo's light HTML version. `%s` stands for the query.
pub const DEFAULT_SEARCH_URL: &str = "https://lite.duckduckgo.com/lite/?q=%s";

/// Turns what a person types in a browser's address bar into an address
/// [`fetch`] understands, or else a search:
///
/// - a URL is kept as it is (`https://example.com`, `file:///tmp/a.html`),
/// - so is the path of a file that exists (`tests/pages/basic.html`),
/// - something that looks like a host name gets `https://` in front
///   (`example.com/page` becomes `https://example.com/page`), or `http://`
///   for `localhost`, which rarely has a certificate,
/// - anything else, such as `tarantula moulting`, is searched for with
///   `search_url` (see [`search_url`]). So is anything after a `?`, as in
///   `? example.com`.
///
/// Blank input gives an empty string.
pub fn address_from_input(input: &str, search_url: &str) -> String {
    let input = input.trim();
    if input.is_empty() {
        return String::new();
    }
    if let Some(query) = input.strip_prefix('?') {
        return self::search_url(search_url, query.trim());
    }
    if let Ok(url) = Url::parse(input)
        && url.scheme().len() > 1
        && !is_host_and_port(input)
    {
        return input.to_string();
    }
    if Path::new(input).exists() {
        return input.to_string();
    }
    let host = input.split(['/', ':', '?', '#']).next().unwrap_or_default();
    if host.eq_ignore_ascii_case("localhost") {
        return format!("http://{input}");
    }
    if !input.contains(char::is_whitespace) && host.contains('.') {
        return format!("https://{input}");
    }
    self::search_url(search_url, input)
}

/// The address of a search for `query`: `template` with its `%s` replaced
/// by the query, encoded as in a form (`tarantula moulting` becomes
/// `tarantula+moulting`).
pub fn search_url(template: &str, query: &str) -> String {
    let query: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
    template.replacen("%s", &query, 1)
}

/// Whether `input` starts with a host and a port, like `localhost:8080` or
/// `example.com:81/page`, which would otherwise parse as a URL whose
/// scheme is `localhost` or `example.com`.
fn is_host_and_port(input: &str) -> bool {
    let Some((host, rest)) = input.split_once(':') else {
        return false;
    };
    (host.eq_ignore_ascii_case("localhost") || host.contains('.'))
        && rest.starts_with(|c: char| c.is_ascii_digit())
}

/// Reads all of `source`, if it is no more than `limit` bytes. `url` is
/// what it came from, for errors.
fn read_at_most(source: impl std::io::Read, limit: u64, url: &str) -> Result<Vec<u8>, FetchError> {
    use std::io::Read;
    let mut bytes = Vec::new();
    // Read one byte more than allowed, to tell "exactly the limit" from
    // "more than the limit".
    source
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| FetchError::File {
            path: url.to_string(),
            source,
        })?;
    if bytes.len() as u64 > limit {
        return Err(FetchError::TooLarge {
            url: url.to_string(),
        });
    }
    Ok(bytes)
}

/// Reads a document from a local file.
fn fetch_file(path: &Path) -> Result<Document, FetchError> {
    let file_error = |source| FetchError::File {
        path: path.display().to_string(),
        source,
    };

    let bytes = std::fs::read(path).map_err(file_error)?;
    // Web pages are not always valid UTF-8. Replace bad bytes with U+FFFD
    // instead of failing.
    let body = String::from_utf8_lossy(&bytes).into_owned();

    // `Url::from_file_path` needs an absolute path.
    let absolute = std::fs::canonicalize(path).map_err(file_error)?;
    let url = Url::from_file_path(&absolute)
        .map_err(|()| FetchError::InvalidAddress(path.display().to_string()))?;

    Ok(Document { url, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_up_to_the_limit_and_no_more() {
        let read = |bytes: &[u8], limit| read_at_most(bytes, limit, "test");
        assert_eq!(read(b"abc", 3).expect("at the limit"), b"abc");
        assert_eq!(read(b"", 3).expect("empty"), b"");
        assert!(matches!(
            read(b"abcd", 3),
            Err(FetchError::TooLarge { url }) if url == "test"
        ));
    }
}
