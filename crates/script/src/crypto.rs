//! Random numbers for scripts: the native function `crypto` is built on
//! (see crypto.js).
//! See <https://w3c.github.io/webcrypto/#crypto-interface>

use rquickjs::{Ctx, Exception, Function, Object};

/// The JavaScript for `crypto`.
pub(crate) const CRYPTO_JS: &str = include_str!("crypto.js");

/// The most random bytes a script may ask for at once, as
/// `getRandomValues` allows.
const MAX_BYTES: usize = 65536;

/// Adds the function `randomBytes` to `functions`: given a number of bytes
/// (at most 65536), it gives that many from the operating system's source
/// of random numbers, which is fit for keys and tokens.
pub(crate) fn install<'js>(ctx: &Ctx<'js>, functions: &Object<'js>) -> rquickjs::Result<()> {
    functions.set(
        "randomBytes",
        Function::new(
            ctx.clone(),
            |ctx: Ctx<'js>, count: usize| -> rquickjs::Result<Vec<u8>> {
                let mut bytes = vec![0; count.min(MAX_BYTES)];
                getrandom::fill(&mut bytes).map_err(|error| {
                    Exception::throw_message(&ctx, &format!("no random numbers: {error}"))
                })?;
                Ok(bytes)
            },
        )?,
    )
}
