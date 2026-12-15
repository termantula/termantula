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
    // What other parts of the browser want to hear of changes to the tree,
    // set by them (see elements.js, which runs scripts put into the page):
    // `inserted(parent, child)`, `childrenChanged(element)` and
    // `attributeChanged(element, name)`; and, only while it is wanted (by
    // mutation observers, see observe.js), `mutated(type, target, record)`
    // for each change, with what a `MutationRecord` says about it. For
    // custom elements (see custom.js): `removed(nodes)` after nodes are
    // taken out of their parents; `create(name)`, which may make a defined
    // custom element for `createElement`; `cloned(node)` after a copy is
    // made; and `watches(element, name)` saying whether to call
    // `attributeSet(element, name, oldValue, newValue)` after an
    // attribute changes.
    const hooks = {};

    // Takes `node` out of the tree, telling `hooks.mutated`.
    const detach = (node) => {
        const parent = hooks.mutated ? node.parentNode : null;
        if (parent === null) {
            native.detach(node[ID]);
            hooks.removed?.([node]);
            return;
        }
        const previousSibling = node.previousSibling;
        const nextSibling = node.nextSibling;
        native.detach(node[ID]);
        hooks.mutated?.("childList", parent, {
            removedNodes: [node], previousSibling, nextSibling,
        });
        hooks.removed?.([node]);
    };

    // Replaces what is in `node` by doing `change`, telling
    // `hooks.mutated` what went and what came.
    const replaceChildren = (node, change) => {
        if (!hooks.mutated) {
            const before = hooks.removed ? native.children(node[ID]) : null;
            change();
            if (before !== null && before.length > 0) hooks.removed(before.map(wrap));
            return;
        }
        const removedNodes = node.childNodes;
        change();
        const addedNodes = node.childNodes;
        if (removedNodes.length > 0 || addedNodes.length > 0) {
            hooks.mutated?.("childList", node, {
                addedNodes, removedNodes, previousSibling: null, nextSibling: null,
            });
        }
        if (removedNodes.length > 0) hooks.removed?.(removedNodes);
    };
    // The classes of particular HTML elements, by tag name, such as
    // HTMLInputElement for "input" (see forms.js). Others are HTMLElement,
    // except SVGElement for those in SVG.
    const elementClasses = new Map();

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
        const prototype = type === 1
            ? (native.isHtml(id) ? elementClasses.get(native.name(id)) ?? HTMLElement
                : native.isSvg(id) ? SVGElement
                : HTMLElement).prototype
            : type === 3 ? Text.prototype
            : type === 8 ? Comment.prototype
            : type === 9 ? Document.prototype
            : type === 10 ? DocumentType.prototype
            : type === 11 ? (native.shadowInfo(id) ? ShadowRoot : DocumentFragment).prototype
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

    // Where `insertAdjacent...` on `element` puts nodes for `position`
    // (`beforeBegin`, `afterBegin`, `beforeEnd` or `afterEnd`, in any
    // case): the node `into` and the child to go `before`, and whether that
    // is `outside` the element. `null` if it is outside and the element has
    // no parent. See https://dom.spec.whatwg.org/#insert-adjacent
    const adjacent = (element, position) => {
        const where = String(position).toLowerCase();
        const outside = where === "beforebegin" || where === "afterend";
        if (!outside && where !== "afterbegin" && where !== "beforeend") {
            throw new DOMException(
                `'${position}' is not one of 'beforeBegin', 'afterBegin', 'beforeEnd', or 'afterEnd'.`,
                "SyntaxError",
            );
        }
        const parent = element.parentNode;
        if (outside && parent === null) return null;
        const [into, before] = where === "beforebegin" ? [parent, element]
            : where === "afterbegin" ? [element, element.firstChild]
            : where === "beforeend" ? [element, null]
            : [parent, element.nextSibling];
        return { into, before, outside };
    };

    const insert = (parent, child, before) => {
        // A fragment's nodes go in instead of it, so they are what was
        // inserted.
        const inserted = child.nodeType === 11 ? child.childNodes : [child];
        // Where it was, for mutation observers: it moves from there.
        let from = null;
        const moved = hooks.removed && child.nodeType !== 11 && native.parent(child[ID]) !== null
            && native.parent(child[ID]) !== undefined;
        if (hooks.mutated && child.nodeType !== 11 && child.parentNode !== null) {
            from = {
                parent: child.parentNode,
                previousSibling: child.previousSibling,
                nextSibling: child.nextSibling,
            };
        }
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
        if (hooks.mutated && inserted.length > 0) {
            if (from !== null) {
                hooks.mutated("childList", from.parent, {
                    removedNodes: [child],
                    previousSibling: from.previousSibling,
                    nextSibling: from.nextSibling,
                });
            }
            hooks.mutated?.("childList", parent, {
                addedNodes: inserted,
                previousSibling: inserted[0].previousSibling,
                nextSibling: inserted.at(-1).nextSibling,
            });
        }
        if (moved) hooks.removed([child]);
        for (const node of inserted) hooks.inserted?.(parent, node);
        return child;
    };

    // The nodes `html` makes, parsed as it would be inside `context`: as
    // in a <body> if that is the <html> element, or not an element.
    // See https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#dom-element-insertadjacenthtml
    const parseFragment = (context, html) => {
        let id = idOf(context);
        if (native.nodeType(id) === 1 && native.isHtml(id) && native.name(id) === "html") {
            id = native.createElement("body");
        }
        const fragment = native.parseFragment(id, html);
        return fragment === null || fragment === undefined ? [] : native.children(fragment).map(wrap);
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

    // Events. See https://dom.spec.whatwg.org/#events
    //
    // What is private to an event (its target, whether it was cancelled...)
    // is kept here, keyed by the event, so dispatch can change it and
    // scripts can only read it.
    const eventState = new WeakMap();
    // Each target's listeners: a Map of event type to a list of entries.
    const listenerLists = new WeakMap();
    // Each target's `onclick`-style handlers set by scripts: a Map of
    // event type to a function or null.
    const handlerValues = new WeakMap();

    const NONE = 0, CAPTURING_PHASE = 1, AT_TARGET = 2, BUBBLING_PHASE = 3;

    class Event {
        constructor(type, init = {}) {
            if (arguments.length === 0) {
                throw new TypeError("Event needs a type");
            }
            eventState.set(this, {
                type: String(type),
                bubbles: Boolean(init?.bubbles),
                cancelable: Boolean(init?.cancelable),
                composed: Boolean(init?.composed),
                trusted: false,
                target: null,
                currentTarget: null,
                phase: NONE,
                path: [],
                canceled: false,
                passive: false,
                stop: false,
                stopNow: false,
                dispatching: false,
                timeStamp: Date.now(),
            });
        }
        get type() { return eventState.get(this).type; }
        get bubbles() { return eventState.get(this).bubbles; }
        get cancelable() { return eventState.get(this).cancelable; }
        get composed() { return eventState.get(this).composed; }
        get isTrusted() { return eventState.get(this).trusted; }
        get target() { return eventState.get(this).target; }
        get srcElement() { return this.target; }
        get currentTarget() { return eventState.get(this).currentTarget; }
        get eventPhase() { return eventState.get(this).phase; }
        get defaultPrevented() { return eventState.get(this).canceled; }
        get returnValue() { return !this.defaultPrevented; }
        set returnValue(value) { if (!value) this.preventDefault(); }
        get cancelBubble() { return eventState.get(this).stop; }
        set cancelBubble(value) { if (value) this.stopPropagation(); }
        get timeStamp() { return eventState.get(this).timeStamp; }
        composedPath() {
            const state = eventState.get(this);
            return state.dispatching ? [...state.path] : [];
        }
        preventDefault() {
            const state = eventState.get(this);
            if (state.cancelable && !state.passive) state.canceled = true;
        }
        stopPropagation() { eventState.get(this).stop = true; }
        stopImmediatePropagation() {
            const state = eventState.get(this);
            state.stop = true;
            state.stopNow = true;
        }
    }
    Object.assign(Event, { NONE, CAPTURING_PHASE, AT_TARGET, BUBBLING_PHASE });

    class CustomEvent extends Event {
        #detail;
        constructor(type, init = {}) {
            super(type, init);
            this.#detail = init?.detail ?? null;
        }
        get detail() { return this.#detail; }
    }

    class UIEvent extends Event {
        #detail;
        constructor(type, init = {}) {
            super(type, init);
            this.#detail = Number(init?.detail ?? 0);
        }
        get detail() { return this.#detail; }
        get view() { return globalThis; }
    }

    class MouseEvent extends UIEvent {
        #init;
        constructor(type, init = {}) {
            super(type, init);
            this.#init = init ?? {};
        }
        get button() { return Number(this.#init.button ?? 0); }
        get buttons() { return Number(this.#init.buttons ?? 0); }
        get clientX() { return Number(this.#init.clientX ?? 0); }
        get clientY() { return Number(this.#init.clientY ?? 0); }
        get screenX() { return Number(this.#init.screenX ?? 0); }
        get screenY() { return Number(this.#init.screenY ?? 0); }
        get pageX() { return this.clientX; }
        get pageY() { return this.clientY; }
        get offsetX() { return 0; }
        get offsetY() { return 0; }
        get ctrlKey() { return Boolean(this.#init.ctrlKey); }
        get shiftKey() { return Boolean(this.#init.shiftKey); }
        get altKey() { return Boolean(this.#init.altKey); }
        get metaKey() { return Boolean(this.#init.metaKey); }
        get relatedTarget() { return this.#init.relatedTarget ?? null; }
        getModifierState() { return false; }
    }

    // `capture` from addEventListener's third argument, which can be a
    // boolean or an object.
    const captureOf = (options) =>
        typeof options === "object" && options !== null ? Boolean(options.capture) : Boolean(options);

    const listenersFor = (target, type) => {
        let lists = listenerLists.get(target);
        if (!lists) {
            lists = new Map();
            listenerLists.set(target, lists);
        }
        let list = lists.get(type);
        if (!list) {
            list = [];
            lists.set(type, list);
        }
        return list;
    };

    class EventTarget {
        addEventListener(type, callback, options) {
            if (callback === null || callback === undefined) return;
            const target = this ?? globalThis;
            const list = listenersFor(target, String(type));
            const capture = captureOf(options);
            if (list.some((entry) => entry.callback === callback && entry.capture === capture)) {
                return;
            }
            const object = typeof options === "object" && options !== null ? options : {};
            const entry = {
                callback,
                capture,
                once: Boolean(object.once),
                passive: Boolean(object.passive),
                removed: false,
            };
            if (object.signal?.aborted) return;
            object.signal?.addEventListener?.("abort", () => remove(target, String(type), entry));
            list.push(entry);
        }
        removeEventListener(type, callback, options) {
            const target = this ?? globalThis;
            const capture = captureOf(options);
            const list = listenerLists.get(target)?.get(String(type)) ?? [];
            const entry = list.find((entry) => entry.callback === callback && entry.capture === capture);
            if (entry) remove(target, String(type), entry);
        }
        dispatchEvent(event) {
            if (!eventState.has(event)) {
                throw new TypeError("parameter is not of type 'Event'");
            }
            if (eventState.get(event).dispatching) {
                throw new DOMException("The event is already being dispatched.", "InvalidStateError");
            }
            return dispatch(this ?? globalThis, event);
        }
    }

    const remove = (target, type, entry) => {
        entry.removed = true;
        const list = listenerLists.get(target)?.get(type);
        if (list) list.splice(list.indexOf(entry), 1);
    };

    // The object after `target` on an event's path: a node's parent, then
    // the document, then the window, except for `load`, which stops at
    // the document. See https://dom.spec.whatwg.org/#get-the-parent
    const parentOf = (target, event) => {
        if (target === globalThis) return null;
        if (!(target instanceof Node)) return null;
        if (target.nodeType === 9) return event.type === "load" ? null : globalThis;
        return target.parentNode;
    };

    // Runs `event` through its path from `target`: capturing down to it,
    // then at it, then bubbling back up if it bubbles. Returns false if a
    // listener cancelled it. See https://dom.spec.whatwg.org/#concept-event-dispatch
    const dispatch = (target, event) => {
        const state = eventState.get(event);
        state.dispatching = true;
        state.target = target;
        const path = [];
        for (let item = target; item !== null && path.length < 10000; item = parentOf(item, event)) {
            path.push(item);
        }
        state.path = path;
        for (let i = path.length - 1; i > 0 && !state.stop; i--) {
            invoke(path[i], event, CAPTURING_PHASE);
        }
        if (!state.stop) invoke(target, event, AT_TARGET);
        if (state.bubbles) {
            for (let i = 1; i < path.length && !state.stop; i++) {
                invoke(path[i], event, BUBBLING_PHASE);
            }
        }
        state.dispatching = false;
        state.currentTarget = null;
        state.phase = NONE;
        state.path = [];
        state.stop = false;
        state.stopNow = false;
        return !state.canceled;
    };

    // Calls `target`'s listeners for `event` in `phase`, in the order they
    // were added. One that throws is noted, and the rest still run.
    const invoke = (target, event, phase) => {
        const state = eventState.get(event);
        state.currentTarget = target;
        state.phase = phase;
        attributeHandler(target, state.type);
        const list = listenerLists.get(target)?.get(state.type);
        if (!list) return;
        for (const entry of [...list]) {
            if (entry.removed) continue;
            if (phase === CAPTURING_PHASE && !entry.capture) continue;
            if (phase === BUBBLING_PHASE && entry.capture) continue;
            if (entry.once) remove(target, state.type, entry);
            state.passive = entry.passive;
            try {
                const callback = entry.callback;
                if (typeof callback === "function") {
                    callback.call(target, event);
                } else if (typeof callback?.handleEvent === "function") {
                    callback.handleEvent(event);
                }
            } catch (error) {
                native.report(error);
            }
            state.passive = false;
            if (state.stopNow) break;
        }
    };

    // Event handlers: `element.onclick = ...` and `onclick="..."`. A
    // handler is one more listener, added where it was first set; one that
    // returns false cancels the event.
    // See https://html.spec.whatwg.org/multipage/webappapis.html#event-handler-attributes
    const HANDLER_TYPES = [
        "abort", "blur", "cancel", "change", "click", "close", "contextmenu", "dblclick",
        "error", "focus", "focusin", "focusout", "hashchange", "input", "invalid", "keydown",
        "keypress", "keyup", "load",
        "mousedown", "mouseenter", "mouseleave", "mousemove", "mouseout", "mouseover",
        "mouseup", "reset", "resize", "scroll", "select", "submit", "toggle",
    ];
    const handlerListener = (target, type) => function (event) {
        const handler = handlerValue(target, type);
        if (typeof handler !== "function") return;
        const result = handler.call(target, event);
        if (result === false) event.preventDefault();
    };
    // Adds the listener that calls `target`'s `type` handler, once: last,
    // or `first`, for one from an attribute in the HTML, which browsers
    // add as the page is parsed, before any script's.
    const ensureHandlerListener = (target, type, first) => {
        const values = handlerValues.get(target) ?? new Map();
        handlerValues.set(target, values);
        if (!values.has(type)) {
            values.set(type, undefined);
            target.addEventListener.call(target, type, handlerListener(target, type));
            if (first) {
                const list = listenersFor(target, type);
                list.unshift(list.pop());
            }
        }
        return values;
    };
    // The element whose attributes hold the window's handlers: `<body
    // onload="...">` is the window's `onload`.
    const handlerElement = (target) =>
        target === globalThis ? document.body : target instanceof Element ? target : null;
    // `target`'s handler for `type`: the one a script set, or else one
    // made from its `on...` attribute.
    const handlerValue = (target, type) => {
        const values = handlerValues.get(target);
        const value = values?.get(type);
        if (value !== undefined) return value;
        const element = handlerElement(target);
        const code = element?.getAttribute("on" + type);
        if (code === null || code === undefined) return null;
        try {
            return new Function("event", code);
        } catch (error) {
            native.report(error);
            return null;
        }
    };
    // A target with an `on...` attribute gets its handler's listener when
    // an event of that type first reaches it.
    const attributeHandler = (target, type) => {
        if (!HANDLER_TYPES.includes(type)) return;
        const element = handlerElement(target);
        if (element?.hasAttribute("on" + type)) ensureHandlerListener(target, type, true);
    };
    const defineHandlers = (object, types = HANDLER_TYPES) => {
        for (const type of types) {
            Object.defineProperty(object, "on" + type, {
                configurable: true,
                enumerable: true,
                get() { return handlerValue(this ?? globalThis, type); },
                set(value) {
                    const target = this ?? globalThis;
                    const values = ensureHandlerListener(target, type, false);
                    values.set(type, typeof value === "function" ? value : null);
                },
            });
        }
    };

    // Whether two nodes are equal, by the DOM's definition: the same kind,
    // name, attributes and text, with equal children in the same order.
    // Walks both trees side by side, so deep trees can't overflow the
    // stack.
    const equalTrees = (first, second) => {
        const pairs = [[first, second]];
        while (pairs.length > 0) {
            const [a, b] = pairs.pop();
            if (a === b) continue;
            const type = native.nodeType(a);
            if (type !== native.nodeType(b)) return false;
            if (type === 1) {
                if (native.name(a) !== native.name(b)) return false;
                const names = native.attributeNames(a);
                if (names.length !== native.attributeNames(b).length) return false;
                for (const name of names) {
                    if (native.getAttribute(a, name) !== native.getAttribute(b, name)) return false;
                }
            } else if (type === 3 || type === 8) {
                if (native.textContent(a) !== native.textContent(b)) return false;
            }
            const left = native.children(a);
            const right = native.children(b);
            if (left.length !== right.length) return false;
            for (let i = 0; i < left.length; i++) pairs.push([left[i], right[i]]);
        }
        return true;
    };

    class Node extends EventTarget {
        // Pages can't make nodes with `new`, except fragments.
        constructor() {
            super();
            if (new.target !== DocumentFragment) illegal();
        }
        get nodeType() { return native.nodeType(this[ID]); }
        get nodeName() {
            switch (this.nodeType) {
                case 1: return this.tagName;
                case 3: return "#text";
                case 8: return "#comment";
                case 9: return "#document";
                case 10: return this.name;
                case 11: return "#document-fragment";
                default: return "";
            }
        }
        // The document this node is in: the page's, unless it is in one
        // made with `document.implementation`.
        get ownerDocument() {
            if (this.nodeType === 9) return null;
            let top = this[ID];
            for (let id = top; id !== null && id !== undefined; id = native.parent(id)) top = id;
            return native.nodeType(top) === 9 ? wrap(top) : document;
        }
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
        // In the document, perhaps inside shadow trees in it.
        get isConnected() { return native.isConnected(this[ID]); }
        // The top of the node's tree: the document, a shadow root, or the
        // top of a tree outside the document. `composed` goes past shadow
        // roots to their hosts' trees.
        // See https://dom.spec.whatwg.org/#dom-node-getrootnode
        getRootNode(options) {
            const composed = options !== null && typeof options === "object" && Boolean(options.composed);
            return wrap(native.rootOf(this[ID], composed));
        }
        get textContent() {
            const type = this.nodeType;
            return type === 9 || type === 10 ? null : native.textContent(this[ID]);
        }
        set textContent(value) {
            const text = value === null || value === undefined ? "" : String(value);
            const type = this.nodeType;
            if (type === 3 || type === 8) {
                const oldValue = hooks.mutated ? native.textContent(this[ID]) : null;
                native.setTextContent(this[ID], text);
                hooks.mutated?.("characterData", this, { oldValue });
                return;
            }
            replaceChildren(this, () => native.setTextContent(this[ID], text));
            if (type === 1) hooks.childrenChanged?.(this);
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
        // See https://dom.spec.whatwg.org/#dom-node-clonenode
        cloneNode(deep = false) {
            if (this.nodeType === 9) {
                throw new DOMException("The document can't be cloned here.", "NotSupportedError");
            }
            const copy = wrap(native.cloneNode(this[ID], Boolean(deep)));
            hooks.cloned?.(copy);
            return copy;
        }
        // See https://dom.spec.whatwg.org/#concept-node-equals
        isEqualNode(other) {
            if (other === null || other === undefined) return false;
            return equalTrees(this[ID], idOf(other));
        }
        isSameNode(other) { return other === this; }
        contains(other) {
            if (other === null || other === undefined) return false;
            for (let id = idOf(other); id !== null && id !== undefined; id = native.parent(id)) {
                if (id === this[ID]) return true;
            }
            return false;
        }
        // Where `other` is from this node: before or after it, around it or
        // in it, as bits. See https://dom.spec.whatwg.org/#dom-node-comparedocumentposition
        compareDocumentPosition(other) {
            const otherId = idOf(other);
            if (otherId === this[ID]) return 0;
            // Each one's ancestors, from the root down to it.
            const path = (id) => {
                const ids = [];
                for (; id !== null && id !== undefined; id = native.parent(id)) ids.push(id);
                return ids.reverse();
            };
            const mine = path(this[ID]);
            const theirs = path(otherId);
            if (mine[0] !== theirs[0]) {
                // In different trees: disconnected, in an order that is the
                // same each time it is asked.
                return 1 | 32 | (otherId < this[ID] ? 2 : 4);
            }
            let shared = 0;
            while (shared < mine.length && shared < theirs.length
                && mine[shared] === theirs[shared]) shared += 1;
            // `other` is an ancestor: it contains this node and comes before.
            if (shared === theirs.length) return 8 | 2;
            // `other` is a descendant: in this node, and after it.
            if (shared === mine.length) return 16 | 4;
            // Otherwise, which of the common ancestor's children each is in.
            const children = native.children(mine[shared - 1]);
            return children.indexOf(theirs[shared]) < children.indexOf(mine[shared]) ? 2 : 4;
        }
        appendChild(child) { return insert(this, child, null); }
        insertBefore(child, before) { return insert(this, child, before); }
        removeChild(child) {
            if (native.parent(idOf(child)) !== this[ID]) {
                throw new DOMException("The node is not a child of this node.", "NotFoundError");
            }
            detach(child);
            return child;
        }
        replaceChild(child, old) {
            insert(this, child, old);
            return this.removeChild(old);
        }
        // From ChildNode and ParentNode.
        remove() { detach(this); }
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

    // The kinds of node, and the bits of `compareDocumentPosition`, on
    // `Node` and on every node.
    // See https://dom.spec.whatwg.org/#interface-node
    for (const [name, value] of [
        ["ELEMENT_NODE", 1], ["ATTRIBUTE_NODE", 2], ["TEXT_NODE", 3],
        ["CDATA_SECTION_NODE", 4], ["ENTITY_REFERENCE_NODE", 5], ["ENTITY_NODE", 6],
        ["PROCESSING_INSTRUCTION_NODE", 7], ["COMMENT_NODE", 8], ["DOCUMENT_NODE", 9],
        ["DOCUMENT_TYPE_NODE", 10], ["DOCUMENT_FRAGMENT_NODE", 11], ["NOTATION_NODE", 12],
        ["DOCUMENT_POSITION_DISCONNECTED", 1], ["DOCUMENT_POSITION_PRECEDING", 2],
        ["DOCUMENT_POSITION_FOLLOWING", 4], ["DOCUMENT_POSITION_CONTAINS", 8],
        ["DOCUMENT_POSITION_CONTAINED_BY", 16],
        ["DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC", 32],
    ]) {
        Object.defineProperty(Node, name, { value, enumerable: true });
        Object.defineProperty(Node.prototype, name, { value, enumerable: true });
    }

    // The words of an element's `class` attribute, as `classList`.
    // See https://dom.spec.whatwg.org/#interface-domtokenlist
    // One of an element's attributes, as `element.attributes` lists it. Its
    // value is read from the element, and setting it sets the attribute.
    // See https://dom.spec.whatwg.org/#interface-attr
    const attrKey = Symbol("attr");
    class Attr {
        #element;
        #name;
        constructor(key, element, name) {
            if (key !== attrKey) illegal();
            this.#element = element;
            this.#name = name;
        }
        get name() { return this.#name; }
        get nodeName() { return this.#name; }
        get localName() { return this.#name; }
        get namespaceURI() { return null; }
        get prefix() { return null; }
        get nodeType() { return 2; }
        get specified() { return true; }
        get ownerElement() { return this.#element; }
        get ownerDocument() { return this.#element.ownerDocument; }
        get value() { return this.#element.getAttribute(this.#name) ?? ""; }
        set value(value) { this.#element.setAttribute(this.#name, value); }
        get nodeValue() { return this.value; }
        set nodeValue(value) { this.value = value; }
        get textContent() { return this.value; }
        set textContent(value) { this.value = value; }
    }

    // `element.attributes`: its attributes in order, by index and by name.
    // Unlike browsers, it is a new list each time it is read, and doesn't
    // follow later changes.
    // See https://dom.spec.whatwg.org/#interface-namednodemap
    class NamedNodeMap {
        #element;
        #attrs;
        constructor(key, element) {
            if (key !== attrKey) illegal();
            this.#element = element;
            this.#attrs = element.getAttributeNames()
                .map((name) => new Attr(attrKey, element, name));
            this.#attrs.forEach((attr, index) => {
                Object.defineProperty(this, index, { value: attr, enumerable: true });
                if (!(attr.name in this)) Object.defineProperty(this, attr.name, { value: attr });
            });
        }
        get length() { return this.#attrs.length; }
        item(index) { return this.#attrs[index] ?? null; }
        getNamedItem(name) {
            name = String(name).toLowerCase();
            return this.#attrs.find((attr) => attr.name === name) ?? null;
        }
        getNamedItemNS(_namespace, name) { return this.getNamedItem(name); }
        removeNamedItem(name) {
            const attr = this.getNamedItem(name);
            if (attr === null) {
                throw new DOMException(`There is no attribute '${name}'.`, "NotFoundError");
            }
            const removed = new Attr(attrKey, this.#element, attr.name);
            this.#element.removeAttribute(attr.name);
            return removed;
        }
        [Symbol.iterator]() { return this.#attrs[Symbol.iterator](); }
    }
    const attributeMap = (element) => new NamedNodeMap(attrKey, element);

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
        // See https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#dom-element-innerhtml
        get innerHTML() { return native.innerHtml(this[ID]); }
        set innerHTML(value) {
            // Scripts in it don't run; one put into a <script> does.
            const html = value === null ? "" : String(value);
            replaceChildren(this, () => native.setInnerHtml(this[ID], html));
            hooks.childrenChanged?.(this);
        }
        // See https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#dom-element-outerhtml
        get outerHTML() { return native.outerHtml(this[ID]); }
        set outerHTML(value) {
            const parent = this.parentNode;
            if (parent === null) return;
            if (parent.nodeType === 9) {
                throw new DOMException(
                    "This element's parent is the document.", "NoModificationAllowedError");
            }
            // In a fragment, it is parsed as if in a <body>.
            const html = value === null ? "" : String(value);
            for (const child of parseFragment(parent, html)) insert(parent, child, this);
            this.remove();
        }
        // See https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#dom-element-insertadjacenthtml
        insertAdjacentHTML(position, text) {
            const where = adjacent(this, position);
            const parent = this.parentNode;
            if (where === null || (where.outside && parent.nodeType === 9)) {
                throw new DOMException(
                    "The element has no parent element.", "NoModificationAllowedError");
            }
            const nodes = parseFragment(where.outside ? parent : this, String(text));
            for (const node of nodes) insert(where.into, node, where.before);
        }
        // See https://dom.spec.whatwg.org/#dom-element-insertadjacentelement
        insertAdjacentElement(position, element) {
            if (element === null || typeof element !== "object" || element.nodeType !== 1) {
                throw new TypeError("insertAdjacentElement: the node is not an element.");
            }
            const where = adjacent(this, position);
            if (where === null) return null;
            insert(where.into, element, where.before);
            return element;
        }
        // See https://dom.spec.whatwg.org/#dom-element-insertadjacenttext
        insertAdjacentText(position, text) {
            const where = adjacent(this, position);
            if (where !== null) insert(where.into, toNode(String(text)), where.before);
        }
        getAttribute(name) { return native.getAttribute(this[ID], String(name)) ?? null; }
        setAttribute(name, value) {
            const watched = hooks.watches?.(this, String(name)) ?? false;
            const oldValue = hooks.mutated || watched ? this.getAttribute(name) : null;
            native.setAttribute(this[ID], String(name), String(value));
            hooks.mutated?.("attributes", this, { attributeName: String(name).toLowerCase(), oldValue });
            hooks.attributeChanged?.(this, String(name));
            if (watched) hooks.attributeSet(this, String(name).toLowerCase(), oldValue, String(value));
        }
        removeAttribute(name) {
            const watched = hooks.watches?.(this, String(name)) ?? false;
            const oldValue = hooks.mutated || watched ? this.getAttribute(name) : null;
            native.removeAttribute(this[ID], String(name));
            if (oldValue !== null) {
                hooks.mutated?.("attributes", this, { attributeName: String(name).toLowerCase(), oldValue });
                if (watched) hooks.attributeSet(this, String(name).toLowerCase(), oldValue, null);
            }
        }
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
        get attributes() { return attributeMap(this); }
        hasAttributes() { return native.attributeNames(this[ID]).length > 0; }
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
    // Shadow trees, on elements.
    Object.defineProperties(Element.prototype, {
        // See https://dom.spec.whatwg.org/#dom-element-attachshadow
        attachShadow: {
            configurable: true, writable: true,
            value(init) {
                if (init === null || typeof init !== "object" || (init.mode !== "open" && init.mode !== "closed")) {
                    throw new TypeError("Failed to execute 'attachShadow' on 'Element': The provided value must be 'open' or 'closed'.");
                }
                const id = native.attachShadow(this[ID], init.mode === "open", Boolean(init.delegatesFocus),
                    Boolean(init.clonable), Boolean(init.serializable));
                if (id < 0) {
                    throw new DOMException(
                        "Failed to execute 'attachShadow' on 'Element': This element does not support attachShadow",
                        "NotSupportedError");
                }
                const root = wrap(id);
                hooks.childrenChanged?.(root);
                return root;
            },
        },
        // Only an open shadow root.
        shadowRoot: {
            configurable: true,
            get() {
                const root = native.shadowRoot(this[ID]);
                return root !== null && root !== undefined && native.shadowInfo(root)[1] ? wrap(root) : null;
            },
        },
        slot: {
            configurable: true,
            get() { return this.getAttribute("slot") ?? ""; },
            set(value) { this.setAttribute("slot", value); },
        },
    });
    // The `<slot>` showing a node, if its shadow root is open.
    const assignedSlot = {
        configurable: true,
        get() {
            const slot = native.assignedSlot(this[ID]);
            if (slot === null || slot === undefined) return null;
            const root = native.rootOf(slot, false);
            return native.shadowInfo(root)?.[1] ? wrap(slot) : null;
        },
    };
    Object.defineProperty(Element.prototype, "assignedSlot", assignedSlot);

    class HTMLElement extends Element {
        // Only a custom element's class may be made with `new` (see
        // custom.js), which `super()` in its constructor reaches.
        constructor() {
            // A constructor may give back another object, here the
            // element, without calling `super()`.
            return internals.constructElement(new.target);
        }
        click() {
            if (this.hasAttribute("disabled")) return;
            internals.activate(this, new MouseEvent("click", {
                bubbles: true, cancelable: true, composed: true, detail: 1,
            }));
        }
        focus() {}
        blur() {}
    }
    defineHandlers(HTMLElement.prototype);

    // Elements in SVG (`<svg>` and those inside it).
    // See https://svgwg.org/svg2-draft/types.html#InterfaceSVGElement
    class SVGElement extends Element {
        focus() {}
        blur() {}
    }
    defineHandlers(SVGElement.prototype);

    for (const prototype of [HTMLElement.prototype, SVGElement.prototype]) {
        Object.defineProperty(prototype, "dataset", {
            configurable: true,
            enumerable: true,
            get() {
                let map = datasets.get(this);
                if (!map) {
                    map = new Proxy(new DOMStringMap(), datasetHandler(this));
                    datasets.set(this, map);
                }
                return map;
            },
        });
    }

    // `element.dataset`: its `data-*` attributes, by their names after
    // `data-` in camel case: `data-dpl-id` is `dataset.dplId`.
    // See https://html.spec.whatwg.org/multipage/dom.html#dom-dataset
    class DOMStringMap {}
    const datasets = new WeakMap();
    // `dplId` → `data-dpl-id`, or null if it isn't a name `dataset` has
    // (it has a `-` before a lower-case letter).
    const dataAttribute = (key) => {
        if (typeof key !== "string" || /-[a-z]/.test(key)) return null;
        return "data-" + key.replace(/[A-Z]/g, (letter) => "-" + letter.toLowerCase());
    };
    // `data-dpl-id` → `dplId`, or null if it isn't a `data-` attribute.
    const dataKey = (name) => {
        if (!name.startsWith("data-")) return null;
        const rest = name.slice(5);
        if (/[A-Z]/.test(rest)) return null;
        return rest.replace(/-([a-z])/g, (_, letter) => letter.toUpperCase());
    };
    const datasetHandler = (element) => ({
        get(target, key, receiver) {
            const name = dataAttribute(key);
            if (name !== null && element.hasAttribute(name)) return element.getAttribute(name);
            return Reflect.get(target, key, receiver);
        },
        set(target, key, value) {
            if (typeof key !== "string") return Reflect.set(target, key, value);
            const name = dataAttribute(key);
            if (name === null) {
                throw new DOMException(`'${key}' can't be a data attribute's name.`, "SyntaxError");
            }
            element.setAttribute(name, String(value));
            return true;
        },
        has(target, key) {
            const name = dataAttribute(key);
            return (name !== null && element.hasAttribute(name)) || Reflect.has(target, key);
        },
        deleteProperty(target, key) {
            const name = dataAttribute(key);
            if (name !== null) element.removeAttribute(name);
            return true;
        },
        ownKeys() {
            return element.getAttributeNames().map(dataKey).filter((key) => key !== null);
        },
        getOwnPropertyDescriptor(target, key) {
            const name = dataAttribute(key);
            if (name === null || !element.hasAttribute(name)) return undefined;
            return {
                value: element.getAttribute(name), writable: true, enumerable: true, configurable: true,
            };
        },
        defineProperty() { return false; },
    });

    class CharacterData extends Node {
        get data() { return this.textContent; }
        set data(value) { this.textContent = value; }
        get length() { return this.data.length; }
    }
    // `<!DOCTYPE html>`. The parser keeps only its name.
    // See https://dom.spec.whatwg.org/#interface-documenttype
    class DocumentType extends Node {
        get name() { return native.name(this[ID]) ?? ""; }
        get publicId() { return ""; }
        get systemId() { return ""; }
    }
    class Text extends CharacterData {}
    Object.defineProperty(Text.prototype, "assignedSlot", assignedSlot);
    class Comment extends CharacterData {}

    // Nodes gathered outside the tree, to be inserted all at once: what
    // is in it goes in, and it is left empty.
    // See https://dom.spec.whatwg.org/#interface-documentfragment
    class DocumentFragment extends Node {
        constructor() {
            super();
            const id = native.createFragment();
            Object.defineProperty(this, ID, { value: id });
            objects.set(id, this);
        }
        getElementById(id) {
            const wanted = String(id);
            return descendants(this, (node) => native.getAttribute(node, "id") === wanted)[0]
                ?? null;
        }
    }

    // The root of an element's shadow tree: what `attachShadow` gives.
    // See https://dom.spec.whatwg.org/#interface-shadowroot
    const shadowFacts = (root) => native.shadowInfo(root[ID]) ?? [];
    class ShadowRoot extends DocumentFragment {
        constructor() { illegal(); }
        get host() { return wrap(shadowFacts(this)[0]); }
        get mode() { return shadowFacts(this)[1] ? "open" : "closed"; }
        get delegatesFocus() { return shadowFacts(this)[2] === 1; }
        get clonable() { return shadowFacts(this)[3] === 1; }
        get serializable() { return shadowFacts(this)[4] === 1; }
        get slotAssignment() { return "named"; }
        get activeElement() { return null; }
        get innerHTML() { return native.innerHtml(this[ID]); }
        set innerHTML(value) {
            const html = value === null ? "" : String(value);
            replaceChildren(this, () => native.setInnerHtml(this[ID], html));
            hooks.childrenChanged?.(this);
        }
        getHTML() { return this.innerHTML; }
        setHTMLUnsafe(html) { this.innerHTML = html; }
    }
    defineHandlers(ShadowRoot.prototype, ["slotchange"]);

    // `<slot>`: shows the host's children with its name in a shadow tree.
    // See https://html.spec.whatwg.org/multipage/scripting.html#the-slot-element
    class HTMLSlotElement extends HTMLElement {
        get name() { return this.getAttribute("name") ?? ""; }
        set name(value) { this.setAttribute("name", value); }
        // With `flatten`, a slot inside another slot gives what that one
        // shows, and a slot showing nothing its own children.
        assignedNodes(options) {
            const flatten = options !== null && typeof options === "object" && Boolean(options.flatten);
            const assigned = native.assignedNodes(this[ID]).map(wrap);
            if (!flatten) return assigned;
            // A slot outside a shadow tree shows nothing.
            if (!native.shadowInfo(native.rootOf(this[ID], false))) return [];
            const flat = [];
            for (const node of assigned.length > 0 ? assigned : this.childNodes) {
                if (node instanceof HTMLSlotElement) flat.push(...node.assignedNodes({ flatten: true }));
                else if (node.nodeType === 1 || node.nodeType === 3) flat.push(node);
            }
            return flat;
        }
        assignedElements(options) {
            return this.assignedNodes(options).filter((node) => node.nodeType === 1);
        }
        // For `slotAssignment: "manual"`, which isn't supported: slots
        // always go by name.
        assign() {}
    }
    elementClasses.set("slot", HTMLSlotElement);

    class Document extends Node {
        get documentElement() { return this.firstElementChild; }
        get doctype() { return [...this.childNodes].find((node) => node.nodeType === 10) ?? null; }
        get head() {
            return this.documentElement?.children.find((node) => node.localName === "head") ?? null;
        }
        get body() {
            return this.documentElement?.children.find((node) => node.localName === "body") ?? null;
        }
        get forms() { return this.querySelectorAll("form"); }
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
        get readyState() { return readyState; }
        // See https://dom.spec.whatwg.org/#dom-document-compatmode
        get compatMode() { return native.isQuirksMode() ? "BackCompat" : "CSS1Compat"; }
        // The element whose scrolling is the page's: the root, or in quirks
        // mode the `<body>`.
        // See https://drafts.csswg.org/cssom-view/#dom-document-scrollingelement
        get scrollingElement() {
            return native.isQuirksMode() ? this.body : this.documentElement;
        }
        get currentScript() { return wrap(native.currentScript()); }
        get defaultView() { return globalThis; }
        getElementById(id) {
            if (this[ID] !== native.root()) return DocumentFragment.prototype.getElementById.call(this, id);
            return wrap(native.elementById(String(id)));
        }
        get implementation() { return implementation; }
        createElement(name) {
            return hooks.create?.(String(name).toLowerCase()) ?? wrap(native.createElement(String(name)));
        }
        // A node from another document, to put in this one: taken out of
        // where it was (adopted) or copied (imported). All documents share
        // the page's nodes, so nothing else changes.
        // See https://dom.spec.whatwg.org/#dom-document-adoptnode
        adoptNode(node) {
            if (!(node instanceof Node)) throw new TypeError("parameter 1 is not of type 'Node'");
            if (node.nodeType === 9) {
                throw new DOMException("A document can't be adopted.", "NotSupportedError");
            }
            node.parentNode?.removeChild(node);
            return node;
        }
        importNode(node, deep = false) {
            if (!(node instanceof Node)) throw new TypeError("parameter 1 is not of type 'Node'");
            if (node.nodeType === 9) {
                throw new DOMException("A document can't be imported.", "NotSupportedError");
            }
            return node.cloneNode(typeof deep === "object" ? false : Boolean(deep));
        }
        createElementNS(namespace, name) {
            return wrap(native.createElementNs(namespace === null ? "" : String(namespace), String(name)));
        }
        // Writes HTML into the page where the parser waits for the running
        // script: it is parsed at once.
        // See https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#document.write()
        write(...text) { write(text.join("")); }
        writeln(...text) { write(text.join("") + "\n"); }
        // While the page is parsed, these do nothing, as in browsers.
        open() { return this; }
        close() {}
        createTextNode(text) { return wrap(native.createText(String(text))); }
        createComment(text) { return wrap(native.createComment(String(text))); }
        createDocumentFragment() { return new DocumentFragment(); }
    }

    defineHandlers(Document.prototype);
    defineHandlers(Document.prototype, ["readystatechange"]);

    // Makes other documents, as libraries do to parse HTML without it
    // touching the page. Here they share the page's nodes (see
    // `Document::create_html_document`).
    // See https://dom.spec.whatwg.org/#interface-domimplementation
    class DOMImplementation {
        constructor() { illegal(); }
        createHTMLDocument(title) {
            return wrap(native.createHtmlDocument(title === undefined ? null : String(title)));
        }
        hasFeature() { return true; }
    }
    const implementation = Object.create(DOMImplementation.prototype);

    // Parses markup into a document of its own, without running its
    // scripts. HTML only: an XML type gives a document saying it couldn't
    // be parsed, as an XML parser would for markup it can't read.
    // See https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#dom-parsing-and-serialization
    class DOMParser {
        parseFromString(markup, type) {
            type = String(type);
            const parsed = implementation.createHTMLDocument("");
            if (type === "text/html") {
                // Parsed as the inside of <html>: the head and the body.
                parsed.documentElement.innerHTML = String(markup);
                return parsed;
            }
            if (["text/xml", "application/xml", "application/xhtml+xml", "image/svg+xml"]
                .includes(type)) {
                const error = parsed.createElement("parsererror");
                error.textContent = "XML documents are not supported.";
                parsed.documentElement.replaceWith(error);
                return parsed;
            }
            throw new TypeError(`'${type}' is not a type DOMParser can parse.`);
        }
    }

    // How far the page has loaded: `loading` while it is parsed (and its
    // scripts run), `interactive` once it is, then `complete` once what it
    // links to has loaded too.
    // See https://html.spec.whatwg.org/multipage/dom.html#current-document-readiness
    let readyState = "loading";
    const setReadyState = (state) => {
        readyState = state;
        dispatch(document, trusted(new Event("readystatechange")));
    };

    // What a TreeWalker shows, and what its filter answers.
    // See https://dom.spec.whatwg.org/#interface-nodefilter
    const NodeFilter = {
        FILTER_ACCEPT: 1, FILTER_REJECT: 2, FILTER_SKIP: 3,
        SHOW_ALL: 0xFFFFFFFF, SHOW_ELEMENT: 0x1, SHOW_ATTRIBUTE: 0x2, SHOW_TEXT: 0x4,
        SHOW_CDATA_SECTION: 0x8, SHOW_PROCESSING_INSTRUCTION: 0x40, SHOW_COMMENT: 0x80,
        SHOW_DOCUMENT: 0x100, SHOW_DOCUMENT_TYPE: 0x200, SHOW_DOCUMENT_FRAGMENT: 0x400,
    };
    const [ACCEPT, REJECT, SKIP] = [1, 2, 3];

    // Walks the nodes under `root`: those `whatToShow` names (a mask of
    // node types) that `filter` accepts. One it rejects is passed over with
    // all it holds; one it skips, without what it holds.
    // See https://dom.spec.whatwg.org/#interface-treewalker
    class TreeWalker {
        #root;
        #whatToShow;
        #filter;
        #current;
        constructor(key, root, whatToShow, filter) {
            if (key !== walkerKey) illegal();
            this.#root = root;
            this.#whatToShow = whatToShow;
            this.#filter = filter;
            this.#current = root;
        }
        get root() { return this.#root; }
        get whatToShow() { return this.#whatToShow; }
        get filter() { return this.#filter; }
        get currentNode() { return this.#current; }
        set currentNode(node) {
            idOf(node);
            this.#current = node;
        }
        #accepts(node) {
            if (!(this.#whatToShow & (1 << (node.nodeType - 1)))) return SKIP;
            const filter = this.#filter;
            if (filter === null) return ACCEPT;
            const answer = typeof filter === "function"
                ? filter.call(undefined, node) : filter.acceptNode(node);
            return Number(answer);
        }
        #take(node) {
            this.#current = node;
            return node;
        }
        parentNode() {
            let node = this.#current;
            while (node !== null && node !== this.#root) {
                node = node.parentNode;
                if (node !== null && this.#accepts(node) === ACCEPT) return this.#take(node);
            }
            return null;
        }
        // See https://dom.spec.whatwg.org/#concept-traverse-children
        #children(first) {
            let node = first ? this.#current.firstChild : this.#current.lastChild;
            while (node !== null) {
                const result = this.#accepts(node);
                if (result === ACCEPT) return this.#take(node);
                if (result === SKIP) {
                    const child = first ? node.firstChild : node.lastChild;
                    if (child !== null) {
                        node = child;
                        continue;
                    }
                }
                while (node !== null) {
                    const sibling = first ? node.nextSibling : node.previousSibling;
                    if (sibling !== null) {
                        node = sibling;
                        break;
                    }
                    const parent = node.parentNode;
                    if (parent === null || parent === this.#root || parent === this.#current) return null;
                    node = parent;
                }
            }
            return null;
        }
        firstChild() { return this.#children(true); }
        lastChild() { return this.#children(false); }
        // See https://dom.spec.whatwg.org/#concept-traverse-siblings
        #siblings(next) {
            let node = this.#current;
            if (node === this.#root) return null;
            for (;;) {
                let sibling = next ? node.nextSibling : node.previousSibling;
                while (sibling !== null) {
                    node = sibling;
                    const result = this.#accepts(node);
                    if (result === ACCEPT) return this.#take(node);
                    sibling = next ? node.firstChild : node.lastChild;
                    if (result === REJECT || sibling === null) {
                        sibling = next ? node.nextSibling : node.previousSibling;
                    }
                }
                node = node.parentNode;
                if (node === null || node === this.#root) return null;
                if (this.#accepts(node) === ACCEPT) return null;
            }
        }
        nextSibling() { return this.#siblings(true); }
        previousSibling() { return this.#siblings(false); }
        previousNode() {
            let node = this.#current;
            while (node !== this.#root) {
                let sibling = node.previousSibling;
                while (sibling !== null) {
                    node = sibling;
                    let result = this.#accepts(node);
                    while (result !== REJECT && node.lastChild !== null) {
                        node = node.lastChild;
                        result = this.#accepts(node);
                    }
                    if (result === ACCEPT) return this.#take(node);
                    sibling = node.previousSibling;
                }
                if (node === this.#root || node.parentNode === null) return null;
                node = node.parentNode;
                if (this.#accepts(node) === ACCEPT) return this.#take(node);
            }
            return null;
        }
        nextNode() {
            let node = this.#current;
            let result = ACCEPT;
            for (;;) {
                while (result !== REJECT && node.firstChild !== null) {
                    node = node.firstChild;
                    result = this.#accepts(node);
                    if (result === ACCEPT) return this.#take(node);
                }
                let temp = node;
                let sibling = null;
                while (temp !== null) {
                    if (temp === this.#root) return null;
                    sibling = temp.nextSibling;
                    if (sibling !== null) break;
                    temp = temp.parentNode;
                }
                if (sibling === null) return null;
                node = sibling;
                result = this.#accepts(node);
                if (result === ACCEPT) return this.#take(node);
            }
        }
    }
    const walkerKey = Symbol("walker");
    Document.prototype.createTreeWalker = function (root, whatToShow = 0xFFFFFFFF, filter = null) {
        idOf(root);
        return new TreeWalker(walkerKey, root, Number(whatToShow) >>> 0, filter ?? null);
    };

    // The element after or before a node among its siblings, on elements
    // and on text and comments.
    // See https://dom.spec.whatwg.org/#interface-nondocumenttypechildnode
    const elementSiblings = {
        nextElementSibling: {
            configurable: true,
            get() {
                let node = this.nextSibling;
                while (node !== null && node.nodeType !== 1) node = node.nextSibling;
                return node;
            },
        },
        previousElementSibling: {
            configurable: true,
            get() {
                let node = this.previousSibling;
                while (node !== null && node.nodeType !== 1) node = node.previousSibling;
                return node;
            },
        },
    };
    Object.defineProperties(Element.prototype, elementSiblings);
    Object.defineProperties(CharacterData.prototype, elementSiblings);

    const classes = {
        EventTarget, Node, Element, HTMLElement, SVGElement, CharacterData, DocumentType, Text, Comment, Document,
        DocumentFragment, ShadowRoot, HTMLSlotElement, DOMImplementation, DOMParser, DOMTokenList, DOMStringMap, Attr, NamedNodeMap, TreeWalker, DOMException, Event, CustomEvent, UIEvent, MouseEvent,
    };
    Object.assign(globalThis, classes);
    // Not a class: an object of constants.
    globalThis.NodeFilter = NodeFilter;
    // `Object.prototype.toString` names their objects' classes:
    // "[object ShadowRoot]". DOMException is an Error, and keeps its own.
    for (const [name, constructor] of Object.entries(classes)) {
        if (constructor === DOMException) continue;
        Object.defineProperty(constructor.prototype, Symbol.toStringTag, { value: name, configurable: true });
    }
    globalThis.document = wrap(native.root());

    // The window is an event target too: the end of most events' paths.
    for (const name of ["addEventListener", "removeEventListener", "dispatchEvent"]) {
        const method = EventTarget.prototype[name];
        globalThis[name] = (...values) => method.apply(globalThis, values);
    }
    defineHandlers(globalThis);

    // Kept, in case the page replaces it.
    const warn = globalThis.console.warn;
    // `document.write`, and what became of it (see running.rs).
    const write = (text) => {
        const result = native.write(text);
        if (result === 1) {
            warn("Failed to execute 'write' on 'Document': It isn't possible to write "
                + "into a document from an asynchronously-loaded external script unless it is "
                + "explicitly opened.");
        } else if (result === 2) {
            warn("document.write after the page has been parsed is ignored here; "
                + "browsers would replace the page.");
        }
    };

    // An event from the browser rather than a script: `isTrusted` is true.
    const trusted = (event) => {
        eventState.get(event).trusted = true;
        return event;
    };

    // For the browser, not the page: this is the value of the script that
    // defines the DOM, which only the browser sees. The scripts that come
    // after it (timers.js, forms.js) are given it, to add to.
    const internals = {
        hooks,
        native,
        wrap,
        idOf,
        dispatch,
        trusted,
        elementClasses,
        // Gives node `id` its object, of the class whose prototype is
        // `prototype`: for a custom element made with `new`.
        wrapAs(id, prototype) {
            const node = Object.create(prototype);
            Object.defineProperty(node, ID, { value: id });
            objects.set(id, node);
            return node;
        },
        // What `new` on HTMLElement and its subclasses does, which
        // custom.js changes for custom elements' classes.
        constructElement: illegal,
        // Sends a click to `target`, and does what clicking it does around
        // that, such as checking a checkbox (see forms.js). Returns false
        // if a listener cancelled it.
        activate: (target, event) => dispatch(target, event),
        // Gives `object` (a prototype) handler properties, `onload` and
        // the like, for each of `types`.
        defineHandlers,
        // The page has been parsed: `readyState` becomes `interactive`,
        // before its deferred scripts run.
        // See https://html.spec.whatwg.org/multipage/parsing.html#the-end
        interactive() {
            setReadyState("interactive");
        },
        // Its deferred scripts have run too: `DOMContentLoaded` fires at
        // the document.
        parsed() {
            dispatch(document, trusted(new Event("DOMContentLoaded", { bubbles: true })));
        },
        // What the page links to has loaded too: `readyState` becomes
        // `complete`, and `load` fires at the window.
        loaded() {
            setReadyState("complete");
            dispatch(globalThis, trusted(new Event("load")));
        },
        // A simple event from the browser at node `id`, such as `load` at
        // a script that has run.
        fire(id, type) {
            const target = wrap(id);
            if (target !== null) dispatch(target, trusted(new Event(type)));
        },
        // You clicked node `id`. Returns false if a listener cancelled it,
        // so the browser doesn't do what the click would (follow a link...).
        click(id) {
            const target = wrap(id);
            if (target === null) return true;
            return internals.activate(target, trusted(new MouseEvent("click", {
                bubbles: true, cancelable: true, composed: true, detail: 1,
            })));
        },
        // Writes an error a callback threw to the console.
        report(error) {
            native.report(error);
        },
    };
    return internals;
})();
