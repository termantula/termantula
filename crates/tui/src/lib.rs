//! The terminal frontend for Termantula, built on `ratatui` and `crossterm`.
//!
//! This is the only crate that touches the terminal. Everything before it in
//! the pipeline also works headless (for example `termantula --dump`).

mod viewer;

use std::io;

use ratatui::crossterm::event::{self, Event, KeyEventKind};
use termantula_dom::Document;
use url::Url;

use viewer::{Action, Viewer};

/// Shows `document` in a full-screen, scrollable view until the user quits.
///
/// `url` is the address the page was loaded from. It is shown in the status
/// bar and used to resolve relative links.
pub fn run(document: &Document, url: &Url) -> io::Result<()> {
    // Switch the terminal to "raw mode" (keys arrive one at a time, not a
    // line at a time) and to the alternate screen (a blank screen that
    // disappears on exit, leaving the shell as it was).
    let mut terminal = ratatui::try_init()?;
    let result = event_loop(&mut terminal, document, url);
    // Put the terminal back the way it was, even if the loop failed.
    let restored = ratatui::try_restore();
    // Report the loop's error first, if there was one.
    result.and(restored)
}

/// Draws the page and handles key presses until the user quits.
fn event_loop(
    terminal: &mut ratatui::DefaultTerminal,
    document: &Document,
    url: &Url,
) -> io::Result<()> {
    let size = terminal.size()?;
    let mut viewer = Viewer::new(document, url, size.width, size.height);

    loop {
        terminal.draw(|frame| viewer.draw(frame))?;

        // Wait for the next key press, resize, mouse event and so on.
        match event::read()? {
            // Only react to presses. (Some terminals also report releases.)
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                if viewer.handle_key(key) == Action::Quit {
                    return Ok(());
                }
            }
            Event::Resize(width, height) => viewer.resize(width, height),
            _ => {}
        }
    }
}
