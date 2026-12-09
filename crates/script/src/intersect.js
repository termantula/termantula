// `IntersectionObserver`: pages ask to hear when elements come into view,
// most often to load images or content lazily, or to start animations.
// See https://w3c.github.io/IntersectionObserver/
//
// Scripts can't see sizes and positions yet, so this is an approximation:
// each element observed is reported once, soon after `observe`, as wholly
// in view, with empty rectangles. Pages then load what they were holding
// back for when it would be seen, which is what a reader wants; they never
// hear of an element leaving the view.
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js).
((internals) => {
    "use strict";
    const { native } = internals;
    // Taken now, so a page that replaces `setTimeout` can't change when
    // entries arrive.
    const later = globalThis.setTimeout;

    const rectangle = (width = 0, height = 0) => Object.freeze({
        x: 0, y: 0, width, height, top: 0, left: 0, right: width, bottom: height,
    });

    // See https://w3c.github.io/IntersectionObserver/#intersection-observer-entry
    class IntersectionObserverEntry {
        constructor(init = {}) {
            Object.assign(this, {
                time: init.time ?? 0,
                rootBounds: init.rootBounds ?? null,
                boundingClientRect: init.boundingClientRect ?? rectangle(),
                intersectionRect: init.intersectionRect ?? rectangle(),
                isIntersecting: Boolean(init.isIntersecting),
                isVisible: Boolean(init.isVisible),
                intersectionRatio: init.intersectionRatio ?? 0,
                target: init.target ?? null,
            });
        }
    }

    // Each observer's elements, its entries not yet delivered, and
    // whether a delivery is coming.
    const state = new WeakMap();

    const deliver = (observer) => {
        const observerState = state.get(observer);
        observerState.scheduled = false;
        const entries = observer.takeRecords();
        if (entries.length === 0) return;
        try {
            observerState.callback.call(observer, entries, observer);
        } catch (error) {
            native.report(error);
        }
    };

    // The thresholds asked for, as a sorted list of numbers from 0 to 1.
    // See https://w3c.github.io/IntersectionObserver/#dom-intersectionobserver-intersectionobserver
    const thresholdsFrom = (value) => {
        const list = Array.isArray(value) ? value : [value ?? 0];
        const numbers = list.map(Number);
        if (numbers.some((number) => !(number >= 0 && number <= 1))) {
            throw new RangeError("Threshold values must be numbers between 0 and 1.");
        }
        return numbers.sort((a, b) => a - b);
    };

    // See https://w3c.github.io/IntersectionObserver/#intersection-observer-interface
    class IntersectionObserver {
        #root;
        #rootMargin;
        #thresholds;
        constructor(callback, options = {}) {
            if (typeof callback !== "function") {
                throw new TypeError("parameter 1 is not of type 'IntersectionObserverCallback'");
            }
            this.#root = options.root ?? null;
            this.#rootMargin = options.rootMargin === undefined ? "0px 0px 0px 0px" : String(options.rootMargin);
            this.#thresholds = Object.freeze(thresholdsFrom(options.threshold));
            state.set(this, { callback, targets: new Set(), entries: [], scheduled: false });
        }
        get root() { return this.#root; }
        get rootMargin() { return this.#rootMargin; }
        get thresholds() { return this.#thresholds; }
        observe(target) {
            if (target === null || typeof target !== "object" || !(target instanceof Element)) {
                throw new TypeError("parameter 1 is not of type 'Element'");
            }
            const observerState = state.get(this);
            if (observerState.targets.has(target)) return;
            observerState.targets.add(target);
            observerState.entries.push(new IntersectionObserverEntry({
                time: globalThis.performance?.now?.() ?? 0,
                rootBounds: this.#root === null
                    ? rectangle(globalThis.innerWidth, globalThis.innerHeight)
                    : rectangle(),
                isIntersecting: true,
                isVisible: true,
                intersectionRatio: 1,
                target,
            }));
            if (!observerState.scheduled) {
                observerState.scheduled = true;
                later(() => deliver(this), 0);
            }
        }
        unobserve(target) {
            const observerState = state.get(this);
            observerState.targets.delete(target);
            observerState.entries = observerState.entries.filter((entry) => entry.target !== target);
        }
        disconnect() {
            const observerState = state.get(this);
            observerState.targets.clear();
            observerState.entries = [];
        }
        takeRecords() {
            const observerState = state.get(this);
            const entries = observerState.entries;
            observerState.entries = [];
            return entries;
        }
    }

    Object.assign(globalThis, { IntersectionObserver, IntersectionObserverEntry });
})
