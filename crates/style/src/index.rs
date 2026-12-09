//! An index of selectors, so that each element is tested only against the
//! selectors that could match it.
//!
//! A selector can only match an element that has everything its rightmost
//! compound asks for: in `nav a.external`, the element itself must have the
//! class `external`. So each selector is filed under one thing its rightmost
//! compound requires: an id if it has one, else a class, else a tag name.
//! An element then looks up its own id, classes and tag, and only the
//! selectors found there (and those filed under none, such as `[href]` or
//! `:root`) are tested. Browsers do the same; on a large page, most rules
//! are never looked at for most elements.
//!
//! Then, before testing a selector, its ancestors are checked quickly: in
//! `.infobox td a`, the element must be inside something with the class
//! `infobox` and inside a `td`. Each element has the ids, classes and tags of
//! all its ancestors as a sorted list of hashes ([`AncestorKeys`]), and a
//! selector asking for one that isn't there can't match. That spares the
//! walk up the tree that matching does, which most candidates would fail.

use std::collections::HashMap;

use dom::Element;

use crate::Rule;
use crate::selector::{Combinator, Compound, Selector};

/// Where a selector is: `(rule, selector)`, indices into the list of rules
/// the index was made from and into that rule's selectors.
pub(crate) type Entry = (u32, u32);

/// The selectors of a list of rules, filed by what they require.
#[derive(Debug, Default)]
pub(crate) struct SelectorIndex<'a> {
    by_id: HashMap<&'a str, Vec<Entry>>,
    by_class: HashMap<&'a str, Vec<Entry>>,
    /// By tag name, in lower case.
    by_tag: HashMap<&'a str, Vec<Entry>>,
    /// Those that require none of those.
    any: Vec<Entry>,
    /// For each rule and each of its selectors, the hashes of the ids,
    /// classes and tags its ancestors must have.
    required: Vec<Vec<Vec<u64>>>,
}

impl<'a> SelectorIndex<'a> {
    /// Files the selectors of `rules` that end in `pseudo_element` (for
    /// `None`, those that don't end in one).
    pub(crate) fn new(rules: &[(&'a Rule, bool)], pseudo_element: Option<&str>) -> Self {
        let mut index = SelectorIndex::default();
        for (rule_index, (rule, _)) in rules.iter().enumerate() {
            let mut required = Vec::new();
            for (selector_index, selector) in rule.selectors.iter().enumerate() {
                if selector.pseudo_element.as_deref() != pseudo_element {
                    required.push(Vec::new());
                    continue;
                }
                required.push(ancestor_requirements(selector));
                let entry = (rule_index as u32, selector_index as u32);
                let Some(last) = selector.steps.last() else {
                    continue;
                };
                let compound = &last.compound;
                if let Some(id) = compound.ids.first() {
                    index.by_id.entry(id.as_str()).or_default().push(entry);
                } else if let Some(class) = compound.classes.first() {
                    index
                        .by_class
                        .entry(class.as_str())
                        .or_default()
                        .push(entry);
                } else if let Some(tag) = &compound.tag {
                    index.by_tag.entry(tag.as_str()).or_default().push(entry);
                } else {
                    index.any.push(entry);
                }
            }
            index.required.push(required);
        }
        index
    }

    /// Whether the selector at `entry` might match an element whose
    /// ancestors are `ancestors`: they have every id, class and tag it asks
    /// its ancestors for. (`false` is certain; `true` needs matching.)
    pub(crate) fn may_match(&self, (rule, selector): Entry, ancestors: &AncestorKeys) -> bool {
        self.required
            .get(rule as usize)
            .and_then(|rule| rule.get(selector as usize))
            .is_none_or(|required| required.iter().all(|key| ancestors.contains(*key)))
    }

    /// Whether no selector is filed.
    pub(crate) fn is_empty(&self) -> bool {
        self.any.is_empty()
            && self.by_id.is_empty()
            && self.by_class.is_empty()
            && self.by_tag.is_empty()
    }

    /// The selectors that might match `element`, in the order of their rules
    /// (and, within a rule, of its selectors).
    pub(crate) fn candidates(&self, element: &Element) -> Vec<Entry> {
        let mut found: Vec<Entry> = self.any.clone();
        if !self.by_id.is_empty()
            && let Some(id) = element.attribute("id")
            && let Some(entries) = self.by_id.get(id)
        {
            found.extend_from_slice(entries);
        }
        if !self.by_class.is_empty()
            && let Some(classes) = element.attribute("class")
        {
            // A class listed twice must not bring its selectors twice.
            let mut seen: Vec<&str> = Vec::new();
            for class in classes.split_ascii_whitespace() {
                if seen.contains(&class) {
                    continue;
                }
                seen.push(class);
                if let Some(entries) = self.by_class.get(class) {
                    found.extend_from_slice(entries);
                }
            }
        }
        let name = element.name();
        let entries = match self.by_tag.get(name) {
            Some(entries) => Some(entries),
            // SVG has some mixed-case names, like `foreignObject`.
            None if name.bytes().any(|byte| byte.is_ascii_uppercase()) => {
                self.by_tag.get(name.to_ascii_lowercase().as_str())
            }
            None => None,
        };
        if let Some(entries) = entries {
            found.extend_from_slice(entries);
        }
        found.sort_unstable();
        found
    }
}

/// The ids, classes and tag names of an element's ancestors, as hashes.
#[derive(Debug, Default)]
pub(crate) struct AncestorKeys {
    /// Sorted, for a binary search.
    keys: Vec<u64>,
}

impl AncestorKeys {
    /// Those of the children of `element`, whose own ancestors' are
    /// `self`: these and its own.
    pub(crate) fn with(&self, element: &Element) -> AncestorKeys {
        let mut keys = self.keys.clone();
        keys.push(key(Kind::Tag, &element.name().to_ascii_lowercase()));
        if let Some(id) = element.attribute("id") {
            keys.push(key(Kind::Id, id));
        }
        if let Some(classes) = element.attribute("class") {
            keys.extend(
                classes
                    .split_ascii_whitespace()
                    .map(|class| key(Kind::Class, class)),
            );
        }
        keys.sort_unstable();
        keys.dedup();
        AncestorKeys { keys }
    }

    /// Whether `key` is among them.
    fn contains(&self, key: u64) -> bool {
        self.keys.binary_search(&key).is_ok()
    }
}

/// What a key names.
#[derive(Clone, Copy)]
enum Kind {
    Tag,
    Id,
    Class,
}

/// The hash of a tag name, id or class (FNV-1a, which is quick for short
/// names; a clash only costs a needless match).
fn key(kind: Kind, name: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in std::iter::once(kind as u8).chain(name.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// The keys that `selector` asks its subject's ancestors for: those of
/// every compound to the left of a descendant (` `) or child (`>`)
/// combinator. Such a compound is always an ancestor: of the subject, of
/// one of its ancestors, or of a sibling of one of those, which has the
/// same parent. A compound to the left of a sibling combinator (`+`, `~`)
/// is a sibling, so it adds nothing.
fn ancestor_requirements(selector: &Selector) -> Vec<u64> {
    let mut required = Vec::new();
    for pair in selector.steps.windows(2) {
        if let [ancestor, step] = pair
            && matches!(step.combinator, Combinator::Descendant | Combinator::Child)
        {
            add_keys(&ancestor.compound, &mut required);
        }
    }
    required.sort_unstable();
    required.dedup();
    required
}

/// Adds the keys of what `compound` requires to `keys`.
fn add_keys(compound: &Compound, keys: &mut Vec<u64>) {
    if let Some(tag) = &compound.tag {
        keys.push(key(Kind::Tag, tag));
    }
    keys.extend(compound.ids.iter().map(|id| key(Kind::Id, id)));
    keys.extend(compound.classes.iter().map(|class| key(Kind::Class, class)));
}
