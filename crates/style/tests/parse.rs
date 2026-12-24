//! Tests for parsing stylesheets and `style` attributes.

use termantula_style::{
    Color, ContentPart, CssWideKeyword, Declaration, Display, FontStyle, FontWeight, ListStyleType,
    Property, Rgba, Stylesheet, TRANSPARENT, TextDecorationLine, Value, WhiteSpace,
    parse_declarations,
};

/// Parses `css` as a `style` attribute and returns just the values.
fn values(css: &str) -> Vec<Value> {
    parse_declarations(css)
        .into_iter()
        .map(|declaration| declaration.value)
        .collect()
}

/// Parses a single declaration's value, or `None` if it was rejected.
fn value(css: &str) -> Option<Value> {
    let mut values = values(css);
    assert!(values.len() <= 1, "expected at most one value: {values:?}");
    values.pop()
}

fn rgb(red: u8, green: u8, blue: u8) -> Color {
    Color::Rgba(Rgba {
        red,
        green,
        blue,
        alpha: 255,
    })
}

#[test]
fn parses_rules_in_order() {
    let sheet = Stylesheet::parse("h1, h2 { color: navy } p { display: none; }");
    assert_eq!(sheet.rules.len(), 2);
    assert_eq!(sheet.rules[0].selectors.len(), 2);
    assert_eq!(
        sheet.rules[0].declarations,
        vec![Declaration {
            value: Value::Color(rgb(0, 0, 128)),
            important: false,
        }]
    );
    assert_eq!(
        sheet.rules[1].declarations[0].value,
        Value::Display(Display::None)
    );
}

#[test]
fn skips_rules_with_invalid_selectors() {
    let sheet =
        Stylesheet::parse("p:unknown { color: red } a { color: blue } ]] {} em { color: lime }");
    let colours: Vec<_> = sheet
        .rules
        .iter()
        .map(|rule| rule.declarations[0].value.clone())
        .collect();
    assert_eq!(
        colours,
        vec![Value::Color(rgb(0, 0, 255)), Value::Color(rgb(0, 255, 0))]
    );
}

#[test]
fn skips_at_rules_we_do_not_use() {
    let sheet = Stylesheet::parse(
        "@import url(x.css); @keyframes spin { from { color: red } } \
         @font-face { font-family: x } b { color: blue }",
    );
    assert_eq!(sheet.rules.len(), 1);
    assert_eq!(
        sheet.rules[0].declarations[0].value,
        Value::Color(rgb(0, 0, 255))
    );
}

#[test]
fn survives_broken_css() {
    for css in [
        "",
        "{",
        "}",
        "p {",
        "p { color: ",
        "p { color: red",
        "/* x",
        "a { b { c } }",
    ] {
        // Must not panic.
        let _ = Stylesheet::parse(css);
    }
    let sheet = Stylesheet::parse("p { color: red");
    assert_eq!(
        sheet.rules.len(),
        1,
        "an unclosed block ends at the end of the sheet"
    );
}

#[test]
fn skips_unsupported_and_invalid_declarations() {
    assert_eq!(
        values("cursor: pointer; color: nonsense; font-weight: bold; color: 12px"),
        vec![Value::FontWeight(FontWeight::Weight(700))]
    );
}

#[test]
fn property_names_and_keywords_ignore_case() {
    assert_eq!(
        value("DISPLAY: Block"),
        Some(Value::Display(Display::Block))
    );
}

#[test]
fn parses_important() {
    let declarations =
        parse_declarations("color: red !important; display: block ! IMPORTANT; color: blue");
    let important: Vec<_> = declarations.iter().map(|d| d.important).collect();
    assert_eq!(important, vec![true, true, false]);
    assert!(parse_declarations("color: red !importantish").is_empty());
}

#[test]
fn parses_css_wide_keywords() {
    assert_eq!(
        value("color: inherit"),
        Some(Value::Keyword(Property::Color, CssWideKeyword::Inherit))
    );
    assert_eq!(
        value("display: initial"),
        Some(Value::Keyword(Property::Display, CssWideKeyword::Initial))
    );
    assert_eq!(
        value("white-space: revert"),
        Some(Value::Keyword(Property::WhiteSpace, CssWideKeyword::Unset))
    );
    assert_eq!(
        value("background: unset"),
        Some(Value::Keyword(Property::Background, CssWideKeyword::Unset))
    );
    assert_eq!(value("color: inherit red"), None);
}

#[test]
fn parses_display_and_white_space() {
    assert_eq!(
        value("display: list-item"),
        Some(Value::Display(Display::ListItem))
    );
    assert_eq!(
        value("display: inline-block"),
        Some(Value::Display(Display::InlineBlock))
    );
    assert_eq!(value("display: blocky"), None);
    assert_eq!(
        value("white-space: pre-wrap"),
        Some(Value::WhiteSpace(WhiteSpace::PreWrap))
    );
    assert_eq!(
        value("white-space: nowrap"),
        Some(Value::WhiteSpace(WhiteSpace::Nowrap))
    );
}

#[test]
fn parses_colours() {
    let colour = |css: &str| match value(&format!("color: {css}")) {
        Some(Value::Color(colour)) => Some(colour),
        _ => None,
    };
    assert_eq!(colour("#f00"), Some(rgb(255, 0, 0)));
    assert_eq!(colour("#00FF7f"), Some(rgb(0, 255, 127)));
    assert_eq!(
        colour("#0a0b"),
        Some(Color::Rgba(Rgba {
            red: 0,
            green: 170,
            blue: 0,
            alpha: 187
        }))
    );
    assert_eq!(colour("ReBeccaPurple"), Some(rgb(102, 51, 153)));
    assert_eq!(colour("transparent"), Some(Color::Rgba(TRANSPARENT)));
    assert_eq!(colour("currentColor"), Some(Color::CurrentColor));
    assert_eq!(colour("rgb(1, 2, 3)"), Some(rgb(1, 2, 3)));
    assert_eq!(colour("rgb(100% 0% 50%)"), Some(rgb(255, 0, 128)));
    assert_eq!(
        colour("rgba(1, 2, 3, 0.5)"),
        Some(Color::Rgba(Rgba {
            red: 1,
            green: 2,
            blue: 3,
            alpha: 128
        }))
    );
    assert_eq!(
        colour("rgb(1 2 3 / 25%)"),
        Some(Color::Rgba(Rgba {
            red: 1,
            green: 2,
            blue: 3,
            alpha: 64
        }))
    );
    assert_eq!(colour("rgb(300, -5, 0)"), Some(rgb(255, 0, 0)));
    assert_eq!(colour("hsl(0, 100%, 50%)"), Some(rgb(255, 0, 0)));
    assert_eq!(colour("hsl(120 100% 25%)"), Some(rgb(0, 128, 0)));
    assert_eq!(colour("HSL(240deg 100 50)"), Some(rgb(0, 0, 255)));
    assert_eq!(colour("hsl(0.5turn 100% 50%)"), Some(rgb(0, 255, 255)));
    assert_eq!(colour("hsl(-60 100% 50%)"), Some(rgb(255, 0, 255)));
    assert_eq!(
        colour("hsl(210 20% 96%)"),
        Some(rgb(243, 245, 247)),
        "a typical pale panel"
    );
    assert_eq!(colour("hsl(none none 50%)"), Some(rgb(128, 128, 128)));
    assert_eq!(colour("hsl(0, 150%, 120%)"), Some(rgb(255, 255, 255)));
    assert_eq!(
        colour("hsla(60, 100%, 50%, 0.5)"),
        Some(Color::Rgba(Rgba {
            red: 255,
            green: 255,
            blue: 0,
            alpha: 128
        }))
    );
    assert_eq!(
        colour("hsl(60 100% 50% / 25%)"),
        Some(Color::Rgba(Rgba {
            red: 255,
            green: 255,
            blue: 0,
            alpha: 64
        }))
    );
    for invalid in [
        "#ff",
        "#ggg",
        "notacolour",
        "rgb(1, 2)",
        "rgb(1 2, 3)",
        "hsl(0, 0, 0)",
        "hsl(0, 50% 50%)",
        "hsl(10px 50% 50%)",
        "hsl(0 50%)",
        "12px",
    ] {
        assert_eq!(colour(invalid), None, "{invalid}");
    }
}

#[test]
fn parses_background() {
    assert_eq!(
        value("background-color: white"),
        Some(Value::BackgroundColor(rgb(255, 255, 255)))
    );
    assert_eq!(
        value("background: url(x.png) no-repeat #123456"),
        Some(Value::Background(rgb(0x12, 0x34, 0x56), true))
    );
    assert_eq!(
        value("background: url(x.png)"),
        Some(Value::Background(Color::Rgba(TRANSPARENT), true))
    );
    assert_eq!(
        value("background: none !important"),
        Some(Value::Background(Color::Rgba(TRANSPARENT), false))
    );
    assert_eq!(
        value("background: linear-gradient(red, blue) red"),
        Some(Value::Background(rgb(255, 0, 0), true))
    );
}

#[test]
fn parses_background_image() {
    assert_eq!(
        value("background-image: url(icon.svg)"),
        Some(Value::BackgroundImage(true))
    );
    assert_eq!(
        value("background-image: url(a.png), -webkit-image-set(\"b.png\" 1x)"),
        Some(Value::BackgroundImage(true))
    );
    assert_eq!(
        value("background-image: none"),
        Some(Value::BackgroundImage(false))
    );
    assert_eq!(value("background-image: red"), None);
}

#[test]
fn parses_fonts() {
    assert_eq!(
        value("font-weight: normal"),
        Some(Value::FontWeight(FontWeight::Weight(400)))
    );
    assert_eq!(
        value("font-weight: 600"),
        Some(Value::FontWeight(FontWeight::Weight(600)))
    );
    assert_eq!(
        value("font-weight: bolder"),
        Some(Value::FontWeight(FontWeight::Bolder))
    );
    assert_eq!(value("font-weight: 0"), None);
    assert_eq!(
        value("font-style: italic"),
        Some(Value::FontStyle(FontStyle::Italic))
    );
    assert_eq!(
        value("font-style: oblique 10deg"),
        Some(Value::FontStyle(FontStyle::Italic))
    );
    assert_eq!(value("font-style: normal 10deg"), None);
}

#[test]
fn parses_text_decoration() {
    let underline = TextDecorationLine {
        underline: true,
        ..TextDecorationLine::default()
    };
    assert_eq!(
        value("text-decoration-line: underline"),
        Some(Value::TextDecorationLine(underline))
    );
    assert_eq!(
        value("text-decoration: underline dotted red 2px"),
        Some(Value::TextDecorationLine(underline))
    );
    assert_eq!(
        value("text-decoration: none"),
        Some(Value::TextDecorationLine(TextDecorationLine::default()))
    );
    assert_eq!(
        value("text-decoration-line: overline line-through"),
        Some(Value::TextDecorationLine(TextDecorationLine {
            overline: true,
            line_through: true,
            ..TextDecorationLine::default()
        }))
    );
    assert_eq!(value("text-decoration-line: underline red"), None);
    assert_eq!(value("text-decoration-line: underline underline"), None);
    assert_eq!(value("text-decoration-line: none underline"), None);
    assert_eq!(
        value("text-decoration: dotted none"),
        Some(Value::TextDecorationLine(TextDecorationLine::default()))
    );
}

#[test]
fn content_for_generated_boxes() {
    use ContentPart::{Attribute, CloseQuote, OpenQuote, Text};
    let content = |css: &str| value(&format!("content: {css}"));
    assert_eq!(content("none"), Some(Value::Content(None)));
    assert_eq!(content("normal"), Some(Value::Content(None)));
    // (The space after an escape ends it, as Wikipedia's lists expect.)
    assert_eq!(
        content(r#""\a0 · ""#),
        Some(Value::Content(Some(vec![Text("\u{a0}· ".to_string())])))
    );
    assert_eq!(
        content(r#"open-quote attr(TITLE) ": " close-quote"#),
        Some(Value::Content(Some(vec![
            OpenQuote,
            Attribute("title".to_string()),
            Text(": ".to_string()),
            CloseQuote
        ])))
    );
    // Counters and images give nothing; alternative text is skipped.
    assert_eq!(
        content(r#"counter(item) ". " url(x.png) / "alt""#),
        Some(Value::Content(Some(vec![Text(". ".to_string())])))
    );
    for bad in ["none 'x'", "red", "12px", ""] {
        assert_eq!(content(bad), None, "{bad:?}");
    }
}

#[test]
fn list_style_types() {
    let kind = |css: &str| value(css);
    assert_eq!(
        kind("list-style: none"),
        Some(Value::ListStyleType(ListStyleType::None))
    );
    assert_eq!(
        kind("list-style: square inside url(x.png)"),
        Some(Value::ListStyleType(ListStyleType::Square))
    );
    assert_eq!(
        kind("list-style: url('x.png') image-set('y.png' 1x)"),
        Some(Value::ListStyleType(ListStyleType::Disc))
    );
    assert_eq!(
        kind("list-style: inside"),
        Some(Value::ListStyleType(ListStyleType::Disc))
    );
    assert_eq!(
        kind("list-style-type: lower-latin"),
        Some(Value::ListStyleType(ListStyleType::LowerAlpha))
    );
    // A counter style we don't know counts in digits.
    assert_eq!(
        kind("list-style-type: hebrew"),
        Some(Value::ListStyleType(ListStyleType::Decimal))
    );
    assert_eq!(kind("list-style-type: 12px"), None);
}

#[test]
fn parses_whether_clip_and_clip_path_hide_everything() {
    let clip = |css: &str| value(&format!("clip: {css}"));
    assert_eq!(clip("rect(0 0 0 0)"), Some(Value::Clip(true)));
    assert_eq!(clip("rect(1px, 1px, 1px, 1px)"), Some(Value::Clip(true)));
    assert_eq!(clip("rect(0, 40px, 16px, 0)"), Some(Value::Clip(false)));
    assert_eq!(clip("rect(auto auto auto auto)"), Some(Value::Clip(false)));
    assert_eq!(clip("auto"), Some(Value::Clip(false)));
    assert_eq!(clip("rect(0 0 0)"), None);

    let path = |css: &str| value(&format!("clip-path: {css}"));
    assert_eq!(path("inset(50%)"), Some(Value::ClipPath(true)));
    assert_eq!(path("inset(100% 0 0)"), Some(Value::ClipPath(true)));
    assert_eq!(
        path("inset(0 50% 0 50% round 4px)"),
        Some(Value::ClipPath(true))
    );
    assert_eq!(path("inset(10%)"), Some(Value::ClipPath(false)));
    assert_eq!(path("circle(0)"), Some(Value::ClipPath(true)));
    assert_eq!(path("circle(0 at 50% 50%)"), Some(Value::ClipPath(true)));
    assert_eq!(path("circle(40%)"), Some(Value::ClipPath(false)));
    assert_eq!(path("polygon(0 0, 0 0, 0 0)"), Some(Value::ClipPath(true)));
    assert_eq!(
        path("polygon(0 0, 100% 0, 50% 100%)"),
        Some(Value::ClipPath(false))
    );
    assert_eq!(path("none"), Some(Value::ClipPath(false)));
    assert_eq!(path("url(#mask) border-box"), Some(Value::ClipPath(false)));
    assert_eq!(
        value("-webkit-clip-path: inset(50%)"),
        Some(Value::ClipPath(true))
    );
}

#[test]
fn parses_how_far_a_transform_moves_an_element() {
    let transform = |css: &str| match value(&format!("transform: {css}")) {
        Some(Value::Transform(moved)) => Some((moved.by_its_size, moved.x_px, moved.y_px)),
        _ => None,
    };
    assert_eq!(transform("translateX(100%)"), Some((true, 0.0, 0.0)));
    assert_eq!(transform("translate(-100%, 0)"), Some((true, 0.0, 0.0)));
    assert_eq!(
        transform("rotate(45deg) translate3d(0, -120%, 0)"),
        Some((true, 0.0, 0.0))
    );
    assert_eq!(transform("translate(-50%, -50%)"), Some((false, 0.0, 0.0)));
    assert_eq!(transform("translateX(0)"), Some((false, 0.0, 0.0)));
    assert_eq!(transform("scale(100%)"), Some((false, 0.0, 0.0)));
    assert_eq!(transform("none"), Some((false, 0.0, 0.0)));
    // Lengths, on their axis.
    assert_eq!(
        transform("translate(-20px, 30px)"),
        Some((false, 20.0, 30.0))
    );
    assert_eq!(
        transform("translateX(calc(0px - 300px - 6px))"),
        Some((false, 306.0, 0.0))
    );
    assert_eq!(transform("translateY(-2em)"), Some((false, 0.0, 32.0)));
    assert!(matches!(
        value("-webkit-transform: translateY(-100%)"),
        Some(Value::Transform(moved)) if moved.by_its_size
    ));
}

#[test]
fn parses_fill_and_stroke() {
    use termantula_style::Paint;
    assert_eq!(
        value("fill: currentcolor"),
        Some(Value::Fill(Paint::CurrentColor))
    );
    assert_eq!(value("fill: none"), Some(Value::Fill(Paint::None)));
    assert_eq!(
        value("stroke: #f00"),
        Some(Value::Stroke(Paint::Color(Rgba {
            red: 255,
            green: 0,
            blue: 0,
            alpha: 255
        })))
    );
    // Gradients and patterns aren't supported.
    assert_eq!(value("fill: url(#gradient)"), None);
    assert_eq!(value("fill: context-fill"), None);
}

#[test]
fn a_stylesheet_splits_into_its_rules() {
    let css = "/* top */ h1 { color: navy } \n\
               @media (min-width: 600px) { p { margin: 0 } /* inside */ }\n\
               @font-face { font-family: x; src: url(x.woff) }\n\
               @import url(a.css);\n\
               nav > a:hover{}/* after */\n\
               broken without a block";
    assert_eq!(
        termantula_style::split_rules(css),
        [
            "h1 { color: navy }",
            "@media (min-width: 600px) { p { margin: 0 } /* inside */ }",
            "@font-face { font-family: x; src: url(x.woff) }",
            "@import url(a.css);",
            "nav > a:hover{}",
        ]
    );
    assert!(termantula_style::split_rules(" /* nothing */ ").is_empty());
}

#[test]
fn style_sources_say_where_they_come_from() {
    let document = dom::Document::parse(
        "<style>p {}</style><link rel=stylesheet href=a.css><link rel=icon href=i.png>",
    );
    let owners: Vec<String> = termantula_style::style_sources_with_owners(&document)
        .into_iter()
        .map(|(owner, _)| {
            document
                .node(owner)
                .as_element()
                .map_or(String::new(), |element| element.name().to_string())
        })
        .collect();
    assert_eq!(owners, ["style", "link"]);
}
