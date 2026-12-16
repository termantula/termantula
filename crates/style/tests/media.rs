//! Tests for media queries and `@media` rules.

use termantula_style::{MediaQueryList, Stylesheet, Viewport, media_state};

/// A viewport `width` CSS pixels wide and 400 tall.
fn wide(width: f32) -> Viewport {
    Viewport {
        width,
        height: 400.0,
        scripting: false,
        print: false,
    }
}

/// Whether `query` matches a viewport `width` pixels wide (and 400 tall).
fn matches(query: &str, width: f32) -> bool {
    MediaQueryList::parse(query).matches(&wide(width))
}

#[test]
fn media_types() {
    for query in [
        "",
        "all",
        "screen",
        "SCREEN",
        "only screen",
        "print, screen",
        "not print",
    ] {
        assert!(matches(query, 640.0), "{query:?} should match");
    }
    for query in [
        "print",
        "speech",
        "tv",
        "not screen",
        "not all",
        "only print",
    ] {
        assert!(!matches(query, 640.0), "{query:?} should not match");
    }
}

#[test]
fn print_media_types_match_when_printing() {
    let printing = Viewport {
        print: true,
        ..wide(640.0)
    };
    for query in [
        "print",
        "all",
        "only print",
        "not screen",
        "print and (width > 100px)",
    ] {
        assert!(
            MediaQueryList::parse(query).matches(&printing),
            "{query:?} should match"
        );
    }
    for query in ["screen", "not print", "speech"] {
        assert!(
            !MediaQueryList::parse(query).matches(&printing),
            "{query:?} should not match"
        );
    }
}

#[test]
fn width_features() {
    assert!(matches("(min-width: 600px)", 640.0));
    assert!(!matches("(min-width: 700px)", 640.0));
    assert!(matches("(max-width: 640px)", 640.0));
    assert!(!matches("(max-width: 639px)", 640.0));
    assert!(matches("(width: 640px)", 640.0));
    assert!(matches(
        "screen and (min-width: 600px) and (max-width: 700px)",
        640.0
    ));
    assert!(!matches(
        "screen and (min-width: 600px) and (max-width: 620px)",
        640.0
    ));
    assert!(matches("(min-width: 0)", 640.0), "a plain 0 is a length");
}

#[test]
fn units() {
    // em and rem are 16px in media queries.
    assert!(matches("(min-width: 40em)", 640.0));
    assert!(!matches("(min-width: 40.1em)", 640.0));
    assert!(matches("(max-width: 40rem)", 640.0));
    assert!(matches("(min-width: 6in)", 640.0)); // 576px
    assert!(!matches("(min-width: 7in)", 640.0)); // 672px
}

#[test]
fn range_syntax() {
    assert!(matches("(width >= 600px)", 640.0));
    assert!(!matches("(width > 640px)", 640.0));
    assert!(matches("(width <= 640px)", 640.0));
    assert!(matches("(600px < width)", 640.0));
    assert!(matches("(400px <= width <= 700px)", 640.0));
    assert!(!matches("(400px <= width < 640px)", 640.0));
    assert!(matches("(width = 640px)", 640.0));
}

#[test]
fn calc() {
    // As Wikipedia writes it.
    assert!(matches("screen and (max-width: calc(1120px - 1px))", 640.0));
    assert!(!matches(
        "screen and (min-width: calc(1120px - 1px))",
        640.0
    ));
    assert!(matches("(min-width: calc(2 * 300px))", 640.0));
    assert!(matches("(min-width: calc((100px + 20em) / 1))", 640.0)); // 420px
    assert!(
        !matches("(min-width: calc(1px + 2))", 640.0),
        "a length plus a number is invalid"
    );
}

#[test]
fn and_or_not() {
    assert!(matches("(min-width: 600px) and (hover)", 640.0));
    assert!(matches("(min-width: 9000px) or (max-width: 700px)", 640.0));
    assert!(!matches("(min-width: 9000px) or (max-width: 100px)", 640.0));
    assert!(matches("not (min-width: 9000px)", 640.0));
    assert!(matches(
        "((min-width: 600px) and (max-width: 700px)) or (print-color-adjust)",
        640.0
    ));
    // `and` and `or` cannot be mixed without brackets, so this query is
    // invalid and matches nothing.
    assert!(!matches("(min-width: 600px) and (hover) or (color)", 640.0));
}

#[test]
fn other_features() {
    let viewport = wide(640.0);
    let check = |query: &str| MediaQueryList::parse(query).matches(&viewport);
    assert!(check("(orientation: landscape)"));
    assert!(!check("(orientation: portrait)"));
    assert!(check("(min-aspect-ratio: 16/10)")); // 640/400 = 1.6
    assert!(!check("(min-aspect-ratio: 16 / 9)"));
    assert!(check("(hover: hover) and (pointer: fine)"));
    assert!(check("(scripting: none)"));
    assert!(!check("(scripting)"));
    assert!(check("(prefers-color-scheme: light)"));
    assert!(!check("(prefers-reduced-motion: reduce)"));
    assert!(check("(color)"));
    assert!(!check("(monochrome)"));
    assert!(check("(min-resolution: 1dppx)"));
    assert!(!check("(min-resolution: 2dppx)"));
}

#[test]
fn scripting_says_whether_scripts_run() {
    let viewport = Viewport {
        scripting: true,
        ..wide(640.0)
    };
    let check = |query: &str| MediaQueryList::parse(query).matches(&viewport);
    assert!(check("(scripting)"));
    assert!(check("(scripting: enabled)"));
    assert!(!check("(scripting: initial-only)"));
    assert!(!check("(scripting: none)"));
}

#[test]
fn unknown_features_and_bad_queries_match_nothing() {
    assert!(!matches("(unknown-feature)", 640.0));
    assert!(!matches("(min-width: blue)", 640.0));
    assert!(!matches("screen and", 640.0));
    assert!(!matches("screen garbage", 640.0));
    // Even negated, unknown is not true.
    assert!(!matches("not (unknown-feature)", 640.0));
    // A bad query only spoils itself, not the rest of the list.
    assert!(matches("screen and, (min-width: 600px)", 640.0));
    assert!(matches("(unknown-feature), screen", 640.0));
}

#[test]
fn media_rules_apply_only_when_they_match() {
    let sheet = Stylesheet::parse(
        "p { color: red } \
         @media (min-width: 600px) { p { color: blue } em { color: lime } } \
         @media print { p { color: black } } \
         b { color: navy }",
    );
    assert_eq!(
        sheet.rules.len(),
        5,
        "rules inside @media are kept, in order"
    );
    let applies: Vec<bool> = sheet
        .rules
        .iter()
        .map(|rule| rule.media_matches(&wide(640.0)))
        .collect();
    assert_eq!(applies, [true, true, true, false, true]);
    let applies: Vec<bool> = sheet
        .rules
        .iter()
        .map(|rule| rule.media_matches(&wide(320.0)))
        .collect();
    assert_eq!(applies, [true, false, false, false, true]);
}

#[test]
fn nested_media_rules_need_all_their_queries() {
    let sheet = Stylesheet::parse(
        "@media screen { @media (min-width: 600px) { p { color: blue } } i { color: red } }",
    );
    assert_eq!(sheet.rules.len(), 2);
    assert!(sheet.rules[0].media_matches(&wide(640.0)));
    assert!(!sheet.rules[0].media_matches(&wide(320.0)));
    assert!(sheet.rules[1].media_matches(&wide(320.0)));
}

#[test]
fn a_stylesheets_media_attribute_applies_to_all_its_rules() {
    let sheet = Stylesheet::parse_for_media(
        "p { color: red } @media (min-width: 100px) { b { color: blue } }",
        "(min-width: 600px)",
    );
    assert!(
        sheet
            .rules
            .iter()
            .all(|rule| rule.media_matches(&wide(640.0)))
    );
    assert!(
        sheet
            .rules
            .iter()
            .all(|rule| !rule.media_matches(&wide(320.0)))
    );
    let print = Stylesheet::parse_for_media("p { color: red }", "print");
    assert!(!print.rules[0].media_matches(&wide(640.0)));
}

#[test]
fn media_state_changes_only_when_a_query_flips() {
    let sheets = [Stylesheet::parse(
        "p { color: red } @media (min-width: 600px) { p { color: blue } }",
    )];
    assert_eq!(
        media_state(&sheets, &wide(640.0)),
        media_state(&sheets, &wide(800.0))
    );
    assert_ne!(
        media_state(&sheets, &wide(640.0)),
        media_state(&sheets, &wide(400.0))
    );
}
