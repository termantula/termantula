//! Custom properties (`--accent: #36c`) and `var()`.
//!
//! A custom property's value is kept as the text it was written as, and is
//! inherited. A declaration of a normal property that uses `var()` cannot
//! be parsed until we know the values of the variables for each element, so
//! it is kept as text too. During the cascade, the variables are substituted
//! and then the value is parsed. If that fails, the declaration is "invalid
//! at computed-value time", and the property behaves as if set to `unset`.
//!
//! See <https://www.w3.org/TR/css-variables-1/>

use std::collections::{HashMap, HashSet};

use cssparser::{Parser, Token};

use crate::media::Viewport;
use crate::selector::Error;
use crate::values::{self, Value};

/// The longest value substitution may produce. Each `var()` can refer to
/// others, so a few lines of CSS could otherwise grow into gigabytes.
const MAX_LENGTH: usize = 64 * 1024;

/// The custom properties of an element, by name (with the leading `--`),
/// with `var()` already substituted in their values.
pub(crate) type CustomProperties = HashMap<String, String>;

/// Parses the value of the declaration called `name`, as written.
///
/// A custom property keeps its value as text. A supported property whose
/// value uses `var()`, or a viewport unit such as `vw`, becomes
/// [`Value::Unparsed`], parsed in the cascade, which knows the variables
/// and the viewport. Others are parsed now.
pub(crate) fn parse_declaration_value(name: &str, input: &mut Parser) -> Result<Value, Error> {
    // Custom property names are case-sensitive: `--a` and `--A` differ.
    if name.starts_with("--") {
        let start = input.position();
        // `next` skips over the contents of brackets and functions.
        while input.next_including_whitespace_and_comments().is_ok() {}
        return Ok(Value::Custom {
            name: name.to_string(),
            css: input.slice_from(start).trim().to_string(),
        });
    }

    let name = name.to_ascii_lowercase();
    let Some(property) = values::property_for_name(&name) else {
        return Err(input.new_error_for_next_token());
    };
    let start = input.state();
    if needs_cascade(input) {
        let css = input.slice_from(start.position()).trim().to_string();
        return Ok(Value::Unparsed {
            name,
            property,
            css,
        });
    }
    // No `var()`: go back to the start and parse the value now.
    input.reset(&start);
    values::parse_value(&name, input)
}

/// Whether the rest of `input` calls `var()` or has a length in a viewport
/// unit anywhere, even inside another function such as `calc(...)`.
/// Consumes all of it.
fn needs_cascade(input: &mut Parser) -> bool {
    let mut found = false;
    while let Ok(token) = input.next() {
        // A copy, so that `input` is free to be used again.
        let token = token.clone();
        let is_block = match &token {
            Token::Function(name) => {
                found |= name.eq_ignore_ascii_case("var");
                true
            }
            Token::Dimension { unit, .. } => {
                found |= viewport_unit(unit, &Viewport::default()).is_some();
                false
            }
            Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => true,
            _ => false,
        };
        if is_block {
            found |= input
                .parse_nested_block(|input| Ok::<_, Error>(needs_cascade(input)))
                .unwrap_or(false);
        }
    }
    found
}

/// The size in pixels that 100 of `unit` make, if it is a viewport unit,
/// at `viewport`: `100vw` is its width, `100vh` its height. The small, large and
/// dynamic ones (`svh`, `lvh`, `dvh`) are the same in a terminal, and `vi`
/// and `vb` are `vw` and `vh` for text written across.
/// See <https://www.w3.org/TR/css-values-4/#viewport-relative-lengths>
fn viewport_unit(unit: &str, viewport: &Viewport) -> Option<f32> {
    let unit = unit.to_ascii_lowercase();
    let unit = unit
        .strip_prefix(['s', 'l', 'd'])
        .filter(|rest| rest.starts_with('v'))
        .unwrap_or(&unit);
    let (width, height) = (viewport.width, viewport.height);
    match unit {
        "vw" | "vi" => Some(width),
        "vh" | "vb" => Some(height),
        "vmin" => Some(width.min(height)),
        "vmax" => Some(width.max(height)),
        _ => None,
    }
}

/// `css` with each length in a viewport unit (`80vw`) made pixels at
/// `viewport` (`512px`). `None` if `css` is malformed.
fn viewport_units_to_pixels(css: &str, viewport: &Viewport) -> Option<String> {
    let mut parser = Parser::new(css);
    pixels_in(&mut parser, viewport).ok()
}

/// Copies the rest of `input`, with its viewport units made pixels.
fn pixels_in(input: &mut Parser, viewport: &Viewport) -> Result<String, Error> {
    let mut out = String::new();
    loop {
        let start = input.position();
        let token = match input.next_including_whitespace_and_comments() {
            Ok(token) => token.clone(),
            Err(_) => break,
        };
        let closer = match &token {
            Token::Function(_) | Token::ParenthesisBlock => Some(')'),
            Token::SquareBracketBlock => Some(']'),
            Token::CurlyBracketBlock => Some('}'),
            _ => None,
        };
        match &token {
            Token::Dimension { value, unit, .. }
                if let Some(size) = viewport_unit(unit, viewport) =>
            {
                // Multiplied before dividing: `10vh` of 384 is 38.4 exactly.
                out.push_str(&format!("{}px", value * size / 100.0));
            }
            _ => {
                out.push_str(input.slice_from(start));
                if let Some(closer) = closer {
                    out.push_str(&input.parse_nested_block(|input| pixels_in(input, viewport))?);
                    out.push(closer);
                }
            }
        }
    }
    Ok(out)
}

/// Replaces each `var(--name)` or `var(--name, fallback)` in `css` with the
/// value `lookup` gives for the name, or else with the fallback. Returns
/// `None` if a variable has neither, or `css` is malformed.
pub(crate) fn substitute(
    css: &str,
    lookup: &mut dyn FnMut(&str) -> Option<String>,
) -> Option<String> {
    let mut parser = Parser::new(css);
    let text = substitute_tokens(&mut parser, lookup).ok()?;
    Some(text.trim().to_string())
}

/// Copies the rest of `input`, substituting each `var()` in it.
fn substitute_tokens(
    input: &mut Parser,
    lookup: &mut dyn FnMut(&str) -> Option<String>,
) -> Result<String, Error> {
    let mut out = String::new();
    loop {
        let start = input.position();
        let token = match input.next_including_whitespace_and_comments() {
            Ok(token) => token.clone(),
            Err(_) => break,
        };
        let closer = match &token {
            Token::Function(_) | Token::ParenthesisBlock => Some(')'),
            Token::SquareBracketBlock => Some(']'),
            Token::CurlyBracketBlock => Some('}'),
            _ => None,
        };
        match token {
            Token::Function(name) if name.eq_ignore_ascii_case("var") => {
                let value = input.parse_nested_block(|input| substitute_var(input, lookup))?;
                // The value stays separate from the text around it, as its
                // own tokens: `var(--size)px` does not become `10px`.
                out.push(' ');
                out.push_str(&value);
                out.push(' ');
            }
            _ => {
                // The token as written; for a function or bracket, just
                // its opening, such as `rgb(`.
                out.push_str(input.slice_from(start));
                if let Some(closer) = closer {
                    let inside =
                        input.parse_nested_block(|input| substitute_tokens(input, lookup))?;
                    out.push_str(&inside);
                    out.push(closer);
                }
            }
        }
        if out.len() > MAX_LENGTH {
            return Err(input.new_error_for_next_token());
        }
    }
    Ok(out)
}

/// Works out the inside of `var(...)`: `--name`, perhaps followed by a comma
/// and a fallback.
fn substitute_var(
    input: &mut Parser,
    lookup: &mut dyn FnMut(&str) -> Option<String>,
) -> Result<String, Error> {
    let name = input.expect_ident_cloned()?;
    if !name.starts_with("--") {
        return Err(input.new_error_for_next_token());
    }
    let has_fallback = input.try_parse(|input| input.expect_comma()).is_ok();
    if !has_fallback {
        input.expect_exhausted()?;
    }
    if let Some(value) = lookup(&name) {
        // The fallback is not needed; skip it.
        while input.next().is_ok() {}
        return Ok(value);
    }
    if has_fallback {
        substitute_tokens(input, lookup)
    } else {
        Err(input.new_error_for_next_token())
    }
}

/// Works out an element's custom properties, given those it inherits and
/// the custom property declarations that apply to it, as `(name, value)`
/// pairs from lowest to highest precedence.
pub(crate) fn resolve(declared: &[(&str, &str)], inherited: &CustomProperties) -> CustomProperties {
    // The later declaration of a name wins.
    let declared: HashMap<&str, &str> = declared.iter().copied().collect();
    let mut resolver = Resolver {
        declared: &declared,
        inherited,
        done: HashMap::new(),
        visiting: Vec::new(),
        cyclic: HashSet::new(),
    };
    let mut result = inherited.clone();
    for name in declared.keys() {
        match resolver.get(name) {
            Some(value) => result.insert(name.to_string(), value),
            None => result.remove(*name),
        };
    }
    result
}

/// Every element's custom properties, kept like an arena: a list of sets,
/// and for each element the index of its set. Most elements declare none
/// and share their parent's set; many declare the same ones (a site's
/// `* { --shadow: ... }`), and those with the same parent set share a set
/// too, worked out once.
pub(crate) struct CustomSets {
    sets: Vec<CustomProperties>,
    /// The set made from a parent's set (by index) and declarations, by
    /// both. [`resolve`] depends on nothing else, so the set is the same.
    made: HashMap<(usize, Vec<(String, String)>), usize>,
}

impl CustomSets {
    /// The index of the empty set: the root element's parent's.
    pub(crate) const EMPTY: usize = 0;

    /// Just the empty set.
    pub(crate) fn new() -> Self {
        CustomSets {
            sets: vec![CustomProperties::new()],
            made: HashMap::new(),
        }
    }

    /// The set at `index` (the empty set for an index not given out).
    pub(crate) fn get(&self, index: usize) -> &CustomProperties {
        self.sets.get(index).unwrap_or(&self.sets[Self::EMPTY])
    }

    /// The index of the set of an element that inherits set `parent` and
    /// declares `declared` (see [`resolve`]).
    pub(crate) fn with_declared(&mut self, parent: usize, declared: &[(&str, &str)]) -> usize {
        if declared.is_empty() {
            return parent;
        }
        let key: Vec<(String, String)> = declared
            .iter()
            .map(|(name, css)| (name.to_string(), css.to_string()))
            .collect();
        let key = (parent, key);
        if let Some(&index) = self.made.get(&key) {
            return index;
        }
        let set = resolve(declared, self.get(parent));
        self.sets.push(set);
        let index = self.sets.len() - 1;
        self.made.insert(key, index);
        index
    }
}

/// Substitutes `var()` in custom properties, which may refer to each other.
///
/// The `'a` says that the resolver borrows the declarations and inherited
/// values, which must outlive it.
struct Resolver<'a> {
    /// The custom properties declared on this element, as written.
    declared: &'a HashMap<&'a str, &'a str>,
    /// The parent's custom properties.
    inherited: &'a CustomProperties,
    /// The values worked out so far (`None`: invalid).
    done: HashMap<String, Option<String>>,
    /// The names being worked out, each waiting on the next.
    visiting: Vec<String>,
    /// Names that refer to themselves, directly or through others.
    cyclic: HashSet<String>,
}

impl Resolver<'_> {
    /// The value of the custom property `name` on this element, or `None`
    /// if it has none or its value is invalid.
    fn get(&mut self, name: &str) -> Option<String> {
        let Some(raw) = self.declared.get(name).copied() else {
            return self.inherited.get(name).cloned();
        };
        if let Some(done) = self.done.get(name) {
            return done.clone();
        }
        if let Some(position) = self.visiting.iter().position(|visiting| visiting == name) {
            // A cycle, such as `--a: var(--b); --b: var(--a)`: every
            // property in it is invalid, even with a fallback.
            // See https://www.w3.org/TR/css-variables-1/#cycles
            self.cyclic
                .extend(self.visiting[position..].iter().cloned());
            return None;
        }

        self.visiting.push(name.to_string());
        let value = match raw.to_ascii_lowercase().as_str() {
            "initial" => None,
            // Custom properties inherit, so these all mean the parent's value.
            "inherit" | "unset" | "revert" | "revert-layer" => self.inherited.get(name).cloned(),
            _ => substitute(raw, &mut |other| self.get(other)),
        };
        self.visiting.pop();

        let value = if self.cyclic.contains(name) {
            None
        } else {
            value
        };
        self.done.insert(name.to_string(), value.clone());
        value
    }
}

/// Substitutes the variables in a [`Value::Unparsed`] declaration's `css`,
/// makes its viewport units pixels at `viewport`, and parses the result as
/// the property `name`. `None` means it is invalid.
pub(crate) fn parse_unparsed(
    name: &str,
    css: &str,
    custom: &CustomProperties,
    viewport: &Viewport,
) -> Option<Value> {
    let text = substitute(css, &mut |variable| custom.get(variable).cloned())?;
    let text = viewport_units_to_pixels(&text, viewport)?;
    let mut parser = Parser::new(&text);
    parser
        .parse_entirely(|input| values::parse_value(name, input))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variables(pairs: &[(&str, &str)]) -> CustomProperties {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    fn substituted(css: &str, pairs: &[(&str, &str)]) -> Option<String> {
        let custom = variables(pairs);
        substitute(css, &mut |name| custom.get(name).cloned())
    }

    #[test]
    fn substitutes_variables_and_fallbacks() {
        let vars = [("--a", "red"), ("--n", "10")];
        assert_eq!(substituted("var(--a)", &vars).as_deref(), Some("red"));
        assert_eq!(
            substituted("rgb(var(--n), 0, var(--n))", &vars).as_deref(),
            Some("rgb( 10 , 0,  10 )")
        );
        assert_eq!(
            substituted("var(--missing, blue)", &vars).as_deref(),
            Some("blue")
        );
        assert_eq!(
            substituted("var(--missing, var(--a))", &vars).as_deref(),
            Some("red")
        );
        assert_eq!(substituted("var(--missing)", &vars), None);
        assert_eq!(substituted("var(a)", &vars), None, "names start with --");
        assert_eq!(
            substituted("var(--a) var(--a", &vars).as_deref(),
            Some("red   red")
        );
    }

    #[test]
    fn custom_properties_refer_to_each_other() {
        let inherited = variables(&[("--base", "navy")]);
        let resolved = resolve(
            &[
                ("--a", "var(--b)"),
                ("--b", "var(--base)"),
                ("--c", "var(--nope)"),
            ],
            &inherited,
        );
        assert_eq!(resolved["--a"], "navy");
        assert_eq!(resolved["--b"], "navy");
        assert!(!resolved.contains_key("--c"), "invalid, so not set");
    }

    #[test]
    fn cycles_make_every_property_in_them_invalid() {
        let resolved = resolve(
            &[
                ("--a", "var(--b)"),
                ("--b", "var(--a, red)"),
                ("--self", "var(--self, blue)"),
                ("--ok", "var(--missing, green)"),
            ],
            &CustomProperties::new(),
        );
        assert_eq!(resolved.keys().collect::<Vec<_>>(), ["--ok"]);
    }

    #[test]
    fn expanding_values_are_capped() {
        // Each level doubles the length: 2^30 copies, if we let it.
        let mut declared = vec![("--l0".to_string(), "xxxxxxxx".to_string())];
        for level in 1..=30 {
            let previous = format!("var(--l{})", level - 1);
            declared.push((format!("--l{level}"), format!("{previous} {previous}")));
        }
        let pairs: Vec<(&str, &str)> = declared
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let resolved = resolve(&pairs, &CustomProperties::new());
        assert!(resolved.contains_key("--l5"));
        assert!(!resolved.contains_key("--l30"));
    }

    #[test]
    fn the_same_declarations_on_the_same_parent_share_a_set() {
        let mut sets = CustomSets::new();
        let root = sets.with_declared(CustomSets::EMPTY, &[("--gap", "8px")]);
        let reset = [("--ring", "var(--gap)"), ("--shadow", "none")];
        let first = sets.with_declared(root, &reset);
        let second = sets.with_declared(root, &reset);
        assert_eq!(first, second);
        assert_eq!(
            sets.get(first).get("--ring").map(String::as_str),
            Some("8px")
        );
        // Declaring nothing keeps the parent's set.
        assert_eq!(sets.with_declared(first, &[]), first);

        // Under another parent, the same declarations give other values.
        let other = sets.with_declared(CustomSets::EMPTY, &[("--gap", "2em")]);
        let third = sets.with_declared(other, &reset);
        assert_ne!(third, first);
        assert_eq!(
            sets.get(third).get("--ring").map(String::as_str),
            Some("2em")
        );
    }
}
