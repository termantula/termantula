//! Tests for custom properties and `var()` in the cascade.

use dom::{Document, NodeId};
use termantula_style::{
    ComputedStyle, Display, Rgba, StyleSource, Stylesheet, Value, Viewport, compute_styles,
    style_sources,
};

/// The computed style of the element with each `id`, for a page whose
/// `<style>` elements are applied at the default viewport.
fn styles_of(html: &str, ids: &[&str]) -> Vec<ComputedStyle> {
    let document = Document::parse(html);
    let sheets: Vec<Stylesheet> = style_sources(&document)
        .into_iter()
        .filter_map(|source| match source {
            StyleSource::Inline { css, media } => Some(Stylesheet::parse_for_media(&css, &media)),
            StyleSource::Link { .. } => None,
        })
        .collect();
    let styles = compute_styles(&document, &sheets, &Viewport::default());
    ids.iter()
        .map(|id| {
            let node = find(&document, id);
            styles
                .get(node)
                .unwrap_or_else(|| panic!("{id:?} has no style"))
                .clone()
        })
        .collect()
}

fn find(document: &Document, wanted: &str) -> NodeId {
    let mut stack = vec![document.root()];
    while let Some(id) = stack.pop() {
        let node = document.node(id);
        if node
            .as_element()
            .is_some_and(|element| element.attribute("id") == Some(wanted))
        {
            return id;
        }
        stack.extend(node.children().iter().rev());
    }
    panic!("no element {wanted:?}");
}

fn rgb(red: u8, green: u8, blue: u8) -> Option<Rgba> {
    Some(Rgba {
        red,
        green,
        blue,
        alpha: 255,
    })
}

#[test]
fn custom_properties_parse_as_written() {
    let sheet = Stylesheet::parse(
        ":root { --Accent: #36c; --empty:; --odd: { a: b } !important; COLOR: var(--Accent) }",
    );
    let values: Vec<&Value> = sheet.rules[0]
        .declarations
        .iter()
        .map(|declaration| &declaration.value)
        .collect();
    let custom = |name: &str, css: &str| Value::Custom {
        name: name.to_string(),
        css: css.to_string(),
    };
    assert_eq!(
        *values[0],
        custom("--Accent", "#36c"),
        "names keep their case"
    );
    assert_eq!(*values[1], custom("--empty", ""));
    assert_eq!(*values[2], custom("--odd", "{ a: b }"));
    assert!(sheet.rules[0].declarations[2].important);
    assert!(matches!(
        values[3],
        Value::Unparsed { name, css, .. } if name == "color" && css == "var(--Accent)"
    ));
}

#[test]
fn unsupported_properties_with_var_are_still_skipped() {
    let sheet = Stylesheet::parse("p { margin-inline: var(--x); color: var(--y) }");
    assert_eq!(sheet.rules[0].declarations.len(), 1);
}

#[test]
fn variables_are_inherited_and_substituted() {
    let styles = styles_of(
        "<style>
           :root { --link: #3366cc; --pad: 0 }
           a { color: var(--link) }
           #inner { --link: rgb(10, 20, 30) }
           #rgb { color: rgb(var(--r), 0, var(--r)) ; --r: 255 }
         </style>
         <a id=outer>x</a><div id=inner><a id=nested>y</a></div><p id=rgb>z</p>",
        &["outer", "nested", "rgb"],
    );
    assert_eq!(styles[0].color, rgb(0x33, 0x66, 0xcc));
    assert_eq!(
        styles[1].color,
        rgb(10, 20, 30),
        "the nearest ancestor's value"
    );
    assert_eq!(styles[2].color, rgb(255, 0, 255), "inside other functions");
}

#[test]
fn fallbacks() {
    let styles = styles_of(
        "<style>
           :root { --set: green }
           #a { color: var(--missing, #36c) }
           #b { color: var(--set, red) }
           #c { color: var(--missing, var(--also-missing, blue)) }
           #d { display: var(--missing, none) }
         </style>
         <p id=a>a</p><p id=b>b</p><p id=c>c</p><p id=d>d</p>",
        &["a", "b", "c", "d"],
    );
    assert_eq!(styles[0].color, rgb(0x33, 0x66, 0xcc));
    assert_eq!(styles[1].color, rgb(0, 128, 0));
    assert_eq!(styles[2].color, rgb(0, 0, 255));
    assert_eq!(styles[3].display, Display::None);
}

#[test]
fn invalid_after_substitution_acts_as_unset() {
    // An earlier valid declaration does not come back: the `var()` one
    // still wins the cascade, and then acts as `unset`.
    let styles = styles_of(
        "<style>
           body { color: navy }
           p { color: red; color: var(--missing) }
           b { --word: banana; display: block; display: var(--word) }
         </style>
         <body><p id=p>x</p><b id=b>y</b></body>",
        &["p", "b"],
    );
    assert_eq!(
        styles[0].color,
        rgb(0, 0, 128),
        "color inherits, so unset inherits"
    );
    assert_eq!(
        styles[1].display,
        Display::Inline,
        "display does not, so unset is initial"
    );
}

#[test]
fn custom_properties_follow_the_cascade() {
    let styles = styles_of(
        "<style>
           #x { --c: red }
           p { --c: green !important }
           p { color: var(--c) }
           #y { --c: initial; color: var(--c, blue) }
           #z { --c: inherit; color: var(--c) }
         </style>
         <div style='--c: purple'><p id=x>x</p><span id=y>y</span><span id=z>z</span></div>",
        &["x", "y", "z"],
    );
    assert_eq!(styles[0].color, rgb(0, 128, 0), "!important wins");
    assert_eq!(styles[1].color, rgb(0, 0, 255), "initial: no value");
    assert_eq!(
        styles[2].color,
        rgb(128, 0, 128),
        "from the style attribute"
    );
}

#[test]
fn cycles_are_invalid() {
    let styles = styles_of(
        "<style>
           :root { --a: var(--b); --b: var(--a); --ok: lime }
           #p { color: var(--a, red); }
           #q { color: var(--ok) }
         </style>
         <body style='color: navy'><p id=p>x</p><p id=q>y</p></body>",
        &["p", "q"],
    );
    assert_eq!(
        styles[0].color,
        rgb(255, 0, 0),
        "--a is invalid, so the fallback is used"
    );
    assert_eq!(styles[1].color, rgb(0, 255, 0));
}

#[test]
fn variables_inside_media_rules() {
    let styles = styles_of(
        "<style>
           :root { --fg: black }
           @media (min-width: 600px) { :root { --fg: teal } }
           @media (min-width: 9000px) { :root { --fg: red } }
           p { color: var(--fg) }
         </style><p id=p>x</p>",
        &["p"],
    );
    assert_eq!(styles[0].color, rgb(0, 128, 128));
}

#[test]
fn wikipedia_style_link_colours() {
    // As Wikipedia's skin writes them, abridged.
    let styles = styles_of(
        "<style>
           :root { --color-progressive: #36c; --color-visited: #6a60b0 }
           a { color: var(--color-progressive, #36c) }
           a:visited { color: var(--color-visited, #6a60b0) }
         </style><a id=a href=/wiki/Rust>Rust</a>",
        &["a"],
    );
    assert_eq!(styles[0].color, rgb(0x33, 0x66, 0xcc));
}
