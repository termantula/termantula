//! Form controls: which kind of control an element is (`<input
//! type=checkbox>`, `<select>`...), and the values it starts with.
//! See https://html.spec.whatwg.org/multipage/forms.html

use crate::{Document, NodeData, NodeId};

/// A kind of form control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// A one-line text field: `<input>` of type `text`, `search`, `email`,
    /// `url`, `tel`, `number`, and the types we have no picker for
    /// (`date`, `color`...), which take typed text instead.
    Text,
    /// `<input type=password>`: a text field whose text is hidden.
    Password,
    /// `<input type=checkbox>`.
    Checkbox,
    /// `<input type=radio>`.
    Radio,
    /// A button: `<button>`, or `<input>` of type `submit`, `reset`,
    /// `button` or `image`.
    Button(ButtonKind),
    /// `<input type=hidden>`: not shown, but sent with its form.
    Hidden,
    /// `<input type=file>`.
    File,
    /// `<select>`: a choice from a list of `<option>`s.
    Select,
    /// `<textarea>`: text over several lines.
    TextArea,
}

/// What a button does when pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Sends its form.
    Submit,
    /// Puts its form's controls back to their starting values.
    Reset,
    /// Nothing, without JavaScript.
    Plain,
}

/// One `<option>` of a `<select>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectOption {
    /// The `<option>` element.
    pub node: NodeId,
    /// The text shown for it.
    pub label: String,
    /// The value sent for it: its `value` attribute, or else its text.
    pub value: String,
    /// Whether it is chosen to start with.
    pub selected: bool,
    /// Whether it can't be chosen (it or its `<optgroup>` is `disabled`).
    pub disabled: bool,
}

impl Document {
    /// The kind of form control node `id` is, if it is one.
    pub fn control(&self, id: NodeId) -> Option<Control> {
        let element = self.node(id).as_element()?;
        if !element.is_html() {
            return None;
        }
        Some(match element.name() {
            "select" => Control::Select,
            "textarea" => Control::TextArea,
            "button" => Control::Button(
                match element
                    .attribute("type")
                    .map(|kind| kind.trim().to_ascii_lowercase())
                    .as_deref()
                {
                    Some("reset") => ButtonKind::Reset,
                    Some("button") => ButtonKind::Plain,
                    _ => ButtonKind::Submit,
                },
            ),
            "input" => {
                // A missing or unknown type is a text field.
                // See https://html.spec.whatwg.org/multipage/input.html#attr-input-type
                let kind = element
                    .attribute("type")
                    .map(|kind| kind.trim().to_ascii_lowercase())
                    .unwrap_or_default();
                match kind.as_str() {
                    "password" => Control::Password,
                    "checkbox" => Control::Checkbox,
                    "radio" => Control::Radio,
                    "submit" | "image" => Control::Button(ButtonKind::Submit),
                    "reset" => Control::Button(ButtonKind::Reset),
                    "button" => Control::Button(ButtonKind::Plain),
                    "hidden" => Control::Hidden,
                    "file" => Control::File,
                    _ => Control::Text,
                }
            }
            _ => return None,
        })
    }

    /// The value control `id` starts with: for an `<input>`, its `value`
    /// attribute (without line breaks, for a text field); for a
    /// `<textarea>`, its text.
    /// See https://html.spec.whatwg.org/multipage/input.html#value-sanitization-algorithm
    pub fn default_value(&self, id: NodeId) -> String {
        let Some(element) = self.node(id).as_element() else {
            return String::new();
        };
        match self.control(id) {
            Some(Control::TextArea) => self.text_content(id),
            Some(Control::Text | Control::Password) => element
                .attribute("value")
                .unwrap_or_default()
                .chars()
                .filter(|&c| c != '\n' && c != '\r')
                .collect(),
            _ => element.attribute("value").unwrap_or_default().to_string(),
        }
    }

    /// Whether checkbox or radio button `id` starts checked.
    pub fn default_checked(&self, id: NodeId) -> bool {
        self.node(id)
            .as_element()
            .is_some_and(|element| element.attribute("checked").is_some())
    }

    /// The options of `<select>` `id`, in order, including those in
    /// `<optgroup>`s. Which are selected to start with follows HTML's
    /// rules: for a select that takes one choice and shows one row, the
    /// last option marked `selected`, or else the first that can be chosen.
    /// See https://html.spec.whatwg.org/multipage/form-elements.html#selectedness-setting-algorithm
    pub fn select_options(&self, id: NodeId) -> Vec<SelectOption> {
        let mut options = Vec::new();
        let Some(select) = self.node(id).as_element() else {
            return options;
        };
        for &child in self.node(id).children() {
            match self.node(child).as_element().map(|element| element.name()) {
                Some("option") => options.push(self.option(child, false)),
                Some("optgroup") => {
                    let group_disabled = self
                        .node(child)
                        .as_element()
                        .is_some_and(|group| group.attribute("disabled").is_some());
                    for &option in self.node(child).children() {
                        if self
                            .node(option)
                            .as_element()
                            .is_some_and(|element| element.name() == "option")
                        {
                            options.push(self.option(option, group_disabled));
                        }
                    }
                }
                _ => {}
            }
        }
        let multiple = select.attribute("multiple").is_some();
        let one_row = select
            .attribute("size")
            .and_then(|size| size.trim().parse::<u32>().ok())
            .is_none_or(|size| size <= 1);
        if !multiple && one_row {
            match options.iter().rposition(|option| option.selected) {
                Some(last) => {
                    for (index, option) in options.iter_mut().enumerate() {
                        option.selected = index == last;
                    }
                }
                None => {
                    if let Some(first) = options.iter_mut().find(|option| !option.disabled) {
                        first.selected = true;
                    }
                }
            }
        } else if !multiple && let Some(last) = options.iter().rposition(|option| option.selected) {
            for (index, option) in options.iter_mut().enumerate() {
                option.selected = index == last;
            }
        }
        options
    }

    /// The `<option>` element `id`, in a group that is `group_disabled` or
    /// not.
    fn option(&self, id: NodeId, group_disabled: bool) -> SelectOption {
        let element = self.node(id).as_element();
        let attribute = |name: &str| element.and_then(|element| element.attribute(name));
        // The label: its `label` attribute, or its text with spaces
        // collapsed.
        // See https://html.spec.whatwg.org/multipage/form-elements.html#concept-option-label
        let text = self
            .text_content(id)
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let label = attribute("label")
            .filter(|label| !label.is_empty())
            .map_or_else(|| text.clone(), str::to_string);
        SelectOption {
            node: id,
            label,
            value: attribute("value").map_or(text, str::to_string),
            selected: attribute("selected").is_some(),
            disabled: group_disabled || attribute("disabled").is_some(),
        }
    }

    /// All the text inside node `id`, in order.
    pub fn text_content(&self, id: NodeId) -> String {
        let mut text = String::new();
        let mut stack = vec![id];
        while let Some(node) = stack.pop() {
            match self.node(node).data() {
                NodeData::Text(content) => text.push_str(content),
                _ => stack.extend(self.node(node).children().iter().rev()),
            }
        }
        text
    }
}
