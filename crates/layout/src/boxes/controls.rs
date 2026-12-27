//! Boxes for form controls, which are drawn as text: `[spiders     ]` for a
//! text field (its inside underlined), `[x]` for a checked checkbox, `(*)`
//! for a chosen radio button, `[Search]` for a button and `[Two ▾]` for a
//! select.

use dom::{ButtonKind, Control, Element, NodeId};
use style::{ComputedStyle, Display, FontStyle, LengthPercentageAuto, Visibility};

use super::{BoxId, BoxKind, Builder, Target};
use crate::flow::{CELL_WIDTH, cell_count};
use crate::wrap::display_width;

/// How many characters a text field shows when its `size` doesn't say.
/// See <https://html.spec.whatwg.org/multipage/input.html#attr-input-size>
const DEFAULT_SIZE: usize = 20;

/// A no-break space: padding that neither collapses nor lets a line break.
const NBSP: char = '\u{a0}';

impl Builder<'_> {
    /// For `<button>` element `id`, whose box is `button_box`, with its
    /// `children` (between its brackets): if nothing in it is shown (an
    /// icon drawn with CSS, or an image when images aren't shown), shows
    /// its name in their place where images are shown (the viewer), as an
    /// image shows its `alt` text. Where they aren't (a dump), returns
    /// false: the button is left out, as there is nothing to show, and
    /// its scripts don't run. Returns true to keep the button.
    pub(super) fn keep_button(
        &mut self,
        button_box: BoxId,
        id: NodeId,
        element: &Element,
        children: &mut Vec<BoxId>,
    ) -> bool {
        let inside = 1..children.len().saturating_sub(1);
        if children.len() < 2 || self.shows_something(&children[inside.clone()]) {
            return true;
        }
        if self.images.shown {
            if let Some(name) = self.accessible_name(id, element) {
                let text = self.text_in(button_box, &name);
                children.splice(inside, [text]);
            }
            return true;
        }
        // Take back the control it was noted as, if nothing noted after it
        // (a link inside it) is in the way.
        let noted_last = self.boxes[button_box.0].link.is_some_and(|index| {
            index + 1 == self.links.len()
                && matches!(self.links.last(), Some(Target::Control(control)) if *control == id)
        });
        if self.boxes[button_box.0].link.is_some() && !noted_last {
            return true;
        }
        if noted_last {
            self.links.pop();
            self.boxes[button_box.0].link = None;
        }
        false
    }

    /// The name of element `id` for screen readers, if it has one apart
    /// from its content: the text of the elements its `aria-labelledby`
    /// names (even if hidden), else its `aria-label`, else its `title`.
    /// See <https://www.w3.org/TR/accname-1.2/#computation-steps>
    fn accessible_name(&self, id: NodeId, element: &Element) -> Option<String> {
        let mut name = String::new();
        for label in element
            .attribute("aria-labelledby")
            .unwrap_or("")
            .split_ascii_whitespace()
        {
            if let Some(label) = self.element_with_id(id, label) {
                name.push(' ');
                name.push_str(&self.flat_text(label));
            }
        }
        let name = collapse_spaces(&name);
        if !name.is_empty() {
            return Some(name);
        }
        ["aria-label", "title"]
            .iter()
            .map(|attribute| collapse_spaces(element.attribute(attribute).unwrap_or("")))
            .find(|name| !name.is_empty())
    }

    /// The element with `id` attribute `wanted`: inside element `within`
    /// first (as in a shadow tree, where the label of an icon button
    /// often is), then anywhere in the document.
    fn element_with_id(&self, within: NodeId, wanted: &str) -> Option<NodeId> {
        let document = self.document;
        let has_id = |node: NodeId| {
            document
                .node(node)
                .as_element()
                .is_some_and(|element| element.attribute("id") == Some(wanted))
        };
        let mut stack = vec![within];
        while let Some(node) = stack.pop() {
            if has_id(node) {
                return Some(node);
            }
            stack.extend(document.flat_children(node).iter().rev());
        }
        (0..document.len())
            .filter_map(|index| document.node_id(index))
            .find(|&node| has_id(node) && document.is_inclusive_ancestor(document.root(), node))
    }

    /// The text in node `id` and all it shows, shadow trees and slots
    /// included, hidden or not.
    fn flat_text(&self, id: NodeId) -> String {
        let document = self.document;
        let mut text = String::new();
        let mut stack = vec![id];
        while let Some(node) = stack.pop() {
            if let Some(part) = document.node(node).as_text() {
                text.push_str(part);
            }
            stack.extend(document.flat_children(node).iter().rev());
        }
        text
    }

    /// The boxes for form control `id`, a `control`, other than a
    /// `<button>` (whose content is shown as for any element).
    pub(super) fn control_boxes(
        &mut self,
        id: NodeId,
        control: Control,
        style: ComputedStyle,
    ) -> Vec<BoxId> {
        let document = self.document;
        let attribute = |name: &str| {
            document
                .node(id)
                .as_element()
                .and_then(|element| element.attribute(name))
        };
        if control == Control::Hidden {
            return Vec::new();
        }
        let control_box = self.new_box(BoxKind::Inline, Some(id), style.clone());
        self.add_control(control_box, id);
        let mut children = Vec::new();
        match control {
            Control::Hidden => {}
            Control::Text | Control::Password | Control::TextArea => {
                let size_attribute = if control == Control::TextArea {
                    "cols"
                } else {
                    "size"
                };
                let width = match style.width {
                    LengthPercentageAuto::Px(px) => {
                        cell_count((px / CELL_WIDTH).floor()).saturating_sub(2)
                    }
                    _ => attribute(size_attribute)
                        .and_then(|size| size.trim().parse::<usize>().ok())
                        .filter(|&size| size > 0)
                        .unwrap_or(DEFAULT_SIZE),
                }
                .clamp(1, 1000);
                let value = document.value(id);
                let (text, placeholder) = if value.is_empty() {
                    (
                        attribute("placeholder").unwrap_or_default().to_string(),
                        true,
                    )
                } else if control == Control::Password {
                    ("*".repeat(value.chars().count()), false)
                } else {
                    (value, false)
                };
                // The inside of the field: underlined, its text cut to fit.
                let mut inside = style.clone();
                inside.text_decoration_line.underline = true;
                if placeholder {
                    inside.font_style = FontStyle::Italic;
                }
                let field = self.new_box(BoxKind::Inline, None, inside.clone());
                let text = self.new_box(BoxKind::Generated(fit(&text, width)), None, inside);
                self.boxes[field.0].children.push(text);
                children.push(self.generated("[", style.clone()));
                children.push(field);
                children.push(self.generated("]", style));
            }
            Control::Checkbox => {
                let mark = if document.checked(id) {
                    "[x]"
                } else {
                    "[\u{a0}]"
                };
                children.push(self.generated(mark, style));
            }
            Control::Radio => {
                let mark = if document.checked(id) {
                    "(*)"
                } else {
                    "(\u{a0})"
                };
                children.push(self.generated(mark, style));
            }
            Control::Button(kind) => {
                // An image button shows its `alt` text, as the image isn't.
                let given = if attribute("type")
                    .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("image"))
                {
                    attribute("alt")
                } else {
                    attribute("value")
                };
                let label = given.map(str::to_string).unwrap_or_else(|| {
                    match kind {
                        ButtonKind::Submit => "Submit",
                        ButtonKind::Reset => "Reset",
                        ButtonKind::Plain => "",
                    }
                    .to_string()
                });
                children.push(self.generated(&format!("[{}]", no_breaks(&label)), style));
            }
            Control::File => {
                children.push(self.generated("[Choose\u{a0}file]", style));
            }
            Control::Select => {
                let options = document.select_options(id);
                let widest = options
                    .iter()
                    .map(|option| display_width(&option.label))
                    .max()
                    .unwrap_or(0);
                let chosen = options
                    .iter()
                    .find(|option| option.selected)
                    .map(|option| option.label.as_str())
                    .unwrap_or_default();
                children.push(self.generated(&format!("[{}\u{a0}▾]", fit(chosen, widest)), style));
            }
        }
        self.boxes[control_box.0].children = children;
        vec![control_box]
    }

    /// Makes box `control_box`, for form control `id`, something that can
    /// be selected, unless the control is disabled.
    pub(super) fn add_control(&mut self, control_box: BoxId, id: NodeId) {
        if !self.document.is_disabled(id) {
            self.links.push(Target::Control(id));
            self.boxes[control_box.0].link = Some(self.links.len() - 1);
        }
    }

    /// For `<label>` element `id`, whose box is `label_box`: if the control
    /// it labels isn't shown, makes the label something that can be
    /// selected in its place, as clicking a label uses its control. Sites
    /// hide checkboxes and show their labels as buttons, to open menus
    /// without JavaScript.
    /// See <https://html.spec.whatwg.org/multipage/forms.html#the-label-element>
    pub(super) fn add_label(&mut self, label_box: BoxId, id: NodeId, element: &Element) {
        let control = match element.attribute("for") {
            Some(target) => self.document.element_by_id(target),
            None => self.first_control_in(id),
        };
        let Some(control) = control else { return };
        let labelable = self
            .document
            .control(control)
            .is_some_and(|kind| kind != Control::Hidden);
        let shown = self.styles.get(control).is_some_and(|style| {
            style.display != Display::None
                && style.visibility == Visibility::Visible
                && style.opacity > 0.0
        });
        if labelable && !shown {
            self.add_control(label_box, control);
        }
    }

    /// The first form control inside node `id`.
    fn first_control_in(&self, id: NodeId) -> Option<NodeId> {
        let document = self.document;
        let mut stack: Vec<NodeId> = document.node(id).children().iter().rev().copied().collect();
        while let Some(id) = stack.pop() {
            if document.control(id).is_some() {
                return Some(id);
            }
            stack.extend(document.node(id).children().iter().rev());
        }
        None
    }

    /// A box of generated text, in `style`.
    pub(super) fn generated(&mut self, text: &str, style: ComputedStyle) -> BoxId {
        self.new_box(BoxKind::Generated(text.to_string()), None, style)
    }
}

/// `text` on one line exactly `width` columns wide: cut short, or padded
/// with no-break spaces. Its spaces don't break either.
fn fit(text: &str, width: usize) -> String {
    let mut fitted = String::new();
    let mut used = 0;
    for ch in no_breaks(text).chars() {
        let ch_width = display_width(ch.encode_utf8(&mut [0; 4]));
        if used + ch_width > width {
            break;
        }
        fitted.push(ch);
        used += ch_width;
    }
    fitted.extend(std::iter::repeat_n(NBSP, width - used));
    fitted
}

/// `text` with line breaks and tabs as spaces, and every space a no-break
/// space, so it stays on one line as it is.
fn no_breaks(text: &str) -> String {
    text.chars()
        .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
        .map(|ch| if ch.is_whitespace() { NBSP } else { ch })
        .collect()
}

/// `text` with its runs of spaces made single spaces, and trimmed.
fn collapse_spaces(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitting_text_to_a_width() {
        assert_eq!(fit("ab", 4), "ab\u{a0}\u{a0}");
        assert_eq!(fit("a b c", 3), "a\u{a0}b");
        // A wide character that won't fit leaves a space.
        assert_eq!(fit("a日", 2), "a\u{a0}");
        assert_eq!(fit("one\ntwo", 7), "one\u{a0}two");
    }
}
