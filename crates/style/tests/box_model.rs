//! Tests for the box model properties: margin, padding, borders, width,
//! max-width, and text-align.

use dom::Document;
use termantula_style::{
    BorderStyle, BorderValue, BoxSizing, CaptionSide, Color, LengthPercentage as Lp,
    LengthPercentageAuto as Lpa, Rgba, Side, StyleSource, Stylesheet, TextAlign, Value, Viewport,
    compute_styles, parse_declarations, style_sources,
};

/// Parses a single declaration's value, or `None` if it was rejected.
fn value(css: &str) -> Option<Value> {
    let mut values = parse_declarations(css);
    assert!(values.len() <= 1);
    values.pop().map(|declaration| declaration.value)
}

#[test]
fn lengths_and_percentages() {
    use Lpa::{Auto, Percent, Px};
    let margin = |css: &str| value(&format!("margin-top: {css}"));
    assert_eq!(margin("12px"), Some(Value::Margin(Side::Top, Px(12.0))));
    assert_eq!(margin("1.5em"), Some(Value::Margin(Side::Top, Px(24.0))));
    assert_eq!(margin("2REM"), Some(Value::Margin(Side::Top, Px(32.0))));
    assert_eq!(margin("3ch"), Some(Value::Margin(Side::Top, Px(24.0))));
    assert_eq!(margin("1in"), Some(Value::Margin(Side::Top, Px(96.0))));
    assert_eq!(margin("50%"), Some(Value::Margin(Side::Top, Percent(50.0))));
    assert_eq!(margin("0"), Some(Value::Margin(Side::Top, Px(0.0))));
    assert_eq!(margin("auto"), Some(Value::Margin(Side::Top, Auto)));
    assert_eq!(
        margin("-8px"),
        Some(Value::Margin(Side::Top, Px(-8.0))),
        "margins may be negative"
    );
    // `calc()` that comes to a length, or to a percentage.
    assert_eq!(
        margin("calc(1px + 1em)"),
        Some(Value::Margin(Side::Top, Px(17.0)))
    );
    assert_eq!(
        margin("calc(20em * -1)"),
        Some(Value::Margin(Side::Top, Px(-320.0)))
    );
    assert_eq!(
        margin("calc((100% - 50%) / 2)"),
        Some(Value::Margin(Side::Top, Percent(25.0)))
    );
    // Lengths and percentages together, kept apart until layout knows
    // what the percentage is of.
    assert_eq!(
        margin("calc(100% - 1em)"),
        Some(Value::Margin(
            Side::Top,
            Lpa::Calc {
                px: -16.0,
                percent: 100.0
            }
        ))
    );
    assert_eq!(
        margin("calc((50% + 10px) * 2 - 20px)"),
        Some(Value::Margin(Side::Top, Percent(100.0)))
    );
    // A number is never a length, and lengths don't multiply.
    for bad in [
        "12",
        "12zz",
        "red",
        "1px 2px",
        "calc(100% - 1)",
        "calc(0)",
        "calc(1px * 2px)",
        "",
    ] {
        assert_eq!(margin(bad), None, "{bad:?}");
    }
}

#[test]
fn shorthands_expand_to_four_sides() {
    use Lpa::{Auto, Px};
    assert_eq!(value("margin: 1px"), Some(Value::Margins([Px(1.0); 4])));
    assert_eq!(
        value("margin: 1px auto"),
        Some(Value::Margins([Px(1.0), Auto, Px(1.0), Auto]))
    );
    assert_eq!(
        value("margin: 1px 2px 3px"),
        Some(Value::Margins([Px(1.0), Px(2.0), Px(3.0), Px(2.0)]))
    );
    assert_eq!(
        value("margin: 1px 2px 3px 4px"),
        Some(Value::Margins([Px(1.0), Px(2.0), Px(3.0), Px(4.0)]))
    );
    assert_eq!(value("margin: 1px 2px 3px 4px 5px"), None);
    assert_eq!(
        value("padding: 0 10%"),
        Some(Value::Paddings([
            Lp::Px(0.0),
            Lp::Percent(10.0),
            Lp::Px(0.0),
            Lp::Percent(10.0)
        ]))
    );
}

#[test]
fn padding_and_widths_cannot_be_negative_or_auto() {
    assert_eq!(value("padding-left: -1px"), None);
    assert_eq!(value("padding: 1px -1px"), None);
    assert_eq!(value("padding-left: auto"), None);
    assert_eq!(value("width: -10%"), None);
    assert_eq!(value("width: auto"), Some(Value::Width(Lpa::Auto)));
    assert_eq!(value("width: 50%"), Some(Value::Width(Lpa::Percent(50.0))));
    assert_eq!(value("max-width: none"), Some(Value::MaxWidth(None)));
    assert_eq!(
        value("max-width: 60em"),
        Some(Value::MaxWidth(Some(Lp::Px(960.0))))
    );
    assert_eq!(value("max-width: auto"), None);
    assert_eq!(
        value("min-width: 20em"),
        Some(Value::MinWidth(Lp::Px(320.0)))
    );
    assert_eq!(
        value("min-width: 50%"),
        Some(Value::MinWidth(Lp::Percent(50.0)))
    );
    assert_eq!(value("min-width: auto"), Some(Value::MinWidth(Lp::Px(0.0))));
    assert_eq!(value("min-width: -1px"), None);
    assert_eq!(value("min-width: none"), None);
}

#[test]
fn box_sizing() {
    assert_eq!(
        value("box-sizing: border-box"),
        Some(Value::BoxSizing(BoxSizing::BorderBox))
    );
    assert_eq!(
        value("box-sizing: Content-Box"),
        Some(Value::BoxSizing(BoxSizing::ContentBox))
    );
    assert_eq!(value("box-sizing: padding-box"), None);
}

#[test]
fn text_align() {
    for (css, expected) in [
        ("left", TextAlign::Start),
        ("start", TextAlign::Start),
        ("right", TextAlign::End),
        ("END", TextAlign::End),
        ("center", TextAlign::Center),
        ("-webkit-center", TextAlign::Center),
        ("justify", TextAlign::Justify),
    ] {
        assert_eq!(
            value(&format!("text-align: {css}")),
            Some(Value::TextAlign(expected)),
            "{css}"
        );
    }
    assert_eq!(value("text-align: middle"), None);
}

#[test]
fn caption_side() {
    assert_eq!(
        value("caption-side: Bottom"),
        Some(Value::CaptionSide(CaptionSide::Bottom))
    );
    assert_eq!(
        value("caption-side: block-start"),
        Some(Value::CaptionSide(CaptionSide::Top))
    );
    assert_eq!(value("caption-side: left"), None);
}

/// A border value that sets nothing.
const NO_BORDER: BorderValue = BorderValue {
    styles: [None; 4],
    widths: [None; 4],
    colors: [None; 4],
};

#[test]
fn border_shorthands_set_every_part() {
    let red = Color::Rgba(Rgba {
        red: 255,
        green: 0,
        blue: 0,
        alpha: 255,
    });
    // Any order; each side gets all three parts.
    assert_eq!(
        value("border: red 1px solid"),
        Some(Value::Border(BorderValue {
            styles: [Some(BorderStyle::Solid); 4],
            widths: [Some(1.0); 4],
            colors: [Some(red); 4],
        }))
    );
    // Parts left out go back to their initial values, on one side only.
    assert_eq!(
        value("border-top: dashed"),
        Some(Value::Border(BorderValue {
            styles: [Some(BorderStyle::Dashed), None, None, None],
            widths: [Some(3.0), None, None, None],
            colors: [Some(Color::CurrentColor), None, None, None],
        }))
    );
    for bad in [
        "border: 1px 2px",
        "border: solid dotted",
        "border: 10%",
        "border: wavy",
    ] {
        assert_eq!(value(bad), None, "{bad}");
    }
}

#[test]
fn border_longhands_set_one_part() {
    assert_eq!(
        value("border-style: solid none"),
        Some(Value::Border(BorderValue {
            styles: [
                Some(BorderStyle::Solid),
                Some(BorderStyle::None),
                Some(BorderStyle::Solid),
                Some(BorderStyle::None),
            ],
            ..NO_BORDER
        }))
    );
    assert_eq!(
        value("border-left-width: thick"),
        Some(Value::Border(BorderValue {
            widths: [None, None, None, Some(5.0)],
            ..NO_BORDER
        }))
    );
    assert_eq!(
        value("border-bottom-color: currentColor"),
        Some(Value::Border(BorderValue {
            colors: [None, None, Some(Color::CurrentColor), None],
            ..NO_BORDER
        }))
    );
    for bad in [
        "border-width: -1px",
        "border-top-style: solid solid",
        "border-middle: solid",
        "border-top-radius: 2px",
    ] {
        assert_eq!(value(bad), None, "{bad}");
    }
}

#[test]
fn borders_cascade_side_by_side() {
    let document = Document::parse(
        "<style>
           div { border: 1px solid #ff0000; border-left: none; color: blue }
           p { border-top: inherit; border-bottom-style: hidden }
         </style>
         <div><p>x</p></div>",
    );
    let styles = compute_styles(&document, &sheets(&document), &Viewport::default());
    let dump = styles.dump(&document);
    // Only the borders that are drawn are listed.
    assert!(
        dump.contains(
            "border-top: 1px solid #ff0000; border-right: 1px solid #ff0000; \
             border-bottom: 1px solid #ff0000\n"
        ),
        "{dump}"
    );
    assert!(
        dump.contains(
            "p  display: block; color: #0000ff; margin: 16px 0px 16px 0px; \
             border-top: 1px solid #ff0000\n"
        ),
        "{dump}"
    );
}

/// The stylesheets in `document`'s `<style>` elements.
fn sheets(document: &Document) -> Vec<Stylesheet> {
    style_sources(document)
        .into_iter()
        .filter_map(|source| match source {
            StyleSource::Inline { css, media } => Some(Stylesheet::parse_for_media(&css, &media)),
            StyleSource::Link { .. } => None,
        })
        .collect()
}

#[test]
fn cascade_inheritance_and_variables() {
    let document = Document::parse(
        "<style>
           :root { --gap: 2em }
           div { margin: 10px auto; padding: 5px; text-align: center; width: 50% }
           p { margin-top: var(--gap); margin-left: inherit }
           span { margin: var(--missing) }
         </style>
         <div><p>x</p><span>y</span></div>",
    );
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
            "div  display: block; margin: 10px auto 10px auto; padding: 5px 5px 5px 5px; \
             width: 50%; text-align: center"
        ),
        "{dump}"
    );
    // text-align inherits; padding and width do not. The `p` has the
    // built-in 1em bottom margin, `--gap` on top, and inherits the left.
    assert!(
        dump.contains("p  display: block; margin: 32px 0px 16px auto; text-align: center"),
        "{dump}"
    );
    // An invalid `var()` makes the shorthand `unset`: margins go back to 0.
    assert!(
        dump.contains("span  display: inline; text-align: center"),
        "{dump}"
    );
}

#[test]
fn html_attributes_are_hints_that_css_beats() {
    let document = Document::parse(
        "<style>td.css { text-align: left; background-color: white }</style>\
         <table width=50% bgcolor=eee cellpadding=4 align=center>\
         <tr align=right valign=top>\
         <td width=100 valign=bottom>a<td class=css align=center bgcolor=red>b\
         </table><p align=justify>text</p><font color=green>x</font>",
    );
    let styles = compute_styles(&document, &sheets(&document), &Viewport::default());
    let dump = styles.dump(&document);
    for expected in [
        "table  display: table; background-color: #eeeeee; margin: 0px auto 0px auto; width: 50%",
        "tr  display: table-row; text-align: end; vertical-align: top",
        // The cell's own `valign` beats the row's, and `cellpadding` pads it.
        "td  display: table-cell; padding: 4px 4px 4px 4px; width: 100px; text-align: end; \
         vertical-align: bottom",
        // CSS beats the attributes; the row's alignment is inherited.
        "td  display: table-cell; background-color: #ffffff; padding: 4px 4px 4px 4px; \
         vertical-align: top",
        "p  display: block; margin: 16px 0px 16px 0px; text-align: justify",
        "font  display: inline; color: #008000",
    ] {
        assert!(dump.contains(expected), "{expected}\n{dump}");
    }
}

#[test]
fn vertical_align() {
    use termantula_style::VerticalAlign;
    for (css, expected) in [
        ("top", VerticalAlign::Top),
        ("Middle", VerticalAlign::Middle),
        ("bottom", VerticalAlign::Bottom),
        ("baseline", VerticalAlign::Baseline),
        ("super", VerticalAlign::Baseline),
        ("-2px", VerticalAlign::Baseline),
    ] {
        assert_eq!(
            value(&format!("vertical-align: {css}")),
            Some(Value::VerticalAlign(expected)),
            "{css}"
        );
    }
    assert_eq!(value("vertical-align: center"), None);
}

#[test]
fn viewport_units_are_shares_of_the_viewport() {
    let document = Document::parse(
        "<style>
           :root { --wide: 10vmax }
           div { width: calc(50vw - 10px); height: 20vh; margin-left: var(--wide) }
           p { width: 10svh; height: 1DVH }
           p::before { content: 'x'; margin-left: 2vmin }
         </style>
         <div><p id=p>x</p></div>",
    );
    let viewport = Viewport {
        width: 1000.0,
        height: 500.0,
        ..Viewport::default()
    };
    let styles = compute_styles(&document, &sheets(&document), &viewport);
    let dump = styles.dump(&document);
    assert!(
        dump.contains("margin: 0px 0px 0px 100px; width: 490px; height: 100px"),
        "{dump}"
    );
    assert!(dump.contains("width: 50px; height: 5px"), "{dump}");
    // The `::before` box too.
    let before = document
        .element_by_id("p")
        .and_then(|p| styles.get(p))
        .and_then(|style| style.before.as_ref())
        .map(|before| before.margin[3]);
    assert_eq!(before, Some(Lpa::Px(10.0)));
}
