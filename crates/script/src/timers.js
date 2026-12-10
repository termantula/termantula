// Timers: `setTimeout`, `setInterval` and `requestAnimationFrame`, on the
// page's clock, which the browser keeps (`now`, in milliseconds). The
// browser asks when the next is due (`nextDue`) and runs those due
// (`runDue`), so nothing runs while a script does.
// See https://html.spec.whatwg.org/multipage/timers-and-user-prompts.html#timers
//
// This is a function: the browser calls it with what the DOM script gave
// it (to add to) and the clock.
((internals, now) => {
    "use strict";

    // How often animation frames come, in milliseconds: 60 a second.
    const FRAME = 1000 / 60;
    // The shortest delay for timers set by timers nested this deep, and
    // for intervals, so a page can't keep the browser busy.
    const NESTING_LIMIT = 5;
    const MIN_DELAY = 4;

    // Timers by id: { callback, args, due, interval, nesting }.
    const timers = new Map();
    let nextTimerId = 1;
    // The nesting level of the timer running now, or 0.
    let nesting = 0;
    // The timer running now, to cancel if it runs too long.
    let running = null;

    // Animation frame callbacks waiting for the next frame, by id.
    let frameCallbacks = new Map();
    let nextFrameId = 1;
    let lastFrame = -Infinity;

    // A callback from a string is code, as old pages write it.
    const callable = (handler) =>
        typeof handler === "function" ? handler : new Function(String(handler));

    const addTimer = (handler, delay, args, repeat) => {
        const callback = callable(handler);
        let wait = Number(delay);
        if (!(wait >= 0)) wait = 0;
        const level = nesting + 1;
        if (level > NESTING_LIMIT || repeat) wait = Math.max(wait, MIN_DELAY);
        const id = nextTimerId++;
        timers.set(id, {
            callback,
            args,
            due: now() + wait,
            interval: repeat ? wait : null,
            nesting: level,
        });
        return id;
    };
    const clearTimer = (id) => {
        timers.delete(Number(id));
    };

    globalThis.setTimeout = (handler, delay = 0, ...args) => addTimer(handler, delay, args, false);
    globalThis.setInterval = (handler, delay = 0, ...args) => addTimer(handler, delay, args, true);
    globalThis.clearTimeout = clearTimer;
    globalThis.clearInterval = clearTimer;

    globalThis.requestAnimationFrame = (callback) => {
        if (typeof callback !== "function") {
            throw new TypeError("requestAnimationFrame needs a function");
        }
        const id = nextFrameId++;
        frameCallbacks.set(id, callback);
        return id;
    };
    globalThis.cancelAnimationFrame = (id) => {
        frameCallbacks.delete(Number(id));
    };

    // A page is idle once the timers due have run, so an idle callback is
    // a timer due at once, told it has a frame's worth of time (50 ms, the
    // most a browser gives) from when it starts.
    // See https://w3c.github.io/requestidlecallback/
    globalThis.requestIdleCallback = (callback) => {
        if (typeof callback !== "function") {
            throw new TypeError("requestIdleCallback needs a function");
        }
        const idle = () => {
            const start = now();
            callback.call(globalThis, {
                didTimeout: false,
                timeRemaining: () => Math.max(0, 50 - (now() - start)),
            });
        };
        return addTimer(idle, 0, [], false);
    };
    globalThis.cancelIdleCallback = clearTimer;

    // `performance` on the page's clock, so animation frames and
    // `performance.now()` agree. (QuickJS's own can't be changed, so it is
    // replaced.) Its measurements are there to be called, and record
    // nothing.
    const timeOrigin = Date.now() - now();
    Object.defineProperty(globalThis, "performance", {
        configurable: true,
        enumerable: true,
        writable: true,
        value: {
            now: () => now(),
            timeOrigin,
            mark() {},
            measure() {},
            clearMarks() {},
            clearMeasures() {},
            getEntries: () => [],
            getEntriesByName: () => [],
            getEntriesByType: () => [],
            toJSON: () => ({ timeOrigin }),
        },
    });

    const thrown = (error) => internals.report(error);

    // When the next animation frame is, if any are waiting: the first at
    // once, then one every FRAME.
    const nextFrame = () => (frameCallbacks.size > 0 ? Math.max(lastFrame + FRAME, 0) : null);

    Object.assign(internals, {
        // When, on the page's clock, the next timer or frame is due, or
        // null if none is waiting.
        nextDue() {
            let due = nextFrame();
            for (const timer of timers.values()) {
                if (due === null || timer.due < due) due = timer.due;
            }
            return due;
        },
        // Runs the timers due now, earliest first, and the animation
        // frame, if it is due. Timers they set wait for the next time,
        // even with no delay, so a page can't keep this busy for ever.
        runDue() {
            const time = now();
            const due = [...timers]
                .filter(([, timer]) => timer.due <= time)
                .sort(([a, first], [b, second]) => first.due - second.due || a - b);
            for (const [id, timer] of due) {
                // Cleared by an earlier one?
                if (timers.get(id) !== timer) continue;
                if (timer.interval === null) {
                    timers.delete(id);
                } else {
                    timer.due = Math.max(time, timer.due + timer.interval);
                }
                nesting = timer.nesting;
                running = id;
                try {
                    timer.callback.apply(globalThis, timer.args);
                } catch (error) {
                    thrown(error);
                }
                running = null;
                nesting = 0;
            }
            const frame = nextFrame();
            if (frame !== null && frame <= time) {
                lastFrame = time;
                const callbacks = frameCallbacks;
                frameCallbacks = new Map();
                for (const callback of callbacks.values()) {
                    try {
                        callback.call(globalThis, time);
                    } catch (error) {
                        thrown(error);
                    }
                }
            }
        },
        // The timer that was running when the browser stopped it for
        // taking too long: it is cleared, so it doesn't stall the page
        // again and again.
        stopRunning() {
            if (running !== null) timers.delete(running);
            running = null;
            nesting = 0;
        },
    });
})
