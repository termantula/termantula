// The viewport as scripts see it: its size (`innerWidth`, `innerHeight`,
// `screen`), media queries (`matchMedia`), and `resize` when it changes;
// and the window's `name`, `top` and `parent`. Media queries are answered
// by the browser, as for stylesheets (`native.matchesMedia`).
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

    // The window is a page's own, never in a frame: its `top` and `parent`
    // are itself. A page may set `parent` and `frames` to something else,
    // as in browsers.
    // See https://html.spec.whatwg.org/multipage/nav-history-apis.html#dom-top
    Object.defineProperty(globalThis, "top", {
        enumerable: true,
        get: () => globalThis,
    });
    for (const name of ["parent", "frames"]) {
        Object.defineProperty(globalThis, name, {
            configurable: true,
            enumerable: true,
            get: () => globalThis,
            set: (value) => {
                Object.defineProperty(globalThis, name, {
                    value, writable: true, configurable: true, enumerable: true,
                });
            },
        });
    }
    globalThis.frameElement = null;

    // `screen`: here, the screen is the size of the viewport, in colour.
    // See https://drafts.csswg.org/cssom-view/#the-screen-interface
    class Screen {
        constructor() { if (!making) throw new TypeError("Illegal constructor"); }
        get width() { return native.viewportSize()[0]; }
        get height() { return native.viewportSize()[1]; }
        get availWidth() { return this.width; }
        get availHeight() { return this.height; }
        get colorDepth() { return 24; }
        get pixelDepth() { return 24; }
    }
    making = true;
    const screen = new Screen();
    making = false;
    Object.defineProperty(globalThis, "screen", {
        configurable: true,
        enumerable: true,
        get: () => screen,
    });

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

    Object.assign(globalThis, { matchMedia, MediaQueryList, MediaQueryListEvent, Screen });
})
