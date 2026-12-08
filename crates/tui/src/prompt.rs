//! A one-line text prompt on the bottom row, such as the URL bar.

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Position, Rect};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

/// What a key press in a prompt did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PromptResult {
    /// The text was edited, or the cursor moved: keep the prompt open.
    Editing,
    /// Esc or Ctrl-C: close the prompt and do nothing.
    Cancelled,
    /// Enter: close the prompt and use this text.
    Submitted(String),
}

/// A prompt: a label such as `Open: ` and the text typed after it.
pub(crate) struct Prompt {
    label: String,
    text: String,
    /// Whether to show each character typed as `*`, for a password.
    secret: bool,
    /// Where the cursor is, as a byte position in `text`. Always on the
    /// boundary between two characters.
    cursor: usize,
}

impl Prompt {
    /// A prompt showing `label`, holding `text`, with the cursor at the end.
    pub(crate) fn new(label: &str, text: String) -> Prompt {
        Prompt {
            label: label.to_string(),
            cursor: text.len(),
            text,
            secret: false,
        }
    }

    /// A prompt like [`Prompt::new`]'s whose text shows as `*`s.
    pub(crate) fn secret(label: &str, text: String) -> Prompt {
        Prompt {
            secret: true,
            ..Prompt::new(label, text)
        }
    }

    /// Edits the text or moves the cursor for one key press.
    pub(crate) fn handle_key(&mut self, key: KeyEvent) -> PromptResult {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => return PromptResult::Cancelled,
            KeyCode::Char('c') if control => return PromptResult::Cancelled,
            KeyCode::Enter => return PromptResult::Submitted(self.text.clone()),

            KeyCode::Left => self.cursor = self.previous_boundary(),
            KeyCode::Right => self.cursor = self.next_boundary(),
            KeyCode::Home => self.cursor = 0,
            KeyCode::Char('a') if control => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            KeyCode::Char('e') if control => self.cursor = self.text.len(),
            KeyCode::Backspace => {
                let start = self.previous_boundary();
                self.text.replace_range(start..self.cursor, "");
                self.cursor = start;
            }
            KeyCode::Delete => {
                let end = self.next_boundary();
                self.text.replace_range(self.cursor..end, "");
            }
            // Ctrl-U: delete everything before the cursor, as in a shell.
            KeyCode::Char('u') if control => {
                self.text.replace_range(..self.cursor, "");
                self.cursor = 0;
            }
            KeyCode::Char(c) if !control => {
                self.text.insert(self.cursor, c);
                self.cursor += c.len_utf8();
            }
            _ => {}
        }
        PromptResult::Editing
    }

    /// Where the character before the cursor starts.
    fn previous_boundary(&self) -> usize {
        self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    /// Where the character after the cursor ends.
    fn next_boundary(&self) -> usize {
        self.text[self.cursor..]
            .chars()
            .next()
            .map_or(self.cursor, |c| self.cursor + c.len_utf8())
    }

    /// Draws the prompt in `area` (one row) and puts the terminal's cursor
    /// in it. If the text is too long, it scrolls so the cursor stays on
    /// screen.
    pub(crate) fn draw(&self, frame: &mut Frame, area: Rect) {
        let (shown, before_cursor) = if self.secret {
            (
                "*".repeat(self.text.chars().count()),
                "*".repeat(self.text[..self.cursor].chars().count()),
            )
        } else {
            (self.text.clone(), self.text[..self.cursor].to_string())
        };
        let line = format!("{}{shown}", self.label);
        let cursor_column = self.label.width() + before_cursor.width();
        // Keep the last column free for the cursor at the end of the text.
        let room = usize::from(area.width).saturating_sub(1);
        let offset = cursor_column.saturating_sub(room);
        let offset = u16::try_from(offset).unwrap_or(u16::MAX);
        frame.render_widget(Paragraph::new(line).scroll((0, offset)), area);

        let column = u16::try_from(cursor_column)
            .unwrap_or(u16::MAX)
            .saturating_sub(offset);
        frame.set_cursor_position(Position::new(area.x.saturating_add(column), area.y));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn press(prompt: &mut Prompt, code: KeyCode) -> PromptResult {
        prompt.handle_key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn control(prompt: &mut Prompt, c: char) -> PromptResult {
        prompt.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
    }

    fn type_text(prompt: &mut Prompt, text: &str) {
        for c in text.chars() {
            press(prompt, KeyCode::Char(c));
        }
    }

    /// The prompt drawn on a row `width` cells wide, and the cursor's column.
    fn drawn(prompt: &Prompt, width: u16) -> (String, u16) {
        let mut terminal = Terminal::new(TestBackend::new(width, 1)).expect("test terminal");
        terminal
            .draw(|frame| prompt.draw(frame, frame.area()))
            .expect("draw");
        let buffer = terminal.backend().buffer().clone();
        let text: String = (0..width).map(|x| buffer[(x, 0)].symbol()).collect();
        let cursor = terminal.get_cursor_position().expect("cursor").x;
        (text.trim_end().to_string(), cursor)
    }

    #[test]
    fn typing_and_submitting() {
        let mut prompt = Prompt::new("Open: ", String::new());
        type_text(&mut prompt, "example.com");
        assert_eq!(
            press(&mut prompt, KeyCode::Enter),
            PromptResult::Submitted("example.com".to_string())
        );
    }

    #[test]
    fn editing_in_the_middle() {
        let mut prompt = Prompt::new("Open: ", "exmple".to_string());
        for _ in 0..4 {
            press(&mut prompt, KeyCode::Left);
        }
        type_text(&mut prompt, "a");
        assert_eq!(prompt.text, "example");
        press(&mut prompt, KeyCode::Home);
        press(&mut prompt, KeyCode::Delete);
        assert_eq!(prompt.text, "xample");
        press(&mut prompt, KeyCode::End);
        press(&mut prompt, KeyCode::Backspace);
        assert_eq!(prompt.text, "xampl");
        press(&mut prompt, KeyCode::Left);
        press(&mut prompt, KeyCode::Left);
        control(&mut prompt, 'u');
        assert_eq!(prompt.text, "pl");
        assert_eq!(prompt.cursor, 0);
        // Nothing to delete or move past at the ends.
        press(&mut prompt, KeyCode::Backspace);
        press(&mut prompt, KeyCode::Left);
        control(&mut prompt, 'e');
        press(&mut prompt, KeyCode::Delete);
        press(&mut prompt, KeyCode::Right);
        assert_eq!((prompt.text.as_str(), prompt.cursor), ("pl", 2));
    }

    #[test]
    fn esc_and_ctrl_c_cancel() {
        let mut prompt = Prompt::new("Open: ", "x".to_string());
        assert_eq!(press(&mut prompt, KeyCode::Esc), PromptResult::Cancelled);
        assert_eq!(control(&mut prompt, 'c'), PromptResult::Cancelled);
    }

    #[test]
    fn non_ascii_text_is_edited_by_character() {
        let mut prompt = Prompt::new("Open: ", "日本".to_string());
        press(&mut prompt, KeyCode::Backspace);
        assert_eq!(prompt.text, "日");
        type_text(&mut prompt, "é");
        press(&mut prompt, KeyCode::Left);
        press(&mut prompt, KeyCode::Backspace);
        assert_eq!(prompt.text, "é");
    }

    #[test]
    fn the_cursor_is_after_the_text_and_long_text_scrolls() {
        let prompt = Prompt::new("Open: ", "日本".to_string());
        // Each of 日本 takes two columns. (The test terminal shows the second
        // column of a wide character as a blank.)
        assert_eq!(drawn(&prompt, 20), ("Open: 日 本".to_string(), 10));

        let prompt = Prompt::new("Open: ", "abcdefghijklmnopqrstuvwxyz".to_string());
        let (text, cursor) = drawn(&prompt, 20);
        assert_eq!(cursor, 19, "the cursor stays on screen");
        assert_eq!(text, "hijklmnopqrstuvwxyz", "the end of the text shows");
    }
}
