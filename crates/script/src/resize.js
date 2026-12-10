// `ResizeObserver`: pages ask to hear when elements change size, to fit
// what they draw to them.
// See https://drafts.csswg.org/resize-observer/
//
// Each element is reported once soon after `observe`, with its size, as in
// browsers. Sizes are looked at again after the document changes, when the
// window is resized and when something (an image) loads, and only those that
// changed are reported. Browsers look at every frame; this doesn't, so that
// a page with nothing left to do is still.
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js). It comes after rendering.js, whose sizes it uses.
((internals) => {
    "use strict";
    const { native } = internals;
    // Taken now, so a page that replaces them can't change what happens.
    const later = globalThis.setTimeout;
    const { DOMRectReadOnly, MutationObserver, getComputedStyle, Element } = globalThis;
    const watchedDocument = globalThis.document;
    const addListener = EventTarget.prototype.addEventListener;

    // How many times in a row sizes may change because of what the
    // observers' callbacks did, before the rest are left for later (as
    // browsers do, to stop a page that grows an element each time).
    const LOOP_LIMIT = 16;

    // See https://drafts.csswg.org/resize-observer/#resize-observer-size-interface
    const boxSize = (inlineSize, blockSize) => Object.freeze({ inlineSize, blockSize });

    // An element's size now: its border box and content box, and where
    // its content starts, inside its padding. (Borders take no room, as on
    // screen.)
    const measure = (target) => {
        const border = target.getBoundingClientRect();
        const style = getComputedStyle(target);
        const px = (name) => parseFloat(style[name]) || 0;
        const [left, top] = [px("paddingLeft"), px("paddingTop")];
        const width = Math.max(0, border.width - left - px("paddingRight"));
        const height = Math.max(0, border.height - top - px("paddingBottom"));
        return { border: [border.width, border.height], content: [width, height], left, top };
    };

    // See https://drafts.csswg.org/resize-observer/#resize-observer-entry-interface
    class ResizeObserverEntry {
        constructor(target, size) {
            const ratio = globalThis.devicePixelRatio ?? 1;
            const [width, height] = size.content;
            Object.assign(this, {
                target,
                contentRect: new DOMRectReadOnly(size.left, size.top, width, height),
                borderBoxSize: Object.freeze([boxSize(...size.border)]),
                contentBoxSize: Object.freeze([boxSize(width, height)]),
                devicePixelContentBoxSize: Object.freeze([
                    boxSize(Math.round(width * ratio), Math.round(height * ratio)),
                ]),
            });
        }
    }

    // Each observer's callback and elements, each with the box it is
    // watched by and the size of that box last reported (null before the
    // first time).
    const state = new WeakMap();
    // The observers watching any element, which must be kept while they do.
    const active = new Set();

    // Whether a look at the sizes is coming, and how many in a row have
    // followed callbacks that changed something.
    let scheduled = false;
    let chained = 0;
    let afterDelivery = false;

    const schedule = () => {
        if (scheduled) return;
        chained = afterDelivery ? chained + 1 : 0;
        if (chained > LOOP_LIMIT) {
            native.report(new Error(
                "ResizeObserver loop completed with undelivered notifications."));
            chained = 0;
            afterDelivery = false;
            return;
        }
        scheduled = true;
        later(check, 0);
    };

    // Looks at the sizes of all the elements observed, and tells each
    // observer of those that changed.
    const check = () => {
        scheduled = false;
        afterDelivery = false;
        for (const observer of [...active]) {
            const { callback, targets } = state.get(observer);
            const entries = [];
            for (const [target, watch] of targets) {
                const size = measure(target);
                const observed = watch.box === "border-box" ? size.border : size.content;
                const last = watch.last;
                if (last !== null && last[0] === observed[0] && last[1] === observed[1]) continue;
                watch.last = observed;
                entries.push(new ResizeObserverEntry(target, size));
            }
            if (entries.length === 0) continue;
            afterDelivery = true;
            try {
                callback.call(observer, entries, observer);
            } catch (error) {
                native.report(error);
            }
        }
    };

    // Starts watching the page for changes that may change sizes, the
    // first time anything is observed.
    let watching = false;
    const watch = () => {
        if (watching) return;
        watching = true;
        new MutationObserver(schedule).observe(watchedDocument, {
            subtree: true, childList: true, attributes: true, characterData: true,
        });
        addListener.call(globalThis, "resize", schedule);
        addListener.call(watchedDocument, "load", schedule, true);
    };

    // See https://drafts.csswg.org/resize-observer/#resize-observer-interface
    class ResizeObserver {
        constructor(callback) {
            if (typeof callback !== "function") {
                throw new TypeError("parameter 1 is not of type 'ResizeObserverCallback'");
            }
            state.set(this, { callback, targets: new Map() });
        }
        observe(target, options = {}) {
            if (!(target instanceof Element)) {
                throw new TypeError("parameter 1 is not of type 'Element'");
            }
            const box = String(options?.box ?? "content-box");
            if (!["content-box", "border-box", "device-pixel-content-box"].includes(box)) {
                throw new TypeError(`'${box}' is not a valid box`);
            }
            state.get(this).targets.set(target, { box, last: null });
            active.add(this);
            watch();
            schedule();
        }
        unobserve(target) {
            const { targets } = state.get(this);
            targets.delete(target);
            if (targets.size === 0) active.delete(this);
        }
        disconnect() {
            state.get(this).targets.clear();
            active.delete(this);
        }
    }

    Object.assign(globalThis, { ResizeObserver, ResizeObserverEntry });
})
