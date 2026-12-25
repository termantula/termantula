//! Form controls: which kind of control an element is (`<input
//! type=checkbox>`, `<select>`...), and the values it starts with.
//! See <https://html.spec.whatwg.org/multipage/forms.html>

use crate::{Document, NodeId};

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

/// One entry of the data a form sends: a control's name and value.
/// See <https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#form-entry-list>
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormEntry {
    /// The control's `name`.
    pub name: String,
    /// The value. For a file input, the file's name (always empty, as
    /// choosing files is not supported).
    pub value: String,
    /// Whether this is a file input's entry, sent as a file in a
    /// `multipart/form-data` form.
    pub file: bool,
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
    /// See <https://html.spec.whatwg.org/multipage/input.html#value-sanitization-algorithm>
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
    /// See <https://html.spec.whatwg.org/multipage/form-elements.html#selectedness-setting-algorithm>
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
            selected: element
                .and_then(|element| element.state.checked)
                .unwrap_or_else(|| attribute("selected").is_some()),
            disabled: group_disabled || attribute("disabled").is_some(),
        }
    }

    /// The current value of text field or textarea `id`: what the user
    /// typed, or else the value it started with.
    pub fn value(&self, id: NodeId) -> String {
        match self
            .node(id)
            .as_element()
            .and_then(|e| e.state.value.clone())
        {
            Some(value) => value,
            None => self.default_value(id),
        }
    }

    /// Sets the value of text field or textarea `id`, as if the user had
    /// typed it. A one-line field drops line breaks; a textarea's become
    /// `\n`. Other elements are left alone.
    /// See <https://html.spec.whatwg.org/multipage/input.html#value-sanitization-algorithm>
    pub fn set_value(&mut self, id: NodeId, value: &str) {
        let value = match self.control(id) {
            Some(Control::Text | Control::Password) => {
                value.chars().filter(|&c| c != '\n' && c != '\r').collect()
            }
            Some(Control::TextArea) => value.replace("\r\n", "\n").replace('\r', "\n"),
            _ => return,
        };
        if let Some(element) = self.element_mut(id) {
            element.state.value = Some(value);
        }
    }

    /// Whether checkbox or radio button `id` is checked now.
    pub fn checked(&self, id: NodeId) -> bool {
        let Some(element) = self.node(id).as_element() else {
            return false;
        };
        match (element.state.checked, self.control(id)) {
            (Some(checked), _) => checked,
            // Of radio buttons in one group marked `checked`, the last
            // wins, as each one parsed unchecks the others.
            // See https://html.spec.whatwg.org/multipage/input.html#radio-button-group
            (None, Some(Control::Radio)) => {
                self.default_checked(id)
                    && !self
                        .radio_group(id)
                        .into_iter()
                        .skip_while(|&other| other != id)
                        .skip(1)
                        .any(|other| self.default_checked(other))
            }
            (None, _) => self.default_checked(id),
        }
    }

    /// Checks or unchecks checkbox `id`, or checks radio button `id` and
    /// unchecks the others in its group. Unchecking a radio button, as a
    /// script can, leaves its group with none checked.
    pub fn set_checked(&mut self, id: NodeId, checked: bool) {
        match self.control(id) {
            Some(Control::Checkbox | Control::Radio) if !checked => {
                if let Some(element) = self.element_mut(id) {
                    element.state.checked = Some(false);
                }
            }
            Some(Control::Checkbox) => {
                if let Some(element) = self.element_mut(id) {
                    element.state.checked = Some(checked);
                }
            }
            Some(Control::Radio) if checked => {
                for other in self.radio_group(id) {
                    if let Some(element) = self.element_mut(other) {
                        element.state.checked = Some(other == id);
                    }
                }
            }
            _ => {}
        }
    }

    /// Chooses `<option>` `option` of `<select>` `select`. In a select that
    /// takes one choice, the others are no longer chosen; in a `multiple`
    /// one, the option is chosen or not, the opposite of before.
    pub fn choose_option(&mut self, select: NodeId, option: NodeId) {
        let multiple = self
            .node(select)
            .as_element()
            .is_some_and(|element| element.attribute("multiple").is_some());
        for choice in self.select_options(select) {
            let selected = if multiple {
                choice.selected != (choice.node == option)
            } else {
                choice.node == option
            };
            if let Some(element) = self.element_mut(choice.node) {
                element.state.checked = Some(selected);
            }
        }
    }

    /// Chooses `<option>` `id`, or not, as a script setting its `selected`
    /// does. In a `<select>` that takes one choice, choosing it unchooses
    /// the others.
    pub fn set_option_selected(&mut self, id: NodeId, selected: bool) {
        let select = self.option_select(id);
        let multiple = select
            .and_then(|select| self.node(select).as_element())
            .is_some_and(|element| element.attribute("multiple").is_some());
        match select {
            Some(select) if selected && !multiple => self.choose_option(select, id),
            _ => {
                if let Some(element) = self.element_mut(id) {
                    element.state.checked = Some(selected);
                }
            }
        }
    }

    /// The `<select>` `<option>` `id` is in, directly or in an
    /// `<optgroup>`.
    fn option_select(&self, id: NodeId) -> Option<NodeId> {
        let mut parent = self.node(id).parent()?;
        if self.is_html_element(parent, "optgroup") {
            parent = self.node(parent).parent()?;
        }
        self.is_html_element(parent, "select").then_some(parent)
    }

    /// Whether `<option>` `id` is chosen in its `<select>`.
    pub fn option_selected(&self, id: NodeId) -> bool {
        match self.option_select(id) {
            Some(select) => self
                .select_options(select)
                .iter()
                .any(|option| option.node == id && option.selected),
            // An option outside a select goes by its attribute.
            _ => self.node(id).as_element().is_some_and(|element| {
                element
                    .state
                    .checked
                    .unwrap_or_else(|| element.attribute("selected").is_some())
            }),
        }
    }

    /// The `<form>` control `id` belongs to: the one its `form` attribute
    /// names, or else the form it is in.
    /// See <https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#form-owner>
    pub fn form_owner(&self, id: NodeId) -> Option<NodeId> {
        if let Some(form_id) = self.node(id).as_element()?.attribute("form") {
            return self.elements().find(|&other| {
                self.is_html_element(other, "form")
                    && self
                        .node(other)
                        .as_element()
                        .and_then(|e| e.attribute("id"))
                        == Some(form_id)
            });
        }
        let mut ancestor = self.node(id).parent();
        while let Some(node) = ancestor {
            if self.is_html_element(node, "form") {
                return Some(node);
            }
            ancestor = self.node(node).parent();
        }
        None
    }

    /// The controls that belong to form `form`, in document order.
    pub fn form_controls(&self, form: NodeId) -> Vec<NodeId> {
        self.elements()
            .filter(|&id| self.control(id).is_some() && self.form_owner(id) == Some(form))
            .collect()
    }

    /// Puts every control of form `form` back as its markup has it, as a
    /// reset button does.
    /// See <https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#concept-form-reset>
    pub fn reset_form(&mut self, form: NodeId) {
        for control in self.form_controls(form) {
            let options: Vec<NodeId> = self
                .select_options(control)
                .iter()
                .map(|option| option.node)
                .collect();
            for id in options.into_iter().chain([control]) {
                if let Some(element) = self.element_mut(id) {
                    element.state = Default::default();
                }
            }
        }
    }

    /// Whether control `id` is disabled: by its own `disabled` attribute,
    /// an `<option>` in a disabled `<optgroup>`, or a control inside a
    /// disabled `<fieldset>` (except inside its first `<legend>`).
    /// See <https://html.spec.whatwg.org/multipage/semantics-other.html#concept-element-disabled>
    pub fn is_disabled(&self, id: NodeId) -> bool {
        let Some(element) = self.node(id).as_element() else {
            return false;
        };
        if element.attribute("disabled").is_some() {
            return true;
        }
        if element.name() == "option"
            && let Some(parent) = self.node(id).parent()
            && let Some(group) = self.node(parent).as_element()
            && group.name() == "optgroup"
            && group.attribute("disabled").is_some()
        {
            return true;
        }

        // Look for a disabled <fieldset> around it.
        let mut child = id;
        let mut ancestor = self.node(id).parent();
        while let Some(fieldset) = ancestor {
            if self.is_html_element(fieldset, "fieldset")
                && self
                    .node(fieldset)
                    .as_element()
                    .is_some_and(|element| element.attribute("disabled").is_some())
            {
                // Controls in the fieldset's first <legend> stay enabled.
                let first_legend = self
                    .node(fieldset)
                    .children()
                    .iter()
                    .copied()
                    .find(|&c| self.is_html_element(c, "legend"));
                if first_legend != Some(child) {
                    return true;
                }
            }
            child = fieldset;
            ancestor = self.node(fieldset).parent();
        }
        false
    }

    /// Whether text field or textarea `id` is `readonly`: shown, sent, but
    /// not editable.
    pub fn is_read_only(&self, id: NodeId) -> bool {
        self.node(id)
            .as_element()
            .is_some_and(|element| element.attribute("readonly").is_some())
    }

    /// The radio buttons in the same group as radio button `id`, itself
    /// included, in document order: those with the same `name` in the same
    /// form. One without a name is in a group of its own.
    /// See <https://html.spec.whatwg.org/multipage/input.html#radio-button-group>
    pub fn radio_group(&self, id: NodeId) -> Vec<NodeId> {
        let name = self
            .node(id)
            .as_element()
            .and_then(|element| element.attribute("name"))
            .filter(|name| !name.is_empty());
        let Some(name) = name else {
            return vec![id];
        };
        let form = self.form_owner(id);
        let mut group: Vec<NodeId> = self
            .elements()
            .filter(|&other| {
                other == id
                    || (self.control(other) == Some(Control::Radio)
                        && self
                            .node(other)
                            .as_element()
                            .and_then(|e| e.attribute("name"))
                            == Some(name)
                        && self.form_owner(other) == form)
            })
            .collect();
        // A detached radio button is not found by walking the tree.
        if !group.contains(&id) {
            group = vec![id];
        }
        group
    }

    /// Whether node `id` is the HTML element called `name`.
    fn is_html_element(&self, id: NodeId, name: &str) -> bool {
        self.node(id)
            .as_element()
            .is_some_and(|element| element.is_html() && element.name() == name)
    }

    /// Every element in the tree, in document order.
    fn elements(&self) -> impl Iterator<Item = NodeId> + '_ {
        let mut stack = vec![self.root()];
        std::iter::from_fn(move || {
            while let Some(id) = stack.pop() {
                stack.extend(self.node(id).children().iter().rev());
                if self.node(id).as_element().is_some() {
                    return Some(id);
                }
            }
            None
        })
    }

    /// The data form `form` sends: the name and value of each of its
    /// controls that has a name and is not disabled, in document order.
    /// Unchecked checkboxes and radio buttons, and buttons other than
    /// `submitter` (the button that sends the form, if any), send nothing.
    /// See <https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#constructing-the-form-data-set>
    pub fn form_data(&self, form: NodeId, submitter: Option<NodeId>) -> Vec<FormEntry> {
        let mut entries = Vec::new();
        for id in self.form_controls(form) {
            let Some(element) = self.node(id).as_element() else {
                continue;
            };
            let Some(control) = self.control(id) else {
                continue;
            };
            if self.is_disabled(id) || self.in_datalist(id) {
                continue;
            }
            let name = element.attribute("name").unwrap_or_default();
            let mut entry = |name: &str, value: String, file: bool| {
                entries.push(FormEntry {
                    name: name.to_string(),
                    value,
                    file,
                });
            };
            let kind = element.attribute("type").unwrap_or_default();
            match control {
                Control::Button(_) if Some(id) != submitter => {}
                // An image button sends where it was clicked, which is
                // the top left corner here.
                Control::Button(_) if kind.trim().eq_ignore_ascii_case("image") => {
                    let (x, y) = if name.is_empty() {
                        ("x".to_string(), "y".to_string())
                    } else {
                        (format!("{name}.x"), format!("{name}.y"))
                    };
                    entry(&x, "0".to_string(), false);
                    entry(&y, "0".to_string(), false);
                }
                _ if name.is_empty() => {}
                Control::Checkbox | Control::Radio => {
                    if self.checked(id) {
                        let value = element.attribute("value").unwrap_or("on");
                        entry(name, value.to_string(), false);
                    }
                }
                Control::Select => {
                    for option in self.select_options(id) {
                        if option.selected && !option.disabled {
                            entry(name, option.value, false);
                        }
                    }
                }
                Control::File => entry(name, String::new(), true),
                Control::Hidden if name.eq_ignore_ascii_case("_charset_") => {
                    entry(name, "UTF-8".to_string(), false);
                }
                Control::Text | Control::Password | Control::TextArea => {
                    entry(name, self.value(id), false);
                }
                Control::Hidden | Control::Button(_) => {
                    let value = element.attribute("value").unwrap_or_default();
                    entry(name, value.to_string(), false);
                }
            }
        }
        entries
    }

    /// The button that Enter in a field of form `form` presses: its first
    /// submit button, if it has one.
    /// See <https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#default-button>
    pub fn default_button(&self, form: NodeId) -> Option<NodeId> {
        self.form_controls(form)
            .into_iter()
            .find(|&id| self.control(id) == Some(Control::Button(ButtonKind::Submit)))
    }

    /// Whether control `id` is inside a `<datalist>`, whose controls are
    /// never sent.
    fn in_datalist(&self, id: NodeId) -> bool {
        let mut ancestor = self.node(id).parent();
        while let Some(node) = ancestor {
            if self.is_html_element(node, "datalist") {
                return true;
            }
            ancestor = self.node(node).parent();
        }
        false
    }

    /// The first control of form `form` that is `required` but empty or unchecked,
    /// if any. A disabled or read-only control is never checked.
    /// See <https://html.spec.whatwg.org/multipage/input.html#attr-input-required>
    pub fn missing_required(&self, form: NodeId) -> Option<NodeId> {
        self.all_missing_required(form).into_iter().next()
    }

    /// Every control of form `form` that is `required` but empty or
    /// unchecked, in order, as [`Document::missing_required`] finds the first.
    pub fn all_missing_required(&self, form: NodeId) -> Vec<NodeId> {
        let mut missing = self.form_controls(form);
        missing.retain(|&id| {
            let required = self
                .node(id)
                .as_element()
                .is_some_and(|element| element.attribute("required").is_some());
            if !required || self.is_disabled(id) || self.is_read_only(id) {
                return false;
            }
            match self.control(id) {
                Some(Control::Text | Control::Password | Control::TextArea) => {
                    self.value(id).is_empty()
                }
                Some(Control::Checkbox) => !self.checked(id),
                // A required radio button needs one of its group checked.
                Some(Control::Radio) => {
                    let name = self
                        .node(id)
                        .as_element()
                        .and_then(|element| element.attribute("name"));
                    !self.form_controls(form).into_iter().any(|other| {
                        self.control(other) == Some(Control::Radio)
                            && self.checked(other)
                            && (other == id
                                || (name.is_some_and(|name| !name.is_empty())
                                    && self
                                        .node(other)
                                        .as_element()
                                        .and_then(|element| element.attribute("name"))
                                        == name))
                    })
                }
                // A required select needs a chosen option with a value, as its
                // first option is often a "Choose one" with an empty value.
                Some(Control::Select) => !self
                    .select_options(id)
                    .iter()
                    .any(|option| option.selected && !option.value.is_empty()),
                _ => false,
            }
        });
        missing
    }
}
