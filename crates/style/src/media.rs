//! Media queries, such as `screen and (min-width: 600px)`: parsing them,
//! and testing them against the viewport.
//!
//! See https://www.w3.org/TR/mediaqueries-4/ (and Media Queries 5 for the
//! `prefers-*` features).

use cssparser::{Parser, Token};

use crate::selector::Error;

/// What media queries such as `(min-width: 600px)` are tested against: the
/// size of the area the page is shown in, in CSS pixels, and whether the
/// page's scripts run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    /// The width, in CSS pixels.
    pub width: f32,
    /// The height, in CSS pixels.
    pub height: f32,
    /// Whether the page's scripts run, for `@media (scripting)` and to hide
    /// `<noscript>`.
    pub scripting: bool,
}

impl Default for Viewport {
    /// An 80×24 terminal with 8×16 pixel cells.
    fn default() -> Viewport {
        Viewport {
            width: 640.0,
            height: 384.0,
            scripting: false,
        }
    }
}

/// A comma-separated list of media queries. It matches if any query in it
/// does; an empty list (as in `<style media="">`) matches everything.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaQueryList {
    queries: Vec<MediaQuery>,
}

/// One media query, such as `not print` or `screen and (width < 40em)`.
#[derive(Debug, Clone, PartialEq)]
struct MediaQuery {
    /// Whether it starts with `not`, which negates the whole query.
    negated: bool,
    /// Whether the media type (`all`, `screen`, `print`...) is one we are.
    type_matches: bool,
    /// The conditions after the type, if any.
    condition: Option<Condition>,
}

/// A test on the viewport, such as `(min-width: 600px) and (hover)`.
#[derive(Debug, Clone, PartialEq)]
enum Condition {
    Feature(Feature),
    Not(Box<Condition>),
    And(Vec<Condition>),
    Or(Vec<Condition>),
    /// Something in brackets we do not understand. The spec says to treat
    /// it as "unknown", which in the end means false.
    Unknown,
}

/// A media feature test, such as `(min-width: 600px)` or `(hover)`.
#[derive(Debug, Clone, PartialEq)]
struct Feature {
    /// The feature's name, without `min-` or `max-`.
    name: String,
    /// Comparisons of the feature with values. `min-width: 600px` is stored
    /// as `width >= 600px`. Empty for a test on its own like `(hover)`.
    comparisons: Vec<(Comparison, Value)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Comparison {
    Less,
    LessOrEqual,
    Equal,
    GreaterOrEqual,
    Greater,
}

impl Comparison {
    /// The same test with the two sides swapped: `600px < width` is
    /// `width > 600px`.
    fn flip(self) -> Comparison {
        match self {
            Comparison::Less => Comparison::Greater,
            Comparison::LessOrEqual => Comparison::GreaterOrEqual,
            Comparison::Equal => Comparison::Equal,
            Comparison::GreaterOrEqual => Comparison::LessOrEqual,
            Comparison::Greater => Comparison::Less,
        }
    }

    fn holds(self, left: f32, right: f32) -> bool {
        match self {
            Comparison::Less => left < right,
            Comparison::LessOrEqual => left <= right,
            Comparison::Equal => left == right,
            Comparison::GreaterOrEqual => left >= right,
            Comparison::Greater => left > right,
        }
    }
}

/// A value in a media feature, or the viewport's value for a feature.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Number(f32),
    /// A length, in CSS pixels.
    Length(f32),
    /// A ratio such as `16/9`, as a number.
    Ratio(f32),
    /// A resolution, in dots per CSS pixel (`dppx`).
    Resolution(f32),
    /// A keyword, in lower case.
    Keyword(String),
}

impl MediaQueryList {
    /// Parses a media query list, such as the `media` attribute of
    /// `<style>`. A query that cannot be parsed matches nothing, but the
    /// others in the list still count.
    pub fn parse(text: &str) -> MediaQueryList {
        let mut parser = Parser::new(text);
        parse_media_query_list(&mut parser)
    }

    /// Whether the list matches `viewport`.
    pub fn matches(&self, viewport: &Viewport) -> bool {
        self.queries.is_empty() || self.queries.iter().any(|query| query.matches(viewport))
    }
}

/// Parses a media query list up to the end of `input`.
pub(crate) fn parse_media_query_list(input: &mut Parser) -> MediaQueryList {
    if input.is_exhausted() {
        return MediaQueryList::default();
    }
    // Each query is parsed up to the next comma. One that is invalid
    // becomes `not all`, which matches nothing.
    let queries = input
        .parse_comma_separated(|input| {
            let query = parse_query(input).unwrap_or_else(|_| {
                // Skip the rest of the bad query, up to the comma.
                while input.next().is_ok() {}
                MediaQuery {
                    negated: false,
                    type_matches: false,
                    condition: None,
                }
            });
            Ok::<_, Error>(query)
        })
        .unwrap_or_default();
    MediaQueryList { queries }
}

impl MediaQuery {
    fn matches(&self, viewport: &Viewport) -> bool {
        let condition = match &self.condition {
            // "Unknown" counts as false.
            Some(condition) => condition.evaluate(viewport) == Some(true),
            None => true,
        };
        let result = self.type_matches && condition;
        result != self.negated
    }
}

impl Condition {
    /// The result: `Some(true)`, `Some(false)`, or `None` for unknown.
    /// Unknown combines with `and`, `or` and `not` as the spec says (three-
    /// valued logic): `false and unknown` is false, `true or unknown` true.
    fn evaluate(&self, viewport: &Viewport) -> Option<bool> {
        match self {
            Condition::Feature(feature) => feature.evaluate(viewport),
            Condition::Not(inner) => inner.evaluate(viewport).map(|result| !result),
            Condition::And(parts) => {
                let results: Vec<_> = parts.iter().map(|part| part.evaluate(viewport)).collect();
                if results.contains(&Some(false)) {
                    Some(false)
                } else if results.contains(&None) {
                    None
                } else {
                    Some(true)
                }
            }
            Condition::Or(parts) => {
                let results: Vec<_> = parts.iter().map(|part| part.evaluate(viewport)).collect();
                if results.contains(&Some(true)) {
                    Some(true)
                } else if results.contains(&None) {
                    None
                } else {
                    Some(false)
                }
            }
            Condition::Unknown => None,
        }
    }
}

impl Feature {
    fn evaluate(&self, viewport: &Viewport) -> Option<bool> {
        let actual = viewport_value(&self.name, viewport)?;
        if self.comparisons.is_empty() {
            // On its own, as in `(hover)`: true unless the value is zero or
            // `none`.
            return Some(match actual {
                Value::Number(value)
                | Value::Length(value)
                | Value::Ratio(value)
                | Value::Resolution(value) => value != 0.0,
                Value::Keyword(keyword) => keyword != "none" && keyword != "no-preference",
            });
        }
        let mut result = true;
        for (comparison, wanted) in &self.comparisons {
            result &= compare(&actual, *comparison, wanted)?;
        }
        Some(result)
    }
}

/// Compares the viewport's value of a feature with a value from the query.
/// `None` if they cannot be compared, such as a length with a keyword.
fn compare(actual: &Value, comparison: Comparison, wanted: &Value) -> Option<bool> {
    let numbers = match (actual, wanted) {
        (Value::Length(actual), Value::Length(wanted)) => (*actual, *wanted),
        // A plain `0` is a valid length.
        (Value::Length(actual), Value::Number(wanted)) if *wanted == 0.0 => (*actual, 0.0),
        (Value::Number(actual), Value::Number(wanted)) => (*actual, *wanted),
        (Value::Ratio(actual), Value::Ratio(wanted) | Value::Number(wanted)) => (*actual, *wanted),
        (Value::Resolution(actual), Value::Resolution(wanted)) => (*actual, *wanted),
        (Value::Keyword(actual), Value::Keyword(wanted)) => {
            // Keywords can only be equal or not.
            return (comparison == Comparison::Equal).then(|| actual == wanted);
        }
        _ => return None,
    };
    Some(comparison.holds(numbers.0, numbers.1))
}

/// The viewport's value for a media feature, or `None` for a feature we
/// do not know.
fn viewport_value(name: &str, viewport: &Viewport) -> Option<Value> {
    let keyword = |word: &str| Some(Value::Keyword(word.to_string()));
    match name {
        "width" | "device-width" => Some(Value::Length(viewport.width)),
        "height" | "device-height" => Some(Value::Length(viewport.height)),
        "aspect-ratio" | "device-aspect-ratio" => {
            Some(Value::Ratio(viewport.width / viewport.height.max(1.0)))
        }
        "orientation" if viewport.height >= viewport.width => keyword("portrait"),
        "orientation" => keyword("landscape"),
        // Bits per colour channel: truecolor terminals have 8.
        "color" => Some(Value::Number(8.0)),
        "monochrome" | "color-index" | "grid" => Some(Value::Number(0.0)),
        "resolution" => Some(Value::Resolution(1.0)),
        // We lay pages out like a desktop browser, so we claim its kind of
        // pointer, which keeps sites from switching to touch layouts.
        "hover" | "any-hover" => keyword("hover"),
        "pointer" | "any-pointer" => keyword("fine"),
        "scripting" if viewport.scripting => keyword("enabled"),
        "scripting" => keyword("none"),
        // Until we show colours, the page's light scheme is as good as any.
        "prefers-color-scheme" => keyword("light"),
        "prefers-reduced-motion"
        | "prefers-reduced-transparency"
        | "prefers-reduced-data"
        | "prefers-contrast" => keyword("no-preference"),
        "forced-colors" | "inverted-colors" => keyword("none"),
        "update" => keyword("fast"),
        "display-mode" => keyword("browser"),
        "dynamic-range" | "video-dynamic-range" => keyword("standard"),
        "color-gamut" => keyword("srgb"),
        "overflow-block" | "overflow-inline" => keyword("scroll"),
        _ => None,
    }
}

/// Parses one media query.
fn parse_query(input: &mut Parser) -> Result<MediaQuery, Error> {
    // A query may be just a condition, like `(min-width: 600px)`.
    if let Ok(condition) = input.try_parse(|input| parse_condition(input, true)) {
        input.expect_exhausted()?;
        return Ok(MediaQuery {
            negated: false,
            type_matches: true,
            condition: Some(condition),
        });
    }

    // Otherwise: [not | only] type [and condition].
    let mut word = input.expect_ident_cloned()?.to_ascii_lowercase();
    let mut negated = false;
    if word == "not" || word == "only" {
        negated = word == "not";
        word = input.expect_ident_cloned()?.to_ascii_lowercase();
    }
    let type_matches = match word.as_str() {
        "all" | "screen" => true,
        // These words cannot be a media type.
        "not" | "only" | "and" | "or" | "layer" => return Err(input.new_error_for_next_token()),
        // `print`, and old types like `tv` and `handheld`, which now
        // match nothing.
        _ => false,
    };
    let condition = if input
        .try_parse(|input| input.expect_ident_matching("and"))
        .is_ok()
    {
        // After a type, `or` is not allowed without brackets.
        Some(parse_condition(input, false)?)
    } else {
        None
    };
    input.expect_exhausted()?;
    Ok(MediaQuery {
        negated,
        type_matches,
        condition,
    })
}

/// Parses a condition: `not (a)`, or `(a) and (b) ...`, or (if `allow_or`)
/// `(a) or (b) ...`.
fn parse_condition(input: &mut Parser, allow_or: bool) -> Result<Condition, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("not"))
        .is_ok()
    {
        return Ok(Condition::Not(Box::new(parse_in_parens(input)?)));
    }
    let first = parse_in_parens(input)?;
    let mut parts = vec![first];
    let mut joiner: Option<String> = None;
    loop {
        let state = input.state();
        let Ok(word) = input.expect_ident_cloned() else {
            input.reset(&state);
            break;
        };
        let word = word.to_ascii_lowercase();
        let allowed = (word == "and" || (word == "or" && allow_or))
            && joiner.as_ref().is_none_or(|joiner| *joiner == word);
        if !allowed {
            // `a and b or c` must be written with brackets.
            return Err(input.new_error_for_next_token());
        }
        parts.push(parse_in_parens(input)?);
        joiner = Some(word);
    }
    Ok(match joiner.as_deref() {
        None => parts.remove(0),
        Some("and") => Condition::And(parts),
        _ => Condition::Or(parts),
    })
}

/// Parses `( condition )` or `( feature )`. Anything else in brackets, or a
/// function like `foo(...)`, is "unknown" rather than an error.
fn parse_in_parens(input: &mut Parser) -> Result<Condition, Error> {
    match input.next()?.clone() {
        Token::ParenthesisBlock => input.parse_nested_block(|input| {
            let condition = input.try_parse(|input| {
                let condition = parse_condition(input, true)?;
                input.expect_exhausted()?;
                Ok::<_, Error>(condition)
            });
            if let Ok(condition) = condition {
                return Ok(condition);
            }
            let feature = input.try_parse(|input| {
                let feature = parse_feature(input)?;
                input.expect_exhausted()?;
                Ok::<_, Error>(feature)
            });
            if let Ok(feature) = feature {
                return Ok(Condition::Feature(feature));
            }
            while input.next().is_ok() {}
            Ok(Condition::Unknown)
        }),
        Token::Function(_) => input.parse_nested_block(|input| {
            while input.next().is_ok() {}
            Ok(Condition::Unknown)
        }),
        _ => Err(input.new_error_for_next_token()),
    }
}

/// Parses the inside of a feature test: `hover`, `min-width: 600px`,
/// `width >= 600px`, `600px <= width`, or `400px < width < 900px`.
fn parse_feature(input: &mut Parser) -> Result<Feature, Error> {
    if let Ok(name) = input.try_parse(|input| input.expect_ident_cloned()) {
        let name = name.to_ascii_lowercase();
        if input.is_exhausted() {
            return Ok(Feature {
                name,
                comparisons: Vec::new(),
            });
        }
        if input.try_parse(|input| input.expect_colon()).is_ok() {
            let value = parse_value(input)?;
            let (name, comparison) = if let Some(name) = name.strip_prefix("min-") {
                (name.to_string(), Comparison::GreaterOrEqual)
            } else if let Some(name) = name.strip_prefix("max-") {
                (name.to_string(), Comparison::LessOrEqual)
            } else {
                (name, Comparison::Equal)
            };
            return Ok(Feature {
                name,
                comparisons: vec![(comparison, value)],
            });
        }
        let comparison = parse_comparison(input)?;
        let value = parse_value(input)?;
        return Ok(Feature {
            name,
            comparisons: vec![(comparison, value)],
        });
    }

    // The value comes first: flip the comparison so the feature is on the
    // left, as in the other forms.
    let first = parse_value(input)?;
    let comparison = parse_comparison(input)?;
    let name = input.expect_ident_cloned()?.to_ascii_lowercase();
    let mut comparisons = vec![(comparison.flip(), first)];
    if !input.is_exhausted() {
        let comparison = parse_comparison(input)?;
        comparisons.push((comparison, parse_value(input)?));
    }
    Ok(Feature { name, comparisons })
}

/// Parses `<`, `<=`, `=`, `>=` or `>`.
fn parse_comparison(input: &mut Parser) -> Result<Comparison, Error> {
    let first = match input.next()? {
        Token::Delim(delim @ ('<' | '>' | '=')) => *delim,
        _ => return Err(input.new_error_for_next_token()),
    };
    // `<=` is two tokens, with no space between them.
    let or_equal = first != '='
        && input
            .try_parse(|input| match input.next_including_whitespace() {
                Ok(Token::Delim('=')) => Ok(()),
                _ => Err(()),
            })
            .is_ok();
    Ok(match (first, or_equal) {
        ('<', false) => Comparison::Less,
        ('<', true) => Comparison::LessOrEqual,
        ('>', false) => Comparison::Greater,
        ('>', true) => Comparison::GreaterOrEqual,
        _ => Comparison::Equal,
    })
}

/// Parses a value: a number, a length, a ratio like `16/9`, a resolution,
/// a keyword, or `calc(...)`.
fn parse_value(input: &mut Parser) -> Result<Value, Error> {
    let value = match input.next()?.clone() {
        Token::Number { value, .. } => {
            // `16/9` (or `16 / 9`) is a ratio.
            let denominator = input.try_parse(|input| {
                input.expect_delim('/')?;
                input.expect_number()
            });
            match denominator {
                Ok(denominator) if denominator != 0.0 => Value::Ratio(value / denominator),
                Ok(_) => return Err(input.new_error_for_next_token()),
                Err(_) => Value::Number(value),
            }
        }
        Token::Dimension { value, unit, .. } => {
            let unit = unit.to_ascii_lowercase();
            if let Some(pixels) = length_in_pixels(value, &unit) {
                Value::Length(pixels)
            } else {
                match unit.as_str() {
                    "dppx" | "x" => Value::Resolution(value),
                    "dpi" => Value::Resolution(value / 96.0),
                    "dpcm" => Value::Resolution(value * 2.54 / 96.0),
                    _ => return Err(input.new_error_for_next_token()),
                }
            }
        }
        Token::Ident(keyword) => Value::Keyword(keyword.to_ascii_lowercase()),
        Token::Function(name) if name.eq_ignore_ascii_case("calc") => {
            match input.parse_nested_block(parse_sum)? {
                Calc::Number(value) => Value::Number(value),
                // A media query has nothing to take a percentage of.
                Calc::Length { px, percent: 0.0 } => Value::Length(px),
                Calc::Length { .. } => return Err(input.new_error_for_next_token()),
            }
        }
        _ => return Err(input.new_error_for_next_token()),
    };
    Ok(value)
}

/// A length in CSS pixels. In media queries, `em` and `rem` are the
/// browser's default font size, 16px.
/// See https://www.w3.org/TR/css-values-4/#absolute-lengths
pub(crate) fn length_in_pixels(value: f32, unit: &str) -> Option<f32> {
    let pixels_per_unit = match unit {
        "px" => 1.0,
        "em" | "rem" => 16.0,
        // Roughly half an em, as browsers do without font data.
        "ex" | "ch" => 8.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "q" => 96.0 / 25.4 / 4.0,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        _ => return None,
    };
    Some(value * pixels_per_unit)
}

/// A value inside `calc()`: a number, or a length: pixels plus a
/// percentage of what layout measures it against (either can be 0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Calc {
    Number(f32),
    Length { px: f32, percent: f32 },
}

/// Parses `a + b - c ...` inside `calc()`: the contents of the brackets.
/// See https://www.w3.org/TR/css-values-4/#calc-func
pub(crate) fn parse_sum(input: &mut Parser) -> Result<Calc, Error> {
    let mut total = parse_product(input)?;
    while let Ok(sign) = input.try_parse(|input| match input.next()? {
        Token::Delim('+') => Ok(1.0),
        Token::Delim('-') => Ok(-1.0),
        _ => Err(input.new_error_for_next_token::<()>()),
    }) {
        let term = parse_product(input)?;
        total = match (total, term) {
            (Calc::Number(a), Calc::Number(b)) => Calc::Number(a + sign * b),
            (Calc::Length { px, percent }, Calc::Length { px: b, percent: c }) => Calc::Length {
                px: px + sign * b,
                percent: percent + sign * c,
            },
            // A number and a length cannot be added.
            _ => return Err(input.new_error_for_next_token()),
        };
    }
    input.expect_exhausted()?;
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
            (Calc::Length { px, percent }, Calc::Number(b), true)
            | (Calc::Number(b), Calc::Length { px, percent }, true) => Calc::Length {
                px: px * b,
                percent: percent * b,
            },
            (Calc::Number(a), Calc::Number(b), false) if b != 0.0 => Calc::Number(a / b),
            (Calc::Length { px, percent }, Calc::Number(b), false) if b != 0.0 => Calc::Length {
                px: px / b,
                percent: percent / b,
            },
            // Lengths cannot be multiplied together, or divide; nothing can
            // be divided by zero.
            _ => return Err(input.new_error_for_next_token()),
        };
    }
    Ok(total)
}

/// Parses a number, a length, or a bracketed sum, inside `calc()`.
fn parse_calc_value(input: &mut Parser) -> Result<Calc, Error> {
    match input.next()?.clone() {
        Token::Number { value, .. } => Ok(Calc::Number(value)),
        Token::Percentage { unit_value, .. } => Ok(Calc::Length {
            px: 0.0,
            percent: unit_value * 100.0,
        }),
        Token::Dimension { value, unit, .. } => {
            match length_in_pixels(value, &unit.to_ascii_lowercase()) {
                Some(px) => Ok(Calc::Length { px, percent: 0.0 }),
                None => Err(input.new_error_for_next_token()),
            }
        }
        Token::ParenthesisBlock => input.parse_nested_block(parse_sum),
        Token::Function(name) if name.eq_ignore_ascii_case("calc") => {
            input.parse_nested_block(parse_sum)
        }
        _ => Err(input.new_error_for_next_token()),
    }
}
