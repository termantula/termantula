//! A grid of character cells: a [`DisplayList`] drawn, ready to be shown
//! by a frontend or printed as text.

use std::fmt::Write;

use layout::{Rgba, TextStyle, display_width};
use unicode_segmentation::UnicodeSegmentation;

use crate::{DisplayList, Item};

/// One character cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// What is in it: one grapheme (a character, perhaps with accents
    /// joined to it). A wide character fills two cells: the first holds it,
    /// and the second is empty (`""`).
    pub symbol: String,
    /// How it looks.
    pub style: TextStyle,
    /// The link it is part of, as an index in [`DisplayList::links`].
    pub link: Option<usize>,
}

impl Cell {
    /// An empty cell in the default style.
    fn blank() -> Cell {
        Cell {
            symbol: " ".to_string(),
            style: TextStyle::default(),
            link: None,
        }
    }

    /// Whether this is the second half of a wide character.
    pub fn is_continuation(&self) -> bool {
        self.symbol.is_empty()
    }
}

/// A display list drawn into rows of cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grid {
    /// The rows, from the top. Each is as long as its last drawn cell, so
    /// rows can differ in length.
    rows: Vec<Vec<Cell>>,
}

impl Grid {
    /// Draws a display list's items, in order.
    pub fn new(list: &DisplayList) -> Grid {
        let mut grid = Grid {
            rows: vec![Vec::new(); list.rows],
        };
        for item in &list.items {
            match item {
                Item::Fill { area, color } => {
                    for row in area.row..area.row + area.height {
                        for column in area.column..area.column + area.width {
                            grid.fill(row, column, *color);
                        }
                    }
                }
                Item::Text {
                    row,
                    column,
                    text,
                    style,
                    link,
                } => grid.text(*row, *column, text, *style, *link),
                // Drawn by whoever shows the page, over the text.
                Item::Image { .. } => {}
            }
        }
        grid
    }

    /// How many rows there are.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether there are no rows.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Row `row`'s cells, or none past the bottom.
    pub fn row(&self, row: usize) -> &[Cell] {
        self.rows.get(row).map_or(&[], Vec::as_slice)
    }

    /// Row `row`'s text, without spaces at the end.
    pub fn row_text(&self, row: usize) -> String {
        let text: String = self
            .row(row)
            .iter()
            .map(|cell| cell.symbol.as_str())
            .collect();
        text.trim_end().to_string()
    }

    /// Every row's text, without blank rows at the end.
    pub fn lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = (0..self.len()).map(|row| self.row_text(row)).collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines
    }

    /// The cell at `row`, `column`, adding empty cells to reach it.
    fn cell_mut(&mut self, row: usize, column: usize) -> &mut Cell {
        if self.rows.len() <= row {
            self.rows.resize(row + 1, Vec::new());
        }
        let cells = &mut self.rows[row];
        if cells.len() <= column {
            cells.resize(column + 1, Cell::blank());
        }
        &mut cells[column]
    }

    /// Gets a cell ready to be drawn over: if it holds half of a wide
    /// character, the other half becomes a space.
    fn clear_half(&mut self, row: usize, column: usize) {
        let cells = &mut self.rows[row];
        if cells[column].is_continuation() && column > 0 {
            cells[column - 1].symbol = " ".to_string();
        }
        if let Some(next) = cells.get_mut(column + 1)
            && next.is_continuation()
        {
            next.symbol = " ".to_string();
        }
    }

    /// Fills a cell with a colour, covering what was in it.
    fn fill(&mut self, row: usize, column: usize, color: Rgba) {
        self.cell_mut(row, column);
        self.clear_half(row, column);
        *self.cell_mut(row, column) = Cell {
            symbol: " ".to_string(),
            style: TextStyle {
                background: Some(color),
                ..TextStyle::default()
            },
            link: None,
        };
    }

    /// Draws text from `row`, `column` rightwards. Where the text has no
    /// background of its own, what is behind it shows through.
    fn text(
        &mut self,
        row: usize,
        mut column: usize,
        text: &str,
        style: TextStyle,
        link: Option<usize>,
    ) {
        for grapheme in text.graphemes(true) {
            let width = display_width(grapheme);
            // Zero-width characters on their own (such as a zero-width
            // space) take no cell.
            if width == 0 {
                continue;
            }
            for offset in 0..width {
                self.cell_mut(row, column + offset);
                self.clear_half(row, column + offset);
            }
            for offset in 0..width {
                let cell = self.cell_mut(row, column + offset);
                let background = style.background.or(cell.style.background);
                *cell = Cell {
                    symbol: if offset == 0 {
                        grapheme.to_string()
                    } else {
                        String::new()
                    },
                    style: TextStyle {
                        background,
                        ..style
                    },
                    link,
                };
            }
            column += width;
        }
    }

    /// The stretches of text not in the default style, one per line, for
    /// debugging and snapshot tests: where each is (row and column, counting
    /// from 1), its text, and its style, like `3:1 "Title"  #333333 bold`.
    pub fn dump_styles(&self) -> String {
        let mut out = String::new();
        for (row, cells) in self.rows.iter().enumerate() {
            let mut column = 0;
            while column < cells.len() {
                let style = cells[column].style;
                let start = column;
                let mut text = String::new();
                while column < cells.len() && cells[column].style == style {
                    text.push_str(&cells[column].symbol);
                    column += 1;
                }
                if style != TextStyle::default() {
                    let _ = writeln!(
                        out,
                        "{}:{} {:?}  {}",
                        row + 1,
                        start + 1,
                        text,
                        describe(&style)
                    );
                }
            }
        }
        out
    }
}

impl DisplayList {
    /// The page as text, as printed by `termantula --dump`: each row, then
    /// a numbered list of the links' addresses.
    pub fn dump(&self) -> String {
        let lines = Grid::new(self).lines();
        let mut out = String::new();
        for line in &lines {
            out.push_str(line);
            out.push('\n');
        }
        let references: Vec<(usize, &str)> = self
            .links
            .iter()
            .filter_map(|link| match &link.target {
                crate::Target::Url { url, number, .. } => Some((*number, url.as_str())),
                crate::Target::Control(_) => None,
            })
            .collect();
        if let Some(&(last, _)) = references.last() {
            if !lines.is_empty() {
                out.push('\n');
            }
            out.push_str("References\n\n");
            let number_width = last.to_string().len();
            for (number, url) in references {
                let _ = writeln!(out, "  {number:>number_width$}. {url}");
            }
        }
        out
    }
}

impl DisplayList {
    /// The stretches of text not in the default style, as
    /// [`Grid::dump_styles`] gives them.
    pub fn dump_styles(&self) -> String {
        Grid::new(self).dump_styles()
    }
}

/// A text style as a short description, like `#3366cc underline`.
fn describe(style: &TextStyle) -> String {
    let hex = |color: Rgba| {
        let Rgba {
            red,
            green,
            blue,
            alpha,
        } = color;
        if alpha == 255 {
            format!("#{red:02x}{green:02x}{blue:02x}")
        } else {
            format!("#{red:02x}{green:02x}{blue:02x}{alpha:02x}")
        }
    };
    let mut parts = Vec::new();
    if let Some(color) = style.color {
        parts.push(hex(color));
    }
    if let Some(background) = style.background {
        parts.push(format!("on {}", hex(background)));
    }
    for (on, name) in [
        (style.bold, "bold"),
        (style.italic, "italic"),
        (style.underline, "underline"),
        (style.line_through, "line-through"),
    ] {
        if on {
            parts.push(name.to_string());
        }
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CellRect;

    fn text(row: usize, column: usize, text: &str) -> Item {
        Item::Text {
            row,
            column,
            text: text.to_string(),
            style: TextStyle::default(),
            link: None,
        }
    }

    fn list(items: Vec<Item>) -> DisplayList {
        DisplayList {
            items,
            rows: 1,
            columns: 10,
            links: Vec::new(),
            anchors: Default::default(),
            canvas: None,
        }
    }

    const RED: Rgba = Rgba {
        red: 255,
        green: 0,
        blue: 0,
        alpha: 255,
    };

    #[test]
    fn text_goes_where_it_is_placed() {
        let grid = Grid::new(&list(vec![text(0, 2, "ab"), text(2, 0, "c")]));
        assert_eq!(grid.lines(), ["  ab", "", "c"]);
    }

    #[test]
    fn wide_characters_take_two_cells() {
        let grid = Grid::new(&list(vec![text(0, 0, "日本x")]));
        let symbols: Vec<&str> = grid
            .row(0)
            .iter()
            .map(|cell| cell.symbol.as_str())
            .collect();
        assert_eq!(symbols, ["日", "", "本", "", "x"]);
        assert_eq!(grid.row_text(0), "日本x");
    }

    #[test]
    fn drawing_over_half_a_wide_character_blanks_the_other_half() {
        // "a" lands on the second half of 日, and "b" on the first half of 本.
        let grid = Grid::new(&list(vec![
            text(0, 0, "日本"),
            text(0, 1, "a"),
            text(0, 2, "b"),
        ]));
        assert_eq!(grid.row_text(0), " ab");
    }

    #[test]
    fn accents_stay_with_their_letter() {
        // "e" followed by a combining acute accent is one grapheme, one cell.
        let grid = Grid::new(&list(vec![text(0, 0, "e\u{301}x\u{200b}y")]));
        assert_eq!(grid.row(0).len(), 3);
        assert_eq!(grid.row(0)[0].symbol, "e\u{301}");
    }

    #[test]
    fn text_shows_the_fill_behind_it() {
        let grid = Grid::new(&list(vec![
            Item::Fill {
                area: CellRect {
                    column: 0,
                    row: 0,
                    width: 3,
                    height: 2,
                },
                color: RED,
            },
            text(0, 1, "x"),
        ]));
        assert_eq!(grid.row(0)[1].symbol, "x");
        assert_eq!(grid.row(0)[1].style.background, Some(RED));
        assert_eq!(grid.row(1).len(), 3);
        assert_eq!(
            grid.dump_styles(),
            "1:1 \" x \"  on #ff0000\n2:1 \"   \"  on #ff0000\n"
        );
    }

    #[test]
    fn a_fill_covers_text_drawn_before_it() {
        let grid = Grid::new(&list(vec![
            text(0, 0, "abc"),
            Item::Fill {
                area: CellRect {
                    column: 1,
                    row: 0,
                    width: 1,
                    height: 1,
                },
                color: RED,
            },
        ]));
        assert_eq!(grid.row_text(0), "a c");
    }

    #[test]
    fn dump_styles_lists_runs_of_one_style() {
        let bold = TextStyle {
            bold: true,
            ..TextStyle::default()
        };
        let grid = Grid::new(&list(vec![
            text(0, 0, "plain "),
            Item::Text {
                row: 0,
                column: 6,
                text: "日b".to_string(),
                style: bold,
                link: None,
            },
        ]));
        assert_eq!(grid.dump_styles(), "1:7 \"日b\"  bold\n");
    }

    #[test]
    fn dump_drops_blank_rows_at_the_end() {
        let mut page = list(vec![text(0, 0, "x")]);
        page.rows = 4;
        assert_eq!(page.dump(), "x\n");
    }
}
