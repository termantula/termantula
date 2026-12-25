//! Addresses as scripts see them: `URL`, `URLSearchParams`, and `location`,
//! which asks the browser to go somewhere.

use dom::Document;
use termantula_script::{Level, PageRequest, Scripts};
use url::Url;

/// A page at <https://example.com/dir/page?q=1#top>, with its scripts'
/// engine, once `script` has run.
fn page(script: &str) -> (Document, Scripts) {
    let mut document = Document::parse_with_scripting("<p>Page</p>", true);
    let mut scripts = Scripts::new().expect("engine");
    let url = Url::parse("https://example.com/dir/page?q=1#top").expect("URL");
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

fn go(url: &str, replace: bool) -> PageRequest {
    PageRequest::Go {
        url: Url::parse(url).expect("URL"),
        replace,
    }
}

#[test]
fn urls_are_parsed_as_browsers_do() {
    let output = run(
        "const url = new URL('../other/Path name?a=1&b=two words#frag', 'https://user:pw@EXAMPLE.com:8080/dir/page');
         console.log(url.href);
         console.log(url.origin, url.protocol, url.username, url.password, url.host, url.hostname, url.port);
         console.log(url.pathname, url.search, url.hash, url.searchParams.get('b'));
         url.pathname = '/new';
         url.searchParams.append('c', 'x&y');
         url.hash = '';
         url.port = 'not a port';
         console.log(String(url), JSON.stringify({ url }));
         url.search = '?z=9';
         console.log([...url.searchParams].join(';'));
         console.log(URL.canParse('nope'), URL.parse('nope'), URL.canParse('/x', 'https://a.example'));
         try { new URL('/relative'); } catch (error) { console.log(error.name); }
         try { url.href = 'nope'; } catch (error) { console.log(error.name, url.hostname); }",
    );
    assert_eq!(
        output,
        [
            "https://user:pw@example.com:8080/other/Path%20name?a=1&b=two%20words#frag",
            "https://example.com:8080 https: user pw example.com:8080 example.com 8080",
            "/other/Path%20name ?a=1&b=two%20words #frag two words",
            "https://user:pw@example.com:8080/new?a=1&b=two+words&c=x%26y \
             {\"url\":\"https://user:pw@example.com:8080/new?a=1&b=two+words&c=x%26y\"}",
            "z,9",
            "false null true",
            "TypeError",
            "TypeError example.com"
        ]
    );
}

#[test]
fn search_params_keep_their_order() {
    let output = run(
        "const params = new URLSearchParams('?b=2&a=1&b=3&c=%20x+y');
         console.log(params.get('b'), params.getAll('b').join(), params.get('c'), params.size);
         params.set('b', 'new');
         params.delete('a');
         params.append('d', 'é&');
         console.log(params.toString(), params.has('b', 'new'), params.has('a'));
         params.sort();
         console.log([...params.keys()].join());
         console.log(new URLSearchParams({ x: 1, y: 'two' }).toString(),
             new URLSearchParams([['k', 'v']]).toString());",
    );
    assert_eq!(
        output,
        [
            "2 2,3  x y 4",
            "b=new&c=+x+y&d=%C3%A9%26 true false",
            "b,c,d",
            "x=1&y=two k=v"
        ]
    );
}

#[test]
fn location_reads_the_page_address() {
    let output = run(
        "console.log(location.href, location.origin, location.pathname,
             location.search, location.hash, String(location));
         console.log(window.location === location, document.location === location,
             document.URL, document.referrer === '');",
    );
    assert_eq!(
        output,
        [
            "https://example.com/dir/page?q=1#top https://example.com /dir/page ?q=1 #top \
             https://example.com/dir/page?q=1#top",
            "true true https://example.com/dir/page?q=1#top true"
        ]
    );
}

#[test]
fn setting_location_asks_the_browser_to_go() {
    let (_, mut scripts) = page(
        "location.href = 'next';
         location.assign('/a');
         location.replace('https://other.example/b');
         location = '?q=2';
         location.hash = 'section';
         location.pathname = '/p';
         location.reload();
         location.href = 'javascript:alert(1)';
         try { location.href = 'http://[bad'; } catch (error) { console.log(error.name); }
         console.log(location.href);",
    );
    // The page stays where it is until the browser takes it away.
    assert_eq!(
        console(&mut scripts),
        ["SyntaxError", "https://example.com/dir/page?q=1#top"]
    );
    assert_eq!(
        scripts.take_page_requests(),
        [
            go("https://example.com/dir/next", false),
            go("https://example.com/a", false),
            go("https://other.example/b", true),
            go("https://example.com/dir/page?q=2", false),
            go("https://example.com/dir/page?q=1#section", false),
            go("https://example.com/p?q=1#top", false),
            PageRequest::Reload,
        ]
    );
}

#[test]
fn moving_within_the_page_fires_hashchange() {
    let (mut document, mut scripts) = page(
        "window.addEventListener('hashchange', (event) => console.log(
             event instanceof HashChangeEvent, event.oldURL, event.newURL, location.hash));
         window.onhashchange = () => console.log('handler');",
    );
    let url = Url::parse("https://example.com/dir/page?q=1#history").expect("URL");
    scripts.moved_within(&url, None, &mut document);
    assert_eq!(
        console(&mut scripts),
        [
            "true https://example.com/dir/page?q=1#top https://example.com/dir/page?q=1#history #history",
            "handler"
        ]
    );
    // The same `#fragment` again is no hashchange.
    scripts.moved_within(&url, None, &mut document);
    assert_eq!(console(&mut scripts), Vec::<String>::new());
}

#[test]
fn document_cookie_reads_and_sets_the_browsers_cookies() {
    let client = net::Client::new().expect("client");
    let url = Url::parse("https://example.com/dir/page?q=1#top").expect("URL");
    client.cookies().set_from_script(&url, "theme=dark; Path=/");

    let mut document = Document::parse_with_scripting("<p>Page</p>", true);
    let mut scripts = Scripts::new().expect("engine");
    scripts.set_url(&url, &url);
    scripts.set_cookies(client.cookies());
    let _ = scripts.run(
        "console.log(document.cookie);
         document.cookie = 'lang=en; Path=/';
         document.cookie = 'theme=light; Path=/';
         console.log(document.cookie);",
        "test.js",
        &mut document,
    );
    assert_eq!(
        console(&mut scripts),
        ["theme=dark", "lang=en; theme=light"]
    );
    // The browser has them too, for the next request.
    assert_eq!(client.cookies().for_script(&url), "lang=en; theme=light");
}

#[test]
fn without_the_browsers_cookies_document_cookie_is_empty() {
    let output = run("document.cookie = 'a=1'; console.log(JSON.stringify(document.cookie));");
    assert_eq!(output, ["\"\""]);
}
