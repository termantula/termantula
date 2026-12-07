//! The terminal frontend for Termantula, built on `ratatui` and `crossterm`.
//!
//! This is the only crate that touches the terminal. Everything before it in
//! the pipeline also works headless (for example `termantula --dump`).

mod viewer;

use std::error::Error;
use std::io;

use ratatui::crossterm::event::{self, Event, KeyEventKind};
use termantula_dom::Document;
use termantula_net::FetchError;
use url::Url;

use viewer::{Action, Viewer};

/// Shows `document` in a full-screen browser until the user quits.
///
/// `url` is the address the page was loaded from. It is shown in the status
/// bar and used to resolve relative links. Links the user follows are
/// fetched and shown in the same view.
pub fn run(document: Document, url: Url) -> io::Result<()> {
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
    document: Document,
    url: Url,
) -> io::Result<()> {
    let size = terminal.size()?;
    let mut viewer = Viewer::new(document, url, size.width, size.height);

    loop {
        terminal.draw(|frame| viewer.draw(frame))?;

        // Wait for the next key press, resize, mouse event and so on.
        match event::read()? {
            // Only react to presses. (Some terminals also report releases.)
            Event::Key(key) if key.kind == KeyEventKind::Press => match viewer.handle_key(key) {
                Action::Continue => {}
                Action::Quit => return Ok(()),
                Action::Open(url) => {
                    // Show that something is happening while we fetch.
                    viewer.set_message(format!("Loading {url} ..."));
                    terminal.draw(|frame| viewer.draw(frame))?;
                    match load(&url) {
                        Ok((document, final_url)) => viewer.open_page(document, final_url),
                        Err(error) => viewer.set_message(error_message(&error)),
                    }
                }
            },
            Event::Resize(width, height) => viewer.resize(width, height),
            _ => {}
        }
    }
}

/// Fetches and parses a page. Returns the document and the address it came
/// from after any redirects.
fn load(url: &Url) -> Result<(Document, Url), FetchError> {
    let fetched = termantula_net::fetch(url.as_str())?;
    let document = Document::parse(&fetched.body);
    Ok((document, fetched.url))
}

/// An error and its causes as one line, like
/// `could not fetch https://example.com/: connection refused`.
fn error_message(error: &dyn Error) -> String {
    let mut message = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        message.push_str(": ");
        message.push_str(&error.to_string());
        cause = error.source();
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_fetches_and_parses_a_page() {
        let path = std::env::temp_dir().join("termantula-tui-load-test.html");
        std::fs::write(&path, "<p>Loaded</p>").expect("write test page");
        let url = Url::from_file_path(&path).expect("file URL");

        let (document, final_url) = load(&url).expect("load page");
        assert!(document.dump().contains("\"Loaded\""));
        assert_eq!(final_url.scheme(), "file");
    }

    #[test]
    fn errors_are_explained_on_one_line() {
        let url = Url::parse("mailto:someone@example.com").expect("valid URL");
        let error = load(&url).expect_err("mailto: cannot be loaded");
        assert_eq!(error_message(&error), "unsupported URL scheme `mailto:`");

        let url = Url::parse("file:///no/such/file.html").expect("valid URL");
        let error = load(&url).expect_err("missing file");
        let message = error_message(&error);
        assert!(
            message.starts_with("could not read /no/such/file.html: "),
            "{message}"
        );
    }
}
