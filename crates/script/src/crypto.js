// `crypto`: random numbers fit for keys and tokens, from the operating
// system (`getRandomValues` and `randomUUID`). The rest of the Web Crypto
// API, `crypto.subtle`, isn't here.
// See https://w3c.github.io/webcrypto/#crypto-interface
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js).
((internals) => {
    "use strict";
    const { native } = internals;
    const DOMException = globalThis.DOMException;

    // The most bytes `getRandomValues` fills at once.
    const MAX_BYTES = 65536;
    // The typed arrays of whole numbers, which it fills; not those of
    // floating-point numbers.
    const integerArrays = [
        Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array,
        Int32Array, Uint32Array, BigInt64Array, BigUint64Array,
    ];

    // `array`'s bytes, filled with random ones.
    const fill = (array) => {
        const bytes = new Uint8Array(array.buffer, array.byteOffset, array.byteLength);
        bytes.set(native.randomBytes(bytes.length));
    };

    class Crypto {
        constructor() { throw new TypeError("Illegal constructor"); }

        // Fills `array`, a typed array of whole numbers of at most 65536
        // bytes, with random numbers, and returns it.
        getRandomValues(array) {
            if (!integerArrays.some((kind) => array instanceof kind)) {
                throw new DOMException(
                    "getRandomValues needs a typed array of integers",
                    "TypeMismatchError",
                );
            }
            if (array.byteLength > MAX_BYTES) {
                throw new DOMException(
                    `getRandomValues fills at most ${MAX_BYTES} bytes`,
                    "QuotaExceededError",
                );
            }
            fill(array);
            return array;
        }

        // A random (version 4) UUID, like
        // "36b8f84d-df4e-4d49-b662-bcde71a8764f".
        // See https://www.rfc-editor.org/rfc/rfc9562#name-uuid-version-4
        randomUUID() {
            const bytes = new Uint8Array(16);
            fill(bytes);
            bytes[6] = (bytes[6] & 0x0f) | 0x40;
            bytes[8] = (bytes[8] & 0x3f) | 0x80;
            const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
            return [
                hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16),
                hex.slice(16, 20), hex.slice(20),
            ].join("-");
        }
    }

    const crypto = Object.create(Crypto.prototype);
    Object.defineProperty(globalThis, "crypto", {
        value: crypto, enumerable: true, configurable: true,
    });
    Object.assign(globalThis, { Crypto });
})
