//! Requests from scripts: `fetch`, `XMLHttpRequest`, `Headers`,
//! `Response` and `AbortController`. The browser's side (sending them) is
//! played by the tests, which hand back made-up answers.

use dom::Document;
use net::{Credentials, Mode, Redirect, Response, ResponseType};
use termantula_script::{FetchRequest, Level, Scripts};
use url::Url;

/// A page at <https://example.com/dir/page>, with its scripts' engine, once
/// `script` has run.
fn page(script: &str) -> (Document, Scripts) {
    let mut document = Document::parse_with_scripting("<p>Page</p>", true);
    let mut scripts = Scripts::new().expect("engine");
    let url = Url::parse("https://example.com/dir/page").expect("URL");
    scripts.set_url(&url, &url);
    let _ = scripts.run(script, "test.js", &mut document);
    (document, scripts)
}

/// What the console was told since the last time, errors marked `!`.
fn console(scripts: &mut Scripts) -> Vec<String> {
    scripts
        .take_messages()
        .into_iter()
        .map(|message| match message.level {
            Level::Error => format!("!{}", message.first_line()),
            _ => message.text,
        })
        .collect()
}

fn run(script: &str) -> Vec<String> {
    console(&mut page(script).1)
}

/// An answer from the page's own origin.
fn answer(url: &str, status: u16, headers: &[(&str, &str)], body: &str) -> Response {
    Response {
        kind: ResponseType::Basic,
        url: Url::parse(url).expect("URL"),
        redirected: false,
        status,
        status_text: if status == 200 { "OK" } else { "Not Found" }.to_string(),
        headers: headers
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect(),
        body: body.as_bytes().to_vec(),
    }
}

fn only(fetches: Vec<FetchRequest>) -> FetchRequest {
    assert_eq!(fetches.len(), 1, "{fetches:?}");
    fetches.into_iter().next().expect("one request")
}

#[test]
fn fetch_asks_the_browser_and_resolves_with_its_answer() {
    let (mut document, mut scripts) = page(
        "fetch('data.json?x=1', {
            method: 'post', headers: { 'X-Token': 'abc' }, body: 'héllo', credentials: 'include',
         }).then(async (response) => {
            console.log(response instanceof Response, response.ok, response.status,
                response.statusText, response.url, response.type, response.redirected);
            console.log(response.headers.get('Content-Type'), response.bodyUsed);
            const data = await response.json();
            console.log(data.name, response.bodyUsed);
            await response.text().catch((error) => console.log(error.name));
         });
         console.log('sent');",
    );
    assert_eq!(console(&mut scripts), ["sent"]);
    let FetchRequest { id, request } = only(scripts.take_fetches());
    assert_eq!(request.method, "POST");
    assert_eq!(
        request.url.as_str(),
        "https://example.com/dir/data.json?x=1"
    );
    assert_eq!(request.page.as_str(), "https://example.com/dir/page");
    assert_eq!(
        request.headers,
        [
            ("x-token".to_string(), "abc".to_string()),
            (
                "content-type".to_string(),
                "text/plain;charset=UTF-8".to_string()
            ),
        ]
    );
    assert_eq!(request.body.as_deref(), Some("héllo".as_bytes()));
    assert_eq!(
        (request.mode, request.credentials, request.redirect),
        (Mode::Cors, Credentials::Include, Redirect::Follow)
    );

    let answer = answer(
        "https://example.com/dir/data.json?x=1",
        200,
        &[("content-type", "application/json")],
        r#"{"name": "tarantula"}"#,
    );
    scripts.fetched(id, &Ok(answer), &mut document);
    assert_eq!(
        console(&mut scripts),
        [
            "true true 200 OK https://example.com/dir/data.json?x=1 basic false",
            "application/json false",
            "tarantula true",
            "TypeError"
        ]
    );
    // An answer that is no longer wanted is ignored.
    scripts.fetched(id, &Ok(response_404()), &mut document);
    assert_eq!(console(&mut scripts), Vec::<String>::new());
}

fn response_404() -> Response {
    answer("https://example.com/missing", 404, &[], "not found")
}

#[test]
fn failures_reject_and_are_on_the_console() {
    let (mut document, mut scripts) = page(
        "fetch('https://other.example/').catch((error) => console.log(error.name, error.message));
         fetch('/missing').then((response) => console.log(response.ok, response.status));",
    );
    let fetches = scripts.take_fetches();
    assert_eq!(fetches.len(), 2);
    let reason = "https://other.example/ was blocked: no CORS".to_string();
    scripts.fetched(fetches[0].id, &Err(reason.clone()), &mut document);
    scripts.fetched(fetches[1].id, &Ok(response_404()), &mut document);
    assert_eq!(
        console(&mut scripts),
        [
            format!("!{reason}"),
            "TypeError Failed to fetch".to_string(),
            "false 404".to_string()
        ]
    );
}

#[test]
fn bad_requests_fail_at_once() {
    let output = run("for (const [input, init] of [
            ['http://[bad'], ['/x', { method: 'TRACE' }], ['/x', { method: 'GET', body: 'b' }],
            ['/x', { mode: 'navigate' }], ['/x', { headers: { 'Bad Name': 'x' } }],
            ['/x', { method: 'PUT', mode: 'no-cors' }],
         ]) {
            fetch(input, init).catch((error) => console.log(error.name));
         }");
    assert_eq!(output, ["TypeError"; 6]);
}

#[test]
fn headers_are_case_insensitive_and_sorted() {
    let output = run(
        "const headers = new Headers([['B-Header', '2'], ['a-header', ' 1 ']]);
         headers.append('b-header', '3');
         console.log(headers.get('A-HEADER'), headers.get('b-header'), headers.has('c'));
         console.log(JSON.stringify([...headers]));
         headers.set('B-Header', '4');
         headers.delete('a-header');
         console.log(JSON.stringify([...headers.entries()]), headers.get('nothing'));
         const copy = new Headers(headers);
         copy.set('c', '5');
         console.log([...headers.keys()].join(), [...copy.keys()].join());
         try { headers.set('x', 'a\\nb'); } catch (error) { console.log(error.name); }
         const response = new Response('body', { headers: { 'X-One': '1' } });
         try { response.headers.set('x', 'y'); } catch (error) { console.log(error.name); }",
    );
    assert_eq!(
        output,
        [
            "1 2, 3 false",
            r#"[["a-header","1"],["b-header","2, 3"]]"#,
            r#"[["b-header","4"]] null"#,
            "b-header b-header,c",
            "TypeError",
            "TypeError"
        ]
    );
}

#[test]
fn responses_can_be_made_and_read() {
    let output = run("(async () => {
            const response = new Response('{\"a\": 1}', { status: 201, statusText: 'Made' });
            const copy = response.clone();
            console.log(response.status, response.ok, response.statusText,
                response.headers.get('content-type'));
            console.log((await response.json()).a, await copy.text());
            const bytes = new Uint8Array(await new Response('hé').arrayBuffer());
            console.log(bytes.length, bytes[1], bytes[2]);
            const json = Response.json({ b: [2] });
            console.log(json.headers.get('content-type'), await json.text());
            console.log(Response.error().type, Response.error().status);
            try { new Response('', { status: 99 }); } catch (error) { console.log(error.name); }
            const request = new Request('/r', { method: 'PUT', body: new Uint8Array([104, 105]) });
            console.log(request.url, request.method, await request.text());
         })();");
    assert_eq!(
        output,
        [
            "201 true Made text/plain;charset=UTF-8",
            "1 {\"a\": 1}",
            "3 195 169",
            "application/json {\"b\":[2]}",
            "error 0",
            "RangeError",
            "https://example.com/r PUT hi"
        ]
    );
}

#[test]
fn aborting_a_fetch_rejects_it() {
    let (mut document, mut scripts) = page(
        "const controller = new AbortController();
         controller.signal.onabort = () => console.log('abort heard');
         fetch('/slow', { signal: controller.signal })
             .then(() => console.log('answered'))
             .catch((error) => console.log(error.name, controller.signal.aborted));
         controller.abort();
         fetch('/never', { signal: AbortSignal.abort('why') })
             .catch((reason) => console.log('rejected with', reason));",
    );
    assert_eq!(
        console(&mut scripts),
        // The second's `catch` comes first: the first's is behind its
        // `then`, a step later.
        ["abort heard", "rejected with why", "AbortError true"]
    );
    // The first was sent before it was aborted; its answer is ignored.
    let FetchRequest { id, .. } = only(scripts.take_fetches());
    scripts.fetched(id, &Ok(response_404()), &mut document);
    assert_eq!(console(&mut scripts), Vec::<String>::new());
}

#[test]
fn xml_http_requests_fire_their_events() {
    let (mut document, mut scripts) = page(
        "const xhr = new XMLHttpRequest();
         const states = [];
         xhr.onreadystatechange = () => states.push(xhr.readyState);
         for (const type of ['loadstart', 'progress', 'load', 'loadend']) {
             xhr.addEventListener(type, (event) => states.push(type + ':' + event.loaded));
         }
         xhr.onload = () => {
             console.log(states.join(' '));
             console.log(xhr.status, xhr.statusText, xhr.responseText, xhr.responseURL);
             console.log(JSON.stringify(xhr.getAllResponseHeaders()), xhr.getResponseHeader('X-A'));
         };
         xhr.open('GET', '/data');
         xhr.setRequestHeader('X-Requested-With', 'XMLHttpRequest');
         xhr.send();
         try { xhr.send(); } catch (error) { console.log(error.name); }
         try { new XMLHttpRequest().open('GET', '/x', false); } catch (error) { console.log(error.name); }
         console.log(XMLHttpRequest.DONE, xhr.readyState);",
    );
    assert_eq!(
        console(&mut scripts),
        ["InvalidStateError", "InvalidAccessError", "4 1"]
    );
    let FetchRequest { id, request } = only(scripts.take_fetches());
    assert_eq!(request.url.as_str(), "https://example.com/data");
    assert_eq!(request.credentials, Credentials::SameOrigin);
    assert_eq!(
        request.headers,
        [("x-requested-with".to_string(), "XMLHttpRequest".to_string())]
    );
    let answer = answer(
        "https://example.com/data",
        200,
        &[("x-b", "2"), ("x-a", "1")],
        "text",
    );
    scripts.fetched(id, &Ok(answer), &mut document);
    assert_eq!(
        console(&mut scripts),
        [
            "1 loadstart:0 2 3 progress:4 4 load:4",
            "200 OK text https://example.com/data",
            r#""x-a: 1\r\nx-b: 2\r\n" 1"#
        ]
    );
}

#[test]
fn xml_http_requests_fail_and_abort() {
    let (mut document, mut scripts) = page(
        "const failing = new XMLHttpRequest();
         failing.responseType = 'json';
         failing.withCredentials = true;
         failing.onerror = () => console.log('error', failing.readyState, failing.status);
         failing.onloadend = () => console.log('loadend', failing.response);
         failing.open('POST', 'https://api.example/');
         failing.send(JSON.stringify({ a: 1 }));
         const stopped = new XMLHttpRequest();
         stopped.onabort = () => console.log('abort', stopped.readyState);
         stopped.open('GET', '/stop');
         stopped.send();
         stopped.abort();
         console.log(stopped.readyState);",
    );
    assert_eq!(console(&mut scripts), ["abort 4", "0"]);
    let fetches = scripts.take_fetches();
    assert_eq!(fetches.len(), 2);
    assert_eq!(fetches[0].request.credentials, Credentials::Include);
    assert_eq!(fetches[0].request.body.as_deref(), Some(&b"{\"a\":1}"[..]));
    scripts.fetched(fetches[0].id, &Err("blocked".to_string()), &mut document);
    scripts.fetched(fetches[1].id, &Ok(response_404()), &mut document);
    assert_eq!(
        console(&mut scripts),
        ["!blocked", "error 4 0", "loadend null"]
    );
}

#[test]
fn blobs_are_sent_and_read() {
    let output = run("(async () => {
            const blob = await new Response('hé', { headers: { 'Content-Type': 'Text/X' } }).blob();
            console.log(blob instanceof Blob, blob.size, blob.type, await blob.text());
            const request = new Request('/b', { method: 'POST', body: new Blob(['ab'], { type: 'text/y' }) });
            console.log(request.headers.get('content-type'), await request.text());
         })();");
    assert_eq!(output, ["true 3 text/x hé", "text/y ab"]);
}

#[test]
fn form_data_is_sent_as_multipart() {
    let (_, mut scripts) = page(
        "const data = new FormData();
         data.append('name', 'a\"b');
         data.append('file', new Blob(['hi'], { type: 'text/plain' }), 'f.txt');
         fetch('/upload', { method: 'POST', body: data });",
    );
    let FetchRequest { request, .. } = only(scripts.take_fetches());
    let (_, content_type) = request
        .headers
        .iter()
        .find(|(name, _)| name == "content-type")
        .expect("a content type");
    let boundary = content_type
        .strip_prefix("multipart/form-data; boundary=")
        .expect("multipart");
    let body = String::from_utf8(request.body.expect("a body")).expect("text");
    assert_eq!(
        body,
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\na\"b\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"f.txt\"\r\n\
             Content-Type: text/plain\r\n\r\nhi\r\n--{boundary}--\r\n"
        )
    );
}
