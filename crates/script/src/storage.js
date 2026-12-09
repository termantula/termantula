// `localStorage` and `sessionStorage`: text a page keeps in the browser,
// under text keys, for its origin. `localStorage` lasts between runs and
// is shared by every tab; `sessionStorage` lasts as long as the tab.
// See https://html.spec.whatwg.org/multipage/webstorage.html
//
// Items can also be read and written as properties
// (`localStorage.theme = "dark"`), so each storage object is a Proxy that
// turns property access into `getItem`, `setItem` and `removeItem`.
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js).
((internals) => {
    "use strict";
    const { native } = internals;
    const DOMException = globalThis.DOMException;
    // Keys and values as text the browser can keep: lone surrogates, which
    // aren't Unicode, become U+FFFD. Taken now, so pages can't change it.
    const toWellFormed = Function.prototype.call.bind(String.prototype.toWellFormed);
    const text = (value) => toWellFormed(String(value));

    // Which store each storage object is: 0 for local, 1 for session.
    const areas = new WeakMap();
    const areaOf = (storage) => {
        const area = areas.get(storage);
        if (area === undefined) throw new TypeError("Illegal invocation");
        return area;
    };
    const needs = (count, given, name) => {
        if (given < count) {
            throw new TypeError(`Failed to execute '${name}' on 'Storage': ${count} argument${count > 1 ? "s" : ""} required.`);
        }
    };

    // See https://html.spec.whatwg.org/multipage/webstorage.html#the-storage-interface
    class Storage {
        constructor() { throw new TypeError("Illegal constructor"); }
        get length() { return native.storageLength(areaOf(this)); }
        key(index) {
            needs(1, arguments.length, "key");
            const keys = native.storageKeys(areaOf(this));
            // As WebIDL's `unsigned long`: wraps, so -1 is a large number.
            return keys[Number(index) >>> 0] ?? null;
        }
        getItem(key) {
            needs(1, arguments.length, "getItem");
            return native.storageGet(areaOf(this), text(key)) ?? null;
        }
        setItem(key, value) {
            needs(2, arguments.length, "setItem");
            if (!native.storageSet(areaOf(this), text(key), text(value))) {
                throw new DOMException(
                    `Setting the value of '${String(key)}' exceeded the quota.`,
                    "QuotaExceededError");
            }
        }
        removeItem(key) {
            needs(1, arguments.length, "removeItem");
            native.storageRemove(areaOf(this), text(key));
        }
        clear() { native.storageClear(areaOf(this)); }
    }

    // Whether `name` is one of Storage's own members (or Object's), which
    // win over items of the same name when read.
    const builtIn = (name) => name in Storage.prototype;

    const make = (area) => {
        const target = Object.create(Storage.prototype);
        const has = (name) => (native.storageGet(area, text(name)) ?? null) !== null;
        const storage = new Proxy(target, {
            get(target, name, receiver) {
                if (typeof name === "symbol" || builtIn(name)) {
                    return Reflect.get(target, name, receiver);
                }
                return native.storageGet(area, text(name)) ?? undefined;
            },
            set(target, name, value, receiver) {
                if (typeof name === "symbol") return Reflect.set(target, name, value, receiver);
                Storage.prototype.setItem.call(storage, name, value);
                return true;
            },
            has(target, name) {
                if (typeof name === "symbol" || builtIn(name)) return Reflect.has(target, name);
                return has(name);
            },
            deleteProperty(target, name) {
                if (typeof name === "symbol") return Reflect.deleteProperty(target, name);
                native.storageRemove(area, text(name));
                return true;
            },
            ownKeys(target) {
                return [...native.storageKeys(area), ...Reflect.ownKeys(target)];
            },
            getOwnPropertyDescriptor(target, name) {
                if (typeof name === "symbol" || builtIn(name) || !has(name)) {
                    return Reflect.getOwnPropertyDescriptor(target, name);
                }
                return {
                    value: native.storageGet(area, text(name)),
                    writable: true,
                    enumerable: true,
                    configurable: true,
                };
            },
            defineProperty(target, name, descriptor) {
                if (typeof name === "symbol") return Reflect.defineProperty(target, name, descriptor);
                Storage.prototype.setItem.call(storage, name, descriptor.value);
                return true;
            },
        });
        areas.set(storage, area);
        return storage;
    };

    // Made when first asked for. A page whose origin can't use storage
    // (a `data:` URL's, for example) gets a SecurityError, as in browsers.
    const stores = [];
    for (const [name, area] of [["localStorage", 0], ["sessionStorage", 1]]) {
        Object.defineProperty(globalThis, name, {
            configurable: true,
            enumerable: true,
            get() {
                if (!native.storageAllowed()) {
                    throw new DOMException(
                        `Failed to read the '${name}' property from 'Window': access is denied for this document.`,
                        "SecurityError");
                }
                stores[area] ??= make(area);
                return stores[area];
            },
        });
    }

    Object.assign(globalThis, { Storage });
})
