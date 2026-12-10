// Custom elements: `customElements.define("my-widget", class extends
// HTMLElement {...})` makes every `<my-widget>` an object of that class,
// and tells it when it is put into the page (`connectedCallback`), taken
// out (`disconnectedCallback`) and when attributes it watches change
// (`attributeChangedCallback`).
// See https://html.spec.whatwg.org/multipage/custom-elements.html
//
// Elements are upgraded (given their class) when they are defined, made,
// put into a tree or copied. Those the parser makes are upgraded before
// the next script or event runs (see `catchUp`), where browsers upgrade
// each as it is made: scripts can't tell the difference, as none runs in
// between.
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js).
((internals) => {
    "use strict";
    const { native, hooks, wrap, idOf } = internals;

    // The definitions, by element name and by class.
    const definitions = new Map();
    const byConstructor = new Map();
    // Names defined for customized built-in elements (`{ extends: "button" }`),
    // which are accepted but never upgraded, as in Safari.
    const builtIns = new Map();
    // Promises from `whenDefined` for names not yet defined.
    const waiting = new Map();
    // Each element tried: "custom" once upgraded, "failed" if its
    // constructor threw.
    const states = new WeakMap();
    // Custom elements told they are connected, and not since told they
    // were disconnected.
    const connected = new Set();
    // The element being upgraded, which HTMLElement's constructor gives
    // back to the class's constructor (see `constructElement`).
    let upgrading = null;
    // How many nodes the document had when scripts last looked for
    // elements the parser made.
    let seen = 0;

    const DOMException = globalThis.DOMException;

    // Calls one of an element's callbacks, writing what it throws to the
    // console, as browsers do.
    const call = (element, callback, ...args) => {
        if (typeof callback !== "function") return;
        try {
            callback.apply(element, args);
        } catch (error) {
            internals.report(error);
        }
    };

    // The element's definition, if its name has one.
    const definitionOf = (element) => definitions.get(native.name(idOf(element)));

    // Gives `element` its class by running the class's constructor on it,
    // then tells it its attributes and, if it is in the page, that it is
    // connected.
    // See https://html.spec.whatwg.org/multipage/custom-elements.html#concept-upgrade-an-element
    const upgrade = (element) => {
        if (states.has(element)) return;
        const definition = definitionOf(element);
        if (!definition) return;
        states.set(element, "failed");
        const before = Object.getPrototypeOf(element);
        Object.setPrototypeOf(element, definition.constructor.prototype);
        upgrading = element;
        try {
            const result = Reflect.construct(definition.constructor, []);
            if (result !== element) {
                throw new TypeError("A custom element's constructor must call super() and return nothing else");
            }
        } catch (error) {
            upgrading = null;
            Object.setPrototypeOf(element, before);
            internals.report(error);
            return;
        }
        upgrading = null;
        states.set(element, "custom");
        native.setDefined(idOf(element));
        for (const name of definition.observed) {
            const value = element.getAttribute(name);
            if (value !== null) call(element, definition.attributeChangedCallback, name, null, value, null);
        }
        if (element.isConnected) {
            connected.add(element);
            call(element, definition.connectedCallback);
        }
    };

    // The elements with custom names in `node`'s subtree, in tree order.
    const within = (node) => native.customWithin(idOf(node)).map(wrap);

    // Upgrades what can be in `root`'s subtree, and tells those custom
    // elements in the page that aren't yet told that they are connected.
    const settle = (root) => {
        if (definitions.size === 0) return;
        for (const element of within(root)) {
            if (!states.has(element)) {
                upgrade(element);
            } else if (states.get(element) === "custom" && !connected.has(element) && element.isConnected) {
                connected.add(element);
                call(element, definitionOf(element).connectedCallback);
            }
        }
    };

    // HTMLElement's constructor: gives back the element being upgraded, or
    // makes a new one for `new MyWidget()`.
    // See https://html.spec.whatwg.org/multipage/dom.html#html-element-constructors
    internals.constructElement = (newTarget) => {
        const definition = byConstructor.get(newTarget);
        if (!definition) throw new TypeError("Illegal constructor");
        if (upgrading !== null) {
            const element = upgrading;
            upgrading = null;
            return element;
        }
        const element = internals.wrapAs(native.createElement(definition.name), newTarget.prototype);
        states.set(element, "custom");
        native.setDefined(idOf(element));
        return element;
    };

    // Elements the parser has made since scripts last looked: upgraded,
    // if they are in the page and defined. The browser calls this before
    // each script and event.
    internals.catchUp = () => {
        if (definitions.size === 0) return;
        const count = native.nodeCount();
        if (count === seen) return;
        const made = native.customFrom(seen);
        seen = count;
        for (const id of made) {
            const element = wrap(id);
            if (!states.has(element) && element.isConnected) upgrade(element);
        }
    };

    // Tells the tree's changes to custom elements.
    const inserted = hooks.inserted;
    hooks.inserted = (parent, node) => {
        inserted?.(parent, node);
        settle(node);
    };
    const childrenChanged = hooks.childrenChanged;
    hooks.childrenChanged = (element) => {
        childrenChanged?.(element);
        settle(element);
    };
    // A node taken out of its parent, even to go elsewhere in the page, is
    // disconnected; it is connected again when it is put in.
    hooks.removed = (nodes) => {
        if (connected.size === 0) return;
        for (const node of nodes) {
            for (const element of within(node)) {
                if (connected.delete(element)) call(element, definitionOf(element).disconnectedCallback);
            }
        }
    };
    hooks.cloned = (copy) => settle(copy);
    hooks.create = (name) => {
        const definition = definitions.get(name);
        return definition ? new definition.constructor() : undefined;
    };
    hooks.watches = (element, name) =>
        states.get(element) === "custom" && definitionOf(element).observed.has(name.toLowerCase());
    hooks.attributeSet = (element, name, oldValue, newValue) =>
        call(element, definitionOf(element).attributeChangedCallback, name, oldValue, newValue, null);

    // `customElements`.
    // See https://html.spec.whatwg.org/multipage/custom-elements.html#customelementregistry
    class CustomElementRegistry {
        constructor() { throw new TypeError("Illegal constructor"); }

        define(name, constructor, options = {}) {
            name = String(name);
            if (typeof constructor !== "function") {
                throw new TypeError("Failed to execute 'define': The provided value is not a constructor.");
            }
            if (!native.isCustomName(name)) {
                throw new DOMException(`"${name}" is not a valid custom element name`, "SyntaxError");
            }
            if (definitions.has(name) || builtIns.has(name)) {
                throw new DOMException(`the name "${name}" has already been used with this registry`, "NotSupportedError");
            }
            if (byConstructor.has(constructor)) {
                throw new DOMException("this constructor has already been used with this registry", "NotSupportedError");
            }
            const prototype = constructor.prototype;
            if (prototype === null || typeof prototype !== "object") {
                throw new TypeError("The constructor's prototype is not an object");
            }
            const callback = (key) => {
                const value = prototype[key];
                if (value !== undefined && typeof value !== "function") {
                    throw new TypeError(`The '${key}' property of the prototype is not a function`);
                }
                return value;
            };
            const definition = {
                name,
                constructor,
                connectedCallback: callback("connectedCallback"),
                disconnectedCallback: callback("disconnectedCallback"),
                adoptedCallback: callback("adoptedCallback"),
                attributeChangedCallback: callback("attributeChangedCallback"),
                observed: new Set(),
            };
            if (definition.attributeChangedCallback !== undefined) {
                const observed = constructor.observedAttributes;
                if (observed !== undefined) {
                    for (const attribute of observed) definition.observed.add(String(attribute));
                }
            }
            const extending = options !== null && typeof options === "object" ? options.extends : undefined;
            if (extending !== undefined) {
                if (native.isCustomName(String(extending))) {
                    throw new DOMException(`"${extending}" is a custom element name`, "NotSupportedError");
                }
                builtIns.set(name, definition);
            } else {
                // Elements the parser made for earlier definitions come first.
                internals.catchUp();
                definitions.set(name, definition);
                byConstructor.set(constructor, definition);
                // Those already in the page, in tree order.
                for (const element of within(document)) {
                    if (native.name(idOf(element)) === name) upgrade(element);
                }
                seen = native.nodeCount();
            }
            const promise = waiting.get(name);
            if (promise) {
                waiting.delete(name);
                promise.resolve(constructor);
            }
        }

        get(name) {
            const definition = definitions.get(String(name)) ?? builtIns.get(String(name));
            return definition?.constructor;
        }

        getName(constructor) {
            return byConstructor.get(constructor)?.name
                ?? [...builtIns.values()].find((definition) => definition.constructor === constructor)?.name
                ?? null;
        }

        whenDefined(name) {
            name = String(name);
            if (!native.isCustomName(name)) {
                return Promise.reject(new DOMException(`"${name}" is not a valid custom element name`, "SyntaxError"));
            }
            const definition = definitions.get(name) ?? builtIns.get(name);
            if (definition) return Promise.resolve(definition.constructor);
            let entry = waiting.get(name);
            if (!entry) {
                entry = {};
                entry.promise = new Promise((resolve) => { entry.resolve = resolve; });
                waiting.set(name, entry);
            }
            return entry.promise;
        }

        upgrade(root) {
            if (definitions.size === 0) return;
            for (const element of within(root)) upgrade(element);
        }
    }
    Object.defineProperty(CustomElementRegistry.prototype, Symbol.toStringTag, {
        value: "CustomElementRegistry", configurable: true,
    });
    const registry = Object.create(CustomElementRegistry.prototype);

    // What `attachInternals` gives a custom element, for form-associated
    // ones: their value, validity and custom states. Forms don't send
    // their values yet; ARIA properties set on it are kept but unused.
    // See https://html.spec.whatwg.org/multipage/custom-elements.html#the-elementinternals-interface
    const owners = new WeakMap();
    const attached = new WeakSet();
    class ElementInternals {
        constructor() { throw new TypeError("Illegal constructor"); }
        get shadowRoot() { return owners.get(this).element.shadowRoot ?? null; }
        get form() { return owners.get(this).element.closest("form"); }
        get labels() { return []; }
        get willValidate() { return true; }
        get validity() { return { ...owners.get(this).validity }; }
        get validationMessage() { return owners.get(this).message; }
        get states() { return owners.get(this).states; }
        setFormValue(value, state) {
            const owner = owners.get(this);
            owner.value = value;
            owner.state = state === undefined ? value : state;
        }
        setValidity(flags = {}, message = "") {
            const owner = owners.get(this);
            const validity = { valid: true };
            for (const key of ["valueMissing", "typeMismatch", "patternMismatch", "tooLong", "tooShort",
                "rangeUnderflow", "rangeOverflow", "stepMismatch", "badInput", "customError"]) {
                validity[key] = Boolean(flags[key]);
                if (validity[key]) validity.valid = false;
            }
            owner.validity = validity;
            owner.message = validity.valid ? "" : String(message);
        }
        checkValidity() {
            const owner = owners.get(this);
            if (owner.validity.valid) return true;
            owner.element.dispatchEvent(new Event("invalid", { cancelable: true }));
            return false;
        }
        reportValidity() { return this.checkValidity(); }
    }
    // The states `:state()` would match, which selectors don't yet know.
    class CustomStateSet extends Set {}

    const HTMLElement = globalThis.HTMLElement;
    Object.defineProperty(HTMLElement.prototype, "attachInternals", {
        configurable: true, writable: true,
        value() {
            if (!definitionOf(this) && upgrading !== this && states.get(this) !== "custom") {
                throw new DOMException("attachInternals is only for custom elements", "NotSupportedError");
            }
            if (attached.has(this)) {
                throw new DOMException("ElementInternals already attached", "NotSupportedError");
            }
            attached.add(this);
            const result = Object.create(ElementInternals.prototype);
            owners.set(result, {
                element: this,
                value: null,
                state: null,
                validity: { valid: true },
                message: "",
                states: new CustomStateSet(),
            });
            return result;
        },
    });

    for (const [name, value] of Object.entries({ CustomElementRegistry, ElementInternals, CustomStateSet })) {
        Object.defineProperty(globalThis, name, { value, writable: true, configurable: true });
    }
    Object.defineProperty(globalThis, "customElements", {
        get() { return registry; },
        configurable: true,
        enumerable: true,
    });
})
