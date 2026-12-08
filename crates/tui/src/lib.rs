//! The terminal frontend for Termantula, built on `ratatui` and `crossterm`.
//!
//! This is the only crate that touches the terminal. Everything before it in
//! the pipeline also works headless (for example `termantula --dump`).

mod browser;
mod colors;
mod hints;
mod history;
mod menu;
mod prompt;
mod search;
mod tab;

pub use colors::Background;

use std::error::Error;
use std::io;

use engine::{Client, Page};
use ratatui::crossterm::event::{self, Event, KeyEventKind};

use browser::{Action, Browser};

/// How the viewer is set up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// The terminal's background, which page colours are adjusted to be
    /// readable on.
    pub background: Background,
    /// What text typed in the URL bar that isn't an address is searched
    /// with: a URL with `%s` where the query goes, such as
    /// [`engine::DEFAULT_SEARCH_URL`].
    pub search_url: String,
}

/// Shows `page` in a full-screen browser until the user quits. Links the
/// user follows are loaded with `client`, which saves its cookies after
/// each page, and shown in the same view. `message`, if any, is shown in
/// the status bar to start with.
pub fn run(
    page: Page,
    client: Client,
    message: Option<String>,
    settings: Settings,
) -> io::Result<()> {
    // Switch the terminal to "raw mode" (keys arrive one at a time, not a
    // line at a time) and to the alternate screen (a blank screen that
    // disappears on exit, leaving the shell as it was).
    let mut terminal = ratatui::try_init()?;
    let result = event_loop(&mut terminal, page, &client, message, settings);
    // Put the terminal back the way it was, even if the loop failed.
    let restored = ratatui::try_restore();
    // Report the loop's error first, if there was one.
    result.and(restored)
}

/// Draws the page and handles key presses until the user quits.
fn event_loop(
    terminal: &mut ratatui::DefaultTerminal,
    page: Page,
    client: &Client,
    message: Option<String>,
    settings: Settings,
) -> io::Result<()> {
    let size = terminal.size()?;
    let mut browser = Browser::new(page, size.width, size.height, settings.background);
    browser.set_search_url(settings.search_url);
    if let Some(message) = message {
        browser.set_message(message);
    }
    save_cookies(client, &mut browser);

    loop {
        terminal.draw(|frame| browser.draw(frame))?;

        // Wait for the next key press, resize, mouse event and so on.
        match event::read()? {
            // Only react to presses. (Some terminals also report releases.)
            Event::Key(key) if key.kind == KeyEventKind::Press => match browser.handle_key(key) {
                Action::Continue => {}
                Action::Quit => return Ok(()),
                Action::Load(request) => {
                    // Show that something is happening while we fetch.
                    let address = &request.address;
                    browser.set_message(match request.post {
                        Some(_) => format!("Sending form to {address} ..."),
                        None => format!("Loading {address} ..."),
                    });
                    terminal.draw(|frame| browser.draw(frame))?;
                    let size = terminal.size()?;
                    let viewport = engine::viewport_for_cells(
                        usize::from(size.width),
                        usize::from(size.height),
                    );
                    let loaded = match (&request.post, url::Url::parse(address)) {
                        (Some(post), Ok(url)) => engine::load_submission(
                            client,
                            &engine::Submission {
                                url,
                                post: Some(post.clone()),
                            },
                            &request.initiator,
                            viewport,
                        ),
                        _ => engine::load(client, address, &request.initiator, viewport),
                    };
                    match loaded {
                        Ok(page) => browser.loaded(request.kind, page),
                        Err(error) => browser.set_message(error_message(&error)),
                    }
                    // Even a failed load can have set cookies, on a redirect.
                    save_cookies(client, &mut browser);
                }
            },
            Event::Resize(width, height) => browser.resize(width, height),
            _ => {}
        }
    }
}

/// Saves the cookies servers have set, so they are there next time.
/// If that fails, says so in the status bar.
fn save_cookies(client: &Client, browser: &mut Browser) {
    if let Err(error) = client.save_cookies() {
        browser.set_message(format!("could not save cookies: {error}"));
    }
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
    use url::Url;

    #[test]
    fn errors_are_explained_on_one_line() {
        let client = Client::new().expect("client");
        let url = Url::parse("mailto:someone@example.com").expect("valid URL");
        let error = engine::load(
            &client,
            url.as_str(),
            &engine::Initiator::User,
            engine::Viewport::default(),
        )
        .expect_err("mailto: cannot be loaded");
        assert_eq!(error_message(&error), "unsupported URL scheme `mailto:`");

        let url = Url::parse("file:///no/such/file.html").expect("valid URL");
        let error = engine::load(
            &client,
            url.as_str(),
            &engine::Initiator::User,
            engine::Viewport::default(),
        )
        .expect_err("missing file");
        let message = error_message(&error);
        assert!(
            message.starts_with("could not read /no/such/file.html: "),
            "{message}"
        );
    }
}
