//! The terminal frontend for Termantula, built on `ratatui` and `crossterm`.
//!
//! This is the only crate that touches the terminal. Everything before it in
//! the pipeline also works headless (for example `termantula --dump`).

mod browser;
mod colors;
mod hints;
mod history;
mod images;
mod menu;
mod palette;
mod prompt;
mod search;
mod svg;
mod tab;

pub use colors::Background;
pub use palette::ColorDepth;

use std::error::Error;
use std::io;
use std::sync::{Arc, mpsc};
use std::thread;

use engine::{Client, JsSettings, Load, Loaded, Loader, Page, Ticket};
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use ratatui_image::picker::Picker;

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
    /// How images are drawn.
    pub images: ImageMode,
    /// How many colours the terminal shows.
    pub colors: ColorDepth,
    /// Which sites' scripts run. The `J` key changes the page's site's
    /// choice, and saves it.
    pub js: JsSettings,
}

/// How the viewer draws images.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageMode {
    /// With the terminal's graphics protocol (Kitty, Sixel or iTerm2), if
    /// it has one, or else with coloured half blocks (`▀`).
    #[default]
    Auto,
    /// With coloured half blocks, whatever the terminal.
    HalfBlocks,
    /// Not at all: each image is shown as its `alt` text.
    Off,
}

/// Something for the event loop to handle.
enum AppEvent {
    /// A key press, resize and so on, or an error reading one.
    Input(io::Result<Event>),
    /// A page finished loading in the background.
    Loaded(Ticket, Loaded),
    /// An image was fetched and decoded, or encoded, in the background.
    Image(images::Done),
    /// A page, on its own thread, has something to tell (see
    /// [`Browser::page_updates`]).
    Page,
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
    let client = Arc::new(client);
    let loader = Loader::new(Arc::clone(&client), move |ticket, loaded| {
        // Sending fails only once the viewer has quit, when no one wants
        // the page any more.
        let _ = loads.send(AppEvent::Loaded(ticket, loaded));
    });
    let pages = sender.clone();
    let spawner = engine::Spawner::new(move || {
        let _ = pages.send(AppEvent::Page);
    });
    let images = sender.clone();
    let workers = images::Workers::new(client, move |done| {
        let _ = images.send(AppEvent::Image(done));
    });
    // Switch the terminal to "raw mode" (keys arrive one at a time, not a
    // line at a time) and to the alternate screen (a blank screen that
    // disappears on exit, leaving the shell as it was).
    let mut terminal = ratatui::try_init()?;
    // Asking the terminal how it draws images reads its answer from the
    // keyboard input, so this comes before the input thread starts.
    let picker = picker(settings.images);
    let result = read_input(sender).and_then(|()| {
        let browser = start_browser(&terminal, page, message, settings, picker, spawner)?;
        event_loop(&mut terminal, browser, &loader, &workers, &events)
    });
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

/// How the terminal draws images, for `mode`: `None` if they aren't drawn.
fn picker(mode: ImageMode) -> Option<Picker> {
    match mode {
        ImageMode::Off => None,
        ImageMode::HalfBlocks => Some(Picker::halfblocks()),
        // A terminal that doesn't answer gets half blocks.
        ImageMode::Auto => {
            Some(Picker::from_query_stdio().unwrap_or_else(|_| Picker::halfblocks()))
        }
    }
}

/// The browser, showing `page` and set up as `settings` asks, for the
/// terminal's size, with its pages on threads `spawner` starts.
fn start_browser(
    terminal: &ratatui::DefaultTerminal,
    page: Page,
    message: Option<String>,
    settings: Settings,
    picker: Option<Picker>,
    spawner: engine::Spawner,
) -> io::Result<Browser> {
    let size = terminal.size()?;
    let mut browser = Browser::with_images(
        page,
        size.width,
        size.height,
        settings.background,
        picker,
        spawner,
    );
    browser.set_search_url(settings.search_url);
    browser.set_color_depth(settings.colors);
    browser.set_js(settings.js);
    if let Some(message) = message {
        browser.set_message(message);
    }
    Ok(browser)
}

/// Whether the event loop goes on after an event.
enum Flow {
    Continue,
    Quit,
}

/// Draws the page and handles key presses, finished loads and images until
/// the user quits.
fn event_loop(
    terminal: &mut ratatui::DefaultTerminal,
    mut browser: Browser,
    loader: &Loader,
    workers: &images::Workers,
    events: &mpsc::Receiver<AppEvent>,
) -> io::Result<()> {
    // What the first page's scripts asked for as it loaded (and the
    // cookies it set).
    start_asked(terminal, &mut browser, loader)?;
    loop {
        browser.update_images();
        terminal.draw(|frame| browser.draw(frame))?;
        // Drawing asks for the images on screen to be encoded.
        workers.start(browser.take_image_jobs());

        // Wait for the next key press, resize, finished load and so on, or
        // until a page's timer is due.
        // If everything that sends events has stopped, nothing more can
        // happen.
        let event = match browser.next_timer() {
            Some(wait) => match events.recv_timeout(wait) {
                Ok(event) => Some(event),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            },
            None => match events.recv() {
                Ok(event) => Some(event),
                Err(_) => return Ok(()),
            },
        };
        if let Some(event) = event
            && let Flow::Quit = handle(event, terminal, &mut browser, loader)?
        {
            save_cookies(loader.client(), &mut browser);
            return Ok(());
        }
        // What pages have told, and the timers that are due, are handled
        // whatever woke the loop, so a busy stream of events doesn't hold
        // them up.
        browser.page_updates();
        browser.run_timers();
        start_asked(terminal, &mut browser, loader)?;
        // Then everything else that has arrived (such as a page's images,
        // which often come together), before drawing again.
        while let Ok(event) = events.try_recv() {
            if let Flow::Quit = handle(event, terminal, &mut browser, loader)? {
                save_cookies(loader.client(), &mut browser);
                return Ok(());
            }
        }
    }
}

/// Handles one event.
fn handle(
    event: AppEvent,
    terminal: &ratatui::DefaultTerminal,
    browser: &mut Browser,
    loader: &Loader,
) -> io::Result<Flow> {
    match event {
        AppEvent::Input(input) => match input? {
            // Only react to presses. (Some terminals also report releases.)
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                match browser.handle_key(key) {
                    Command::Continue => {}
                    Command::Quit => return Ok(Flow::Quit),
                    Command::Load(ticket, request) => {
                        let js = browser.js().clone();
                        let session = browser.session_for(ticket);
                        start_load(terminal, loader, ticket, request, js, session)?;
                    }
                }
                for ticket in browser.take_cancelled() {
                    loader.cancel(ticket);
                }
            }
            Event::Resize(width, height) => browser.resize(width, height),
            _ => {}
        },
        AppEvent::Loaded(ticket, loaded) => match loaded {
            Loaded::Page(page) => browser.finished(ticket, Ok(*page)),
            Loaded::Failed(error) => browser.finished(ticket, Err(error_message(&error))),
            Loaded::Answer(answer) => browser.fetched(ticket, answer.map(|answer| *answer)),
            Loaded::Cancelled => {}
        },
        AppEvent::Image(done) => browser.image_done(done),
        AppEvent::Page => browser.page_updates(),
    }
    start_asked(terminal, browser, loader)?;
    Ok(Flow::Continue)
}

/// Starts the loads pages have asked for themselves, such as forms their
/// scripts sent, and saves the cookies if servers or scripts changed them
/// (even a failed or cancelled load can have set some).
fn start_asked(
    terminal: &ratatui::DefaultTerminal,
    browser: &mut Browser,
    loader: &Loader,
) -> io::Result<()> {
    for (ticket, request) in browser.take_started() {
        let js = browser.js().clone();
        let session = browser.session_for(ticket);
        start_load(terminal, loader, ticket, request, js, session)?;
    }
    for ticket in browser.take_cancelled() {
        loader.cancel(ticket);
    }
    for (ticket, fetch) in browser.take_fetches() {
        loader.fetch(ticket, fetch.request);
    }
    save_cookies(loader.client(), browser);
    Ok(())
}

/// Starts loading what `request` asks for, styled for the terminal's size,
/// running its scripts if `js` allows, with `session` for
/// `sessionStorage`.
fn start_load(
    terminal: &ratatui::DefaultTerminal,
    loader: &Loader,
    ticket: Ticket,
    request: tab::Request,
    js: JsSettings,
    session: engine::Storage,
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
    loader.start(ticket, load, request.initiator, viewport, js, session);
    Ok(())
}

/// Saves the cookies servers have set, and what pages keep in
/// `localStorage`, so they are there next time. If that fails, says so in
/// the status bar.
fn save_cookies(client: &Client, browser: &mut Browser) {
    if let Err(error) = client.save_cookies() {
        browser.set_message(format!("could not save cookies: {error}"));
    }
    if let Err(error) = client.save_storage() {
        browser.set_message(format!("could not save localStorage: {error}"));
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
            &JsSettings::default(),
            &engine::Storage::in_memory(),
        )
        .expect_err("mailto: cannot be loaded");
        assert_eq!(error_message(&error), "unsupported URL scheme `mailto:`");

        let url = Url::parse("file:///no/such/file.html").expect("valid URL");
        let error = engine::load(
            &client,
            url.as_str(),
            &engine::Initiator::User,
            engine::Viewport::default(),
            &JsSettings::default(),
            &engine::Storage::in_memory(),
        )
        .expect_err("missing file");
        let message = error_message(&error);
        assert!(
            message.starts_with("could not read /no/such/file.html: "),
            "{message}"
        );
    }
}
