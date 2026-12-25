//! CSS properties and their values: the ones we support so far, and how to
//! parse them. Unsupported properties and invalid values are skipped.

use crate::calc::{self, Calc};
use cssparser::{Parser, Token};

use crate::flex::{FlexProperty, FlexValue};
use crate::grid::{GridProperty, GridValue};
use crate::selector::Error;

mod length;
pub use length::*;
mod border;
pub use border::*;
mod colors;
pub use colors::*;
mod boxes;
pub use boxes::*;
mod text;
pub use text::*;

/// One `property: value` pair from a rule or a `style` attribute.
#[derive(Debug, Clone, PartialEq)]
pub struct Declaration {
    /// The property and its value.
    pub value: Value,
    /// Whether it was marked `!important`.
    pub important: bool,
}

/// A supported property with its value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `display`.
    Display(Display),
    /// `white-space`.
    WhiteSpace(WhiteSpace),
    /// `color`: the text colour.
    Color(Color),
    /// `background-color`.
    BackgroundColor(Color),
    /// `background-image`: whether there is one.
    BackgroundImage(bool),
    /// The `background` shorthand: its colour, and whether it has an image.
    Background(Color, bool),
    /// `font-weight`.
    FontWeight(FontWeight),
    /// `font-style`.
    FontStyle(FontStyle),
    /// `text-decoration-line`, or the lines part of `text-decoration`.
    TextDecorationLine(TextDecorationLine),
    /// One of `margin-top`, `margin-right`, `margin-bottom` or
    /// `margin-left`.
    Margin(Side, LengthPercentageAuto),
    /// The `margin` shorthand: top, right, bottom and left.
    Margins([LengthPercentageAuto; 4]),
    /// One of `padding-top`, `padding-right`, `padding-bottom` or
    /// `padding-left`.
    Padding(Side, LengthPercentage),
    /// The `padding` shorthand: top, right, bottom and left.
    Paddings([LengthPercentage; 4]),
    /// `width`.
    Width(LengthPercentageAuto),
    /// `height`.
    Height(LengthPercentageAuto),
    /// `max-width`: `None` is `none`.
    MaxWidth(Option<LengthPercentage>),
    /// `min-width` (`auto` is 0).
    MinWidth(LengthPercentage),
    /// `box-sizing`.
    BoxSizing(BoxSizing),
    /// `text-align`.
    TextAlign(TextAlign),
    /// `caption-side`.
    CaptionSide(CaptionSide),
    /// `list-style-type`.
    ListStyleType(ListStyleType),
    /// `content`: what a `::before` or `::after` box holds, or `None` for
    /// `none` and `normal`, which make no box.
    Content(Option<Vec<ContentPart>>),
    /// `visibility`.
    Visibility(Visibility),
    /// `user-select`.
    UserSelect(UserSelect),
    /// `position`.
    Position(Position),
    /// `opacity`, from 0 to 1.
    Opacity(f32),
    /// `clip`: whether its rectangle is empty, hiding the element.
    Clip(bool),
    /// `clip-path`: whether its shape is empty, hiding the element.
    ClipPath(bool),
    /// `transform`: how far it moves the element.
    Transform(Translation),
    /// `fill`, for SVG shapes.
    Fill(Paint),
    /// `stroke`, for SVG shapes.
    Stroke(Paint),
    /// `float`.
    Float(Float),
    /// `clear`.
    Clear(Clear),
    /// `overflow-x`.
    OverflowX(Overflow),
    /// `overflow-y`.
    OverflowY(Overflow),
    /// The `overflow` shorthand: across, then down.
    Overflows([Overflow; 2]),
    /// One of `top`, `right`, `bottom` or `left`.
    Inset(Side, LengthPercentageAuto),
    /// The `inset` shorthand: top, right, bottom and left.
    Insets([LengthPercentageAuto; 4]),
    /// `vertical-align`.
    VerticalAlign(VerticalAlign),
    /// Any of the `border` properties: the parts of each side it sets.
    Border(BorderValue),
    /// Any of the flexbox properties: the parts it sets.
    Flex(FlexValue),
    /// Any of the grid properties: the parts it sets. Boxed, as it is
    /// much bigger than the other values.
    Grid(Box<GridValue>),
    /// `inherit`, `initial` or `unset`, which any property can take.
    Keyword(Property, CssWideKeyword),
    /// A custom property, such as `--accent: #36c`, which `var()` can use
    /// in other declarations.
    Custom {
        /// The name, with its `--`. Unlike other property names, it is
        /// case-sensitive.
        name: String,
        /// The value as written, without spaces around it.
        css: String,
    },
    /// A supported property whose value uses `var()`. Its value is parsed
    /// for each element, once the variables have been substituted.
    Unparsed {
        /// The name as written (in lower case), such as `background`.
        name: String,
        /// The property it sets.
        property: Property,
        /// The value as written.
        css: String,
    },
}

/// The properties we support.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Property {
    /// `display`.
    Display,
    /// `white-space`.
    WhiteSpace,
    /// `color`.
    Color,
    /// `background-color`.
    BackgroundColor,
    /// `background-image`.
    BackgroundImage,
    /// The `background` shorthand: its colour and image.
    Background,
    /// `font-weight`.
    FontWeight,
    /// `font-style`.
    FontStyle,
    /// `text-decoration-line`.
    TextDecorationLine,
    /// One side's margin.
    Margin(Side),
    /// All four margins, as in the `margin` shorthand.
    Margins,
    /// One side's padding.
    Padding(Side),
    /// All four paddings, as in the `padding` shorthand.
    Paddings,
    /// `width`.
    Width,
    /// `height`.
    Height,
    /// `max-width`.
    MaxWidth,
    /// `min-width`.
    MinWidth,
    /// `box-sizing`.
    BoxSizing,
    /// `text-align`.
    TextAlign,
    /// `caption-side`.
    CaptionSide,
    /// `list-style-type`, and the `list-style` shorthand, of which only the
    /// type is used.
    ListStyleType,
    /// `content`, for `::before` and `::after`.
    Content,
    /// `visibility`.
    Visibility,
    /// `user-select` (and `-webkit-user-select`).
    UserSelect,
    /// `position`.
    Position,
    /// `opacity`.
    Opacity,
    /// `clip`.
    Clip,
    /// `clip-path`.
    ClipPath,
    /// `transform`.
    Transform,
    /// `fill`.
    Fill,
    /// `stroke`.
    Stroke,
    /// `float`.
    Float,
    /// `clear`.
    Clear,
    /// `overflow-x`.
    OverflowX,
    /// `overflow-y`.
    OverflowY,
    /// Both, as in the `overflow` shorthand.
    Overflows,
    /// One of `top`, `right`, `bottom` or `left`.
    Inset(Side),
    /// All four, as in the `inset` shorthand.
    Insets,
    /// `vertical-align`.
    VerticalAlign,
    /// One of the `border` properties, such as `border-top-color`.
    Border(BorderProperty),
    /// One of the flexbox properties, such as `flex-grow` or `gap`.
    Flex(FlexProperty),
    /// One of the grid properties, such as `grid-template-columns`.
    Grid(GridProperty),
}

/// The keywords any property can take.
/// See <https://www.w3.org/TR/css-cascade-4/#defaulting-keywords>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CssWideKeyword {
    /// Take the parent's value.
    Inherit,
    /// Use the property's initial value.
    Initial,
    /// `inherit` for properties that inherit by default, else `initial`.
    Unset,
}

/// The property that a declaration called `name` (in lower case) sets, if
/// we support it. Shorthands such as `background` count as the one part of
/// them we support.
pub(crate) fn property_for_name(name: &str) -> Option<Property> {
    Some(match name {
        "display" => Property::Display,
        "white-space" => Property::WhiteSpace,
        "color" => Property::Color,
        "background-color" => Property::BackgroundColor,
        "background-image" => Property::BackgroundImage,
        "background" => Property::Background,
        "font-weight" => Property::FontWeight,
        "font-style" => Property::FontStyle,
        "text-decoration-line" | "text-decoration" => Property::TextDecorationLine,
        "margin" => Property::Margins,
        "margin-top" => Property::Margin(Side::Top),
        "margin-right" => Property::Margin(Side::Right),
        "margin-bottom" => Property::Margin(Side::Bottom),
        "margin-left" => Property::Margin(Side::Left),
        "padding" => Property::Paddings,
        "padding-top" => Property::Padding(Side::Top),
        "padding-right" => Property::Padding(Side::Right),
        "padding-bottom" => Property::Padding(Side::Bottom),
        "padding-left" => Property::Padding(Side::Left),
        "width" => Property::Width,
        "height" => Property::Height,
        "max-width" => Property::MaxWidth,
        "min-width" => Property::MinWidth,
        "box-sizing" => Property::BoxSizing,
        "text-align" => Property::TextAlign,
        "caption-side" => Property::CaptionSide,
        "list-style-type" | "list-style" => Property::ListStyleType,
        "content" => Property::Content,
        "visibility" => Property::Visibility,
        "user-select" | "-webkit-user-select" => Property::UserSelect,
        "position" => Property::Position,
        "opacity" => Property::Opacity,
        "clip" => Property::Clip,
        "clip-path" | "-webkit-clip-path" => Property::ClipPath,
        "transform" | "-webkit-transform" => Property::Transform,
        "fill" => Property::Fill,
        "stroke" => Property::Stroke,
        "float" => Property::Float,
        "clear" => Property::Clear,
        "overflow-x" => Property::OverflowX,
        "overflow-y" => Property::OverflowY,
        "overflow" => Property::Overflows,
        "top" => Property::Inset(Side::Top),
        "right" => Property::Inset(Side::Right),
        "bottom" => Property::Inset(Side::Bottom),
        "left" => Property::Inset(Side::Left),
        "inset" => Property::Insets,
        "vertical-align" => Property::VerticalAlign,
        _ => {
            return BorderProperty::from_name(name)
                .map(Property::Border)
                .or_else(|| FlexProperty::from_name(name).map(Property::Flex))
                .or_else(|| GridProperty::from_name(name).map(Property::Grid));
        }
    })
}

/// Parses the value of the property called `name` (in lower case).
///
/// Fails for unsupported properties and invalid values, so the declaration
/// is skipped.
pub(crate) fn parse_value(name: &str, input: &mut Parser) -> Result<Value, Error> {
    let Some(property) = property_for_name(name) else {
        return Err(input.new_error_for_next_token());
    };

    // `inherit`, `initial` and `unset` work for every property.
    if let Ok(keyword) = input.try_parse(parse_css_wide_keyword) {
        input.expect_exhausted()?;
        return Ok(Value::Keyword(property, keyword));
    }

    let value = match name {
        "display" => Value::Display(parse_display(input)?),
        "white-space" => Value::WhiteSpace(parse_white_space(input)?),
        "color" => Value::Color(parse_color(input)?),
        "background-color" => Value::BackgroundColor(parse_color(input)?),
        "background-image" => Value::BackgroundImage(parse_background_image(input)?),
        "background" => {
            let (color, image) = parse_background_shorthand(input)?;
            Value::Background(color, image)
        }
        "font-weight" => Value::FontWeight(parse_font_weight(input)?),
        "font-style" => Value::FontStyle(parse_font_style(input)?),
        "text-decoration-line" => Value::TextDecorationLine(parse_decoration_line(input, false)?),
        "text-decoration" => Value::TextDecorationLine(parse_decoration_line(input, true)?),
        "list-style" => Value::ListStyleType(parse_list_style(input)?),
        _ => match property {
            Property::Margin(side) => Value::Margin(side, parse_length_percentage_auto(input)?),
            Property::Margins => Value::Margins(parse_four(input, parse_length_percentage_auto)?),
            Property::Padding(side) => Value::Padding(side, parse_padding(input)?),
            Property::Paddings => Value::Paddings(parse_four(input, parse_padding)?),
            Property::Width => Value::Width(parse_size(input)?),
            Property::Height => Value::Height(parse_size(input)?),
            Property::MaxWidth => Value::MaxWidth(parse_max_width(input)?),
            Property::MinWidth => Value::MinWidth(parse_min_width(input)?),
            Property::BoxSizing => Value::BoxSizing(parse_box_sizing(input)?),
            Property::TextAlign => Value::TextAlign(parse_text_align(input)?),
            Property::CaptionSide => Value::CaptionSide(parse_caption_side(input)?),
            Property::ListStyleType => Value::ListStyleType(parse_list_style_type(input)?),
            Property::Content => Value::Content(parse_content(input)?),
            Property::Visibility => Value::Visibility(parse_visibility(input)?),
            Property::UserSelect => Value::UserSelect(parse_user_select(input)?),
            Property::Position => Value::Position(parse_position(input)?),
            Property::Opacity => Value::Opacity(parse_opacity(input)?),
            Property::Clip => Value::Clip(parse_clip(input)?),
            Property::ClipPath => Value::ClipPath(parse_clip_path(input)?),
            Property::Transform => Value::Transform(parse_transform(input)?),
            Property::Fill => Value::Fill(parse_paint(input)?),
            Property::Stroke => Value::Stroke(parse_paint(input)?),
            Property::Float => Value::Float(parse_float(input)?),
            Property::Clear => Value::Clear(parse_clear(input)?),
            Property::OverflowX => Value::OverflowX(parse_overflow(input)?),
            Property::OverflowY => Value::OverflowY(parse_overflow(input)?),
            Property::Overflows => {
                // One value is for both.
                let x = parse_overflow(input)?;
                let y = input.try_parse(parse_overflow).unwrap_or(x);
                Value::Overflows([x, y])
            }
            Property::Inset(side) => Value::Inset(side, parse_length_percentage_auto(input)?),
            Property::Insets => Value::Insets(parse_four(input, parse_length_percentage_auto)?),
            Property::VerticalAlign => Value::VerticalAlign(parse_vertical_align(input)?),
            Property::Border(property) => Value::Border(parse_border(property, input)?),
            Property::Flex(property) => Value::Flex(crate::flex::parse(property, input)?),
            Property::Grid(property) => Value::Grid(Box::new(crate::grid::parse(property, input)?)),
            _ => return Err(input.new_error_for_next_token()),
        },
    };
    input.expect_exhausted()?;
    Ok(value)
}

fn parse_css_wide_keyword(input: &mut Parser) -> Result<CssWideKeyword, Error> {
    let ident = input.expect_ident_cloned()?;
    match ident.to_ascii_lowercase().as_str() {
        "inherit" => Ok(CssWideKeyword::Inherit),
        "initial" => Ok(CssWideKeyword::Initial),
        "unset" | "revert" | "revert-layer" => Ok(CssWideKeyword::Unset),
        _ => Err(input.new_error_for_next_token()),
    }
}
