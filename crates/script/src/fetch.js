// Requests from scripts: fetch() with Headers, Request and Response;
// XMLHttpRequest; and AbortController, to stop them.
// See https://fetch.spec.whatwg.org/ and https://xhr.spec.whatwg.org/
//
// The browser makes the requests, in the background: `native.fetch` asks
// it to and returns a number for the request, and `internals.fetched`
// hands back the answer, with that number, once it has come. Whether a
// page may read an answer from another site (CORS) is the browser's to
// decide; a request it refuses fails here as a network error does.
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js).
((internals) => {
    "use strict";
    const { native, dispatch, trusted, defineHandlers } = internals;
    const { EventTarget, Event, DOMException } = globalThis;

    // ---- Headers ----

    // See https://fetch.spec.whatwg.org/#concept-header-name
    const TOKEN = /^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/;
    const headerName = (name) => {
        name = String(name);
        if (!TOKEN.test(name)) throw new TypeError(`'${name}' is not a valid header name`);
        return name.toLowerCase();
    };
    // Values lose the spaces around them, and may not hold line breaks.
    const headerValue = (value) => {
        value = String(value).replace(/^[\t\n\r ]+|[\t\n\r ]+$/g, "");
        if (/[\0\r\n]/.test(value) || /[^\u0000-ÿ]/.test(value)) {
            throw new TypeError(`'${value}' is not a valid header value`);
        }
        return value;
    };

    // The headers objects that can't be changed: a response's.
    const frozenHeaders = new WeakSet();
    // Each Headers' list of names (in lower case) and values, in order.
    const headerLists = new WeakMap();

    class Headers {
        constructor(init = undefined) {
            headerLists.set(this, []);
            if (init === undefined || init === null) return;
            if (init instanceof Headers) {
                for (const [name, value] of headerLists.get(init)) this.append(name, value);
            } else if (typeof init[Symbol.iterator] === "function") {
                for (const pair of init) {
                    const [name, value, ...rest] = [...pair];
                    if (rest.length > 0 || value === undefined) {
                        throw new TypeError("Each header must be a name and a value");
                    }
                    this.append(name, value);
                }
            } else if (typeof init === "object") {
                for (const name of Object.keys(init)) this.append(name, init[name]);
            } else {
                throw new TypeError("Headers must be an object or a list of pairs");
            }
        }
        #change() {
            if (frozenHeaders.has(this)) throw new TypeError("These headers can't be changed");
            return headerLists.get(this);
        }
        append(name, value) {
            this.#change().push([headerName(name), headerValue(value)]);
        }
        delete(name) {
            name = headerName(name);
            const list = this.#change();
            headerLists.set(this, list.filter(([other]) => other !== name));
        }
        get(name) {
            name = headerName(name);
            const values = headerLists.get(this)
                .filter(([other]) => other === name)
                .map(([, value]) => value);
            return values.length === 0 ? null : values.join(", ");
        }
        getSetCookie() { return []; }
        has(name) {
            name = headerName(name);
            return headerLists.get(this).some(([other]) => other === name);
        }
        set(name, value) {
            name = headerName(name);
            value = headerValue(value);
            const list = this.#change();
            const index = list.findIndex(([other]) => other === name);
            if (index === -1) {
                list.push([name, value]);
            } else {
                list[index] = [name, value];
                headerLists.set(this, list.filter(([other], at) => other !== name || at === index));
            }
        }
        // Sorted by name, each name once with its values joined.
        * entries() {
            const names = [...new Set(headerLists.get(this).map(([name]) => name))].sort();
            for (const name of names) yield [name, this.get(name)];
        }
        * keys() { for (const [name] of this.entries()) yield name; }
        * values() { for (const [, value] of this.entries()) yield value; }
        [Symbol.iterator]() { return this.entries(); }
        forEach(callback, thisArg = undefined) {
            for (const [name, value] of this.entries()) callback.call(thisArg, value, name, this);
        }
    }
    const listOf = (headers) => headerLists.get(headers);

    // ---- Bodies ----

    // A body a script gives, as what is sent: a string or a list of bytes,
    // and the Content-Type it implies, if any.
    // See https://fetch.spec.whatwg.org/#concept-bodyinit-extract
    const extractBody = (body) => {
        if (body === undefined || body === null) return { data: null, type: null };
        if (body instanceof ArrayBuffer) {
            return { data: Array.from(new Uint8Array(body)), type: null };
        }
        if (body instanceof Blob) {
            return { data: Array.from(internals.blobBytes(body)), type: body.type || null };
        }
        if (body instanceof FormData) {
            const { bytes, type } = internals.multipart(body);
            return { data: Array.from(bytes), type };
        }
        if (ArrayBuffer.isView(body)) {
            const bytes = new Uint8Array(body.buffer, body.byteOffset, body.byteLength);
            return { data: Array.from(bytes), type: null };
        }
        if (typeof URLSearchParams === "function" && body instanceof URLSearchParams) {
            return {
                data: String(body),
                type: "application/x-www-form-urlencoded;charset=UTF-8",
            };
        }
        return { data: String(body), type: "text/plain;charset=UTF-8" };
    };

    // A body to read: its text, its bytes, or both, each worked out from
    // the other when first needed.
    class BodyData {
        constructor(text, bytes) {
            this.text = text;
            this.bytes = bytes;
        }
        static from(data) {
            if (data === null) return new BodyData("", null);
            return typeof data === "string"
                ? new BodyData(data, null)
                : new BodyData(null, new Uint8Array(data).buffer);
        }
        asText() {
            if (this.text === null) {
                this.text = native.decodeUtf8(Array.from(new Uint8Array(this.bytes)));
            }
            return this.text;
        }
        asBytes() {
            if (this.bytes === null) this.bytes = native.encodeUtf8(this.text);
            return this.bytes.slice(0);
        }
    }

    // What Request and Response share: reading the body, once.
    // See https://fetch.spec.whatwg.org/#body-mixin
    const bodyState = new WeakMap();
    const consume = (object) => {
        const state = bodyState.get(object);
        if (state.used) return Promise.reject(new TypeError("The body has already been read"));
        state.used = true;
        return Promise.resolve(state.data);
    };
    const defineBody = (prototype) => {
        Object.assign(prototype, {
            text() { return consume(this).then((data) => data.asText()); },
            json() { return consume(this).then((data) => JSON.parse(data.asText())); },
            arrayBuffer() { return consume(this).then((data) => data.asBytes()); },
            bytes() { return consume(this).then((data) => new Uint8Array(data.asBytes())); },
            blob() {
                const type = this.headers.get("content-type") ?? "";
                return consume(this).then((data) => new Blob([data.asBytes()], { type }));
            },
        });
        Object.defineProperty(prototype, "bodyUsed", {
            configurable: true,
            get() { return bodyState.get(this).used; },
        });
        Object.defineProperty(prototype, "body", {
            configurable: true,
            // Streams are not supported.
            get() { return null; },
        });
    };

    // ---- Request ----

    const METHODS = ["DELETE", "GET", "HEAD", "OPTIONS", "POST", "PUT"];
    // See https://fetch.spec.whatwg.org/#concept-method-normalize
    const normalizeMethod = (method) => {
        method = String(method);
        if (!TOKEN.test(method)) throw new TypeError(`'${method}' is not a valid method`);
        const upper = method.toUpperCase();
        if (["CONNECT", "TRACE", "TRACK"].includes(upper)) {
            throw new TypeError(`'${method}' is not allowed`);
        }
        return METHODS.includes(upper) ? upper : method;
    };
    // `value` if it is one of `allowed`, else a TypeError.
    const oneOf = (value, allowed, what) => {
        value = String(value);
        if (!allowed.includes(value)) throw new TypeError(`'${value}' is not a valid ${what}`);
        return value;
    };
    const resolve = (url) => {
        const resolved = native.resolveUrl(String(url));
        if (resolved == null) throw new TypeError(`'${url}' is not a valid URL`);
        return resolved;
    };

    const requestState = new WeakMap();

    class Request {
        constructor(input, init = {}) {
            init = init ?? {};
            const from = input instanceof Request ? requestState.get(input) : null;
            const state = from === null
                ? {
                    url: resolve(input), method: "GET", headers: new Headers(),
                    mode: "cors", credentials: "same-origin", redirect: "follow", signal: null,
                }
                : { ...from, headers: new Headers(from.headers) };
            if (init.method !== undefined) state.method = normalizeMethod(init.method);
            if (init.headers !== undefined) state.headers = new Headers(init.headers);
            if (init.mode !== undefined) {
                state.mode = oneOf(init.mode, ["cors", "no-cors", "same-origin"], "mode");
            }
            if (init.credentials !== undefined) {
                state.credentials = oneOf(
                    init.credentials, ["omit", "same-origin", "include"], "credentials mode");
            }
            if (init.redirect !== undefined) {
                state.redirect = oneOf(init.redirect, ["follow", "error", "manual"], "redirect mode");
            }
            if (init.signal !== undefined) state.signal = init.signal;
            let data = from === null ? null : bodyState.get(input).data.raw ?? null;
            if (init.body !== undefined && init.body !== null) {
                if (state.method === "GET" || state.method === "HEAD") {
                    throw new TypeError("A GET or HEAD request can't have a body");
                }
                const body = extractBody(init.body);
                data = body.data;
                if (body.type !== null && !state.headers.has("content-type")) {
                    state.headers.set("content-type", body.type);
                }
            }
            if (state.mode === "no-cors"
                && !["GET", "HEAD", "POST"].includes(state.method)) {
                throw new TypeError(`'${state.method}' can't be used in no-cors mode`);
            }
            if (state.signal === null) state.signal = new AbortController().signal;
            requestState.set(this, state);
            const body = BodyData.from(data);
            body.raw = data;
            bodyState.set(this, { used: false, data: body });
        }
        get url() { return requestState.get(this).url; }
        get method() { return requestState.get(this).method; }
        get headers() { return requestState.get(this).headers; }
        get mode() { return requestState.get(this).mode; }
        get credentials() { return requestState.get(this).credentials; }
        get redirect() { return requestState.get(this).redirect; }
        get signal() { return requestState.get(this).signal; }
        get cache() { return "default"; }
        get referrer() { return "about:client"; }
        get destination() { return ""; }
        clone() {
            if (this.bodyUsed) throw new TypeError("The body has already been read");
            return new Request(this);
        }
    }
    defineBody(Request.prototype);

    // ---- Response ----

    const responseState = new WeakMap();
    // What the next Response made by `makeResponse` is, instead of what
    // its constructor's arguments say.
    let building = null;

    class Response {
        constructor(body = null, init = {}) {
            init = init ?? {};
            if (building !== null) {
                const answer = building;
                building = null;
                const headers = new Headers(answer.headers);
                frozenHeaders.add(headers);
                responseState.set(this, {
                    type: answer.type, url: answer.url, redirected: answer.redirected,
                    status: answer.status, statusText: answer.statusText, headers,
                });
                bodyState.set(this, { used: false, data: new BodyData(answer.text, answer.bytes) });
                return;
            }
            const status = init.status === undefined ? 200 : Number(init.status);
            if (!Number.isInteger(status) || status < 200 || status > 599) {
                throw new RangeError(`${init.status} is not a valid status`);
            }
            const headers = new Headers(init.headers);
            const extracted = extractBody(body);
            if (extracted.type !== null && !headers.has("content-type")) {
                headers.set("content-type", extracted.type);
            }
            frozenHeaders.add(headers);
            responseState.set(this, {
                type: "default", url: "", redirected: false, status,
                statusText: init.statusText === undefined ? "" : String(init.statusText), headers,
            });
            bodyState.set(this, { used: false, data: BodyData.from(extracted.data) });
        }
        static error() {
            const response = makeResponse({
                type: "error", url: "", redirected: false, status: 0, statusText: "",
                headers: [], text: "", bytes: null,
            });
            return response;
        }
        static json(data, init = {}) {
            const text = JSON.stringify(data);
            if (text === undefined) throw new TypeError("The data can't be turned into JSON");
            const headers = new Headers(init?.headers);
            if (!headers.has("content-type")) headers.set("content-type", "application/json");
            return new Response(text, { ...init, headers });
        }
        static redirect(url, status = 302) {
            if (![301, 302, 303, 307, 308].includes(status)) {
                throw new RangeError(`${status} is not a redirect status`);
            }
            return new Response(null, { status, headers: { location: resolve(url) } });
        }
        get type() { return responseState.get(this).type; }
        get url() { return responseState.get(this).url; }
        get redirected() { return responseState.get(this).redirected; }
        get status() { return responseState.get(this).status; }
        get ok() { return this.status >= 200 && this.status <= 299; }
        get statusText() { return responseState.get(this).statusText; }
        get headers() { return responseState.get(this).headers; }
        clone() {
            if (this.bodyUsed) throw new TypeError("The body has already been read");
            const state = responseState.get(this);
            const data = bodyState.get(this).data;
            return makeResponse({
                ...state, headers: listOf(state.headers), text: data.text, bytes: data.bytes,
            });
        }
    }
    defineBody(Response.prototype);

    // A Response for an answer from the browser.
    const makeResponse = (answer) => {
        building = answer;
        return new Response();
    };

    // ---- AbortController ----

    const abortState = new WeakMap();

    class AbortSignal extends EventTarget {
        constructor() {
            super();
            if (!makingSignal) throw new TypeError("Illegal constructor");
            abortState.set(this, { aborted: false, reason: undefined });
        }
        get aborted() { return abortState.get(this).aborted; }
        get reason() { return abortState.get(this).reason; }
        throwIfAborted() {
            if (this.aborted) throw this.reason;
        }
        static abort(reason = undefined) {
            const signal = newSignal();
            abortSignal(signal, reason);
            return signal;
        }
        static timeout(milliseconds) {
            const signal = newSignal();
            setTimeout(() => abortSignal(signal,
                new DOMException("The operation timed out.", "TimeoutError")), milliseconds);
            return signal;
        }
        static any(signals) {
            const signal = newSignal();
            for (const other of signals) {
                if (other.aborted) {
                    abortSignal(signal, other.reason);
                    break;
                }
                other.addEventListener("abort", () => abortSignal(signal, other.reason));
            }
            return signal;
        }
    }
    defineHandlers(AbortSignal.prototype, ["abort"]);

    let makingSignal = false;
    const newSignal = () => {
        makingSignal = true;
        try {
            return new AbortSignal();
        } finally {
            makingSignal = false;
        }
    };
    // Aborts `signal`, if it isn't already, and tells its listeners.
    const abortSignal = (signal, reason) => {
        const state = abortState.get(signal);
        if (state.aborted) return;
        state.aborted = true;
        state.reason = reason === undefined
            ? new DOMException("signal is aborted without reason", "AbortError")
            : reason;
        dispatch(signal, trusted(new Event("abort")));
    };

    class AbortController {
        #signal = newSignal();
        get signal() { return this.#signal; }
        abort(reason = undefined) { abortSignal(this.#signal, reason); }
    }

    // ---- fetch ----

    // The requests the browser is making, by number: what to do with the
    // answer (`done`) or a failure (`failed`).
    const pending = new Map();

    // Asks the browser to make a request. Returns its number.
    const send = (method, url, headers, data, mode, credentials, redirect, callbacks) => {
        const names = headers.map(([name]) => name);
        const values = headers.map(([, value]) => value);
        const bytes = typeof data === "string"
            ? Array.from(new Uint8Array(native.encodeUtf8(data)))
            : data;
        const id = native.fetch(
            method, url, names, values, bytes, [mode, credentials, redirect]);
        if (id == null) throw new TypeError(`'${url}' is not a valid URL`);
        pending.set(id, callbacks);
        return id;
    };

    const fetch = (input, init = undefined) => new Promise((resolvePromise, reject) => {
        const request = new Request(input, init);
        const signal = request.signal;
        if (signal.aborted) {
            reject(signal.reason);
            return;
        }
        const state = requestState.get(request);
        const id = send(
            state.method, state.url, listOf(state.headers), bodyState.get(request).data.raw,
            state.mode, state.credentials, state.redirect,
            {
                done: (answer) => resolvePromise(makeResponse(answer)),
                failed: () => reject(new TypeError("Failed to fetch")),
            },
        );
        signal.addEventListener("abort", () => {
            if (pending.delete(id)) reject(signal.reason);
        }, { once: true });
    });

    // The answer to request `id` has come: `answer` is what the page may
    // see of it, or null if it failed.
    internals.fetched = (id, answer) => {
        // A script a script added (see elements.js).
        if (internals.scriptFetched(id, answer)) return;
        const callbacks = pending.get(id);
        if (callbacks === undefined) return;
        pending.delete(id);
        if (answer === null) callbacks.failed();
        else callbacks.done(answer);
    };

    // ---- XMLHttpRequest ----

    class ProgressEvent extends Event {
        #init;
        constructor(type, init = {}) {
            super(type, init);
            this.#init = init ?? {};
        }
        get lengthComputable() { return Boolean(this.#init.lengthComputable); }
        get loaded() { return Number(this.#init.loaded ?? 0); }
        get total() { return Number(this.#init.total ?? 0); }
    }

    const XHR_EVENTS = ["loadstart", "progress", "abort", "error", "load", "timeout", "loadend"];

    class XMLHttpRequestEventTarget extends EventTarget {}
    defineHandlers(XMLHttpRequestEventTarget.prototype, XHR_EVENTS);
    class XMLHttpRequestUpload extends XMLHttpRequestEventTarget {}

    const UNSENT = 0, OPENED = 1, HEADERS_RECEIVED = 2, LOADING = 3, DONE = 4;

    // See https://xhr.spec.whatwg.org/
    class XMLHttpRequest extends XMLHttpRequestEventTarget {
        #state = UNSENT;
        #method = "GET";
        #url = "";
        #headers = [];
        #sent = false;
        #id = null;
        #timer = null;
        #answer = null;
        #upload = new XMLHttpRequestUpload();
        #responseType = "";
        timeout = 0;
        withCredentials = false;

        get readyState() { return this.#state; }
        get upload() { return this.#upload; }
        get status() { return this.#answer?.status ?? 0; }
        get statusText() { return this.#answer?.statusText ?? ""; }
        get responseURL() { return this.#answer?.url ?? ""; }
        get responseType() { return this.#responseType; }
        set responseType(value) {
            if (this.#state === LOADING || this.#state === DONE) {
                throw new DOMException("The response type can't change now.", "InvalidStateError");
            }
            value = String(value);
            if (["", "text", "json", "arraybuffer", "blob", "document"].includes(value)) {
                this.#responseType = value;
            }
        }
        get responseText() {
            if (this.#responseType !== "" && this.#responseType !== "text") {
                throw new DOMException("responseText is only for text.", "InvalidStateError");
            }
            if (this.#state !== LOADING && this.#state !== DONE) return "";
            return this.#answer?.body.asText() ?? "";
        }
        get response() {
            if (this.#responseType === "" || this.#responseType === "text") {
                return this.responseText;
            }
            if (this.#state !== DONE || this.#answer === null) return null;
            switch (this.#responseType) {
                case "json":
                    try {
                        return JSON.parse(this.#answer.body.asText());
                    } catch (_) {
                        return null;
                    }
                case "arraybuffer": return this.#answer.body.asBytes();
                case "blob": return new Blob([this.#answer.body.asBytes()], {
                    type: this.getResponseHeader("content-type") ?? "",
                });
                default: return null;
            }
        }
        get responseXML() { return null; }

        open(method, url, async = true) {
            method = normalizeMethod(method);
            const resolved = native.resolveUrl(String(url));
            if (resolved == null) throw new DOMException(`'${url}' is not a valid URL.`, "SyntaxError");
            if (async === false) {
                throw new DOMException(
                    "Synchronous requests are not supported.", "InvalidAccessError");
            }
            this.#stop();
            this.#method = method;
            this.#url = resolved;
            this.#headers = [];
            this.#sent = false;
            this.#answer = null;
            if (this.#state !== OPENED) {
                this.#state = OPENED;
                this.#fire("readystatechange");
            }
        }
        setRequestHeader(name, value) {
            if (this.#state !== OPENED || this.#sent) {
                throw new DOMException("The request isn't open.", "InvalidStateError");
            }
            name = headerName(name);
            value = headerValue(value);
            const existing = this.#headers.find(([other]) => other === name);
            if (existing) existing[1] += ", " + value;
            else this.#headers.push([name, value]);
        }
        getResponseHeader(name) {
            name = String(name).toLowerCase();
            const values = (this.#answer?.headers ?? [])
                .filter(([other]) => other === name)
                .map(([, value]) => value);
            return values.length === 0 ? null : values.join(", ");
        }
        getAllResponseHeaders() {
            const names = [...new Set((this.#answer?.headers ?? []).map(([name]) => name))].sort();
            return names.map((name) => `${name}: ${this.getResponseHeader(name)}\r\n`).join("");
        }
        overrideMimeType() {}

        send(body = null) {
            if (this.#state !== OPENED || this.#sent) {
                throw new DOMException("The request isn't open.", "InvalidStateError");
            }
            let data = null;
            if (this.#method !== "GET" && this.#method !== "HEAD") {
                const extracted = extractBody(body);
                data = extracted.data;
                if (extracted.type !== null
                    && !this.#headers.some(([name]) => name === "content-type")) {
                    this.#headers.push(["content-type", extracted.type]);
                }
            }
            this.#sent = true;
            this.#progress("loadstart", 0, 0);
            if (this.#state !== OPENED || !this.#sent) return;
            this.#id = send(
                this.#method, this.#url, this.#headers, data, "cors",
                this.withCredentials ? "include" : "same-origin", "follow",
                {
                    done: (answer) => this.#received(answer),
                    failed: () => this.#failed("error"),
                },
            );
            if (this.timeout > 0) {
                this.#timer = setTimeout(() => {
                    if (this.#stop()) this.#failed("timeout");
                }, this.timeout);
            }
        }
        abort() {
            if (this.#stop()) this.#failed("abort");
            if (this.#state === DONE) this.#state = UNSENT;
        }

        // Forgets the request in flight, if there is one. Returns whether
        // there was.
        #stop() {
            if (this.#timer !== null) {
                clearTimeout(this.#timer);
                this.#timer = null;
            }
            if (this.#id === null) return false;
            pending.delete(this.#id);
            this.#id = null;
            return true;
        }
        #fire(type) {
            dispatch(this, trusted(new Event(type)));
        }
        #progress(type, loaded, total) {
            dispatch(this, trusted(new ProgressEvent(type, {
                lengthComputable: total > 0, loaded, total,
            })));
        }
        #received(answer) {
            this.#id = null;
            if (this.#timer !== null) {
                clearTimeout(this.#timer);
                this.#timer = null;
            }
            this.#answer = { ...answer, body: new BodyData(answer.text, answer.bytes) };
            const size = answer.size;
            this.#state = HEADERS_RECEIVED;
            this.#fire("readystatechange");
            this.#state = LOADING;
            this.#fire("readystatechange");
            this.#progress("progress", size, size);
            this.#state = DONE;
            this.#sent = false;
            this.#fire("readystatechange");
            this.#progress("load", size, size);
            this.#progress("loadend", size, size);
        }
        // The request ended without an answer: `type` is why ("error",
        // "abort" or "timeout").
        #failed(type) {
            this.#id = null;
            this.#answer = null;
            this.#state = DONE;
            this.#sent = false;
            this.#fire("readystatechange");
            this.#progress(type, 0, 0);
            this.#progress("loadend", 0, 0);
        }
    }
    defineHandlers(XMLHttpRequest.prototype, ["readystatechange"]);
    for (const [name, value] of Object.entries({ UNSENT, OPENED, HEADERS_RECEIVED, LOADING, DONE })) {
        Object.defineProperty(XMLHttpRequest, name, { value, enumerable: true });
        Object.defineProperty(XMLHttpRequest.prototype, name, { value, enumerable: true });
    }

    Object.assign(globalThis, {
        Headers, Request, Response, fetch, AbortController, AbortSignal,
        XMLHttpRequest, XMLHttpRequestEventTarget, XMLHttpRequestUpload, ProgressEvent,
    });
})
