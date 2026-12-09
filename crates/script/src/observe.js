// `MutationObserver`: pages ask to hear of changes to part of the tree,
// and get them, gathered into `MutationRecord`s, once the script making
// them has finished (in a microtask).
// See https://dom.spec.whatwg.org/#mutation-observers
//
// dom.js tells `hooks.mutated` of each change, but only while some
// observer is registered: until then, changes cost nothing more.
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js).
((internals) => {
    "use strict";
    const { hooks, native } = internals;

    // See https://dom.spec.whatwg.org/#interface-mutationrecord
    class MutationRecord {
        constructor() { throw new TypeError("Illegal constructor"); }
    }
    const makeRecord = (type, target, details) => Object.freeze(Object.assign(
        Object.create(MutationRecord.prototype),
        {
            type,
            target,
            addedNodes: Object.freeze(details.addedNodes ?? []),
            removedNodes: Object.freeze(details.removedNodes ?? []),
            previousSibling: details.previousSibling ?? null,
            nextSibling: details.nextSibling ?? null,
            attributeName: details.attributeName ?? null,
            attributeNamespace: null,
            oldValue: details.oldValue ?? null,
        },
    ));

    // For each node observed, its registrations: an observer and what it
    // asked for.
    const registrations = new Map();
    // Each observer's records not yet delivered, and its callback.
    const state = new WeakMap();
    // Observers with records to deliver, in the order they were made.
    let pending = [];
    let scheduled = false;

    const deliver = () => {
        scheduled = false;
        const observers = pending.sort((a, b) => state.get(a).order - state.get(b).order);
        pending = [];
        for (const observer of observers) {
            const records = observer.takeRecords();
            if (records.length === 0) continue;
            try {
                state.get(observer).callback.call(observer, records, observer);
            } catch (error) {
                native.report(error);
            }
        }
    };

    // A change of `type` to `target`: a record for each observer that
    // asked to hear of it, at `target` or (with `subtree`) above it.
    // See https://dom.spec.whatwg.org/#queueing-a-mutation-record
    const mutated = (type, target, details) => {
        const interested = new Map();
        for (let node = target; node !== null; node = node.parentNode) {
            for (const { observer, options } of registrations.get(node) ?? []) {
                if (node !== target && !options.subtree) continue;
                if (type === "attributes") {
                    if (!options.attributes) continue;
                    if (options.attributeFilter && !options.attributeFilter.includes(details.attributeName)) {
                        continue;
                    }
                }
                if (type === "characterData" && !options.characterData) continue;
                if (type === "childList" && !options.childList) continue;
                const wantsOld = type === "attributes" ? options.attributeOldValue
                    : type === "characterData" ? options.characterDataOldValue
                    : false;
                if (!interested.has(observer) || wantsOld) interested.set(observer, wantsOld);
            }
        }
        for (const [observer, wantsOld] of interested) {
            const record = makeRecord(type, target, {
                ...details,
                oldValue: wantsOld ? details.oldValue : null,
            });
            const observerState = state.get(observer);
            observerState.records.push(record);
            if (!pending.includes(observer)) pending.push(observer);
        }
        if (interested.size > 0 && !scheduled) {
            scheduled = true;
            Promise.resolve().then(deliver);
        }
    };

    let made = 0;

    // See https://dom.spec.whatwg.org/#interface-mutationobserver
    class MutationObserver {
        constructor(callback) {
            if (typeof callback !== "function") {
                throw new TypeError("parameter 1 is not of type 'MutationCallback'");
            }
            state.set(this, { callback, records: [], order: made++, nodes: new Set() });
        }
        observe(target, options = {}) {
            const node = target;
            if (node === null || typeof node !== "object" || !(node instanceof Node)) {
                throw new TypeError("parameter 1 is not of type 'Node'");
            }
            const asked = { ...options };
            if ((asked.attributeOldValue !== undefined || asked.attributeFilter !== undefined)
                && asked.attributes === undefined) {
                asked.attributes = true;
            }
            if (asked.characterDataOldValue !== undefined && asked.characterData === undefined) {
                asked.characterData = true;
            }
            if (!asked.childList && !asked.attributes && !asked.characterData) {
                throw new TypeError(
                    "The options must ask for at least one of 'childList', 'attributes' "
                    + "or 'characterData'.");
            }
            if (asked.attributeOldValue && !asked.attributes) {
                throw new TypeError("'attributeOldValue' needs 'attributes'.");
            }
            if (asked.attributeFilter !== undefined && !asked.attributes) {
                throw new TypeError("'attributeFilter' needs 'attributes'.");
            }
            if (asked.characterDataOldValue && !asked.characterData) {
                throw new TypeError("'characterDataOldValue' needs 'characterData'.");
            }
            const settings = {
                childList: Boolean(asked.childList),
                attributes: Boolean(asked.attributes),
                characterData: Boolean(asked.characterData),
                subtree: Boolean(asked.subtree),
                attributeOldValue: Boolean(asked.attributeOldValue),
                characterDataOldValue: Boolean(asked.characterDataOldValue),
                attributeFilter: asked.attributeFilter === undefined
                    ? null
                    : [...asked.attributeFilter].map((name) => String(name)),
            };
            // Observing a node again replaces what was asked for it.
            const list = registrations.get(node) ?? [];
            const existing = list.find((registration) => registration.observer === this);
            if (existing) existing.options = settings;
            else list.push({ observer: this, options: settings });
            registrations.set(node, list);
            state.get(this).nodes.add(node);
            hooks.mutated = mutated;
        }
        disconnect() {
            const observerState = state.get(this);
            for (const node of observerState.nodes) {
                const list = (registrations.get(node) ?? [])
                    .filter((registration) => registration.observer !== this);
                if (list.length > 0) registrations.set(node, list);
                else registrations.delete(node);
            }
            observerState.nodes.clear();
            observerState.records = [];
            if (registrations.size === 0) delete hooks.mutated;
        }
        takeRecords() {
            const observerState = state.get(this);
            const records = observerState.records;
            observerState.records = [];
            return records;
        }
    }

    Object.assign(globalThis, { MutationObserver, MutationRecord });
})
