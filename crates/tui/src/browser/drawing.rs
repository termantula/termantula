//! Drawing the screen: the page, the tab bar, the status bar and link hints.

use super::*;

impl Browser {
    /// Repaints for a new terminal size.
    pub(crate) fn resize(&mut self, width: u16, height: u16) {
        self.width = width;
        self.height = height;
        self.fit_active_tab();
    }

    /// Draws the tab bar (with two tabs or more), the tab on screen and, on
    /// the bottom row, the URL bar or the status bar.
    pub(crate) fn draw(&self, frame: &mut Frame) {
        self.draw_screen(frame);
        if self.color_depth == ColorDepth::Palette256 {
            palette::reduce_to_256(frame.buffer_mut());
        }
    }

    /// Draws everything [`Browser::draw`] does, in 24-bit colour.
    pub(super) fn draw_screen(&self, frame: &mut Frame) {
        let tab_bar_height = u16::from(self.tabs.len() > 1);
        let [tab_bar_area, page_area, status_area] = Layout::vertical([
            Constraint::Length(tab_bar_height),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        if tab_bar_height > 0 {
            self.draw_tab_bar(frame, tab_bar_area);
        }
        let tab = &self.tabs[self.active];
        tab.draw(frame, page_area, self.background, &self.images);
        if let Some(hints) = &self.hints {
            draw_hints(frame, page_area, hints);
        }
        if let Some(menu) = &self.menu {
            menu.draw(frame, page_area);
        }
        if let Some(bar) = &self.prompt {
            bar.prompt.draw(frame, status_area);
            return;
        }

        // The left of the status bar: a message, or else the selected link's
        // address, or else the page's.
        let left = match (&self.message, &self.hints) {
            (Some(message), _) => message.clone(),
            (None, _) if self.menu.is_some() => {
                "↑ ↓ and Enter to choose, Esc to cancel".to_string()
            }
            (None, Some(hints)) if hints.new_tab => {
                format!("Open link in new tab: {}", hints.typed)
            }
            (None, Some(hints)) => format!("Follow link: {}", hints.typed),
            (None, None) => match self.active_load() {
                Some(load) if load.post => {
                    format!("Sending form to {} ... (Esc to stop)", load.address)
                }
                Some(load) => format!("Loading {} ... (Esc to stop)", load.address),
                None => tab.status_address(),
            },
        };
        // The key help goes when there isn't room for it and the address.
        let js = if tab.scripting() { "JS  " } else { "" };
        let busy = busy_label(tab.busy_for());
        let mut right = format!(" {busy}{js}{}  {} ", tab.position(), KEY_HELP);
        if left.width() + 1 + right.width() > usize::from(status_area.width) {
            right = format!(" {busy}{js}{} ", tab.position());
        }
        frame.render_widget(
            Paragraph::new(format!(" {left}")).style(BAR_STYLE),
            status_area,
        );
        // Drawn second, so if the left part is long the right-hand side wins.
        frame.render_widget(
            Paragraph::new(right)
                .style(BAR_STYLE)
                .alignment(Alignment::Right),
            status_area,
        );
    }

    /// Draws the tab bar: each tab's number and title, sharing the width.
    pub(super) fn draw_tab_bar(&self, frame: &mut Frame, area: Rect) {
        let each = usize::from(area.width) / self.tabs.len();
        let spans: Vec<Span> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let label = fit(&format!(" {} {} ", index + 1, tab.title()), each);
                let style = if index == self.active {
                    ACTIVE_TAB_STYLE
                } else {
                    BAR_STYLE
                };
                Span::styled(label, style)
            })
            .collect();
        frame.render_widget(Paragraph::new(Line::from(spans)).style(BAR_STYLE), area);
    }
}

/// Draws the labels of the hints still showing over the page in `area`,
/// each where its link starts.
pub(super) fn draw_hints(frame: &mut Frame, area: Rect, hints: &Hints) {
    for hint in hints.showing() {
        let (Ok(row), Ok(column)) = (u16::try_from(hint.row), u16::try_from(hint.column)) else {
            continue;
        };
        if row >= area.height || column >= area.width {
            continue;
        }
        let label_area = Rect {
            x: area.x + column,
            y: area.y + row,
            width: (area.width - column).min(u16::try_from(hint.label.len()).unwrap_or(u16::MAX)),
            height: 1,
        };
        let label = Span::styled(hint.label.to_uppercase(), HINT_STYLE);
        frame.render_widget(Paragraph::new(Line::from(label)), label_area);
    }
}

/// `text` cut to at most `width` columns, ending in `…` if it was cut, and
/// padded with spaces to `width`.
pub(super) fn fit(text: &str, width: usize) -> String {
    let mut fitted = String::new();
    let mut used = 0;
    if text.width() <= width {
        fitted.push_str(text);
        used = text.width();
    } else if width > 0 {
        for c in text.chars() {
            let char_width = c.width().unwrap_or(0);
            // Leave room for the `…` and a space after it.
            if used + char_width + 2 > width {
                break;
            }
            fitted.push(c);
            used += char_width;
        }
        fitted.push('…');
        used += 1;
    }
    fitted.extend(std::iter::repeat_n(' ', width.saturating_sub(used)));
    fitted
}

/// How many rows of a terminal `height` rows high show the page: all but
/// the status bar, and the tab bar when there is more than one tab.
pub(super) fn page_height(height: u16, tab_count: usize) -> usize {
    let bars = if tab_count > 1 { 2 } else { 1 };
    usize::from(height).saturating_sub(bars)
}

/// What the status bar says of a page that has been `busy` for so long,
/// if it has been long enough to say: `Busy`, then `Busy 3s` and so on.
pub(super) fn busy_label(busy: Option<Duration>) -> String {
    match busy {
        Some(busy) if busy >= BUSY_AFTER => match busy.as_secs() {
            0 => "Busy  ".to_string(),
            seconds => format!("Busy {seconds}s  "),
        },
        _ => String::new(),
    }
}
