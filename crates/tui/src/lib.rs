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
use std::sync::{Arc, mpsc};
use std::thread;

use engine::{Client, Load, Loaded, Loader, Page, Ticket};
use ratatui::crossterm::event::{self, Event, KeyEventKind};

use browser::{Browser, Command};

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

/// Something for the event loop to handle.
enum AppEvent {
    /// A key press, resize and so on, or an error reading one.
    Input(io::Result<Event>),
    /// A page finished loading in the background.
    Loaded(Ticket, Loaded),
}

/// Shows `page` in a full-screen browser until the user quits. Links the
/// user follows are loaded in the background with `client`, which saves
/// its cookies after each page, and shown in the same view. `message`, if
/// any, is shown in the status bar to start with.
pub fn run(
    page: Page,
    client: Client,
    message: Option<String>,
    settings: Settings,
) -> io::Result<()> {
    // Key presses and finished loads arrive on one channel, so the loop
    // waits for whichever comes first.
    let (sender, events) = mpsc::channel();
    let loads = sender.clone();
    let loader = Loader::new(Arc::new(client), move |ticket, loaded| {
        // Sending fails only once the viewer has quit, when no one wants
        // the page any more.
        let _ = loads.send(AppEvent::Loaded(ticket, loaded));
    });
    // Switch the terminal to "raw mode" (keys arrive one at a time, not a
    // line at a time) and to the alternate screen (a blank screen that
    // disappears on exit, leaving the shell as it was).
    let mut terminal = ratatui::try_init()?;
    let result = read_input(sender)
        .and_then(|()| event_loop(&mut terminal, page, &loader, &events, message, settings));
    // Put the terminal back the way it was, even if the loop failed.
    let restored = ratatui::try_restore();
    // Report the loop's error first, if there was one.
    result.and(restored)
}

/// Reads key presses and other terminal events on a thread of their own,
/// and sends them to the event loop, until it stops listening or reading
/// fails. (The thread is left waiting for one more key when the viewer
/// quits; it ends with the program.) Fails if the thread can't be started.
fn read_input(sender: mpsc::Sender<AppEvent>) -> io::Result<()> {
    let reader = move || {
        loop {
            let event = event::read();
            let failed = event.is_err();
            if sender.send(AppEvent::Input(event)).is_err() || failed {
                return;
            }
        }
    };
    thread::Builder::new()
        .name("termantula-input".to_string())
        .spawn(reader)?;
    Ok(())
}

/// Draws the page and handles key presses and finished loads until the
/// user quits.
fn event_loop(
    terminal: &mut ratatui::DefaultTerminal,
    page: Page,
    loader: &Loader,
    events: &mpsc::Receiver<AppEvent>,
    message: Option<String>,
    settings: Settings,
) -> io::Result<()> {
    let size = terminal.size()?;
    let mut browser = Browser::new(page, size.width, size.height, settings.background);
    browser.set_search_url(settings.search_url);
    if let Some(message) = message {
        browser.set_message(message);
    }
    save_cookies(loader.client(), &mut browser);

    loop {
        terminal.draw(|frame| browser.draw(frame))?;

        // Wait for the next key press, resize, finished load and so on.
        let Ok(event) = events.recv() else {
            // Everything that sends events has stopped: nothing more can
            // happen.
            return Ok(());
        };
        match event {
            AppEvent::Input(input) => match input? {
                // Only react to presses. (Some terminals also report releases.)
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    match browser.handle_key(key) {
                        Command::Continue => {}
                        Command::Quit => return Ok(()),
                        Command::Load(ticket, request) => {
                            start_load(terminal, loader, ticket, request)?;
                        }
                    }
                    for ticket in browser.take_cancelled() {
                        loader.cancel(ticket);
                    }
                }
                Event::Resize(width, height) => browser.resize(width, height),
                _ => {}
            },
            AppEvent::Loaded(ticket, loaded) => {
                match loaded {
                    Loaded::Page(page) => browser.finished(ticket, Ok(*page)),
                    Loaded::Failed(error) => browser.finished(ticket, Err(error_message(&error))),
                    Loaded::Cancelled => {}
                }
                // Even a failed or cancelled load can have set cookies.
                save_cookies(loader.client(), &mut browser);
            }
        }
    }
}

/// Starts loading what `request` asks for, styled for the terminal's size.
fn start_load(
    terminal: &ratatui::DefaultTerminal,
    loader: &Loader,
    ticket: Ticket,
    request: tab::Request,
) -> io::Result<()> {
    let size = terminal.size()?;
    let viewport = engine::viewport_for_cells(usize::from(size.width), usize::from(size.height));
    let load = match (request.post, url::Url::parse(&request.address)) {
        (Some(post), Ok(url)) => Load::Submission(engine::Submission {
            url,
            post: Some(post),
        }),
        _ => Load::Address(request.address),
    };
    loader.start(ticket, load, request.initiator, viewport);
    Ok(())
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
