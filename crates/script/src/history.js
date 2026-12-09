// The tab's history as pages see it: `history` (`pushState`,
// `replaceState`, `back`, `forward`, `go`, `state`, `length`), and
// `popstate` when you move to another place on the page. Places are the
// browser's to keep; their states are kept here, by number, as the
// browser only keeps the number.
// See https://html.spec.whatwg.org/multipage/nav-history-apis.html#the-history-interface
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js).
((internals) => {
    "use strict";
    const { native, dispatch, trusted } = internals;
    const { Event, HashChangeEvent, DOMException, URL } = globalThis;

    // A copy of `value`, as the structured clone algorithm makes it: for
    // what can be copied (not functions or nodes), with objects that are
    // reached twice copied once.
    // See https://html.spec.whatwg.org/multipage/structured-data.html#structuredclone
    const clone = (value, copies = new Map()) => {
        if (value === null || (typeof value !== "object" && typeof value !== "function")) {
            if (typeof value === "symbol") {
                throw new DOMException("A symbol could not be cloned.", "DataCloneError");
            }
            return value;
        }
        if (copies.has(value)) return copies.get(value);
        if (typeof value === "function" || value instanceof Node) {
            throw new DOMException(`${String(value)} could not be cloned.`, "DataCloneError");
        }
        let copy;
        if (value instanceof Date) copy = new Date(value.getTime());
        else if (value instanceof RegExp) copy = new RegExp(value.source, value.flags);
        else if (value instanceof ArrayBuffer) copy = value.slice(0);
        else if (ArrayBuffer.isView(value)) copy = new value.constructor(value);
        else if (value instanceof Boolean || value instanceof Number || value instanceof String) {
            copy = Object(value.valueOf());
        } else if (value instanceof Map) {
            copy = new Map();
            copies.set(value, copy);
            for (const [key, item] of value) copy.set(clone(key, copies), clone(item, copies));
            return copy;
        } else if (value instanceof Set) {
            copy = new Set();
            copies.set(value, copy);
            for (const item of value) copy.add(clone(item, copies));
            return copy;
        } else if (value instanceof Error) {
            copy = new Error(value.message);
            copy.name = value.name;
        } else {
            copy = Array.isArray(value) ? [] : {};
            copies.set(value, copy);
            for (const key of Object.keys(value)) copy[key] = clone(value[key], copies);
            return copy;
        }
        copies.set(value, copy);
        return copy;
    };
    const structuredClone = (value) => clone(value);

    // The states of the places `pushState` and `replaceState` made, by
    // number, and the place on screen's.
    const states = new Map();
    let nextState = 1;
    let current = null;

    // See https://html.spec.whatwg.org/multipage/nav-history-apis.html#popstateevent
    class PopStateEvent extends Event {
        #state;
        constructor(type, init = {}) {
            super(type, init);
            this.#state = init?.state ?? null;
        }
        get state() { return this.#state; }
    }

    // Adds a place, or changes the one on screen, at `url` (by default,
    // the page's address) with `state`.
    // See https://html.spec.whatwg.org/multipage/nav-history-apis.html#shared-history-push/replace-state-steps
    const setHistory = (state, url, replace) => {
        let href = String(location.href);
        if (url !== undefined && url !== null) {
            const resolved = native.resolveUrl(String(url));
            if (resolved === null || resolved === undefined) {
                throw new DOMException(`'${url}' is not a valid URL.`, "SecurityError");
            }
            const target = new URL(resolved);
            if (target.origin !== location.origin || target.origin === "null") {
                throw new DOMException(
                    `A history state object with URL '${resolved}' cannot be created in a `
                    + `document with origin '${location.origin}'.`,
                    "SecurityError",
                );
            }
            href = resolved;
        }
        const copy = clone(state);
        const number = nextState++;
        states.set(number, copy);
        current = copy;
        native.setHistory(href, number, replace);
    };

    class History {
        constructor() { throw new TypeError("Illegal constructor"); }
        get length() { return native.historyLength(); }
        get state() { return current; }
        get scrollRestoration() { return scrollRestoration; }
        set scrollRestoration(value) {
            if (value === "auto" || value === "manual") scrollRestoration = value;
        }
        pushState(state, unused, url) { setHistory(state, url, false); }
        replaceState(state, unused, url) { setHistory(state, url, true); }
        back() { native.traverse(-1); }
        forward() { native.traverse(1); }
        go(delta = 0) { native.traverse(Math.trunc(Number(delta)) || 0); }
    }
    let scrollRestoration = "auto";
    const history = Object.create(History.prototype);
    Object.defineProperty(globalThis, "history", {
        value: history, enumerable: true, configurable: true,
    });

    // The page has moved to another place in its history, from `oldURL`
    // to `newURL`, whose state is numbered `number` (or there is none):
    // `popstate`, then `hashchange` if the `#fragment` changed.
    // See https://html.spec.whatwg.org/multipage/browsing-the-web.html#updating-the-document
    internals.moved = (oldURL, newURL, number) => {
        current = number === null || number === undefined ? null : states.get(number) ?? null;
        dispatch(globalThis, trusted(new PopStateEvent("popstate", { state: current })));
        if (new URL(oldURL).hash !== new URL(newURL).hash) {
            dispatch(globalThis, trusted(new HashChangeEvent("hashchange", {
                oldURL, newURL,
            })));
        }
    };

    Object.assign(globalThis, { History, PopStateEvent, structuredClone });
})
