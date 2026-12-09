//! Requests from pages' scripts (`Client::send`), and CORS: what a page may
//! send to other origins, and read from them. Each test runs servers on
//! 127.0.0.1; servers on different ports are different origins.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use termantula_net::{
    Client, Credentials, Destination, FetchError, Mode, Redirect, Request, Response, ResponseType,
};
use url::Url;

/// A request a test server received: its method, path, headers (names in
/// lower case) and body.
#[derive(Debug, Clone)]
struct Received {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Received {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.as_str())
    }
}

/// The requests a server has received, oldest first.
type Log = Arc<Mutex<Vec<Received>>>;

/// Starts a server that answers each request with what `answer` returns
/// for it, and returns its base URL and its log of requests.
fn serve(answer: impl Fn(&Received) -> Vec<u8> + Send + 'static) -> (String, Log) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
    let base = format!("http://{}", listener.local_addr().expect("local addr"));
    let log: Log = Arc::default();
    let server_log = Arc::clone(&log);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(&stream);
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).is_err() {
                continue;
            }
            let mut headers = Vec::new();
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 2 {
                if let Some((name, value)) = line.trim_end().split_once(':') {
                    headers.push((name.to_ascii_lowercase(), value.trim().to_string()));
                }
                line.clear();
            }
            let length = headers
                .iter()
                .find(|(name, _)| name == "content-length")
                .and_then(|(_, value)| value.parse().ok())
                .unwrap_or(0);
            let mut body = vec![0; length];
            let _ = reader.read_exact(&mut body);
            let mut words = request_line.split(' ');
            let received = Received {
                method: words.next().unwrap_or_default().to_string(),
                path: words.next().unwrap_or_default().to_string(),
                headers,
                body,
            };
            let reply = answer(&received);
            server_log.lock().expect("log").push(received);
            let _ = stream.write_all(&reply);
        }
    });
    (base, log)
}

/// An HTTP response with a status, extra header lines and a body.
fn response(status: u16, headers: &str, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{body}",
        body.len()
    )
    .into_bytes()
}

/// A GET from the page at `page` to `url`, as `fetch(url)` makes.
fn get(page: &str, url: &str) -> Request {
    Request {
        method: "GET".to_string(),
        url: Url::parse(url).expect("valid URL"),
        headers: Vec::new(),
        body: None,
        page: Url::parse(page).expect("valid URL"),
        mode: Mode::Cors,
        credentials: Credentials::SameOrigin,
        redirect: Redirect::Follow,
        destination: Destination::Empty,
    }
}

fn blocked(result: Result<Response, FetchError>) -> String {
    match result {
        Err(FetchError::Blocked { reason, .. }) => reason,
        other => panic!("not blocked: {other:?}"),
    }
}

fn requests(log: &Log) -> Vec<Received> {
    log.lock().expect("log").clone()
}

#[test]
fn same_origin_requests_get_the_whole_answer_but_its_cookies() {
    let (base, log) = serve(|request| match request.path.as_str() {
        "/login" => response(200, "Set-Cookie: session=abc; Path=/\r\n", "hi"),
        "/missing" => response(404, "X-Secret: 1\r\n", "not here"),
        _ => response(200, "X-Custom: yes\r\nContent-Type: text/plain\r\n", "data"),
    });
    let client = Client::new().expect("client");
    let page = format!("{base}/page");

    let login = client
        .send(&get(&page, &format!("{base}/login")))
        .expect("login");
    assert_eq!(login.kind, ResponseType::Basic);
    assert!(login.headers.iter().all(|(name, _)| name != "set-cookie"));

    let mut request = get(&page, &format!("{base}/data"));
    request.method = "post".to_string();
    request.headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Cookie".to_string(), "forged=1".to_string()),
    ];
    request.body = Some(b"{}".to_vec());
    let answer = client.send(&request).expect("answer");
    assert_eq!(answer.status, 200);
    assert_eq!(answer.body, b"data");
    assert!(
        answer
            .headers
            .contains(&("x-custom".to_string(), "yes".to_string()))
    );

    // An error status is still an answer.
    let missing = client
        .send(&get(&page, &format!("{base}/missing")))
        .expect("answer");
    assert_eq!(
        (missing.status, missing.status_text.as_str()),
        (404, "Not Found")
    );
    assert_eq!(missing.body, b"not here");

    let sent = &requests(&log)[1];
    assert_eq!(sent.method, "POST");
    assert_eq!(sent.body, b"{}");
    assert_eq!(sent.header("content-type"), Some("application/json"));
    // The cookie the server set goes; the one the script tried to set
    // doesn't. A POST says where it came from, even to its own origin.
    assert_eq!(sent.header("cookie"), Some("session=abc"));
    assert_eq!(sent.header("origin"), Some(base.as_str()));
    // No preflight for the page's own origin.
    assert_eq!(requests(&log).len(), 3);
}

#[test]
fn other_origins_must_allow_the_page() {
    let (base, log) = serve(|request| match request.path.as_str() {
        "/open" => response(
            200,
            "Access-Control-Allow-Origin: *\r\nX-Hidden: 1\r\nX-Shown: 2\r\n\
             Access-Control-Expose-Headers: X-Shown\r\nContent-Type: text/plain\r\n",
            "public",
        ),
        _ => response(200, "", "private"),
    });
    let (page_base, _) = serve(|_| response(200, "", ""));
    let client = Client::new().expect("client");
    let page = format!("{page_base}/page");

    let open = client
        .send(&get(&page, &format!("{base}/open")))
        .expect("allowed");
    assert_eq!(open.kind, ResponseType::Cors);
    assert_eq!(open.body, b"public");
    let names: Vec<&str> = open.headers.iter().map(|(name, _)| name.as_str()).collect();
    assert!(names.contains(&"x-shown"), "{names:?}");
    assert!(names.contains(&"content-type"), "{names:?}");
    assert!(!names.contains(&"x-hidden"), "{names:?}");

    let reason = blocked(client.send(&get(&page, &format!("{base}/closed"))));
    assert!(reason.contains("doesn't allow pages from"), "{reason}");
    // It was sent, saying where from: only reading the answer is refused.
    let sent = requests(&log);
    assert_eq!(sent[1].header("origin"), Some(page_base.as_str()));

    // Same-origin mode doesn't even send it.
    let mut request = get(&page, &format!("{base}/closed"));
    request.mode = Mode::SameOrigin;
    blocked(client.send(&request));
    assert_eq!(requests(&log).len(), 2);

    // No-cors mode sends it, and gives an empty answer.
    request.mode = Mode::NoCors;
    let opaque = client.send(&request).expect("opaque");
    assert_eq!(opaque.kind, ResponseType::Opaque);
    assert_eq!(
        (opaque.status, opaque.body.len(), opaque.headers.len()),
        (0, 0, 0)
    );
}

#[test]
fn requests_a_form_couldnt_make_are_asked_about_first() {
    let (base, log) = serve(|request| {
        if request.method == "OPTIONS" {
            return match request.path.as_str() {
                "/api" => response(
                    204,
                    "Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: PUT, DELETE\r\n\
                     Access-Control-Allow-Headers: Content-Type, X-Token\r\n",
                    "",
                ),
                _ => response(204, "Access-Control-Allow-Origin: *\r\n", ""),
            };
        }
        response(200, "Access-Control-Allow-Origin: *\r\n", "done")
    });
    let (page_base, _) = serve(|_| response(200, "", ""));
    let client = Client::new().expect("client");
    let page = format!("{page_base}/page");

    let mut request = get(&page, &format!("{base}/api"));
    request.method = "PUT".to_string();
    request.headers = vec![
        ("X-Token".to_string(), "t".to_string()),
        ("Content-Type".to_string(), "application/json".to_string()),
    ];
    request.body = Some(b"{}".to_vec());
    assert_eq!(client.send(&request).expect("allowed").body, b"done");
    let sent = requests(&log);
    assert_eq!(sent[0].method, "OPTIONS");
    assert_eq!(sent[0].header("access-control-request-method"), Some("PUT"));
    assert_eq!(
        sent[0].header("access-control-request-headers"),
        Some("content-type,x-token")
    );
    assert_eq!(sent[0].body.len(), 0);
    assert_eq!(sent[1].method, "PUT");
    assert_eq!(sent[1].header("x-token"), Some("t"));

    // A server that doesn't list the method or header refuses it, and the
    // request itself is never sent.
    let mut request = get(&page, &format!("{base}/strict"));
    request.method = "DELETE".to_string();
    assert!(blocked(client.send(&request)).contains("DELETE"));
    let mut request = get(&page, &format!("{base}/strict"));
    request.headers = vec![("X-Token".to_string(), "t".to_string())];
    assert!(blocked(client.send(&request)).contains("x-token"));
    let sent = requests(&log);
    assert_eq!(sent.len(), 4);
    assert!(sent[2..].iter().all(|request| request.method == "OPTIONS"));
}

#[test]
fn cookies_go_to_other_origins_only_when_asked_and_allowed() {
    let (base, log) = serve(|request| match request.path.as_str() {
        "/login" => response(
            200,
            "Set-Cookie: id=1; Path=/\r\nSet-Cookie: lax=2; Path=/; SameSite=Lax\r\n",
            "",
        ),
        "/strict" => response(200, "Access-Control-Allow-Origin: *\r\n", "any"),
        _ => {
            let origin = request.header("origin").unwrap_or_default();
            response(
                200,
                &format!(
                    "Access-Control-Allow-Origin: {origin}\r\nAccess-Control-Allow-Credentials: true\r\n"
                ),
                "mine",
            )
        }
    });
    let (page_base, _) = serve(|_| response(200, "", ""));
    let client = Client::new().expect("client");
    // Set the cookies, as a page on the server's own origin.
    client
        .send(&get(&format!("{base}/"), &format!("{base}/login")))
        .expect("login");

    let page = format!("{page_base}/page");
    client
        .send(&get(&page, &format!("{base}/me")))
        .expect("no cookies");
    let mut request = get(&page, &format!("{base}/me"));
    request.credentials = Credentials::Include;
    assert_eq!(client.send(&request).expect("with cookies").body, b"mine");
    // `*` isn't enough with cookies.
    let mut request = get(&page, &format!("{base}/strict"));
    request.credentials = Credentials::Include;
    blocked(client.send(&request));

    let sent = requests(&log);
    assert_eq!(sent[1].header("cookie"), None);
    // Both ports are the same site (127.0.0.1), so `Lax` cookies go.
    assert_eq!(sent[2].header("cookie"), Some("id=1; lax=2"));
}

#[test]
fn redirects_to_other_origins_are_checked() {
    let (other, _) = serve(|request| match request.path.as_str() {
        "/open" => response(200, "Access-Control-Allow-Origin: *\r\n", "landed"),
        "/onward" => response(
            302,
            "Access-Control-Allow-Origin: *\r\nLocation: /open\r\n",
            "",
        ),
        _ => response(200, "", "closed"),
    });
    let target = other.clone();
    let (base, _) = serve(move |request| match request.path.as_str() {
        "/to-open" => response(302, &format!("Location: {target}/open\r\n"), ""),
        "/to-closed" => response(302, &format!("Location: {target}/closed\r\n"), ""),
        "/post" => response(303, "Location: /echo\r\n", ""),
        _ => response(200, "", &request.method),
    });
    let client = Client::new().expect("client");
    let page = format!("{base}/page");

    let landed = client
        .send(&get(&page, &format!("{base}/to-open")))
        .expect("allowed");
    assert_eq!((landed.kind, landed.redirected), (ResponseType::Cors, true));
    assert_eq!(landed.url.as_str(), format!("{other}/open"));
    assert_eq!(landed.body, b"landed");
    blocked(client.send(&get(&page, &format!("{base}/to-closed"))));

    let mut request = get(&page, &format!("{base}/post"));
    request.method = "POST".to_string();
    request.body = Some(b"x".to_vec());
    let after = client.send(&request).expect("redirected");
    assert_eq!(
        (after.kind, after.body.as_slice()),
        (ResponseType::Basic, b"GET".as_slice())
    );

    let mut request = get(&page, &format!("{base}/to-open"));
    request.redirect = Redirect::Error;
    blocked(client.send(&request));
    request.redirect = Redirect::Manual;
    let manual = client.send(&request).expect("stopped");
    assert_eq!(
        (manual.kind, manual.status),
        (ResponseType::OpaqueRedirect, 0)
    );
}

#[test]
fn pages_cannot_read_files_or_use_forbidden_methods() {
    let page = "https://example.com/page";
    let client = Client::new().expect("client");
    assert!(blocked(client.send(&get(page, "file:///etc/passwd"))).contains("local files"));
    let mut request = get(page, "https://example.com/");
    request.method = "TRACE".to_string();
    blocked(client.send(&request));
    request.method = "GET".to_string();
    request.headers = vec![("X-Bad".to_string(), "line\nbreak".to_string())];
    blocked(client.send(&request));
}

#[test]
fn scripts_see_and_set_cookies_but_not_http_only_ones() {
    let (base, log) = serve(|request| match request.path.as_str() {
        "/login" => response(
            200,
            "Set-Cookie: session=secret; Path=/; HttpOnly\r\nSet-Cookie: theme=dark; Path=/\r\n",
            "",
        ),
        _ => response(200, "", ""),
    });
    let client = Client::new().expect("client");
    let page = format!("{base}/page");
    client
        .send(&get(&page, &format!("{base}/login")))
        .expect("login");

    let cookies = client.cookies();
    let url = Url::parse(&page).expect("URL");
    assert_eq!(cookies.for_script(&url), "theme=dark");
    cookies.set_from_script(&url, "lang=en; Path=/");
    // Its default path is `/`, as `/page` is in it, so this replaces it.
    cookies.set_from_script(&url, "theme=light");
    // Neither may touch the server's own cookie.
    cookies.set_from_script(&url, "session=stolen; Path=/");
    cookies.set_from_script(&url, "sneaky=1; HttpOnly");
    // A cookie for another site is refused.
    cookies.set_from_script(&url, "other=1; Domain=example.com");
    assert_eq!(cookies.for_script(&url), "lang=en; theme=light");
    // An expiry date in the past removes one.
    cookies.set_from_script(&url, "lang=; Path=/; Max-Age=0");

    client
        .send(&get(&page, &format!("{base}/next")))
        .expect("next");
    let sent = requests(&log);
    assert_eq!(
        sent[1].header("cookie"),
        Some("session=secret; theme=light")
    );
}

#[test]
fn scripts_from_other_origins_can_be_run_but_not_read() {
    let (base, _) = serve(|request| match request.path.as_str() {
        "/a.js" => response(200, "X-Secret: 1\r\n", "console.log('a')"),
        _ => response(404, "", "Not found"),
    });
    let (page_base, _) = serve(|_| response(200, "", ""));
    let client = Client::new().expect("client");
    let page = format!("{page_base}/page");
    let no_cors = |path: &str, destination| Request {
        mode: Mode::NoCors,
        credentials: Credentials::Include,
        destination,
        ..get(&page, &format!("{base}{path}"))
    };

    // A page's own request sees nothing of it.
    let read = client
        .send(&no_cors("/a.js", Destination::Empty))
        .expect("opaque");
    assert_eq!((read.kind, read.status), (ResponseType::Opaque, 0));
    assert!(read.body.is_empty());

    // The browser, running it as a script, has its status and text, but
    // still not its headers.
    let run = client
        .send(&no_cors("/a.js", Destination::Script))
        .expect("script");
    assert_eq!((run.kind, run.status), (ResponseType::Opaque, 200));
    assert_eq!(run.body, b"console.log('a')");
    assert!(run.headers.is_empty(), "{:?}", run.headers);
    let missing = client
        .send(&no_cors("/missing.js", Destination::Script))
        .expect("an answer");
    assert_eq!(missing.status, 404);
}
