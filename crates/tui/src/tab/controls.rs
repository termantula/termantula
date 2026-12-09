//! Using form controls: what Enter does when one is selected.

use engine::{ButtonKind, Control, NodeId, Submission, SubmitError};

use super::{LoadKind, Request};

use super::{Outcome, Tab};

/// A text field or textarea to edit in the bottom prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Edit {
    /// The control.
    pub(crate) node: NodeId,
    /// What to call it in the prompt, such as `q: `.
    pub(crate) label: String,
    /// Its value now, to start from.
    pub(crate) text: String,
    /// Whether to hide what is typed (a password).
    pub(crate) secret: bool,
}

/// A `<select>`'s options, to choose from in a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Choice {
    /// The `<select>`.
    pub(crate) node: NodeId,
    /// Its options, in order.
    pub(crate) options: Vec<ChoiceOption>,
    /// Whether several options can be chosen at once.
    pub(crate) multiple: bool,
    /// Where the select is on screen: its row (from 0 at the top of the
    /// page area) and column.
    pub(crate) row: usize,
    pub(crate) column: usize,
}

/// One option of a [`Choice`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChoiceOption {
    /// The `<option>` element.
    pub(crate) node: NodeId,
    pub(crate) label: String,
    pub(crate) selected: bool,
    pub(crate) disabled: bool,
}

impl Tab {
    /// The form control that is selected, if a control (not a link) is.
    pub(crate) fn selected_control(&self) -> Option<NodeId> {
        match self.page.links.get(self.selected?)?.target {
            paint::Target::Control(node) => Some(node),
            paint::Target::Url { .. } => None,
        }
    }

    /// Enter on form control `node`: edits, toggles or chooses it, or says
    /// why it can't be used.
    pub(super) fn use_control(&mut self, node: NodeId) -> Outcome {
        let document = &self.content.document;
        let Some(control) = document.control(node) else {
            return Outcome::Done;
        };
        match control {
            Control::Text | Control::Password | Control::TextArea => {
                if document.is_read_only(node) {
                    return Outcome::Message("This field is read-only".to_string());
                }
                Outcome::Edit(Edit {
                    node,
                    label: format!("{}: ", self.control_name(node)),
                    text: document.value(node),
                    secret: control == Control::Password,
                })
            }
            // The click checked it (see `Page::click`).
            Control::Checkbox | Control::Radio => Outcome::Done,
            Control::Select => {
                let options = document
                    .select_options(node)
                    .into_iter()
                    .map(|option| ChoiceOption {
                        node: option.node,
                        label: option.label,
                        selected: option.selected,
                        disabled: option.disabled,
                    })
                    .collect();
                let multiple = document
                    .node(node)
                    .as_element()
                    .is_some_and(|element| element.attribute("multiple").is_some());
                let (row, column) = self.selected_position();
                Outcome::Choose(Choice {
                    node,
                    options,
                    multiple,
                    row,
                    column,
                })
            }
            // With scripts, the click reset or sent the form, unless its
            // listeners stopped it (see `Page::click`).
            Control::Button(ButtonKind::Reset | ButtonKind::Submit) if self.scripting() => {
                Outcome::Done
            }
            Control::Button(ButtonKind::Reset) => {
                if let Some(form) = document.form_owner(node) {
                    self.content.reset_form(form);
                    self.rerender();
                }
                Outcome::Done
            }
            Control::Button(ButtonKind::Submit) => match self.content.submit(node) {
                Some(result) => self.send(result),
                None => Outcome::Message("This button is not in a form".to_string()),
            },
            // What it does is up to the page's scripts, which have had
            // its click.
            Control::Button(ButtonKind::Plain) if self.scripting() => Outcome::Done,
            Control::Button(ButtonKind::Plain) => Outcome::Message(super::NEEDS_JS.to_string()),
            Control::File => {
                Outcome::Message("Choosing files to send is not supported yet".to_string())
            }
            Control::Hidden => Outcome::Done,
        }
    }

    /// Sets the value of text field or textarea `node` to what was typed.
    /// Then, in a form with no other text field (a search box), sends the
    /// form, as Enter does in other browsers.
    pub(crate) fn set_value(&mut self, node: NodeId, value: &str) -> Outcome {
        self.content.set_value(node, value);
        self.rerender();
        // Its `change` listeners may have sent the form already.
        if let Some(outcome) = self.take_navigation() {
            return outcome;
        }
        match self.content.submit_from_field(node) {
            Some(result) => self.send(result),
            None => {
                if self.scripting() {
                    self.redraw_changed_page();
                }
                // Its listeners may have sent the page somewhere else.
                self.take_navigation().unwrap_or(Outcome::Done)
            }
        }
    }

    /// Loads the page a form sends to, or says why it can't be sent. A
    /// `required` field left empty is selected.
    pub(super) fn send(&mut self, result: Result<Submission, SubmitError>) -> Outcome {
        match result {
            Ok(Submission { url, post }) => Outcome::Load(Request {
                address: url.to_string(),
                post,
                initiator: engine::Initiator::Page(self.url.clone()),
                kind: LoadKind::New,
            }),
            Err(SubmitError::Required(node)) => {
                let index = self
                    .page
                    .links
                    .iter()
                    .position(|link| link.target == paint::Target::Control(node));
                if index.is_some() {
                    let _ = self.select(index);
                }
                Outcome::Message(format!("Fill in {} first", self.control_name(node)))
            }
            Err(SubmitError::Unsupported(message)) => Outcome::Message(message),
        }
    }

    /// Chooses `option` in `<select>` `select`. Its `change` listeners may
    /// send its form, as many do.
    pub(crate) fn choose_option(&mut self, select: NodeId, option: NodeId) -> Outcome {
        self.content.choose_option(select, option);
        self.redraw_changed_page();
        self.take_navigation().unwrap_or(Outcome::Done)
    }

    /// What the status bar says about the selected control.
    pub(super) fn describe_control(&self, node: NodeId) -> String {
        let document = &self.content.document;
        let name = self.control_name(node);
        match document.control(node) {
            Some(Control::Text | Control::Password | Control::TextArea) => {
                if document.is_read_only(node) {
                    format!("{name} (read-only)")
                } else {
                    format!("{name}: Enter to edit")
                }
            }
            Some(Control::Checkbox) => format!("{name}: Enter to check or uncheck"),
            Some(Control::Radio) => format!("{name}: Enter to choose"),
            Some(Control::Select) => format!("{name}: Enter to choose"),
            // A button that sends or resets a form does that only if it
            // is in one; otherwise, as a plain button, only the page's
            // scripts hear it.
            Some(Control::Button(kind)) => match (kind, document.form_owner(node)) {
                (ButtonKind::Submit, Some(_)) => format!("{name}: sends the form"),
                (ButtonKind::Reset, Some(_)) => format!("{name}: resets the form"),
                _ => format!("{name}: Enter to press"),
            },
            _ => name,
        }
    }

    /// A short name for control `node`, for the status bar and prompts:
    /// what the page calls it (`aria-label`, `title`, `placeholder`), else
    /// its `name` (for a button, its label), else what kind of control it
    /// is.
    fn control_name(&self, node: NodeId) -> String {
        let document = &self.content.document;
        let element = document.node(node).as_element();
        // A button's `name` is not what it says on it, so it is not used.
        let attributes: &[&str] = match document.control(node) {
            Some(Control::Button(_)) => &["aria-label", "title"],
            _ => &["aria-label", "title", "placeholder", "name"],
        };
        let given = attributes
            .iter()
            .filter_map(|attribute| element.and_then(|element| element.attribute(attribute)))
            .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
            .find(|text| !text.is_empty());
        if let Some(given) = given {
            return given;
        }
        // A button is called what it says on it.
        if let Some(Control::Button(kind)) = document.control(node) {
            let label = match element.and_then(|element| element.attribute("value")) {
                Some(value) if element.is_some_and(|e| e.name() == "input") => value.to_string(),
                _ => document.text_content(node),
            };
            let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
            return match (label.is_empty(), kind) {
                (false, _) => label,
                (true, ButtonKind::Submit) => "Submit".to_string(),
                (true, ButtonKind::Reset) => "Reset".to_string(),
                (true, ButtonKind::Plain) => "Button".to_string(),
            };
        }
        match document.control(node) {
            Some(Control::Password) => "Password",
            Some(Control::TextArea) => "Text area",
            Some(Control::Checkbox) => "Checkbox",
            Some(Control::Radio) => "Radio button",
            Some(Control::Select) => "Menu",
            Some(Control::Button(_)) => "Button",
            Some(Control::File) => "File",
            _ => "Text field",
        }
        .to_string()
    }

    /// Where the selected link or control first shows on screen: its row in
    /// the page area and its column. The top left if it isn't on screen.
    fn selected_position(&self) -> (usize, usize) {
        let screen = self.scroll..self.scroll + self.height;
        self.selected
            .and_then(|selected| self.page.links.get(selected))
            .and_then(|link| link.spans.iter().find(|span| screen.contains(&span.row)))
            .map_or((0, 0), |span| (span.row - self.scroll, span.start))
    }
}
