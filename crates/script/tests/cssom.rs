//! The CSS object model: the page's stylesheets as objects that scripts
//! read and change.

use dom::Document;
use termantula_script::{Level, Scripts};
use url::Url;

/// What the console was told after `script` ran on `html`, a page at
/// <https://example.com/page> whose linked stylesheet `a.css` (if it links
/// it, with `id=l`) has loaded as `p { margin: 0 }`; errors marked `!`.
fn console_after(html: &str, script: &str) -> Vec<String> {
    let mut document = Document::parse_with_scripting(html, true);
    let mut scripts = Scripts::new().expect("engine");
    let url = Url::parse("https://example.com/page").expect("URL");
    scripts.set_url(&url, &url);
    if let Some(link) = document.element_by_id("l") {
        scripts.set_linked_stylesheets([(link, "p { margin: 0 }".to_string())].into());
    }
    let _ = scripts.run(script, "test.js", &mut document);
    scripts
        .take_messages()
        .into_iter()
        .map(|message| match message.level {
            Level::Error => format!("!{}", message.first_line()),
            _ => message.text,
        })
        .collect()
}

#[test]
fn the_page_lists_its_stylesheets() {
    let console = console_after(
        "<style id=s media=print>h1 { color: red }</style>\
         <link id=l rel=stylesheet href=a.css>\
         <link id=late rel=stylesheet href=b.css>",
        "const s = document.getElementById('s');
         const sheets = document.styleSheets;
         console.log(sheets.length, sheets[0] === s.sheet, s.sheet === s.sheet,
             sheets.item(1).ownerNode.id, sheets[0] instanceof CSSStyleSheet);
         console.log(s.sheet.href, sheets[1].href, s.sheet.type, s.sheet.media.mediaText);
         // A stylesheet that hasn't loaded has no sheet.
         console.log(document.getElementById('late').sheet);
         // Nor has a <style> out of the page.
         const loose = document.createElement('style');
         console.log(loose.sheet);
         document.head.append(loose);
         console.log(document.styleSheets.length, [...document.styleSheets].at(-1).ownerNode === loose);",
    );
    assert_eq!(
        console,
        [
            "2 true true l true",
            "null https://example.com/a.css text/css print",
            "null",
            "null",
            "3 true"
        ]
    );
}

#[test]
fn rules_are_listed_as_written() {
    let console = console_after(
        "<style id=s>h1, h2 { color: red } @media (min-width: 600px) { p { margin: 0 } }\
         @font-face { font-family: x }</style><link id=l rel=stylesheet href=a.css>",
        "const rules = document.getElementById('s').sheet.cssRules;
         console.log(rules.length, rules[0].type, rules[0].selectorText, rules[0].cssText);
         console.log(rules[1] instanceof CSSMediaRule, rules[1].conditionText, rules[2].type);
         console.log(rules[0].parentStyleSheet === document.getElementById('s').sheet);
         console.log(document.getElementById('l').sheet.cssRules[0].cssText);",
    );
    assert_eq!(
        console,
        [
            "3 1 h1, h2 h1, h2 { color: red }",
            "true (min-width: 600px) 5",
            "true",
            "p { margin: 0 }"
        ]
    );
}

#[test]
fn rules_scripts_insert_style_the_page() {
    let console = console_after(
        "<style id=s>p { color: red }</style><p id=p>Text</p>",
        "const sheet = document.getElementById('s').sheet;
         const p = document.getElementById('p');
         console.log(sheet.insertRule('#p { color: blue }', 1), getComputedStyle(p).color);
         console.log(sheet.insertRule('p { font-weight: bold }'), sheet.cssRules.length,
             sheet.cssRules[0].cssText);
         sheet.deleteRule(2);
         console.log(getComputedStyle(p).color, getComputedStyle(p).fontWeight);
         for (const [rule, at] of [['a {} b {}', 0], ['', 0], ['p {}', 9]]) {
           try {
             sheet.insertRule(rule, at);
           } catch (error) {
             console.log(error.name);
           }
         }
         try { sheet.deleteRule(5); } catch (error) { console.log(error.name); }",
    );
    assert_eq!(
        console,
        [
            "1 rgb(0, 0, 255)",
            "0 3 p { font-weight: bold }",
            "rgb(255, 0, 0) 700",
            "SyntaxError",
            "SyntaxError",
            "IndexSizeError",
            "IndexSizeError"
        ]
    );
}

#[test]
fn a_style_element_a_script_adds_and_fills_with_rules_is_used() {
    // As CSS-in-JS libraries such as Emotion do.
    let console = console_after(
        "<p id=p>Text</p>",
        "const style = document.createElement('style');
         document.head.appendChild(style);
         style.sheet.insertRule('.css-1 { display: none }', style.sheet.cssRules.length);
         const p = document.getElementById('p');
         p.className = 'css-1';
         console.log(getComputedStyle(p).display);
         // New text makes a new sheet from it, as in browsers.
         style.textContent = 'p { color: red }';
         console.log(getComputedStyle(p).display, style.sheet.cssRules.length);",
    );
    assert_eq!(console, ["none", "block 1"]);
}

#[test]
fn the_rules_of_a_stylesheet_from_another_site_are_hidden() {
    let console = console_after(
        "<link id=l rel=stylesheet href=https://cdn.example/a.css>",
        "const sheet = document.getElementById('l').sheet;
         console.log(sheet.href);
         try { sheet.cssRules; } catch (error) { console.log(error.name); }
         try { sheet.insertRule('p {}'); } catch (error) { console.log(error.name); }",
    );
    assert_eq!(
        console,
        [
            "https://cdn.example/a.css",
            "SecurityError",
            "SecurityError"
        ]
    );
}

#[test]
fn css_supports_answers_as_supports_rules_do() {
    let console = console_after(
        "<p>",
        "console.log(CSS.supports('display', 'grid'), CSS.supports('display', 'nonsense'));
         console.log(CSS.supports('(display: flex) and (not (display: nonsense))'));
         console.log(CSS.supports('display: flex'), CSS.supports('selector(a > b)'));
         console.log(CSS.supports('no-such-property: 1'), CSS.supports('not a condition'));",
    );
    assert_eq!(console, ["true false", "true", "true true", "false false"]);
}

#[test]
fn css_escape_makes_any_text_an_identifier() {
    let console = console_after(
        "<p>",
        r#"for (const text of ["plain-name_1", "1st", "-2x", "-", "a b.c#d", "\0", "\x01z", "é"]) {
               console.log(CSS.escape(text));
           }"#,
    );
    assert_eq!(
        console,
        [
            "plain-name_1",
            "\\31 st",
            "-\\32 x",
            "\\-",
            "a\\ b\\.c\\#d",
            "\u{FFFD}",
            "\\1 z",
            "é"
        ]
    );
}

#[test]
fn imported_rules_stay_when_a_script_changes_the_stylesheet() {
    let mut document = Document::parse_with_scripting(
        "<style id=s>@import 'x.css'; p { font-weight: bold }</style><p id=p>",
        true,
    );
    let mut scripts = Scripts::new().expect("engine");
    let owner = document.element_by_id("s").expect("style element");
    let imported = style::Stylesheet::parse("p { color: rgb(1, 2, 3) }");
    scripts.set_imported_stylesheets([(owner, [("x.css".to_string(), imported)].into())].into());
    let _ = scripts.run(
        "const p = document.getElementById('p');
         console.log(getComputedStyle(p).color);
         document.getElementById('s').sheet.insertRule('p { font-style: italic }', 2);
         const style = getComputedStyle(p);
         console.log(style.color, style.fontWeight, style.fontStyle);",
        "test.js",
        &mut document,
    );
    let console: Vec<String> = scripts
        .take_messages()
        .into_iter()
        .map(|message| message.text)
        .collect();
    assert_eq!(console, ["rgb(1, 2, 3)", "rgb(1, 2, 3) 700 italic"]);
}

#[test]
fn imports_loaded_later_keep_rules_scripts_added() {
    let mut document =
        Document::parse_with_scripting("<style id=s>@import 'x.css';</style><p id=p>", true);
    let mut scripts = Scripts::new().expect("engine");
    let owner = document.element_by_id("s").expect("style element");
    let _ = scripts.run(
        "document.getElementById('s').sheet.insertRule('p { font-weight: bold }', 1);",
        "test.js",
        &mut document,
    );
    let imported = style::Stylesheet::parse("p { color: rgb(1, 2, 3) }");
    scripts.set_imported_stylesheets([(owner, [("x.css".to_string(), imported)].into())].into());
    let _ = scripts.run(
        "const style = getComputedStyle(document.getElementById('p'));
         console.log(style.color, style.fontWeight);",
        "test.js",
        &mut document,
    );
    let console: Vec<String> = scripts
        .take_messages()
        .into_iter()
        .map(|message| message.text)
        .collect();
    assert_eq!(console, ["rgb(1, 2, 3) 700"]);
}
