//! CSS properties and their values: the ones we support so far, and how to
//! parse them. Unsupported properties and invalid values are skipped.

use crate::calc::{self, Calc};
use cssparser::{Parser, Token};

use crate::flex::{FlexProperty, FlexValue};
use crate::grid::{GridProperty, GridValue};
use crate::selector::Error;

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
    /// `position`.
    Position(Position),
    /// `opacity`, from 0 to 1.
    Opacity(f32),
    /// `clip`: whether its rectangle is empty, hiding the element.
    Clip(bool),
    /// `clip-path`: whether its shape is empty, hiding the element.
    ClipPath(bool),
    /// `transform`: whether it moves the element by its own width or
    /// height, or more.
    Transform(bool),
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

/// Which sides and parts a `border` property sets. `border` sets every
/// part of every side, `border-top` every part of the top,
/// `border-style` the style of every side, and `border-top-style` one.
/// See https://www.w3.org/TR/css-backgrounds-3/#borders
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BorderProperty {
    /// The sides set, top, right, bottom and left.
    pub sides: [bool; 4],
    /// Whether the style (`solid`...) is set.
    pub style: bool,
    /// Whether the width is set.
    pub width: bool,
    /// Whether the colour is set.
    pub color: bool,
}

impl BorderProperty {
    /// The property called `name`, if it is a `border` property we support.
    fn from_name(name: &str) -> Option<BorderProperty> {
        let rest = name.strip_prefix("border")?;
        let (sides, rest) = match rest.split_once('-').map_or(("", rest), |(_, after)| {
            after
                .split_once('-')
                .map_or((after, ""), |(side, part)| (side, part))
        }) {
            ("top", part) => ([true, false, false, false], part),
            ("right", part) => ([false, true, false, false], part),
            ("bottom", part) => ([false, false, true, false], part),
            ("left", part) => ([false, false, false, true], part),
            ("", "") => ([true; 4], ""),
            (part, "") => ([true; 4], part),
            _ => return None,
        };
        let (style, width, color) = match rest {
            "" => (true, true, true),
            "style" => (true, false, false),
            "width" => (false, true, false),
            "color" => (false, false, true),
            _ => return None,
        };
        Some(BorderProperty {
            sides,
            style,
            width,
            color,
        })
    }
}

/// The value of a `border` property: for each side (top, right, bottom,
/// left), the parts it sets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderValue {
    /// Each side's style, if set.
    pub styles: [Option<BorderStyle>; 4],
    /// Each side's width in pixels, if set.
    pub widths: [Option<f32>; 4],
    /// Each side's colour, if set.
    pub colors: [Option<Color>; 4],
}

/// Values of `border-style`.
/// See https://www.w3.org/TR/css-backgrounds-3/#border-style
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorderStyle {
    /// `none`: no border.
    None,
    /// `hidden`: no border, and none from the cells around it either.
    Hidden,
    /// `dotted`.
    Dotted,
    /// `dashed`.
    Dashed,
    /// `solid`.
    Solid,
    /// `double`.
    Double,
    /// `groove`.
    Groove,
    /// `ridge`.
    Ridge,
    /// `inset`.
    Inset,
    /// `outset`.
    Outset,
}

impl BorderStyle {
    /// The value as written in CSS, such as `solid`.
    pub fn as_css(self) -> &'static str {
        match self {
            BorderStyle::None => "none",
            BorderStyle::Hidden => "hidden",
            BorderStyle::Dotted => "dotted",
            BorderStyle::Dashed => "dashed",
            BorderStyle::Solid => "solid",
            BorderStyle::Double => "double",
            BorderStyle::Groove => "groove",
            BorderStyle::Ridge => "ridge",
            BorderStyle::Inset => "inset",
            BorderStyle::Outset => "outset",
        }
    }

    /// Whether a border in this style is drawn (given a width).
    pub fn is_drawn(self) -> bool {
        !matches!(self, BorderStyle::None | BorderStyle::Hidden)
    }
}

/// The width `border-width: medium` stands for, and the initial width.
pub const MEDIUM_BORDER: f32 = 3.0;

/// A side of a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)] // The names say what they are.
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    /// The sides in the order CSS shorthands list them.
    pub const ALL: [Side; 4] = [Side::Top, Side::Right, Side::Bottom, Side::Left];

    /// The side's position in [`Side::ALL`], and in the arrays of
    /// [`Value::Margins`] and [`Value::Paddings`].
    pub fn index(self) -> usize {
        match self {
            Side::Top => 0,
            Side::Right => 1,
            Side::Bottom => 2,
            Side::Left => 3,
        }
    }
}

/// Pixels plus a percentage of what layout measures a length against,
/// such as `calc(100% - 2em)`: a part of a `clamp()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Linear {
    /// The pixels. Infinite for no bound, in a clamp.
    pub px: f32,
    /// The percentage, such as 100.0 for `100%`.
    pub percent: f32,
}

impl Linear {
    /// The length in pixels, with the percentage taken of `basis`.
    pub fn resolve(self, basis: f32) -> f32 {
        if self.percent == 0.0 {
            // Even when `basis` is infinite, or `px` is.
            return self.px;
        }
        self.px + basis * self.percent / 100.0
    }

    /// This plus `other`.
    pub(crate) fn plus(self, other: Linear) -> Linear {
        Linear {
            px: self.px + other.px,
            percent: self.percent + other.percent,
        }
    }

    /// This times `factor`.
    pub(crate) fn times(self, factor: f32) -> Linear {
        Linear {
            px: self.px * factor,
            percent: self.percent * factor,
        }
    }

    /// The value as CSS, like `16px`, `50%` or `100% - 32px`, for inside a
    /// math function.
    fn to_css(self) -> String {
        match (self.px, self.percent) {
            (px, 0.0) => format!("{px}px"),
            (0.0, percent) => format!("{percent}%"),
            (px, percent) if px < 0.0 => format!("{percent}% - {}px", -px),
            (px, percent) => format!("{percent}% + {px}px"),
        }
    }
}

/// A length in CSS pixels, or a percentage of the containing block's
/// width (as for padding).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LengthPercentage {
    /// CSS pixels.
    Px(f32),
    /// A percentage, such as 50.0 for `50%`.
    Percent(f32),
    /// Pixels plus a percentage, from `calc()`, such as
    /// `calc(100% - 2em)`.
    Calc {
        /// The pixels.
        px: f32,
        /// The percentage, such as 100.0 for `100%`.
        percent: f32,
    },
    /// A length kept between two others, from `clamp()`, `min()` or
    /// `max()`, such as `min(100%, 600px)`: `value`, but no more than `max`
    /// and no less than `min`, which wins if they cross. A bound that
    /// isn't there is infinite.
    Clamp {
        /// The lower bound.
        min: Linear,
        /// The length.
        value: Linear,
        /// The upper bound.
        max: Linear,
    },
}

impl LengthPercentage {
    /// The length in pixels, with a percentage taken of `basis`.
    pub fn resolve(self, basis: f32) -> f32 {
        match self {
            LengthPercentage::Px(px) => px,
            LengthPercentage::Percent(percent) => basis * percent / 100.0,
            LengthPercentage::Calc { px, percent } => px + basis * percent / 100.0,
            LengthPercentage::Clamp { min, value, max } => value
                .resolve(basis)
                .min(max.resolve(basis))
                .max(min.resolve(basis)),
        }
    }

    /// The length in pixels, if it doesn't depend on what it is measured
    /// against.
    pub fn px(self) -> Option<f32> {
        match self {
            LengthPercentage::Px(px) => Some(px),
            LengthPercentage::Percent(_)
            | LengthPercentage::Calc { .. }
            | LengthPercentage::Clamp { .. } => None,
        }
    }

    /// Whether it is more than pixels: whether it depends on what it is
    /// measured against.
    pub fn has_percentage(self) -> bool {
        self.px().is_none()
    }

    /// The value as CSS, like `16px`, `50%` or `calc(100% - 32px)`.
    pub fn to_css(self) -> String {
        match self {
            LengthPercentage::Px(px) => format!("{px}px"),
            LengthPercentage::Percent(percent) => format!("{percent}%"),
            LengthPercentage::Calc { px, percent } if px < 0.0 => {
                format!("calc({percent}% - {}px)", -px)
            }
            LengthPercentage::Calc { px, percent } => format!("calc({percent}% + {px}px)"),
            LengthPercentage::Clamp { min, value, max } => clamp_to_css(min, value, max),
        }
    }
}

/// A clamp as CSS: `min(...)`, `max(...)` or `clamp(...)`, depending on
/// which bounds it has.
pub(crate) fn clamp_to_css(min: Linear, value: Linear, max: Linear) -> String {
    let (value, min_css, max_css) = (value.to_css(), min.to_css(), max.to_css());
    match (min.px.is_infinite(), max.px.is_infinite()) {
        (true, true) => format!("calc({value})"),
        (true, false) => format!("min({value}, {max_css})"),
        (false, true) => format!("max({value}, {min_css})"),
        (false, false) => format!("clamp({min_css}, {value}, {max_css})"),
    }
}

/// A length, a percentage or `auto` (as for margins and `width`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LengthPercentageAuto {
    /// Worked out by layout.
    Auto,
    /// CSS pixels.
    Px(f32),
    /// A percentage, such as 50.0 for `50%`.
    Percent(f32),
    /// Pixels plus a percentage, from `calc()`.
    Calc {
        /// The pixels.
        px: f32,
        /// The percentage, such as 100.0 for `100%`.
        percent: f32,
    },
    /// A length kept between two others, from `clamp()`, `min()` or
    /// `max()`: see [`LengthPercentage::Clamp`].
    Clamp {
        /// The lower bound.
        min: Linear,
        /// The length.
        value: Linear,
        /// The upper bound.
        max: Linear,
    },
}

impl LengthPercentageAuto {
    /// The length or percentage, or `None` for `auto`.
    pub fn non_auto(self) -> Option<LengthPercentage> {
        match self {
            LengthPercentageAuto::Auto => None,
            LengthPercentageAuto::Px(px) => Some(LengthPercentage::Px(px)),
            LengthPercentageAuto::Percent(percent) => Some(LengthPercentage::Percent(percent)),
            LengthPercentageAuto::Calc { px, percent } => {
                Some(LengthPercentage::Calc { px, percent })
            }
            LengthPercentageAuto::Clamp { min, value, max } => {
                Some(LengthPercentage::Clamp { min, value, max })
            }
        }
    }

    /// The length in pixels, with a percentage taken of `basis`, or `None`
    /// for `auto`.
    pub fn resolve(self, basis: f32) -> Option<f32> {
        self.non_auto().map(|length| length.resolve(basis))
    }
}

impl From<LengthPercentage> for LengthPercentageAuto {
    fn from(length: LengthPercentage) -> Self {
        match length {
            LengthPercentage::Px(px) => LengthPercentageAuto::Px(px),
            LengthPercentage::Percent(percent) => LengthPercentageAuto::Percent(percent),
            LengthPercentage::Calc { px, percent } => LengthPercentageAuto::Calc { px, percent },
            LengthPercentage::Clamp { min, value, max } => {
                LengthPercentageAuto::Clamp { min, value, max }
            }
        }
    }
}

/// Values of `box-sizing`: which box `width`, `min-width` and `max-width`
/// measure. See https://www.w3.org/TR/css-sizing-3/#box-sizing
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxSizing {
    /// `content-box`: the content only.
    ContentBox,
    /// `border-box`: the content, padding and border.
    BorderBox,
}

impl BoxSizing {
    /// The value as written in CSS, such as `border-box`.
    pub fn as_css(self) -> &'static str {
        match self {
            BoxSizing::ContentBox => "content-box",
            BoxSizing::BorderBox => "border-box",
        }
    }
}

/// Values of `text-align`. See https://www.w3.org/TR/css-text-3/#text-align-property
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    /// `start` or `left`: lines start at the left (for left-to-right text).
    Start,
    /// `end` or `right`.
    End,
    /// `center`.
    Center,
    /// `justify`: spread lines to fill the width, except the last.
    Justify,
}

impl TextAlign {
    /// The value as written in CSS, such as `center`.
    pub fn as_css(self) -> &'static str {
        match self {
            TextAlign::Start => "start",
            TextAlign::End => "end",
            TextAlign::Center => "center",
            TextAlign::Justify => "justify",
        }
    }
}

/// Values of `visibility`.
/// See https://www.w3.org/TR/css-display-3/#visibility
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    /// `visible`.
    Visible,
    /// `hidden`: not shown.
    Hidden,
    /// `collapse`: like `hidden`, for what we lay out.
    Collapse,
}

impl Visibility {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match self {
            Visibility::Visible => "visible",
            Visibility::Hidden => "hidden",
            Visibility::Collapse => "collapse",
        }
    }
}

/// Values of `position`: how a box is placed.
/// See https://www.w3.org/TR/css-position-3/#position-property
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    /// `static`: where the normal flow puts it.
    Static,
    /// `relative`: where the normal flow puts it, then moved by `top`,
    /// `left` and so on.
    Relative,
    /// `absolute`: out of the normal flow, placed in its nearest
    /// positioned ancestor.
    Absolute,
    /// `fixed`: out of the normal flow, placed in the page.
    Fixed,
    /// `sticky`: where the normal flow puts it (it would stick to the edge
    /// of the screen as the page scrolls, which a terminal page can't).
    Sticky,
}

impl Position {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match self {
            Position::Static => "static",
            Position::Relative => "relative",
            Position::Absolute => "absolute",
            Position::Fixed => "fixed",
            Position::Sticky => "sticky",
        }
    }

    /// Whether it takes the box out of the normal flow.
    pub fn is_out_of_flow(self) -> bool {
        matches!(self, Position::Absolute | Position::Fixed)
    }
}

/// Values of `float`: which side of its container a box is moved to, with
/// text wrapping around it. (`inline-start` and `inline-end` are `left` and
/// `right`, as text runs left to right.)
/// See https://www.w3.org/TR/CSS2/visuren.html#float-position
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Float {
    /// `none`: not floated.
    None,
    /// `left`.
    Left,
    /// `right`.
    Right,
}

impl Float {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match self {
            Float::None => "none",
            Float::Left => "left",
            Float::Right => "right",
        }
    }
}

/// Values of `clear`: which floats before a box it must go below.
/// See https://www.w3.org/TR/CSS2/visuren.html#flow-control
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clear {
    /// `none`: it may sit beside floats.
    None,
    /// `left`: below left floats.
    Left,
    /// `right`: below right floats.
    Right,
    /// `both`: below all floats.
    Both,
}

impl Clear {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match self {
            Clear::None => "none",
            Clear::Left => "left",
            Clear::Right => "right",
            Clear::Both => "both",
        }
    }

    /// Whether it clears floats on that side: left if `left`, otherwise
    /// right.
    pub fn clears(self, left: bool) -> bool {
        match self {
            Clear::None => false,
            Clear::Left => left,
            Clear::Right => !left,
            Clear::Both => true,
        }
    }
}

/// Values of `overflow-x` and `overflow-y`: what happens to content too
/// big for its box. Nothing is cut off or scrolled yet; a value other
/// than `visible` or `clip` only makes the box contain its floats.
/// See https://www.w3.org/TR/css-overflow-3/#overflow-properties
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overflow {
    /// `visible`.
    Visible,
    /// `hidden`.
    Hidden,
    /// `clip`.
    Clip,
    /// `scroll`.
    Scroll,
    /// `auto`.
    Auto,
}

impl Overflow {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match self {
            Overflow::Visible => "visible",
            Overflow::Hidden => "hidden",
            Overflow::Clip => "clip",
            Overflow::Scroll => "scroll",
            Overflow::Auto => "auto",
        }
    }

    /// Whether a box with it is a scroll container, which lays out its
    /// content on its own and contains the floats in it.
    pub fn is_scroll_container(self) -> bool {
        matches!(self, Overflow::Hidden | Overflow::Scroll | Overflow::Auto)
    }
}

/// Values of `caption-side`: which side of its table a caption goes on.
/// See https://www.w3.org/TR/css-tables-3/#caption-side
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptionSide {
    /// `top`: above the table.
    Top,
    /// `bottom`: below it.
    Bottom,
}

impl CaptionSide {
    /// The value as written in CSS, such as `bottom`.
    pub fn as_css(self) -> &'static str {
        match self {
            CaptionSide::Top => "top",
            CaptionSide::Bottom => "bottom",
        }
    }
}

/// A part of the `content` of a `::before` or `::after` box.
/// See https://www.w3.org/TR/css-content-3/#content-property
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentPart {
    /// A string.
    Text(String),
    /// `attr(name)`: the value of the element's attribute.
    Attribute(String),
    /// `open-quote`.
    OpenQuote,
    /// `close-quote`.
    CloseQuote,
}

impl ContentPart {
    /// The part as written in CSS.
    pub fn as_css(&self) -> String {
        match self {
            ContentPart::Text(text) => format!("{text:?}"),
            ContentPart::Attribute(name) => format!("attr({name})"),
            ContentPart::OpenQuote => "open-quote".to_string(),
            ContentPart::CloseQuote => "close-quote".to_string(),
        }
    }
}

/// Values of `list-style-type`: the marker before a list item.
/// See https://www.w3.org/TR/css-lists-3/#text-markers and
/// https://www.w3.org/TR/css-counter-styles-3/#predefined-counters
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListStyleType {
    /// `none`: no marker.
    None,
    /// `disc`, a filled circle, shown as `*`.
    Disc,
    /// `circle`, an empty one, shown as `o`.
    Circle,
    /// `square`, shown as `+`.
    Square,
    /// `decimal`: 1, 2, 3. Also used for the counter styles we don't know,
    /// as the spec says.
    Decimal,
    /// `decimal-leading-zero`: 01, 02, 03.
    DecimalLeadingZero,
    /// `lower-alpha` or `lower-latin`: a, b, c.
    LowerAlpha,
    /// `upper-alpha` or `upper-latin`: A, B, C.
    UpperAlpha,
    /// `lower-roman`: i, ii, iii.
    LowerRoman,
    /// `upper-roman`: I, II, III.
    UpperRoman,
}

impl ListStyleType {
    /// The value as written in CSS, such as `square`.
    pub fn as_css(self) -> &'static str {
        match self {
            ListStyleType::None => "none",
            ListStyleType::Disc => "disc",
            ListStyleType::Circle => "circle",
            ListStyleType::Square => "square",
            ListStyleType::Decimal => "decimal",
            ListStyleType::DecimalLeadingZero => "decimal-leading-zero",
            ListStyleType::LowerAlpha => "lower-alpha",
            ListStyleType::UpperAlpha => "upper-alpha",
            ListStyleType::LowerRoman => "lower-roman",
            ListStyleType::UpperRoman => "upper-roman",
        }
    }

    /// The marker for the item numbered `number` (counted from 1), with
    /// the space after it, such as `* ` or `3. `; `None` for no marker.
    pub fn marker(self, number: i64) -> Option<String> {
        let numbered = |text: String| Some(format!("{text}. "));
        match self {
            ListStyleType::None => None,
            ListStyleType::Disc => Some("* ".to_string()),
            ListStyleType::Circle => Some("o ".to_string()),
            ListStyleType::Square => Some("+ ".to_string()),
            ListStyleType::Decimal => numbered(number.to_string()),
            ListStyleType::DecimalLeadingZero if (0..10).contains(&number) => {
                numbered(format!("0{number}"))
            }
            ListStyleType::DecimalLeadingZero => numbered(number.to_string()),
            ListStyleType::LowerAlpha => numbered(alphabetic(number)),
            ListStyleType::UpperAlpha => numbered(alphabetic(number).to_uppercase()),
            ListStyleType::LowerRoman => numbered(roman(number)),
            ListStyleType::UpperRoman => numbered(roman(number).to_uppercase()),
        }
    }
}

/// `number` in letters: a to z, then aa, ab... Numbers below 1 have no
/// letters, so they are written in digits, as the spec's fallback says.
/// See https://www.w3.org/TR/css-counter-styles-3/#alphabetic-system
fn alphabetic(number: i64) -> String {
    if number < 1 {
        return number.to_string();
    }
    let mut letters = Vec::new();
    let mut rest = number;
    while rest > 0 {
        rest -= 1;
        letters.push(char::from(b'a' + (rest % 26) as u8));
        rest /= 26;
    }
    letters.iter().rev().collect()
}

/// `number` in lower-case roman numerals, from 1 to 3999; others in
/// digits, as the spec's fallback says.
/// See https://www.w3.org/TR/css-counter-styles-3/#simple-numeric
fn roman(number: i64) -> String {
    if !(1..=3999).contains(&number) {
        return number.to_string();
    }
    const NUMERALS: [(i64, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut text = String::new();
    let mut rest = number;
    for (value, numeral) in NUMERALS {
        while rest >= value {
            text.push_str(numeral);
            rest -= value;
        }
    }
    text
}

/// Values of `vertical-align`, as they affect table cells: where a cell's
/// content goes in a row taller than it.
/// See https://www.w3.org/TR/CSS2/tables.html#height-layout
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerticalAlign {
    /// `baseline`: the first lines of the row's cells line up, which in a
    /// terminal, where every line is the same height, is the top. Also
    /// `sub`, `super`, `text-top`, `text-bottom` and lengths, which only
    /// move inline content.
    Baseline,
    /// `top`.
    Top,
    /// `middle`.
    Middle,
    /// `bottom`.
    Bottom,
}

impl VerticalAlign {
    /// The value as written in CSS, such as `middle`.
    pub fn as_css(self) -> &'static str {
        match self {
            VerticalAlign::Baseline => "baseline",
            VerticalAlign::Top => "top",
            VerticalAlign::Middle => "middle",
            VerticalAlign::Bottom => "bottom",
        }
    }
}

/// The keywords any property can take.
/// See https://www.w3.org/TR/css-cascade-4/#defaulting-keywords
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CssWideKeyword {
    /// Take the parent's value.
    Inherit,
    /// Use the property's initial value.
    Initial,
    /// `inherit` for properties that inherit by default, else `initial`.
    Unset,
}

/// Values of `display`. See https://www.w3.org/TR/css-display-3/
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)] // The names say what they are.
pub enum Display {
    None,
    Contents,
    Inline,
    Block,
    InlineBlock,
    FlowRoot,
    ListItem,
    Flex,
    InlineFlex,
    Grid,
    InlineGrid,
    Table,
    InlineTable,
    TableRowGroup,
    TableHeaderGroup,
    TableFooterGroup,
    TableRow,
    TableCell,
    TableColumnGroup,
    TableColumn,
    TableCaption,
}

impl Display {
    /// The value as written in CSS, such as `inline-block`.
    pub fn as_css(self) -> &'static str {
        match self {
            Display::None => "none",
            Display::Contents => "contents",
            Display::Inline => "inline",
            Display::Block => "block",
            Display::InlineBlock => "inline-block",
            Display::FlowRoot => "flow-root",
            Display::ListItem => "list-item",
            Display::Flex => "flex",
            Display::InlineFlex => "inline-flex",
            Display::Grid => "grid",
            Display::InlineGrid => "inline-grid",
            Display::Table => "table",
            Display::InlineTable => "inline-table",
            Display::TableRowGroup => "table-row-group",
            Display::TableHeaderGroup => "table-header-group",
            Display::TableFooterGroup => "table-footer-group",
            Display::TableRow => "table-row",
            Display::TableCell => "table-cell",
            Display::TableColumnGroup => "table-column-group",
            Display::TableColumn => "table-column",
            Display::TableCaption => "table-caption",
        }
    }
}

/// Values of `white-space`. See https://www.w3.org/TR/css-text-3/#white-space-property
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhiteSpace {
    /// Collapse spaces and wrap lines.
    Normal,
    /// Keep spaces and line breaks; do not wrap.
    Pre,
    /// Collapse spaces; do not wrap.
    Nowrap,
    /// Keep spaces and line breaks; wrap.
    PreWrap,
    /// Collapse spaces but keep line breaks; wrap.
    PreLine,
    /// Like `pre-wrap`, but spaces at the end of a line take up room.
    BreakSpaces,
}

impl WhiteSpace {
    /// The value as written in CSS, such as `pre-wrap`.
    pub fn as_css(self) -> &'static str {
        match self {
            WhiteSpace::Normal => "normal",
            WhiteSpace::Pre => "pre",
            WhiteSpace::Nowrap => "nowrap",
            WhiteSpace::PreWrap => "pre-wrap",
            WhiteSpace::PreLine => "pre-line",
            WhiteSpace::BreakSpaces => "break-spaces",
        }
    }
}

/// A colour, as red, green, blue and alpha (opacity) from 0 to 255.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    /// Red.
    pub red: u8,
    /// Green.
    pub green: u8,
    /// Blue.
    pub blue: u8,
    /// Alpha: 0 is fully transparent, 255 fully opaque.
    pub alpha: u8,
}

/// A colour value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    /// A fixed colour.
    Rgba(Rgba),
    /// `currentcolor`: the element's `color`.
    CurrentColor,
}

/// How an SVG shape is painted, with `fill` or `stroke`.
/// See https://svgwg.org/svg2-draft/painting.html#SpecifyingPaint
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Paint {
    /// `none`: not painted.
    None,
    /// A colour.
    Color(Rgba),
    /// `currentColor`: the element's `color`, where it is used (an element
    /// inside that sets its own `color` paints in that).
    CurrentColor,
}

impl Paint {
    /// The paint as an SVG attribute value.
    pub fn as_svg(self) -> String {
        match self {
            Paint::None => "none".to_string(),
            Paint::CurrentColor => "currentColor".to_string(),
            Paint::Color(color) => format!(
                "rgba({},{},{},{})",
                color.red,
                color.green,
                color.blue,
                f32::from(color.alpha) / 255.0
            ),
        }
    }
}

/// Values of `font-weight`. See https://www.w3.org/TR/css-fonts-4/#font-weight-prop
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontWeight {
    /// A weight from 1 to 1000. `normal` is 400 and `bold` is 700.
    Weight(u16),
    /// Bolder than the parent.
    Bolder,
    /// Lighter than the parent.
    Lighter,
}

/// Values of `font-style`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontStyle {
    /// Upright.
    Normal,
    /// `italic` or `oblique`.
    Italic,
}

/// Values of `text-decoration-line`: which lines to draw.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextDecorationLine {
    /// A line under the text.
    pub underline: bool,
    /// A line over the text.
    pub overline: bool,
    /// A line through the text.
    pub line_through: bool,
}

/// The property that a declaration called `name` (in lower case) sets, if
/// we support it. Shorthands such as `background` count as the one part of
/// them we support.
pub(crate) fn property_for_name(name: &str) -> Option<Property> {
    Some(match name {
        "display" => Property::Display,
        "white-space" => Property::WhiteSpace,
        "color" => Property::Color,
        "background-color" | "background" => Property::BackgroundColor,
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
        "background" => Value::BackgroundColor(parse_background_shorthand(input)?),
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

/// Parses a length (`12px`, `1.5em`, a plain `0`) or a percentage. Negative
/// values are allowed here; callers that forbid them check.
pub(crate) fn parse_length_percentage(input: &mut Parser) -> Result<LengthPercentage, Error> {
    let token = input.next()?.clone();
    match token {
        Token::Dimension { value, unit, .. } => {
            crate::media::length_in_pixels(value, &unit.to_ascii_lowercase())
                .map(LengthPercentage::Px)
                .ok_or_else(|| input.new_error_for_next_token())
        }
        Token::Percentage { unit_value, .. } => Ok(LengthPercentage::Percent(unit_value * 100.0)),
        // A unitless length is allowed only for zero.
        Token::Number { value: 0.0, .. } => Ok(LengthPercentage::Px(0.0)),
        Token::Function(name) if calc::is_math_function(&name) => {
            match input.parse_nested_block(|input| calc::parse_math_function(&name, input))? {
                Calc::Length(Linear { px, percent: 0.0 }) => Ok(LengthPercentage::Px(px)),
                Calc::Length(Linear { px: 0.0, percent }) => Ok(LengthPercentage::Percent(percent)),
                Calc::Length(Linear { px, percent }) => Ok(LengthPercentage::Calc { px, percent }),
                Calc::Clamp { min, value, max } => Ok(LengthPercentage::Clamp { min, value, max }),
                // A number is not a length, even 0.
                Calc::Number(_) => Err(input.new_error_for_next_token()),
            }
        }
        _ => Err(input.new_error_for_next_token()),
    }
}

/// Parses a length, a percentage or `auto`.
fn parse_length_percentage_auto(input: &mut Parser) -> Result<LengthPercentageAuto, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("auto"))
        .is_ok()
    {
        return Ok(LengthPercentageAuto::Auto);
    }
    Ok(parse_length_percentage(input)?.into())
}

/// Parses a padding: a length or percentage that is not negative.
fn parse_padding(input: &mut Parser) -> Result<LengthPercentage, Error> {
    let value = parse_length_percentage(input)?;
    match value {
        LengthPercentage::Px(amount) | LengthPercentage::Percent(amount) if amount < 0.0 => {
            Err(input.new_error_for_next_token())
        }
        _ => Ok(value),
    }
}

/// Parses `width`: `auto`, or a length or percentage that is not negative.
fn parse_size(input: &mut Parser) -> Result<LengthPercentageAuto, Error> {
    let value = parse_length_percentage_auto(input)?;
    match value {
        LengthPercentageAuto::Px(amount) | LengthPercentageAuto::Percent(amount)
            if amount < 0.0 =>
        {
            Err(input.new_error_for_next_token())
        }
        _ => Ok(value),
    }
}

/// Parses `max-width`: `none`, or a length or percentage that is not
/// negative.
fn parse_max_width(input: &mut Parser) -> Result<Option<LengthPercentage>, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("none"))
        .is_ok()
    {
        return Ok(None);
    }
    parse_padding(input).map(Some)
}

/// Parses `min-width`: `auto` (which is 0 for the block boxes we lay out),
/// or a length or percentage that is not negative.
/// See https://www.w3.org/TR/css-sizing-3/#min-size-auto
fn parse_min_width(input: &mut Parser) -> Result<LengthPercentage, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("auto"))
        .is_ok()
    {
        return Ok(LengthPercentage::Px(0.0));
    }
    parse_padding(input)
}

/// Parses a shorthand of one to four values, such as `margin: 1em auto`, as
/// top, right, bottom and left.
/// See https://www.w3.org/TR/css-box-4/#margin-shorthand
fn parse_four<T: Copy>(
    input: &mut Parser,
    parse_one: fn(&mut Parser) -> Result<T, Error>,
) -> Result<[T; 4], Error> {
    let mut values = vec![parse_one(input)?];
    while values.len() < 4 && !input.is_exhausted() {
        values.push(parse_one(input)?);
    }
    // One value is for all sides; two are vertical and horizontal; three
    // are top, horizontal and bottom.
    Ok(match values[..] {
        [all] => [all; 4],
        [vertical, horizontal] => [vertical, horizontal, vertical, horizontal],
        [top, horizontal, bottom] => [top, horizontal, bottom, horizontal],
        [top, right, bottom, left] => [top, right, bottom, left],
        _ => return Err(input.new_error_for_next_token()),
    })
}

/// Parses the value of a `border` property.
fn parse_border(property: BorderProperty, input: &mut Parser) -> Result<BorderValue, Error> {
    let mut value = BorderValue {
        styles: [None; 4],
        widths: [None; 4],
        colors: [None; 4],
    };
    let all_sides = property.sides == [true; 4];
    let parts = [property.style, property.width, property.color];
    let (styles, widths, colors) = if parts.iter().filter(|&&part| part).count() == 1 {
        // One part: of every side (up to four values, as for `margin`), or
        // of one side.
        if property.style {
            (
                Some(read_sides(input, all_sides, parse_border_style)?),
                None,
                None,
            )
        } else if property.width {
            (
                None,
                Some(read_sides(input, all_sides, parse_border_width)?),
                None,
            )
        } else {
            (None, None, Some(read_sides(input, all_sides, parse_color)?))
        }
    } else {
        // A shorthand: a width, a style and a colour, in any order, each
        // at most once. Those left out go back to their initial values.
        // See https://www.w3.org/TR/css-backgrounds-3/#border-shorthands
        let mut style = None;
        let mut width = None;
        let mut color = None;
        while !input.is_exhausted() {
            if style.is_none()
                && let Ok(parsed) = input.try_parse(parse_border_style)
            {
                style = Some(parsed);
            } else if width.is_none()
                && let Ok(parsed) = input.try_parse(parse_border_width)
            {
                width = Some(parsed);
            } else if color.is_none()
                && let Ok(parsed) = input.try_parse(parse_color)
            {
                color = Some(parsed);
            } else {
                return Err(input.new_error_for_next_token());
            }
        }
        if style.is_none() && width.is_none() && color.is_none() {
            return Err(input.new_error_for_next_token());
        }
        (
            Some([style.unwrap_or(BorderStyle::None); 4]),
            Some([width.unwrap_or(MEDIUM_BORDER); 4]),
            Some([color.unwrap_or(Color::CurrentColor); 4]),
        )
    };
    for side in 0..4 {
        if property.sides[side] {
            value.styles[side] = styles.map(|styles| styles[side]);
            value.widths[side] = widths.map(|widths| widths[side]);
            value.colors[side] = colors.map(|colors| colors[side]);
        }
    }
    Ok(value)
}

/// Parses one to four values for every side, or one for one side.
fn read_sides<T: Copy>(
    input: &mut Parser,
    all_sides: bool,
    parse_one: fn(&mut Parser) -> Result<T, Error>,
) -> Result<[T; 4], Error> {
    if all_sides {
        parse_four(input, parse_one)
    } else {
        parse_one(input).map(|one| [one; 4])
    }
}

fn parse_border_style(input: &mut Parser) -> Result<BorderStyle, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "none" => BorderStyle::None,
        "hidden" => BorderStyle::Hidden,
        "dotted" => BorderStyle::Dotted,
        "dashed" => BorderStyle::Dashed,
        "solid" => BorderStyle::Solid,
        "double" => BorderStyle::Double,
        "groove" => BorderStyle::Groove,
        "ridge" => BorderStyle::Ridge,
        "inset" => BorderStyle::Inset,
        "outset" => BorderStyle::Outset,
        _ => return Err(input.new_error_for_next_token()),
    })
}

/// Parses a border width: `thin`, `medium`, `thick`, or a length that is
/// not negative.
fn parse_border_width(input: &mut Parser) -> Result<f32, Error> {
    if let Ok(width) = input.try_parse(|input| {
        let ident = input.expect_ident_cloned()?;
        match ident.to_ascii_lowercase().as_str() {
            "thin" => Ok(1.0),
            "medium" => Ok(MEDIUM_BORDER),
            "thick" => Ok(5.0),
            _ => Err(input.new_error_for_next_token::<()>()),
        }
    }) {
        return Ok(width);
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(px) if px >= 0.0 => Ok(px),
        _ => Err(input.new_error_for_next_token()),
    }
}

fn parse_text_align(input: &mut Parser) -> Result<TextAlign, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "start" | "left" | "match-parent" => TextAlign::Start,
        "end" | "right" => TextAlign::End,
        "center" => TextAlign::Center,
        "justify" => TextAlign::Justify,
        // `-webkit-center` and the like, which some sites use.
        "-webkit-center" | "-moz-center" => TextAlign::Center,
        _ => return Err(input.new_error_for_next_token()),
    })
}

fn parse_vertical_align(input: &mut Parser) -> Result<VerticalAlign, Error> {
    if let Ok(ident) = input.try_parse(|input| input.expect_ident_cloned()) {
        return Ok(match ident.to_ascii_lowercase().as_str() {
            "baseline" | "sub" | "super" | "text-top" | "text-bottom" => VerticalAlign::Baseline,
            "top" => VerticalAlign::Top,
            "middle" => VerticalAlign::Middle,
            "bottom" => VerticalAlign::Bottom,
            _ => return Err(input.new_error_for_next_token()),
        });
    }
    // A length or percentage raises or lowers inline content.
    parse_length_percentage(input).map(|_| VerticalAlign::Baseline)
}

fn parse_caption_side(input: &mut Parser) -> Result<CaptionSide, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        // (`block-start` and `block-end` are the same for horizontal text.)
        "top" | "block-start" => CaptionSide::Top,
        "bottom" | "block-end" => CaptionSide::Bottom,
        _ => return Err(input.new_error_for_next_token()),
    })
}

/// Parses `content`: `none` or `normal` (no box), or a list of strings,
/// `attr()` and quotes. Counters and images are read but give nothing, as
/// we can't show them; the alternative text after a `/` is skipped.
/// See https://www.w3.org/TR/css-content-3/#content-property
fn parse_content(input: &mut Parser) -> Result<Option<Vec<ContentPart>>, Error> {
    if input.is_exhausted() {
        return Err(input.new_error_for_next_token());
    }
    if let Ok(ident) = input.try_parse(|input| input.expect_ident_cloned()) {
        match ident.to_ascii_lowercase().as_str() {
            "none" | "normal" if input.is_exhausted() => return Ok(None),
            _ => return parse_content_parts(input, Some(ident.to_string())).map(Some),
        }
    }
    parse_content_parts(input, None).map(Some)
}

/// Parses the parts of `content`, after the keyword `first`, if it was
/// read already.
fn parse_content_parts(
    input: &mut Parser,
    first: Option<String>,
) -> Result<Vec<ContentPart>, Error> {
    let mut parts = Vec::new();
    let keyword = |name: &str, parts: &mut Vec<ContentPart>| -> bool {
        match name.to_ascii_lowercase().as_str() {
            "open-quote" => parts.push(ContentPart::OpenQuote),
            "close-quote" => parts.push(ContentPart::CloseQuote),
            "no-open-quote" | "no-close-quote" => {}
            _ => return false,
        }
        true
    };
    if let Some(first) = first
        && !keyword(&first, &mut parts)
    {
        return Err(input.new_error_for_next_token());
    }
    while !input.is_exhausted() {
        match input.next()?.clone() {
            Token::QuotedString(text) => parts.push(ContentPart::Text(text.to_string())),
            Token::Ident(name) if keyword(&name, &mut parts) => {}
            Token::Function(name) if name.eq_ignore_ascii_case("attr") => {
                let attribute = input.parse_nested_block(|input| {
                    let name = input.expect_ident_cloned()?;
                    // A type or a fallback may follow; they are ignored.
                    while input.next().is_ok() {}
                    Ok::<String, Error>(name.to_ascii_lowercase())
                })?;
                parts.push(ContentPart::Attribute(attribute));
            }
            // Counters and images (`counter()`, `url()`, gradients...).
            Token::Function(_) => {
                input.parse_nested_block(|input| {
                    while input.next().is_ok() {}
                    Ok::<(), Error>(())
                })?;
            }
            Token::UnquotedUrl(_) => {}
            // Alternative text for screen readers follows.
            Token::Delim('/') => while input.next().is_ok() {},
            _ => return Err(input.new_error_for_next_token()),
        }
    }
    Ok(parts)
}

/// Parses `list-style-type`: a keyword, or a string to use as the marker,
/// which isn't supported (a bullet is used).
fn parse_list_style_type(input: &mut Parser) -> Result<ListStyleType, Error> {
    if input
        .try_parse(|input| input.expect_string_cloned())
        .is_ok()
    {
        return Ok(ListStyleType::Disc);
    }
    let ident = input.expect_ident_cloned()?;
    Ok(list_style_type_named(&ident.to_ascii_lowercase()))
}

/// The `list-style-type` called `name` (in lower case). A counter style we
/// don't know (from `@counter-style`, or another script's numbers) counts
/// in digits, as the spec says.
/// See https://www.w3.org/TR/css-counter-styles-3/#counter-style-name
fn list_style_type_named(name: &str) -> ListStyleType {
    match name {
        "none" => ListStyleType::None,
        "disc" => ListStyleType::Disc,
        "circle" => ListStyleType::Circle,
        "square" | "disclosure-open" | "disclosure-closed" => ListStyleType::Square,
        "decimal-leading-zero" => ListStyleType::DecimalLeadingZero,
        "lower-alpha" | "lower-latin" => ListStyleType::LowerAlpha,
        "upper-alpha" | "upper-latin" => ListStyleType::UpperAlpha,
        "lower-roman" => ListStyleType::LowerRoman,
        "upper-roman" => ListStyleType::UpperRoman,
        _ => ListStyleType::Decimal,
    }
}

/// Parses the `list-style` shorthand, of which only the type is used:
/// its position and image are skipped. A type left out is `disc`, but
/// `none` with no type means no marker (`list-style: none` turns off the
/// image and the type alike).
/// See https://www.w3.org/TR/css-lists-3/#list-style-property
fn parse_list_style(input: &mut Parser) -> Result<ListStyleType, Error> {
    let mut kind = None;
    let mut none = false;
    while !input.is_exhausted() {
        match input.next()?.clone() {
            Token::Ident(ident) => match ident.to_ascii_lowercase().as_str() {
                "none" => none = true,
                "inside" | "outside" => {}
                name if kind.is_none() => kind = Some(list_style_type_named(name)),
                _ => return Err(input.new_error_for_next_token()),
            },
            // A string marker isn't supported: a bullet is used.
            Token::QuotedString(_) => kind = Some(ListStyleType::Disc),
            // `url(...)` or `image-set(...)`: an image, not drawn.
            Token::UnquotedUrl(_) => {}
            Token::Function(_) => {
                input.parse_nested_block(|input| {
                    while input.next().is_ok() {}
                    Ok::<(), Error>(())
                })?;
            }
            _ => return Err(input.new_error_for_next_token()),
        }
    }
    Ok(match kind {
        Some(kind) => kind,
        None if none => ListStyleType::None,
        None => ListStyleType::Disc,
    })
}

fn parse_visibility(input: &mut Parser) -> Result<Visibility, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "visible" => Visibility::Visible,
        "hidden" => Visibility::Hidden,
        "collapse" => Visibility::Collapse,
        _ => return Err(input.new_error_for_next_token()),
    })
}

/// Parses `opacity`: a number or percentage, kept between 0 and 1.
fn parse_opacity(input: &mut Parser) -> Result<f32, Error> {
    let opacity = match *input.next()? {
        Token::Number { value, .. } => value,
        Token::Percentage { unit_value, .. } => unit_value,
        _ => return Err(input.new_error_for_next_token()),
    };
    Ok(opacity.clamp(0.0, 1.0))
}

/// Parses `clip`, into whether it clips the element away: `rect()` with
/// its top and bottom, or its left and right, at most a pixel apart, as
/// in `rect(0 0 0 0)` or `rect(1px, 1px, 1px, 1px)`.
/// See https://www.w3.org/TR/css-masking-1/#clip-property
fn parse_clip(input: &mut Parser) -> Result<bool, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("auto"))
        .is_ok()
    {
        return Ok(false);
    }
    input.expect_function_matching("rect")?;
    input.parse_nested_block(|input| {
        // Each side, `None` for `auto`.
        let mut sides = Vec::new();
        while !input.is_exhausted() {
            if !sides.is_empty() {
                let _ = input.try_parse(|input| input.expect_comma());
            }
            match parse_length_percentage_auto(input)? {
                LengthPercentageAuto::Px(px) => sides.push(Some(px)),
                LengthPercentageAuto::Auto => sides.push(None),
                LengthPercentageAuto::Percent(_)
                | LengthPercentageAuto::Calc { .. }
                | LengthPercentageAuto::Clamp { .. } => {
                    return Err(input.new_error_for_next_token());
                }
            }
        }
        let [top, right, bottom, left] = sides[..] else {
            return Err(input.new_error_for_next_token());
        };
        let empty = |start: Option<f32>, end: Option<f32>| {
            matches!((start, end), (Some(start), Some(end)) if end - start <= 1.0)
        };
        Ok(empty(top, bottom) || empty(left, right))
    })
}

/// Parses `clip-path`, into whether it clips the element away: an
/// `inset()` of 50% or more from both sides, a `circle()` or `ellipse()`
/// of radius 0, or a `polygon()` whose points are all the same. Other
/// shapes, and paths and URLs, are taken to show the element.
/// See https://www.w3.org/TR/css-masking-1/#the-clip-path
fn parse_clip_path(input: &mut Parser) -> Result<bool, Error> {
    let token = input.next()?.clone();
    let Token::Function(name) = token else {
        // `none`, a box such as `border-box`, or `url(...)`.
        while input.next().is_ok() {}
        return Ok(false);
    };
    let empty = input.parse_nested_block(|input| {
        let empty = match name.to_ascii_lowercase().as_str() {
            "inset" => {
                let mut sides = Vec::new();
                while let Ok(side) = input.try_parse(parse_length_percentage) {
                    sides.push(side);
                }
                let percent = |side: Option<&LengthPercentage>| match side {
                    Some(LengthPercentage::Percent(percent)) => Some(*percent),
                    _ => None,
                };
                // Missing sides copy their opposite, as with `margin`.
                let top = percent(sides.first());
                let right = percent(sides.get(1)).or(top);
                let bottom = percent(sides.get(2)).or(top);
                let left = percent(sides.get(3)).or(right);
                let meet = |a: Option<f32>, b: Option<f32>| {
                    matches!((a, b), (Some(a), Some(b)) if a + b >= 100.0)
                };
                !sides.is_empty() && (meet(top, bottom) || meet(left, right))
            }
            "circle" | "ellipse" => {
                let mut radii = 0;
                let mut zero = true;
                while let Ok(radius) = input.try_parse(parse_length_percentage) {
                    radii += 1;
                    zero &= matches!(radius, LengthPercentage::Px(0.0) | LengthPercentage::Percent(0.0));
                }
                radii > 0 && zero
            }
            "polygon" => {
                let mut points = Vec::new();
                let _ = input.try_parse(|input| {
                    input.expect_ident()?;
                    input.expect_comma()
                });
                loop {
                    let x = input.try_parse(parse_length_percentage);
                    let y = input.try_parse(parse_length_percentage);
                    match (x, y) {
                        (Ok(x), Ok(y)) => points.push((x, y)),
                        _ => break,
                    }
                    if input.try_parse(|input| input.expect_comma()).is_err() {
                        break;
                    }
                }
                points.len() >= 3 && points.iter().all(|point| *point == points[0])
            }
            _ => false,
        };
        while input.next().is_ok() {}
        Ok::<bool, Error>(empty)
    })?;
    // A box (`border-box`) can follow the shape.
    while input.next().is_ok() {}
    Ok(empty)
}

/// Parses `transform`, into whether it moves the element by 100% of its
/// own size or more, with `translate()`, `translateX()`, `translateY()`
/// or `translate3d()`. Other transforms aren't applied.
/// See https://www.w3.org/TR/css-transforms-1/#transform-property
fn parse_transform(input: &mut Parser) -> Result<bool, Error> {
    let mut away = false;
    while !input.is_exhausted() {
        let token = input.next()?.clone();
        let Token::Function(name) = token else {
            // `none`, or what isn't a transform: ignored.
            continue;
        };
        let translate = matches!(
            name.to_ascii_lowercase().as_str(),
            "translate" | "translatex" | "translatey" | "translate3d"
        );
        away |= input.parse_nested_block(|input| {
            let mut away = false;
            while !input.is_exhausted() {
                match input.try_parse(parse_length_percentage) {
                    Ok(
                        LengthPercentage::Percent(percent) | LengthPercentage::Calc { percent, .. },
                    ) => {
                        away |= translate && percent.abs() >= 100.0;
                    }
                    Ok(LengthPercentage::Clamp { value, .. }) => {
                        away |= translate && value.percent.abs() >= 100.0;
                    }
                    Ok(LengthPercentage::Px(_)) => {}
                    Err(_) => {
                        input.next()?;
                    }
                }
            }
            Ok::<bool, Error>(away)
        })?;
    }
    Ok(away)
}

/// Parses `fill` or `stroke`: `none` or a colour. Paint servers
/// (`url(#gradient)`) and `context-fill` aren't supported, so make the
/// declaration invalid.
fn parse_paint(input: &mut Parser) -> Result<Paint, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("none"))
        .is_ok()
    {
        return Ok(Paint::None);
    }
    Ok(match parse_color(input)? {
        Color::Rgba(rgba) => Paint::Color(rgba),
        Color::CurrentColor => Paint::CurrentColor,
    })
}

fn parse_position(input: &mut Parser) -> Result<Position, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "static" => Position::Static,
        "relative" => Position::Relative,
        "absolute" => Position::Absolute,
        "fixed" => Position::Fixed,
        "sticky" | "-webkit-sticky" => Position::Sticky,
        _ => return Err(input.new_error_for_next_token()),
    })
}

fn parse_float(input: &mut Parser) -> Result<Float, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "none" => Float::None,
        "left" | "inline-start" => Float::Left,
        "right" | "inline-end" => Float::Right,
        _ => return Err(input.new_error_for_next_token()),
    })
}

fn parse_clear(input: &mut Parser) -> Result<Clear, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "none" => Clear::None,
        "left" | "inline-start" => Clear::Left,
        "right" | "inline-end" => Clear::Right,
        "both" => Clear::Both,
        _ => return Err(input.new_error_for_next_token()),
    })
}

fn parse_overflow(input: &mut Parser) -> Result<Overflow, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "visible" => Overflow::Visible,
        "hidden" => Overflow::Hidden,
        "clip" => Overflow::Clip,
        "scroll" => Overflow::Scroll,
        "auto" | "overlay" => Overflow::Auto,
        _ => return Err(input.new_error_for_next_token()),
    })
}

fn parse_box_sizing(input: &mut Parser) -> Result<BoxSizing, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "content-box" => BoxSizing::ContentBox,
        "border-box" => BoxSizing::BorderBox,
        _ => return Err(input.new_error_for_next_token()),
    })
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

fn parse_display(input: &mut Parser) -> Result<Display, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "none" => Display::None,
        "contents" => Display::Contents,
        "inline" => Display::Inline,
        "block" => Display::Block,
        "inline-block" => Display::InlineBlock,
        "flow-root" => Display::FlowRoot,
        "list-item" => Display::ListItem,
        "flex" => Display::Flex,
        "inline-flex" => Display::InlineFlex,
        "grid" => Display::Grid,
        "inline-grid" => Display::InlineGrid,
        "table" => Display::Table,
        "inline-table" => Display::InlineTable,
        "table-row-group" => Display::TableRowGroup,
        "table-header-group" => Display::TableHeaderGroup,
        "table-footer-group" => Display::TableFooterGroup,
        "table-row" => Display::TableRow,
        "table-cell" => Display::TableCell,
        "table-column-group" => Display::TableColumnGroup,
        "table-column" => Display::TableColumn,
        "table-caption" => Display::TableCaption,
        _ => return Err(input.new_error_for_next_token()),
    })
}

fn parse_white_space(input: &mut Parser) -> Result<WhiteSpace, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "normal" => WhiteSpace::Normal,
        "pre" => WhiteSpace::Pre,
        "nowrap" => WhiteSpace::Nowrap,
        "pre-wrap" => WhiteSpace::PreWrap,
        "pre-line" => WhiteSpace::PreLine,
        "break-spaces" => WhiteSpace::BreakSpaces,
        _ => return Err(input.new_error_for_next_token()),
    })
}

fn parse_font_weight(input: &mut Parser) -> Result<FontWeight, Error> {
    let token = input.next()?.clone();
    Ok(match token {
        Token::Ident(ident) => match ident.to_ascii_lowercase().as_str() {
            "normal" => FontWeight::Weight(400),
            "bold" => FontWeight::Weight(700),
            "bolder" => FontWeight::Bolder,
            "lighter" => FontWeight::Lighter,
            _ => return Err(input.new_error_for_next_token()),
        },
        Token::Number { value, .. } if (1.0..=1000.0).contains(&value) => {
            FontWeight::Weight(value.round() as u16)
        }
        _ => return Err(input.new_error_for_next_token()),
    })
}

fn parse_font_style(input: &mut Parser) -> Result<FontStyle, Error> {
    let ident = input.expect_ident_cloned()?;
    let style = match ident.to_ascii_lowercase().as_str() {
        "normal" => FontStyle::Normal,
        "italic" | "oblique" => FontStyle::Italic,
        _ => return Err(input.new_error_for_next_token()),
    };
    // `oblique` may be followed by an angle, which we ignore.
    if style == FontStyle::Italic {
        let _ = input.try_parse(|input| match input.next()? {
            Token::Dimension { .. } => Ok(()),
            _ => Err(input.new_error_for_next_token::<()>()),
        });
    }
    Ok(style)
}

/// Parses `text-decoration-line`, or with `shorthand`, `text-decoration`,
/// which may also contain a style (`dotted`), colour and thickness that we
/// do not use yet.
fn parse_decoration_line(input: &mut Parser, shorthand: bool) -> Result<TextDecorationLine, Error> {
    let mut line = TextDecorationLine::default();
    let mut any = false;
    let mut seen = Vec::new();
    while !input.is_exhausted() {
        // `try_parse` rewinds if the parse fails, so we can try each kind
        // of part in turn.
        if let Ok(keyword) = input.try_parse(|input| parse_line_keyword(input, shorthand)) {
            // Each keyword may appear once, and `none` only on its own.
            let is_line = |keyword: &str| {
                matches!(keyword, "underline" | "overline" | "line-through" | "blink")
            };
            let clashes = seen.contains(&keyword)
                || (keyword == "none" && seen.iter().any(|seen| is_line(seen)))
                || (is_line(keyword) && seen.contains(&"none"));
            if clashes {
                return Err(input.new_error_for_next_token());
            }
            seen.push(keyword);
            match keyword {
                "underline" => line.underline = true,
                "overline" => line.overline = true,
                "line-through" => line.line_through = true,
                _ => {}
            }
        } else if shorthand
            && (input.try_parse(parse_color).is_ok() || input.try_parse(skip_length).is_ok())
        {
            // A colour or thickness, in the shorthand: not used yet.
        } else {
            return Err(input.new_error_for_next_token());
        }
        any = true;
    }
    if any {
        Ok(line)
    } else {
        Err(input.new_error_for_next_token())
    }
}

/// Parses one keyword of `text-decoration`: a line, or with `shorthand`, a
/// line style. Returns it in lower case.
fn parse_line_keyword(input: &mut Parser, shorthand: bool) -> Result<&'static str, Error> {
    let ident = input.expect_ident_cloned()?;
    let keyword = match ident.to_ascii_lowercase().as_str() {
        "none" => "none",
        "underline" => "underline",
        "overline" => "overline",
        "line-through" => "line-through",
        "blink" => "blink",
        "solid" | "double" | "dotted" | "dashed" | "wavy" | "auto" | "from-font" if shorthand => {
            "style"
        }
        _ => return Err(input.new_error_for_next_token()),
    };
    Ok(keyword)
}

/// Skips one length or number token, such as `2px` or `0`.
fn skip_length(input: &mut Parser) -> Result<(), Error> {
    match input.next()? {
        Token::Dimension { .. } | Token::Number { .. } | Token::Percentage { .. } => Ok(()),
        _ => Err(input.new_error_for_next_token()),
    }
}

/// Parses the `background` shorthand, keeping only its colour. Images,
/// positions and the rest are skipped for now.
fn parse_background_shorthand(input: &mut Parser) -> Result<Color, Error> {
    let mut color = None;
    while !input.is_exhausted() {
        if let Ok(found) = input.try_parse(parse_color) {
            color = Some(found);
            continue;
        }
        // Skip anything else, including whole functions like `url(...)`.
        let token = input.next()?.clone();
        if matches!(
            token,
            Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock
        ) {
            input.parse_nested_block(|input| {
                while input.next().is_ok() {}
                Ok::<(), Error>(())
            })?;
        }
    }
    // `background: url(x.png)` with no colour resets the colour to
    // transparent.
    Ok(color.unwrap_or(Color::Rgba(TRANSPARENT)))
}

/// Fully transparent black, the initial `background-color`.
pub const TRANSPARENT: Rgba = Rgba {
    red: 0,
    green: 0,
    blue: 0,
    alpha: 0,
};

/// Parses a colour: a name (`red`), `#rgb`, `#rrggbb` (with optional alpha),
/// `rgb()`/`rgba()`, `hsl()`/`hsla()`, `transparent` or `currentcolor`, or
/// one of the functions in [`crate::color`], such as `oklch()`.
/// See https://www.w3.org/TR/css-color-4/
pub(crate) fn parse_color(input: &mut Parser) -> Result<Color, Error> {
    let token = input.next()?.clone();
    match token {
        Token::Hash(hex) | Token::IDHash(hex) => cssparser::color::parse_hash_color(hex.as_bytes())
            .map(|(red, green, blue, alpha)| rgba(red, green, blue, alpha))
            .map_err(|()| input.new_error_for_next_token()),
        Token::Ident(name) => match name.to_ascii_lowercase().as_str() {
            "transparent" => Ok(Color::Rgba(TRANSPARENT)),
            "currentcolor" => Ok(Color::CurrentColor),
            name => cssparser::color::parse_named_color(name)
                .map(|(red, green, blue)| rgba(red, green, blue, 1.0))
                .map_err(|()| input.new_error_for_next_token()),
        },
        Token::Function(name) if matches!(name.to_ascii_lowercase().as_str(), "rgb" | "rgba") => {
            input.parse_nested_block(parse_rgb_arguments)
        }
        Token::Function(name) if matches!(name.to_ascii_lowercase().as_str(), "hsl" | "hsla") => {
            input.parse_nested_block(parse_hsl_arguments)
        }
        Token::Function(name) if crate::color::is_color_function(&name) => {
            input.parse_nested_block(|input| crate::color::parse_color_function(&name, input))
        }
        _ => Err(input.new_error_for_next_token()),
    }
}

/// Parses the inside of `rgb(...)`, in either the old comma syntax
/// (`255, 0, 0, 0.5`) or the new space syntax (`255 0 0 / 50%`).
fn parse_rgb_arguments(input: &mut Parser) -> Result<Color, Error> {
    let red = parse_channel(input)?;
    let commas = input.try_parse(|input| input.expect_comma()).is_ok();
    let green = parse_channel(input)?;
    if commas {
        input.expect_comma()?;
    }
    let blue = parse_channel(input)?;

    let alpha = parse_alpha(input, commas)?;
    input.expect_exhausted()?;
    Ok(rgba(red, green, blue, alpha))
}

/// Parses the optional alpha at the end of `rgb()` or `hsl()`: `, 0.5` in
/// the comma syntax, `/ 50%` in the space syntax. Without one, the colour
/// is opaque (1.0).
pub(crate) fn parse_alpha(input: &mut Parser, commas: bool) -> Result<f32, Error> {
    let has_alpha = if commas {
        input.try_parse(|input| input.expect_comma()).is_ok()
    } else {
        input.try_parse(|input| input.expect_delim('/')).is_ok()
    };
    if !has_alpha {
        return Ok(1.0);
    }
    match input.next()?.clone() {
        Token::Number { value, .. } => Ok(value),
        Token::Percentage { unit_value, .. } => Ok(unit_value),
        _ => Err(input.new_error_for_next_token()),
    }
}

/// Parses the inside of `hsl(...)`: a hue, then saturation and lightness,
/// in either the old comma syntax (`120, 100%, 50%, 0.5`) or the new space
/// syntax (`120deg 100% 50% / 50%`, where `none` means 0 and plain numbers
/// are percentages).
/// See https://www.w3.org/TR/css-color-4/#the-hsl-notation
fn parse_hsl_arguments(input: &mut Parser) -> Result<Color, Error> {
    let hue = parse_hue(input)?;
    let commas = input.try_parse(|input| input.expect_comma()).is_ok();
    let saturation = parse_hsl_percentage(input, commas)?;
    if commas {
        input.expect_comma()?;
    }
    let lightness = parse_hsl_percentage(input, commas)?;
    let alpha = parse_alpha(input, commas)?;
    input.expect_exhausted()?;
    let (red, green, blue) = hsl_to_rgb(hue, saturation, lightness);
    Ok(rgba(red, green, blue, alpha))
}

/// Parses a hue, in degrees: a number, an angle (`deg`, `grad`, `rad`,
/// `turn`) or `none`.
pub(crate) fn parse_hue(input: &mut Parser) -> Result<f32, Error> {
    let token = input.next()?.clone();
    match token {
        Token::Number { value, .. } => Ok(value),
        Token::Dimension { value, unit, .. } => match unit.to_ascii_lowercase().as_str() {
            "deg" => Ok(value),
            "grad" => Ok(value * 360.0 / 400.0),
            "rad" => Ok(value.to_degrees()),
            "turn" => Ok(value * 360.0),
            _ => Err(input.new_error_for_next_token()),
        },
        Token::Ident(name) if name.eq_ignore_ascii_case("none") => Ok(0.0),
        _ => Err(input.new_error_for_next_token()),
    }
}

/// Parses `hsl()`'s saturation or lightness, from 0 to 100. The comma
/// syntax takes only percentages; the space syntax also takes plain
/// numbers and `none`.
fn parse_hsl_percentage(input: &mut Parser, commas: bool) -> Result<f32, Error> {
    let token = input.next()?.clone();
    match token {
        Token::Percentage { unit_value, .. } => Ok(unit_value * 100.0),
        Token::Number { value, .. } if !commas => Ok(value),
        Token::Ident(name) if !commas && name.eq_ignore_ascii_case("none") => Ok(0.0),
        _ => Err(input.new_error_for_next_token()),
    }
}

/// Converts a hue in degrees and a saturation and lightness from 0 to 100
/// to 0–255 red, green and blue, as the spec's sample code does.
/// See https://www.w3.org/TR/css-color-4/#hsl-to-rgb
fn hsl_to_rgb(hue: f32, saturation: f32, lightness: f32) -> (u8, u8, u8) {
    let hue = hue.rem_euclid(360.0);
    let saturation = saturation.clamp(0.0, 100.0) / 100.0;
    let lightness = lightness.clamp(0.0, 100.0) / 100.0;
    let channel = |n: f32| {
        let k = (n + hue / 30.0) % 12.0;
        let a = saturation * lightness.min(1.0 - lightness);
        let value = lightness - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (value * 255.0).round().clamp(0.0, 255.0) as u8
    };
    (channel(0.0), channel(8.0), channel(4.0))
}

/// Parses one of `rgb()`'s colour channels: a number from 0 to 255 or a
/// percentage.
fn parse_channel(input: &mut Parser) -> Result<u8, Error> {
    let value = match input.next()?.clone() {
        Token::Number { value, .. } => value,
        Token::Percentage { unit_value, .. } => unit_value * 255.0,
        _ => return Err(input.new_error_for_next_token()),
    };
    Ok(value.round().clamp(0.0, 255.0) as u8)
}

/// Builds a colour from 0–255 channels and an alpha from 0.0 to 1.0.
fn rgba(red: u8, green: u8, blue: u8, alpha: f32) -> Color {
    Color::Rgba(Rgba {
        red,
        green,
        blue,
        alpha: (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    })
}
