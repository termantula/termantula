//! Lengths and percentages (`10px`, `50%`, `calc()`), and the properties
//! made of them: margins, padding and widths.

use super::*;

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
pub(super) fn parse_length_percentage_auto(
    input: &mut Parser,
) -> Result<LengthPercentageAuto, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("auto"))
        .is_ok()
    {
        return Ok(LengthPercentageAuto::Auto);
    }
    Ok(parse_length_percentage(input)?.into())
}

/// Parses a padding: a length or percentage that is not negative.
pub(super) fn parse_padding(input: &mut Parser) -> Result<LengthPercentage, Error> {
    let value = parse_length_percentage(input)?;
    match value {
        LengthPercentage::Px(amount) | LengthPercentage::Percent(amount) if amount < 0.0 => {
            Err(input.new_error_for_next_token())
        }
        _ => Ok(value),
    }
}

/// Parses `width`: `auto`, or a length or percentage that is not negative.
pub(super) fn parse_size(input: &mut Parser) -> Result<LengthPercentageAuto, Error> {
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
pub(super) fn parse_max_width(input: &mut Parser) -> Result<Option<LengthPercentage>, Error> {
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
/// See <https://www.w3.org/TR/css-sizing-3/#min-size-auto>
pub(super) fn parse_min_width(input: &mut Parser) -> Result<LengthPercentage, Error> {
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
/// See <https://www.w3.org/TR/css-box-4/#margin-shorthand>
pub(super) fn parse_four<T: Copy>(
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

/// Skips one length or number token, such as `2px` or `0`.
pub(super) fn skip_length(input: &mut Parser) -> Result<(), Error> {
    match input.next()? {
        Token::Dimension { .. } | Token::Number { .. } | Token::Percentage { .. } => Ok(()),
        _ => Err(input.new_error_for_next_token()),
    }
}
