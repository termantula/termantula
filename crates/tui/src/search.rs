//! Finding text on the page, for `/` search.

use paint::Grid;

/// Where a match is: a row, and the columns from `start` up to (not
/// including) `end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Match {
    pub(crate) row: usize,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

/// Every place `query` is on the first `rows` rows of `grid`, top to
/// bottom and left to right, not overlapping. Matches don't run from one
/// row to the next.
///
/// The search ignores case if `query` has no capital letters, and matches
/// case exactly if it has, as vim's and less's "smart case" do.
pub(crate) fn find(grid: &Grid, rows: usize, query: &str) -> Vec<Match> {
    if query.is_empty() {
        return Vec::new();
    }
    let ignore_case = !query.chars().any(char::is_uppercase);
    let query = if ignore_case {
        query.to_lowercase()
    } else {
        query.to_string()
    };

    let mut matches = Vec::new();
    for row in 0..rows {
        // The row's text, and for each byte of it the column it is in.
        let mut text = String::new();
        let mut columns = Vec::new();
        for (column, cell) in grid.row(row).iter().enumerate() {
            for c in cell.symbol.chars() {
                // Lower-casing can change a character's length in bytes
                // (and even turn it into two), so map every byte it makes.
                let before = text.len();
                if ignore_case {
                    text.extend(c.to_lowercase());
                } else {
                    text.push(c);
                }
                columns.extend(std::iter::repeat_n(column, text.len() - before));
            }
        }

        let cells = grid.row(row);
        let mut from = 0;
        while let Some(found) = text[from..].find(&query) {
            let start = from + found;
            let end = start + query.len();
            // A wide character's second cell (empty) is part of it.
            let mut end_column = columns[end - 1] + 1;
            while cells
                .get(end_column)
                .is_some_and(|cell| cell.symbol.is_empty())
            {
                end_column += 1;
            }
            matches.push(Match {
                row,
                start: columns[start],
                end: end_column,
            });
            from = end;
        }
    }
    matches
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::Page;
    use url::Url;

    fn painted(html: &str) -> Grid {
        let url = Url::parse("https://example.com/").expect("valid URL");
        let page = Page::from_html(html, url, engine::Viewport::default());
        Grid::new(&page.paint(40))
    }

    fn at(row: usize, start: usize, end: usize) -> Match {
        Match { row, start, end }
    }

    #[test]
    fn finds_every_match_in_order() {
        let grid = painted("<p>one two one</p><p>bone</p>");
        assert_eq!(
            find(&grid, grid.len(), "one"),
            [at(0, 0, 3), at(0, 8, 11), at(2, 1, 4)]
        );
        assert_eq!(find(&grid, grid.len(), "three"), []);
        assert_eq!(find(&grid, grid.len(), ""), []);
        assert_eq!(find(&grid, 1, "bone"), [], "only the rows asked for");
    }

    #[test]
    fn smart_case() {
        let grid = painted("<p>Rust rust RUST</p>");
        assert_eq!(find(&grid, 1, "rust").len(), 3, "lower case ignores case");
        assert_eq!(
            find(&grid, 1, "Rust"),
            [at(0, 0, 4)],
            "capitals match exactly"
        );
    }

    #[test]
    fn matches_do_not_overlap() {
        let grid = painted("<p>aaaa</p>");
        assert_eq!(find(&grid, 1, "aa"), [at(0, 0, 2), at(0, 2, 4)]);
    }

    #[test]
    fn wide_and_non_ascii_characters_map_to_their_columns() {
        // 日本 takes columns 0 to 3; " é" then 4 and 5.
        let grid = painted("<p>日本 é x</p>");
        assert_eq!(find(&grid, 1, "本"), [at(0, 2, 4)], "both its cells");
        assert_eq!(find(&grid, 1, "É x"), []);
        assert_eq!(find(&grid, 1, "é x"), [at(0, 5, 8)]);
        // "İ" lower-cases to two characters: the columns still line up.
        let grid = painted("<p>İx x</p>");
        assert_eq!(find(&grid, 1, "x"), [at(0, 1, 2), at(0, 3, 4)]);
    }
}
