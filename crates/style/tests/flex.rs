//! Tests for the flexbox properties and gaps.

use dom::Document;
use termantula_style::{
    ContentAlign, FlexBasis, FlexDirection, FlexStyle, FlexWrap, ItemAlign, LengthPercentage as Lp,
    StyleSource, Stylesheet, Value, Viewport, compute_styles, parse_declarations, style_sources,
};

/// The flex style a declaration gives an element with no other rules.
fn flex(css: &str) -> Option<FlexStyle> {
    let declarations = parse_declarations(css);
    if declarations.is_empty() {
        return None;
    }
    let mut style = FlexStyle::INITIAL;
    for declaration in declarations {
        let Value::Flex(value) = declaration.value else {
            panic!("{css:?} is not a flex property");
        };
        value.apply_to(&mut style);
    }
    Some(style)
}

#[test]
fn container_properties() {
    let style = flex("flex-direction: column").expect("valid");
    assert_eq!(style.direction, FlexDirection::Column);
    assert_eq!(
        flex("flex-wrap: wrap-reverse").map(|style| style.wrap),
        Some(FlexWrap::WrapReverse)
    );
    let style = flex("justify-content: space-between; align-items: center").expect("valid");
    assert_eq!(style.justify_content, ContentAlign::SpaceBetween);
    assert_eq!(style.align_items, ItemAlign::Center);
    assert_eq!(
        flex("justify-content: flex-end").map(|style| style.justify_content),
        Some(ContentAlign::End)
    );
    assert_eq!(
        flex("justify-content: safe center").map(|style| style.justify_content),
        Some(ContentAlign::Center)
    );
    assert_eq!(
        flex("align-items: first baseline").map(|style| style.align_items),
        Some(ItemAlign::Baseline)
    );
    assert_eq!(
        flex("align-content: space-around").map(|style| style.align_content),
        Some(ContentAlign::SpaceAround)
    );
    for bad in [
        "flex-direction: sideways",
        "flex-wrap: 1",
        "justify-content: middle",
        "align-items: space-between",
    ] {
        assert_eq!(flex(bad), None, "{bad}");
    }
}

#[test]
fn flex_flow_sets_direction_and_wrap() {
    let style = flex("flex-flow: wrap column").expect("valid");
    assert_eq!(
        (style.direction, style.wrap),
        (FlexDirection::Column, FlexWrap::Wrap)
    );
    let style = flex("flex-direction: column; flex-flow: wrap").expect("valid");
    assert_eq!(
        (style.direction, style.wrap),
        (FlexDirection::Row, FlexWrap::Wrap),
        "the part left out is reset"
    );
    assert_eq!(flex("flex-flow: row column"), None);
}

#[test]
fn item_properties() {
    let style = flex("flex-grow: 2; flex-shrink: 0; flex-basis: 25%; order: -1").expect("valid");
    assert_eq!(style.grow, 2.0);
    assert_eq!(style.shrink, 0.0);
    assert_eq!(style.basis, FlexBasis::Length(Lp::Percent(25.0)));
    assert_eq!(style.order, -1);
    assert_eq!(
        flex("align-self: end").map(|style| style.align_self),
        Some(Some(ItemAlign::End))
    );
    assert_eq!(
        flex("align-self: center; align-self: auto").map(|style| style.align_self),
        Some(None)
    );
    for bad in [
        "flex-grow: -1",
        "flex-basis: -2px",
        "order: 1.5",
        "flex-shrink: 1px",
    ] {
        assert_eq!(flex(bad), None, "{bad}");
    }
}

#[test]
fn the_flex_shorthand() {
    let parts = |css: &str| flex(css).map(|style| (style.grow, style.shrink, style.basis));
    let zero = FlexBasis::Length(Lp::Percent(0.0));
    assert_eq!(parts("flex: 1"), Some((1.0, 1.0, zero)));
    assert_eq!(parts("flex: 2 3"), Some((2.0, 3.0, zero)));
    assert_eq!(
        parts("flex: 0 0 200px"),
        Some((0.0, 0.0, FlexBasis::Length(Lp::Px(200.0))))
    );
    assert_eq!(
        parts("flex: 10em"),
        Some((1.0, 1.0, FlexBasis::Length(Lp::Px(160.0))))
    );
    assert_eq!(
        parts("flex: auto 2"),
        Some((2.0, 1.0, FlexBasis::Auto)),
        "the basis may come first"
    );
    assert_eq!(parts("flex: auto"), Some((1.0, 1.0, FlexBasis::Auto)));
    assert_eq!(parts("flex: none"), Some((0.0, 0.0, FlexBasis::Auto)));
    assert_eq!(parts("flex: 0"), Some((0.0, 1.0, zero)), "0 is a factor");
    for bad in ["flex: 1 2 3", "flex: 1px 2px", "flex: none 1", "flex: -1"] {
        assert_eq!(parts(bad), None, "{bad}");
    }
}

#[test]
fn gaps() {
    let gaps = |css: &str| flex(css).map(|style| (style.row_gap, style.column_gap));
    assert_eq!(gaps("gap: 8px"), Some((Lp::Px(8.0), Lp::Px(8.0))));
    assert_eq!(
        gaps("gap: 1em 10%"),
        Some((Lp::Px(16.0), Lp::Percent(10.0)))
    );
    assert_eq!(gaps("column-gap: normal"), Some((Lp::Px(0.0), Lp::Px(0.0))));
    assert_eq!(gaps("grid-gap: 4px"), Some((Lp::Px(4.0), Lp::Px(4.0))));
    assert_eq!(gaps("row-gap: 2px"), Some((Lp::Px(2.0), Lp::Px(0.0))));
    assert_eq!(gaps("gap: -1px"), None);
}

#[test]
fn flex_properties_cascade_and_are_not_inherited() {
    let html = "<style>#a { display: flex; flex: 1; gap: 4px; justify-content: center }\
                #b { flex-grow: inherit; gap: inherit } #c { flex: initial }</style>\
                <div id=a><p id=b>b</p><p id=c>c</p><p id=d>d</p></div>";
    let document = Document::parse(html);
    let sheets: Vec<Stylesheet> = style_sources(&document)
        .into_iter()
        .filter_map(|source| match source {
            StyleSource::Inline { css, media } => Some(Stylesheet::parse_for_media(&css, &media)),
            StyleSource::Link { .. } => None,
        })
        .collect();
    let styles = compute_styles(&document, &sheets, &Viewport::default());
    let dump = styles.dump(&document);
    assert!(
        dump.contains(
            "div#a  display: flex; justify-content: center; flex-grow: 1; \
             flex-basis: 0%; row-gap: 4px; column-gap: 4px"
        ),
        "{dump}"
    );
    let line = |id: &str| {
        dump.lines()
            .find(|line| line.trim_start().starts_with(id))
            .unwrap_or_default()
            .to_string()
    };
    assert!(
        line("p#b").ends_with("flex-grow: 1; row-gap: 4px; column-gap: 4px"),
        "{dump}"
    );
    assert!(!line("p#c").contains("flex"), "{dump}");
    assert!(!line("p#d").contains("flex"), "not inherited: {dump}");
}
