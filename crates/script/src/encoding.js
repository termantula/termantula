// Text and bytes: `TextEncoder` and `TextDecoder` (UTF-8 only, as nearly
// every page uses), `Blob` and `File`, which hold bytes in memory, and
// `FormData`, a form's fields as strings and Files.
// See https://xhr.spec.whatwg.org/#interface-formdata
// See https://encoding.spec.whatwg.org/#interface-textencoder and
// https://w3c.github.io/FileAPI/#blob-section
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js). It gives fetch.js `blobBytes`, to send and make Blobs,
// and `multipart`, to send FormData.
((internals) => {
    "use strict";
    const { native, idOf } = internals;

    // The bytes of a buffer or a view of one, as a Uint8Array over them.
    const viewOf = (source) => {
        if (source instanceof ArrayBuffer) return new Uint8Array(source);
        if (ArrayBuffer.isView(source)) {
            return new Uint8Array(source.buffer, source.byteOffset, source.byteLength);
        }
        throw new TypeError("Expected an ArrayBuffer or a view of one");
    };

    // How many UTF-8 bytes a code point takes.
    const utf8Length = (codePoint) =>
        codePoint < 0x80 ? 1 : codePoint < 0x800 ? 2 : codePoint < 0x10000 ? 3 : 4;

    class TextEncoder {
        get encoding() { return "utf-8"; }
        // Lone surrogates become U+FFFD, as the standard says.
        encode(input = "") {
            return new Uint8Array(native.encodeUtf8(String(input).toWellFormed()));
        }
        // Encodes as much of `source` as fits in `destination`, whole
        // characters only, and says how much it read (in UTF-16 code units)
        // and wrote.
        encodeInto(source, destination) {
            const text = String(source).toWellFormed();
            let read = 0;
            let written = 0;
            for (const character of text) {
                const length = utf8Length(character.codePointAt(0));
                if (written + length > destination.length) break;
                written += length;
                read += character.length;
            }
            destination.set(new Uint8Array(native.encodeUtf8(text.slice(0, read))));
            return { read, written };
        }
    }

    const UTF8_LABELS = ["utf-8", "utf8", "unicode-1-1-utf-8", "unicode11utf8",
        "unicode20utf8", "x-unicode20utf8"];

    class TextDecoder {
        #fatal;
        #ignoreBOM;
        // Bytes of a character cut off by the end of a streamed chunk.
        #pending = new Uint8Array(0);
        // Whether the start of the stream has been decoded yet.
        #started = false;

        constructor(label = "utf-8", options = {}) {
            if (!UTF8_LABELS.includes(String(label).trim().toLowerCase())) {
                throw new RangeError(`The encoding '${label}' is not supported.`);
            }
            this.#fatal = Boolean(options?.fatal);
            this.#ignoreBOM = Boolean(options?.ignoreBOM);
        }
        get encoding() { return "utf-8"; }
        get fatal() { return this.#fatal; }
        get ignoreBOM() { return this.#ignoreBOM; }

        decode(input = undefined, options = {}) {
            const chunk = input === undefined ? new Uint8Array(0) : viewOf(input);
            let bytes = new Uint8Array(this.#pending.length + chunk.length);
            bytes.set(this.#pending);
            bytes.set(chunk, this.#pending.length);
            this.#pending = new Uint8Array(0);
            if (options?.stream) {
                // Keep a character the chunk ends part way through.
                const cut = incompleteTail(bytes);
                this.#pending = bytes.slice(bytes.length - cut);
                bytes = bytes.subarray(0, bytes.length - cut);
            }
            if (!this.#started && !this.#ignoreBOM && bytes[0] === 0xef && bytes[1] === 0xbb
                && bytes[2] === 0xbf) {
                bytes = bytes.subarray(3);
            }
            if (bytes.length > 0) this.#started = true;
            if (!options?.stream) this.#started = false;
            const list = Array.from(bytes);
            if (this.#fatal) {
                const text = native.decodeUtf8Strict(list);
                if (text === null || text === undefined) {
                    throw new TypeError("The data is not valid UTF-8.");
                }
                return text;
            }
            return native.decodeUtf8(list);
        }
    }

    // How many bytes at the end of `bytes` begin a character they don't
    // finish.
    const incompleteTail = (bytes) => {
        for (let back = 1; back <= Math.min(3, bytes.length); back++) {
            const byte = bytes[bytes.length - back];
            if ((byte & 0xc0) === 0x80) continue;
            const needed = byte >= 0xf0 ? 4 : byte >= 0xe0 ? 3 : byte >= 0xc0 ? 2 : 1;
            return needed > back ? back : 0;
        }
        return 0;
    };

    // ---- Blob and File ----

    const blobData = new WeakMap();

    // A type as Blobs keep it: lower case, or "" if it has characters
    // outside printable ASCII.
    const normalType = (type) => {
        const text = String(type ?? "");
        return /^[\x20-\x7e]*$/.test(text) ? text.toLowerCase() : "";
    };

    class Blob {
        constructor(parts = [], options = {}) {
            if (parts === null || typeof parts !== "object" || !(Symbol.iterator in parts)) {
                throw new TypeError("A Blob is made from a list of parts");
            }
            const chunks = [];
            for (const part of parts) {
                if (part instanceof Blob) chunks.push(blobData.get(part));
                else if (part instanceof ArrayBuffer || ArrayBuffer.isView(part)) {
                    chunks.push(viewOf(part).slice());
                } else chunks.push(new Uint8Array(native.encodeUtf8(String(part).toWellFormed())));
            }
            const bytes = new Uint8Array(chunks.reduce((total, chunk) => total + chunk.length, 0));
            let at = 0;
            for (const chunk of chunks) {
                bytes.set(chunk, at);
                at += chunk.length;
            }
            blobData.set(this, bytes);
            this.#type = normalType(options?.type);
        }
        #type;
        get size() { return blobData.get(this).length; }
        get type() { return this.#type; }

        // A Blob of part of this one; negative positions count from the end.
        slice(start = 0, end = undefined, type = "") {
            const bytes = blobData.get(this);
            const blob = new Blob([], { type });
            blobData.set(blob, bytes.slice(start, end));
            return blob;
        }
        text() { return Promise.resolve(native.decodeUtf8(Array.from(blobData.get(this)))); }
        arrayBuffer() { return Promise.resolve(blobData.get(this).slice().buffer); }
        bytes() { return Promise.resolve(blobData.get(this).slice()); }
        get [Symbol.toStringTag]() { return "Blob"; }
    }

    class File extends Blob {
        #name;
        #lastModified;
        constructor(parts, name, options = {}) {
            if (arguments.length < 2) throw new TypeError("A File needs parts and a name");
            super(parts, options);
            this.#name = String(name);
            this.#lastModified = options?.lastModified === undefined
                ? Date.now()
                : Number(options.lastModified);
        }
        get name() { return this.#name; }
        get lastModified() { return this.#lastModified; }
        get webkitRelativePath() { return ""; }
        get [Symbol.toStringTag]() { return "File"; }
    }

    // ---- FormData ----

    const formEntries = new WeakMap();

    // A value as FormData keeps it: a string, or a File (a Blob becomes a
    // File named `filename`, or "blob").
    const entryValue = (value, filename) => {
        if (!(value instanceof Blob)) {
            if (filename !== undefined) {
                throw new TypeError("Only a Blob can have a file name");
            }
            return String(value).toWellFormed();
        }
        if (value instanceof File && filename === undefined) return value;
        const name = filename === undefined ? "blob" : String(filename);
        const options = { type: value.type };
        if (value instanceof File) options.lastModified = value.lastModified;
        return new File([value], name, options);
    };

    class FormData {
        // The fields of `form`, if given, as it would send them with
        // `submitter` pressed.
        constructor(form = undefined, submitter = null) {
            const entries = [];
            formEntries.set(this, entries);
            if (form === undefined) return;
            if (!(form instanceof HTMLFormElement)) {
                throw new TypeError("FormData is made from a form");
            }
            if (submitter !== null && submitter !== undefined && submitter.form !== form) {
                throw new DOMException("The submitter is not in this form.", "NotFoundError");
            }
            const by = submitter === null || submitter === undefined ? null : idOf(submitter);
            for (const [name, value, kind] of native.formData(idOf(form), by)) {
                // A file input sends an empty file, as no file can be
                // chosen.
                entries.push([name, kind === "file"
                    ? new File([], value, { type: "application/octet-stream" })
                    : value]);
            }
        }
        append(name, value, filename = undefined) {
            formEntries.get(this).push([String(name), entryValue(value, filename)]);
        }
        delete(name) {
            name = String(name);
            const entries = formEntries.get(this);
            formEntries.set(this, entries.filter(([key]) => key !== name));
        }
        get(name) {
            name = String(name);
            return formEntries.get(this).find(([key]) => key === name)?.[1] ?? null;
        }
        getAll(name) {
            name = String(name);
            return formEntries.get(this).filter(([key]) => key === name).map(([, value]) => value);
        }
        has(name) {
            name = String(name);
            return formEntries.get(this).some(([key]) => key === name);
        }
        // Replaces the first entry named `name` and drops the others, or
        // adds one if there is none.
        set(name, value, filename = undefined) {
            name = String(name);
            const entry = [name, entryValue(value, filename)];
            const entries = formEntries.get(this);
            const first = entries.findIndex(([key]) => key === name);
            if (first === -1) {
                entries.push(entry);
                return;
            }
            formEntries.set(this, entries.flatMap((old, index) =>
                index === first ? [entry] : old[0] === name ? [] : [old]));
        }
        *entries() {
            // Each time from the list as it is then, as browsers do.
            for (let index = 0; index < formEntries.get(this).length; index++) {
                const [name, value] = formEntries.get(this)[index];
                yield [name, value];
            }
        }
        *keys() { for (const [name] of this.entries()) yield name; }
        *values() { for (const [, value] of this.entries()) yield value; }
        [Symbol.iterator]() { return this.entries(); }
        forEach(callback, thisArg = undefined) {
            for (const [name, value] of this.entries()) callback.call(thisArg, value, name, this);
        }
        get [Symbol.toStringTag]() { return "FormData"; }
    }

    // FormData as a `multipart/form-data` body: its bytes and its type.
    // See https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#multipart/form-data-encoding-algorithm
    const multipart = (formData) => {
        // Only needs to be unlikely to be in the data.
        const boundary = "----TermantulaFormBoundary"
            + Math.random().toString(36).slice(2) + Math.random().toString(36).slice(2);
        const escape = (text) => text.replace(/\n/g, "%0A").replace(/\r/g, "%0D")
            .replace(/"/g, "%22");
        const lines = (text) => text.replace(/\r\n|\r|\n/g, "\r\n");
        const parts = [];
        for (const [name, value] of formEntries.get(formData)) {
            let head = `--${boundary}\r\nContent-Disposition: form-data; name="${escape(lines(name))}"`;
            if (value instanceof File) {
                head += `; filename="${escape(value.name)}"\r\n`
                    + `Content-Type: ${value.type || "application/octet-stream"}\r\n\r\n`;
                parts.push(head, value, "\r\n");
            } else {
                parts.push(`${head}\r\n\r\n`, lines(value), "\r\n");
            }
        }
        parts.push(`--${boundary}--\r\n`);
        return {
            bytes: blobData.get(new Blob(parts)),
            type: `multipart/form-data; boundary=${boundary}`,
        };
    };

    Object.assign(globalThis, { TextEncoder, TextDecoder, Blob, File, FormData });
    // A Blob's bytes, and FormData as a body, for fetch.js.
    internals.blobBytes = (blob) => blobData.get(blob);
    internals.multipart = multipart;
})
