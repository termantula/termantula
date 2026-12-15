//! Drawing the tab: its lines of text and their styles, its images, the
//! status bar text, and scrolling.

use super::*;

impl Tab {
    /// Repaints the page for a new size, keeping roughly the same part of it
    /// on screen.
    pub(crate) fn resize(&mut self, width: u16, height: usize, viewport: engine::Viewport) {
        let was_at_bottom = self.scroll > 0 && self.scroll >= self.max_scroll();
        let changed = (width, height, viewport) != (self.width, self.height, self.viewport);
        self.width = width;
        self.height = height;
        self.viewport = viewport;
        if !changed {
            return;
        }
        // Until the page is painted at the new width, the old frame is
        // shown, scrolled as it was.
        self.scroll = self.scroll.min(self.max_scroll());
        let after = After::Resized {
            old_rows: self.rows,
            was_at_bottom,
        };
        self.send_then(engine::Request::View(self.view()), after);
    }

    /// Draws the page's visible lines in `area`, with colours adjusted for
    /// a terminal with `background`.
    pub(crate) fn draw(
        &self,
        frame: &mut Frame,
        area: Rect,
        background: Background,
        images: &Images,
    ) {
        let visible: Vec<Line> = (self.scroll..self.rows)
            .take(usize::from(area.height))
            .map(|index| self.styled_line(index, background))
            .collect();
        frame.render_widget(Paragraph::new(visible), area);
        // Over the blank cells left for them. An image whose first cell
        // another image is drawn over is left out: in kitty, an image is
        // sent to the terminal with its first cell, only the first time it
        // is drawn, and it would never get there. It is sent once the
        // image over it has gone, such as a placeholder taken away when
        // the image under it has loaded.
        let visible: Vec<&(Key, usize, usize)> = self.visible_images().collect();
        for (index, &(key, row, column)) in visible.iter().enumerate() {
            let first = ((*row).max(self.scroll), *column);
            if drawn_over(first, &visible[index + 1..]) {
                continue;
            }
            images.draw(frame, area, key, *row as i64 - self.scroll as i64, *column);
        }
    }

    /// The images on screen (if any part of them is), with their top-left
    /// corners on the page.
    pub(crate) fn visible_images(&self) -> impl Iterator<Item = &(Key, usize, usize)> {
        let screen = self.scroll..self.scroll + self.height;
        self.image_places.iter().filter(move |(key, row, _)| {
            *row < screen.end && row + usize::from(key.rows) > screen.start
        })
    }

    /// The images in the page, at the sizes they are drawn at.
    pub(crate) fn image_keys(&self) -> impl Iterator<Item = &Key> {
        self.image_places.iter().map(|(key, _, _)| key)
    }

    /// Notes that the page's images are all still to come (if they are
    /// shown), when the page changes.
    pub(super) fn wait_for_images(&mut self) {
        self.waiting_images = Vec::new();
        if self.images_shown {
            self.send_then(engine::Request::ImageSources, After::ImageSources);
        }
    }

    /// Lays the page out again with the images that have loaded (or failed
    /// to) since the last time, if there are any. Ones never asked for are
    /// fetched. The part of the page on screen stays there, even if images
    /// above it change size.
    pub(crate) fn update_images(&mut self, images: &mut Images) {
        if self.waiting_images.is_empty() {
            return;
        }
        let page_url = self.content.url().clone();
        let mut arrived = Vec::new();
        for url in std::mem::take(&mut self.waiting_images) {
            match images.status(&url, &page_url) {
                Status::Waiting => self.waiting_images.push(url),
                Status::Failed => arrived.push((url, None)),
                Status::Loaded(width, height) => arrived.push((url, Some((width, height)))),
            }
        }
        if arrived.is_empty() {
            return;
        }
        let changed: Vec<Url> = arrived.iter().map(|(url, _)| url.clone()).collect();
        // The rows above the first changed image are the same before and
        // after; it is in the new page if it loaded, the old if it failed.
        let after = After::Images {
            before: first_row(&self.image_places, &changed),
            changed,
            old_rows: self.rows,
            old_scroll: self.scroll,
        };
        self.send_then(engine::Request::Images(arrived), after);
    }

    /// What to show in the status bar: the selected link's address, or
    /// what the selected form control is, or else the page's address.
    pub(crate) fn status_address(&self) -> String {
        match self
            .selected
            .and_then(|selected| self.page.links.get(selected))
        {
            Some(link) => match &link.target {
                paint::Target::Url { url, .. } => url.clone(),
                paint::Target::Control(node) => self.describe_control(*node),
            },
            None => self.url.to_string(),
        }
    }

    /// Row `index` of the page, in the page's styles, with the selected
    /// link highlighted.
    pub(super) fn styled_line(&self, index: usize, background: Background) -> Line<'_> {
        let cells = self.grid.row(index);
        // Trailing blank cells in the default style need not be drawn.
        let used = cells
            .iter()
            .rposition(|cell| cell.symbol != " " || cell.style != Default::default())
            .map_or(0, |last| last + 1);

        // The search matches on this row, and which is current.
        let (matches, current): (&[Match], Option<Match>) = match &self.search {
            Some(search) => (
                &search.matches,
                search
                    .current
                    .and_then(|index| search.matches.get(index).copied()),
            ),
            None => (&[], None),
        };
        let row_matches: Vec<Match> = matches
            .iter()
            .filter(|found| found.row == index)
            .copied()
            .collect();
        let highlight = |column: usize| {
            let in_match =
                |found: &Match| found.row == index && (found.start..found.end).contains(&column);
            if current.as_ref().is_some_and(in_match) {
                Highlight::CurrentMatch
            } else if row_matches.iter().any(in_match) {
                Highlight::Match
            } else if cells[column].link.is_some() && cells[column].link == self.selected {
                Highlight::SelectedLink
            } else {
                Highlight::None
            }
        };
        // Matches can run past the trailing blanks, so draw up to their end.
        let used = row_matches
            .iter()
            .map(|found| found.end.min(cells.len()))
            .fold(used, usize::max);
        let page_background = self.page.canvas.unwrap_or(DEFAULT_PAGE_BACKGROUND);

        // Runs of cells that look the same become one span.
        let mut spans = Vec::new();
        let mut start = 0;
        while start < used {
            let first = &cells[start];
            let kind = highlight(start);
            let mut end = start;
            let mut text = String::new();
            while end < used && cells[end].style == first.style && highlight(end) == kind {
                text.push_str(&cells[end].symbol);
                end += 1;
            }
            let style = terminal_style(&first.style, background, page_background);
            let style = match kind {
                Highlight::None => style,
                Highlight::SelectedLink => style.patch(SELECTED_STYLE),
                Highlight::Match => style.patch(MATCH_STYLE),
                Highlight::CurrentMatch => style.patch(CURRENT_MATCH_STYLE),
            };
            spans.push(Span::styled(text, style));
            start = end;
        }
        Line::from(spans)
    }

    /// Where we are in the page, like `Top`, `Bot`, `All` or `42%`.
    pub(crate) fn position(&self) -> String {
        if self.max_scroll() == 0 {
            "All".to_string()
        } else if self.scroll == 0 {
            "Top".to_string()
        } else if self.scroll >= self.max_scroll() {
            "Bot".to_string()
        } else {
            format!("{}%", self.scroll * 100 / self.max_scroll())
        }
    }

    /// Draws `frame`, the page painted again, keeping the same link
    /// selected, wherever it is now.
    pub(super) fn show_frame(&mut self, frame: engine::Frame) {
        let selected = self.selected.and_then(|link| self.link_node(link));
        self.page = frame.display;
        self.page_title = frame.title;
        self.controls = frame.controls;
        self.rerender();
        self.selected = selected.and_then(|selected| {
            (0..self.page.links.len()).find(|&link| self.link_node(link) == Some(selected))
        });
    }

    /// Draws the page as painted into cells.
    pub(super) fn rerender(&mut self) {
        self.image_places = image_places(&self.page);
        self.grid = Grid::new(&self.page);
        self.rows = self.grid.lines().len();
        self.scroll = self.scroll.min(self.max_scroll());
        // A change to a form control can show or hide links.
        self.selected = self.selected.filter(|&link| link < self.page.links.len());
        // The text may have wrapped differently: find the matches again.
        if let Some(search) = &mut self.search {
            search.matches = search::find(&self.grid, self.rows, &search.query);
            search.current = search
                .current
                .map(|index| index.min(search.matches.len().saturating_sub(1)))
                .filter(|_| !search.matches.is_empty());
        }
    }

    /// How far a page down moves: a screenful, less one line of overlap.
    pub(crate) fn page_step(&self) -> usize {
        self.height.saturating_sub(1).max(1)
    }

    /// The furthest we can scroll: until the last line is at the bottom.
    pub(super) fn max_scroll(&self) -> usize {
        self.rows.saturating_sub(self.height)
    }

    pub(crate) fn scroll_down(&mut self, lines: usize) {
        self.scroll = (self.scroll + lines).min(self.max_scroll());
    }

    pub(crate) fn scroll_up(&mut self, lines: usize) {
        self.scroll = self.scroll.saturating_sub(lines);
    }

    pub(crate) fn scroll_to_top(&mut self) {
        self.scroll = 0;
    }

    pub(crate) fn scroll_to_bottom(&mut self) {
        self.scroll = self.max_scroll();
    }
}

/// The images in `page`, each at its size in cells, with its top-left
/// corner's row and column. Those with addresses that aren't URLs are left
/// out.
pub(super) fn image_places(page: &DisplayList) -> Vec<(Key, usize, usize)> {
    page.items
        .iter()
        .filter_map(|item| match item {
            paint::Item::Image { area, url } => {
                let key = Key {
                    url: Url::parse(url).ok()?,
                    columns: u16::try_from(area.width).ok()?,
                    rows: u16::try_from(area.height).ok()?,
                };
                Some((key, area.row, area.column))
            }
            _ => None,
        })
        .collect()
}

/// The first row any of `images` is on, among `places`.
pub(super) fn first_row(places: &[(Key, usize, usize)], images: &[Url]) -> Option<usize> {
    places
        .iter()
        .filter(|(key, _, _)| images.contains(&key.url))
        .map(|(_, row, _)| *row)
        .min()
}

/// Whether the cell at `(row, column)` on the page is inside any of
/// `images`, each with its top-left corner on the page.
pub(super) fn drawn_over((row, column): (usize, usize), images: &[&(Key, usize, usize)]) -> bool {
    images.iter().any(|(key, top, left)| {
        (*top..top + usize::from(key.rows)).contains(&row)
            && (*left..left + usize::from(key.columns)).contains(&column)
    })
}
