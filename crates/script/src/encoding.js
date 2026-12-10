// Text and bytes: `TextEncoder` and `TextDecoder` (UTF-8 only, as nearly
// every page uses), and `Blob` and `File`, which hold bytes in memory.
// See https://encoding.spec.whatwg.org/#interface-textencoder and
// https://w3c.github.io/FileAPI/#blob-section
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js). It gives fetch.js `blobBytes`, to send and make Blobs.
((internals) => {
    "use strict";
    const { native } = internals;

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

    Object.assign(globalThis, { TextEncoder, TextDecoder, Blob, File });
    // A Blob's bytes, for fetch.js.
    internals.blobBytes = (blob) => blobData.get(blob);
})
