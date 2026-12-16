//! How the page looks, as scripts see it: `getComputedStyle`, and the
//! sizes and positions of elements, worked out from the page as the
//! browser draws it. The page is 640 pixels wide, as an 80-column
//! terminal is.

use dom::Document;
use termantula_script::{Level, Scripts};

/// The console's messages, errors marked `!`.
fn messages(scripts: &mut Scripts) -> Vec<String> {
    scripts
        .take_messages()
        .into_iter()
        .map(|message| match message.level {
            Level::Error => format!("!{}", message.first_line()),
            _ => message.text,
        })
        .collect()
}

/// What the console was told when `script` ran on `html`.
fn console(html: &str, script: &str) -> Vec<String> {
    let mut document = Document::parse_with_scripting(html, true);
    let mut scripts = Scripts::new().expect("engine");
    let _ = scripts.run(script, "test.js", &mut document);
    messages(&mut scripts)
}

#[test]
fn computed_styles_are_written_as_browsers_write_them() {
    assert_eq!(
        console(
            "<style>p { color: #00f; font-weight: bold; float: left }\
                    .x { background-color: rgba(255, 0, 0, 0.5) }</style>\
             <p id=p class=x>text <b id=b>bold</b></p>",
            "const style = getComputedStyle(document.getElementById('p'));
             console.log(style.color, style.backgroundColor, style['background-color'],
               style.getPropertyValue('font-weight'), style.cssFloat, style.display);
             // Inherited, from the paragraph.
             console.log(getComputedStyle(document.getElementById('b')).color);
             console.log(style instanceof CSSStyleDeclaration, style.length > 50,
               style.item(0), style[0], 'color' in style, 'fontSize' in style, style.fontSize);",
        ),
        [
            "rgb(0, 0, 255) rgba(255, 0, 0, 0.5) rgba(255, 0, 0, 0.5) 700 left block",
            "rgb(0, 0, 255)",
            "true true align-content align-content true false "
        ]
    );
}

#[test]
fn computed_styles_follow_changes_to_the_page() {
    assert_eq!(
        console(
            "<style>.hidden { display: none } .wide { width: 50% }</style><div id=d>x</div>",
            "const d = document.getElementById('d');
             const style = getComputedStyle(d);
             console.log(style.display, style.width);
             d.className = 'hidden wide';
             console.log(style.display, style.width);
             d.className = 'wide';
             console.log(style.display, style.width);
             d.style.display = 'inline';
             console.log(style.display, style.width);
             document.head.insertAdjacentHTML('beforeend', '<style>div { color: red }</style>');
             console.log(style.color);",
        ),
        [
            "block 640px",
            // Not shown: the computed value, as no box was made.
            "none 50%",
            "block 320px",
            // Inline boxes have no width of their own.
            "inline auto",
            "rgb(255, 0, 0)"
        ]
    );
}

#[test]
fn computed_styles_cant_be_changed_and_need_an_element() {
    assert_eq!(
        console(
            "<p id=p>x</p>",
            "const style = getComputedStyle(document.getElementById('p'));
             for (const change of [
               () => { style.color = 'red'; },
               () => style.setProperty('color', 'red'),
               () => getComputedStyle(document),
               () => getComputedStyle(),
             ]) {
               try { change(); console.log('changed'); } catch (e) { console.log(e.name); }
             }
             // Pseudo-elements have no boxes, so no values; elements not in
             // the page have no style.
             console.log(JSON.stringify(getComputedStyle(document.getElementById('p'), '::before').display));
             console.log(JSON.stringify(getComputedStyle(document.createElement('div')).display));",
        ),
        [
            "NoModificationAllowedError",
            "NoModificationAllowedError",
            "TypeError",
            "TypeError",
            "\"\"",
            "\"\""
        ]
    );
}

#[test]
fn elements_have_sizes_and_positions() {
    assert_eq!(
        console(
            "<style>body { margin: 0 } #c { width: 200px; padding: 0 20px }\
                    #wrap { position: relative; margin-left: 40px } #hidden { display: none }</style>\
             <div id=a>A</div><p id=b>B</p><div id=wrap><div id=c>C <span id=s>s</span></div></div>\
             <div id=hidden>H</div>",
            "const $ = (id) => document.getElementById(id);
             const show = (rect) => [rect.x, rect.y, rect.width, rect.height].join(',');
             console.log(show($('a').getBoundingClientRect()), $('a').offsetHeight, $('a').clientWidth);
             console.log($('b').offsetTop >= 16, $('b').offsetLeft, $('b').offsetParent === document.body);
             const c = $('c');
             console.log(c.offsetWidth, c.clientWidth, c.offsetParent.id, c.offsetLeft, c.offsetTop);
             console.log(show(c.getBoundingClientRect()).startsWith('40,'));
             console.log($('s').getClientRects().length, $('s').offsetHeight, $('s').clientWidth);
             const hidden = $('hidden');
             console.log(show(hidden.getBoundingClientRect()), hidden.offsetWidth,
               hidden.getClientRects().length, hidden.offsetParent);
             console.log(document.documentElement.clientWidth, innerWidth,
               document.documentElement.scrollHeight >= innerHeight, scrollY, pageYOffset);
             console.log(document.body.offsetParent, document.createElement('p').offsetWidth);",
        ),
        [
            "0,0,640,16 16 640",
            "true 0 true",
            "240 240 wrap 0 0",
            "true",
            "1 16 0",
            "0,0,0,0 0 0 null",
            "640 640 true 0 0",
            "null 0"
        ]
    );
}

#[test]
fn rectangles_are_dom_rects() {
    assert_eq!(
        console(
            "",
            "const rect = new DOMRect(10, 20, -5, 30);
             console.log(rect.left, rect.right, rect.top, rect.bottom);
             rect.x = 1;
             console.log(rect.x, JSON.stringify(rect));
             const fixed = DOMRectReadOnly.fromRect({ x: 1, width: 2 });
             fixed.x = 9;
             console.log(fixed.x, fixed.width, fixed instanceof DOMRectReadOnly, rect instanceof DOMRectReadOnly);",
        ),
        [
            "5 10 20 50",
            "1 {\"x\":1,\"y\":20,\"width\":-5,\"height\":30,\"top\":20,\"right\":1,\"bottom\":50,\"left\":-4}",
            "1 2 true true"
        ]
    );
}

/// Once the browser has loaded the page's stylesheets, scripts see the
/// page styled with them; and they see its images at their sizes, and the
/// viewport's width.
#[test]
fn scripts_see_what_the_browser_draws_the_page_with() {
    let mut document = Document::parse_with_scripting(
        "<style>p { color: green }</style><link id=l rel=stylesheet href=a.css>\
         <p id=p>x</p><img id=i src=a.png alt=A>",
        true,
    );
    let mut scripts = Scripts::new().expect("engine");
    let report = "{
                    const p = document.getElementById('p');
                    console.log(getComputedStyle(p).color, p.offsetWidth,
                      document.getElementById('i').offsetWidth);
                  }";
    let _ = scripts.run(report, "test.js", &mut document);
    // The linked stylesheet, as the browser would have loaded it.
    let link = document.element_by_id("l").expect("link");
    scripts.set_linked_stylesheets([(link, "p { color: red }".to_string())].into());
    let mut images = layout::Images {
        shown: true,
        ..layout::Images::default()
    };
    images.sizes.insert("a.png".to_string(), (100.0, 50.0));
    scripts.set_images(images);
    scripts.set_viewport(style::Viewport {
        width: 400.0,
        height: 200.0,
        scripting: true,
        print: false,
    });
    let _ = scripts.run(report, "test.js", &mut document);
    assert_eq!(
        messages(&mut scripts),
        // Until the images are shown, an image is its `alt` text, inline.
        ["rgb(0, 128, 0) 640 0", "rgb(255, 0, 0) 400 100"]
    );
}

#[test]
fn resize_observers_hear_of_sizes_as_they_change() {
    let mut document = Document::parse_with_scripting(
        "<div id=d style='width: 100px; padding: 8px 16px'>x</div><p id=p>p</p>",
        true,
    );
    let mut scripts = Scripts::new().expect("engine");
    let _ = scripts.run(
        "const d = document.getElementById('d');
         const observer = new ResizeObserver((entries, self) => {
             for (const entry of entries) {
                 const [border] = entry.borderBoxSize;
                 console.log(entry.target.id, self === observer, entry.contentRect.x,
                     entry.contentRect.width, border.inlineSize, entry.contentBoxSize[0].inlineSize);
             }
         });
         observer.observe(d);
         observer.observe(document.getElementById('p'), { box: 'border-box' });
         console.log('observing');",
        "test.js",
        &mut document,
    );
    assert_eq!(messages(&mut scripts), ["observing"]);
    // Each is reported once at first.
    scripts.run_timers(&mut document);
    assert_eq!(
        messages(&mut scripts),
        ["d true 16 100 132 100", "p true 0 640 640 640"]
    );
    // A change that changes no size is not reported; one that does is.
    let _ = scripts.run("d.title = 'same size';", "test.js", &mut document);
    scripts.run_timers(&mut document);
    assert_eq!(messages(&mut scripts), Vec::<String>::new());
    let _ = scripts.run(
        "d.style.width = '200px'; observer.unobserve(document.getElementById('p'));
         document.getElementById('p').style.width = '10px';",
        "test.js",
        &mut document,
    );
    scripts.run_timers(&mut document);
    assert_eq!(messages(&mut scripts), ["d true 16 200 232 200"]);
}

#[test]
fn a_resize_observer_that_keeps_resizing_is_stopped() {
    let mut document =
        Document::parse_with_scripting("<div id=d style='width: 10px'>x</div>", true);
    let mut scripts = Scripts::new().expect("engine");
    let _ = scripts.run(
        "let calls = 0;
         new ResizeObserver(([entry]) => {
             calls++;
             entry.target.style.width = entry.contentRect.width + 10 + 'px';
         }).observe(document.getElementById('d'));",
        "test.js",
        &mut document,
    );
    for _ in 0..40 {
        scripts.run_timers(&mut document);
    }
    assert_eq!(scripts.next_timer(), None, "nothing left to run");
    let _ = scripts.run("console.log(calls)", "test.js", &mut document);
    let console = messages(&mut scripts);
    assert_eq!(
        console,
        [
            "!Error: ResizeObserver loop completed with undelivered notifications.",
            "17"
        ]
    );
}
