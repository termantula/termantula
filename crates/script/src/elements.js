// Elements' own classes, such as HTMLAnchorElement and HTMLScriptElement,
// with the properties that are their attributes by another name: setting
// `link.href` sets its `href` attribute, and reading it gives the address
// it names, in full. Form controls' classes are in forms.js, which uses
// the same helpers (given it in `internals`).
// See https://html.spec.whatwg.org/multipage/common-dom-interfaces.html#reflect
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js).
((internals) => {
    "use strict";
    const { native, elementClasses, idOf, hooks, wrap } = internals;
    const { HTMLElement, Event } = globalThis;
    // Kept, in case the page replaces it.
    const later = globalThis.setTimeout;

    // Each name is a property and its attribute, its name in lower case
    // unless given as a pair: ["httpEquiv", "http-equiv"].
    const pairs = (names) => names.map((name) =>
        Array.isArray(name) ? name : [name, name.toLowerCase()]);

    // A text attribute: "" if it is not there.
    const reflect = (prototype, names) => {
        for (const [name, attribute] of pairs(names)) {
            Object.defineProperty(prototype, name, {
                configurable: true,
                enumerable: true,
                get() { return this.getAttribute(attribute) ?? ""; },
                set(value) { this.setAttribute(attribute, String(value)); },
            });
        }
    };
    // Whether the attribute is there.
    const reflectBoolean = (prototype, names) => {
        for (const [name, attribute] of pairs(names)) {
            Object.defineProperty(prototype, name, {
                configurable: true,
                enumerable: true,
                get() { return this.hasAttribute(attribute); },
                set(value) { this.toggleAttribute(attribute, Boolean(value)); },
            });
        }
    };
    // An address: read, the full URL it names, resolved against the
    // page's base URL ("" if it is not there; as written if it isn't a
    // valid URL).
    // See https://html.spec.whatwg.org/multipage/common-dom-interfaces.html#reflecting-content-attributes-in-idl-attributes:idl-usvstring-3
    const reflectUrl = (prototype, names) => {
        for (const [name, attribute] of pairs(names)) {
            Object.defineProperty(prototype, name, {
                configurable: true,
                enumerable: true,
                get() {
                    const value = this.getAttribute(attribute);
                    if (value === null) return "";
                    return native.resolveUrl(value) ?? value;
                },
                set(value) { this.setAttribute(attribute, String(value)); },
            });
        }
    };
    Object.assign(internals, { reflect, reflectBoolean, reflectUrl });

    // Attributes every HTML element has.
    // See https://html.spec.whatwg.org/multipage/dom.html#htmlelement
    reflect(HTMLElement.prototype, ["title", "lang", "dir", "accessKey"]);

    // The text of an element's text children, as `script.text` and
    // `title.text` give it.
    const childText = (element) => element.childNodes
        .filter((node) => node.nodeType === 3)
        .map((node) => node.data)
        .join("");

    // See https://html.spec.whatwg.org/multipage/text-level-semantics.html#htmlanchorelement
    class HTMLAnchorElement extends HTMLElement {
        get text() { return this.textContent; }
        set text(value) { this.textContent = value; }
        toString() { return this.href; }
    }
    reflectUrl(HTMLAnchorElement.prototype, ["href"]);
    reflect(HTMLAnchorElement.prototype, [
        "target", "download", "rel", "hreflang", "type", "ping", "referrerPolicy",
    ]);

    class HTMLAreaElement extends HTMLElement {
        toString() { return this.href; }
    }
    reflectUrl(HTMLAreaElement.prototype, ["href"]);
    reflect(HTMLAreaElement.prototype, [
        "alt", "coords", "shape", "target", "download", "rel", "ping", "referrerPolicy",
    ]);

    // See https://html.spec.whatwg.org/multipage/semantics.html#htmllinkelement
    class HTMLLinkElement extends HTMLElement {}
    reflectUrl(HTMLLinkElement.prototype, ["href"]);
    reflect(HTMLLinkElement.prototype, [
        "rel", "as", "media", "integrity", "hreflang", "type", "referrerPolicy", "sizes",
        "imageSrcset", "imageSizes", "fetchPriority",
    ]);
    reflectBoolean(HTMLLinkElement.prototype, ["disabled"]);

    // Scripts made by scripts whose `async` was set, so no longer forced on.
    // See https://html.spec.whatwg.org/multipage/scripting.html#script-force-async
    const notForcedAsync = new WeakSet();

    // See https://html.spec.whatwg.org/multipage/scripting.html#htmlscriptelement
    class HTMLScriptElement extends HTMLElement {
        get text() { return childText(this); }
        set text(value) { this.textContent = value; }
        // A script a script makes is `async` until it says otherwise.
        get async() {
            return this.hasAttribute("async")
                || (!native.isParserInserted(idOf(this)) && !notForcedAsync.has(this));
        }
        set async(value) {
            notForcedAsync.add(this);
            this.toggleAttribute("async", Boolean(value));
        }
        static supports(type) { return String(type) === "classic"; }
    }
    reflectUrl(HTMLScriptElement.prototype, ["src"]);
    reflect(HTMLScriptElement.prototype, [
        "type", "charset", "integrity", "referrerPolicy", "fetchPriority",
    ]);
    reflectBoolean(HTMLScriptElement.prototype, ["defer", ["noModule", "nomodule"]]);

    // ---- Scripts that scripts put into the page ----
    // The parser runs its own scripts (see the engine); these are those a
    // script makes, or moves, into the document. One in the page itself
    // runs at once, within the call that put it there; one with a `src`
    // is fetched by the browser and runs when it arrives, or, if its
    // `async` was turned off, in the order such scripts were added.
    // See https://html.spec.whatwg.org/multipage/scripting.html#prepare-the-script-element

    // JavaScript's MIME types, for `type`.
    // See https://mimesniff.spec.whatwg.org/#javascript-mime-type
    const JAVASCRIPT = new Set([
        "application/ecmascript", "application/javascript", "application/x-ecmascript",
        "application/x-javascript", "text/ecmascript", "text/javascript",
        "text/javascript1.0", "text/javascript1.1", "text/javascript1.2",
        "text/javascript1.3", "text/javascript1.4", "text/javascript1.5", "text/jscript",
        "text/livescript", "text/x-ecmascript", "text/x-javascript",
    ]);
    const isClassic = (type) => type === null || type.trim() === ""
        || JAVASCRIPT.has(type.trim().toLowerCase());

    // Scripts being fetched, by request number: { script, url, source },
    // `source` being undefined until the answer comes, then the text, or
    // null if there is none.
    const loads = new Map();
    // Those whose `async` is off, in the order they were added.
    const inOrder = [];

    const fire = (script, type) => internals.fire(idOf(script), type);

    // Runs `source`, `script`'s text, from `name`, as a script of its own,
    // with `document.currentScript` being `script` meanwhile (`null` for a
    // module); `external` if it came from a file of its own.
    const run = (script, source, name, external, module) => {
        const previous = native.currentScript();
        native.setCurrentScript(module ? null : idOf(script));
        try {
            native.runScript(source, name, external, module);
        } catch (error) {
            internals.report(error);
        } finally {
            native.setCurrentScript(previous);
        }
    };

    // Takes up `script` to run, if it is to: it is in the document, the
    // parser didn't make it, and it hasn't been taken up before.
    const prepare = (script) => {
        if (!(script instanceof HTMLScriptElement)) return;
        const id = idOf(script);
        if (native.isParserInserted(id) || native.isScriptStarted(id) || !script.isConnected) {
            return;
        }
        const src = script.getAttribute("src");
        // An empty script waits for its text, or a `src`.
        if (src === null && script.text === "") return;
        const type = script.getAttribute("type");
        const module = type !== null && type.trim().toLowerCase() === "module";
        if (!module && !isClassic(type)) return;
        native.markScriptStarted(id);
        // Browsers that run modules skip the scripts for those that don't.
        if (!module && script.hasAttribute("nomodule")) return;
        if (src === null) {
            // A module in the page itself runs soon, not at once.
            const text = script.text;
            if (module) later(() => run(script, text, native.pageUrl(), false, true));
            else run(script, text, native.pageUrl(), false, false);
            return;
        }
        const url = src.trim() === "" ? null : native.resolveUrl(src);
        const number = url === null ? null : native.loadScript(url);
        if (number === null || number === undefined) {
            later(() => fire(script, "error"));
            return;
        }
        const load = { script, url, module, source: undefined };
        loads.set(number, load);
        if (!script.async) inOrder.push(load);
    };

    // Runs a fetched script and fires `load` at it, or fires `error`.
    const finish = ({ script, url, module, source }) => {
        if (source === null) {
            fire(script, "error");
            return;
        }
        run(script, source, url, true, module);
        fire(script, "load");
    };

    // The answer to request `number`, if it was for a script: returns
    // whether it was. An answer with an error status counts as none.
    internals.scriptFetched = (number, answer) => {
        const load = loads.get(number);
        if (load === undefined) return false;
        loads.delete(number);
        const ok = answer !== null && answer.status >= 200 && answer.status < 300;
        load.source = ok ? answer.text : null;
        if (!inOrder.includes(load)) {
            finish(load);
            return true;
        }
        while (inOrder.length > 0 && inOrder[0].source !== undefined) {
            finish(inOrder.shift());
        }
        return true;
    };

    hooks.inserted = (parent, child) => {
        if (!child.isConnected) return;
        // Text put into a script, which may be all it was waiting for.
        prepare(parent);
        if (child.nodeType !== 1) return;
        prepare(child);
        for (const script of child.querySelectorAll("script")) prepare(script);
    };
    hooks.childrenChanged = (element) => prepare(element);
    hooks.attributeChanged = (element, name) => {
        if (name.toLowerCase() === "src") prepare(element);
    };

    // See https://html.spec.whatwg.org/multipage/embedded-content.html#htmlimageelement
    // `complete` and the natural size come from the browser, which fetches
    // the image while it is shown; when it has, `load` (or `error`) fires
    // at the element.
    // See https://html.spec.whatwg.org/multipage/embedded-content.html#dom-img-complete
    class HTMLImageElement extends HTMLElement {
        get complete() {
            const src = this.getAttribute("src");
            if (this.hasAttribute("srcset")) {
                if (src === null || src.trim() === "") return false;
            } else if (src === null || src.trim() === "") {
                return true;
            }
            return Boolean(native.imageOf(idOf(this)));
        }
        get naturalWidth() { return Math.round(native.imageOf(idOf(this))?.[0] ?? 0); }
        get naturalHeight() { return Math.round(native.imageOf(idOf(this))?.[1] ?? 0); }
        // Its `width` and `height` attributes, or else its natural size.
        // (Browsers give the size it is drawn at, if it is drawn.)
        get width() { return dimension(this, "width") ?? this.naturalWidth; }
        set width(value) { this.setAttribute("width", String(value >>> 0)); }
        get height() { return dimension(this, "height") ?? this.naturalHeight; }
        set height(value) { this.setAttribute("height", String(value >>> 0)); }
    }
    // An attribute as a whole number of pixels, if it is one.
    // See https://html.spec.whatwg.org/multipage/common-microsyntaxes.html#rules-for-parsing-non-negative-integers
    const dimension = (element, attribute) => {
        const match = /^[\t\n\f\r ]*\+?(\d+)/.exec(element.getAttribute(attribute) ?? "");
        return match === null ? null : Number(match[1]);
    };
    reflectUrl(HTMLImageElement.prototype, ["src"]);
    reflect(HTMLImageElement.prototype, [
        "alt", "srcset", "sizes", "useMap", "referrerPolicy", "decoding", "loading",
        "fetchPriority",
    ]);
    reflectBoolean(HTMLImageElement.prototype, [["isMap", "ismap"]]);

    class HTMLIFrameElement extends HTMLElement {}
    reflectUrl(HTMLIFrameElement.prototype, ["src"]);
    reflect(HTMLIFrameElement.prototype, [
        "srcdoc", "name", "allow", "width", "height", "referrerPolicy", "loading",
    ]);

    // See https://html.spec.whatwg.org/multipage/semantics.html#htmlmetaelement
    class HTMLMetaElement extends HTMLElement {}
    reflect(HTMLMetaElement.prototype, ["name", ["httpEquiv", "http-equiv"], "content", "media"]);

    // See https://html.spec.whatwg.org/multipage/semantics.html#htmlbaseelement
    class HTMLBaseElement extends HTMLElement {
        // Resolved against the page's own address, not the base URL (which
        // this element may be setting).
        get href() {
            const value = this.getAttribute("href") ?? "";
            return native.parseUrl(value, native.pageUrl())?.[0] ?? value;
        }
        set href(value) { this.setAttribute("href", String(value)); }
    }
    reflect(HTMLBaseElement.prototype, ["target"]);

    class HTMLStyleElement extends HTMLElement {}
    reflect(HTMLStyleElement.prototype, ["media"]);

    class HTMLTitleElement extends HTMLElement {
        get text() { return childText(this); }
        set text(value) { this.textContent = value; }
    }

    // A dialog box, shown while it has the `open` attribute. Shown as a
    // modal or not, it is drawn in the page where it is.
    // See https://html.spec.whatwg.org/multipage/interactive-elements.html#the-dialog-element
    // Kept by element: elements' objects are made by the DOM script, not
    // by their class, so they can't have private fields.
    const returnValues = new WeakMap();
    class HTMLDialogElement extends HTMLElement {
        get returnValue() { return returnValues.get(this) ?? ""; }
        set returnValue(value) { returnValues.set(this, String(value)); }
        show() { this.open = true; }
        showModal() { this.open = true; }
        close(returnValue = undefined) {
            if (!this.open) return;
            this.open = false;
            if (returnValue !== undefined) this.returnValue = returnValue;
            // Heard afterwards, as a task.
            later(() => this.dispatchEvent(new Event("close")), 0);
        }
        requestClose(returnValue = undefined) { this.close(returnValue); }
    }
    reflectBoolean(HTMLDialogElement.prototype, ["open"]);

    // Its contents are kept apart from the page, in a fragment.
    // See https://html.spec.whatwg.org/multipage/scripting.html#the-template-element
    class HTMLTemplateElement extends HTMLElement {
        get content() {
            const contents = native.templateContents(idOf(this));
            return contents === null || contents === undefined ? null : wrap(contents);
        }
    }

    const classes = {
        template: HTMLTemplateElement,
        dialog: HTMLDialogElement,
        a: HTMLAnchorElement, area: HTMLAreaElement, link: HTMLLinkElement,
        script: HTMLScriptElement, img: HTMLImageElement, iframe: HTMLIFrameElement,
        meta: HTMLMetaElement, base: HTMLBaseElement, style: HTMLStyleElement,
        title: HTMLTitleElement,
    };
    // Classes with nothing of their own beyond HTMLElement's, for pages
    // that ask whether an element is one (`instanceof HTMLPreElement`), by
    // the tags they are for.
    // See https://html.spec.whatwg.org/multipage/indices.html#element-interfaces
    const plain = [
        ["HTMLPreElement", "pre", "listing", "xmp"], ["HTMLDivElement", "div"],
        ["HTMLSpanElement", "span"], ["HTMLParagraphElement", "p"],
        ["HTMLHeadingElement", "h1", "h2", "h3", "h4", "h5", "h6"],
        ["HTMLUListElement", "ul"], ["HTMLOListElement", "ol"], ["HTMLLIElement", "li"],
        ["HTMLDListElement", "dl"], ["HTMLQuoteElement", "blockquote", "q"],
        ["HTMLTableElement", "table"], ["HTMLTableCaptionElement", "caption"],
        ["HTMLTableSectionElement", "thead", "tbody", "tfoot"],
        ["HTMLTableRowElement", "tr"], ["HTMLTableCellElement", "td", "th"],
        ["HTMLHtmlElement", "html"], ["HTMLHeadElement", "head"], ["HTMLBodyElement", "body"],
        ["HTMLBRElement", "br"], ["HTMLHRElement", "hr"], ["HTMLDetailsElement", "details"],
    ];
    for (const [className, ...tags] of plain) {
        // A class whose `name` is `className`.
        const element = { [className]: class extends HTMLElement {} }[className];
        for (const tag of tags) classes[tag] = element;
    }
    reflectBoolean(classes.details.prototype, ["open"]);
    for (const [name, element] of Object.entries(classes)) {
        elementClasses.set(name, element);
        globalThis[element.name] = element;
        // `Object.prototype.toString` names it: "[object HTMLPreElement]".
        Object.defineProperty(element.prototype, Symbol.toStringTag, {
            value: element.name, configurable: true,
        });
    }

    // `new Image(width, height)`: an `<img>`, as `createElement` makes.
    // See https://html.spec.whatwg.org/multipage/embedded-content.html#dom-image
    function Image(width, height) {
        if (new.target === undefined) throw new TypeError("Image must be called with new");
        const image = document.createElement("img");
        if (width !== undefined) image.setAttribute("width", String(width >>> 0));
        if (height !== undefined) image.setAttribute("height", String(height >>> 0));
        return image;
    }
    Image.prototype = HTMLImageElement.prototype;
    globalThis.Image = Image;
})
