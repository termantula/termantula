//! Tests for the grid properties, and the alignment properties grids use.

use dom::Document;
use termantula_style::{
    FlexStyle, GridArea, GridAutoFlow, GridLine, GridStyle, ItemAlign, LengthPercentage as Lp,
    Repeat, StyleSource, Stylesheet, TrackBreadth as B, TrackListItem, TrackSize, Value, Viewport,
    compute_styles, parse_declarations, style_sources,
};

/// The grid style declarations give an element with no other rules, or
/// `None` if any is invalid.
fn grid(css: &str) -> Option<GridStyle> {
    let declarations = parse_declarations(css);
    if declarations.len() != css.split(';').count() {
        return None;
    }
    let mut style = GridStyle::INITIAL;
    for declaration in declarations {
        let Value::Grid(value) = declaration.value else {
            panic!("{css:?} is not a grid property");
        };
        value.apply_to(&mut style);
    }
    Some(style)
}

/// The columns `grid-template-columns: css` gives, or `None` if invalid.
fn columns(css: &str) -> Option<Vec<TrackListItem>> {
    grid(&format!("grid-template-columns: {css}")).map(|style| style.template_columns)
}

fn track(min: B, max: B) -> TrackListItem {
    TrackListItem::Track(TrackSize { min, max })
}

#[test]
fn track_sizes() {
    let px = |px| B::Length(Lp::Px(px));
    assert_eq!(
        columns("100px 1fr 20%"),
        Some(vec![
            track(px(100.0), px(100.0)),
            track(B::Auto, B::Fr(1.0)),
            track(B::Length(Lp::Percent(20.0)), B::Length(Lp::Percent(20.0))),
        ])
    );
    assert_eq!(
        columns("auto min-content max-content"),
        Some(vec![
            track(B::Auto, B::Auto),
            track(B::MinContent, B::MinContent),
            track(B::MaxContent, B::MaxContent),
        ])
    );
    assert_eq!(
        columns("minmax(200px, 1fr) fit-content(300px)"),
        Some(vec![
            track(px(200.0), B::Fr(1.0)),
            track(B::Auto, B::FitContent(Lp::Px(300.0))),
        ])
    );
    // Line names are skipped.
    assert_eq!(
        columns("[full-start] 1fr [content-start] 2fr [end]"),
        Some(vec![track(B::Auto, B::Fr(1.0)), track(B::Auto, B::Fr(2.0))])
    );
    assert_eq!(columns("none"), Some(Vec::new()));
    for bad in [
        "-10px",
        "-1fr",
        "minmax(1fr, 100px)",
        "minmax(100px)",
        "fit-content(1fr)",
        "1fr wide",
        "",
    ] {
        assert_eq!(columns(bad), None, "{bad}");
    }
}

#[test]
fn repeated_tracks() {
    let fr = TrackSize {
        min: B::Auto,
        max: B::Fr(1.0),
    };
    let fill = TrackSize {
        min: B::Length(Lp::Px(200.0)),
        max: B::Fr(1.0),
    };
    assert_eq!(
        columns("repeat(3, 1fr)"),
        Some(vec![TrackListItem::Repeat(Repeat::Count(3), vec![fr])])
    );
    assert_eq!(
        columns("repeat(auto-fill, minmax(200px, 1fr))"),
        Some(vec![TrackListItem::Repeat(Repeat::AutoFill, vec![fill])])
    );
    assert_eq!(
        columns("repeat(auto-fit, [a] minmax(200px, 1fr) [b])"),
        Some(vec![TrackListItem::Repeat(Repeat::AutoFit, vec![fill])])
    );
    // A huge count is cut down.
    assert_eq!(
        columns("repeat(99999, 1fr)"),
        Some(vec![TrackListItem::Repeat(Repeat::Count(1000), vec![fr])])
    );
    for bad in [
        "repeat(0, 1fr)",
        "repeat(2)",
        "repeat(auto, 1fr)",
        // Repeating to fill the room needs sizes it can count with.
        "repeat(auto-fill, 1fr)",
        "repeat(auto-fill, 100px) auto",
        "repeat(auto-fill, 100px) repeat(auto-fit, 100px)",
    ] {
        assert_eq!(columns(bad), None, "{bad}");
    }
}

#[test]
fn auto_tracks_and_flow() {
    let style =
        grid("grid-auto-rows: minmax(100px, auto); grid-auto-flow: column dense").expect("valid");
    assert_eq!(
        style.auto_rows,
        vec![TrackSize {
            min: B::Length(Lp::Px(100.0)),
            max: B::Auto,
        }]
    );
    assert_eq!(
        style.auto_flow,
        GridAutoFlow {
            column: true,
            dense: true,
        }
    );
    assert_eq!(
        grid("grid-auto-flow: dense").map(|style| style.auto_flow),
        Some(GridAutoFlow {
            column: false,
            dense: true,
        })
    );
    assert_eq!(grid("grid-auto-flow: row column"), None);
}

#[test]
fn placement() {
    let lines = |css: &str| {
        grid(css).map(|style| {
            [
                style.row_start,
                style.column_start,
                style.row_end,
                style.column_end,
            ]
        })
    };
    use GridLine::{Auto, Line, Named, NamedSpan, Span};
    assert_eq!(
        lines("grid-column: 1 / 3; grid-row: 2"),
        Some([Line(2), Line(1), Auto, Line(3)])
    );
    assert_eq!(
        lines("grid-column: span 2; grid-row: 1 / -1"),
        Some([Line(1), Span(2), Line(-1), Auto])
    );
    // A name alone is used for both ends.
    let main = || Named("main".to_string(), 0);
    assert_eq!(
        lines("grid-area: main"),
        Some([main(), main(), main(), main()])
    );
    assert_eq!(
        lines("grid-area: 1 / 2 / 3"),
        Some([Line(1), Line(2), Line(3), Auto])
    );
    assert_eq!(
        lines("grid-column-start: 2 side; grid-row-end: span 2 side"),
        Some([
            Auto,
            Named("side".to_string(), 2),
            NamedSpan("side".to_string(), 2),
            Auto,
        ])
    );
    for bad in [
        "grid-column: 0",
        "grid-row: span 0",
        "grid-row: span",
        "grid-column: 1 / 2 / 3",
        "grid-area: 1 / 2 / 3 / 4 / 5",
        "grid-column-start: auto 1",
    ] {
        assert_eq!(lines(bad), None, "{bad}");
    }
}

#[test]
fn template_areas() {
    let style = grid(r#"grid-template-areas: "head head" "side main" ". main""#).expect("valid");
    let areas = style.template_areas.expect("areas");
    assert_eq!(areas.columns, 2);
    let area = |name: &str, rows: (u16, u16), columns: (u16, u16)| GridArea {
        name: name.to_string(),
        row_start: rows.0,
        row_end: rows.1,
        column_start: columns.0,
        column_end: columns.1,
    };
    assert_eq!(
        areas.areas,
        vec![
            area("head", (1, 2), (1, 3)),
            area("side", (2, 3), (1, 2)),
            area("main", (2, 4), (2, 3)),
        ]
    );
    assert_eq!(
        grid("grid-template-areas: none").map(|style| style.template_areas),
        Some(None)
    );
    for bad in [
        // Rows of different lengths.
        r#""a b" "c""#,
        // Not a rectangle.
        r#""a a" "a b""#,
        // Not together.
        r#""a b a""#,
        "a",
        "",
        r#"" ""#,
    ] {
        assert_eq!(grid(&format!("grid-template-areas: {bad}")), None, "{bad}");
    }
}

#[test]
fn justify_and_place() {
    let flex = |css: &str| {
        let mut style = FlexStyle::INITIAL;
        for declaration in parse_declarations(css) {
            let Value::Flex(value) = declaration.value else {
                panic!("{css:?} is not an alignment property");
            };
            value.apply_to(&mut style);
        }
        style
    };
    let style = flex("justify-items: center; justify-self: end");
    assert_eq!(style.justify_items, ItemAlign::Center);
    assert_eq!(style.justify_self, Some(ItemAlign::End));
    assert_eq!(
        flex("justify-items: legacy center").justify_items,
        ItemAlign::Normal
    );
    let style = flex("place-items: center");
    assert_eq!(
        (style.align_items, style.justify_items),
        (ItemAlign::Center, ItemAlign::Center)
    );
    let style = flex("place-self: start end");
    assert_eq!(
        (style.align_self, style.justify_self),
        (Some(ItemAlign::Start), Some(ItemAlign::End))
    );
    let style = flex("place-content: center space-between");
    assert_eq!(
        (style.align_content.as_css(), style.justify_content.as_css()),
        ("center", "space-between")
    );
}

#[test]
fn grid_properties_cascade_and_are_not_inherited() {
    let html = "<style>#a { display: grid; grid-template-columns: repeat(2, 1fr) 100px; \
                grid-auto-flow: column } #b { grid-column: 2 / span 2 }</style>\
                <div id=a><p id=b>b</p><p id=c>c</p></div>";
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
            "div#a  display: grid; grid-template-columns: repeat(2, 1fr) 100px; \
             grid-auto-flow: column"
        ),
        "{dump}"
    );
    assert!(
        dump.contains("grid-column-start: 2; grid-column-end: span 2"),
        "{dump}"
    );
    let line = dump
        .lines()
        .find(|line| line.trim_start().starts_with("p#c"))
        .unwrap_or_default();
    assert!(!line.contains("grid"), "not inherited: {dump}");
}
