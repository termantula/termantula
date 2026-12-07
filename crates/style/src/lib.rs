//! Styling for Termantula: parsing CSS into rules, matching selectors
//! against elements, and running the cascade to give every element its
//! computed style.
//!
//! The usual order: [`style_sources`] lists a page's stylesheets, the caller
//! fetches any linked ones, [`Stylesheet::parse`] reads each, and
//! [`compute_styles`] gives a [`Styles`] table with every element's
//! [`ComputedStyle`].
//!
//! Parsing is built on `cssparser`, Servo's CSS tokenizer. It splits the
//! text into tokens and rules and recovers from errors the way the CSS spec
//! says; we turn the pieces into our own selectors and values.
//!
//! It depends only on the `dom` crate.

mod cascade;
mod matching;
mod selector;
mod values;

pub use cascade::{ComputedStyle, StyleSource, Styles, compute_styles, style_sources};
pub use matching::Specificity;

pub use selector::{
    AttributeOperator, AttributeSelector, Combinator, Compound, PseudoClass, Selector, Step,
};
pub use values::{
    Color, CssWideKeyword, Declaration, Display, FontStyle, FontWeight, Property, Rgba,
    TRANSPARENT, TextDecorationLine, Value, WhiteSpace,
};

use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, Parser, ParserState, QualifiedRuleParser,
    RuleBodyItemParser, RuleBodyParser, StyleSheetParser,
};

use selector::Error;

/// A parsed stylesheet: its style rules, in order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stylesheet {
    /// The rules we could parse. Invalid rules and at-rules (`@media`,
    /// `@font-face`...) are skipped for now.
    pub rules: Vec<Rule>,
}

/// A style rule, such as `h1, h2 { color: navy }`.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// The rule applies to elements matching any of these.
    pub selectors: Vec<Selector>,
    /// The declarations we support, in order.
    pub declarations: Vec<Declaration>,
}

impl Stylesheet {
    /// Parses a stylesheet, such as the contents of a `<style>` element.
    ///
    /// This never fails: like a browser, it skips what it cannot parse.
    pub fn parse(css: &str) -> Stylesheet {
        let mut parser = Parser::new(css);
        let rules = StyleSheetParser::new(&mut parser, &mut TopLevelParser)
            // Each item is a rule or an error; keep the rules.
            .filter_map(|result| result.ok())
            .collect();
        Stylesheet { rules }
    }
}

impl Selector {
    /// Parses a comma-separated selector list, such as `h1, nav > a`.
    /// Returns `None` if any selector in it is invalid or unsupported.
    pub fn parse_list(css: &str) -> Option<Vec<Selector>> {
        let mut parser = Parser::new(css);
        parser.parse_entirely(selector::parse_selector_list).ok()
    }
}

/// Parses a list of declarations, such as the value of a `style` attribute
/// (`color: red; font-weight: bold`). Unsupported and invalid declarations
/// are skipped.
pub fn parse_declarations(css: &str) -> Vec<Declaration> {
    let mut parser = Parser::new(css);
    parse_declaration_list(&mut parser)
}

/// Parses declarations up to the end of `input`.
fn parse_declaration_list(input: &mut Parser) -> Vec<Declaration> {
    RuleBodyParser::new(input, &mut DeclarationListParser)
        .filter_map(|result| result.ok())
        .collect()
}

// `cssparser` finds the rules and declarations, and calls these "parser"
// types to turn each piece into something of ours. Each `impl ... for ...`
// below fills in one of its traits: a trait is a set of methods a type
// promises to have, and `cssparser`'s code calls them.

/// Turns the top-level pieces of a stylesheet into [`Rule`]s.
struct TopLevelParser;

impl<'i> QualifiedRuleParser<'i> for TopLevelParser {
    /// The part before the `{`: the selectors.
    type Prelude = Vec<Selector>;
    type QualifiedRule = Rule;
    type Error = ();

    fn parse_prelude(&mut self, input: &mut Parser<'i>) -> Result<Vec<Selector>, Error> {
        selector::parse_selector_list(input)
    }

    fn parse_block(
        &mut self,
        selectors: Vec<Selector>,
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Rule, Error> {
        Ok(Rule {
            selectors,
            declarations: parse_declaration_list(input),
        })
    }
}

/// At-rules such as `@media` are not supported yet. The trait's default
/// methods reject them, so they are skipped.
impl<'i> AtRuleParser<'i> for TopLevelParser {
    type Prelude = ();
    type AtRule = Rule;
    type Error = ();
}

/// Turns each `property: value` inside a rule (or a `style` attribute) into
/// a [`Declaration`].
struct DeclarationListParser;

impl<'i> DeclarationParser<'i> for DeclarationListParser {
    type Declaration = Declaration;
    type Error = ();

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
        _start: &ParserState,
    ) -> Result<Declaration, Error> {
        let name = name.to_ascii_lowercase();
        // The value is everything before `!important`, if that is there.
        let value = input.parse_until_before(cssparser::Delimiter::Bang, |input| {
            values::parse_value(&name, input)
        })?;
        let important = input.try_parse(cssparser::parse_important).is_ok();
        input.expect_exhausted()?;
        Ok(Declaration { value, important })
    }
}

// A list of declarations may also contain nested rules and at-rules. We do
// not support those (yet), so these use the default methods, which reject
// them.
impl<'i> AtRuleParser<'i> for DeclarationListParser {
    type Prelude = ();
    type AtRule = Declaration;
    type Error = ();
}

impl<'i> QualifiedRuleParser<'i> for DeclarationListParser {
    type Prelude = ();
    type QualifiedRule = Declaration;
    type Error = ();
}

impl<'i> RuleBodyItemParser<'i, Declaration, ()> for DeclarationListParser {
    fn parse_declarations(&self) -> bool {
        true
    }
    fn parse_qualified(&self) -> bool {
        false
    }
}
