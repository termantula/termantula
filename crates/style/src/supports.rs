//! `@supports` conditions, such as `(display: grid) and (not (gap: 1px))`:
//! whether this browser understands a declaration or a selector. A page uses
//! them to give browsers that lack a feature something else; here, what we
//! don't understand counts as not supported, so the page's fallback is used.
//!
//! The answer doesn't change while the page is shown, so it is worked out
//! once, as the stylesheet is parsed.
//! See <https://drafts.csswg.org/css-conditional-3/#at-supports> and
//! <https://drafts.csswg.org/css-conditional-4/#at-supports-ext>

use cssparser::{Parser, Token};

use crate::custom;
use crate::selector::{self, Error};

/// Parses a whole `@supports` condition and says whether it holds. A
/// condition that can't be parsed is an error, and the rule is then dropped,
/// as in browsers.
pub(crate) fn parse_supports_condition(input: &mut Parser) -> Result<bool, Error> {
    let holds = condition(input)?;
    input.expect_exhausted()?;
    Ok(holds)
}

/// Whether the declaration `property: value` is supported: for
/// `CSS.supports(property, value)`.
pub fn supports_declaration(property: &str, value: &str) -> bool {
    let mut input = Parser::new(value);
    parses_as(property, &mut input)
}

/// Whether `condition` (the part after `@supports`) holds: for
/// `CSS.supports(condition)`. One that can't be parsed doesn't.
pub fn supports_condition(condition: &str) -> bool {
    let mut input = Parser::new(condition);
    parse_supports_condition(&mut input).unwrap_or(false)
}

/// `not <in-parens>`, or `<in-parens>` joined to more by all `and` or all
/// `or` (mixing them needs brackets).
fn condition(input: &mut Parser) -> Result<bool, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("not"))
        .is_ok()
    {
        return Ok(!in_parens(input)?);
    }
    let mut holds = in_parens(input)?;
    let mut joiner: Option<bool> = None;
    loop {
        let state = input.state();
        let is_and = match input.next() {
            Ok(Token::Ident(word)) if word.eq_ignore_ascii_case("and") => true,
            Ok(Token::Ident(word)) if word.eq_ignore_ascii_case("or") => false,
            _ => {
                input.reset(&state);
                return Ok(holds);
            }
        };
        if joiner.is_some_and(|joiner| joiner != is_and) {
            return Err(input.new_error_for_next_token());
        }
        joiner = Some(is_and);
        let next = in_parens(input)?;
        holds = if is_and { holds && next } else { holds || next };
    }
}

/// `( <condition> )`, `( <declaration> )`, `selector(...)`, or another
/// function or bracketed text, which is never supported.
fn in_parens(input: &mut Parser) -> Result<bool, Error> {
    let token = input.next()?.clone();
    match token {
        Token::ParenthesisBlock => {
            input.parse_nested_block(|input| Ok(condition_or_declaration(input)))
        }
        Token::Function(name) if name.eq_ignore_ascii_case("selector") => {
            input.parse_nested_block(|input| {
                let supported =
                    selector::parse_selector_list(input).is_ok() && input.is_exhausted();
                skip_rest(input);
                Ok(supported)
            })
        }
        // Such as `font-tech(...)`, which we don't support, or a function
        // from a later level of the specification.
        Token::Function(_) => input.parse_nested_block(|input| {
            skip_rest(input);
            Ok(false)
        }),
        _ => Err(input.new_error_for_next_token()),
    }
}

/// Whether the rest of `input`, the inside of brackets, is a condition that
/// holds or a supported declaration: as in `(display: grid)`, or
/// `supports(display: grid)` in an `@import`.
pub(crate) fn condition_or_declaration(input: &mut Parser) -> bool {
    if let Ok(holds) = input.try_parse(parse_supports_condition) {
        return holds;
    }
    let supported = declaration(input);
    skip_rest(input);
    supported
}

/// Reads what is left of `input`, as a block must be read to its end.
fn skip_rest(input: &mut Parser) {
    while input.next().is_ok() {}
}

/// Whether the rest of `input` is a supported `property: value`.
fn declaration(input: &mut Parser) -> bool {
    let Ok(property) = input.expect_ident().map(|name| name.to_string()) else {
        return false;
    };
    if input.expect_colon().is_err() {
        return false;
    }
    parses_as(&property, input)
}

/// Whether the rest of `input` is a value we understand for `property`
/// (perhaps with `!important`).
fn parses_as(property: &str, input: &mut Parser) -> bool {
    let value = input.parse_until_before(cssparser::Delimiter::Bang, |input| {
        custom::parse_declaration_value(property, input)
    });
    let _ = input.try_parse(cssparser::parse_important);
    value.is_ok() && input.is_exhausted()
}

#[cfg(test)]
mod tests {
    use super::{supports_condition, supports_declaration};

    #[test]
    fn declarations_are_supported_if_we_understand_them() {
        assert!(supports_condition("(display: grid)"));
        assert!(supports_condition("( color : red )"));
        assert!(supports_condition("(--anything: at all)"));
        assert!(supports_condition("(color: var(--x))"));
        assert!(!supports_condition("(display: nonsense)"));
        assert!(!supports_condition("(no-such-property: 1)"));
        assert!(!supports_condition("(color)"));
        assert!(supports_declaration("display", "flex"));
        assert!(supports_declaration("color", "red !important"));
        assert!(!supports_declaration("display", "flex flex"));
    }

    #[test]
    fn conditions_combine_with_not_and_or() {
        assert!(supports_condition("not (display: nonsense)"));
        assert!(!supports_condition("not (display: grid)"));
        assert!(supports_condition("(display: grid) and (color: red)"));
        assert!(!supports_condition(
            "(display: grid) and (display: nonsense)"
        ));
        assert!(supports_condition("(display: nonsense) or (display: grid)"));
        assert!(supports_condition(
            "((display: nonsense) or (color: red)) and (not (display: nonsense))"
        ));
        // Mixing `and` and `or` needs brackets.
        assert!(!supports_condition(
            "(color: red) and (color: red) or (color: red)"
        ));
        assert!(!supports_condition("display: grid"));
        assert!(!supports_condition(""));
    }

    #[test]
    fn selectors_and_other_functions() {
        assert!(supports_condition("selector(a > b.c)"));
        assert!(supports_condition("selector(:not(.a))"));
        assert!(!supports_condition("selector(:no-such-pseudo-class)"));
        assert!(!supports_condition("font-tech(color-COLRv1)"));
        assert!(supports_condition(
            "font-tech(color-COLRv1) or (color: red)"
        ));
    }
}
