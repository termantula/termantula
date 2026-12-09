// How the page looks, as scripts see it: `getComputedStyle`, and the sizes
// and positions of elements (`getBoundingClientRect`, `offsetWidth`,
// `clientHeight`...). The browser works them out when a script asks, from
// the page as it is drawn (see rendering.rs).
// See https://drafts.csswg.org/cssom/#dom-window-getcomputedstyle and
// https://drafts.csswg.org/cssom-view/
//
// Scripts don't hear of scrolling yet: to them the page is always
// scrolled to the top (`scrollY` is 0), so positions on screen are
// positions on the page.
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js).
((internals) => {
    "use strict";
    const { native, idOf } = internals;
    const { DOMException, Element } = globalThis;

    // See https://drafts.fxtf.org/geometry/#domrect
    // Each rectangle's numbers, kept here so DOMRect can change them and
    // DOMRectReadOnly can't.
    const rects = new WeakMap();
    class DOMRectReadOnly {
        constructor(x = 0, y = 0, width = 0, height = 0) {
            rects.set(this, { x: Number(x), y: Number(y), width: Number(width), height: Number(height) });
        }
        static fromRect(other = {}) {
            return new this(other.x, other.y, other.width, other.height);
        }
        get x() { return rects.get(this).x; }
        get y() { return rects.get(this).y; }
        get width() { return rects.get(this).width; }
        get height() { return rects.get(this).height; }
        get top() { return Math.min(this.y, this.y + this.height); }
        get bottom() { return Math.max(this.y, this.y + this.height); }
        get left() { return Math.min(this.x, this.x + this.width); }
        get right() { return Math.max(this.x, this.x + this.width); }
        toJSON() {
            const { x, y, width, height, top, right, bottom, left } = this;
            return { x, y, width, height, top, right, bottom, left };
        }
    }
    class DOMRect extends DOMRectReadOnly {
        get x() { return rects.get(this).x; }
        set x(value) { rects.get(this).x = Number(value); }
        get y() { return rects.get(this).y; }
        set y(value) { rects.get(this).y = Number(value); }
        get width() { return rects.get(this).width; }
        set width(value) { rects.get(this).width = Number(value); }
        get height() { return rects.get(this).height; }
        set height(value) { rects.get(this).height = Number(value); }
    }

    // Where `element`'s box is: { x, y, width, height }, in pixels from
    // the top left of the page, or null if it has none (it isn't shown, or
    // isn't in the page). Borders take no room in it, as on screen.
    const boxOf = (element) => {
        const box = native.boxOf(idOf(element));
        if (box === null || box === undefined) return null;
        const [x, y, width, height] = box;
        return { x, y, width, height };
    };

    const isHtml = (element, name) => element.localName === name && native.isHtml(idOf(element));
    const isRoot = (element) => element === document.documentElement;
    const isBody = (element) => element === document.body;

    // The names `getComputedStyle` knows, as CSS writes them.
    const names = Object.freeze(native.computedProperties());
    const known = new Set(names);
    // `backgroundColor` is `background-color`; `cssFloat` is `float`.
    const dashed = (name) => (name === "cssFloat"
        ? "float"
        : name.replace(/[A-Z]/g, (letter) => "-" + letter.toLowerCase()));

    // See https://drafts.csswg.org/cssom/#the-cssstyledeclaration-interface
    // Only `getComputedStyle` makes these: they are read-only and live
    // (each read gives the value now).
    class CSSStyleDeclaration {
        constructor() { throw new TypeError("Illegal constructor"); }
    }
    const readOnly = () => {
        throw new DOMException(
            "These styles are computed, and can't be changed.", "NoModificationAllowedError");
    };

    const computed = (element, pseudo) => {
        // Boxes for pseudo-elements (`::before`) aren't made, so theirs
        // have no values.
        const value = (name) => (pseudo ? "" : native.computedStyle(idOf(element), name) ?? "");
        const methods = Object.create(CSSStyleDeclaration.prototype, {
            getPropertyValue: { value: (name) => value(String(name).toLowerCase()) },
            getPropertyPriority: { value: () => "" },
            setProperty: { value: readOnly },
            removeProperty: { value: readOnly },
            item: { value: (index) => names[Number(index) >>> 0] ?? "" },
            length: { get: () => names.length },
            cssText: { get: () => "", set: readOnly },
            parentRule: { value: null },
            [Symbol.iterator]: { value: () => names[Symbol.iterator]() },
        });
        return new Proxy(methods, {
            get(target, key, receiver) {
                if (typeof key === "symbol" || key in target) return Reflect.get(target, key, receiver);
                if (/^\d+$/.test(key)) return names[Number(key)];
                const name = key.includes("-") ? key : dashed(key);
                return value(name);
            },
            set(target, key) {
                if (typeof key === "symbol") return false;
                readOnly();
                return false;
            },
            has(target, key) {
                if (typeof key === "symbol" || key in target) return key in target;
                return known.has(key.includes("-") ? key : dashed(key));
            },
        });
    };

    function getComputedStyle(element, pseudo = null) {
        if (!(element instanceof Element)) {
            throw new TypeError("parameter 1 is not of type 'Element'");
        }
        const pseudoElement = pseudo === null || pseudo === undefined ? "" : String(pseudo);
        return computed(element, pseudoElement.startsWith(":") ? pseudoElement : "");
    }

    // The sizes and positions of elements, as integers where browsers
    // round them.
    // See https://drafts.csswg.org/cssom-view/#extensions-to-the-element-interface
    const rounded = (value) => Math.round(value);
    const geometry = {
        getBoundingClientRect() {
            const box = boxOf(this);
            return box === null
                ? new DOMRect()
                : new DOMRect(box.x - globalThis.scrollX, box.y - globalThis.scrollY, box.width, box.height);
        },
        getClientRects() {
            const box = boxOf(this);
            return box === null ? [] : [this.getBoundingClientRect()];
        },
        // See https://drafts.csswg.org/cssom-view/#dom-htmlelement-offsetparent
        get offsetParent() {
            if (boxOf(this) === null || isRoot(this) || isBody(this)) return null;
            const style = (element) => native.computedStyle(idOf(element), "position");
            if (style(this) === "fixed") return null;
            const positioned = style(this) !== "static";
            for (let node = this.parentElement; node !== null; node = node.parentElement) {
                if (style(node) !== "static") return node;
                if (isBody(node)) return node;
                if (!positioned && ["td", "th", "table"].some((name) => isHtml(node, name))) return node;
            }
            return null;
        },
        // From the parent's padding edge, or from the page's top left for
        // children of the body.
        get offsetTop() { return offset(this, "y"); },
        get offsetLeft() { return offset(this, "x"); },
        get offsetWidth() { return rounded(boxOf(this)?.width ?? 0); },
        get offsetHeight() { return rounded(boxOf(this)?.height ?? 0); },
        // The padding box, which is the border box, as borders take no
        // room (and there are no scroll bars). The root's is the viewport.
        get clientWidth() {
            if (isRoot(this)) return globalThis.innerWidth;
            return client(this, "width");
        },
        get clientHeight() {
            if (isRoot(this)) return globalThis.innerHeight;
            return client(this, "height");
        },
        get clientTop() { return 0; },
        get clientLeft() { return 0; },
        // What overflows isn't tracked: an element's content is its
        // padding box, but the page's is the whole page.
        get scrollWidth() {
            if (isRoot(this) || isBody(this)) return Math.max(rounded(native.pageSize()[0]), globalThis.innerWidth);
            return this.clientWidth;
        },
        get scrollHeight() {
            if (isRoot(this) || isBody(this)) return Math.max(rounded(native.pageSize()[1]), globalThis.innerHeight);
            return this.clientHeight;
        },
        get scrollTop() { return 0; },
        set scrollTop(_) {},
        get scrollLeft() { return 0; },
        set scrollLeft(_) {},
        scroll() {},
        scrollTo() {},
        scrollBy() {},
        scrollIntoView() {},
    };
    const offset = (element, axis) => {
        const box = boxOf(element);
        if (box === null || isBody(element)) return 0;
        const parent = element.offsetParent;
        if (parent === null || isBody(parent)) return rounded(box[axis]);
        const outer = boxOf(parent);
        return rounded(outer === null ? box[axis] : box[axis] - outer[axis]);
    };
    const client = (element, size) => {
        const box = boxOf(element);
        if (box === null || native.computedStyle(idOf(element), "display") === "inline") return 0;
        return rounded(box[size]);
    };
    Object.defineProperties(Element.prototype, Object.getOwnPropertyDescriptors(geometry));
    for (const name of Object.keys(geometry)) {
        Object.defineProperty(Element.prototype, name, { enumerable: false });
    }

    // The window's scrolling, which scripts don't hear of: always at the
    // top. Asking to scroll does nothing.
    for (const name of ["scrollX", "scrollY", "pageXOffset", "pageYOffset"]) {
        Object.defineProperty(globalThis, name, {
            configurable: true,
            enumerable: true,
            get: () => 0,
        });
    }
    for (const name of ["scroll", "scrollTo", "scrollBy"]) {
        globalThis[name] = function () {};
    }

    Object.assign(globalThis, {
        getComputedStyle, CSSStyleDeclaration, DOMRect, DOMRectReadOnly,
    });
})
