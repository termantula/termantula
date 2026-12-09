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
    const { native, elementClasses } = internals;
    const { HTMLElement } = globalThis;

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

    // See https://html.spec.whatwg.org/multipage/scripting.html#htmlscriptelement
    class HTMLScriptElement extends HTMLElement {
        get text() { return childText(this); }
        set text(value) { this.textContent = value; }
        static supports(type) { return String(type) === "classic"; }
    }
    reflectUrl(HTMLScriptElement.prototype, ["src"]);
    reflect(HTMLScriptElement.prototype, [
        "type", "charset", "integrity", "referrerPolicy", "fetchPriority",
    ]);
    reflectBoolean(HTMLScriptElement.prototype, ["async", "defer", ["noModule", "nomodule"]]);

    // See https://html.spec.whatwg.org/multipage/embedded-content.html#htmlimageelement
    class HTMLImageElement extends HTMLElement {}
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

    const classes = {
        a: HTMLAnchorElement, area: HTMLAreaElement, link: HTMLLinkElement,
        script: HTMLScriptElement, img: HTMLImageElement, iframe: HTMLIFrameElement,
        meta: HTMLMetaElement, base: HTMLBaseElement, style: HTMLStyleElement,
        title: HTMLTitleElement,
    };
    for (const [name, element] of Object.entries(classes)) {
        elementClasses.set(name, element);
        globalThis[element.name] = element;
    }
})
