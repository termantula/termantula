//! Matching selectors against elements, and their specificity.
//!
//! See <https://www.w3.org/TR/selectors-4/#matching> and
//! <https://www.w3.org/TR/selectors-4/#specificity-rules>

use dom::{Document, Element, NodeData, NodeId};

use crate::selector::{
    AttributeOperator, AttributeSelector, Combinator, Compound, PseudoClass, Selector, Step,
};

/// How specific a selector is: when two rules set the same property, the
/// more specific one wins.
///
/// Compared field by field, in order: any number of classes loses to one
/// id, and any number of type selectors loses to one class.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Specificity {
    /// The number of id selectors (`#main`).
    pub ids: u32,
    /// The number of class selectors, attribute selectors and
    /// pseudo-classes (`.note`, `[href]`, `:first-child`).
    pub classes: u32,
    /// The number of type selectors and pseudo-elements (`p`, `::before`).
    pub types: u32,
}

impl std::ops::Add for Specificity {
    type Output = Specificity;

    fn add(self, other: Specificity) -> Specificity {
        Specificity {
            // Saturating: stops at the maximum instead of overflowing.
            ids: self.ids.saturating_add(other.ids),
            classes: self.classes.saturating_add(other.classes),
            types: self.types.saturating_add(other.types),
        }
    }
}

impl Selector {
    /// Whether this selector matches `element`, which must be an element in
    /// `document`.
    ///
    /// A selector with a pseudo-element (`p::before`) never matches: it
    /// styles generated content, not the element itself.
    pub fn matches(&self, document: &Document, element: NodeId) -> bool {
        self.matches_in(document, element, None, false)
    }

    /// Whether this selector matches pseudo-element `name` (such as
    /// `after`) of `element`, which must be an element in `document`.
    pub fn matches_pseudo_element(&self, document: &Document, element: NodeId, name: &str) -> bool {
        self.matches_in(document, element, Some(name), false)
    }

    /// Whether this selector, from a stylesheet in a shadow tree, matches
    /// that tree's host `host` (or its pseudo-element `pseudo_element`).
    /// Seen from inside, the host is "featureless": only `:host` matches
    /// it.
    /// See <https://drafts.csswg.org/css-scoping-1/#host-element-in-tree>
    pub(crate) fn matches_host(
        &self,
        document: &Document,
        host: NodeId,
        pseudo_element: Option<&str>,
    ) -> bool {
        self.matches_in(document, host, pseudo_element, true)
    }

    /// Whether this `::slotted()` selector, from a stylesheet in a shadow
    /// tree, matches `element`: a slot in that tree that matches the
    /// selector shows `element`, which matches the compound in brackets.
    pub(crate) fn matches_slotted(&self, document: &Document, element: NodeId) -> bool {
        let Some(compound) = &self.slotted else {
            return false;
        };
        let Some(slot) = document.assigned_slot(element) else {
            return false;
        };
        compound_matches(compound, document, element, false)
            && match self.steps.len() {
                0 => false,
                len => matches_up_to(&self.steps, len - 1, document, slot, false),
            }
    }

    /// Whether this selector matches `element`, or its pseudo-element
    /// `pseudo_element`; with `featureless`, as a shadow host seen from
    /// inside its shadow tree.
    fn matches_in(
        &self,
        document: &Document,
        element: NodeId,
        pseudo_element: Option<&str>,
        featureless: bool,
    ) -> bool {
        if self.pseudo_element.as_deref() != pseudo_element {
            return false;
        }
        match self.steps.len() {
            0 => false,
            len => matches_up_to(&self.steps, len - 1, document, element, featureless),
        }
    }

    /// This selector's specificity.
    pub fn specificity(&self) -> Specificity {
        let mut specificity = Specificity::default();
        for step in &self.steps {
            specificity = specificity + compound_specificity(&step.compound);
        }
        if self.pseudo_element.is_some() {
            specificity.types += 1;
        }
        if let Some(compound) = &self.slotted {
            specificity = specificity + compound_specificity(compound);
        }
        specificity
    }
}

/// Whether `steps[..=last]` matches with `steps[last]` on `element`
/// (a featureless shadow host, with `featureless`).
///
/// Selectors are matched from right to left, like browsers do: the last
/// compound is checked against the element itself, then the combinator
/// says where to look for the one before it.
fn matches_up_to(
    steps: &[Step],
    last: usize,
    document: &Document,
    element: NodeId,
    featureless: bool,
) -> bool {
    if !compound_matches(&steps[last].compound, document, element, featureless) {
        return false;
    }
    if last == 0 {
        return true;
    }
    let previous = last - 1;
    let up = |(parent, featureless)| matches_up_to(steps, previous, document, parent, featureless);
    // A featureless host has no siblings, as seen from its shadow tree.
    let siblings = || previous_sibling_elements(document, element).filter(move |_| !featureless);
    match steps[last].combinator {
        Combinator::Child => parent_element(document, element, featureless).is_some_and(up),
        Combinator::Descendant => {
            // Try each ancestor in turn, nearest first.
            let mut ancestor = parent_element(document, element, featureless);
            while let Some(found) = ancestor {
                if up(found) {
                    return true;
                }
                ancestor = parent_element(document, found.0, found.1);
            }
            false
        }
        Combinator::NextSibling => siblings()
            .next()
            .is_some_and(|sibling| up((sibling, false))),
        Combinator::SubsequentSibling => siblings().any(|sibling| up((sibling, false))),
    }
}

/// Whether every condition in `compound` holds for `element`; with
/// `featureless`, for a shadow host seen from inside its shadow tree,
/// which only `:host` matches.
fn compound_matches(
    compound: &Compound,
    document: &Document,
    id: NodeId,
    featureless: bool,
) -> bool {
    let Some(element) = document.node(id).as_element() else {
        return false;
    };
    if featureless {
        return compound.tag.is_none()
            && compound.ids.is_empty()
            && compound.classes.is_empty()
            && compound.attributes.is_empty()
            && !compound.pseudo_classes.is_empty()
            && compound
                .pseudo_classes
                .iter()
                .all(|pseudo_class| match pseudo_class {
                    PseudoClass::Host(None) => true,
                    PseudoClass::Host(Some(list)) => {
                        list.iter().any(|selector| selector.matches(document, id))
                    }
                    _ => false,
                });
    }
    if let Some(tag) = &compound.tag {
        // Our selectors store tag names in lower case; SVG has some mixed
        // case names, like `foreignObject`.
        if !element.name().eq_ignore_ascii_case(tag) {
            return false;
        }
    }
    // Ids and classes are case-sensitive.
    let ids_match = compound
        .ids
        .iter()
        .all(|wanted| element.attribute("id") == Some(wanted.as_str()));
    let classes_match = compound.classes.iter().all(|wanted| {
        element.attribute("class").is_some_and(|classes| {
            classes
                .split_ascii_whitespace()
                .any(|class| class == wanted)
        })
    });
    ids_match
        && classes_match
        && compound
            .attributes
            .iter()
            .all(|attribute| attribute_matches(attribute, element))
        && compound
            .pseudo_classes
            .iter()
            .all(|pseudo_class| pseudo_class_matches(pseudo_class, document, id, element))
}

/// Whether `element` passes an attribute selector such as `[lang|=en]`.
fn attribute_matches(selector: &AttributeSelector, element: &Element) -> bool {
    let Some(value) = element
        .attributes()
        .iter()
        .find(|attribute| attribute.name.eq_ignore_ascii_case(&selector.name))
        .map(|attribute| attribute.value.as_str())
    else {
        return false;
    };

    // With the `i` flag, compare in lower case. (`Cow` would avoid the copy
    // without the flag; this is simpler and selectors are short.)
    let (value, operator) = if selector.case_insensitive {
        (
            value.to_ascii_lowercase(),
            lowercase_operator(&selector.operator),
        )
    } else {
        (value.to_string(), selector.operator.clone())
    };

    match operator {
        AttributeOperator::Exists => true,
        AttributeOperator::Equals(wanted) => value == wanted,
        AttributeOperator::Includes(wanted) => {
            // An empty word or one with spaces can never match.
            !wanted.is_empty()
                && !wanted.contains(char::is_whitespace)
                && value.split_ascii_whitespace().any(|word| word == wanted)
        }
        AttributeOperator::DashMatch(wanted) => {
            value == wanted
                || value
                    .strip_prefix(wanted.as_str())
                    .is_some_and(|rest| rest.starts_with('-'))
        }
        // These three never match an empty string.
        AttributeOperator::Prefix(wanted) => !wanted.is_empty() && value.starts_with(&wanted),
        AttributeOperator::Suffix(wanted) => !wanted.is_empty() && value.ends_with(&wanted),
        AttributeOperator::Substring(wanted) => !wanted.is_empty() && value.contains(&wanted),
    }
}

/// The same operator, with its value in lower case.
fn lowercase_operator(operator: &AttributeOperator) -> AttributeOperator {
    use AttributeOperator::*;
    match operator {
        Exists => Exists,
        Equals(value) => Equals(value.to_ascii_lowercase()),
        Includes(value) => Includes(value.to_ascii_lowercase()),
        DashMatch(value) => DashMatch(value.to_ascii_lowercase()),
        Prefix(value) => Prefix(value.to_ascii_lowercase()),
        Suffix(value) => Suffix(value.to_ascii_lowercase()),
        Substring(value) => Substring(value.to_ascii_lowercase()),
    }
}

/// Whether `element` (whose id is `id`) is in the state `pseudo_class`.
fn pseudo_class_matches(
    pseudo_class: &PseudoClass,
    document: &Document,
    id: NodeId,
    element: &Element,
) -> bool {
    match pseudo_class {
        // The root element is the one whose parent is the document itself.
        PseudoClass::Root => document
            .node(id)
            .parent()
            .is_some_and(|parent| matches!(document.node(parent).data(), NodeData::Document)),
        // No elements and no text inside; comments are allowed.
        PseudoClass::Empty => {
            document
                .node(id)
                .children()
                .iter()
                .all(|&child| match document.node(child).data() {
                    NodeData::Element(_) => false,
                    NodeData::Text(text) => text.is_empty(),
                    _ => true,
                })
        }
        PseudoClass::FirstChild => nth_matches(0, 1, position(document, id, false, false)),
        PseudoClass::LastChild => nth_matches(0, 1, position(document, id, false, true)),
        PseudoClass::OnlyChild => {
            nth_matches(0, 1, position(document, id, false, false))
                && nth_matches(0, 1, position(document, id, false, true))
        }
        PseudoClass::FirstOfType => nth_matches(0, 1, position(document, id, true, false)),
        PseudoClass::LastOfType => nth_matches(0, 1, position(document, id, true, true)),
        PseudoClass::OnlyOfType => {
            nth_matches(0, 1, position(document, id, true, false))
                && nth_matches(0, 1, position(document, id, true, true))
        }
        PseudoClass::NthChild(a, b) => nth_matches(*a, *b, position(document, id, false, false)),
        PseudoClass::NthLastChild(a, b) => nth_matches(*a, *b, position(document, id, false, true)),
        PseudoClass::NthOfType(a, b) => nth_matches(*a, *b, position(document, id, true, false)),
        PseudoClass::NthLastOfType(a, b) => nth_matches(*a, *b, position(document, id, true, true)),
        PseudoClass::Link => {
            element.is_html()
                && matches!(element.name(), "a" | "area")
                && element.attribute("href").is_some()
        }
        // We keep no history of visited links, and the user's actions
        // (hover, focus...) are not tracked yet.
        PseudoClass::Visited | PseudoClass::UserAction(_) => false,
        PseudoClass::Checked => {
            element.is_html()
                && match element.name() {
                    "input" => {
                        matches!(
                            document.control(id),
                            Some(dom::Control::Checkbox | dom::Control::Radio)
                        ) && document.checked(id)
                    }
                    "option" => document.option_selected(id),
                    _ => false,
                }
        }
        PseudoClass::Disabled => is_form_control(element) && document.is_disabled(id),
        PseudoClass::Enabled => is_form_control(element) && !document.is_disabled(id),
        PseudoClass::Defined => element.is_defined(),
        PseudoClass::Not(list) => !list.iter().any(|selector| selector.matches(document, id)),
        PseudoClass::Is(list) | PseudoClass::Where(list) => {
            list.iter().any(|selector| selector.matches(document, id))
        }
        // Only a featureless host matches `:host` (see `compound_matches`).
        PseudoClass::Host(_) => false,
    }
}

/// Whether the element can be `:enabled` or `:disabled`.
fn is_form_control(element: &Element) -> bool {
    element.is_html()
        && matches!(
            element.name(),
            "button" | "input" | "select" | "textarea" | "optgroup" | "option" | "fieldset"
        )
}

/// The element's position among its parent's child elements, where the
/// first is 1. With `of_type`, only elements with the same name count; with
/// `from_end`, it counts from the last child.
fn position(document: &Document, id: NodeId, of_type: bool, from_end: bool) -> i64 {
    let Some(parent) = document.node(id).parent() else {
        return 1;
    };
    let name = document.node(id).as_element().map(Element::name);
    let siblings = document.node(parent).children();
    let same_kind = |&&sibling: &&NodeId| match document.node(sibling).as_element() {
        Some(element) => !of_type || Some(element.name()) == name,
        None => false,
    };
    let before = |&&sibling: &&NodeId| sibling != id;
    // Count the matching siblings up to and including the element itself.
    let count = if from_end {
        siblings
            .iter()
            .rev()
            .take_while(before)
            .filter(same_kind)
            .count()
    } else {
        siblings.iter().take_while(before).filter(same_kind).count()
    };
    count as i64 + 1
}

/// Whether `position` is `a*n + b` for some whole number `n >= 0`: the
/// `:nth-child(an+b)` test. `:first-child` is the case `a = 0, b = 1`.
fn nth_matches(a: i32, b: i32, position: i64) -> bool {
    // i64, so huge values from a page (`999999999n`) cannot overflow.
    let (a, b) = (i64::from(a), i64::from(b));
    if a == 0 {
        return position == b;
    }
    let difference = position - b;
    // n = difference / a must be a whole number and not negative.
    difference % a == 0 && difference / a >= 0
}

/// The element's parent, if that is an element (not the document), and
/// whether it is featureless. Above the top of a shadow tree is its host,
/// featureless; above a featureless host is nothing.
/// See <https://drafts.csswg.org/css-scoping-1/#selectors-data-model>
fn parent_element(document: &Document, id: NodeId, featureless: bool) -> Option<(NodeId, bool)> {
    if featureless {
        return None;
    }
    let parent = document.node(id).parent()?;
    if document.node(parent).as_element().is_some() {
        return Some((parent, false));
    }
    document.shadow(parent).map(|shadow| (shadow.host(), true))
}

/// The elements before this one with the same parent, nearest first.
fn previous_sibling_elements(document: &Document, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    let siblings = match document.node(id).parent() {
        Some(parent) => document.node(parent).children(),
        None => &[],
    };
    let index = siblings
        .iter()
        .position(|&sibling| sibling == id)
        .unwrap_or(0);
    siblings[..index]
        .iter()
        .rev()
        .copied()
        .filter(|&sibling| document.node(sibling).as_element().is_some())
}

/// The specificity of one compound selector.
fn compound_specificity(compound: &Compound) -> Specificity {
    let mut specificity = Specificity {
        ids: compound.ids.len() as u32,
        classes: (compound.classes.len() + compound.attributes.len()) as u32,
        types: u32::from(compound.tag.is_some()),
    };
    for pseudo_class in &compound.pseudo_classes {
        specificity = specificity
            + match pseudo_class {
                // The most specific selector in the list.
                PseudoClass::Not(list) | PseudoClass::Is(list) => list
                    .iter()
                    .map(Selector::specificity)
                    .max()
                    .unwrap_or_default(),
                // `:where()` adds nothing; that is its purpose.
                PseudoClass::Where(_) => Specificity::default(),
                // A pseudo-class, and the most specific selector in it.
                PseudoClass::Host(Some(list)) => {
                    Specificity {
                        classes: 1,
                        ..Specificity::default()
                    } + list
                        .iter()
                        .map(Selector::specificity)
                        .max()
                        .unwrap_or_default()
                }
                _ => Specificity {
                    classes: 1,
                    ..Specificity::default()
                },
            };
    }
    specificity
}
