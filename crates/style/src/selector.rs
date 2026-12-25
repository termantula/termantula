//! CSS selectors, such as `nav > ul li.active a[href^="https:"]`, and how to
//! parse them. Matching them against elements is in `matching.rs`.
//!
//! See <https://www.w3.org/TR/selectors-4/>

use cssparser::{ParseError, Parser, Token};

/// The error type for parsing. We do not need details of what went wrong:
/// an invalid selector just makes its rule be skipped.
pub(crate) type Error = ParseError<()>;

/// A complex selector: compound selectors joined by combinators, such as
/// `div.note > p` (`div.note`, then the child combinator, then `p`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selector {
    /// The compound selectors, left to right. The first one's combinator is
    /// always [`Combinator::Descendant`] and has no meaning.
    pub steps: Vec<Step>,
    /// A pseudo-element at the end, such as `::before`. Rules with one style
    /// generated content, not the element itself.
    pub pseudo_element: Option<String>,
    /// For `::slotted(compound)` (whose `pseudo_element` is `slotted`):
    /// the compound that the elements a matching `<slot>` shows must
    /// match. It styles them, from inside the slot's shadow tree.
    /// See <https://drafts.csswg.org/css-scoping-1/#slotted-pseudo>
    pub slotted: Option<Compound>,
}

/// One compound selector and how it relates to the one before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// How this compound relates to the previous one.
    pub combinator: Combinator,
    /// The conditions on the element.
    pub compound: Compound,
}

/// How two compound selectors relate. In `A > B`, B is a child of A.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Combinator {
    /// `A B`: B is somewhere inside A.
    Descendant,
    /// `A > B`: B is a child of A.
    Child,
    /// `A + B`: B comes straight after A, with the same parent.
    NextSibling,
    /// `A ~ B`: B comes somewhere after A, with the same parent.
    SubsequentSibling,
}

/// A compound selector: conditions that must all hold for one element, such
/// as `a.external[href]:hover`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Compound {
    /// The tag name, in lower case, or `None` for any element (`*`).
    pub tag: Option<String>,
    /// Required ids (`#main`).
    pub ids: Vec<String>,
    /// Required classes (`.note`).
    pub classes: Vec<String>,
    /// Attribute conditions (`[href]`, `[lang|=en]`).
    pub attributes: Vec<AttributeSelector>,
    /// Pseudo-classes (`:first-child`, `:not(.x)`).
    pub pseudo_classes: Vec<PseudoClass>,
}

/// A condition on an attribute, such as `[href^="https:" i]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributeSelector {
    /// The attribute's name, in lower case.
    pub name: String,
    /// The test on its value.
    pub operator: AttributeOperator,
    /// Whether the value is compared ignoring ASCII case (the `i` flag).
    pub case_insensitive: bool,
}

/// The test an [`AttributeSelector`] makes on an attribute's value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttributeOperator {
    /// `[name]`: the attribute is present.
    Exists,
    /// `[name=value]`: the value is exactly `value`.
    Equals(String),
    /// `[name~=value]`: one of the space-separated words is `value`.
    Includes(String),
    /// `[name|=value]`: the value is `value` or starts with `value-`.
    DashMatch(String),
    /// `[name^=value]`: the value starts with `value`.
    Prefix(String),
    /// `[name$=value]`: the value ends with `value`.
    Suffix(String),
    /// `[name*=value]`: the value contains `value`.
    Substring(String),
}

/// A pseudo-class we understand. A selector with any other pseudo-class is
/// invalid, and its rule is skipped, as the spec requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PseudoClass {
    /// `:root`: the `<html>` element.
    Root,
    /// `:empty`: no child elements or text.
    Empty,
    /// `:first-child`.
    FirstChild,
    /// `:last-child`.
    LastChild,
    /// `:only-child`.
    OnlyChild,
    /// `:first-of-type`.
    FirstOfType,
    /// `:last-of-type`.
    LastOfType,
    /// `:only-of-type`.
    OnlyOfType,
    /// `:nth-child(an+b)`, stored as `a` and `b`.
    NthChild(i32, i32),
    /// `:nth-last-child(an+b)`.
    NthLastChild(i32, i32),
    /// `:nth-of-type(an+b)`.
    NthOfType(i32, i32),
    /// `:nth-last-of-type(an+b)`.
    NthLastOfType(i32, i32),
    /// `:link` and `:any-link`: an `<a>` or `<area>` with an `href`.
    Link,
    /// `:visited`. We never treat a link as visited.
    Visited,
    /// `:hover`, `:active`, `:focus` and the like: states that depend on
    /// the user. Treated as never matching for now.
    UserAction(String),
    /// `:checked`.
    Checked,
    /// `:disabled`.
    Disabled,
    /// `:enabled`.
    Enabled,
    /// `:defined`: any element but a custom element (`<my-widget>`) no
    /// script has defined yet.
    Defined,
    /// `:not(selectors)`.
    Not(Vec<Selector>),
    /// `:is(selectors)` (also `:matches()` and `:-webkit-any()`).
    Is(Vec<Selector>),
    /// `:where(selectors)`: like `:is()`, but adds no specificity.
    Where(Vec<Selector>),
    /// `:host`, or `:host(selectors)`: in a shadow tree's stylesheet, the
    /// shadow host (if it matches the selectors). It matches nothing
    /// else, not even the host for selectors outside its shadow tree.
    /// See <https://drafts.csswg.org/css-scoping-1/#host-selector>
    Host(Option<Vec<Selector>>),
}

/// Where a selector is being parsed: what `&`, the nesting selector, stands
/// for, and whether the selector used it.
/// See <https://drafts.csswg.org/css-nesting-1/#nest-selector>
struct Nesting<'a> {
    /// The selectors of the rule this one is nested in, or `None` at the top
    /// level, where `&` stands for the root element.
    parent: Option<&'a [Selector]>,
    /// Whether `&` was used.
    used: bool,
}

impl Nesting<'_> {
    /// The pseudo-class `&` is the same as: `:is()` of the parent's
    /// selectors (which can't stand for pseudo-elements), or `:root`.
    fn ampersand(&mut self) -> PseudoClass {
        self.used = true;
        match self.parent {
            Some(parent) => PseudoClass::Is(
                parent
                    .iter()
                    .filter(|selector| selector.pseudo_element.is_none())
                    .cloned()
                    .collect(),
            ),
            None => PseudoClass::Root,
        }
    }
}

/// Parses a comma-separated selector list, such as `h1, h2.title`. If any
/// selector in the list is invalid, the whole list is.
pub(crate) fn parse_selector_list(input: &mut Parser) -> Result<Vec<Selector>, Error> {
    let mut nesting = Nesting {
        parent: None,
        used: false,
    };
    input.parse_comma_separated(|input| parse_selector(input, &mut nesting))
}

/// Parses the selector list of a rule nested in a rule with the selectors
/// `parent`, such as `&:hover`, `.child` or `> li`. One without `&` is
/// relative to the parent: `.child` is `& .child`, and `> li` is `& > li`.
/// See <https://drafts.csswg.org/css-nesting-1/#syntax>
pub(crate) fn parse_nested_selector_list(
    input: &mut Parser,
    parent: &[Selector],
) -> Result<Vec<Selector>, Error> {
    input.parse_comma_separated(|input| {
        input.skip_whitespace();
        let state = input.state();
        let leading = match input.next() {
            Ok(Token::Delim('>')) => Some(Combinator::Child),
            Ok(Token::Delim('+')) => Some(Combinator::NextSibling),
            Ok(Token::Delim('~')) => Some(Combinator::SubsequentSibling),
            _ => {
                input.reset(&state);
                None
            }
        };
        let mut nesting = Nesting {
            parent: Some(parent),
            used: false,
        };
        let mut selector = parse_selector(input, &mut nesting)?;
        if leading.is_some() || !nesting.used {
            if let Some(first) = selector.steps.first_mut() {
                first.combinator = leading.unwrap_or(Combinator::Descendant);
            }
            let ampersand = Compound {
                pseudo_classes: vec![nesting.ampersand()],
                ..Compound::default()
            };
            selector.steps.insert(
                0,
                Step {
                    combinator: Combinator::Descendant,
                    compound: ampersand,
                },
            );
        }
        Ok(selector)
    })
}

/// Parses one complex selector, such as `ul > li a`.
fn parse_selector(input: &mut Parser, nesting: &mut Nesting) -> Result<Selector, Error> {
    let mut steps = Vec::new();
    let mut combinator = Combinator::Descendant;

    loop {
        let (compound, pseudo_element, slotted) = parse_compound(input, nesting)?;
        steps.push(Step {
            combinator,
            compound,
        });
        if pseudo_element.is_some() {
            // A pseudo-element must come last.
            input.expect_exhausted()?;
            return Ok(Selector {
                steps,
                pseudo_element,
                slotted,
            });
        }

        // What joins this compound to the next one: whitespace and/or one
        // of `>`, `+`, `~`. Or nothing, at the end.
        let mut whitespace = false;
        let mut explicit = None;
        loop {
            let state = input.state();
            match input.next_including_whitespace() {
                Err(_) => break,
                Ok(Token::WhiteSpace(_)) => whitespace = true,
                Ok(Token::Delim('>')) if explicit.is_none() => explicit = Some(Combinator::Child),
                Ok(Token::Delim('+')) if explicit.is_none() => {
                    explicit = Some(Combinator::NextSibling)
                }
                Ok(Token::Delim('~')) if explicit.is_none() => {
                    explicit = Some(Combinator::SubsequentSibling)
                }
                Ok(_) => {
                    input.reset(&state);
                    break;
                }
            }
        }

        if input.is_exhausted() {
            // A selector cannot end with `>`, `+` or `~`.
            return match explicit {
                Some(_) => Err(input.new_error_for_next_token()),
                None => Ok(Selector {
                    steps,
                    pseudo_element: None,
                    slotted: None,
                }),
            };
        }
        combinator = match (explicit, whitespace) {
            (Some(explicit), _) => explicit,
            (None, true) => Combinator::Descendant,
            // Something that is not part of a selector, straight after it.
            (None, false) => return Err(input.new_error_for_next_token()),
        };
    }
}

/// What [`parse_compound`] finds: the compound, the name of a
/// pseudo-element after it, and the argument of `::slotted()`.
type Parsed = (Compound, Option<String>, Option<Compound>);

/// Parses a compound selector such as `a.external:hover`, and a
/// pseudo-element after it if there is one.
fn parse_compound(input: &mut Parser, nesting: &mut Nesting) -> Result<Parsed, Error> {
    let mut compound = Compound::default();
    let mut pseudo_element = None;
    let mut slotted = None;
    let mut empty = true;

    // An optional type selector (`div` or `*`) comes first.
    input.skip_whitespace();
    let state = input.state();
    match input.next_including_whitespace() {
        Ok(Token::Ident(name)) => {
            compound.tag = Some(name.to_ascii_lowercase());
            empty = false;
        }
        Ok(Token::Delim('*')) => empty = false,
        _ => input.reset(&state),
    }

    // Then any number of ids, classes, attributes and pseudo-classes, with
    // no whitespace between them.
    loop {
        let state = input.state();
        let token = match input.next_including_whitespace() {
            Ok(token) => token.clone(),
            Err(_) => break,
        };
        match token {
            Token::IDHash(id) => compound.ids.push(id.to_string()),
            Token::Delim('&') => compound.pseudo_classes.push(nesting.ampersand()),
            Token::Delim('.') => {
                let class = match input.next_including_whitespace()? {
                    Token::Ident(class) => class.to_string(),
                    _ => return Err(input.new_error_for_next_token()),
                };
                compound.classes.push(class);
            }
            Token::SquareBracketBlock => {
                let attribute = input.parse_nested_block(parse_attribute)?;
                compound.attributes.push(attribute);
            }
            Token::Colon => match input.next_including_whitespace()?.clone() {
                Token::Colon => {
                    let state = input.state();
                    if let Token::Function(name) = input.next_including_whitespace()?
                        && name.eq_ignore_ascii_case("slotted")
                    {
                        slotted = Some(input.parse_nested_block(|input| {
                            let (compound, pseudo_element, _) = parse_compound(input, nesting)?;
                            input.skip_whitespace();
                            input.expect_exhausted()?;
                            match pseudo_element {
                                Some(_) => Err(input.new_error_for_next_token()),
                                None => Ok(compound),
                            }
                        })?);
                        pseudo_element = Some("slotted".to_string());
                        break;
                    }
                    input.reset(&state);
                    pseudo_element = Some(parse_pseudo_element_name(input)?);
                    break;
                }
                Token::Ident(name) => {
                    let name = name.to_ascii_lowercase();
                    // Old pseudo-elements may be written with one colon.
                    if matches!(
                        name.as_str(),
                        "before" | "after" | "first-line" | "first-letter"
                    ) {
                        pseudo_element = Some(name);
                        break;
                    }
                    compound.pseudo_classes.push(pseudo_class(input, &name)?);
                }
                Token::Function(name) => {
                    let name = name.to_ascii_lowercase();
                    let pseudo_class = input.parse_nested_block(|input| {
                        functional_pseudo_class(input, &name, nesting)
                    })?;
                    compound.pseudo_classes.push(pseudo_class);
                }
                _ => return Err(input.new_error_for_next_token()),
            },
            _ => {
                input.reset(&state);
                break;
            }
        }
        empty = false;
    }

    if empty && pseudo_element.is_none() {
        return Err(input.new_error_for_next_token());
    }
    Ok((compound, pseudo_element, slotted))
}

/// Parses the inside of `[...]`, such as `href^="https:" i`.
fn parse_attribute(input: &mut Parser) -> Result<AttributeSelector, Error> {
    let name = input.expect_ident()?.to_ascii_lowercase();

    let operator: fn(String) -> AttributeOperator = match input.next() {
        Err(_) => {
            return Ok(AttributeSelector {
                name,
                operator: AttributeOperator::Exists,
                case_insensitive: false,
            });
        }
        Ok(Token::Delim('=')) => AttributeOperator::Equals,
        Ok(Token::IncludeMatch) => AttributeOperator::Includes,
        Ok(Token::DashMatch) => AttributeOperator::DashMatch,
        Ok(Token::PrefixMatch) => AttributeOperator::Prefix,
        Ok(Token::SuffixMatch) => AttributeOperator::Suffix,
        Ok(Token::SubstringMatch) => AttributeOperator::Substring,
        Ok(_) => return Err(input.new_error_for_next_token()),
    };
    let value = input.expect_ident_or_string()?.to_string();

    // An optional `i` (ignore case) or `s` (match case) flag.
    let case_insensitive = match input.try_parse(|input| input.expect_ident_cloned()) {
        Ok(flag) if flag.eq_ignore_ascii_case("i") => true,
        Ok(flag) if flag.eq_ignore_ascii_case("s") => false,
        Ok(_) => return Err(input.new_error_for_next_token()),
        Err(_) => false,
    };
    input.expect_exhausted()?;

    Ok(AttributeSelector {
        name,
        operator: operator(value),
        case_insensitive,
    })
}

/// Parses the name after `::`, such as `before`.
fn parse_pseudo_element_name(input: &mut Parser) -> Result<String, Error> {
    let name = match input.next_including_whitespace()? {
        Token::Ident(name) => name.to_ascii_lowercase(),
        _ => return Err(input.new_error_for_next_token()),
    };
    match name.as_str() {
        "before"
        | "after"
        | "first-line"
        | "first-letter"
        | "marker"
        | "placeholder"
        | "selection"
        | "backdrop"
        | "file-selector-button" => Ok(name),
        // Others (including vendor ones like `::-webkit-scrollbar`) are
        // invalid, so the rule is skipped, as in other browsers.
        _ => Err(input.new_error_for_next_token()),
    }
}

/// The pseudo-class called `name` (written without brackets), if we know it.
fn pseudo_class(input: &mut Parser, name: &str) -> Result<PseudoClass, Error> {
    Ok(match name {
        "root" => PseudoClass::Root,
        "empty" => PseudoClass::Empty,
        "first-child" => PseudoClass::FirstChild,
        "last-child" => PseudoClass::LastChild,
        "only-child" => PseudoClass::OnlyChild,
        "first-of-type" => PseudoClass::FirstOfType,
        "last-of-type" => PseudoClass::LastOfType,
        "only-of-type" => PseudoClass::OnlyOfType,
        "link" | "any-link" => PseudoClass::Link,
        "visited" => PseudoClass::Visited,
        "hover" | "active" | "focus" | "focus-visible" | "focus-within" | "target" => {
            PseudoClass::UserAction(name.to_string())
        }
        "checked" => PseudoClass::Checked,
        "disabled" => PseudoClass::Disabled,
        "enabled" => PseudoClass::Enabled,
        "defined" => PseudoClass::Defined,
        "host" => PseudoClass::Host(None),
        _ => return Err(input.new_error_for_next_token()),
    })
}

/// Parses the inside of a pseudo-class with arguments, like `:not(.a, .b)`
/// or `:nth-child(2n+1)`.
fn functional_pseudo_class(
    input: &mut Parser,
    name: &str,
    nesting: &mut Nesting,
) -> Result<PseudoClass, Error> {
    let pseudo_class = match name {
        "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
            // `cssparser` parses the `an+b` syntax for us, including `odd`
            // and `even`.
            let (a, b) = cssparser::parse_nth(input)?;
            match name {
                "nth-child" => PseudoClass::NthChild(a, b),
                "nth-last-child" => PseudoClass::NthLastChild(a, b),
                "nth-of-type" => PseudoClass::NthOfType(a, b),
                _ => PseudoClass::NthLastOfType(a, b),
            }
        }
        "not" => {
            PseudoClass::Not(input.parse_comma_separated(|input| parse_selector(input, nesting))?)
        }
        // `:is()` and `:where()` are "forgiving": invalid selectors inside
        // them are dropped instead of invalidating the whole rule.
        "is" | "matches" | "-webkit-any" => PseudoClass::Is(
            input.parse_comma_separated_ignoring_errors(|input| parse_selector(input, nesting)),
        ),
        "where" => PseudoClass::Where(
            input.parse_comma_separated_ignoring_errors(|input| parse_selector(input, nesting)),
        ),
        // One compound selector, in fact; a complex one never matches.
        "host" => PseudoClass::Host(Some(vec![parse_selector(input, nesting)?])),
        _ => return Err(input.new_error_for_next_token()),
    };
    input.expect_exhausted()?;
    Ok(pseudo_class)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Parses `css` as a selector list, or returns `None` if it is invalid.
    fn parse(css: &str) -> Option<Vec<Selector>> {
        let mut parser = Parser::new(css);
        parser.parse_entirely(parse_selector_list).ok()
    }

    /// Parses `css` as a single selector, failing the test if it is invalid.
    fn one(css: &str) -> Selector {
        let mut list = parse(css).unwrap_or_else(|| panic!("{css:?} should be valid"));
        assert_eq!(list.len(), 1);
        list.remove(0)
    }

    fn tag(name: &str) -> Compound {
        Compound {
            tag: Some(name.to_string()),
            ..Compound::default()
        }
    }

    #[test]
    fn type_selectors_are_lower_cased() {
        assert_eq!(one("DIV").steps[0].compound, tag("div"));
    }

    #[test]
    fn universal_selector() {
        assert_eq!(one("*").steps[0].compound, Compound::default());
    }

    #[test]
    fn compound_selector() {
        let compound = &one("a#top.x.y[href]").steps[0].compound;
        assert_eq!(compound.tag.as_deref(), Some("a"));
        assert_eq!(compound.ids, ["top"]);
        assert_eq!(compound.classes, ["x", "y"]);
        assert_eq!(compound.attributes[0].name, "href");
        assert_eq!(compound.attributes[0].operator, AttributeOperator::Exists);
    }

    #[test]
    fn classes_and_ids_keep_their_case() {
        let compound = &one(".Note#Main").steps[0].compound;
        assert_eq!(compound.classes, ["Note"]);
        assert_eq!(compound.ids, ["Main"]);
    }

    #[test]
    fn combinators() {
        let selector = one("nav >ul li+ li ~p");
        let combinators: Vec<Combinator> = selector.steps.iter().map(|s| s.combinator).collect();
        assert_eq!(
            combinators,
            [
                Combinator::Descendant,
                Combinator::Child,
                Combinator::Descendant,
                Combinator::NextSibling,
                Combinator::SubsequentSibling,
            ]
        );
        let tags: Vec<_> = selector
            .steps
            .iter()
            .map(|s| s.compound.tag.as_deref())
            .collect();
        assert_eq!(
            tags,
            [Some("nav"), Some("ul"), Some("li"), Some("li"), Some("p")]
        );
    }

    #[test]
    fn selector_lists() {
        let list = parse("h1, h2 , .title").expect("valid");
        assert_eq!(list.len(), 3);
    }

    #[test]
    fn attribute_operators() {
        let operator = |css: &str| one(css).steps[0].compound.attributes[0].operator.clone();
        assert_eq!(operator("[a=b]"), AttributeOperator::Equals("b".into()));
        assert_eq!(
            operator("[a='b c']"),
            AttributeOperator::Equals("b c".into())
        );
        assert_eq!(operator("[a~=b]"), AttributeOperator::Includes("b".into()));
        assert_eq!(
            operator("[a|=en]"),
            AttributeOperator::DashMatch("en".into())
        );
        assert_eq!(operator("[a^=b]"), AttributeOperator::Prefix("b".into()));
        assert_eq!(operator("[a$=b]"), AttributeOperator::Suffix("b".into()));
        assert_eq!(operator("[a*=b]"), AttributeOperator::Substring("b".into()));
    }

    #[test]
    fn attribute_case_flag() {
        let attribute = &one("[type=Text i]").steps[0].compound.attributes[0];
        assert!(attribute.case_insensitive);
        assert!(!one("[type=a s]").steps[0].compound.attributes[0].case_insensitive);
    }

    #[test]
    fn pseudo_classes() {
        let pseudo = |css: &str| one(css).steps[0].compound.pseudo_classes[0].clone();
        assert_eq!(pseudo("li:first-child"), PseudoClass::FirstChild);
        assert_eq!(pseudo("a:HOVER"), PseudoClass::UserAction("hover".into()));
        assert_eq!(pseudo(":nth-child(2n+1)"), PseudoClass::NthChild(2, 1));
        assert_eq!(pseudo(":nth-of-type(odd)"), PseudoClass::NthOfType(2, 1));
        assert_eq!(
            pseudo(":nth-last-child(3)"),
            PseudoClass::NthLastChild(0, 3)
        );
        assert!(matches!(pseudo(":not(.a, p)"), PseudoClass::Not(list) if list.len() == 2));
    }

    #[test]
    fn is_and_where_forgive_invalid_selectors() {
        let pseudo = one(":is(.a, :unknown, .b)").steps[0]
            .compound
            .pseudo_classes[0]
            .clone();
        assert!(matches!(pseudo, PseudoClass::Is(list) if list.len() == 2));
        let pseudo = one(":where(p, ##)").steps[0].compound.pseudo_classes[0].clone();
        assert!(matches!(pseudo, PseudoClass::Where(list) if list.len() == 1));
    }

    #[test]
    fn pseudo_elements() {
        assert_eq!(one("p::before").pseudo_element.as_deref(), Some("before"));
        assert_eq!(one("p:after").pseudo_element.as_deref(), Some("after"));
        assert_eq!(
            one("::selection").pseudo_element.as_deref(),
            Some("selection")
        );
    }

    #[test]
    fn host_and_slotted() {
        let host = one(":host(.dark) p");
        assert!(matches!(
            host.steps[0].compound.pseudo_classes[0],
            PseudoClass::Host(Some(_))
        ));
        assert_eq!(
            one(":host").steps[0].compound.pseudo_classes,
            [PseudoClass::Host(None)]
        );
        let slotted = one("slot[name=x]::slotted( span.a )");
        assert_eq!(slotted.pseudo_element.as_deref(), Some("slotted"));
        let compound = slotted.slotted.expect("compound");
        assert_eq!(compound.tag.as_deref(), Some("span"));
        assert_eq!(compound.classes, ["a"]);
        assert!(parse("::slotted(a b)").is_none());
        assert!(parse("::slotted()").is_none());
    }

    #[test]
    fn invalid_selectors() {
        for css in [
            "",
            "div >",
            "> p",
            "a:unknown-thing",
            "p::-webkit-scrollbar",
            "p::before span",
            "[",
            "[a=]",
            "[a=b x]",
            ". x",
            "a:has(b)",
            "ns|p",
        ] {
            assert_eq!(parse(css), None, "{css:?} should be invalid");
        }
    }

    #[test]
    fn one_invalid_selector_invalidates_the_list() {
        assert_eq!(parse("h1, a:bogus, h2"), None);
    }
}
