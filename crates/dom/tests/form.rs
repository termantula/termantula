//! Tests for form controls: their kinds, starting values, and changes.

use termantula_dom::{ButtonKind, Control, Document, FormEntry, NodeId};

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

/// Every element named `name` in `document`, in document order.
fn find_all(document: &Document, name: &str) -> Vec<NodeId> {
    let mut found = Vec::new();
    let mut stack = vec![document.root()];
    while let Some(id) = stack.pop() {
        let node = document.node(id);
        if node
            .as_element()
            .is_some_and(|element| element.name() == name)
        {
            found.push(id);
        }
        stack.extend(node.children().iter().rev());
    }
    found
}

#[test]
fn typed_values_replace_the_starting_value() {
    let mut document = Document::parse("<input value=old><textarea>old</textarea><p>");
    let field = find(&document, "input");
    let area = find(&document, "textarea");
    document.set_value(field, "new\nline");
    document.set_value(area, "two\r\nlines");
    assert_eq!(document.value(field), "newline", "one line only");
    assert_eq!(document.value(area), "two\nlines");
    assert_eq!(
        document.default_value(field),
        "old",
        "the attribute is kept"
    );

    let paragraph = find(&document, "p");
    document.set_value(paragraph, "x");
    assert_eq!(document.value(paragraph), "", "not a control");
}

#[test]
fn checking_a_radio_button_unchecks_the_rest_of_its_group() {
    let mut document = Document::parse(
        "<form><input type=radio name=a checked><input type=radio name=a>\
         <input type=radio name=b checked></form>\
         <form><input type=radio name=a checked></form>",
    );
    let radios = find_all(&document, "input");
    let checked = |document: &Document| -> Vec<bool> {
        radios.iter().map(|&id| document.checked(id)).collect()
    };
    assert_eq!(checked(&document), [true, false, true, true]);
    document.set_checked(radios[1], true);
    assert_eq!(
        checked(&document),
        [false, true, true, true],
        "other names and forms are other groups"
    );
    // As a script setting `checked = false` does: the group is left with
    // none checked. (Clicking one never unchecks it.)
    document.set_checked(radios[1], false);
    assert_eq!(checked(&document), [false, false, true, true]);
}

#[test]
fn scripts_choose_options() {
    let mut document = Document::parse(
        "<select><option>a<option>b<option>c</select>\
         <select multiple><option selected>x<option>y</select>",
    );
    let options = find_all(&document, "option");
    document.set_option_selected(options[2], true);
    assert!(document.option_selected(options[2]));
    assert!(!document.option_selected(options[0]));
    // In a multiple select, each is chosen or not on its own.
    document.set_option_selected(options[4], true);
    assert!(document.option_selected(options[3]) && document.option_selected(options[4]));
    document.set_option_selected(options[3], false);
    assert!(!document.option_selected(options[3]));
}

#[test]
fn the_last_radio_button_marked_checked_wins() {
    let document =
        Document::parse("<input type=radio name=a checked><input type=radio name=a checked>");
    let radios = find_all(&document, "input");
    assert!(!document.checked(radios[0]));
    assert!(document.checked(radios[1]));
}

#[test]
fn checkboxes_toggle() {
    let mut document = Document::parse("<input type=checkbox checked>");
    let checkbox = find(&document, "input");
    document.set_checked(checkbox, false);
    assert!(!document.checked(checkbox));
    assert!(document.default_checked(checkbox));
}

#[test]
fn choosing_options() {
    let mut document = Document::parse(
        "<select><option>a<option selected>b<option>c</select>\
         <select multiple><option selected>x<option>y</select>",
    );
    let selects = find_all(&document, "select");
    let options = find_all(&document, "option");
    let chosen = |document: &Document, select: NodeId| -> Vec<String> {
        document
            .select_options(select)
            .into_iter()
            .filter(|option| option.selected)
            .map(|option| option.label)
            .collect()
    };
    document.choose_option(selects[0], options[2]);
    assert_eq!(chosen(&document, selects[0]), ["c"]);
    assert!(document.option_selected(options[2]));
    assert!(!document.option_selected(options[1]));

    document.choose_option(selects[1], options[4]);
    assert_eq!(chosen(&document, selects[1]), ["x", "y"], "multiple: added");
    document.choose_option(selects[1], options[3]);
    assert_eq!(chosen(&document, selects[1]), ["y"], "and taken away");
}

#[test]
fn form_owners() {
    let document = Document::parse(
        "<form id=f><input name=inside></form><input name=outside>\
         <input name=linked form=f><input name=missing form=nowhere>",
    );
    let form = find(&document, "form");
    let inputs = find_all(&document, "input");
    let owners: Vec<Option<NodeId>> = inputs.iter().map(|&id| document.form_owner(id)).collect();
    assert_eq!(owners, [Some(form), None, Some(form), None]);
    assert_eq!(document.form_controls(form), [inputs[0], inputs[2]]);
}

#[test]
fn reset_puts_controls_back() {
    let mut document = Document::parse(
        "<form><input value=a><input type=checkbox checked>\
         <select><option>x<option selected>y</select></form><input value=outside>",
    );
    let form = find(&document, "form");
    let inputs = find_all(&document, "input");
    let options = find_all(&document, "option");
    let select = find(&document, "select");
    document.set_value(inputs[0], "changed");
    document.set_checked(inputs[1], false);
    document.choose_option(select, options[0]);
    document.set_value(inputs[2], "changed too");

    document.reset_form(form);
    assert_eq!(document.value(inputs[0]), "a");
    assert!(document.checked(inputs[1]));
    assert!(document.option_selected(options[1]));
    assert_eq!(document.value(inputs[2]), "changed too", "not in the form");
}

#[test]
fn disabled_and_read_only_controls() {
    let document = Document::parse(
        "<input disabled><input readonly>\
         <fieldset disabled><legend><input></legend><input></fieldset>\
         <select><optgroup disabled><option>x</optgroup></select>",
    );
    let inputs = find_all(&document, "input");
    let disabled: Vec<bool> = inputs.iter().map(|&id| document.is_disabled(id)).collect();
    assert_eq!(disabled, [true, false, false, true]);
    assert!(document.is_read_only(inputs[1]));
    assert!(document.is_disabled(find(&document, "option")));
}

/// Form `form`'s data, as `name=value` strings (`name=@value` for a file).
fn data(document: &Document, form: NodeId, submitter: Option<NodeId>) -> Vec<String> {
    document
        .form_data(form, submitter)
        .into_iter()
        .map(|FormEntry { name, value, file }| {
            format!("{name}={}{value}", if file { "@" } else { "" })
        })
        .collect()
}

#[test]
fn form_data_lists_named_enabled_controls_in_order() {
    let document = Document::parse(
        "<form><input name=q value=spiders><input value=no-name>\
         <input type=checkbox name=a checked><input type=checkbox name=b>\
         <input type=checkbox name=c value=yes checked>\
         <input type=radio name=r value=1><input type=radio name=r value=2 checked>\
         <select name=s multiple><option selected>x<option value=y selected disabled>Y\
         <option value=z selected>Z</select>\
         <textarea name=t>two\nlines</textarea><input name=off disabled value=x>\
         <input type=hidden name=_charset_><input type=hidden name=h value=v>\
         <input type=file name=f><datalist><input name=d></datalist>\
         <input type=submit name=go value=Go><button name=other>Other</button></form>",
    );
    let form = find(&document, "form");
    assert_eq!(
        data(&document, form, None),
        [
            "q=spiders",
            "a=on",
            "c=yes",
            "r=2",
            "s=x",
            "s=z",
            "t=two\nlines",
            "_charset_=UTF-8",
            "h=v",
            "f=@"
        ]
    );
    let go = find_all(&document, "input")
        .into_iter()
        .find(|&id| {
            document
                .node(id)
                .as_element()
                .and_then(|e| e.attribute("name"))
                == Some("go")
        })
        .expect("go button");
    assert_eq!(
        data(&document, form, Some(go)).last().map(String::as_str),
        Some("go=Go"),
        "only the button that sends the form is sent"
    );
}

#[test]
fn image_buttons_send_a_position() {
    let document = Document::parse("<form><input type=image name=map><input type=image></form>");
    let form = find(&document, "form");
    let buttons = find_all(&document, "input");
    assert_eq!(
        data(&document, form, Some(buttons[0])),
        ["map.x=0", "map.y=0"]
    );
    assert_eq!(data(&document, form, Some(buttons[1])), ["x=0", "y=0"]);
}

#[test]
fn the_default_button_is_the_first_submit_button() {
    let document = Document::parse(
        "<form><button type=button>No</button><input type=reset>\
         <input type=submit value=First><button>Second</button></form><form><input></form>",
    );
    let forms = find_all(&document, "form");
    let inputs = find_all(&document, "input");
    assert_eq!(document.default_button(forms[0]), Some(inputs[1]));
    assert_eq!(document.default_button(forms[1]), None);
}
