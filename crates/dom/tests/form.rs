//! Tests for form controls: their kinds and starting values.

use termantula_dom::{ButtonKind, Control, Document, NodeId};

/// The first element named `name` in `document`.
fn find(document: &Document, name: &str) -> NodeId {
    let mut stack = vec![document.root()];
    while let Some(id) = stack.pop() {
        let node = document.node(id);
        if node
            .as_element()
            .is_some_and(|element| element.name() == name)
        {
            return id;
        }
        stack.extend(node.children().iter().rev());
    }
    panic!("no <{name}>")
}

#[test]
fn input_types_make_controls() {
    for (html, expected) in [
        ("<input>", Control::Text),
        ("<input type=SEARCH>", Control::Text),
        ("<input type=date>", Control::Text),
        ("<input type=nonsense>", Control::Text),
        ("<input type=password>", Control::Password),
        ("<input type=checkbox>", Control::Checkbox),
        ("<input type=radio>", Control::Radio),
        ("<input type=submit>", Control::Button(ButtonKind::Submit)),
        ("<input type=image>", Control::Button(ButtonKind::Submit)),
        ("<input type=reset>", Control::Button(ButtonKind::Reset)),
        ("<input type=button>", Control::Button(ButtonKind::Plain)),
        ("<input type=hidden>", Control::Hidden),
        ("<input type=file>", Control::File),
    ] {
        let document = Document::parse(html);
        assert_eq!(
            document.control(find(&document, "input")),
            Some(expected),
            "{html}"
        );
    }
    let document = Document::parse("<button>a</button><button type=reset>b</button><p>");
    assert_eq!(
        document.control(find(&document, "button")),
        Some(Control::Button(ButtonKind::Submit))
    );
    assert_eq!(document.control(find(&document, "p")), None);
}

#[test]
fn starting_values() {
    let document = Document::parse(
        "<input value='one\ntwo'><textarea>\nfirst line\nsecond</textarea>\
         <input type=checkbox checked>",
    );
    // Line breaks are taken out of a text field's value.
    assert_eq!(document.default_value(find(&document, "input")), "onetwo");
    // The parser drops a newline straight after `<textarea>`.
    assert_eq!(
        document.default_value(find(&document, "textarea")),
        "first line\nsecond"
    );
    let document = Document::parse("<input type=checkbox checked><input type=radio>");
    assert!(document.default_checked(find(&document, "input")));
}

#[test]
fn select_options_and_which_is_selected() {
    let document = Document::parse(
        "<select><option>  One\n  item </option><option value=2 selected>Two</option>\
         <optgroup disabled><option label=Three>3</option></optgroup>\
         <option selected>Four</option></select>",
    );
    let options = document.select_options(find(&document, "select"));
    let summary: Vec<(&str, &str, bool, bool)> = options
        .iter()
        .map(|option| {
            (
                option.label.as_str(),
                option.value.as_str(),
                option.selected,
                option.disabled,
            )
        })
        .collect();
    // The last option marked `selected` wins.
    assert_eq!(
        summary,
        [
            // With no `value`, the value is the text, spaces collapsed.
            ("One item", "One item", false, false),
            ("Two", "2", false, false),
            ("Three", "3", false, true),
            ("Four", "Four", true, false),
        ]
    );
    // With none marked, the first that can be chosen is.
    let document = Document::parse("<select><option disabled>a<option>b<option>c</select>");
    let selected: Vec<bool> = document
        .select_options(find(&document, "select"))
        .iter()
        .map(|option| option.selected)
        .collect();
    assert_eq!(selected, [false, true, false]);
    // A multiple select can have none.
    let document = Document::parse("<select multiple><option>a<option>b</select>");
    assert!(
        document
            .select_options(find(&document, "select"))
            .iter()
            .all(|option| !option.selected)
    );
}
