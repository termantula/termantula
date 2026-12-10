// Form controls as scripts see them: HTMLInputElement and its kin, with
// their `value`, `checked` and `selected`, which the browser keeps apart
// from their attributes, what clicking a checkbox or radio button does,
// and sending and resetting forms.
// See https://html.spec.whatwg.org/multipage/forms.html
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js).
((internals) => {
    "use strict";
    const { native, wrap, idOf, dispatch, trusted, elementClasses } = internals;
    const { HTMLElement, Event, UIEvent, DOMException } = globalThis;

    class InputEvent extends UIEvent {
        #init;
        constructor(type, init = {}) {
            super(type, init);
            this.#init = init ?? {};
        }
        get data() { return this.#init.data ?? null; }
        get inputType() { return String(this.#init.inputType ?? ""); }
        get isComposing() { return false; }
    }

    // Properties that are attributes by another name: `input.name` is its
    // `name` attribute, and `input.disabled` whether it has `disabled`
    // (see elements.js).
    const { reflect, reflectBoolean } = internals;
    const formOf = (element) => wrap(native.formOwner(idOf(element)));

    // See https://html.spec.whatwg.org/multipage/input.html#attr-input-type
    const INPUT_TYPES = new Set([
        "hidden", "text", "search", "tel", "url", "email", "password", "date", "month",
        "week", "time", "datetime-local", "number", "range", "color", "checkbox", "radio",
        "file", "submit", "image", "reset", "button",
    ]);
    // Types whose value is what was typed, not their `value` attribute.
    const NOT_TYPED = new Set([
        "checkbox", "radio", "hidden", "submit", "image", "reset", "button", "file",
    ]);

    class HTMLInputElement extends HTMLElement {
        get type() {
            const type = (this.getAttribute("type") ?? "").trim().toLowerCase();
            return INPUT_TYPES.has(type) ? type : "text";
        }
        set type(value) { this.setAttribute("type", String(value)); }
        // See https://html.spec.whatwg.org/multipage/input.html#dom-input-value
        get value() {
            const type = this.type;
            if (!NOT_TYPED.has(type)) return native.value(idOf(this));
            if (type === "checkbox" || type === "radio") return this.getAttribute("value") ?? "on";
            if (type === "file") return "";
            return this.getAttribute("value") ?? "";
        }
        set value(value) {
            const text = value === null ? "" : String(value);
            const type = this.type;
            if (!NOT_TYPED.has(type)) native.setValue(idOf(this), text);
            else if (type !== "file") this.setAttribute("value", text);
        }
        get defaultValue() { return this.getAttribute("value") ?? ""; }
        set defaultValue(value) { this.setAttribute("value", String(value)); }
        get checked() { return native.checked(idOf(this)); }
        set checked(value) { native.setChecked(idOf(this), Boolean(value)); }
        get defaultChecked() { return this.hasAttribute("checked"); }
        set defaultChecked(value) { this.toggleAttribute("checked", Boolean(value)); }
        get form() { return formOf(this); }
        select() {}
        setSelectionRange() {}
        checkValidity() { return true; }
        reportValidity() { return true; }
        setCustomValidity() {}
    }
    reflect(HTMLInputElement.prototype, [
        "name", "placeholder", "min", "max", "step", "pattern", "autocomplete", "accept", "alt",
    ]);
    reflectBoolean(HTMLInputElement.prototype, [
        "disabled", "required", "readOnly", "multiple", "autofocus",
    ]);

    class HTMLTextAreaElement extends HTMLElement {
        get type() { return "textarea"; }
        get value() { return native.value(idOf(this)); }
        set value(value) { native.setValue(idOf(this), value === null ? "" : String(value)); }
        get defaultValue() { return this.textContent; }
        set defaultValue(value) { this.textContent = value; }
        get form() { return formOf(this); }
        select() {}
        setSelectionRange() {}
        checkValidity() { return true; }
        reportValidity() { return true; }
        setCustomValidity() {}
    }
    reflect(HTMLTextAreaElement.prototype, ["name", "placeholder", "autocomplete"]);
    reflectBoolean(HTMLTextAreaElement.prototype, ["disabled", "required", "readOnly", "autofocus"]);

    class HTMLSelectElement extends HTMLElement {
        get type() { return this.multiple ? "select-multiple" : "select-one"; }
        get options() { return native.options(idOf(this)).map(wrap); }
        get length() { return this.options.length; }
        get selectedOptions() { return this.options.filter((option) => option.selected); }
        get selectedIndex() { return this.options.findIndex((option) => option.selected); }
        set selectedIndex(value) {
            const options = this.options;
            const chosen = options[Number(value)];
            if (chosen) chosen.selected = true;
            else for (const option of options) option.selected = false;
        }
        get value() { return this.selectedOptions[0]?.value ?? ""; }
        set value(value) {
            const options = this.options;
            const chosen = options.find((option) => option.value === String(value));
            if (chosen) chosen.selected = true;
            else for (const option of options) option.selected = false;
        }
        get form() { return formOf(this); }
        item(index) { return this.options[Number(index)] ?? null; }
        add(option, before = null) {
            const reference = typeof before === "number" ? this.options[before] ?? null : before;
            if (reference === null) this.appendChild(option);
            else reference.parentNode.insertBefore(option, reference);
        }
        // `select.remove(i)` removes an option; `select.remove()` the select.
        remove(...index) {
            if (index.length === 0) return super.remove();
            this.options[Number(index[0])]?.remove();
        }
        checkValidity() { return true; }
        reportValidity() { return true; }
        setCustomValidity() {}
    }
    reflect(HTMLSelectElement.prototype, ["name", "autocomplete"]);
    reflectBoolean(HTMLSelectElement.prototype, ["disabled", "required", "multiple", "autofocus"]);

    class HTMLOptionElement extends HTMLElement {
        get text() { return this.textContent.split(/\s+/).filter(Boolean).join(" "); }
        set text(value) { this.textContent = value; }
        get value() { return this.getAttribute("value") ?? this.text; }
        set value(value) { this.setAttribute("value", String(value)); }
        get label() { return this.getAttribute("label") || this.text; }
        set label(value) { this.setAttribute("label", String(value)); }
        get selected() { return native.optionSelected(idOf(this)); }
        set selected(value) { native.setOptionSelected(idOf(this), Boolean(value)); }
        get defaultSelected() { return this.hasAttribute("selected"); }
        set defaultSelected(value) { this.toggleAttribute("selected", Boolean(value)); }
        get index() {
            const select = this.closest("select");
            return select === null ? 0 : select.options.indexOf(this);
        }
        get form() { return this.closest("select")?.form ?? null; }
    }
    reflectBoolean(HTMLOptionElement.prototype, ["disabled"]);

    // `new Option(text, value, defaultSelected, selected)`: an `<option>`.
    // See https://html.spec.whatwg.org/multipage/form-elements.html#dom-option
    function Option(text = "", value, defaultSelected = false, selected = false) {
        if (new.target === undefined) throw new TypeError("Option must be called with new");
        const option = document.createElement("option");
        if (String(text) !== "") option.textContent = String(text);
        if (value !== undefined) option.setAttribute("value", String(value));
        if (defaultSelected) option.setAttribute("selected", "");
        if (selected) option.selected = true;
        return option;
    }
    Option.prototype = HTMLOptionElement.prototype;
    globalThis.Option = Option;

    class HTMLButtonElement extends HTMLElement {
        get type() {
            const type = (this.getAttribute("type") ?? "").trim().toLowerCase();
            return type === "reset" || type === "button" ? type : "submit";
        }
        set type(value) { this.setAttribute("type", String(value)); }
        get form() { return formOf(this); }
    }
    reflect(HTMLButtonElement.prototype, ["name", "value"]);
    reflectBoolean(HTMLButtonElement.prototype, ["disabled", "autofocus"]);

    // The event a form's `submit` listeners hear, with the button that sent
    // it. See https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#the-submitevent-interface
    class SubmitEvent extends Event {
        #submitter;
        constructor(type, init = {}) {
            super(type, init);
            this.#submitter = init?.submitter ?? null;
        }
        get submitter() { return this.#submitter; }
    }

    class HTMLFormElement extends HTMLElement {
        get elements() { return native.formControls(idOf(this)).map(wrap); }
        get length() { return this.elements.length; }
        get method() {
            const method = (this.getAttribute("method") ?? "").trim().toLowerCase();
            return method === "post" || method === "dialog" ? method : "get";
        }
        set method(value) { this.setAttribute("method", String(value)); }
        checkValidity() { return validate(this, false); }
        reportValidity() { return validate(this, true); }
        // Sends the form at once: no `submit` event, and its controls are
        // not checked.
        submit() { native.submitForm(idOf(this), null); }
        // Sends the form as a click on `submitter` (a submit button in it)
        // would, or as Enter in a field would if there is none.
        requestSubmit(submitter = null) {
            if (submitter !== null) {
                if (!(submitter instanceof HTMLElement)
                    || native.buttonKind(idOf(submitter)) !== "submit") {
                    throw new TypeError("requestSubmit: not a submit button");
                }
                if (submitter.form !== this) {
                    throw new DOMException("The button is not in this form.", "NotFoundError");
                }
            }
            requestSubmit(this, submitter);
        }
        reset() { reset(this); }
    }
    reflect(HTMLFormElement.prototype, ["name", "action", "target", "enctype"]);
    reflectBoolean(HTMLFormElement.prototype, ["noValidate"]);

    for (const [name, element] of [
        ["input", HTMLInputElement], ["textarea", HTMLTextAreaElement],
        ["select", HTMLSelectElement], ["option", HTMLOptionElement],
        ["button", HTMLButtonElement], ["form", HTMLFormElement],
    ]) {
        elementClasses.set(name, element);
    }
    Object.assign(globalThis, {
        InputEvent, SubmitEvent, HTMLInputElement, HTMLTextAreaElement, HTMLSelectElement,
        HTMLOptionElement, HTMLButtonElement, HTMLFormElement,
    });

    // `input` then `change` at `target`, as when you have changed a field.
    const changed = (target) => {
        dispatch(target, trusted(new InputEvent("input", { bubbles: true, composed: true })));
        dispatch(target, trusted(new Event("change", { bubbles: true })));
    };

    // Whether `form`'s controls are all valid. Fires `invalid` at each
    // that isn't; if `report`, the browser then points out the first whose
    // event no listener cancelled (pages cancel it to show their own
    // message, or to test what the browser supports).
    // See https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#interactively-validate-the-constraints
    const validate = (form, report) => {
        const invalid = native.missingRequired(idOf(form));
        let unhandled = null;
        for (const id of invalid) {
            const shown = dispatch(wrap(id), trusted(new Event("invalid", { cancelable: true })));
            if (shown && unhandled === null) unhandled = id;
        }
        if (report && unhandled !== null) native.reportInvalid(unhandled);
        return invalid.length === 0;
    };

    // The forms whose `submit` listeners are running, which can't be sent
    // again until they have finished.
    const submitting = new Set();

    // Sends `form`, by `submitter` if a button sends it: checks its
    // controls (unless it says not to), fires `submit`, and if no listener
    // cancels that, asks the browser to send it.
    // See https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#form-submission-algorithm
    const requestSubmit = (form, submitter) => {
        const id = idOf(form);
        if (submitting.has(id)) return;
        const novalidate = form.hasAttribute("novalidate")
            || (submitter !== null && submitter.hasAttribute("formnovalidate"));
        if (!novalidate && !validate(form, true)) return;
        submitting.add(id);
        let go_on;
        try {
            go_on = dispatch(form, trusted(new SubmitEvent("submit", {
                bubbles: true, cancelable: true, submitter,
            })));
        } finally {
            submitting.delete(id);
        }
        if (go_on) native.submitForm(id, submitter === null ? null : idOf(submitter));
    };

    // Resets `form`, unless a `reset` listener cancels it.
    // See https://html.spec.whatwg.org/multipage/forms.html#concept-form-reset
    const reset = (form) => {
        const event = trusted(new Event("reset", { bubbles: true, cancelable: true }));
        if (dispatch(form, event)) native.resetForm(idOf(form));
    };

    // A click, then what it does if no listener cancels it: a submit
    // button sends its form, and a reset button resets it.
    // See https://html.spec.whatwg.org/multipage/form-elements.html#the-button-element:activation-behaviour
    internals.activate = (target, event) => {
        const type = target instanceof HTMLInputElement ? target.type : null;
        if (type === "checkbox" || type === "radio") {
            return activateCheckable(target, event, type === "radio");
        }
        if (!dispatch(target, event)) return false;
        const kind = native.buttonKind(idOf(target));
        const form = kind === "" ? null : target.form;
        if (form != null) {
            if (kind === "submit") requestSubmit(form, target);
            else reset(form);
        }
        return true;
    };

    // A click on a checkbox or radio button checks it before the click's
    // listeners hear of it, and puts it back if they cancel the click;
    // otherwise `input` and `change` follow.
    // See https://html.spec.whatwg.org/multipage/input.html#the-input-element:legacy-pre-activation-behavior
    const activateCheckable = (target, event, radio) => {
        const before = radio
            ? native.radioGroup(idOf(target)).map(wrap).find((other) => other.checked) ?? null
            : target.checked;
        target.checked = radio ? true : !target.checked;
        if (!dispatch(target, event)) {
            if (!radio) target.checked = before;
            else if (before !== null) before.checked = true;
            else target.checked = false;
            return false;
        }
        if (!radio || before !== target) changed(target);
        return true;
    };

    // You have changed field `id` (typed in it, chosen an option): `input`
    // and `change`.
    internals.changed = (id) => {
        const target = wrap(id);
        if (target !== null) changed(target);
    };

    // You pressed Enter in a field of form `id`, which has no submit
    // button to press.
    internals.requestSubmit = (id) => {
        const form = wrap(id);
        if (form instanceof HTMLFormElement) requestSubmit(form, null);
    };
})
