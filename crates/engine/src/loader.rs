//! Loading pages in the background, so a frontend stays responsive while
//! a page is fetched, parsed and styled.
//!
//! This is the only place that knows how loads run (today, one thread per
//! load). Frontends hand a load over with a [`Ticket`] and get the result
//! back, with the same ticket, through the function they gave
//! [`Loader::new`].

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use net::FetchError;

use crate::{Client, Initiator, JsSettings, Page, Submission, Viewport, fetch, finish_loading};

/// How much stack a load's thread gets. Parsing and styling recurse down
/// the document tree, so this matches a program's main thread (8 MiB on
/// Linux) rather than the 2 MiB other threads get by default.
const STACK_SIZE: usize = 8 * 1024 * 1024;

/// Names one load, so its result can be matched up with what asked for it.
/// The frontend chooses the numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ticket(pub u64);

/// What to load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Load {
    /// A URL, or a local file's path, as [`crate::load`] takes.
    Address(String),
    /// A form to send, as [`crate::load_submission`] takes.
    Submission(Submission),
}

/// How a load ended.
#[derive(Debug)]
pub enum Loaded {
    /// The page, ready to show.
    Page(Box<Page>),
    /// The page could not be fetched.
    Failed(FetchError),
    /// [`Loader::cancel`] was called before it finished.
    Cancelled,
}

/// The function results are handed to. It is called from the thread the
/// load ran on, so it must be safe to share between threads.
type Deliver = dyn Fn(Ticket, Loaded) + Send + Sync;

/// Loads pages in the background and hands each result, with its ticket,
/// to a function.
pub struct Loader {
    client: Arc<Client>,
    deliver: Arc<Deliver>,
    /// Loads cancelled but not yet finished.
    cancelled: Arc<Mutex<HashSet<Ticket>>>,
}

impl Loader {
    /// A loader that fetches with `client` and hands every finished load
    /// to `deliver`, once, from whichever thread it finished on.
    pub fn new(
        client: Arc<Client>,
        deliver: impl Fn(Ticket, Loaded) + Send + Sync + 'static,
    ) -> Loader {
        Loader {
            client,
            deliver: Arc::new(deliver),
            cancelled: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    /// The client pages are fetched with.
    pub fn client(&self) -> &Client {
        &self.client
    }

    /// Starts loading, styled for `viewport`, and returns at once. The
    /// result goes to the deliver function with `ticket`. `initiator` is
    /// who asked for it, as for [`crate::load`]. The page's scripts run if
    /// `js` allows it.
    pub fn start(
        &self,
        ticket: Ticket,
        load: Load,
        initiator: Initiator,
        viewport: Viewport,
        js: JsSettings,
    ) {
        let job = Arc::new(Job {
            ticket,
            load,
            initiator,
            viewport,
            js,
            client: Arc::clone(&self.client),
            deliver: Arc::clone(&self.deliver),
            cancelled: Arc::clone(&self.cancelled),
        });
        let for_thread = Arc::clone(&job);
        let spawned = thread::Builder::new()
            .name("termantula-load".to_string())
            .stack_size(STACK_SIZE)
            .spawn(move || for_thread.run());
        // If the system won't give us a thread, load here instead: slower
        // for the user, but it still works.
        if spawned.is_err() {
            job.run();
        }
    }

    /// Stops a load: its result is [`Loaded::Cancelled`] instead. A fetch
    /// already under way still finishes, but the page is not parsed.
    pub fn cancel(&self, ticket: Ticket) {
        lock(&self.cancelled).insert(ticket);
    }
}

/// One load, with everything it needs to run on its own thread.
struct Job {
    ticket: Ticket,
    load: Load,
    initiator: Initiator,
    viewport: Viewport,
    js: JsSettings,
    client: Arc<Client>,
    deliver: Arc<Deliver>,
    cancelled: Arc<Mutex<HashSet<Ticket>>>,
}

impl Job {
    /// Loads the page and hands over the result.
    fn run(&self) {
        let loaded = match fetch(&self.client, &self.load, &self.initiator) {
            Err(error) => Loaded::Failed(error),
            // Parsing and styling can take a while, so skip them if no
            // one wants the page any more.
            Ok(_) if self.is_cancelled() => Loaded::Cancelled,
            Ok(fetched) => Loaded::Page(Box::new(finish_loading(
                &self.client,
                fetched,
                self.viewport,
                &self.js,
            ))),
        };
        let loaded = if self.take_cancelled() {
            Loaded::Cancelled
        } else {
            loaded
        };
        (self.deliver)(self.ticket, loaded);
    }

    fn is_cancelled(&self) -> bool {
        lock(&self.cancelled).contains(&self.ticket)
    }

    /// Whether this load was cancelled, forgetting that it was, since
    /// tickets are not used twice.
    fn take_cancelled(&self) -> bool {
        lock(&self.cancelled).remove(&self.ticket)
    }
}

/// Locks the set of cancelled loads. A thread that panicked while holding
/// the lock can't have left a set of numbers half-changed, so a poisoned
/// lock is used as it is.
fn lock(cancelled: &Mutex<HashSet<Ticket>>) -> std::sync::MutexGuard<'_, HashSet<Ticket>> {
    cancelled.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// A loader whose results arrive on the returned channel.
    fn loader() -> (Loader, mpsc::Receiver<(Ticket, Loaded)>) {
        let (sender, receiver) = mpsc::channel();
        let client = Arc::new(Client::new().expect("client"));
        let loader = Loader::new(client, move |ticket, loaded| {
            // The test may have stopped listening; that's fine.
            let _ = sender.send((ticket, loaded));
        });
        (loader, receiver)
    }

    /// A page on disk, in its own folder under the system's temp folder.
    fn page_file(name: &str, html: &str) -> String {
        let folder = std::env::temp_dir().join(format!("termantula-loader-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("temp folder");
        let path = folder.join(name);
        std::fs::write(&path, html).expect("write page");
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn loads_in_the_background_and_delivers_with_the_ticket() {
        let (loader, results) = loader();
        let path = page_file("hello.html", "<title>Hello</title><p>Hi</p>");
        loader.start(
            Ticket(7),
            Load::Address(path),
            Initiator::User,
            Viewport::default(),
            JsSettings::default(),
        );
        let (ticket, loaded) = results.recv().expect("a result");
        assert_eq!(ticket, Ticket(7));
        let Loaded::Page(page) = loaded else {
            panic!("expected a page, got {loaded:?}");
        };
        assert_eq!(page.title().as_deref(), Some("Hello"));
    }

    #[test]
    fn scripts_run_where_allowed() {
        let (loader, results) = loader();
        let path = page_file(
            "scripted.html",
            "<title>Before</title><script>document.title = 'After'</script>",
        );
        for (ticket, run) in [(1, false), (2, true)] {
            loader.start(
                Ticket(ticket),
                Load::Address(path.clone()),
                Initiator::User,
                Viewport::default(),
                JsSettings::new(run),
            );
            let (_, loaded) = results.recv().expect("a result");
            let Loaded::Page(page) = loaded else {
                panic!("expected a page, got {loaded:?}");
            };
            assert_eq!(page.scripting(), run);
            let title = if run { "After" } else { "Before" };
            assert_eq!(page.title().as_deref(), Some(title));
        }
    }

    #[test]
    fn failures_are_delivered() {
        let (loader, results) = loader();
        loader.start(
            Ticket(1),
            Load::Address("/no/such/termantula/page.html".to_string()),
            Initiator::User,
            Viewport::default(),
            JsSettings::default(),
        );
        let (ticket, loaded) = results.recv().expect("a result");
        assert_eq!(ticket, Ticket(1));
        assert!(matches!(loaded, Loaded::Failed(_)), "got {loaded:?}");
    }

    #[test]
    fn cancelled_loads_say_so() {
        let (loader, results) = loader();
        let path = page_file("cancelled.html", "<p>Never shown</p>");
        // Cancelling before starting is the only order a test can count
        // on: a local file loads faster than the next line runs.
        loader.cancel(Ticket(3));
        loader.start(
            Ticket(3),
            Load::Address(path.clone()),
            Initiator::User,
            Viewport::default(),
            JsSettings::default(),
        );
        let (ticket, loaded) = results.recv().expect("a result");
        assert_eq!(ticket, Ticket(3));
        assert!(matches!(loaded, Loaded::Cancelled), "got {loaded:?}");

        // The cancellation is used up: the same ticket loads next time.
        loader.start(
            Ticket(3),
            Load::Address(path),
            Initiator::User,
            Viewport::default(),
            JsSettings::default(),
        );
        let (_, loaded) = results.recv().expect("a result");
        assert!(matches!(loaded, Loaded::Page(_)), "got {loaded:?}");
    }
}
