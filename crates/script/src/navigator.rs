//! What the browser tells scripts about itself and the machine it runs on:
//! the native function `navigator` is built on (see navigator.js).
//! See <https://html.spec.whatwg.org/multipage/system-state.html#the-navigator-object>

use rquickjs::{Ctx, Function, Object};

/// The JavaScript for `navigator`.
pub(crate) const NAVIGATOR_JS: &str = include_str!("navigator.js");

/// Adds the function `navigatorFacts` to `functions`: it gives the
/// user agent, the platform (as browsers name it) and the number of
/// processors, as strings.
pub(crate) fn install<'js>(ctx: &Ctx<'js>, functions: &Object<'js>) -> rquickjs::Result<()> {
    functions.set(
        "navigatorFacts",
        Function::new(ctx.clone(), || -> Vec<String> {
            let processors = std::thread::available_parallelism().map_or(1, |count| count.get());
            vec![
                net::USER_AGENT.to_string(),
                platform(),
                processors.to_string(),
            ]
        })?,
    )
}

/// The platform, as browsers name it in `navigator.platform`.
fn platform() -> String {
    match std::env::consts::OS {
        "macos" => "MacIntel".to_string(),
        "windows" => "Win32".to_string(),
        "linux" => format!("Linux {}", std::env::consts::ARCH),
        os => format!("{os} {}", std::env::consts::ARCH),
    }
}
