// `navigator`: what the browser tells pages about itself. Pages read it to
// decide what to do (`userAgent`, `platform`, `language`...), so its
// values are those browsers give, where they don't name another browser.
// See https://html.spec.whatwg.org/multipage/system-state.html#the-navigator-object
//
// This is a function: the browser calls it with what the DOM script gave
// it (see dom.js).
((internals) => {
    "use strict";
    const { native } = internals;
    const [userAgent, platform, cores] = native.navigatorFacts();
    const processors = Number(cores);
    const languages = Object.freeze(["en-US", "en"]);

    class Navigator {
        constructor() { throw new TypeError("Illegal constructor"); }
        get userAgent() { return userAgent; }
        // Kept for old pages, with the values every browser now gives.
        get appCodeName() { return "Mozilla"; }
        get appName() { return "Netscape"; }
        get appVersion() { return "5.0"; }
        get product() { return "Gecko"; }
        get productSub() { return "20030107"; }
        get vendor() { return ""; }
        get vendorSub() { return ""; }
        get platform() { return platform; }
        get oscpu() { return platform; }
        get language() { return languages[0]; }
        get languages() { return languages; }
        get onLine() { return true; }
        get cookieEnabled() { return true; }
        get webdriver() { return false; }
        get doNotTrack() { return null; }
        get hardwareConcurrency() { return processors; }
        get maxTouchPoints() { return 0; }
        get pdfViewerEnabled() { return false; }
        javaEnabled() { return false; }
        // Sends `data` to `url` in the background, as pages do to report
        // what you did: a POST that nothing waits for.
        // See https://w3c.github.io/beacon/
        sendBeacon(url, data) {
            const init = { method: "POST", mode: "no-cors", credentials: "include" };
            if (data !== null && data !== undefined) init.body = data;
            fetch(url, init).catch(() => {});
            return true;
        }
    }

    const navigator = Object.create(Navigator.prototype);
    Object.defineProperty(globalThis, "navigator", {
        value: navigator, enumerable: true, configurable: true,
    });
    Object.assign(globalThis, { Navigator });
})
