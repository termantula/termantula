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
mod computed;
mod custom;
mod flex;
mod grid;
mod hints;
mod index;
mod matching;
mod media;
mod selector;
mod supports;
mod values;

pub use cascade::{
    ComputedStyle, StyleSource, Styles, compute_style, compute_styles, style_sources,
    style_sources_with_owners,
};
pub use computed::{COMPUTED_PROPERTIES, computed_value};
pub use flex::{
    ContentAlign, FlexBasis, FlexDirection, FlexProperty, FlexStyle, FlexValue, FlexWrap, ItemAlign,
};
pub use grid::{
    GridArea, GridAreas, GridAutoFlow, GridLine, GridProperty, GridStyle, GridValue, Repeat,
    TrackBreadth, TrackListItem, TrackSize,
};
pub use matching::Specificity;
pub use media::{MediaQueryList, Viewport};
pub use supports::{supports_condition, supports_declaration};

pub use selector::{
    AttributeOperator, AttributeSelector, Combinator, Compound, PseudoClass, Selector, Step,
};
pub use values::{
    BorderProperty, BorderStyle, BorderValue, BoxSizing, CaptionSide, Clear, Color, ContentPart,
    CssWideKeyword, Declaration, Display, Float, FontStyle, FontWeight, LengthPercentage,
    LengthPercentageAuto, ListStyleType, MEDIUM_BORDER, Overflow, Paint, Position, Property, Rgba,
    Side, TRANSPARENT, TextAlign, TextDecorationLine, Value, VerticalAlign, Visibility, WhiteSpace,
};

use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, Parser, ParserState, QualifiedRuleParser,
    RuleBodyItemParser, RuleBodyParser, StyleSheetParser,
};

use selector::Error;

/// A parsed stylesheet: its style rules, in order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stylesheet {
    /// The rules we could parse, including those inside `@media` blocks.
    /// Invalid rules, and other at-rules (`@supports`, `@font-face`...), are
    /// skipped for now.
    pub rules: Vec<Rule>,
}

/// A style rule, such as `h1, h2 { color: navy }`.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// The rule applies to elements matching any of these.
    pub selectors: Vec<Selector>,
    /// The declarations we support, in order.
    pub declarations: Vec<Declaration>,
    /// The media query lists of the `@media` blocks the rule is inside (and
    /// of the stylesheet's `media` attribute): it applies only if they all
    /// match. Empty for a rule that always applies.
    pub media: Vec<MediaQueryList>,
}

impl Rule {
    /// Whether the rule's media queries all match `viewport`.
    pub fn media_matches(&self, viewport: &Viewport) -> bool {
        self.media.iter().all(|list| list.matches(viewport))
    }
}

impl Stylesheet {
    /// Parses a stylesheet, such as the contents of a `<style>` element.
    ///
    /// This never fails: like a browser, it skips what it cannot parse.
    pub fn parse(css: &str) -> Stylesheet {
        let mut parser = Parser::new(css);
        Stylesheet {
            rules: parse_rule_list(&mut parser),
        }
    }

    /// Parses a stylesheet that applies only to `media`, the value of its
    /// `media` attribute (such as `print` or `(min-width: 600px)`).
    pub fn parse_for_media(css: &str, media: &str) -> Stylesheet {
        let mut sheet = Stylesheet::parse(css);
        if !media.trim().is_empty() {
            let media = MediaQueryList::parse(media);
            for rule in &mut sheet.rules {
                rule.media.insert(0, media.clone());
            }
        }
        sheet
    }
}

/// The text of each top-level rule in `css`, in order, such as
/// `h1 { color: navy }` or a whole `@media` block, with the whitespace and
/// comments around it left out. Any rule CSS's syntax allows is there,
/// including at-rules we don't support (`@font-face`); text that isn't a
/// rule at all, such as a selector without a block, is left out.
/// See https://drafts.csswg.org/cssom/#dom-cssstylesheet-cssrules
pub fn split_rules(css: &str) -> Vec<String> {
    let mut parser = Parser::new(css);
    let mut texts = Vec::new();
    let mut any_rule = AnyRuleParser;
    let mut iterator = StyleSheetParser::new(&mut parser, &mut any_rule);
    loop {
        let start = iterator.input.position();
        match iterator.next() {
            None => break,
            Some(Ok(())) => {
                let text = iterator.input.slice_from(start);
                texts.push(trim_comments(text).to_string());
            }
            Some(Err(_)) => {}
        }
    }
    texts
}

/// `text` without the whitespace and comments at its start and end.
fn trim_comments(text: &str) -> &str {
    let mut text = text.trim();
    loop {
        let before = text.len();
        if let Some(rest) = text.strip_prefix("/*") {
            text = rest
                .split_once("*/")
                .map_or("", |(_, after)| after)
                .trim_start();
        }
        if text.ends_with("*/")
            && let Some(start) = text.rfind("/*")
        {
            text = text[..start].trim_end();
        }
        if text.len() == before {
            return text;
        }
    }
}

/// Which rules of `sheets` apply at `viewport`, in order. If this is the
/// same for two viewports, the computed styles are too, so a resize that
/// does not change it needs no restyle.
pub fn media_state(sheets: &[Stylesheet], viewport: &Viewport) -> Vec<bool> {
    sheets
        .iter()
        .flat_map(|sheet| &sheet.rules)
        .map(|rule| rule.media_matches(viewport))
        .collect()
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

/// Parses a list of rules (a stylesheet, or the inside of `@media`) up to
/// the end of `input`.
fn parse_rule_list(input: &mut Parser) -> Vec<Rule> {
    StyleSheetParser::new(input, &mut TopLevelParser)
        // Each item is some rules (one style rule, or the rules inside an
        // `@media` block) or an error; keep the rules.
        .filter_map(|result| result.ok())
        .flatten()
        .collect()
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

/// Turns the top-level pieces of a stylesheet into [`Rule`]s. Each piece
/// gives a list of rules, because an `@media` block holds many.
struct TopLevelParser;

impl<'i> QualifiedRuleParser<'i> for TopLevelParser {
    /// The part before the `{`: the selectors.
    type Prelude = Vec<Selector>;
    type QualifiedRule = Vec<Rule>;
    type Error = ();

    fn parse_prelude(&mut self, input: &mut Parser<'i>) -> Result<Vec<Selector>, Error> {
        selector::parse_selector_list(input)
    }

    fn parse_block(
        &mut self,
        selectors: Vec<Selector>,
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Vec<Rule>, Error> {
        Ok(vec![Rule {
            selectors,
            declarations: parse_declaration_list(input),
            media: Vec::new(),
        }])
    }
}

/// What comes before the `{` of an at-rule we understand.
enum AtRulePrelude {
    /// `@media`, with its media query list.
    Media(MediaQueryList),
    /// `@supports`, with whether its condition holds.
    Supports(bool),
}

/// `@media` blocks give the rules inside them, each marked with the block's
/// media queries. `@supports` blocks give theirs if the condition holds,
/// and none if it doesn't. Other at-rules are rejected, so they are
/// skipped.
impl<'i> AtRuleParser<'i> for TopLevelParser {
    type Prelude = AtRulePrelude;
    type AtRule = Vec<Rule>;
    type Error = ();

    fn parse_prelude(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
    ) -> Result<AtRulePrelude, Error> {
        if name.eq_ignore_ascii_case("media") {
            Ok(AtRulePrelude::Media(media::parse_media_query_list(input)))
        } else if name.eq_ignore_ascii_case("supports") {
            Ok(AtRulePrelude::Supports(supports::parse_supports_condition(
                input,
            )?))
        } else {
            Err(input.new_error_for_next_token())
        }
    }

    fn parse_block(
        &mut self,
        prelude: AtRulePrelude,
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Vec<Rule>, Error> {
        match prelude {
            // The block holds rules, perhaps with more `@media` blocks
            // inside: the outer media queries go first.
            AtRulePrelude::Media(media) => {
                let mut rules = parse_rule_list(input);
                for rule in &mut rules {
                    rule.media.insert(0, media.clone());
                }
                Ok(rules)
            }
            AtRulePrelude::Supports(true) => Ok(parse_rule_list(input)),
            AtRulePrelude::Supports(false) => {
                skip_all(input);
                Ok(Vec::new())
            }
        }
    }
}

/// Accepts any rule, whatever is in it, for [`split_rules`].
struct AnyRuleParser;

/// Skips the rest of `input`.
fn skip_all(input: &mut Parser) {
    while input.next().is_ok() {}
}

impl<'i> QualifiedRuleParser<'i> for AnyRuleParser {
    type Prelude = ();
    type QualifiedRule = ();
    type Error = ();

    fn parse_prelude(&mut self, input: &mut Parser<'i>) -> Result<(), Error> {
        skip_all(input);
        Ok(())
    }

    fn parse_block(
        &mut self,
        (): (),
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<(), Error> {
        skip_all(input);
        Ok(())
    }
}

impl<'i> AtRuleParser<'i> for AnyRuleParser {
    type Prelude = ();
    type AtRule = ();
    type Error = ();

    fn parse_prelude(&mut self, _name: CowRcStr<'i>, input: &mut Parser<'i>) -> Result<(), Error> {
        skip_all(input);
        Ok(())
    }

    fn rule_without_block(&mut self, (): (), _start: &ParserState) -> Result<(), ()> {
        Ok(())
    }

    fn parse_block(
        &mut self,
        (): (),
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<(), Error> {
        skip_all(input);
        Ok(())
    }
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
        // The value is everything before `!important`, if that is there.
        let value = input.parse_until_before(cssparser::Delimiter::Bang, |input| {
            custom::parse_declaration_value(&name, input)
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
