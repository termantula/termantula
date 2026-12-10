// The viewport as scripts see it: its size (`innerWidth`, `innerHeight`),
// media queries (`matchMedia`), and `resize` when it changes; and the
// window's `name`. Media queries are answered by the browser, as for
// stylesheets (`native.matchesMedia`).
// See https://drafts.csswg.org/cssom-view/#the-mediaquerylist-interface
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js).
((internals) => {
    "use strict";
    const { native, dispatch, trusted } = internals;
    const { Event, EventTarget } = globalThis;

    class MediaQueryListEvent extends Event {
        #init;
        constructor(type, init = {}) {
            super(type, init);
            this.#init = init ?? {};
        }
        get media() { return String(this.#init.media ?? ""); }
        get matches() { return Boolean(this.#init.matches); }
    }

    // Every list made, to tell when its answer changes; one the page no
    // longer has is let go, unless it has listeners, which would hear
    // nothing more if it were (`listening` keeps those).
    const lists = new Set();
    const listening = new Set();
    let making = false;

    class MediaQueryList extends EventTarget {
        #media;
        #matches;
        #onchange = null;
        constructor(media) {
            super();
            if (!making) throw new TypeError("Illegal constructor");
            this.#media = media;
            this.#matches = native.matchesMedia(media);
        }
        get media() { return this.#media; }
        get matches() { return this.#matches; }
        get onchange() { return this.#onchange; }
        set onchange(value) {
            if (this.#onchange !== null) this.removeEventListener("change", this.#onchange);
            this.#onchange = typeof value === "function" ? value : null;
            if (this.#onchange !== null) this.addEventListener("change", this.#onchange);
        }
        addEventListener(type, ...rest) {
            if (String(type) === "change") listening.add(this);
            super.addEventListener(type, ...rest);
        }
        // The old names, which many pages still use.
        addListener(listener) { this.addEventListener("change", listener); }
        removeListener(listener) { this.removeEventListener("change", listener); }
        // Asks the browser again; fires `change` if the answer changed.
        recheck() {
            const matches = native.matchesMedia(this.#media);
            if (matches === this.#matches) return;
            this.#matches = matches;
            dispatch(this, trusted(new MediaQueryListEvent("change", { media: this.#media, matches })));
        }
    }

    function matchMedia(query) {
        if (arguments.length === 0) throw new TypeError("matchMedia needs a query");
        making = true;
        try {
            const list = new MediaQueryList(String(query).trim());
            lists.add(new WeakRef(list));
            return list;
        } finally {
            making = false;
        }
    }

    for (const [name, index] of [["innerWidth", 0], ["innerHeight", 1], ["outerWidth", 0], ["outerHeight", 1]]) {
        Object.defineProperty(globalThis, name, {
            configurable: true,
            enumerable: true,
            get: () => native.viewportSize()[index],
        });
    }

    // `window.name`: a name the page can give the window, "" to start
    // with. Whatever it is set to becomes a string. (Browsers keep it
    // across the pages of a site in the same tab; here each page starts
    // with "".)
    // See https://html.spec.whatwg.org/multipage/nav-history-apis.html#dom-name
    let windowName = "";
    Object.defineProperty(globalThis, "name", {
        configurable: true,
        enumerable: true,
        get: () => windowName,
        set: (value) => { windowName = String(value); },
    });

    // The viewport has changed size: media query lists whose answer
    // changed hear `change`, then the window hears `resize`.
    // See https://drafts.csswg.org/cssom-view/#evaluate-media-queries-and-report-changes
    internals.resized = () => {
        for (const reference of [...lists]) {
            const list = reference.deref();
            if (list === undefined) lists.delete(reference);
            else list.recheck();
        }
        dispatch(globalThis, trusted(new Event("resize")));
    };

    Object.assign(globalThis, { matchMedia, MediaQueryList, MediaQueryListEvent });
})
