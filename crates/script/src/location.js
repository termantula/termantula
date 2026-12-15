// Addresses: URL, URLSearchParams, and `location`, which also takes the
// page somewhere else; and `document.cookie`. Parsing follows the URL standard, in the browser
// (`native.parseUrl`); going somewhere is the browser's to do, so setting
// `location.href` asks it to (`native.navigate`), once the script is done.
// See https://url.spec.whatwg.org/#api and
// https://html.spec.whatwg.org/multipage/nav-history-apis.html#the-location-interface
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js).
((internals) => {
    "use strict";
    const { native, dispatch, trusted } = internals;
    const { Event, Document, DOMException } = globalThis;

    // The parts native.parseUrl gives, in its order.
    const PARTS = ["href", "origin", "protocol", "username", "password", "host",
        "hostname", "port", "pathname", "search", "hash"];
    // An object with the parts of `href`, which must be a valid URL.
    const partsOf = (href) => {
        const list = native.parseUrl(href, null) ?? native.parseUrl("about:blank", null);
        return Object.fromEntries(PARTS.map((name, index) => [name, list[index]]));
    };

    // ---- URLSearchParams ----

    const paramLists = new WeakMap();
    // The URL a URLSearchParams belongs to (as `url.searchParams`), whose
    // query it keeps up to date.
    const paramOwners = new WeakMap();

    class URLSearchParams {
        constructor(init = "") {
            let list = [];
            if (init instanceof URLSearchParams) {
                list = paramLists.get(init).map((pair) => [...pair]);
            } else if (init !== null && typeof init === "object"
                && typeof init[Symbol.iterator] === "function") {
                for (const pair of init) {
                    const items = [...pair];
                    if (items.length !== 2) throw new TypeError("Each pair must have two items");
                    list.push([String(items[0]), String(items[1])]);
                }
            } else if (init !== null && typeof init === "object") {
                list = Object.keys(init).map((name) => [name, String(init[name])]);
            } else {
                list = native.parseQuery(String(init).replace(/^\?/, ""));
            }
            paramLists.set(this, list);
        }
        #changed() {
            const owner = paramOwners.get(this);
            if (owner !== undefined) setQueryFromParams(owner, this.toString());
        }
        get size() { return paramLists.get(this).length; }
        append(name, value) {
            paramLists.get(this).push([String(name), String(value)]);
            this.#changed();
        }
        delete(name, value = undefined) {
            name = String(name);
            const keep = ([other, otherValue]) =>
                other !== name || (value !== undefined && otherValue !== String(value));
            paramLists.set(this, paramLists.get(this).filter(keep));
            this.#changed();
        }
        get(name) {
            name = String(name);
            return paramLists.get(this).find(([other]) => other === name)?.[1] ?? null;
        }
        getAll(name) {
            name = String(name);
            return paramLists.get(this).filter(([other]) => other === name).map(([, value]) => value);
        }
        has(name, value = undefined) {
            name = String(name);
            return paramLists.get(this).some(([other, otherValue]) =>
                other === name && (value === undefined || otherValue === String(value)));
        }
        set(name, value) {
            name = String(name);
            value = String(value);
            const list = paramLists.get(this);
            const index = list.findIndex(([other]) => other === name);
            if (index === -1) {
                list.push([name, value]);
            } else {
                list[index] = [name, value];
                paramLists.set(this, list.filter(([other], at) => other !== name || at === index));
            }
            this.#changed();
        }
        sort() {
            // A stable sort, by UTF-16 code units, as the standard says.
            paramLists.get(this).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
            this.#changed();
        }
        * entries() { for (const [name, value] of paramLists.get(this)) yield [name, value]; }
        * keys() { for (const [name] of paramLists.get(this)) yield name; }
        * values() { for (const [, value] of paramLists.get(this)) yield value; }
        [Symbol.iterator]() { return this.entries(); }
        forEach(callback, thisArg = undefined) {
            for (const [name, value] of this.entries()) callback.call(thisArg, value, name, this);
        }
        toString() {
            const list = paramLists.get(this);
            return native.serializeQuery(list.map(([name]) => name), list.map(([, value]) => value));
        }
    }

    // ---- URL ----

    const urlHrefs = new WeakMap();
    const urlParams = new WeakMap();

    // Sets the query of `url` to `query` from its URLSearchParams.
    const setQueryFromParams = (url, query) => {
        const href = native.setUrlPart(urlHrefs.get(url), "search", query);
        urlHrefs.set(url, href);
    };

    class URL {
        constructor(url, base = undefined) {
            const list = native.parseUrl(String(url), base === undefined ? null : String(base));
            if (list == null) throw new TypeError(`'${url}' is not a valid URL`);
            urlHrefs.set(this, list[0]);
            const params = new URLSearchParams(list[9]);
            paramOwners.set(params, this);
            urlParams.set(this, params);
        }
        static canParse(url, base = undefined) {
            return native.parseUrl(String(url), base === undefined ? null : String(base)) != null;
        }
        static parse(url, base = undefined) {
            try {
                return new URL(url, base);
            } catch (_) {
                return null;
            }
        }
        static createObjectURL() {
            throw new DOMException("Object URLs are not supported.", "NotSupportedError");
        }
        static revokeObjectURL() {}
        get searchParams() { return urlParams.get(this); }
        toString() { return this.href; }
        toJSON() { return this.href; }
    }
    for (const name of PARTS) {
        const descriptor = {
            configurable: true,
            enumerable: true,
            get() { return partsOf(urlHrefs.get(this))[name]; },
        };
        if (name !== "origin") {
            descriptor.set = function (value) {
                value = String(value);
                let href;
                if (name === "href") {
                    href = native.parseUrl(value, null)?.[0];
                    if (href === undefined) throw new TypeError(`'${value}' is not a valid URL`);
                } else {
                    href = native.setUrlPart(urlHrefs.get(this), name, value);
                    if (href == null) return;
                }
                urlHrefs.set(this, href);
                // The query may have changed: the search params follow it.
                paramLists.set(urlParams.get(this),
                    native.parseQuery(partsOf(href).search.replace(/^\?/, "")));
            };
        }
        Object.defineProperty(URL.prototype, name, descriptor);
    }

    // ---- location ----

    class Location {
        assign(url) { native.navigate(resolve(url), false); }
        replace(url) { native.navigate(resolve(url), true); }
        reload() { native.reload(); }
        toString() { return this.href; }
        get ancestorOrigins() { return []; }
    }
    // `url` resolved against the page's base URL, or a SyntaxError.
    const resolve = (url) => {
        const resolved = native.resolveUrl(String(url));
        if (resolved == null) throw new DOMException(`'${url}' is not a valid URL.`, "SyntaxError");
        return resolved;
    };
    for (const name of PARTS) {
        const descriptor = {
            configurable: true,
            enumerable: true,
            get() { return partsOf(native.pageUrl())[name]; },
        };
        if (name === "href") {
            descriptor.set = (value) => native.navigate(resolve(value), false);
        } else if (name !== "origin") {
            descriptor.set = (value) => {
                const href = native.setUrlPart(native.pageUrl(), name, String(value));
                if (href != null) native.navigate(href, false);
            };
        }
        Object.defineProperty(Location.prototype, name, descriptor);
    }
    // ---- links' addresses ----

    // `a.protocol`, `a.search`...: the parts of the address that a link's
    // `href` names. With none, or one that isn't valid, each is "" (and
    // `protocol` is ":"), and setting one does nothing.
    // See https://html.spec.whatwg.org/multipage/links.html#htmlhyperlinkelementutils
    const linkHref = (link) => {
        const value = link.getAttribute("href");
        return value === null ? null : native.resolveUrl(value) ?? null;
    };
    for (const { prototype } of [globalThis.HTMLAnchorElement, globalThis.HTMLAreaElement]) {
        for (const name of PARTS.filter((part) => part !== "href")) {
            const descriptor = {
                configurable: true,
                enumerable: true,
                get() {
                    const href = linkHref(this);
                    if (href === null) return name === "protocol" ? ":" : "";
                    return partsOf(href)[name];
                },
            };
            if (name !== "origin") {
                descriptor.set = function (value) {
                    const href = linkHref(this);
                    if (href === null) return;
                    const changed = native.setUrlPart(href, name, String(value));
                    if (changed != null) this.setAttribute("href", changed);
                };
            }
            Object.defineProperty(prototype, name, descriptor);
        }
    }

    const location = new Location();
    // `location = "..."` goes there, as setting `location.href` does.
    const locationProperty = {
        configurable: true,
        enumerable: true,
        get() { return location; },
        set(value) { location.href = value; },
    };
    Object.defineProperty(globalThis, "location", locationProperty);
    Object.defineProperty(Document.prototype, "location", locationProperty);
    for (const name of ["URL", "documentURI"]) {
        Object.defineProperty(Document.prototype, name, {
            configurable: true,
            get() { return native.pageUrl(); },
        });
    }
    Object.defineProperty(Document.prototype, "referrer", { configurable: true, get: () => "" });
    // The page's cookies, but those only its server may see (`HttpOnly`);
    // setting it sets one, as a `Set-Cookie` header would.
    // See https://html.spec.whatwg.org/multipage/dom.html#dom-document-cookie
    Object.defineProperty(Document.prototype, "cookie", {
        configurable: true,
        get() { return native.cookie(); },
        set(value) { native.setCookie(String(value)); },
    });

    // See https://html.spec.whatwg.org/multipage/nav-history-apis.html#hashchangeevent
    class HashChangeEvent extends Event {
        #init;
        constructor(type, init = {}) {
            super(type, init);
            this.#init = init ?? {};
        }
        get oldURL() { return String(this.#init.oldURL ?? ""); }
        get newURL() { return String(this.#init.newURL ?? ""); }
    }

    Object.assign(globalThis, { URL, URLSearchParams, Location, HashChangeEvent });
})
