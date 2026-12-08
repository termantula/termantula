//! Networking for Termantula: fetching documents over HTTP(S), following
//! redirects, and reading local files for tests.
//!
//! This is the first stage of the pipeline: `net → dom → style → layout →
//! paint → tui`. It depends on no other Termantula crate.

use std::path::Path;
use std::time::Duration;

use url::Url;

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

    /// The HTTP request failed: no connection, a TLS error, a timeout, or
    /// too many redirects.
    #[error("could not fetch {url}")]
    Http {
        /// The URL we tried to fetch.
        url: String,
        /// The underlying error from the HTTP client.
        #[source]
        source: reqwest::Error,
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

/// Fetches a document from a URL or a local file.
///
/// `address` can be:
/// - an `http://` or `https://` URL; redirects are followed,
/// - a `file://` URL,
/// - a path to a local file, such as `tests/pages/basic.html`.
pub fn fetch(address: &str) -> Result<Document, FetchError> {
    match Url::parse(address) {
        // A Windows path such as `C:\page.html` also parses as a URL, with
        // the one-letter scheme `c`. No real URL scheme is one letter long.
        Ok(url) if url.scheme().len() > 1 => fetch_url(url, None),
        // Not a URL, so treat it as a path to a local file.
        _ => fetch_file(Path::new(address)),
    }
}

/// Sends `post` to `url` and fetches the document the server answers
/// with, following redirects. (A redirect after a POST is fetched with
/// GET, as browsers do.)
///
/// A `file:` URL can't take a POST: the file is read as with [`fetch`].
pub fn post(url: &Url, post: &Post) -> Result<Document, FetchError> {
    fetch_url(url.clone(), Some(post))
}

/// Turns an address as a person types it into one [`fetch`] understands,
/// as a browser's address bar does:
///
/// - a URL is kept as it is (`https://example.com`, `file:///tmp/a.html`),
/// - so is the path of a file that exists (`tests/pages/basic.html`),
/// - something that looks like a host name gets `https://` in front
///   (`example.com/page` becomes `https://example.com/page`), or `http://`
///   for `localhost`, which rarely has a certificate.
///
/// Anything else is returned trimmed but otherwise unchanged, and fetching
/// it reports why it failed.
pub fn address_from_input(input: &str) -> String {
    let input = input.trim();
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
    input.to_string()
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

/// Fetches a document from a parsed URL, choosing how by its scheme, and
/// sending `post` if there is one.
fn fetch_url(url: Url, post: Option<&Post>) -> Result<Document, FetchError> {
    let fragment = url.fragment().map(str::to_string);
    let mut document = fetch_by_scheme(url, post)?;

    // The `#fragment` is never sent to the server, so the final URL does not
    // have it. Keep the one we were asked for, as browsers do, so the page
    // can scroll to it. A redirect to a URL with its own fragment wins.
    // See https://fetch.spec.whatwg.org/#concept-response-location-url
    if document.url.fragment().is_none() {
        document.url.set_fragment(fragment.as_deref());
    }
    Ok(document)
}

/// Fetches a document from a parsed URL, choosing how by its scheme.
fn fetch_by_scheme(url: Url, post: Option<&Post>) -> Result<Document, FetchError> {
    match url.scheme() {
        "http" | "https" => fetch_http(url, post),
        "file" => match url.to_file_path() {
            Ok(path) => fetch_file(&path),
            Err(()) => Err(FetchError::InvalidAddress(url.to_string())),
        },
        scheme => Err(FetchError::UnsupportedScheme(scheme.to_string())),
    }
}

/// Fetches a document over HTTP(S), following redirects, with a GET
/// request, or a POST if there is a `post` to send.
fn fetch_http(url: Url, post: Option<&Post>) -> Result<Document, FetchError> {
    // Turns a `reqwest::Error` into our own error type, remembering the URL.
    let http_error = |source| FetchError::Http {
        url: url.to_string(),
        source,
    };

    // The blocking client follows up to 10 redirects by default.
    let client = reqwest::blocking::Client::builder()
        .user_agent(concat!("termantula/", env!("CARGO_PKG_VERSION")))
        .timeout(TIMEOUT)
        .build()
        .map_err(http_error)?;

    let request = match post {
        Some(post) => client
            .post(url.clone())
            .header(reqwest::header::CONTENT_TYPE, &post.content_type)
            .body(post.body.clone()),
        None => client.get(url.clone()),
    };
    let response = request.send().map_err(http_error)?;

    let status = response.status();
    if !status.is_success() {
        return Err(FetchError::Status {
            url: response.url().to_string(),
            status: status.as_u16(),
        });
    }

    // Remember the final URL before `text()` uses up the response.
    let final_url = response.url().clone();
    // `text()` decodes the body using the charset in the Content-Type
    // header, falling back to UTF-8. Invalid bytes become U+FFFD (�).
    let body = response.text().map_err(http_error)?;

    Ok(Document {
        url: final_url,
        body,
    })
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
