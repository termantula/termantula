//! Word wrapping that knows how wide each character is in a terminal.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// The number of terminal columns `text` takes up.
///
/// Most characters take one column, but many CJK characters and emoji take
/// two, and combining accents take none.
pub fn display_width(text: &str) -> usize {
    text.width()
}

/// Breaks `text` into lines at most `width` columns wide.
///
/// Lines break at spaces (U+0020), and also between CJK characters, which
/// are written without spaces. A word too long for a line of its own is
/// split between characters, never inside a character made of several code
/// points (a "grapheme cluster", such as an emoji with a skin tone).
/// Non-breaking spaces (U+00A0) are kept as part of their word.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut line_width = 0;

    for word in text.split(' ').filter(|word| !word.is_empty()) {
        for (index, piece) in break_pieces(word).into_iter().enumerate() {
            let piece_width = display_width(piece);
            // The first piece of a word follows a space; the others are
            // joined straight on to the piece before.
            let gap = if index == 0 { 1 } else { 0 };

            // Add the piece to the current line if it fits.
            if line_width > 0 && line_width + gap + piece_width <= width {
                if gap == 1 {
                    line.push(' ');
                }
                line.push_str(piece);
                line_width += gap + piece_width;
                continue;
            }

            // Otherwise the piece starts a new line.
            if line_width > 0 {
                lines.push(std::mem::take(&mut line));
                line_width = 0;
            }
            if piece_width <= width {
                line.push_str(piece);
                line_width = piece_width;
                continue;
            }

            // The piece is wider than a whole line, so split it anywhere.
            for grapheme in piece.graphemes(true) {
                let grapheme_width = display_width(grapheme);
                if line_width > 0 && line_width + grapheme_width > width {
                    lines.push(std::mem::take(&mut line));
                    line_width = 0;
                }
                line.push_str(grapheme);
                line_width += grapheme_width;
            }
        }
    }

    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Characters that should not start a line: closing brackets and
/// punctuation, and small kana. (Japanese typesetting calls this "kinsoku".)
const NO_LINE_START: &str = "、。，．・：；？！ー）」』】〕〉》｝］〙〗〟’”…‥\
                             ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶ)]},.!?:;";
/// Characters that should not end a line: opening brackets.
const NO_LINE_END: &str = "（「『【〔〈《｛［〘〖〝‘“([{";

/// Splits a word (text with no spaces) into the pieces a line may break
/// between.
///
/// This is a simple version of the Unicode line breaking rules
/// (https://www.unicode.org/reports/tr14/): a break is allowed next to a
/// wide character (CJK text, which has no spaces between words), except
/// before closing punctuation or after opening punctuation.
fn break_pieces(word: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut previous: Option<&str> = None;

    for (index, grapheme) in word.grapheme_indices(true) {
        if let Some(previous) = previous {
            if can_break_between(previous, grapheme) {
                pieces.push(&word[start..index]);
                start = index;
            }
        }
        previous = Some(grapheme);
    }
    pieces.push(&word[start..]);
    pieces
}

/// Whether a line may break between two grapheme clusters inside a word.
fn can_break_between(before: &str, after: &str) -> bool {
    let next_to_wide = display_width(before) == 2 || display_width(after) == 2;
    let after_starts = after
        .chars()
        .next()
        .is_some_and(|c| NO_LINE_START.contains(c));
    let before_ends = before
        .chars()
        .last()
        .is_some_and(|c| NO_LINE_END.contains(c));
    next_to_wide && !after_starts && !before_ends
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_stays_on_one_line() {
        assert_eq!(wrap("hello world", 20), ["hello world"]);
    }

    #[test]
    fn breaks_at_spaces() {
        assert_eq!(
            wrap("the quick brown fox jumps", 10),
            ["the quick", "brown fox", "jumps"]
        );
    }

    #[test]
    fn a_word_exactly_filling_the_line_fits() {
        assert_eq!(wrap("abcde fghij", 5), ["abcde", "fghij"]);
    }

    #[test]
    fn long_words_are_split() {
        assert_eq!(wrap("abcdefghij xy", 4), ["abcd", "efgh", "ij", "xy"]);
    }

    #[test]
    fn empty_text_gives_no_lines() {
        assert!(wrap("", 10).is_empty());
        assert!(wrap("   ", 10).is_empty());
    }

    #[test]
    fn wide_characters_count_as_two_columns() {
        // Each of these CJK characters is two columns wide.
        assert_eq!(display_width("日本語"), 6);
        assert_eq!(wrap("日本語 日本語", 8), ["日本語", "日本語"]);
    }

    #[test]
    fn cjk_text_breaks_between_characters() {
        assert_eq!(wrap("一二三四五", 4), ["一二", "三四", "五"]);
        // Mixed text: "Rust" stays whole, and breaks fall next to CJK.
        assert_eq!(wrap("これはRustです", 8), ["これは", "Rustです"]);
    }

    #[test]
    fn closing_punctuation_does_not_start_a_line() {
        // "。" may not start a line, so "す。" moves down together.
        assert_eq!(
            wrap("日本語の文章です。", 8),
            ["日本語の", "文章で", "す。"]
        );
        // "「" may not end a line, so it moves down with "本".
        assert_eq!(wrap("日本「本」", 6), ["日本", "「本」"]);
    }

    #[test]
    fn link_numbers_next_to_cjk_stay_whole() {
        // "ー" may not start a line either, so "ベー" stays together.
        assert_eq!(
            wrap("言語は[209]ガベージ", 10),
            ["言語は", "[209]ガ", "ベージ"]
        );
    }

    #[test]
    fn grapheme_clusters_are_not_split() {
        // "e" followed by a combining acute accent is one column wide.
        let word = "e\u{301}e\u{301}e\u{301}";
        assert_eq!(display_width(word), 3);
        assert_eq!(wrap(word, 2), ["e\u{301}e\u{301}", "e\u{301}"]);
    }

    #[test]
    fn non_breaking_spaces_do_not_break() {
        assert_eq!(wrap("a\u{a0}b c", 3), ["a\u{a0}b", "c"]);
    }
}
