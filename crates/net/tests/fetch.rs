//! Tests for `termantula_net::fetch`. None of these use the internet: HTTP
//! tests talk to a tiny server on 127.0.0.1 that runs inside the test.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::thread;

use termantula_net::{
    Client, DEFAULT_SEARCH_URL, FetchError, Initiator, Post, address_from_input, fetch,
};

/// A file in this crate's `tests/data` folder.
fn data_file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

/// Starts a tiny HTTP server on a free local port and returns its base URL,
/// such as `http://127.0.0.1:41234`.
///
/// `routes` maps a request path to a full HTTP response. Unknown paths get
/// a 404. The server answers `requests` requests and then stops.
fn serve(routes: Vec<(&'static str, Vec<u8>)>, requests: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
    let base = format!("http://{}", listener.local_addr().expect("local addr"));

    thread::spawn(move || {
        for stream in listener.incoming().take(requests) {
            let mut stream = stream.expect("accept connection");

            // The first line of a request looks like `GET /path HTTP/1.1`.
            let mut reader = BufReader::new(&stream);
            let mut request_line = String::new();
            reader.read_line(&mut request_line).expect("read request");
            // Skip the headers, which end with an empty line.
            let mut line = String::new();
            while reader.read_line(&mut line).expect("read header") > 2 {
                line.clear();
            }

            let path = request_line.split(' ').nth(1).unwrap_or("/");
            let response = routes
                .iter()
                .find(|(route, _)| *route == path)
                .map(|(_, response)| response.clone())
                .unwrap_or_else(|| response(404, "", b"not found"));
            stream.write_all(&response).expect("write response");
        }
    });

    base
}

/// Builds an HTTP response with a status, extra header lines and a body.
/// The body is bytes, not a string, so tests can send text that is not UTF-8.
fn response(status: u16, headers: &str, body: &[u8]) -> Vec<u8> {
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n",
        body.len()
    );
    [head.as_bytes(), body].concat()
}

#[test]
fn reads_a_local_file_by_path() {
    let path = data_file("hello.html");
    let doc = fetch(path.to_str().expect("UTF-8 path")).expect("fetch file");

    assert!(doc.body.contains("<h1>Hello</h1>"));
    assert_eq!(doc.url.scheme(), "file");
    assert!(doc.url.path().ends_with("/tests/data/hello.html"));
}

#[test]
fn reads_a_local_file_by_file_url() {
    let path = std::fs::canonicalize(data_file("hello.html")).expect("canonicalize");
    let url = url::Url::from_file_path(&path).expect("file URL");
    let doc = fetch(url.as_str()).expect("fetch file URL");

    assert!(doc.body.contains("<h1>Hello</h1>"));
}

#[test]
fn replaces_invalid_utf8_instead_of_failing() {
    let path = data_file("latin1.html");
    let doc = fetch(path.to_str().expect("UTF-8 path")).expect("fetch file");

    // The file holds the byte 0xE9 ("é" in Latin-1), which is not UTF-8.
    assert!(doc.body.contains("caf\u{FFFD}"));
}

#[test]
fn missing_file_is_an_error() {
    let result = fetch("no/such/file.html");
    assert!(matches!(result, Err(FetchError::File { .. })));
}

#[test]
fn unsupported_scheme_is_an_error() {
    let result = fetch("mailto:someone@example.com");
    assert!(matches!(result, Err(FetchError::UnsupportedScheme(s)) if s == "mailto"));
}

#[test]
fn fetches_over_http() {
    let base = serve(
        vec![(
            "/page",
            response(200, "Content-Type: text/html\r\n", b"<p>hi</p>"),
        )],
        1,
    );
    let doc = fetch(&format!("{base}/page")).expect("fetch page");

    assert_eq!(doc.body, "<p>hi</p>");
    assert_eq!(doc.url.as_str(), format!("{base}/page"));
}

#[test]
fn follows_redirects_and_reports_the_final_url() {
    let base = serve(
        vec![
            ("/old", response(301, "Location: /middle\r\n", b"")),
            ("/middle", response(302, "Location: /new\r\n", b"")),
            ("/new", response(200, "", b"arrived")),
        ],
        3,
    );
    let doc = fetch(&format!("{base}/old")).expect("fetch with redirects");

    assert_eq!(doc.body, "arrived");
    assert_eq!(doc.url.as_str(), format!("{base}/new"));
}

#[test]
fn keeps_the_fragment_of_the_requested_url() {
    let base = serve(vec![("/page", response(200, "", b"hi"))], 1);
    let doc = fetch(&format!("{base}/page#section")).expect("fetch page");
    assert_eq!(doc.url.fragment(), Some("section"));
}

#[test]
fn keeps_the_fragment_across_redirects() {
    // https://fetch.spec.whatwg.org/#concept-response-location-url: a
    // redirect without a fragment keeps the original one.
    let base = serve(
        vec![
            ("/old", response(301, "Location: /new\r\n", b"")),
            ("/new", response(200, "", b"arrived")),
        ],
        2,
    );
    let doc = fetch(&format!("{base}/old#section")).expect("fetch with redirect");
    assert_eq!(doc.url.as_str(), format!("{base}/new#section"));
}

#[test]
fn keeps_the_fragment_of_a_file_url() {
    let path = std::fs::canonicalize(data_file("hello.html")).expect("canonicalize");
    let mut url = url::Url::from_file_path(&path).expect("file URL");
    url.set_fragment(Some("top"));
    let doc = fetch(url.as_str()).expect("fetch file URL");
    assert_eq!(doc.url.fragment(), Some("top"));
}

#[test]
fn decodes_the_charset_from_the_content_type_header() {
    // "café" in Latin-1: the "é" is the single byte 0xE9, which is not UTF-8.
    let base = serve(
        vec![(
            "/",
            response(
                200,
                "Content-Type: text/html; charset=iso-8859-1\r\n",
                b"caf\xE9",
            ),
        )],
        1,
    );
    let doc = fetch(&format!("{base}/")).expect("fetch Latin-1 page");

    assert_eq!(doc.body, "café");
}

#[test]
fn http_error_status_is_an_error() {
    let base = serve(vec![], 1);
    let result = fetch(&format!("{base}/missing"));

    assert!(matches!(
        result,
        Err(FetchError::Status { status: 404, .. })
    ));
}

#[test]
fn typed_addresses_are_made_into_urls() {
    let address = |input: &str| address_from_input(input, DEFAULT_SEARCH_URL);
    assert_eq!(address("https://example.com/a"), "https://example.com/a");
    assert_eq!(address("  example.com "), "https://example.com");
    assert_eq!(
        address("en.wikipedia.org/wiki/Rust"),
        "https://en.wikipedia.org/wiki/Rust"
    );
    assert_eq!(address("example.com:8443/x"), "https://example.com:8443/x");
    assert_eq!(address("localhost:8080"), "http://localhost:8080");
    assert_eq!(address("localhost"), "http://localhost");
    assert_eq!(address("file:///tmp/page.html"), "file:///tmp/page.html");
    assert_eq!(
        address("mailto:someone@example.com"),
        "mailto:someone@example.com"
    );
    // A file that exists is read as a file, even with a dot in its name.
    let file = data_file("hello.html");
    let path = file.to_str().expect("UTF-8 path");
    assert_eq!(address(path), path);
    assert_eq!(address("   "), "");
}

#[test]
fn other_typed_text_is_searched_for() {
    let address = |input: &str| address_from_input(input, DEFAULT_SEARCH_URL);
    assert_eq!(
        address("tarantula moulting"),
        "https://lite.duckduckgo.com/lite/?q=tarantula+moulting"
    );
    assert_eq!(
        address("tarantula"),
        "https://lite.duckduckgo.com/lite/?q=tarantula"
    );
    assert_eq!(
        address("what is 2+2? & why"),
        "https://lite.duckduckgo.com/lite/?q=what+is+2%2B2%3F+%26+why"
    );
    assert_eq!(
        address("? example.com"),
        "https://lite.duckduckgo.com/lite/?q=example.com",
        "? forces a search"
    );
    assert_eq!(
        address_from_input("spiders", "https://search.example/?lang=en&query=%s"),
        "https://search.example/?lang=en&query=spiders"
    );
}

/// Starts a server that answers each of `requests` requests with what it
/// was sent: `METHOD /path`, the Content-Type and the body, one per line,
/// then `Cookie: ...` if cookies were sent.
/// A POST to `/redirect` is answered with a 303 redirect to `/after`, and
/// anything to `/redirect307` with a 307 to `/after`. `/login` sets a
/// cookie, `session=abc`. `/accept` is answered with the `Accept` header
/// sent.
fn serve_echo(requests: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
    let base = format!("http://{}", listener.local_addr().expect("local addr"));
    thread::spawn(move || {
        for stream in listener.incoming().take(requests) {
            let mut stream = stream.expect("accept connection");
            let mut reader = BufReader::new(&stream);
            let mut request_line = String::new();
            reader.read_line(&mut request_line).expect("read request");
            let (mut length, mut content_type, mut cookie) = (0, String::new(), None);
            let mut accept = String::new();
            let mut line = String::new();
            while reader.read_line(&mut line).expect("read header") > 2 {
                if let Some((name, value)) = line.trim_end().split_once(": ") {
                    if name.eq_ignore_ascii_case("content-length") {
                        length = value.parse().unwrap_or(0);
                    } else if name.eq_ignore_ascii_case("content-type") {
                        content_type = value.to_string();
                    } else if name.eq_ignore_ascii_case("cookie") {
                        cookie = Some(value.to_string());
                    } else if name.eq_ignore_ascii_case("accept") {
                        accept = value.to_string();
                    }
                }
                line.clear();
            }
            let mut body = vec![0; length];
            std::io::Read::read_exact(&mut reader, &mut body).expect("read body");

            let mut words = request_line.split(' ');
            let method = words.next().unwrap_or_default().to_string();
            let path = words.next().unwrap_or_default().to_string();
            let reply = if method == "POST" && path == "/redirect" {
                response(303, "Location: /after\r\n", b"")
            } else if path == "/redirect307" {
                response(307, "Location: /after\r\n", b"")
            } else if path == "/accept" {
                response(200, "", accept.as_bytes())
            } else if path == "/login" {
                response(200, "Set-Cookie: session=abc; Path=/\r\n", b"welcome")
            } else {
                let mut echo = format!(
                    "{method} {path}\n{content_type}\n{}",
                    String::from_utf8_lossy(&body)
                );
                if let Some(cookie) = cookie {
                    echo.push_str(&format!("\nCookie: {cookie}"));
                }
                response(200, "", echo.as_bytes())
            };
            stream.write_all(&reply).expect("write response");
        }
    });
    base
}

#[test]
fn posts_a_body() {
    let base = serve_echo(1);
    let url = url::Url::parse(&format!("{base}/search#results")).expect("URL");
    let document = Client::new()
        .expect("client")
        .post(
            &url,
            &Post {
                body: b"q=spiders&n=8".to_vec(),
                content_type: "application/x-www-form-urlencoded".to_string(),
            },
            &Initiator::User,
        )
        .expect("post");
    assert_eq!(
        document.body,
        "POST /search\napplication/x-www-form-urlencoded\nq=spiders&n=8"
    );
    assert_eq!(document.url.fragment(), Some("results"));
}

#[test]
fn a_redirect_after_a_post_is_fetched_with_get() {
    let base = serve_echo(2);
    let url = url::Url::parse(&format!("{base}/redirect")).expect("URL");
    let document = Client::new()
        .expect("client")
        .post(
            &url,
            &Post {
                body: b"a=1".to_vec(),
                content_type: "application/x-www-form-urlencoded".to_string(),
            },
            &Initiator::User,
        )
        .expect("post");
    assert!(
        document.body.starts_with("GET /after\n"),
        "{}",
        document.body
    );
    assert_eq!(document.url.path(), "/after");
}

#[test]
fn a_client_sends_back_the_cookies_it_was_given() {
    let login = serve(
        vec![(
            "/login",
            response(200, "Set-Cookie: session=abc; Path=/\r\n", b"welcome"),
        )],
        1,
    );
    // Another server on the same host: cookies are per host, not per port.
    let echo = serve_echo(2);
    let client = Client::new().expect("client");
    client
        .fetch(&format!("{login}/login"), &Initiator::User)
        .expect("login");
    let body = client
        .fetch(&format!("{echo}/page"), &Initiator::User)
        .expect("echo")
        .body;
    assert!(body.contains("Cookie: session=abc"), "{body}");

    // A client of its own has no cookies.
    let body = fetch(&format!("{echo}/page")).expect("echo").body;
    assert!(!body.contains("Cookie"), "{body}");
}

/// Posts `a=1` to `url` with `client`, for `initiator`.
fn post_form(client: &Client, url: &str, initiator: &Initiator) -> String {
    let url = url::Url::parse(url).expect("URL");
    let post = Post {
        body: b"a=1".to_vec(),
        content_type: "application/x-www-form-urlencoded".to_string(),
    };
    client.post(&url, &post, initiator).expect("post").body
}

#[test]
fn another_site_s_form_does_not_get_your_cookies() {
    let server = serve_echo(6);
    let client = Client::new().expect("client");
    client
        .fetch(&format!("{server}/login"), &Initiator::User)
        .expect("login");

    let own_page = Initiator::Page(url::Url::parse(&format!("{server}/form")).expect("URL"));
    let body = post_form(&client, &format!("{server}/buy"), &own_page);
    assert!(body.contains("Cookie: session=abc"), "{body}");

    // The cookie has no SameSite, so it is Lax: not sent with another
    // site's POST (nor when a 307 sends the POST on), but sent with its
    // links.
    let other = Initiator::Page(url::Url::parse("https://evil.example/").expect("URL"));
    let body = post_form(&client, &format!("{server}/buy"), &other);
    assert!(body.starts_with("POST /buy"), "{body}");
    assert!(!body.contains("Cookie"), "{body}");
    let body = post_form(&client, &format!("{server}/redirect307"), &other);
    assert!(!body.contains("Cookie"), "{body}");
    let body = client
        .fetch(&format!("{server}/page"), &other)
        .expect("link")
        .body;
    assert!(body.contains("Cookie: session=abc"), "{body}");
}

#[test]
fn a_307_redirect_sends_the_post_again() {
    let server = serve_echo(2);
    let client = Client::new().expect("client");
    let body = post_form(&client, &format!("{server}/redirect307"), &Initiator::User);
    assert!(body.starts_with("POST /after"), "{body}");
    assert!(body.ends_with("a=1"), "{body}");
}

#[test]
fn redirect_loops_are_an_error() {
    let base = serve(
        vec![("/loop", response(302, "Location: /loop\r\n", b""))],
        21,
    );
    let result = fetch(&format!("{base}/loop"));
    assert!(
        matches!(result, Err(FetchError::TooManyRedirects { .. })),
        "{result:?}"
    );
}

#[test]
fn redirects_to_other_schemes_are_an_error() {
    let base = serve(
        vec![("/x", response(302, "Location: file:///etc/passwd\r\n", b""))],
        1,
    );
    let result = fetch(&format!("{base}/x"));
    assert!(
        matches!(result, Err(FetchError::BadRedirect { .. })),
        "{result:?}"
    );
}

#[test]
fn fetches_an_image_as_bytes() {
    // Bytes that are not UTF-8 come back as they were sent.
    let png = [0x89, b'P', b'N', b'G', 0xff, 0x00];
    let base = serve(
        vec![("/a.png", response(200, "Content-Type: image/png\r\n", &png))],
        1,
    );
    let url = url::Url::parse(&format!("{base}/a.png")).expect("URL");
    let page = url::Url::parse(&format!("{base}/page")).expect("URL");
    let bytes = Client::new()
        .expect("client")
        .fetch_image(&url, &page)
        .expect("image");
    assert_eq!(bytes, png);
}

#[test]
fn reads_an_image_from_a_data_url() {
    let url = url::Url::parse("data:image/png;base64,iVBORw==").expect("URL");
    let page = url::Url::parse("https://example.com/").expect("URL");
    let bytes = Client::new()
        .expect("client")
        .fetch_image(&url, &page)
        .expect("image");
    assert_eq!(bytes, [0x89, b'P', b'N', b'G']);
}

#[test]
fn images_are_asked_for_in_formats_that_can_be_shown() {
    let base = serve_echo(1);
    let url = url::Url::parse(&format!("{base}/accept")).expect("URL");
    let bytes = Client::new()
        .expect("client")
        .fetch_image(&url, &url)
        .expect("image");
    let accept = String::from_utf8_lossy(&bytes).into_owned();
    assert!(
        accept.starts_with("image/png,image/jpeg,image/gif,image/webp"),
        "{accept}"
    );
    assert!(!accept.contains("avif"), "{accept}");
}

#[test]
fn reads_a_local_image_file() {
    let path = data_file("latin1.html");
    let url = url::Url::from_file_path(&path).expect("file URL");
    let bytes = Client::new()
        .expect("client")
        .fetch_image(&url, &url)
        .expect("file");
    assert_eq!(bytes, std::fs::read(&path).expect("read"));
}

#[test]
fn an_image_that_fails_to_fetch_is_an_error() {
    let base = serve(vec![], 1);
    let url = url::Url::parse(&format!("{base}/missing.png")).expect("URL");
    let error = Client::new()
        .expect("client")
        .fetch_image(&url, &url)
        .expect_err("404");
    assert!(
        matches!(error, FetchError::Status { status: 404, .. }),
        "{error:?}"
    );
}
