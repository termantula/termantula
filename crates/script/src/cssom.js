// The CSS object model: the page's stylesheets as objects. `<style>` and
// `<link>` elements' `sheet`, `document.styleSheets`, and each sheet's
// rules (`cssRules`), which scripts read and change with `insertRule` and
// `deleteRule`. The browser keeps the sheets (see sheets.rs), and styles
// the page with what scripts did to them.
// See https://drafts.csswg.org/cssom/
//
// A rule's `cssText` is its text as written, not as browsers write it out
// again. Style rules have `selectorText`, but not `style`.
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js).
((internals) => {
    "use strict";
    const { native, wrap, idOf } = internals;
    const { DOMException, Document, HTMLStyleElement, HTMLLinkElement } = globalThis;

    // Objects of these classes are made here alone.
    let making = false;
    const make = (prototype, fields) => {
        making = true;
        try {
            return Object.assign(Object.create(prototype), fields);
        } finally {
            making = false;
        }
    };
    const illegal = () => {
        if (!making) throw new TypeError("Illegal constructor");
    };

    // An array-like list, with `item` and `length`, as the CSSOM's lists
    // are. It is a copy: it doesn't change when the sheet does.
    const listOf = (prototype, items) => {
        const list = Object.create(prototype);
        items.forEach((item, at) => {
            Object.defineProperty(list, at, { value: item, enumerable: true });
        });
        Object.defineProperty(list, "length", { value: items.length });
        return Object.freeze(list);
    };
    const listMethods = {
        item(index) {
            return this[index >>> 0] ?? null;
        },
        *[Symbol.iterator]() {
            for (let at = 0; at < this.length; at++) yield this[at];
        },
    };

    // ---- Rules ----

    const owners = new WeakMap(); // rule or list → its sheet

    class CSSRule {
        constructor() { illegal(); }
        get cssText() { return this._text; }
        set cssText(_) {} // Setting it does nothing, as in browsers.
        get type() { return 0; }
        get parentStyleSheet() { return owners.get(this) ?? null; }
        get parentRule() { return null; }
    }
    const ruleTypes = {
        STYLE_RULE: 1, CHARSET_RULE: 2, IMPORT_RULE: 3, MEDIA_RULE: 4,
        FONT_FACE_RULE: 5, PAGE_RULE: 6, KEYFRAMES_RULE: 7, KEYFRAME_RULE: 8,
        NAMESPACE_RULE: 10, SUPPORTS_RULE: 12,
    };
    for (const [name, value] of Object.entries(ruleTypes)) {
        Object.defineProperty(CSSRule, name, { value, enumerable: true });
        Object.defineProperty(CSSRule.prototype, name, { value, enumerable: true });
    }

    // The part of `text` before its block, or all of it.
    const prelude = (text) => {
        const brace = text.indexOf("{");
        return (brace < 0 ? text : text.slice(0, brace)).trim();
    };

    class CSSStyleRule extends CSSRule {
        get type() { return 1; }
        get selectorText() { return prelude(this._text); }
    }
    class CSSImportRule extends CSSRule {
        get type() { return 3; }
    }
    class CSSMediaRule extends CSSRule {
        get type() { return 4; }
        get conditionText() { return prelude(this._text).replace(/^@media\s*/i, ""); }
        get media() { return mediaList(this.conditionText); }
    }
    class CSSFontFaceRule extends CSSRule {
        get type() { return 5; }
    }
    class CSSPageRule extends CSSRule {
        get type() { return 6; }
    }
    class CSSKeyframesRule extends CSSRule {
        get type() { return 7; }
        get name() { return prelude(this._text).replace(/^@[\w-]*keyframes\s*/i, ""); }
    }
    class CSSNamespaceRule extends CSSRule {
        get type() { return 10; }
    }
    class CSSSupportsRule extends CSSRule {
        get type() { return 12; }
        get conditionText() { return prelude(this._text).replace(/^@supports\s*/i, ""); }
    }

    // The class of the rule written `text`.
    const ruleClass = (text) => {
        const at = /^@([\w-]+)/.exec(text);
        if (at === null) return CSSStyleRule;
        const name = at[1].toLowerCase();
        if (name === "import") return CSSImportRule;
        if (name === "media") return CSSMediaRule;
        if (name === "font-face") return CSSFontFaceRule;
        if (name === "page") return CSSPageRule;
        if (name.endsWith("keyframes")) return CSSKeyframesRule;
        if (name === "namespace") return CSSNamespaceRule;
        if (name === "supports") return CSSSupportsRule;
        return CSSRule;
    };

    class CSSRuleList {
        constructor() { illegal(); }
    }
    Object.assign(CSSRuleList.prototype, listMethods);

    // ---- Media lists ----

    class MediaList {
        constructor() { illegal(); }
        get mediaText() { return this._text; }
        get length() { return this._media.length; }
        item(index) { return this._media[index >>> 0] ?? null; }
        toString() { return this._text; }
    }
    const mediaList = (text) => {
        const media = text.split(",").map((medium) => medium.trim()).filter((medium) => medium);
        return make(MediaList.prototype, { _text: media.join(", "), _media: media });
    };

    // ---- Sheets ----

    // Whether `owner`, a `<link>`, links to a stylesheet from another
    // origin, whose rules the page may not see.
    const fromElsewhere = (owner) => {
        if (!(owner instanceof HTMLLinkElement)) return false;
        try {
            return new URL(owner.href).origin !== location.origin;
        } catch (_) {
            return true;
        }
    };

    class StyleSheet {
        constructor() { illegal(); }
        get type() { return "text/css"; }
        get ownerNode() { return this._owner; }
        get href() {
            return this._owner instanceof HTMLLinkElement ? this._owner.href : null;
        }
        get title() { return this._owner.getAttribute("title"); }
        get media() { return mediaList(this._owner.getAttribute("media") ?? ""); }
        get parentStyleSheet() { return null; }
        get disabled() { return false; }
        set disabled(_) {}
    }

    class CSSStyleSheet extends StyleSheet {
        get ownerRule() { return null; }

        get cssRules() {
            const id = this._readable();
            const texts = native.sheetRules(id) ?? [];
            const rules = texts.map((text) => {
                const rule = make(ruleClass(text).prototype, { _text: text });
                owners.set(rule, this);
                return rule;
            });
            return listOf(CSSRuleList.prototype, rules);
        }
        get rules() { return this.cssRules; }

        // Puts `rule`, the text of one rule, in at `index`, and returns
        // where it went.
        insertRule(rule, index = 0) {
            if (arguments.length === 0) {
                throw new TypeError("insertRule needs a rule");
            }
            const at = Number(index) >>> 0;
            this._check(native.insertSheetRule(this._readable(), String(rule), at), rule);
            return at;
        }

        deleteRule(index) {
            if (arguments.length === 0) {
                throw new TypeError("deleteRule needs an index");
            }
            this._check(native.deleteSheetRule(this._readable(), Number(index) >>> 0));
        }

        // The old names, still used.
        addRule(selector = "undefined", style = "undefined", index) {
            const at = index === undefined ? native.sheetRules(this._readable())?.length ?? 0 : index;
            this.insertRule(`${selector} { ${style} }`, at);
            return -1;
        }
        removeRule(index = 0) {
            this.deleteRule(index);
        }

        // The owner's id, if the page may see the sheet's rules.
        _readable() {
            if (fromElsewhere(this._owner)) {
                throw new DOMException(
                    "The rules of a stylesheet from another site can't be read",
                    "SecurityError",
                );
            }
            return idOf(this._owner);
        }

        // Throws the exception named `error`, if any.
        _check(error, rule) {
            if (error === null || error === undefined) return;
            const messages = {
                SyntaxError: `Not one CSS rule: ${rule}`,
                IndexSizeError: "There is no rule at that index",
                InvalidStateError: "The stylesheet is no longer in the page",
            };
            throw new DOMException(messages[error] ?? error, error);
        }
    }

    // The sheet of each element, the same object while it has one.
    const sheets = new WeakMap();
    const sheetOf = (element) => {
        let sheet = sheets.get(element);
        if (sheet === undefined) {
            sheet = make(CSSStyleSheet.prototype, { _owner: element });
            sheets.set(element, sheet);
        }
        return sheet;
    };
    // The elements that have sheets, in order.
    const ownerElements = () => native.sheetOwners().map(wrap);

    for (const element of [HTMLStyleElement, HTMLLinkElement]) {
        Object.defineProperty(element.prototype, "sheet", {
            configurable: true,
            enumerable: true,
            get() {
                return ownerElements().includes(this) ? sheetOf(this) : null;
            },
        });
    }

    class StyleSheetList {
        constructor() { illegal(); }
    }
    Object.assign(StyleSheetList.prototype, listMethods);

    Object.defineProperty(Document.prototype, "styleSheets", {
        configurable: true,
        enumerable: true,
        get() {
            return listOf(StyleSheetList.prototype, ownerElements().map(sheetOf));
        },
    });

    // `CSS.supports(property, value)` and `CSS.supports(condition)`, as
    // `@supports` answers, and `CSS.escape`, which makes any text an
    // identifier a selector can hold (`#${CSS.escape(id)}`).
    // See https://drafts.csswg.org/css-conditional-3/#the-css-namespace and
    // https://drafts.csswg.org/cssom/#the-css.escape()-method
    const CSS = {
        supports(...args) {
            if (args.length === 0) throw new TypeError("CSS.supports needs an argument");
            if (args.length >= 2) return native.supportsDeclaration(String(args[0]), String(args[1]));
            // A bare declaration, without its brackets, is allowed too.
            const condition = String(args[0]);
            return native.supportsCondition(condition) || native.supportsCondition(`(${condition})`);
        },
        escape(value) {
            if (arguments.length === 0) throw new TypeError("CSS.escape needs an argument");
            const text = String(value);
            let escaped = "";
            for (let index = 0; index < text.length; index++) {
                const unit = text.charCodeAt(index);
                const char = text[index];
                const hex = () => `\\${unit.toString(16)} `;
                if (unit === 0) escaped += "\uFFFD";
                else if ((unit >= 0x1 && unit <= 0x1f) || unit === 0x7f) escaped += hex();
                else if (index === 0 && unit >= 0x30 && unit <= 0x39) escaped += hex();
                else if (index === 1 && unit >= 0x30 && unit <= 0x39 && text[0] === "-") escaped += hex();
                else if (index === 0 && char === "-" && text.length === 1) escaped += "\\-";
                else if (unit >= 0x80 || /[-_0-9A-Za-z]/.test(char)) escaped += char;
                else escaped += `\\${char}`;
            }
            return escaped;
        },
    };

    Object.assign(globalThis, {
        CSS,
        StyleSheet, CSSStyleSheet, StyleSheetList, MediaList, CSSRuleList, CSSRule,
        CSSStyleRule, CSSImportRule, CSSMediaRule, CSSFontFaceRule, CSSPageRule,
        CSSKeyframesRule, CSSNamespaceRule, CSSSupportsRule,
    });
})
