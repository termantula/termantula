//! Computed values as CSS text, as `getComputedStyle` gives them: colours
//! as `rgb()`, lengths in pixels, keywords as written.
//! See <https://drafts.csswg.org/cssom/#resolved-values>
//!
//! A few properties' values in browsers come from layout (`width`,
//! `height`, margins and paddings, in pixels). Layout comes after style,
//! so here they are as computed (`auto`, or a percentage), for the caller
//! to replace once the page is laid out.

use crate::cascade::ComputedStyle;
use crate::values::{Color, FontStyle, LengthPercentage, LengthPercentageAuto, Rgba};

/// The properties [`computed_value`] knows, in the alphabetical order
/// browsers list them in (`getComputedStyle(element).item(n)`).
pub const COMPUTED_PROPERTIES: &[&str] = &[
    "align-content",
    "align-items",
    "align-self",
    "background-color",
    "border-bottom-color",
    "border-bottom-style",
    "border-bottom-width",
    "border-left-color",
    "border-left-style",
    "border-left-width",
    "border-right-color",
    "border-right-style",
    "border-right-width",
    "border-top-color",
    "border-top-style",
    "border-top-width",
    "bottom",
    "box-sizing",
    "caption-side",
    "clear",
    "color",
    "column-gap",
    "display",
    "flex-basis",
    "flex-direction",
    "flex-grow",
    "flex-shrink",
    "flex-wrap",
    "float",
    "font-style",
    "font-weight",
    "height",
    "justify-content",
    "justify-items",
    "justify-self",
    "left",
    "list-style-type",
    "margin-bottom",
    "margin-left",
    "margin-right",
    "margin-top",
    "max-width",
    "min-width",
    "opacity",
    "order",
    "overflow-x",
    "overflow-y",
    "padding-bottom",
    "padding-left",
    "padding-right",
    "padding-top",
    "position",
    "right",
    "row-gap",
    "text-align",
    "text-decoration-line",
    "top",
    "vertical-align",
    "visibility",
    "white-space",
    "width",
];

/// The sides, in the order the style's arrays of four keep them.
const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

/// `style`'s value for `property` (a CSS name in lower case, such as
/// `background-color`) as CSS text, as browsers give it. Shorthands that
/// stand for properties with one value between them (`overflow`) give
/// that value. `None` for properties this doesn't know.
pub fn computed_value(style: &ComputedStyle, property: &str) -> Option<String> {
    let flex = &style.flex;
    let value = match property {
        "display" => style.display.as_css().to_string(),
        "white-space" => style.white_space.as_css().to_string(),
        "color" => text_color(style),
        "background-color" => rgb(style.background_color),
        "font-weight" => style.font_weight.to_string(),
        "font-style" => match style.font_style {
            FontStyle::Normal => "normal".to_string(),
            FontStyle::Italic => "italic".to_string(),
        },
        "text-decoration-line" => {
            let line = style.text_decoration_line;
            let words: Vec<&str> = [
                (line.underline, "underline"),
                (line.overline, "overline"),
                (line.line_through, "line-through"),
            ]
            .into_iter()
            .filter_map(|(on, word)| on.then_some(word))
            .collect();
            if words.is_empty() {
                "none".to_string()
            } else {
                words.join(" ")
            }
        }
        "width" => auto(style.width),
        "height" => auto(style.height),
        "max-width" => style.max_width.map_or("none".to_string(), length),
        "min-width" => length(style.min_width),
        "box-sizing" => style.box_sizing.as_css().to_string(),
        "text-align" => style.text_align.as_css().to_string(),
        "caption-side" => style.caption_side.as_css().to_string(),
        "list-style-type" => style.list_style_type.as_css().to_string(),
        "visibility" => style.visibility.as_css().to_string(),
        "position" => style.position.as_css().to_string(),
        "float" => style.float.as_css().to_string(),
        "clear" => style.clear.as_css().to_string(),
        "overflow-x" => style.overflow[0].as_css().to_string(),
        "overflow-y" => style.overflow[1].as_css().to_string(),
        "overflow" if style.overflow[0] == style.overflow[1] => {
            style.overflow[0].as_css().to_string()
        }
        "overflow" => format!(
            "{} {}",
            style.overflow[0].as_css(),
            style.overflow[1].as_css()
        ),
        "opacity" => number(style.opacity),
        "vertical-align" => style.vertical_align.as_css().to_string(),
        "flex-direction" => flex.direction.as_css().to_string(),
        "flex-wrap" => flex.wrap.as_css().to_string(),
        "justify-content" => flex.justify_content.as_css().to_string(),
        "align-content" => flex.align_content.as_css().to_string(),
        "align-items" => flex.align_items.as_css().to_string(),
        "align-self" => flex
            .align_self
            .map_or("auto", |align| align.as_css())
            .to_string(),
        "justify-items" => flex.justify_items.as_css().to_string(),
        "justify-self" => flex
            .justify_self
            .map_or("auto", |align| align.as_css())
            .to_string(),
        "flex-grow" => number(flex.grow),
        "flex-shrink" => number(flex.shrink),
        "flex-basis" => flex.basis.as_css(),
        "order" => flex.order.to_string(),
        "row-gap" => length(flex.row_gap),
        "column-gap" => length(flex.column_gap),
        _ => return sided(style, property),
    };
    Some(value)
}

/// The value of a property with one value for each side, such as
/// `margin-top` or `border-left-color`, or of `top`, `right`, `bottom` or
/// `left`.
fn sided(style: &ComputedStyle, property: &str) -> Option<String> {
    if let Some(side) = SIDES.iter().position(|&side| side == property) {
        return Some(auto(style.inset[side]));
    }
    let (side, value) = if let Some(rest) = property.strip_prefix("margin-") {
        (rest, "margin")
    } else if let Some(rest) = property.strip_prefix("padding-") {
        (rest, "padding")
    } else {
        // `border-top-width`: a side, then which part of its border.
        property.strip_prefix("border-")?.split_once('-')?
    };
    let index = SIDES.iter().position(|&name| name == side)?;
    Some(match value {
        "margin" => auto(style.margin[index]),
        "padding" => length(style.padding[index]),
        "style" => style.border_style[index].as_css().to_string(),
        // A border that isn't drawn is 0px wide, whatever its width says.
        "width" if !style.border_style[index].is_drawn() => "0px".to_string(),
        "width" => px(style.border_width[index]),
        "color" => match style.border_color[index] {
            Color::Rgba(color) => rgb(color),
            Color::CurrentColor => text_color(style),
        },
        _ => return None,
    })
}

/// The text colour. The default, which the page doesn't set, is black, as
/// in browsers.
fn text_color(style: &ComputedStyle) -> String {
    rgb(style.color.unwrap_or(Rgba {
        red: 0,
        green: 0,
        blue: 0,
        alpha: 255,
    }))
}

/// A colour as browsers write it: `rgb(255, 0, 0)`, or
/// `rgba(255, 0, 0, 0.5)` if it isn't opaque.
fn rgb(color: Rgba) -> String {
    let Rgba {
        red,
        green,
        blue,
        alpha,
    } = color;
    if alpha == 255 {
        return format!("rgb({red}, {green}, {blue})");
    }
    // The shortest decimal that stands for the same alpha, as browsers
    // write the one the page gave: 128 is 0.5, not 0.502.
    let alpha = (1..=3)
        .map(|digits| {
            let scale = 10f32.powi(digits);
            (f32::from(alpha) / 255.0 * scale).round() / scale
        })
        .find(|&decimal| (decimal * 255.0).round() == f32::from(alpha))
        .unwrap_or(f32::from(alpha) / 255.0);
    format!("rgba({red}, {green}, {blue}, {})", number(alpha))
}

/// A number as CSS writes it: `1`, `0.5`.
fn number(value: f32) -> String {
    format!("{value}")
}

/// Pixels as CSS writes them: `8px`, `12.5px`.
fn px(value: f32) -> String {
    format!("{}px", number(value))
}

fn length(value: LengthPercentage) -> String {
    match value {
        LengthPercentage::Px(value) => px(value),
        LengthPercentage::Percent(percent) => format!("{}%", number(percent)),
        LengthPercentage::Calc {
            px: amount,
            percent,
        } if amount < 0.0 => {
            format!("calc({}% - {})", number(percent), px(-amount))
        }
        LengthPercentage::Calc {
            px: amount,
            percent,
        } => {
            format!("calc({}% + {})", number(percent), px(amount))
        }
        LengthPercentage::Clamp { min, value, max } => crate::values::clamp_to_css(min, value, max),
    }
}

fn auto(value: LengthPercentageAuto) -> String {
    value.non_auto().map_or_else(|| "auto".to_string(), length)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Stylesheet, Viewport, compute_styles};
    use dom::Document;

    /// The computed values of `properties` for the element with `id="e"`.
    fn values(html: &str, css: &str, properties: &[&str]) -> Vec<String> {
        let document = Document::parse(html);
        let styles = compute_styles(&document, &[Stylesheet::parse(css)], &Viewport::default());
        let element = document.element_by_id("e").expect("an element with id e");
        let style = styles.get(element).expect("a style");
        properties
            .iter()
            .map(|&property| computed_value(style, property).unwrap_or_else(|| "?".to_string()))
            .collect()
    }

    #[test]
    fn values_are_written_as_browsers_write_them() {
        assert_eq!(
            values(
                "<p id=e>text</p>",
                "p { color: #f00; background-color: rgba(0, 0, 255, 0.5); font-weight: bold;
                     opacity: 0.25; display: flex; flex-grow: 2; text-decoration: underline;
                     overflow: hidden; float: left }",
                &[
                    "color",
                    "background-color",
                    "font-weight",
                    "opacity",
                    "display",
                    "flex-grow",
                    "text-decoration-line",
                    "overflow",
                    "overflow-y",
                    "float",
                    "font-size",
                ],
            ),
            [
                "rgb(255, 0, 0)",
                "rgba(0, 0, 255, 0.5)",
                "700",
                "0.25",
                "flex",
                "2",
                "underline",
                "hidden",
                "hidden",
                "left",
                "?"
            ]
        );
    }

    #[test]
    fn sides_are_given_one_at_a_time() {
        assert_eq!(
            values(
                "<div id=e></div>",
                "div { margin: 1px 2px 3px auto; padding: 5% 6px; border-top: 2px solid blue;
                       border-left-width: 9px; color: green; top: 4px; position: relative }",
                &[
                    "margin-top",
                    "margin-left",
                    "padding-top",
                    "padding-right",
                    "border-top-width",
                    "border-top-style",
                    "border-top-color",
                    // No style: not drawn, so 0px wide, in the text colour.
                    "border-left-width",
                    "border-left-color",
                    "top",
                    "left",
                    "border-middle-width",
                ],
            ),
            [
                "1px",
                "auto",
                "5%",
                "6px",
                "2px",
                "solid",
                "rgb(0, 0, 255)",
                "0px",
                "rgb(0, 128, 0)",
                "4px",
                "auto",
                "?"
            ]
        );
    }

    #[test]
    fn the_default_text_colour_is_black() {
        assert_eq!(
            values("<p id=e></p>", "", &["color", "background-color"]),
            ["rgb(0, 0, 0)", "rgba(0, 0, 0, 0)"]
        );
    }

    #[test]
    fn every_listed_property_has_a_value() {
        let document = Document::parse("<p id=e></p>");
        let styles = compute_styles(&document, &[], &Viewport::default());
        let element = document.element_by_id("e").expect("element");
        let style = styles.get(element).expect("style");
        for property in COMPUTED_PROPERTIES {
            assert!(computed_value(style, property).is_some(), "{property}");
        }
        let mut sorted = COMPUTED_PROPERTIES.to_vec();
        sorted.sort_unstable();
        assert_eq!(sorted, COMPUTED_PROPERTIES);
    }
}
