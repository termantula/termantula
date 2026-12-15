//! Finding text on the page with `/`, `n` and `N`.

use super::*;

impl Tab {
    /// `/`: finds `query` on the page and shows the first match at or
    /// below the top of the screen (or the first on the page, if none is).
    pub(crate) fn search(&mut self, query: &str) -> Outcome {
        let matches = search::find(&self.grid, self.rows, query);
        let first = matches
            .iter()
            .position(|found| found.row >= self.scroll)
            .or(if matches.is_empty() { None } else { Some(0) });
        self.search = Some(Search {
            query: query.to_string(),
            matches,
            current: None,
        });
        match first {
            Some(index) => self.show_match(index, false),
            None => Outcome::Message(format!("Not found: {query}")),
        }
    }

    /// The last search's text, for `/` then Enter to search again.
    pub(crate) fn last_search(&self) -> Option<&str> {
        self.search.as_ref().map(|search| search.query.as_str())
    }

    /// `n` and `N`: moves to the next or previous match, wrapping around
    /// at the ends.
    pub(crate) fn next_match(&mut self, forward: bool) -> Outcome {
        let Some(search) = &self.search else {
            return Outcome::Message("Press / to search".to_string());
        };
        let count = search.matches.len();
        if count == 0 {
            return Outcome::Message(format!("Not found: {}", search.query));
        }
        let (index, wrapped) = match (search.current, forward) {
            (None, _) => (0, false),
            (Some(current), true) => ((current + 1) % count, current + 1 == count),
            (Some(current), false) => ((current + count - 1) % count, current == 0),
        };
        self.show_match(index, wrapped)
    }

    /// Makes match `index` the current one and scrolls it into view, a
    /// couple of lines down from the top if it was off screen.
    pub(super) fn show_match(&mut self, index: usize, wrapped: bool) -> Outcome {
        let Some(search) = &mut self.search else {
            return Outcome::Done;
        };
        let Some(found) = search.matches.get(index).copied() else {
            return Outcome::Done;
        };
        search.current = Some(index);
        let count = search.matches.len();
        if found.row < self.scroll || found.row >= self.scroll + self.height {
            self.scroll = found.row.saturating_sub(2).min(self.max_scroll());
        }
        let wrapped = if wrapped { " (wrapped around)" } else { "" };
        Outcome::Message(format!("Match {} of {count}{wrapped}", index + 1))
    }
}
