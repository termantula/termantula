//! Images that stand for emoji, such as the ones Discourse and GitHub put
//! in posts, and the characters they stand for.

use crate::Element;

/// The emoji that image `element` stands for, if the page marks it as one
/// (`class="emoji"`, as Discourse and GitHub do) and its `alt` text is an
/// emoji's shortcode, such as `:slight_smile:`. The character reads better
/// than a picture a cell or two wide, and takes fewer words. (Sites' own emoji,
/// such as a forum's mascot, have codes of their own: they stay images.)
pub fn emoji_image(element: &Element) -> Option<&'static str> {
    let marked = element
        .attribute("class")
        .is_some_and(|class| class.split_ascii_whitespace().any(|name| name == "emoji"));
    if !marked {
        return None;
    }
    let code = element
        .attribute("alt")?
        .trim()
        .strip_prefix(':')?
        .strip_suffix(':')?;
    emoji_by_code(code)
}

/// Discourse's names for emoji that have other names in GitHub's list and
/// in Unicode's. (`:)` makes `slight_smile`.)
const EMOJI_ALIASES: [(&str, &str); 2] = [
    ("slight_smile", "slightly_smiling_face"),
    ("slight_frown", "slightly_frowning_face"),
];

/// The emoji with shortcode `code`: GitHub's (`+1`, `tada`), or Unicode's
/// name for it in lower case, with `_` between words (`grinning_face`, and
/// `germany` for its flag), as Discourse's newer codes are.
fn emoji_by_code(code: &str) -> Option<&'static str> {
    let code = EMOJI_ALIASES
        .iter()
        .find(|(alias, _)| *alias == code)
        .map_or(code, |(_, name)| name);
    if let Some(emoji) = emojis::get_by_shortcode(code) {
        return Some(emoji.as_str());
    }
    let flag = format!("flag_{code}");
    emojis::iter()
        .find(|emoji| {
            let name = name_as_code(emoji.name());
            name == code || name == flag
        })
        .map(|emoji| emoji.as_str())
}

/// An emoji's Unicode name (`flag: Côte d’Ivoire`) as a code: lower case,
/// with `_` for each run of other characters than letters and digits
/// (`flag_côte_d_ivoire`).
fn name_as_code(name: &str) -> String {
    let mut code = String::new();
    for ch in name.chars().flat_map(char::to_lowercase) {
        if ch.is_alphanumeric() {
            code.push(ch);
        } else if !code.is_empty() && !code.ends_with('_') {
            code.push('_');
        }
    }
    code.trim_end_matches('_').to_string()
}
