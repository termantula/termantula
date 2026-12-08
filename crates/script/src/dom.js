// The DOM as scripts see it: `document`, and the classes of its nodes,
// built on the native functions in `__termantula_dom` (see dom.rs), which
// work on node ids. Each node has one object, so `a === b` works.
// See https://dom.spec.whatwg.org/
(() => {
    "use strict";
    const native = globalThis.__termantula_dom;
    delete globalThis.__termantula_dom;

    const ID = Symbol("node id");
    const objects = new Map();

    class DOMException extends Error {
        constructor(message = "", name = "Error") {
            super(message);
            this.name = name;
        }
    }

    const illegal = () => {
        throw new TypeError("Illegal constructor");
    };

    // The object for node `id`, or null.
    const wrap = (id) => {
        if (id === null || id === undefined) return null;
        let node = objects.get(id);
        if (node) return node;
        const type = native.nodeType(id);
        const prototype = type === 1 ? HTMLElement.prototype
            : type === 3 ? Text.prototype
            : type === 8 ? Comment.prototype
            : type === 9 ? Document.prototype
            : Node.prototype;
        node = Object.create(prototype);
        Object.defineProperty(node, ID, { value: id });
        objects.set(id, node);
        return node;
    };

    const idOf = (node) => {
        if (node === null || typeof node !== "object" || !(ID in node)) {
            throw new TypeError("parameter is not of type 'Node'");
        }
        return node[ID];
    };

    // Strings become text nodes, as `append` and `prepend` take them.
    const toNode = (value) =>
        value !== null && typeof value === "object" && ID in value
            ? value
            : wrap(native.createText(String(value)));

    const insert = (parent, child, before) => {
        const result = native.insertBefore(
            idOf(parent),
            idOf(child),
            before === null || before === undefined ? null : idOf(before),
        );
        if (result === 1) {
            throw new DOMException("The new child can't go there.", "HierarchyRequestError");
        }
        if (result === 2) {
            throw new DOMException(
                "The node to insert before is not a child of this node.",
                "NotFoundError",
            );
        }
        return child;
    };

    const query = (scope, selectors, all) => {
        const found = native.query(idOf(scope), String(selectors), all);
        if (found === null || found === undefined) {
            throw new DOMException(`'${selectors}' is not a valid selector.`, "SyntaxError");
        }
        return found.map(wrap);
    };

    // Elements inside `scope`, in document order, that `test` accepts.
    const descendants = (scope, test) => {
        const found = [];
        const stack = native.children(idOf(scope)).reverse();
        while (stack.length > 0) {
            const id = stack.pop();
            if (native.nodeType(id) === 1 && test(id)) found.push(wrap(id));
            stack.push(...native.children(id).reverse());
        }
        return found;
    };

    // The node `step` places along from `node` among its siblings.
    const sibling = (node, step) => {
        const parent = native.parent(node[ID]);
        if (parent === null || parent === undefined) return null;
        const siblings = native.children(parent);
        return wrap(siblings[siblings.indexOf(node[ID]) + step]);
    };

    // Events come later: for now, listeners are accepted and never called.
    class EventTarget {
        constructor() { illegal(); }
        addEventListener() {}
        removeEventListener() {}
        dispatchEvent() { return true; }
    }

    class Node extends EventTarget {
        get nodeType() { return native.nodeType(this[ID]); }
        get nodeName() {
            switch (this.nodeType) {
                case 1: return this.tagName;
                case 3: return "#text";
                case 8: return "#comment";
                case 9: return "#document";
                case 11: return "#document-fragment";
                default: return "";
            }
        }
        get ownerDocument() { return this.nodeType === 9 ? null : document; }
        get parentNode() { return wrap(native.parent(this[ID])); }
        get parentElement() {
            const parent = this.parentNode;
            return parent !== null && parent.nodeType === 1 ? parent : null;
        }
        get childNodes() { return native.children(this[ID]).map(wrap); }
        get firstChild() { return this.childNodes[0] ?? null; }
        get lastChild() { return this.childNodes.at(-1) ?? null; }
        get previousSibling() { return sibling(this, -1); }
        get nextSibling() { return sibling(this, 1); }
        get isConnected() {
            const root = native.root();
            for (let id = this[ID]; id !== null && id !== undefined; id = native.parent(id)) {
                if (id === root) return true;
            }
            return false;
        }
        get textContent() {
            const type = this.nodeType;
            return type === 9 || type === 10 ? null : native.textContent(this[ID]);
        }
        set textContent(value) {
            native.setTextContent(this[ID], value === null || value === undefined ? "" : String(value));
        }
        get nodeValue() {
            const type = this.nodeType;
            return type === 3 || type === 8 ? native.textContent(this[ID]) : null;
        }
        set nodeValue(value) {
            const type = this.nodeType;
            if (type === 3 || type === 8) this.textContent = value;
        }
        hasChildNodes() { return native.children(this[ID]).length > 0; }
        contains(other) {
            if (other === null || other === undefined) return false;
            for (let id = idOf(other); id !== null && id !== undefined; id = native.parent(id)) {
                if (id === this[ID]) return true;
            }
            return false;
        }
        appendChild(child) { return insert(this, child, null); }
        insertBefore(child, before) { return insert(this, child, before); }
        removeChild(child) {
            if (native.parent(idOf(child)) !== this[ID]) {
                throw new DOMException("The node is not a child of this node.", "NotFoundError");
            }
            native.detach(child[ID]);
            return child;
        }
        replaceChild(child, old) {
            insert(this, child, old);
            return this.removeChild(old);
        }
        // From ChildNode and ParentNode.
        remove() { native.detach(this[ID]); }
        append(...nodes) { for (const node of nodes) insert(this, toNode(node), null); }
        prepend(...nodes) {
            const first = this.firstChild;
            for (const node of nodes) insert(this, toNode(node), first);
        }
        before(...nodes) {
            const parent = this.parentNode;
            if (parent !== null) for (const node of nodes) insert(parent, toNode(node), this);
        }
        after(...nodes) {
            const parent = this.parentNode;
            const next = this.nextSibling;
            if (parent !== null) for (const node of nodes) insert(parent, toNode(node), next);
        }
        replaceWith(...nodes) {
            const parent = this.parentNode;
            if (parent === null) return;
            const next = this.nextSibling;
            this.remove();
            for (const node of nodes) insert(parent, toNode(node), next);
        }
        get children() { return this.childNodes.filter((node) => node.nodeType === 1); }
        get firstElementChild() { return this.children[0] ?? null; }
        get lastElementChild() { return this.children.at(-1) ?? null; }
        get childElementCount() { return this.children.length; }
        querySelector(selectors) { return query(this, selectors, false)[0] ?? null; }
        querySelectorAll(selectors) { return query(this, selectors, true); }
        getElementsByTagName(name) {
            const wanted = String(name).toLowerCase();
            return descendants(this, (id) => wanted === "*" || native.name(id) === wanted);
        }
        getElementsByClassName(names) {
            const wanted = String(names).split(/\s+/).filter((name) => name !== "");
            return descendants(this, (id) => {
                const classes = (native.getAttribute(id, "class") ?? "").split(/\s+/);
                return wanted.length > 0 && wanted.every((name) => classes.includes(name));
            });
        }
    }

    // The words of an element's `class` attribute, as `classList`.
    // See https://dom.spec.whatwg.org/#interface-domtokenlist
    class DOMTokenList {
        #element;
        constructor(element) { this.#element = element; }
        #tokens() {
            return (this.#element.getAttribute("class") ?? "").split(/\s+/).filter((t) => t !== "");
        }
        #set(tokens) { this.#element.setAttribute("class", [...new Set(tokens)].join(" ")); }
        get length() { return this.#tokens().length; }
        get value() { return this.#element.getAttribute("class") ?? ""; }
        set value(value) { this.#element.setAttribute("class", String(value)); }
        item(index) { return this.#tokens()[index] ?? null; }
        contains(token) { return this.#tokens().includes(String(token)); }
        add(...tokens) { this.#set([...this.#tokens(), ...tokens.map(String)]); }
        remove(...tokens) {
            const gone = tokens.map(String);
            this.#set(this.#tokens().filter((token) => !gone.includes(token)));
        }
        toggle(token, force) {
            token = String(token);
            const on = force === undefined ? !this.contains(token) : Boolean(force);
            if (on) this.add(token); else this.remove(token);
            return on;
        }
        replace(old, token) {
            if (!this.contains(old)) return false;
            this.#set(this.#tokens().map((t) => (t === String(old) ? String(token) : t)));
            return true;
        }
        toString() { return this.value; }
        [Symbol.iterator]() { return this.#tokens()[Symbol.iterator](); }
    }

    // An element's `style` attribute as properties: `style.display = "none"`
    // or `style.setProperty("color", "red")`.
    const camelToDashes = (name) => name.replace(/[A-Z]/g, (letter) => "-" + letter.toLowerCase());
    const declarations = (element) => {
        const map = new Map();
        for (const part of (element.getAttribute("style") ?? "").split(";")) {
            const colon = part.indexOf(":");
            if (colon < 0) continue;
            const name = part.slice(0, colon).trim().toLowerCase();
            if (name !== "") map.set(name, part.slice(colon + 1).trim());
        }
        return map;
    };
    const writeDeclarations = (element, map) => {
        const text = [...map].map(([name, value]) => `${name}: ${value}`).join("; ");
        if (text === "") element.removeAttribute("style");
        else element.setAttribute("style", text);
    };
    const styleOf = (element) => {
        const methods = {
            getPropertyValue: (name) => declarations(element).get(String(name).toLowerCase()) ?? "",
            setProperty: (name, value) => {
                const map = declarations(element);
                name = String(name).toLowerCase();
                if (value === null || value === undefined || value === "") map.delete(name);
                else map.set(name, String(value));
                writeDeclarations(element, map);
            },
            removeProperty: (name) => {
                const map = declarations(element);
                const old = map.get(String(name).toLowerCase()) ?? "";
                map.delete(String(name).toLowerCase());
                writeDeclarations(element, map);
                return old;
            },
        };
        return new Proxy(methods, {
            get(target, key) {
                if (typeof key !== "string") return undefined;
                if (key in target) return target[key];
                if (key === "cssText") return element.getAttribute("style") ?? "";
                return target.getPropertyValue(camelToDashes(key));
            },
            set(target, key, value) {
                if (typeof key !== "string") return false;
                if (key === "cssText") element.setAttribute("style", String(value));
                else target.setProperty(camelToDashes(key), value);
                return true;
            },
        });
    };

    class Element extends Node {
        get tagName() {
            const name = native.name(this[ID]) ?? "";
            return native.isHtml(this[ID]) ? name.toUpperCase() : name;
        }
        get localName() { return native.name(this[ID]); }
        get id() { return this.getAttribute("id") ?? ""; }
        set id(value) { this.setAttribute("id", value); }
        get className() { return this.getAttribute("class") ?? ""; }
        set className(value) { this.setAttribute("class", value); }
        get classList() { return new DOMTokenList(this); }
        get style() { return styleOf(this); }
        get hidden() { return this.hasAttribute("hidden"); }
        set hidden(value) { this.toggleAttribute("hidden", Boolean(value)); }
        get innerText() { return this.textContent; }
        set innerText(value) { this.textContent = value; }
        getAttribute(name) { return native.getAttribute(this[ID], String(name)) ?? null; }
        setAttribute(name, value) { native.setAttribute(this[ID], String(name), String(value)); }
        removeAttribute(name) { native.removeAttribute(this[ID], String(name)); }
        hasAttribute(name) { return this.getAttribute(name) !== null; }
        toggleAttribute(name, force) {
            const on = force === undefined ? !this.hasAttribute(name) : Boolean(force);
            if (on) {
                if (!this.hasAttribute(name)) this.setAttribute(name, "");
            } else {
                this.removeAttribute(name);
            }
            return on;
        }
        getAttributeNames() { return native.attributeNames(this[ID]); }
        matches(selectors) {
            const result = native.matches(this[ID], String(selectors));
            if (result === null || result === undefined) {
                throw new DOMException(`'${selectors}' is not a valid selector.`, "SyntaxError");
            }
            return result;
        }
        closest(selectors) {
            for (let node = this; node !== null; node = node.parentElement) {
                if (node.matches(selectors)) return node;
            }
            return null;
        }
    }
    class HTMLElement extends Element {}

    class CharacterData extends Node {
        get data() { return this.textContent; }
        set data(value) { this.textContent = value; }
        get length() { return this.data.length; }
    }
    class Text extends CharacterData {}
    class Comment extends CharacterData {}

    class Document extends Node {
        get documentElement() { return this.firstElementChild; }
        get head() {
            return this.documentElement?.children.find((node) => node.localName === "head") ?? null;
        }
        get body() {
            return this.documentElement?.children.find((node) => node.localName === "body") ?? null;
        }
        get title() {
            const title = this.querySelector("title");
            return title === null ? "" : title.textContent.replace(/\s+/g, " ").trim();
        }
        set title(value) {
            let title = this.querySelector("title");
            if (title === null) {
                const head = this.head;
                if (head === null) return;
                title = head.appendChild(this.createElement("title"));
            }
            title.textContent = value;
        }
        get readyState() { return "complete"; }
        get defaultView() { return globalThis; }
        getElementById(id) {
            return wrap(native.elementById(String(id)));
        }
        createElement(name) { return wrap(native.createElement(String(name))); }
        createTextNode(text) { return wrap(native.createText(String(text))); }
    }

    Object.assign(globalThis, {
        EventTarget, Node, Element, HTMLElement, CharacterData, Text, Comment, Document,
        DOMTokenList, DOMException,
    });
    globalThis.document = wrap(native.root());
})();
