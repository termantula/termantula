use super::*;
use crate::fetching::PARALLEL_FETCHES;

/// The page painted `columns` wide, as rows of text.
fn lines(page: &Page, columns: usize) -> Vec<String> {
    paint::Grid::new(&page.paint(columns)).lines()
}

fn url(address: &str) -> Url {
    Url::parse(address).expect("valid test URL")
}

#[test]
fn titles() {
    let title = |html: &str| {
        Page::from_html(html, url("https://example.com/"), Viewport::default()).title()
    };
    assert_eq!(
        title("<title>\n  Tarantula -\tWikipedia </title><title>Second</title>"),
        Some("Tarantula - Wikipedia".to_string())
    );
    assert_eq!(title("<title>  </title>"), None);
    assert_eq!(title("<p>No title</p>"), None);
    assert_eq!(
        title("<svg><title>A picture</title></svg><title>Page</title>"),
        Some("Page".to_string()),
        "an SVG title is not the page's"
    );
    // Without control characters, which a terminal showing the title
    // would act on.
    assert_eq!(
        title("<title>A&#27;]0;evil&#7; title&#27;[2J</title>"),
        Some("A]0;evil title[2J".to_string())
    );
}

fn allowed(page: &str, resource: &str) -> bool {
    may_load(&url(page), &url(resource))
}

#[test]
fn web_pages_cannot_load_local_files() {
    assert!(allowed(
        "https://example.com/",
        "https://cdn.example.com/a.css"
    ));
    assert!(allowed("https://example.com/", "http://example.com/a.css"));
    assert!(!allowed("https://example.com/", "file:///etc/passwd"));
    assert!(!allowed("http://example.com/", "file:///home/me/a.css"));
    assert!(allowed(
        "file:///home/me/page.html",
        "file:///home/me/a.css"
    ));
    assert!(allowed(
        "file:///home/me/page.html",
        "https://example.com/a.css"
    ));
    assert!(!allowed("https://example.com/", "ftp://example.com/a.css"));
    assert!(!allowed("https://example.com/", "data:text/css,p{}"));
}

#[test]
fn images_may_come_from_data_urls() {
    let page = url("https://example.com/");
    assert!(may_load_image(
        &page,
        &url("data:image/png;base64,iVBORw==")
    ));
    assert!(may_load_image(&page, &url("https://example.com/a.png")));
    assert!(!may_load_image(&page, &url("file:///home/me/a.png")));
}

/// A page whose linked stylesheets are "fetched" from a list, recording
/// which URLs were asked for.
fn page_with_sheets(html: &str, page_url: &str, sheets: &[(&str, &str)]) -> (Page, Vec<String>) {
    let requested = std::sync::Mutex::new(Vec::new());
    let page = Page::new(html, url(page_url), Viewport::default(), None, |link| {
        requested
            .lock()
            .expect("not poisoned")
            .push(link.to_string());
        sheets
            .iter()
            .find(|(address, _)| *address == link.as_str())
            .map(|(_, css)| css.to_string())
            .ok_or_else(|| "not found".to_string())
    });
    // Stylesheets are fetched in parallel, so in no particular order.
    let mut requested = requested.into_inner().expect("not poisoned");
    requested.sort();
    (page, requested)
}

#[test]
fn linked_stylesheets_apply_in_document_order() {
    let (page, requested) = page_with_sheets(
        "<link rel=stylesheet href=a.css><style>p { display: inline }</style>\
             <link rel=stylesheet href=/b.css><ul><p>x</p></ul>",
        "https://example.com/dir/page.html",
        &[
            ("https://example.com/dir/a.css", "p { display: none }"),
            ("https://example.com/b.css", "p { display: list-item }"),
        ],
    );
    assert_eq!(
        requested,
        ["https://example.com/b.css", "https://example.com/dir/a.css"]
    );
    assert_eq!(lines(&page, 80), ["   * x"], "b.css comes last, so it wins");
    assert!(page.warnings.is_empty());
}

#[test]
fn imported_stylesheets_come_before_the_rules_importing_them() {
    let (page, requested) = page_with_sheets(
        "<link rel=stylesheet href=css/main.css>\
             <style>@import 'only-print.css' print;</style>\
             <ul><p>x</p><p class=hide>y</p></ul>",
        "https://example.com/page.html",
        &[
            (
                "https://example.com/css/main.css",
                "@import 'base.css'; p { display: list-item }",
            ),
            (
                "https://example.com/css/base.css",
                "@import url(deep/more.css); p { display: none } @import 'too-late.css';",
            ),
            (
                "https://example.com/css/deep/more.css",
                "@import '../main.css'; .hide { display: none !important }",
            ),
            (
                "https://example.com/only-print.css",
                "p { display: none !important }",
            ),
        ],
    );
    // Each is relative to the stylesheet importing it; one after a
    // rule isn't loaded, nor is one importing itself in the end.
    assert_eq!(
        requested,
        [
            "https://example.com/css/base.css",
            "https://example.com/css/deep/more.css",
            "https://example.com/css/main.css",
            "https://example.com/only-print.css",
        ]
    );
    assert_eq!(lines(&page, 80), ["   * x"]);
    assert_eq!(
        page.warnings,
        ["skipped stylesheet ../main.css: imported in a loop"]
    );
}

#[test]
fn stylesheets_are_fetched_at_the_same_time() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    let running = AtomicUsize::new(0);
    let most = AtomicUsize::new(0);
    let html: String = (0..10)
        .map(|n| format!("<link rel=stylesheet href={n}.css>"))
        .collect();
    let page = Page::new(
        &html,
        url("https://example.com/"),
        Viewport::default(),
        None,
        |_| {
            let now = running.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(50));
            running.fetch_sub(1, Ordering::SeqCst);
            Ok(String::new())
        },
    );
    assert!(page.warnings.is_empty());
    let most = most.into_inner();
    assert!(most > 1, "only {most} at a time");
    assert!(most <= PARALLEL_FETCHES, "{most} at a time");
}

#[test]
fn a_slow_stylesheet_keeps_its_place_in_the_cascade() {
    use std::time::Duration;

    // a.css arrives last but comes first, so b.css still wins.
    let page = Page::new(
        "<link rel=stylesheet href=a.css><link rel=stylesheet href=b.css><ul><p>x</p></ul>",
        url("https://example.com/"),
        Viewport::default(),
        None,
        |link| {
            if link.path() == "/a.css" {
                std::thread::sleep(Duration::from_millis(100));
                Ok("p { display: none }".to_string())
            } else {
                Ok("p { display: list-item }".to_string())
            }
        },
    );
    assert_eq!(lines(&page, 80), ["   * x"]);
}

#[test]
fn fetch_all_keeps_the_order_of_its_urls() {
    let urls: Vec<Url> = (0..20)
        .map(|n| url(&format!("https://example.com/{n}")))
        .collect();
    let results = fetch_all(&urls, &|url: &Url| url.path().to_string());
    let expected: Vec<Option<String>> = (0..20).map(|n| Some(format!("/{n}"))).collect();
    assert_eq!(results, expected);
    assert!(fetch_all(&[], &|url: &Url| url.to_string()).is_empty());
}

#[test]
fn stylesheet_links_resolve_against_base_href() {
    let (_, requested) = page_with_sheets(
        "<base href=https://cdn.example.org/assets/><link rel=stylesheet href=site.css>",
        "https://example.com/page.html",
        &[],
    );
    assert_eq!(requested, ["https://cdn.example.org/assets/site.css"]);
}

#[test]
fn missing_and_forbidden_stylesheets_are_skipped_with_a_warning() {
    let (page, requested) = page_with_sheets(
        "<link rel=stylesheet href=missing.css>\
             <link rel=stylesheet href=file:///etc/passwd><p>still shown</p>",
        "https://example.com/",
        &[],
    );
    assert_eq!(
        requested,
        ["https://example.com/missing.css"],
        "file: is never fetched"
    );
    assert_eq!(lines(&page, 80), ["still shown"]);
    assert_eq!(
        page.warnings,
        [
            "skipped stylesheet missing.css: not found",
            "skipped stylesheet file:///etc/passwd: file stylesheets are not allowed on this page",
        ]
    );
}

/// The form control that is target `index` (links and controls
/// counted together) of `page`.
fn control(page: &Page, index: usize) -> NodeId {
    match page.paint(80).links[index].target {
        paint::Target::Control(node) => node,
        paint::Target::Url { .. } => panic!("target {index} is a link"),
    }
}

#[test]
fn checking_a_box_restyles_the_page() {
    // A menu opened by a checkbox, with no JavaScript, as on Wikipedia.
    let mut page = Page::from_html(
        "<style>.menu { display: none } :checked ~ .menu { display: block }</style>\
             <input type=checkbox> Menu<div class=menu>Opened</div>",
        url("https://example.com/"),
        Viewport::default(),
    );
    assert_eq!(lines(&page, 80), ["[ ] Menu"]);
    let checkbox = control(&page, 0);
    page.set_checked(checkbox, true);
    assert_eq!(lines(&page, 80), ["[x] Menu", "Opened"]);
}

#[test]
fn a_dropdown_hidden_with_visibility_opens_when_checked() {
    // As Wikipedia's dropdowns: hidden with `visibility` (and a height
    // of 0, which we don't read), shown when their checkbox is checked.
    let mut page = Page::from_html(
        "<style>.menu { visibility: hidden; height: 0 } \
             :checked ~ .menu { visibility: visible; height: auto }</style>\
             <div style='display: flex; align-items: center'><h1>Title</h1>\
             <div><input type=checkbox> Languages<ul class=menu><li>English<li>Français\
             </ul></div></div>",
        url("https://example.com/"),
        Viewport::default(),
    );
    assert_eq!(lines(&page, 40), ["Title[ ] Languages"]);
    let checkbox = control(&page, 0);
    page.set_checked(checkbox, true);
    assert_eq!(
        lines(&page, 40),
        [
            "     [x] Languages",
            "",
            "Title   * English",
            "        * Français"
        ]
    );
}

#[test]
fn images_are_shown_once_loaded() {
    let mut page = Page::from_html(
        "<base href=https://img.example.com/pics/>\
             <p>A <img src=spider.png alt=Spider> and \
             <img src=icon.png width=16 height=16 alt=Icon>.</p>\
             <img src=spider.png alt=Again><img src=hidden.png style='display: none'>",
        url("https://example.com/"),
        Viewport::default(),
    );
    // Not shown at first: their alt text, as in `--dump`.
    assert_eq!(lines(&page, 40), ["A Spider and Icon.", "", "Again"]);
    let images = |page: &Page| -> Vec<(CellRectParts, String)> {
        page.paint(40)
            .items
            .into_iter()
            .filter_map(|item| match item {
                paint::Item::Image { area, url } => {
                    Some(((area.row, area.column, area.width, area.height), url))
                }
                _ => None,
            })
            .collect()
    };
    assert!(images(&page).is_empty());

    page.set_images_shown(true);
    // Each image to fetch once, in order; the hidden one isn't.
    let sources: Vec<String> = page.image_sources().iter().map(Url::to_string).collect();
    assert_eq!(
        sources,
        [
            "https://img.example.com/pics/spider.png",
            "https://img.example.com/pics/icon.png"
        ]
    );
    // The icon's size is known: it has room in the line. The others
    // are their alt text until they load.
    assert_eq!(lines(&page, 40), ["A Spider and   .", "", "Again"]);
    assert_eq!(
        images(&page),
        [(
            (0, 13, 2, 1),
            "https://img.example.com/pics/icon.png".to_string()
        )]
    );

    let spider = url("https://img.example.com/pics/spider.png");
    assert!(page.image_loaded(&spider, 80, 32));
    assert_eq!(images(&page).len(), 3);
    assert_eq!(images(&page)[0].0, (1, 0, 10, 2));
    // Told again: nothing changes.
    assert!(!page.image_loaded(&spider, 80, 32));
}

#[test]
fn an_image_that_fails_to_load_is_its_alt_text() {
    let mut page = Page::from_html(
        "<p>Before <img src=a.png width=160 height=32 alt=Broken> after",
        url("https://example.com/"),
        Viewport::default(),
    );
    page.set_images_shown(true);
    assert_eq!(lines(&page, 40), ["Before", "", "", "after"]);
    let image = url("https://example.com/a.png");
    assert!(page.image_failed(&image));
    assert!(!page.image_failed(&image));
    assert_eq!(lines(&page, 40), ["Before Broken after"]);
    // Loaded after all (say, on a reload): drawn.
    assert!(page.image_loaded(&image, 160, 32));
    assert_eq!(lines(&page, 40), ["Before", "", "", "after"]);
}

/// An image as wide as its container (`width: 100%`) doesn't make a
/// grid column wider once it loads: it is scaled down to fit, and the
/// text in the next column keeps its room, as in browsers.
#[test]
fn a_percentage_width_image_does_not_widen_its_grid_column() {
    let mut page = Page::from_html(
        "<style>body { margin: 0 }</style>\
             <div style='display: grid; grid-template-columns: repeat(4, 1fr); width: 400px'>\
               <div><div style='display: grid; grid-template-columns: 1fr'>\
                 <div><img src=a.png style='width: 100%'></div></div></div>\
               <div style='grid-column: 2 / span 3'>Text beside the picture</div>\
             </div>",
        url("https://example.com/"),
        Viewport::default(),
    );
    page.set_images_shown(true);
    assert!(page.image_loaded(&url("https://example.com/a.png"), 480, 270));
    // 100 pixels wide (a quarter of the grid), and 56 tall.
    let area = page
        .paint(100)
        .items
        .into_iter()
        .find_map(|item| match item {
            paint::Item::Image { area, .. } => Some(area),
            _ => None,
        })
        .expect("the image is drawn");
    assert_eq!((area.column, area.width, area.height), (0, 13, 4));
    assert_eq!(
        lines(&page, 100)[0],
        format!("{}Text beside the picture", " ".repeat(13))
    );
}

#[test]
fn an_image_at_the_top_of_the_page_is_not_cut_off() {
    // The blank rows above the first text are left out, but an image is
    // drawn in them.
    let mut page = Page::from_html(
        "<img src=a.png width=80 height=32><p>Text",
        url("https://example.com/"),
        Viewport::default(),
    );
    page.set_images_shown(true);
    assert_eq!(lines(&page, 40), ["", "", "", "Text"]);
    let rows: Vec<usize> = page
        .paint(40)
        .items
        .iter()
        .filter_map(|item| match item {
            paint::Item::Image { area, .. } => Some(area.row),
            _ => None,
        })
        .collect();
    assert_eq!(rows, [0]);
}

/// The default viewport, for a page whose scripts run.
fn scripted() -> Viewport {
    Viewport {
        scripting: true,
        ..Viewport::default()
    }
}

/// Images tell scripts when they have loaded: `complete`, the natural
/// size, and `load` or `error`, as a page waits for to take away a
/// placeholder.
#[test]
fn scripts_hear_when_images_load() {
    let mut page = Page::new(
        "<p id=p></p><img id=a src=a.png><img id=b src=b.png><img id=none>\
             <script>\
               const p = document.getElementById('p');\
               const [a, b, none] = ['a', 'b', 'none'].map((id) => document.getElementById(id));\
               const look = () => [a.complete, a.naturalWidth, a.naturalHeight, b.complete].join(' ');\
               p.textContent = look() + ' ' + none.complete;\
               a.addEventListener('load', () => p.textContent += ' / load ' + look());\
               b.onerror = () => p.textContent += ' / error ' + look();\
             </script>",
        url("https://example.com/"),
        scripted(),
        None,
        |_| Err("no stylesheets".to_string()),
    );
    page.set_images_shown(true);
    assert_eq!(lines(&page, 80)[0], "false 0 0 false true");
    assert!(page.image_loaded(&url("https://example.com/a.png"), 80, 32));
    assert!(page.image_failed(&url("https://example.com/b.png")));
    assert_eq!(
        lines(&page, 80)[0],
        "false 0 0 false true / load true 80 32 false / error true 80 32 true"
    );
    // Told again: the events don't fire again.
    assert!(!page.image_loaded(&url("https://example.com/a.png"), 80, 32));
    assert!(lines(&page, 80)[0].ends_with("/ error true 80 32 true"));
}

/// Scripts see the page styled as it is drawn: with its `<style>`
/// elements while it is parsed, and once it has loaded, with its
/// linked stylesheets too.
#[test]
fn scripts_see_the_linked_stylesheets_once_the_page_has_loaded() {
    let page = Page::new(
        "<link rel=stylesheet href=a.css><style>p { float: left }</style><p id=p></p>\
             <script>\
               const p = document.getElementById('p');\
               const look = () => getComputedStyle(p).float + ' ' + getComputedStyle(p).color;\
               p.textContent = look();\
               addEventListener('load', () => p.textContent += ' / ' + look());\
             </script>",
        url("https://example.com/page"),
        scripted(),
        None,
        |_| Ok("p { color: #f00 }".to_string()),
    );
    assert_eq!(
        lines(&page, 80),
        ["left rgb(0, 0, 0) / left rgb(255, 0, 0)"]
    );
}

#[test]
fn the_pages_scripts_run_in_order() {
    let page = Page::from_html(
        "<script>var seen = ['head']</script>\
             <p>Text<script type=text/javascript>seen.push('body'); missing()</script>\
             <script type=module>console.log('a module')</script>\
             <script type=application/ld+json>{\"not\": \"run\"}</script>\
             <script src=elsewhere.js>console.log('has a src')</script>\
             <script TYPE=' Text/JavaScript '>console.log(seen.join(' '))</script>",
        url("https://example.com/"),
        scripted(),
    );
    let console: Vec<(Level, &str)> = page
        .console
        .iter()
        .map(|message| (message.level, message.first_line()))
        .collect();
    assert_eq!(
        console,
        [
            (Level::Error, "ReferenceError: missing is not defined"),
            (Level::Log, "head body"),
            // Modules wait for the page to be parsed.
            (Level::Log, "a module"),
        ]
    );
}

/// The first lines of the console's messages, without their levels.
fn console_texts(page: &Page) -> Vec<&str> {
    page.console
        .iter()
        .map(|message| message.first_line())
        .collect()
}

#[test]
fn custom_elements_the_parser_makes_are_upgraded_before_the_next_script() {
    let page = Page::from_html(
        "<style>:not(:defined) { display: none }</style>\
             <script>\
               customElements.define('greet-me', class extends HTMLElement {\
                 connectedCallback() { this.textContent = 'Hello, ' + this.getAttribute('name'); }\
               });\
             </script>\
             <greet-me name=you></greet-me><never-defined>Hidden</never-defined>\
             <script>\
               const greeting = document.querySelector('greet-me');\
               console.log(greeting.constructor === customElements.get('greet-me'));\
             </script>",
        url("https://example.com/"),
        scripted(),
    );
    assert_eq!(console_texts(&page), ["true"]);
    assert_eq!(lines(&page, 80), ["Hello, you"]);
}

#[test]
fn shadow_trees_are_drawn_in_place_of_their_hosts_children() {
    // One shadow tree from the page's HTML, one a script attaches, as
    // a component library's custom element does.
    let page = Page::from_html(
        "<style>p { display: none }</style>\
             <div><template shadowrootmode=open>\
               <style>div { display: block } p { display: inline }</style>\
               <div>Top</div><p>[<slot name=title>No title</slot>]</p>\
               <div><slot>Fallback</slot></div><p>[<slot name=nothing>Empty</slot>]</p>\
             </template><b slot=title>Title</b><i>Body</i> text<u slot=x>Not shown</u></div>\
             <x-greeting>Reader</x-greeting>\
             <script>\
               customElements.define('x-greeting', class extends HTMLElement {\
                 constructor() {\
                   super();\
                   this.attachShadow({ mode: 'closed' }).innerHTML =\
                     '<style>:host { display: block }</style>Hello, <slot></slot>!';\
                 }\
               });\
             </script>",
        url("https://example.com/"),
        scripted(),
    );
    assert_eq!(
        lines(&page, 80),
        ["Top", "[Title]", "Body text", "[Empty]", "Hello, Reader!"]
    );
}

#[test]
fn rules_scripts_put_in_stylesheets_style_the_page() {
    // As CSS-in-JS libraries do: a <style> of their own, filled with
    // insertRule, while the page loads and after.
    let page = Page::new(
        "<link rel=stylesheet href=a.css>\
             <p id=a>Shown</p><p id=b>Hidden now</p><p id=c>Hidden once loaded</p>\
             <script>\
               const style = document.createElement('style');\
               document.head.append(style);\
               style.sheet.insertRule('#b { display: none }');\
               addEventListener('load', () => {\
                 style.sheet.insertRule('#c { display: none }');\
                 const linked = document.styleSheets[0];\
                 console.log(document.styleSheets.length, linked.cssRules[0].cssText);\
               });\
             </script>",
        url("https://example.com/page"),
        scripted(),
        None,
        |_| Ok("p { margin: 0 }".to_string()),
    );
    assert_eq!(lines(&page, 80), ["Shown"]);
    assert_eq!(console_texts(&page), ["2 p { margin: 0 }"]);
}

#[test]
fn modules_run_once_the_page_is_parsed() {
    let page = Page::new(
        "<script>var seen = []</script>\
             <script type=module>\
               let mine = 1;\
               seen.push(`inline module, current script ${document.currentScript}, this ${this}`);\
             </script>\
             <script type=module src=m.js onload=\"seen.push('loaded')\"></script>\
             <script nomodule>seen.push('nomodule')</script>\
             <script>\
               seen.push('classic');\
               addEventListener('DOMContentLoaded', () => console.log(seen.join('; ')));\
               addEventListener('load', () => console.log(typeof mine));\
             </script>\
             <p>Text</p>",
        url("https://example.com/page"),
        scripted(),
        None,
        |_| Ok("seen.push(`file module, ${document.readyState}`)".to_string()),
    );
    assert_eq!(
        console_texts(&page),
        [
            "classic; inline module, current script null, this undefined; \
                 file module, interactive; loaded",
            // A module's declarations are its own.
            "undefined",
        ]
    );
}

#[test]
fn a_module_that_fails_is_reported_once() {
    let page = Page::from_html(
        "<script type=module>throw new Error('broken')</script>\
             <script type=module>import { x } from './x.js'; console.log('imported')</script>\
             <script type=module>undeclared = 1</script>",
        url("https://example.com/"),
        scripted(),
    );
    let texts = console_texts(&page);
    assert_eq!(texts.len(), 3, "{texts:?}");
    assert_eq!(texts[0], "Error: broken");
    // A page made from text has no client to fetch what modules import.
    assert!(texts[1].contains("x.js"), "{texts:?}");
    // Modules are strict.
    assert!(texts[2].starts_with("ReferenceError"), "{texts:?}");
}

#[test]
fn a_script_changes_what_the_page_shows() {
    let page = Page::from_html(
        "<style>.gone { display: none }</style>\
             <p id=old>Old text</p><p id=hide>Hidden soon</p>\
             <script>\
               document.getElementById('old').textContent = 'New text';\
               document.getElementById('hide').classList.add('gone');\
               const added = document.createElement('h1');\
               added.append('Added by a script');\
               document.body.prepend(added);\
             </script>",
        url("https://example.com/"),
        scripted(),
    );
    assert!(page.console.is_empty(), "{:?}", page.console);
    let text = page.paint(80).dump();
    assert!(text.contains("New text"), "{text}");
    assert!(!text.contains("Old text"), "{text}");
    assert!(!text.contains("Hidden soon"), "{text}");
    // A new element is styled too: a heading, above the rest.
    let added = text.find("Added by a script").expect("the new heading");
    assert!(added < text.find("New text").expect("the changed text"));
}

#[test]
fn clicks_reach_the_pages_listeners() {
    let html = "<p id=count>0 clicks</p><a href=/next id=link>Next</a>\
                    <script>\
                      let clicks = 0;\
                      addEventListener('load', () => document.title = 'Loaded');\
                      document.getElementById('link').addEventListener('click', (e) => {\
                        clicks++;\
                        document.getElementById('count').textContent = clicks + ' clicks';\
                        if (clicks > 1) e.preventDefault();\
                      });\
                    </script>";
    let mut page = Page::from_html(html, url("https://example.com/"), scripted());
    assert_eq!(page.title().as_deref(), Some("Loaded"));
    let link = page.document.element_by_id("link").expect("the link");
    let clicked = page.click(link);
    assert_eq!(
        clicked,
        Clicked {
            go_on: true,
            changed: true
        }
    );
    assert!(page.paint(80).dump().contains("1 clicks"));
    assert_eq!(
        page.click(link),
        Clicked {
            go_on: false,
            changed: true
        }
    );
    assert!(page.paint(80).dump().contains("2 clicks"));

    // Without scripts, a click just goes on.
    let mut page = Page::from_html(html, url("https://example.com/"), Viewport::default());
    let link = page.document.element_by_id("link").expect("the link");
    assert_eq!(
        page.click(link),
        Clicked {
            go_on: true,
            changed: false
        }
    );
}

#[test]
fn changing_fields_tells_the_pages_scripts() {
    let html = "<input id=name><select id=size><option>S<option>M</select>\
                    <input type=checkbox id=agree><p id=out>Nothing yet</p>\
                    <script>\
                      const out = document.getElementById('out');\
                      const show = (e) => out.textContent = e.type + ' ' + e.target.id + ' ' +\
                        (e.target.type === 'checkbox' ? e.target.checked : e.target.value);\
                      document.addEventListener('change', show);\
                    </script>";
    let mut page = Page::from_html(html, url("https://example.com/"), scripted());
    let id = |page: &Page, id: &str| page.document.element_by_id(id).expect("element");
    let name = id(&page, "name");
    page.set_value(name, "Ada");
    assert!(page.paint(80).dump().contains("change name Ada"));

    let size = id(&page, "size");
    let medium = page.document.select_options(size)[1].node;
    page.choose_option(size, medium);
    assert!(page.paint(80).dump().contains("change size M"));

    let agree = id(&page, "agree");
    assert_eq!(
        page.click(agree),
        Clicked {
            go_on: true,
            changed: true
        }
    );
    assert!(page.document.checked(agree));
    assert!(page.paint(80).dump().contains("change agree true"));

    // Without scripts, a click checks it all the same.
    let mut page = Page::from_html(html, url("https://example.com/"), Viewport::default());
    let agree = id(&page, "agree");
    assert_eq!(
        page.click(agree),
        Clicked {
            go_on: true,
            changed: true
        }
    );
    assert!(page.document.checked(agree));
}

#[test]
fn timers_change_the_page() {
    let html = "<p id=status>Waiting</p>\
                    <script>\
                      const status = document.getElementById('status');\
                      setTimeout(() => status.textContent = 'One second on', 1000);\
                      setTimeout(() => status.textContent = 'Ten seconds on', 10000);\
                    </script>";
    let mut page = Page::from_html(html, url("https://example.com/"), scripted());
    let wait = page.next_timer().expect("a timer");
    assert!(wait <= Duration::from_secs(1) && wait > Duration::from_millis(900));
    // Nothing is due yet.
    assert!(!page.run_timers());
    page.settle(Duration::from_secs(2), &Client::new().expect("client"));
    assert!(page.paint(80).dump().contains("One second on"));
    page.settle(Duration::from_secs(10), &Client::new().expect("client"));
    assert!(page.paint(80).dump().contains("Ten seconds on"));
    assert_eq!(page.next_timer(), None);

    let mut page = Page::from_html(html, url("https://example.com/"), Viewport::default());
    assert_eq!(page.next_timer(), None);
}

#[test]
fn noscript_is_shown_only_without_scripts() {
    let html = "<style>@media (scripting) { .plain { display: none } }</style>\
                    <noscript>Turn on JavaScript</noscript><p class=plain>Plain version</p><p>Text";
    let page = Page::from_html(html, url("https://example.com/"), Viewport::default());
    assert!(!page.scripting());
    let text = page.paint(80).dump();
    assert!(text.contains("Turn on JavaScript"), "{text}");
    assert!(text.contains("Plain version"), "{text}");

    // A page with scripts, even with none to run.
    let mut page = Page::from_html(html, url("https://example.com/"), scripted());
    assert!(page.scripting());
    // Resizing keeps that, whatever the new viewport says.
    page.resize(viewport_for_cells(100, 30));
    assert!(page.scripting());
    let text = page.paint(100).dump();
    assert!(!text.contains("Turn on JavaScript"), "{text}");
    assert!(!text.contains("Plain version"), "{text}");
    assert!(text.contains("Text"), "{text}");
}

#[test]
fn scripts_requests_wait_for_the_viewer() {
    let html = "<base href=/api/><p id=out>Loading</p>\
                    <script>\
                      fetch('items').then((r) => r.text()).then((text) => {\
                        document.getElementById('out').textContent = text;\
                        fetch('more');\
                      });\
                    </script>";
    let mut page = Page::from_html(html, url("https://example.com/page"), scripted());
    let fetches = page.take_fetches();
    assert_eq!(fetches.len(), 1);
    let request = &fetches[0].request;
    // Resolved against the base URL; from the page's own address.
    assert_eq!(request.url.as_str(), "https://example.com/api/items");
    assert_eq!(request.page.as_str(), "https://example.com/page");
    assert!(page.take_fetches().is_empty());

    let answer = net::Response {
        kind: net::ResponseType::Basic,
        url: request.url.clone(),
        redirected: false,
        status: 200,
        status_text: "OK".to_string(),
        headers: Vec::new(),
        body: b"Three spiders".to_vec(),
    };
    assert!(page.fetched(fetches[0].id, Ok(answer)));
    assert!(page.paint(80).dump().contains("Three spiders"));
    assert_eq!(page.take_fetches().len(), 1, "the request it made then");

    // A failure is on the console.
    let other = Page::from_html("<p>x", url("https://example.com/"), Viewport::default());
    assert_ne!(other.id(), page.id());
    let id = page.take_fetches().first().map_or(0, |fetch| fetch.id);
    let error = FetchError::Blocked {
        url: "https://example.com/api/more".to_string(),
        reason: "no".to_string(),
    };
    page.fetched(id, Err(error));
    assert!(
        page.console
            .iter()
            .any(|message| message.text.contains("was blocked: no"))
    );
}

#[test]
fn dumps_answer_requests_as_they_settle() {
    use std::io::{BufRead, BufReader, Write};
    // A server on this machine, answering each request with the path
    // it was asked for.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    thread::spawn(move || {
        for stream in listener.incoming().take(2) {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            let path = line.split(' ').nth(1).unwrap_or_default().to_string();
            let mut header = String::new();
            while reader.read_line(&mut header).unwrap_or(0) > 2 {
                header.clear();
            }
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{path}",
                path.len()
            );
        }
    });
    // A request after a timer, and one after the answer to another.
    let html = "<p id=a>-</p><p id=b>-</p>\
                    <script>\
                      const show = (id) => (text) => document.getElementById(id).textContent = text;\
                      setTimeout(() => fetch('/first').then((r) => r.text()).then((text) => {\
                        show('a')(text);\
                        return fetch('/second').then((r) => r.text()).then(show('b'));\
                      }), 500);\
                    </script>";
    let mut page = Page::from_html(html, url(&format!("{base}/page")), scripted());
    page.settle(Duration::from_secs(1), &Client::new().expect("client"));
    assert_eq!(lines(&page, 80), ["/first", "", "/second"]);
}

#[test]
fn scripts_run_as_the_parser_reaches_them() {
    let page = Page::from_html(
        "<head><script>console.log('head', document.body);</script></head>\
             <body><p>one</p>\
             <script id=s>\
               console.log(document.querySelectorAll('p').length, document.currentScript.id);\
               document.currentScript.after(document.createElement('hr'));\
             </script>\
             <p>two</p>\
             <script>console.log(document.querySelectorAll('p, hr').length, document.readyState);</script>",
        url("https://example.com/"),
        scripted(),
    );
    let console: Vec<&str> = page
        .console
        .iter()
        .map(|message| message.text.as_str())
        .collect();
    assert_eq!(console, ["head null", "1 s", "3 loading"]);
}

#[test]
fn styles_scripts_add_as_the_page_loads_are_used() {
    let page = Page::from_html(
        "<script>\
               const style = document.createElement('style');\
               style.textContent = 'p { display: none }';\
               document.head.append(style);\
             </script><p>hidden</p><div>shown</div>",
        url("https://example.com/"),
        scripted(),
    );
    assert_eq!(lines(&page, 80), ["shown"]);
}

/// A page at <https://example.com/dir/> whose scripts run, fetching
/// linked files from `files` (address, delay in ms, text): what its
/// console was told, and its warnings.
fn console_with_files(html: &str, files: &[(&str, u64, &str)]) -> (Vec<String>, Vec<String>) {
    let page = Page::new(
        html,
        url("https://example.com/dir/"),
        scripted(),
        None,
        |link| {
            let (_, delay, text) = files
                .iter()
                .find(|(address, _, _)| *address == link.as_str())
                .ok_or_else(|| "not found".to_string())?;
            thread::sleep(Duration::from_millis(*delay));
            Ok(text.to_string())
        },
    );
    let console = page
        .console
        .iter()
        .map(|message| message.text.clone())
        .collect();
    (console, page.warnings)
}

#[test]
fn the_parser_waits_for_scripts_from_elsewhere() {
    let (console, warnings) = console_with_files(
        "<base href=/base/>\
             <script>console.log('inline 1')</script>\
             <script src=a.js onload=\"console.log('a loaded')\"></script>\
             <script src=missing.js onerror=\"console.log('missing failed')\"></script>\
             <script src=file:///etc/passwd onerror=\"console.log('file failed')\"></script>\
             <script>console.log('inline 2', document.querySelectorAll('p').length)</script>\
             <p>later</p>",
        &[(
            "https://example.com/base/a.js",
            50,
            "console.log('a', document.currentScript.getAttribute('src'), document.body);",
        )],
    );
    assert_eq!(
        console,
        [
            "inline 1",
            "a a.js null",
            "a loaded",
            "missing failed",
            "file failed",
            "inline 2 0"
        ]
    );
    assert_eq!(
        warnings,
        [
            "skipped script https://example.com/base/missing.js: not found",
            "skipped script file scripts are not allowed on this page"
        ]
    );
}

#[test]
fn deferred_scripts_run_in_order_once_the_page_is_parsed() {
    let (console, _) = console_with_files(
        "<script>\
               document.onreadystatechange = () => console.log('now', document.readyState);\
               document.addEventListener('DOMContentLoaded', () => console.log('DOMContentLoaded'));\
               addEventListener('load', () => console.log('load'));\
             </script>\
             <script defer src=slow.js></script>\
             <script defer src=quick.js></script>\
             <script defer>console.log('inline, so not deferred')</script>\
             <p>one</p><p>two</p>",
        &[
            (
                "https://example.com/dir/slow.js",
                100,
                "console.log('slow', document.querySelectorAll('p').length)",
            ),
            (
                "https://example.com/dir/quick.js",
                0,
                "console.log('quick', document.readyState)",
            ),
        ],
    );
    assert_eq!(
        console,
        [
            "inline, so not deferred",
            // The page is interactive before deferred scripts run,
            // as in browsers.
            "now interactive",
            "slow 2",
            "quick interactive",
            "DOMContentLoaded",
            "now complete",
            "load"
        ]
    );
}

#[test]
fn async_scripts_run_when_they_arrive_before_the_page_loads() {
    let (console, _) = console_with_files(
        "<script>\
               document.addEventListener('DOMContentLoaded', () => console.log('DOMContentLoaded'));\
               addEventListener('load', () => console.log('load'));\
             </script>\
             <script async defer src=late.js></script>\
             <script async src=soon.js></script>\
             <script src=blocking.js></script>\
             <script>console.log('after blocking')</script>",
        &[
            (
                "https://example.com/dir/late.js",
                300,
                "console.log('late', document.readyState)",
            ),
            ("https://example.com/dir/soon.js", 0, "console.log('soon')"),
            (
                "https://example.com/dir/blocking.js",
                100,
                "console.log('blocking')",
            ),
        ],
    );
    // soon.js arrives while the parser waits for blocking.js, so it
    // runs first; late.js (async wins over defer) arrives after the
    // page is parsed.
    assert_eq!(
        console,
        [
            "soon",
            "blocking",
            "after blocking",
            "DOMContentLoaded",
            "late interactive",
            "load"
        ]
    );
}

#[test]
fn scripts_hear_the_viewport_change() {
    let mut page = Page::from_html(
        "<p id=p></p><script>\
               const show = () => document.getElementById('p').textContent =\
                 innerWidth + (matchMedia('(min-width: 600px)').matches ? ' wide' : ' narrow');\
               show();\
               addEventListener('resize', show);\
             </script>",
        url("https://example.com/"),
        scripted(),
    );
    assert_eq!(lines(&page, 80), ["640 wide"]);
    page.resize(viewport_for_cells(40, 24));
    assert_eq!(lines(&page, 40), ["320 narrow"]);
}

#[test]
fn scripts_added_as_the_page_loads_run_before_it_has_loaded() {
    let (console, warnings) = console_with_files(
        "<script>\
               addEventListener('load', () => console.log('load'));\
               const add = (src, async) => {\
                 const s = document.createElement('script');\
                 s.src = src;\
                 s.async = async;\
                 document.head.append(s);\
               };\
               add('one.js', false);\
               add('two.js', false);\
               add('file:///etc/passwd', true);\
             </script>",
        &[
            (
                "https://example.com/dir/one.js",
                100,
                "console.log('one'); add('three.js', true);",
            ),
            ("https://example.com/dir/two.js", 0, "console.log('two')"),
            (
                "https://example.com/dir/three.js",
                0,
                "console.log('three')",
            ),
        ],
    );
    // two.js arrives first, but waits for one.js; one.js adds three.js.
    assert_eq!(
        console,
        [
            "could not load script file:///etc/passwd: file scripts are not allowed on this page",
            "one",
            "two",
            "three",
            "load"
        ]
    );
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn scripts_added_later_are_fetched_like_other_requests() {
    let mut page = Page::from_html(
        "<button id=b onclick=\"const s = document.createElement('script');\
               s.src = '/later.js'; document.body.append(s);\">Go</button>",
        url("https://example.com/"),
        scripted(),
    );
    let button = page.document.element_by_id("b").expect("button");
    page.click(button);
    let fetches = page.take_fetches();
    assert_eq!(fetches.len(), 1);
    assert_eq!(fetches[0].request.destination, net::Destination::Script);
    let answer = net::Response {
        kind: net::ResponseType::Basic,
        url: url("https://example.com/later.js"),
        redirected: false,
        status: 200,
        status_text: "OK".to_string(),
        headers: Vec::new(),
        body: b"document.body.append('Loaded')".to_vec(),
    };
    assert!(page.fetched(fetches[0].id, Ok(answer)));
    assert_eq!(lines(&page, 80), ["[Go]Loaded"]);
}

#[test]
fn document_write_puts_html_where_the_parser_waits() {
    let html = "<p>start</p>\
             <script>\
               document.write('<p id=w>written</p>');\
               console.log(document.getElementById('w').textContent);\
               document.write('<script>document.write(\"<p>nested</p>\")<\\/script><p>after nested</p>');\
               console.log('after writing');\
             </script>\
             <script src=a.js></script>\
             <script async src=late.js></script>\
             <p>end</p>";
    let (console, _) = console_with_files(
        html,
        &[
            (
                "https://example.com/dir/a.js",
                0,
                "document.writeln('<p>from a.js</p>')",
            ),
            (
                "https://example.com/dir/late.js",
                200,
                "document.write('<p>never</p>')",
            ),
        ],
    );
    assert_eq!(
        console,
        [
            "written",
            "after writing",
            "Failed to execute 'write' on 'Document': It isn't possible to write into a \
                 document from an asynchronously-loaded external script unless it is \
                 explicitly opened."
        ]
    );
    let page = Page::new(
        html,
        url("https://example.com/dir/"),
        scripted(),
        None,
        |link| match link.path() {
            "/dir/a.js" => Ok("document.writeln('<p>from a.js</p>')".to_string()),
            _ => Err("not here".to_string()),
        },
    );
    assert_eq!(
        lines(&page, 80),
        [
            "start",
            "",
            "written",
            "",
            "nested",
            "",
            "after nested",
            "",
            "from a.js",
            "",
            "end"
        ]
    );
}

#[test]
fn document_write_after_the_page_is_parsed_does_nothing_yet() {
    let page = Page::from_html(
        "<p>page</p><script>\
               document.addEventListener('DOMContentLoaded', () => document.write('gone'));\
             </script>",
        url("https://example.com/"),
        scripted(),
    );
    assert_eq!(lines(&page, 80), ["page"]);
    assert!(
        page.console[0]
            .text
            .contains("browsers would replace the page")
    );
}

#[test]
fn a_script_taken_out_of_the_document_does_not_run() {
    // The parser is still inside <div id=d> when the first script runs,
    // and the second script is put in that div, now out of the document.
    let page = Page::from_html(
        "<div id=d><script>document.getElementById('d').remove();</script>\
             <script>console.log('ran');</script></div>\
             <script>console.log('after');</script>",
        url("https://example.com/"),
        scripted(),
    );
    let console: Vec<&str> = page
        .console
        .iter()
        .map(|message| message.text.as_str())
        .collect();
    assert_eq!(console, ["after"]);
}

#[test]
fn scripts_share_the_browsers_cookies() {
    use std::io::{BufRead, BufReader, Write};
    // A server on this machine: the page sets a cookie, and `/next`
    // answers with the cookies it was sent.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    thread::spawn(move || {
        for stream in listener.incoming().take(2) {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            let mut cookie = String::new();
            let mut header = String::new();
            while reader.read_line(&mut header).unwrap_or(0) > 2 {
                if let Some(value) = header.strip_prefix("cookie: ") {
                    cookie = value.trim().to_string();
                }
                header.clear();
            }
            let (set, body) = if line.starts_with("GET /next") {
                ("", cookie)
            } else {
                (
                        "Set-Cookie: id=7; HttpOnly\r\nSet-Cookie: seen=1\r\n",
                        "<p id=p>-</p><script>\
                           const p = document.getElementById('p');\
                           p.textContent = document.cookie;\
                           document.cookie = 'lang=en';\
                           fetch('/next').then((r) => r.text()).then((t) => p.textContent += ' | ' + t);\
                         </script>"
                            .to_string(),
                    )
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\n{set}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    let client = Client::new().expect("client");
    let mut page = load(
        &client,
        &format!("{base}/page"),
        &Initiator::User,
        Viewport::default(),
        &JsSettings::new(true),
        &Storage::in_memory(),
    )
    .expect("page");
    page.settle(Duration::from_secs(1), &client);
    assert_eq!(lines(&page, 80), ["seen=1 | id=7; lang=en; seen=1"]);
}

/// Pages keep `localStorage` in their client's store, shared by every
/// tab, and `sessionStorage` in the store of the tab they are loaded
/// for.
#[test]
fn pages_keep_storage_in_the_browsers_and_their_tabs_stores() {
    let folder =
        std::env::temp_dir().join(format!("termantula-engine-storage-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("folder");
    let file = folder.join("page.html");
    std::fs::write(
        &file,
        "<p id=p></p><script>\
               const count = (store) => Number(store.n ?? 0);\
               document.getElementById('p').textContent =\
                 count(localStorage) + '/' + count(sessionStorage);\
               localStorage.n = count(localStorage) + 1;\
               sessionStorage.n = count(sessionStorage) + 1;\
             </script>",
    )
    .expect("page written");
    let client = Client::new().expect("client");
    let address = file.to_string_lossy().to_string();
    let visit = |session: &Storage| {
        let page = load(
            &client,
            &address,
            &Initiator::User,
            Viewport::default(),
            &JsSettings::new(true),
            session,
        )
        .expect("page");
        lines(&page, 80)
    };
    let tab = Storage::in_memory();
    assert_eq!(visit(&tab), ["0/0"]);
    assert_eq!(visit(&tab), ["1/1"]);
    assert_eq!(visit(&Storage::in_memory()), ["2/0"]);
    assert_eq!(
        client.local_storage().get("file://", "n").as_deref(),
        Some("3")
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn scripts_ask_to_go_elsewhere() {
    let mut page = Page::from_html(
        "<button id=b onclick=\"location.replace('/b')\">B</button>\
             <button id=r onclick='location.reload()'>R</button>\
             <script>location.href = 'a';</script>",
        url("https://example.com/dir/page"),
        scripted(),
    );
    assert_eq!(
        page.take_navigation(),
        Some(Navigation::Go {
            url: url("https://example.com/dir/a"),
            replace: false
        })
    );
    page.click(page.document.element_by_id("b").expect("button"));
    assert_eq!(
        page.take_navigation(),
        Some(Navigation::Go {
            url: url("https://example.com/b"),
            replace: true
        })
    );
    page.click(page.document.element_by_id("r").expect("button"));
    assert_eq!(page.take_navigation(), Some(Navigation::Reload));
    assert_eq!(page.take_navigation(), None);
}

#[test]
fn a_web_page_cannot_show_local_images() {
    let mut page = Page::from_html(
        "<img src=file:///etc/secret.png><img src=data:image/png;base64,AA><img src=b.png>",
        url("https://example.com/"),
        Viewport::default(),
    );
    page.set_images_shown(true);
    let sources: Vec<String> = page.image_sources().iter().map(Url::to_string).collect();
    // A `data:` URL carries its image, so it may be shown.
    assert_eq!(
        sources,
        ["data:image/png;base64,AA", "https://example.com/b.png"]
    );
}

/// A cell rectangle's row, column, width and height.
type CellRectParts = (usize, usize, usize, usize);

#[test]
fn a_label_stands_in_for_its_invisible_checkbox() {
    // As Wikipedia's menus: the checkbox is invisible, laid over its
    // label, so the label is what is selected to open the menu.
    let mut page = Page::from_html(
        "<style>#toggle { position: absolute; opacity: 0 } .menu { display: none } \
             :checked ~ .menu { display: block }</style>\
             <div><input type=checkbox id=toggle><label for=toggle>Languages</label>\
             <ul class=menu><li>English</ul></div><label>Shown <input type=checkbox></label>",
        url("https://example.com/"),
        Viewport::default(),
    );
    assert_eq!(lines(&page, 40), ["Languages", "Shown [ ]"]);
    // The label for the hidden checkbox is selectable, and stands for
    // it; the one with a checkbox on show is not.
    let checkbox = control(&page, 0);
    assert_eq!(page.paint(40).links.len(), 2);
    page.set_checked(checkbox, true);
    assert_eq!(
        lines(&page, 40),
        ["Languages", "", "   * English", "", "Shown [ ]"]
    );
}

#[test]
fn controls_show_their_values() {
    let mut page = Page::from_html(
        "<input value=old size=5><select><option>a<option>bb</select>\
             <form><input type=reset></form>",
        url("https://example.com/"),
        Viewport::default(),
    );
    let field = control(&page, 0);
    page.set_value(field, "new");
    let select = control(&page, 1);
    let option = page.document.select_options(select)[1].node;
    page.choose_option(select, option);
    assert_eq!(lines(&page, 80), ["[new  ][bb ▾]", "[Reset]"]);
}

#[test]
fn resizing_restyles_when_a_media_query_flips() {
    let (mut page, _) = page_with_sheets(
        "<link rel=stylesheet href=wide.css media='(min-width: 600px)'>\
             <style>@media (max-width: 400px) { .menu { display: none } }</style>\
             <p class=menu>menu</p><p class=extra>extra</p>",
        "https://example.com/",
        &[("https://example.com/wide.css", ".extra { display: none }")],
    );
    assert_eq!(lines(&page, 80), ["menu"], "640px wide");
    page.resize(viewport_for_cells(40, 24));
    assert_eq!(lines(&page, 40), ["extra"], "320px wide");
    page.resize(viewport_for_cells(60, 24));
    assert_eq!(
        lines(&page, 60),
        ["menu", "", "extra"],
        "480px wide: neither query matches"
    );
}

#[test]
fn a_dump_lets_a_timer_work_for_up_to_two_seconds() {
    // 300 ms of work: more than the 100 ms a dump's tasks once had.
    let html = "<p id=status>Waiting</p>\
                <script>setTimeout(() => {\
                  const end = performance.now() + 300; while (performance.now() < end) {}\
                  document.getElementById('status').textContent = 'Done';\
                }, 10)</script>";
    let mut page = Page::from_html(html, url("https://example.com/"), scripted());
    page.settle(Duration::from_secs(1), &Client::new().expect("client"));
    assert!(page.paint(80).dump().contains("Done"));
    assert!(page.console.is_empty(), "{:?}", page.console);
}

#[test]
fn a_dump_stops_a_page_that_keeps_working() {
    use std::time::Instant;
    // 100 runs of 200 ms each in the second the dump waits: 20 s of work.
    let html = "<script>setInterval(() => {\
                  const end = performance.now() + 200; while (performance.now() < end) {}\
                }, 10)</script>";
    let mut page = Page::from_html(html, url("https://example.com/"), scripted());
    let started = Instant::now();
    let budget = Duration::from_millis(500);
    page.settle_within(
        Duration::from_secs(1),
        &Client::new().expect("client"),
        budget,
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
}

/// Serves `files` (a path, its type and its body each) on this machine,
/// for `requests` requests, and gives its address.
fn serve(files: Vec<(&'static str, &'static str, String)>, requests: usize) -> String {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    thread::spawn(move || {
        for stream in listener.incoming().take(requests) {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            let path = line.split(' ').nth(1).unwrap_or_default().to_string();
            let mut header = String::new();
            while reader.read_line(&mut header).unwrap_or(0) > 2 {
                header.clear();
            }
            let (status, kind, body) = match files.iter().find(|(file, _, _)| *file == path) {
                Some((_, kind, body)) => ("200 OK", *kind, body.clone()),
                None => ("404 Not Found", "text/plain", String::new()),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    base
}

#[test]
fn modules_fetch_what_they_import() {
    // Another origin, which doesn't let other sites read its files.
    let other = serve(
        vec![(
            "/other.js",
            "text/javascript",
            "export const x = 1;".to_string(),
        )],
        1,
    );
    let page = format!(
        "<p id=out>-</p>\
         <script type=module>\
           import {{ word }} from './lib/word.js';\
           document.getElementById('out').textContent = word;\
           import('{other}/other.js').catch((error) => console.log(error.name));\
         </script>"
    );
    let base = serve(
        vec![
            ("/page", "text/html", page),
            (
                "/lib/word.js",
                "text/javascript",
                "export const word = 'imported';".to_string(),
            ),
        ],
        2,
    );
    let client = Client::new().expect("client");
    let page = load(
        &client,
        &format!("{base}/page"),
        &Initiator::User,
        scripted(),
        &JsSettings::new(true),
        &Storage::in_memory(),
    )
    .expect("page");
    assert_eq!(lines(&page, 80), ["imported"]);
    assert_eq!(console_texts(&page), ["TypeError"]);
}
