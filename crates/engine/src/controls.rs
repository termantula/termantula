//! What a viewer needs to know about a page's form controls to describe
//! and use them, without reaching into the document, which lives on the
//! page's own thread (see [`crate::PageHandle`]).

use dom::{ButtonKind, Control, Document, NodeId};

/// A form control as it stands: what kind it is, what to call it, and
/// what is in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlInfo {
    /// What kind of control it is.
    pub control: Control,
    /// A short name for it, for the status bar and prompts: what the page
    /// calls it (`aria-label`, `title`, `placeholder`), else its `name` (for
    /// a button, its label), else what kind of control it is.
    pub name: String,
    /// Whether it can't be typed in (`readonly`, or disabled).
    pub read_only: bool,
    /// Its value now: what is typed in a text field.
    pub value: String,
    /// A `<select>`'s options, in order.
    pub options: Vec<dom::SelectOption>,
    /// Whether several of a `<select>`'s options can be chosen at once.
    pub multiple: bool,
    /// The form it belongs to, if any.
    pub form: Option<NodeId>,
}

impl ControlInfo {
    /// Control `node` of `document`, or `None` if it isn't one.
    pub fn of(document: &Document, node: NodeId) -> Option<ControlInfo> {
        let control = document.control(node)?;
        let element = document.node(node).as_element();
        Some(ControlInfo {
            control,
            name: control_name(document, node),
            read_only: document.is_read_only(node),
            value: document.value(node),
            options: if control == Control::Select {
                document.select_options(node)
            } else {
                Vec::new()
            },
            multiple: element.is_some_and(|element| element.attribute("multiple").is_some()),
            form: document.form_owner(node),
        })
    }
}

/// A short name for control `node`, for the status bar and prompts: what
/// the page calls it (`aria-label`, `title`, `placeholder`), else its
/// `name` (for a button, its label), else what kind of control it is.
fn control_name(document: &Document, node: NodeId) -> String {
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
