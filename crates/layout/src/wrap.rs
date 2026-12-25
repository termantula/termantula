//! Word wrapping that knows how wide each character is in a terminal.

use std::ops::Range;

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
    wrap_ranges(text, width, false)
        .into_iter()
        .map(|range| text[range].to_string())
        .collect()
}

/// Like [`wrap`], but says where each line is in `text`, as a range of byte
/// positions. The renderer uses this to work out where links end up.
///
/// Each line is one unbroken slice of `text`: lines only break at spaces
/// (which are dropped) or between two characters.
///
/// Without `keep_spaces`, `text` must not have runs of spaces or leading or
/// trailing spaces (the renderer has collapsed them). With `keep_spaces`
/// (for `white-space: pre-wrap`), each space takes a column, and spaces at
/// the start of `text` stay as indentation; spaces where a line breaks are
/// dropped.
pub(crate) fn wrap_ranges(text: &str, width: usize, keep_spaces: bool) -> Vec<Range<usize>> {
    let room = LineRoom {
        columns: width.max(1),
        narrowed: false,
    };
    wrap_ranges_with(text, keep_spaces, &mut |_| room)
}

/// The room for one line of text, for [`wrap_ranges_with`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LineRoom {
    /// How many columns wide it is.
    pub(crate) columns: usize,
    /// Whether floats beside it make it narrower than the lines will be
    /// once they are past them. A word too wide for a narrowed line moves
    /// down to a later line, rather than being split.
    pub(crate) narrowed: bool,
}

/// How many narrowed lines in a row may be left empty, for words too wide
/// for them, before a word is split instead.
const MAX_EMPTY_LINES: usize = 500;

/// Like [`wrap_ranges`], but lines can differ in width: `room` gives the
/// room for each line, in order, from where in `text` it starts. It is
/// called once for each line returned. A line left empty, as a word was
/// too wide for it, is an empty range.
pub(crate) fn wrap_ranges_with(
    text: &str,
    keep_spaces: bool,
    room: &mut dyn FnMut(usize) -> LineRoom,
) -> Vec<Range<usize>> {
    let mut lines = LineBuilder::new(room);
    let mut word_start = 0;
    // Spaces seen since the last word.
    let mut spaces = 0;

    for word in text.split(' ') {
        let this_word = word_start..word_start + word.len();
        // The next word starts after this one and the space after it.
        word_start = this_word.end + 1;
        if word.is_empty() {
            spaces += 1;
            continue;
        }
        // How many columns of space go before this word: one between words
        // when spaces are collapsed, otherwise as many as there were.
        let gap = if keep_spaces { spaces + 1 } else { 1 };
        // Spaces at the very start of the text are indentation.
        let leading = if keep_spaces && this_word.start == spaces {
            spaces
        } else {
            0
        };
        spaces = 0;

        for (index, piece) in break_pieces(word).into_iter().enumerate() {
            // `piece` is a range within `word`; make it a range within `text`.
            let piece = this_word.start + piece.start..this_word.start + piece.end;
            let piece_width = display_width(&text[piece.clone()]);
            // The first piece of a word follows a space; the others are
            // joined straight on to the piece before.
            let gap = if index == 0 { gap } else { 0 };

            // Add the piece to the current line if it fits.
            if lines.fits(gap + piece_width) {
                lines.extend(piece.end, gap + piece_width);
                continue;
            }

            // Otherwise the piece starts a new line.
            lines.finish_line();
            lines.open(piece.start, piece_width);
            if index == 0 && leading > 0 && leading + piece_width <= lines.max_width {
                lines.start(piece.start - leading..piece.end, leading + piece_width);
                continue;
            }
            if piece_width <= lines.max_width {
                lines.start(piece, piece_width);
                continue;
            }

            // The piece is wider than a whole line. If it starts with a
            // link number (`[14]`, before text that leaves no room for
            // it), the number gets a line, and the rest starts the next.
            let mut piece = piece;
            // A number is never split, as half a number can't be read: on
            // a line narrower than it, it runs over the end, as a word
            // that can't be broken does in a browser.
            if let Some(number) = link_number_len(&text[piece.clone()]) {
                let number = piece.start..piece.start + number;
                lines.start(number.clone(), display_width(&text[number.clone()]));
                piece = number.end..piece.end;
                let rest_width = display_width(&text[piece.clone()]);
                lines.finish_line();
                lines.open(piece.start, rest_width);
                if rest_width <= lines.max_width {
                    lines.start(piece, rest_width);
                    continue;
                }
            }
            // Otherwise split it anywhere.
            for (offset, grapheme) in text[piece.clone()].grapheme_indices(true) {
                let grapheme_start = piece.start + offset;
                let grapheme = grapheme_start..grapheme_start + grapheme.len();
                let grapheme_width = display_width(&text[grapheme.clone()]);
                if lines.fits(grapheme_width) {
                    lines.extend(grapheme.end, grapheme_width);
                } else {
                    lines.finish_line();
                    lines.open(grapheme.start, grapheme_width);
                    lines.start(grapheme, grapheme_width);
                }
            }
        }
    }

    lines.finish_line();
    lines.lines
}

/// Collects the lines for [`wrap_ranges_with`]. The `'a` is the lifetime
/// of the borrowed `room` function.
struct LineBuilder<'a> {
    /// Gives the room for each new line.
    room: &'a mut dyn FnMut(usize) -> LineRoom,
    /// Whether the room for the next line has been asked for.
    opened: bool,
    /// How wide the line being built (or the next one) may be.
    max_width: usize,
    /// Whether it is narrowed by floats.
    narrowed: bool,
    /// The finished lines.
    lines: Vec<Range<usize>>,
    /// The line being built, if it has anything in it yet.
    current: Option<Range<usize>>,
    /// How wide the line being built is, in columns.
    current_width: usize,
}

impl<'a> LineBuilder<'a> {
    fn new(room: &'a mut dyn FnMut(usize) -> LineRoom) -> LineBuilder<'a> {
        LineBuilder {
            room,
            opened: false,
            max_width: 1,
            narrowed: false,
            lines: Vec::new(),
            current: None,
            current_width: 0,
        }
    }

    /// Whether `width` more columns fit on the line being built. (They never
    /// "fit" on an empty line: an empty line is started with `start`.)
    fn fits(&self, width: usize) -> bool {
        self.current.is_some() && self.current_width + width <= self.max_width
    }

    /// Gets the room for the next line, which starts at `at` with
    /// something `width` columns wide, if it hasn't been got yet. Narrowed
    /// lines too narrow for it are left empty.
    fn open(&mut self, at: usize, width: usize) {
        let mut empty = 0;
        loop {
            if !self.opened {
                let room = (self.room)(at);
                self.max_width = room.columns;
                self.narrowed = room.narrowed;
                self.opened = true;
            }
            if !self.narrowed || width <= self.max_width {
                return;
            }
            if empty == MAX_EMPTY_LINES {
                self.max_width = self.max_width.max(1);
                return;
            }
            self.lines.push(at..at);
            self.opened = false;
            empty += 1;
        }
    }

    /// Starts a new line holding `range`.
    fn start(&mut self, range: Range<usize>, width: usize) {
        self.current = Some(range);
        self.current_width = width;
    }

    /// Extends the line being built to `end`, adding `width` columns.
    fn extend(&mut self, end: usize, width: usize) {
        if let Some(current) = &mut self.current {
            current.end = end;
            self.current_width += width;
        }
    }

    /// Ends the line being built, if there is one.
    fn finish_line(&mut self) {
        if let Some(line) = self.current.take() {
            self.lines.push(line);
            self.opened = false;
        }
        self.current_width = 0;
    }
}

/// Characters that should not start a line: closing brackets and
/// punctuation, and small kana. (Japanese typesetting calls this "kinsoku".)
const NO_LINE_START: &str = "、。，．・：；？！ー）」』】〕〉》｝］〙〗〟’”…‥\
                             ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶ)]},.!?:;";
/// Characters that should not end a line: opening brackets.
const NO_LINE_END: &str = "（「『【〔〈《｛［〘〖〝‘“([{";

/// Splits a word (text with no spaces) into the pieces a line may break
/// between, as ranges of byte positions within `word`.
///
/// This is a simple version of the Unicode line breaking rules
/// (https://www.unicode.org/reports/tr14/): a break is allowed next to a
/// wide character (CJK text, which has no spaces between words), except
/// before closing punctuation or after opening punctuation.
fn break_pieces(word: &str) -> Vec<Range<usize>> {
    // No ASCII character is wide, so an ASCII word, the usual kind, is
    // one piece: no need to look at it character by character.
    if word.is_ascii() {
        return vec![Range {
            start: 0,
            end: word.len(),
        }];
    }
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut previous: Option<&str> = None;

    for (index, grapheme) in word.grapheme_indices(true) {
        if let Some(previous) = previous
            && can_break_between(previous, grapheme)
        {
            pieces.push(start..index);
            start = index;
        }
        previous = Some(grapheme);
    }
    pieces.push(start..word.len());
    pieces
}

/// The narrowest `text` can be wrapped, in columns: its widest piece that
/// cannot be broken (a word, or one CJK character). `text` is collapsed
/// text as the renderer makes it, with forced line breaks as `\n`.
/// See <https://www.w3.org/TR/css-sizing-3/#min-content>
pub(crate) fn min_content_width(text: &str) -> usize {
    text.split(['\n', ' '])
        .flat_map(|word| {
            break_pieces(word)
                .into_iter()
                .map(move |piece| display_width(&word[piece]))
        })
        .max()
        .unwrap_or(0)
}

/// The length in bytes of the link number (`[14]`) that `word` starts
/// with, if it does and has more after it.
fn link_number_len(word: &str) -> Option<usize> {
    let digits = word.strip_prefix('[')?;
    let count = digits.bytes().take_while(u8::is_ascii_digit).count();
    let end = 1 + count + 1;
    (count > 0 && digits[count..].starts_with(']') && end < word.len()).then_some(end)
}

/// Whether a line may break between two grapheme clusters inside a word.
fn can_break_between(before: &str, after: &str) -> bool {
    let next_to_wide = display_width(before) == 2 || display_width(after) == 2;
    if !next_to_wide {
        return false;
    }
    let after_starts = after
        .chars()
        .next()
        .is_some_and(|c| NO_LINE_START.contains(c));
    let before_ends = before
        .chars()
        .last()
        .is_some_and(|c| NO_LINE_END.contains(c));
    !after_starts && !before_ends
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
    fn words_break_only_next_to_wide_characters() {
        let whole = |end| vec![Range { start: 0, end }];
        assert_eq!(break_pieces("unbreakable"), whole(11));
        assert_eq!(break_pieces("café"), whole(5));
        // Between the wide characters, and between them and the rest.
        assert_eq!(break_pieces("ab日本cd"), [0..2, 2..5, 5..8, 8..10]);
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
    fn a_word_too_wide_for_a_line_splits_after_its_link_number() {
        // Lobsters' vote buttons: a link number before the score, in a
        // box five columns wide.
        assert_eq!(wrap("[14]△46", 5), ["[14]", "△46"]);
        assert_eq!(wrap("[14]enormous", 5), ["[14]", "enorm", "ous"]);
        // On a line narrower than the number, it runs over the end.
        assert_eq!(wrap("[14]△98", 3), ["[14]", "△98"]);
        // A word that fits on a line of its own moves down whole.
        assert_eq!(wrap("a [14]△46", 7), ["a", "[14]△46"]);
        // Brackets without a number are split as any word is.
        assert_eq!(wrap("[ab]cdef", 5), ["[ab]c", "def"]);
    }

    #[test]
    fn grapheme_clusters_are_not_split() {
        // "e" followed by a combining acute accent is one column wide.
        let word = "e\u{301}e\u{301}e\u{301}";
        assert_eq!(display_width(word), 3);
        assert_eq!(wrap(word, 2), ["e\u{301}e\u{301}", "e\u{301}"]);
    }

    #[test]
    fn ranges_point_at_each_line_in_the_text() {
        let text = "the quick brown fox";
        let ranges = wrap_ranges(text, 10, false);
        assert_eq!(ranges, [0..9, 10..19]);
        assert_eq!(&text[ranges[0].clone()], "the quick");
    }

    #[test]
    fn non_breaking_spaces_do_not_break() {
        assert_eq!(wrap("a\u{a0}b c", 3), ["a\u{a0}b", "c"]);
    }

    /// The lines `wrap_ranges` gives with `keep_spaces`, as text.
    fn wrap_keeping_spaces(text: &str, width: usize) -> Vec<&str> {
        wrap_ranges(text, width, true)
            .into_iter()
            .map(|range| &text[range])
            .collect()
    }

    #[test]
    fn keeping_spaces_counts_every_space() {
        assert_eq!(wrap_keeping_spaces("a   b c", 10), ["a   b c"]);
        // "a   b" is 5 columns, so "c" (after two spaces) does not fit in 7.
        assert_eq!(wrap_keeping_spaces("a   b  c", 7), ["a   b", "c"]);
    }

    #[test]
    fn keeping_spaces_keeps_indentation() {
        assert_eq!(
            wrap_keeping_spaces("    indented text", 20),
            ["    indented text"]
        );
        // Only the first line is indented; spaces at a break are dropped.
        assert_eq!(
            wrap_keeping_spaces("  one two three", 9),
            ["  one two", "three"]
        );
    }

    #[test]
    fn keeping_spaces_drops_spaces_at_the_end() {
        assert_eq!(wrap_keeping_spaces("end   ", 10), ["end"]);
        assert!(wrap_keeping_spaces("   ", 10).is_empty());
    }

    /// `text` wrapped to lines with the room in `rooms`, one for each line
    /// in turn (the last for all after it), and where each line started
    /// when its room was asked for.
    fn wrap_with_rooms<'a>(text: &'a str, rooms: &[(usize, bool)]) -> (Vec<&'a str>, Vec<usize>) {
        let mut asked = Vec::new();
        let ranges = wrap_ranges_with(text, false, &mut |at| {
            let (columns, narrowed) = rooms[asked.len().min(rooms.len() - 1)];
            asked.push(at);
            LineRoom { columns, narrowed }
        });
        let lines = ranges.into_iter().map(|range| &text[range]).collect();
        (lines, asked)
    }

    #[test]
    fn lines_can_differ_in_width() {
        let (lines, asked) =
            wrap_with_rooms("aa bb cc dd ee ff", &[(5, true), (2, true), (8, false)]);
        assert_eq!(lines, ["aa bb", "cc", "dd ee ff"]);
        // Asked once for each line, as it started.
        assert_eq!(asked, [0, 6, 9]);
    }

    #[test]
    fn a_word_too_wide_for_a_narrowed_line_waits_for_a_wider_one() {
        let (lines, asked) = wrap_with_rooms("tiny enormous", &[(4, true), (4, true), (10, false)]);
        // The second line is left empty.
        assert_eq!(lines, ["tiny", "", "enormous"]);
        assert_eq!(asked, [0, 5, 5]);
        // A line that isn't narrowed splits the word instead.
        let (lines, _) = wrap_with_rooms("enormous", &[(4, false)]);
        assert_eq!(lines, ["enor", "mous"]);
    }
}
