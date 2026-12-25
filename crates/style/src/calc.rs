//! Math functions in values: `calc()`, `min()`, `max()` and `clamp()`.
//!
//! See <https://www.w3.org/TR/css-values-4/#math>

use cssparser::{Parser, Token};

use crate::media::length_in_pixels;
use crate::selector::Error;
use crate::values::Linear;

/// The value of a math function: a number, or a length, which is pixels
/// plus a percentage of what layout measures it against (either can be 0),
/// or such a length kept between two others.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Calc {
    Number(f32),
    Length(Linear),
    /// `clamp(min, value, max)`: `value`, but no more than `max` and no less
    /// than `min` (which wins if they cross). `min()` and `max()` are this
    /// with no lower or upper bound: an infinite one.
    Clamp {
        min: Linear,
        value: Linear,
        max: Linear,
    },
}

/// Whether `name` is a math function this module parses.
pub(crate) fn is_math_function(name: &str) -> bool {
    ["calc", "min", "max", "clamp"]
        .iter()
        .any(|math| name.eq_ignore_ascii_case(math))
}

/// Parses the inside of the math function `name` (`calc`, `min`, `max` or
/// `clamp`): everything inside its brackets.
pub(crate) fn parse_math_function(name: &str, input: &mut Parser) -> Result<Calc, Error> {
    let value = if name.eq_ignore_ascii_case("calc") {
        parse_sum(input)?
    } else if name.eq_ignore_ascii_case("min") || name.eq_ignore_ascii_case("max") {
        let is_min = name.eq_ignore_ascii_case("min");
        let mut values = input.parse_comma_separated(parse_sum)?.into_iter();
        let first = values
            .next()
            .ok_or_else(|| input.new_error_for_next_token())?;
        let mut total = Some(first);
        for value in values {
            total = total.and_then(|total| {
                if is_min {
                    smaller(total, value)
                } else {
                    larger(total, value)
                }
            });
        }
        total.ok_or_else(|| input.new_error_for_next_token())?
    } else if name.eq_ignore_ascii_case("clamp") {
        let low = parse_sum(input)?;
        input.expect_comma()?;
        let value = parse_sum(input)?;
        input.expect_comma()?;
        let high = parse_sum(input)?;
        // `max(low, min(value, high))`.
        smaller(value, high)
            .and_then(|value| larger(low, value))
            .ok_or_else(|| input.new_error_for_next_token())?
    } else {
        return Err(input.new_error_for_next_token());
    };
    input.expect_exhausted()?;
    Ok(simplify(value))
}

/// The value, as a plain length if it is one: a clamp whose bounds and
/// value are all pixels comes to pixels.
fn simplify(value: Calc) -> Calc {
    match value {
        Calc::Clamp { min, value, max }
            if min.percent == 0.0 && value.percent == 0.0 && max.percent == 0.0 =>
        {
            Calc::Length(Linear {
                px: value.px.min(max.px).max(min.px),
                percent: 0.0,
            })
        }
        _ => value,
    }
}

/// A length as a clamp with no bounds.
fn unbounded(value: Linear) -> (Linear, Linear, Linear) {
    (
        Linear {
            px: f32::NEG_INFINITY,
            percent: 0.0,
        },
        value,
        Linear {
            px: f32::INFINITY,
            percent: 0.0,
        },
    )
}

/// `min(a, b)`, if we can write it as one value.
fn smaller(a: Calc, b: Calc) -> Option<Calc> {
    match (a, b) {
        (Calc::Number(a), Calc::Number(b)) => Some(Calc::Number(a.min(b))),
        (Calc::Number(_), _) | (_, Calc::Number(_)) => None,
        (Calc::Clamp { min, value, max }, Calc::Length(other))
        | (Calc::Length(other), Calc::Clamp { min, value, max }) => {
            if let Some(max) = bound(max, other, Smaller) {
                Some(Calc::Clamp { min, value, max })
            } else if min.px == f32::NEG_INFINITY {
                // `min(min(value, max), other)` is `min(min(value, other), max)`.
                let value = pick(value, other, Smaller)?;
                Some(Calc::Clamp { min, value, max })
            } else {
                None
            }
        }
        (Calc::Length(a), Calc::Length(b)) => Some(match pick(a, b, Smaller) {
            Some(smaller) => Calc::Length(smaller),
            None => {
                let (min, value, _) = unbounded(a);
                Calc::Clamp { min, value, max: b }
            }
        }),
        (Calc::Clamp { .. }, Calc::Clamp { .. }) => None,
    }
}

/// `max(a, b)`, if we can write it as one value.
fn larger(a: Calc, b: Calc) -> Option<Calc> {
    match (a, b) {
        (Calc::Number(a), Calc::Number(b)) => Some(Calc::Number(a.max(b))),
        (Calc::Number(_), _) | (_, Calc::Number(_)) => None,
        (Calc::Clamp { min, value, max }, Calc::Length(other))
        | (Calc::Length(other), Calc::Clamp { min, value, max }) => {
            if let Some(min) = bound(min, other, Larger) {
                Some(Calc::Clamp { min, value, max })
            } else if max.px == f32::INFINITY {
                // `max(max(value, min), other)` is `max(max(value, other), min)`.
                let value = pick(value, other, Larger)?;
                Some(Calc::Clamp { min, value, max })
            } else {
                None
            }
        }
        (Calc::Length(a), Calc::Length(b)) => Some(match pick(a, b, Larger) {
            Some(larger) => Calc::Length(larger),
            None => {
                let (_, value, max) = unbounded(a);
                Calc::Clamp { min: b, value, max }
            }
        }),
        (Calc::Clamp { .. }, Calc::Clamp { .. }) => None,
    }
}

/// Which of two lengths [`pick`] picks.
#[derive(Clone, Copy)]
enum Pick {
    Smaller,
    Larger,
}
use Pick::{Larger, Smaller};

/// A bound and another length put together, as by [`pick`]: the other
/// length if there is no bound (it is infinite).
fn bound(bound: Linear, other: Linear, which: Pick) -> Option<Linear> {
    if bound.px.is_infinite() {
        Some(other)
    } else {
        pick(bound, other, which)
    }
}

/// The smaller or larger of two lengths, if it is the same one whatever
/// they are measured against: if one has no more pixels and no more
/// percentage than the other. (What a percentage is taken of is never
/// negative.)
fn pick(a: Linear, b: Linear, which: Pick) -> Option<Linear> {
    let a_is_smaller = a.px <= b.px && a.percent <= b.percent;
    let b_is_smaller = b.px <= a.px && b.percent <= a.percent;
    match which {
        Smaller if a_is_smaller => Some(a),
        Smaller if b_is_smaller => Some(b),
        Larger if a_is_smaller => Some(b),
        Larger if b_is_smaller => Some(a),
        _ => None,
    }
}

/// Parses `a + b - c ...` inside `calc()`: the contents of the brackets.
/// See <https://www.w3.org/TR/css-values-4/#calc-func>
fn parse_sum(input: &mut Parser) -> Result<Calc, Error> {
    let mut total = parse_product(input)?;
    while let Ok(sign) = input.try_parse(|input| match input.next()? {
        Token::Delim('+') => Ok(1.0),
        Token::Delim('-') => Ok(-1.0),
        _ => Err(input.new_error_for_next_token::<()>()),
    }) {
        let term = parse_product(input)?;
        total = match (total, term) {
            (Calc::Number(a), Calc::Number(b)) => Calc::Number(a + sign * b),
            (Calc::Length(a), Calc::Length(b)) => Calc::Length(a.plus(b.times(sign))),
            // Adding a length to a clamp moves all of it.
            (Calc::Clamp { min, value, max }, Calc::Length(shift)) => {
                let shift = shift.times(sign);
                Calc::Clamp {
                    min: min.plus(shift),
                    value: value.plus(shift),
                    max: max.plus(shift),
                }
            }
            (Calc::Length(shift), Calc::Clamp { min, value, max }) if sign > 0.0 => Calc::Clamp {
                min: min.plus(shift),
                value: value.plus(shift),
                max: max.plus(shift),
            },
            // A number and a length cannot be added; nor can two clamps
            // be written as one.
            _ => return Err(input.new_error_for_next_token()),
        };
    }
    Ok(total)
}

/// Parses `a * b / c ...` inside `calc()`.
fn parse_product(input: &mut Parser) -> Result<Calc, Error> {
    let mut total = parse_calc_value(input)?;
    while let Ok(multiply) = input.try_parse(|input| match input.next()? {
        Token::Delim('*') => Ok(true),
        Token::Delim('/') => Ok(false),
        _ => Err(input.new_error_for_next_token::<()>()),
    }) {
        let factor = parse_calc_value(input)?;
        total = match (total, factor, multiply) {
            (Calc::Number(a), Calc::Number(b), true) => Calc::Number(a * b),
            (Calc::Number(a), Calc::Number(b), false) if b != 0.0 => Calc::Number(a / b),
            (value, Calc::Number(b), true) | (Calc::Number(b), value, true) => {
                scale(value, b).ok_or_else(|| input.new_error_for_next_token())?
            }
            (value, Calc::Number(b), false) if b != 0.0 => {
                scale(value, 1.0 / b).ok_or_else(|| input.new_error_for_next_token())?
            }
            // Lengths cannot be multiplied together, or divide; nothing can
            // be divided by zero.
            _ => return Err(input.new_error_for_next_token()),
        };
    }
    Ok(total)
}

/// A length or clamp multiplied by `factor`. A clamp can only be made
/// bigger or smaller: with a negative factor, its bounds would swap.
fn scale(value: Calc, factor: f32) -> Option<Calc> {
    match value {
        Calc::Number(number) => Some(Calc::Number(number * factor)),
        Calc::Length(length) => Some(Calc::Length(length.times(factor))),
        Calc::Clamp { min, value, max } if factor > 0.0 => Some(Calc::Clamp {
            min: min.times(factor),
            value: value.times(factor),
            max: max.times(factor),
        }),
        Calc::Clamp { .. } => None,
    }
}

/// Parses a number, a length, a bracketed sum or a math function, inside
/// `calc()`.
fn parse_calc_value(input: &mut Parser) -> Result<Calc, Error> {
    match input.next()?.clone() {
        Token::Number { value, .. } => Ok(Calc::Number(value)),
        Token::Percentage { unit_value, .. } => Ok(Calc::Length(Linear {
            px: 0.0,
            percent: unit_value * 100.0,
        })),
        Token::Dimension { value, unit, .. } => {
            match length_in_pixels(value, &unit.to_ascii_lowercase()) {
                Some(px) => Ok(Calc::Length(Linear { px, percent: 0.0 })),
                None => Err(input.new_error_for_next_token()),
            }
        }
        Token::ParenthesisBlock => input.parse_nested_block(parse_sum),
        Token::Function(name) if is_math_function(&name) => {
            input.parse_nested_block(|input| parse_math_function(&name, input))
        }
        _ => Err(input.new_error_for_next_token()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value of `css`, a math function such as `min(1px, 2px)`.
    fn calc(css: &str) -> Option<Calc> {
        let mut input = Parser::new(css);
        let name = match input.next() {
            Ok(Token::Function(name)) => name.clone(),
            _ => return None,
        };
        input
            .parse_nested_block(|input| parse_math_function(&name, input))
            .ok()
    }

    fn px(px: f32) -> Linear {
        Linear { px, percent: 0.0 }
    }

    fn percent(percent: f32) -> Linear {
        Linear { px: 0.0, percent }
    }

    #[test]
    fn pixels_come_to_pixels() {
        assert_eq!(calc("min(10px, 1em, 2px)"), Some(Calc::Length(px(2.0))));
        assert_eq!(calc("max(10px, 1em)"), Some(Calc::Length(px(16.0))));
        assert_eq!(calc("clamp(1px, 5px, 3px)"), Some(Calc::Length(px(3.0))));
        // The lower bound wins if they cross.
        assert_eq!(calc("clamp(4px, 5px, 3px)"), Some(Calc::Length(px(4.0))));
        assert_eq!(calc("calc(min(2px, 3px) * 2)"), Some(Calc::Length(px(4.0))));
        assert_eq!(calc("min(2, 3)"), Some(Calc::Number(2.0)));
        // Those with the same percentage go together, wherever they are.
        assert_eq!(calc("min(20px, 10%, 30px)"), calc("min(20px, 10%)"));
        assert_eq!(calc("max(10%, 20px, 5%)"), calc("max(10%, 20px)"));
        assert_eq!(calc("max(10%, 5%)"), calc("calc(10%)"));
        assert_eq!(calc("min(100% - 1px, 100%)"), calc("calc(100% - 1px)"));
    }

    #[test]
    fn percentages_keep_their_bounds() {
        let infinite = Linear {
            px: f32::NEG_INFINITY,
            percent: 0.0,
        };
        assert_eq!(
            calc("min(100%, 1200px)"),
            Some(Calc::Clamp {
                min: infinite,
                value: percent(100.0),
                max: px(1200.0),
            })
        );
        assert_eq!(
            calc("calc(min(100% - 2em, 600px) + 1px)"),
            Some(Calc::Clamp {
                min: infinite,
                value: Linear {
                    px: -31.0,
                    percent: 100.0
                },
                max: px(601.0),
            })
        );
        assert_eq!(
            calc("clamp(1em, 50%, 40em)"),
            Some(Calc::Clamp {
                min: px(16.0),
                value: percent(50.0),
                max: px(640.0),
            })
        );
    }

    #[test]
    fn what_cant_be_one_value_is_an_error() {
        // None of the three is always the smallest.
        assert_eq!(calc("min(10%, 20px, 30% - 1px)"), None);
        assert_eq!(calc("min(1px, 2)"), None);
        assert_eq!(calc("calc(min(10%, 1px) * -1)"), None);
        assert_eq!(calc("calc(min(10%, 1px) + max(10%, 1px))"), None);
        assert_eq!(calc("clamp(1px, 2px)"), None);
        assert_eq!(calc("min()"), None);
    }
}
