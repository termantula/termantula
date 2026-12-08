//! A pop-up menu of a `<select>`'s options, to choose one from.

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::tab::Choice;
use engine::NodeId;

/// How the highlighted option looks.
const HIGHLIGHT_STYLE: Style = Style::new().add_modifier(Modifier::REVERSED);
/// How an option that can't be chosen looks.
const DISABLED_STYLE: Style = Style::new().add_modifier(Modifier::DIM);

/// What a key press in the menu did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuResult {
    /// The highlight moved, or nothing happened: keep the menu open.
    Open,
    /// Esc: close the menu without choosing.
    Cancelled,
    /// Enter: choose this `<option>` of this `<select>`.
    Chosen { select: NodeId, option: NodeId },
}

/// The menu, while it is open.
pub(crate) struct Menu {
    choice: Choice,
    /// The highlighted option, as an index in `choice.options`.
    highlighted: usize,
}

impl Menu {
    /// A menu of `choice`'s options, with the (first) chosen one
    /// highlighted.
    pub(crate) fn new(choice: Choice) -> Menu {
        let highlighted = choice
            .options
            .iter()
            .position(|option| option.selected)
            .or_else(|| choice.options.iter().position(|option| !option.disabled))
            .unwrap_or(0);
        Menu {
            choice,
            highlighted,
        }
    }

    /// Moves the highlight or chooses an option, for one key press.
    pub(crate) fn handle_key(&mut self, key: KeyEvent) -> MenuResult {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let count = self.choice.options.len();
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => return MenuResult::Cancelled,
            KeyCode::Char('c') if control => return MenuResult::Cancelled,
            KeyCode::Enter | KeyCode::Char(' ') => {
                return match self.choice.options.get(self.highlighted) {
                    Some(option) if !option.disabled => MenuResult::Chosen {
                        select: self.choice.node,
                        option: option.node,
                    },
                    _ => MenuResult::Open,
                };
            }
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => self.step(1, count),
            KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab => {
                self.step(count.saturating_sub(1), count)
            }
            KeyCode::Home | KeyCode::Char('g') => {
                self.highlighted = count.saturating_sub(1);
                self.step(1, count);
            }
            KeyCode::End | KeyCode::Char('G') => {
                self.highlighted = 0;
                self.step(count.saturating_sub(1), count);
            }
            _ => {}
        }
        MenuResult::Open
    }

    /// Moves the highlight `by` options down (wrapping around, so `count -
    /// 1` is one up), skipping those that can't be chosen.
    fn step(&mut self, by: usize, count: usize) {
        if count == 0 {
            return;
        }
        let mut next = self.highlighted;
        for _ in 0..count {
            next = (next + by) % count;
            if !self.choice.options[next].disabled {
                self.highlighted = next;
                break;
            }
        }
    }

    /// Draws the menu in `area` (the page's part of the screen), below the
    /// select if there is room, or else above it.
    pub(crate) fn draw(&self, frame: &mut Frame, area: Rect) {
        let options = &self.choice.options;
        // Each option is shown as "  label", with "x " for a chosen option
        // of a select that takes several.
        let widest = options
            .iter()
            .map(|option| option.label.width())
            .max()
            .unwrap_or(0);
        let width = (widest + 4).min(usize::from(area.width));
        let below = area
            .height
            .saturating_sub(u16::try_from(self.choice.row + 1).unwrap_or(u16::MAX));
        let above = u16::try_from(self.choice.row).unwrap_or(u16::MAX);
        let wanted = u16::try_from(options.len() + 2).unwrap_or(u16::MAX);
        let (top, height) = if wanted <= below || below >= above {
            (self.choice.row + 1, wanted.min(below))
        } else {
            let height = wanted.min(above);
            (self.choice.row - usize::from(height), height)
        };
        if height < 3 {
            return;
        }
        // When not all the options fit, scroll to keep the highlighted one
        // in view.
        let visible = usize::from(height - 2);
        let first = (self.highlighted + 1).saturating_sub(visible);

        let column = self
            .choice
            .column
            .min(usize::from(area.width).saturating_sub(width));
        let rect = Rect {
            x: area.x + u16::try_from(column).unwrap_or(0),
            y: area.y + u16::try_from(top).unwrap_or(0),
            width: u16::try_from(width).unwrap_or(area.width),
            height,
        };
        let lines: Vec<Line> = options
            .iter()
            .enumerate()
            .skip(first)
            .take(visible)
            .map(|(index, option)| {
                let mark = if self.choice.multiple && option.selected {
                    "x "
                } else {
                    "  "
                };
                let style = if index == self.highlighted {
                    HIGHLIGHT_STYLE
                } else if option.disabled {
                    DISABLED_STYLE
                } else {
                    Style::new()
                };
                let padding = widest.saturating_sub(option.label.width());
                Line::styled(
                    format!("{mark}{}{}", option.label, " ".repeat(padding)),
                    style,
                )
            })
            .collect();
        frame.render_widget(Clear, rect);
        frame.render_widget(Paragraph::new(lines).block(Block::bordered()), rect);
    }
}
