//! Link hints: short labels on the links on screen, typed to follow one
//! without moving through them with Tab.

/// The letters labels are made of: the home row first, then easy reaches.
/// (The same as Vimium's.)
const LETTERS: &str = "sadfjklewcmpgh";

/// Labels for `count` links: all the same length, as short as can be,
/// so no label is the start of another and typing a whole one follows it
/// at once.
pub(crate) fn labels(count: usize) -> Vec<String> {
    let letters: Vec<char> = LETTERS.chars().collect();
    let base = letters.len();
    // The fewest letters that give `count` different labels.
    let mut length = 1;
    let mut possible = base;
    while possible < count {
        length += 1;
        possible = possible.saturating_mul(base);
    }
    (0..count)
        .map(|mut number| {
            // `number` written in base `base`, one letter per digit, most
            // significant first.
            let mut label = vec![letters[0]; length];
            for slot in label.iter_mut().rev() {
                *slot = letters[number % base];
                number /= base;
            }
            label.into_iter().collect()
        })
        .collect()
}

/// The hints on screen while the user types a label.
pub(crate) struct Hints {
    /// Each link on screen, as its index in the page's links, with its
    /// label and where it starts on screen (row, column).
    pub(crate) links: Vec<Hint>,
    /// The letters typed so far.
    pub(crate) typed: String,
    /// Whether to open the link in a new tab.
    pub(crate) new_tab: bool,
}

/// One link's hint.
pub(crate) struct Hint {
    pub(crate) link: usize,
    pub(crate) label: String,
    pub(crate) row: usize,
    pub(crate) column: usize,
}

/// What typing a letter did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Typed {
    /// Some labels start with what has been typed: keep going.
    More,
    /// A whole label was typed: follow this link (its index in the page's
    /// links).
    Link(usize),
}

impl Hints {
    /// Hints for `links`, each a link's index and where it starts on screen.
    pub(crate) fn new(links: Vec<(usize, usize, usize)>, new_tab: bool) -> Hints {
        let labels = labels(links.len());
        Hints {
            links: links
                .into_iter()
                .zip(labels)
                .map(|((link, row, column), label)| Hint {
                    link,
                    label,
                    row,
                    column,
                })
                .collect(),
            typed: String::new(),
            new_tab,
        }
    }

    /// Types a letter. One that no label continues with is ignored.
    pub(crate) fn type_letter(&mut self, letter: char) -> Typed {
        let mut typed = self.typed.clone();
        typed.push(letter.to_ascii_lowercase());
        if !self.links.iter().any(|hint| hint.label.starts_with(&typed)) {
            return Typed::More;
        }
        self.typed = typed;
        match self.links.iter().find(|hint| hint.label == self.typed) {
            Some(hint) => Typed::Link(hint.link),
            None => Typed::More,
        }
    }

    /// Backspace: forgets the last letter typed.
    pub(crate) fn backspace(&mut self) {
        self.typed.pop();
    }

    /// The hints still showing: those whose labels start with what has been
    /// typed.
    pub(crate) fn showing(&self) -> impl Iterator<Item = &Hint> {
        self.links
            .iter()
            .filter(|hint| hint.label.starts_with(&self.typed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_as_short_as_can_be_and_the_same_length() {
        assert_eq!(labels(0), Vec::<String>::new());
        assert_eq!(labels(3), ["s", "a", "d"]);
        let fourteen = labels(14);
        assert_eq!(fourteen.last().map(String::as_str), Some("h"));
        let fifteen = labels(15);
        assert_eq!(fifteen[..3], ["ss", "sa", "sd"]);
        assert_eq!(fifteen[14], "as");
        // 14 × 14 = 196 two-letter labels, then three letters.
        assert!(labels(196).iter().all(|label| label.len() == 2));
        assert_eq!(labels(197)[196], "ass");
        // All different.
        let mut many = labels(500);
        many.sort();
        many.dedup();
        assert_eq!(many.len(), 500);
    }

    #[test]
    fn typing_a_whole_label_picks_its_link() {
        // 20 links: two-letter labels. Link 7 is at row 7.
        let links = (0..20).map(|link| (link, link, 0)).collect();
        let mut hints = Hints::new(links, false);
        assert_eq!(hints.links[15].label, "aa");

        assert_eq!(hints.type_letter('A'), Typed::More, "upper case counts");
        assert_eq!(hints.showing().count(), 6, "as to ak: links 14 to 19");
        assert_eq!(hints.type_letter('z'), Typed::More, "z is ignored");
        assert_eq!(hints.typed, "a");
        hints.backspace();
        assert_eq!(hints.showing().count(), 20);
        hints.type_letter('s');
        assert_eq!(hints.type_letter('f'), Typed::Link(3));
    }
}
