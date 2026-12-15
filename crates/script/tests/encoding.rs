//! Text and bytes: TextEncoder, TextDecoder, Blob and File.

use dom::Document;
use termantula_script::{Level, Scripts};

/// What `script` writes to the console, errors marked `!`, once its
/// promises have settled.
fn console_after(script: &str) -> Vec<String> {
    let mut document = Document::parse_with_scripting("", true);
    let mut scripts = Scripts::new().expect("engine");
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
fn text_encodes_and_decodes_as_utf8() {
    let console = console_after(
        "const bytes = new TextEncoder().encode('aé€😀\\ud800');
         console.log(bytes instanceof Uint8Array, bytes.join(' '));
         const decoder = new TextDecoder();
         console.log(decoder.encoding, decoder.decode(bytes), decoder.decode());
         // A byte order mark is dropped; bad bytes become U+FFFD.
         console.log(new TextDecoder().decode(new Uint8Array([0xef, 0xbb, 0xbf, 0x68, 0xff, 0x69])));
         console.log(new TextDecoder('utf-8', { ignoreBOM: true })
             .decode(new Uint8Array([0xef, 0xbb, 0xbf, 0x68])).length);
         // A character cut in two by a stream's chunks.
         const streamed = new TextDecoder();
         console.log(streamed.decode(new Uint8Array([0x61, 0xe2, 0x82]), { stream: true })
             + '|' + streamed.decode(new Uint8Array([0xac, 0x62]).buffer));
         try { new TextDecoder('utf-8', { fatal: true }).decode(new Uint8Array([0xff])); }
         catch (error) { console.log(error.name); }
         try { new TextDecoder('latin1'); } catch (error) { console.log(error.name); }
         const into = new Uint8Array(5);
         console.log(JSON.stringify(new TextEncoder().encodeInto('a€é', into)), into.join(' '));",
    );
    assert_eq!(
        console,
        [
            "true 97 195 169 226 130 172 240 159 152 128 239 191 189",
            "utf-8 aé€😀\u{fffd} ",
            "h\u{fffd}i",
            "2",
            "a|€b",
            "TypeError",
            "RangeError",
            "{\"read\":2,\"written\":4} 97 226 130 172 0",
        ]
    );
}

#[test]
fn blobs_hold_bytes() {
    let console = console_after(
        "const blob = new Blob(['hé', new Uint8Array([33, 34]), new Blob(['!'])],
             { type: 'Text/Plain' });
         console.log(blob.size, blob.type, String(blob));
         blob.text().then((text) => console.log('text', text));
         blob.slice(1, -1).arrayBuffer()
             .then((buffer) => console.log('bytes', new Uint8Array(buffer).join(' ')));
         blob.slice(-1).bytes().then((bytes) => console.log('last', bytes.join(' ')));
         const file = new File(['abc'], 'a.txt', { type: 'text/plain', lastModified: 5 });
         console.log(file instanceof Blob, file.name, file.lastModified, file.size, String(file));
         try { new Blob('not a list'); } catch (error) { console.log(error.name); }",
    );
    assert_eq!(
        console,
        [
            "6 text/plain [object Blob]",
            "true a.txt 5 3 [object File]",
            "TypeError",
            "text hé!\"!",
            "bytes 195 169 33 34",
            "last 33",
        ]
    );
}

#[test]
fn form_data_holds_a_forms_fields() {
    let mut document = Document::parse_with_scripting(
        "<form id=f><input name=q value=terminal><input type=checkbox name=c>\
         <input type=checkbox name=c value=on checked><input type=file name=upload>\
         <button name=go value=1>Go</button><button id=b name=other value=2>Other</button></form>",
        true,
    );
    let mut scripts = Scripts::new().expect("engine");
    let _ = scripts.run(
        "const form = document.getElementById('f');
         const data = new FormData(form);
         console.log(JSON.stringify([...data.keys()]), data.get('q'), data.get('missing'));
         const file = data.get('upload');
         console.log(file instanceof File, JSON.stringify(file.name), file.size, file.type);
         console.log(JSON.stringify([...new FormData(form, document.getElementById('b')).keys()]));
         data.append('q', 'more');
         data.append('blob', new Blob(['x']));
         data.set('c', 'only');
         console.log(JSON.stringify(data.getAll('q')), data.get('blob').name, data.has('c'));
         data.delete('q');
         const pairs = [];
         data.forEach((value, name) => pairs.push(name + '=' + value));
         console.log(pairs.join('&'));
         try { new FormData(document.body); } catch (error) { console.log(error.name); }",
        "test.js",
        &mut document,
    );
    let console: Vec<String> = scripts
        .take_messages()
        .into_iter()
        .map(|message| message.text)
        .collect();
    assert_eq!(
        console,
        [
            "[\"q\",\"c\",\"upload\"] terminal null",
            "true \"\" 0 application/octet-stream",
            "[\"q\",\"c\",\"upload\",\"other\"]",
            "[\"terminal\",\"more\"] blob true",
            "c=only&upload=[object File]&blob=[object File]",
            "TypeError",
        ]
    );
}
