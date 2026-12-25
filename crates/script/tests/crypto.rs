//! `crypto`: random numbers for pages.

use dom::Document;
use termantula_script::{Level, Scripts};
use url::Url;

/// What the console was told after `script` ran on a page at
/// <https://example.com/page>, errors marked `!`.
fn console_after(script: &str) -> Vec<String> {
    let mut document = Document::parse_with_scripting("<p>Page</p>", true);
    let mut scripts = Scripts::new().expect("engine");
    let url = Url::parse("https://example.com/page").expect("URL");
    scripts.set_url(&url, &url);
    let _ = scripts.run(script, "test.js", &mut document);
    scripts
        .take_messages()
        .into_iter()
        .map(|message| match message.level {
            Level::Error => format!("!{}", message.first_line()),
            _ => message.text,
        })
        .collect()
}

#[test]
fn get_random_values_fills_arrays_of_integers() {
    let console = console_after(
        "const bytes = new Uint8Array(64);
         console.log(crypto.getRandomValues(bytes) === bytes, crypto instanceof Crypto);
         // 64 random bytes are all zero once in 2^512 tries.
         console.log(bytes.some((byte) => byte !== 0));
         // Every byte of wider numbers, and only the part of the buffer
         // the array covers.
         const buffer = new ArrayBuffer(16);
         const words = new Uint32Array(buffer, 4, 2);
         crypto.getRandomValues(words);
         const all = new Uint8Array(buffer);
         console.log(all.slice(0, 4).join(), all.slice(12).join(), words.some((word) => word !== 0));
         crypto.getRandomValues(new BigUint64Array(2));
         for (const wrong of [new Float64Array(1), [1, 2], new Uint8Array(65537)]) {
           try {
             crypto.getRandomValues(wrong);
           } catch (error) {
             console.log(error.name);
           }
         }
         console.log(crypto.getRandomValues(new Uint8Array(65536)).length);",
    );
    assert_eq!(
        console,
        [
            "true true",
            "true",
            "0,0,0,0 0,0,0,0 true",
            "TypeMismatchError",
            "TypeMismatchError",
            "QuotaExceededError",
            "65536"
        ]
    );
}

#[test]
fn random_uuids_are_version_4() {
    let console = console_after(
        "const one = crypto.randomUUID();
         const pattern = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
         console.log(pattern.test(one), one !== crypto.randomUUID());",
    );
    assert_eq!(console, ["true true"]);
}
