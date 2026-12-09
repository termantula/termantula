//! `data:` URLs, which carry their content in the URL itself, as in
//! `<img src="data:image/png;base64,iVBORw0…">`.
//!
//! <https://fetch.spec.whatwg.org/#data-urls>

use url::{Position, Url};

/// The content of a `data:` URL: its media type as written (or
/// `text/plain;charset=US-ASCII` when it gives none), and its bytes.
/// `None` if it isn't a `data:` URL, has no comma, or its base64 is
/// broken.
pub fn decode(url: &Url) -> Option<(String, Vec<u8>)> {
    if url.scheme() != "data" {
        return None;
    }
    // Everything after `data:`, up to any `#fragment`.
    let input = &url[Position::BeforePath..Position::AfterQuery];
    let (media_type, body) = input.split_once(',')?;
    let mut media_type = media_type.trim_matches(is_ascii_whitespace).to_string();
    let mut bytes = percent_decode(body.as_bytes());

    // `;base64` at the end, in any case and with spaces before it.
    let lower = media_type.to_ascii_lowercase();
    if let Some(rest) = lower.strip_suffix("base64")
        && let Some(rest) = rest.trim_end_matches(is_ascii_whitespace).strip_suffix(';')
    {
        bytes = forgiving_base64(&bytes)?;
        media_type.truncate(rest.len());
        media_type.truncate(media_type.trim_end_matches(is_ascii_whitespace).len());
    }
    if media_type.starts_with(';') {
        media_type.insert_str(0, "text/plain");
    }
    if media_type.is_empty() {
        media_type = "text/plain;charset=US-ASCII".to_string();
    }
    Some((media_type, bytes))
}

fn is_ascii_whitespace(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0c' | '\r')
}

/// Turns each `%XX` into the byte it stands for. A `%` that isn't followed
/// by two hex digits is kept as it is.
///
/// <https://url.spec.whatwg.org/#percent-decode>
fn percent_decode(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let byte = input[i];
        if byte == b'%'
            && let (Some(high), Some(low)) = (
                input.get(i + 1).and_then(|&b| hex_value(b)),
                input.get(i + 2).and_then(|&b| hex_value(b)),
            )
        {
            output.push(high * 16 + low);
            i += 3;
        } else {
            output.push(byte);
            i += 1;
        }
    }
    output
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Decodes base64, skipping white space and allowing the `=` padding to be
/// left out. `None` if it isn't base64.
///
/// <https://infra.spec.whatwg.org/#forgiving-base64-decode>
fn forgiving_base64(input: &[u8]) -> Option<Vec<u8>> {
    let mut data: Vec<u8> = input
        .iter()
        .copied()
        .filter(|&b| !matches!(b, b' ' | b'\t' | b'\n' | b'\x0c' | b'\r'))
        .collect();
    if data.len().is_multiple_of(4) {
        if data.ends_with(b"==") {
            data.truncate(data.len() - 2);
        } else if data.ends_with(b"=") {
            data.truncate(data.len() - 1);
        }
    }
    if data.len() % 4 == 1 {
        return None;
    }

    let mut output = Vec::with_capacity(data.len() * 3 / 4);
    // The bits read but not yet output, and how many there are.
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for byte in data {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            // The top 8 of the bits not yet output.
            output.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoded(url: &str) -> Option<(String, Vec<u8>)> {
        decode(&Url::parse(url).ok()?)
    }

    #[test]
    fn plain_data_is_percent_decoded() {
        assert_eq!(
            decoded("data:image/svg+xml,%3Csvg%20width='1'/%3E"),
            Some(("image/svg+xml".to_string(), b"<svg width='1'/>".to_vec()))
        );
    }

    #[test]
    fn base64_data_is_decoded() {
        assert_eq!(
            decoded("data:image/png;base64,SGVsbG8sIFdvcmxkIQ=="),
            Some(("image/png".to_string(), b"Hello, World!".to_vec()))
        );
        // Padding left out, white space, and BASE64 in capitals.
        assert_eq!(
            decoded("data:text/plain ; BASE64,SGVs bG8"),
            Some(("text/plain".to_string(), b"Hello".to_vec()))
        );
    }

    #[test]
    fn a_missing_media_type_is_plain_text() {
        assert_eq!(
            decoded("data:,a%2Cb"),
            Some(("text/plain;charset=US-ASCII".to_string(), b"a,b".to_vec()))
        );
        assert_eq!(
            decoded("data:;charset=utf-8,x").map(|(media_type, _)| media_type),
            Some("text/plain;charset=utf-8".to_string())
        );
    }

    #[test]
    fn the_fragment_is_not_part_of_the_data() {
        assert_eq!(
            decoded("data:,a?b#c").map(|(_, bytes)| bytes),
            Some(b"a?b".to_vec())
        );
    }

    #[test]
    fn broken_data_urls_give_nothing() {
        assert_eq!(decoded("data:image/png;base64"), None);
        assert_eq!(decoded("data:image/png;base64,abcde"), None);
        assert_eq!(decoded("data:image/png;base64,ab*d"), None);
        assert_eq!(decoded("https://example.com/,a"), None);
    }
}
