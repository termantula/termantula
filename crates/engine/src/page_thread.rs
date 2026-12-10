//! Running a page on a thread of its own, so that its scripts, however
//! long they take, never stop the viewer from drawing and reading keys.
//!
//! The page (its document and its scripts' engine) moves onto its thread
//! and stays there. The viewer keeps a [`PageHandle`]: it sends the page
//! [`Request`]s through a channel and gets [`Update`]s back through
//! another, each saying what changed: a new [`Frame`] to draw, where the
//! page asked to go, requests its scripts made, and the answer to a
//! request. Between requests, the thread runs the page's timers itself.
//!
//! When the handle is dropped, the page's scripts are stopped, if one is
//! running, and its end of the channel closes: the thread, seeing that,
//! drops the page and ends.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use dom::NodeId;
use paint::DisplayList;
use url::Url;

use crate::controls::ControlInfo;
use crate::{
    FetchError, FetchRequest, HistoryChange, Navigation, Page, Response, Storage, Submission,
    SubmitError, Viewport,
};

/// How much stack a page's thread gets: as much as a load's, since its
/// scripts lay the page out and style it, which recurse down the tree.
const STACK_SIZE: usize = 8 * 1024 * 1024;

/// How long a page's listeners for an event, or its timers due at once,
/// may run before they are stopped. Nothing waits for a page on its own
/// thread, so this is long: about when browsers offer to stop a page
/// whose scripts are slow. (A dump, which waits, allows 100 ms.)
const EVENT_TIME_LIMIT: Duration = Duration::from_secs(10);

/// How often the timers of a page in a tab you aren't looking at may run.
/// Browsers slow such tabs down the same way, to save work.
const THROTTLED_TIMERS: Duration = Duration::from_secs(1);

/// How a page is shown: what it is laid out and painted for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// The size media queries are tested against.
    pub viewport: Viewport,
    /// How many cells wide the page is painted.
    pub columns: usize,
    /// Whether its images are shown (see [`Page::set_images_shown`]).
    pub images_shown: bool,
}

/// When a page's thread runs its timers (`setTimeout`...).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timers {
    /// As each comes due: the page is on screen.
    Running,
    /// At most once a second: the page is in a tab you aren't looking at.
    Throttled,
    /// Not at all: the page is kept in the history, off screen.
    Paused,
}

/// Something for a page to do, sent with [`PageHandle::send`] or
/// [`PageHandle::call`]. Each is answered with a [`Reply`].
#[derive(Debug)]
pub enum Request {
    /// Show the page this way: at this size, with or without its images.
    /// It is painted again, whether or not that changes anything.
    View(View),
    /// Run its timers differently.
    Timers(Timers),
    /// Click an element (see [`Page::click`]); answered with
    /// [`Reply::Clicked`].
    Click(NodeId),
    /// Set a text field's value, as if typed (see [`Page::set_value`]).
    SetValue(NodeId, String),
    /// Choose an option in a `<select>` (see [`Page::choose_option`]).
    ChooseOption {
        /// The `<select>`.
        select: NodeId,
        /// The `<option>`.
        option: NodeId,
    },
    /// Put a form back as the page had it (see [`Page::reset_form`]).
    ResetForm(NodeId),
    /// Work out the request a submit button sends (see [`Page::submit`]);
    /// answered with [`Reply::Submission`].
    Submit(NodeId),
    /// Work out what Enter in a text field sends, if anything (see
    /// [`Page::submit_from_field`]); answered with [`Reply::Submission`].
    SubmitFromField(NodeId),
    /// The answer to one of the page's scripts' requests (see
    /// [`Page::fetched`]).
    Fetched(u64, Result<Response, FetchError>),
    /// Images that have loaded, with their sizes in pixels, or failed to
    /// (`None`). See [`Page::image_loaded`] and [`Page::image_failed`].
    Images(Vec<(Url, Option<(u32, u32)>)>),
    /// The page moved to another place in its history (see
    /// [`Page::moved_within`]).
    MovedWithin(Url, Option<u64>),
    /// The tab's history now has `length` places, `index` of them before
    /// the one on screen (see [`Page::set_history`]).
    SetHistory {
        /// How many places.
        length: usize,
        /// How many before the one on screen.
        index: usize,
    },
    /// Say which images the page shows (see [`Page::image_sources`]);
    /// answered with [`Reply::ImageSources`].
    ImageSources,
    /// Say how long until a timer is due (see [`Page::next_timer`]);
    /// answered with [`Reply::NextTimer`]. For a page whose timers are
    /// run by hand (see [`Spawner::manual`]).
    NextTimer,
    /// Run the timers that are due (see [`Page::run_timers`]). For a page
    /// whose timers are run by hand.
    RunTimers,
    /// Nothing: answered once everything sent before it has been done.
    Sync,
}

/// The answer to a [`Request`].
#[derive(Debug)]
pub enum Reply {
    /// It is done.
    Done,
    /// Whether to go on to do what the click does (see
    /// [`crate::Clicked::go_on`]).
    Clicked(bool),
    /// The request a form sends, or why it can't be sent; `None` if the
    /// control doesn't send one.
    Submission(Option<Result<Submission, SubmitError>>),
    /// The images the page shows.
    ImageSources(Vec<Url>),
    /// How long until a timer is due, if one is waiting.
    NextTimer(Option<Duration>),
}

/// The page painted, and what a viewer needs to know about it to show it
/// and use it.
#[derive(Debug, Clone)]
pub struct Frame {
    /// What to draw, with the page's links and `#id` targets.
    pub display: DisplayList,
    /// The page's title (see [`Page::title`]).
    pub title: Option<String>,
    /// The form controls among the page's links, by element.
    pub controls: HashMap<NodeId, ControlInfo>,
}

impl Frame {
    /// `page` painted `columns` wide.
    fn of(page: &Page, columns: usize) -> Frame {
        let display = page.paint(columns);
        let controls = display
            .links
            .iter()
            .filter_map(|link| match link.target {
                paint::Target::Control(node) => {
                    Some((node, ControlInfo::of(&page.document, node)?))
                }
                paint::Target::Url { .. } => None,
            })
            .collect();
        Frame {
            display,
            title: page.title(),
            controls,
        }
    }
}

/// What a page tells its viewer: what changed since the last update, and
/// the answer to a request, if this is one.
#[derive(Debug, Default)]
pub struct Update {
    /// The page painted again, if it changed.
    pub frame: Option<Box<Frame>>,
    /// Where the page's scripts asked to go (see
    /// [`Page::take_navigation`]).
    pub navigation: Option<Navigation>,
    /// Places they added to the history, or changed (see
    /// [`Page::take_history_changes`]).
    pub history: Vec<HistoryChange>,
    /// Requests they made, for the viewer to send (see
    /// [`Page::take_fetches`]).
    pub fetches: Vec<FetchRequest>,
    /// The number of the request this answers, and its answer.
    pub reply: Option<(u64, Reply)>,
}

impl Update {
    /// What `page` has to tell since it was last asked, with `frame`, if
    /// it was painted again, and `reply`, if this answers a request.
    fn from(page: &mut Page, frame: Option<Frame>, reply: Option<(u64, Reply)>) -> Update {
        Update {
            frame: frame.map(Box::new),
            navigation: page.take_navigation(),
            history: page.take_history_changes(),
            fetches: page.take_fetches(),
            reply,
        }
    }

    /// Whether there is nothing in it.
    fn is_empty(&self) -> bool {
        self.frame.is_none()
            && self.navigation.is_none()
            && self.history.is_empty()
            && self.fetches.is_empty()
            && self.reply.is_none()
    }
}

/// The function a page's thread calls after it sends an update, to wake
/// the viewer to read it.
type Wake = dyn Fn() + Send + Sync;

/// Starts pages on threads of their own (see [`Spawner::spawn`]). Cheap to
/// clone.
#[derive(Clone)]
pub struct Spawner {
    wake: Arc<Wake>,
    /// Whether pages' timers run only when asked.
    manual: bool,
    /// Whether requests are held until [`PageHandle::release`].
    held: bool,
    /// How many pages it started are still running.
    running: Arc<AtomicUsize>,
}

impl Spawner {
    /// Starts pages that run their own timers, and call `wake` after each
    /// update they send, from their own threads.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Spawner {
        Spawner {
            wake: Arc::new(wake),
            manual: false,
            held: false,
            running: Arc::default(),
        }
    }

    /// Starts pages whose timers run only when asked
    /// ([`Request::RunTimers`]), and whose updates only answer requests,
    /// so that what they do can be followed step by step, as tests do.
    pub fn manual() -> Spawner {
        Spawner {
            wake: Arc::new(|| {}),
            manual: true,
            held: false,
            running: Arc::default(),
        }
    }

    /// Starts pages whose timers run only when asked, as
    /// [`Spawner::manual`] does, but whose handles hold on to the requests
    /// they are sent until [`PageHandle::release`] is called, so that
    /// tests can see what a viewer does before a page has answered.
    pub fn held() -> Spawner {
        Spawner {
            held: true,
            ..Spawner::manual()
        }
    }

    /// How many of the pages it started are still running on their
    /// threads: their handles not yet dropped, or their scripts not yet
    /// stopped.
    pub fn running(&self) -> usize {
        self.running.load(Ordering::Relaxed)
    }

    /// Moves `page` onto a thread of its own, shown as `view` on a screen
    /// with `screen`'s colours, running its timers as `timers` says. It
    /// is set up and painted here first, so its first [`Frame`] is ready
    /// at once.
    pub fn spawn(
        &self,
        mut page: Page,
        view: View,
        screen: layout::ScreenColors,
        timers: Timers,
    ) -> PageHandle {
        page.set_event_time_limit(EVENT_TIME_LIMIT);
        page.resize(view.viewport);
        page.set_images_shown(view.images_shown);
        page.set_screen_colors(screen);
        let frame = Frame::of(&page, view.columns);
        let first = Update::from(&mut page, Some(frame), None);
        let (requests, for_page) = mpsc::channel();
        let (for_viewer, updates) = mpsc::channel();
        let busy = Arc::new(AtomicU64::new(0));
        let started = Instant::now();
        let mut handle = PageHandle {
            id: page.id(),
            url: page.url.clone(),
            posted: page.posted,
            scripting: page.scripting(),
            session: page.session_storage().clone(),
            requests: Some(requests),
            updates,
            waiting: vec![first],
            next_request: 0,
            manual: self.manual,
            held: self.held.then(Vec::new),
            stopper: page.stopper(),
            busy: Arc::clone(&busy),
            started,
        };
        let thread = PageThread {
            page,
            view,
            timers: if self.manual { None } else { Some(timers) },
            timers_ran: Instant::now(),
            requests: for_page,
            updates: for_viewer,
            wake: Arc::clone(&self.wake),
            busy,
            started,
            _running: Running::count(&self.running),
        };
        let spawned = thread::Builder::new()
            .name("termantula-page".to_string())
            .stack_size(STACK_SIZE)
            .spawn(move || thread.run());
        // Without a thread the page can't do anything more: requests go
        // unanswered, and the viewer keeps showing its first frame.
        if spawned.is_err() {
            handle.requests = None;
        }
        handle
    }
}

/// The viewer's end of a page running on its own thread (see
/// [`Spawner::spawn`]).
pub struct PageHandle {
    id: u64,
    url: Url,
    posted: bool,
    scripting: bool,
    session: Storage,
    /// Where requests go, with their numbers; `None` if the page's thread
    /// couldn't be started.
    requests: Option<Sender<(u64, Request)>>,
    /// Where updates come from.
    updates: Receiver<Update>,
    /// Updates read but not yet taken (see [`PageHandle::updates`]).
    waiting: Vec<Update>,
    /// The number the next request gets.
    next_request: u64,
    manual: bool,
    /// The requests held until [`PageHandle::release`], if requests are
    /// held (see [`Spawner::held`]).
    held: Option<Vec<(u64, Request)>>,
    /// Stops the page's scripts when the handle is dropped.
    stopper: Option<script::Stopper>,
    /// When the page's thread started what it is doing now (see
    /// [`PageThread::busy`]).
    busy: Arc<AtomicU64>,
    /// When the page's thread was started: what `busy` counts from.
    started: Instant,
}

impl Drop for PageHandle {
    /// Stops the page's scripts, so that its thread, which ends once its
    /// handle is gone, doesn't run on for a long script first.
    fn drop(&mut self) {
        if let Some(stopper) = &self.stopper {
            stopper.stop();
        }
    }
}

impl std::fmt::Debug for PageHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PageHandle")
            .field("id", &self.id)
            .field("url", &self.url.as_str())
            .finish_non_exhaustive()
    }
}

impl PageHandle {
    /// The page's [`Page::id`].
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Where the page came from (see [`Page::url`]).
    pub fn url(&self) -> &Url {
        &self.url
    }

    /// Whether the page answered a form sent with POST (see
    /// [`Page::posted`]).
    pub fn posted(&self) -> bool {
        self.posted
    }

    /// Whether the page's scripts run (see [`Page::scripting`]).
    pub fn scripting(&self) -> bool {
        self.scripting
    }

    /// The page's `sessionStorage` (see [`Page::session_storage`]).
    pub fn session_storage(&self) -> &Storage {
        &self.session
    }

    /// Whether the page's timers run only when asked (see
    /// [`Spawner::manual`]).
    pub fn manual_timers(&self) -> bool {
        self.manual
    }

    /// How long the page has been busy for, if it is: running a script,
    /// or being laid out, since it last answered.
    pub fn busy_for(&self) -> Option<Duration> {
        let since = self.busy.load(Ordering::Relaxed).checked_sub(1)?;
        let since = self.started + Duration::from_millis(since);
        Some(Instant::now().saturating_duration_since(since))
    }

    /// Whether the page can still answer: false if its thread couldn't be
    /// started, or has ended.
    pub fn alive(&self) -> bool {
        self.requests.is_some()
    }

    /// Sends `request` and returns at once, with the number its answer
    /// will come back with, in an [`Update`]'s `reply`. (If the page's
    /// timers run only when asked, it waits for the answer instead, so
    /// that it is among the [`PageHandle::updates`] at once.)
    pub fn send(&mut self, request: Request) -> u64 {
        let number = self.next_request;
        self.next_request += 1;
        match &mut self.held {
            Some(held) => held.push((number, request)),
            None => self.send_now(number, request),
        }
        number
    }

    /// Sends request `number` to the page's thread.
    fn send_now(&mut self, number: u64, request: Request) {
        if let Some(requests) = &self.requests
            && requests.send((number, request)).is_err()
        {
            // The thread has ended (its page panicked): nothing more will
            // be answered.
            self.requests = None;
        }
        if self.manual {
            self.wait_for(number);
        }
    }

    /// Sends the requests held so far (see [`Spawner::held`]) and waits
    /// for their answers. Returns whether there were any.
    pub fn release(&mut self) -> bool {
        let held = self.held.as_mut().map(std::mem::take).unwrap_or_default();
        let any = !held.is_empty();
        for (number, request) in held {
            self.send_now(number, request);
        }
        any
    }

    /// Sends `request` and waits for its answer. The updates that came
    /// with it, and before it, are kept for [`PageHandle::updates`].
    /// `None` if the page can't answer, because its thread has ended.
    /// Requests held until now are sent first.
    pub fn call(&mut self, request: Request) -> Option<Reply> {
        self.release();
        let number = self.next_request;
        self.next_request += 1;
        self.send_now(number, request);
        if !self.manual {
            self.wait_for(number);
        }
        self.waiting
            .iter_mut()
            .find_map(|update| match update.reply.take() {
                Some((answered, reply)) if answered == number => Some(reply),
                other => {
                    update.reply = other;
                    None
                }
            })
    }

    /// Waits until the answer to request `number` has come, keeping it
    /// and the updates before it for [`PageHandle::updates`], or until
    /// the page's thread ends.
    fn wait_for(&mut self, number: u64) {
        while self.requests.is_some() {
            let Ok(update) = self.updates.recv() else {
                self.requests = None;
                return;
            };
            let answered = update.reply.as_ref().map(|(answered, _)| *answered);
            self.waiting.push(update);
            if answered == Some(number) {
                return;
            }
        }
    }

    /// The updates that have come since the last time, oldest first,
    /// without waiting for more.
    pub fn updates(&mut self) -> Vec<Update> {
        while let Ok(update) = self.updates.try_recv() {
            self.waiting.push(update);
        }
        std::mem::take(&mut self.waiting)
    }

    /// Runs the page's timers as `timers` says, unless they run only when
    /// asked.
    pub fn set_timers(&mut self, timers: Timers) {
        if !self.manual {
            self.send(Request::Timers(timers));
        }
    }
}

/// A page on its own thread, and what it needs to talk to its viewer.
struct PageThread {
    page: Page,
    view: View,
    /// When its timers run; `None` if only when asked.
    timers: Option<Timers>,
    /// When they last ran, for [`Timers::Throttled`].
    timers_ran: Instant,
    requests: Receiver<(u64, Request)>,
    updates: Sender<Update>,
    wake: Arc<Wake>,
    /// When it started what it is doing now, in milliseconds after
    /// `started`, plus one; 0 when it is waiting.
    busy: Arc<AtomicU64>,
    /// When the thread was started.
    started: Instant,
    /// Counts the page as running for as long as the thread has it.
    _running: Running,
}

/// Counts a page as running (see [`Spawner::running`]) until it is
/// dropped.
struct Running(Arc<AtomicUsize>);

impl Running {
    /// Counts one more page in `count`.
    fn count(count: &Arc<AtomicUsize>) -> Running {
        count.fetch_add(1, Ordering::Relaxed);
        Running(Arc::clone(count))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl PageThread {
    /// Notes that the page is busy from now on (`true`), or waiting.
    fn set_busy(&self, busy: bool) {
        let value = if busy {
            // Milliseconds since the thread started fit in a u64 for
            // half a billion years.
            u64::try_from(self.started.elapsed().as_millis()).map_or(u64::MAX, |ms| ms + 1)
        } else {
            0
        };
        self.busy.store(value, Ordering::Relaxed);
    }

    /// Answers requests and runs timers until the viewer drops its handle.
    fn run(mut self) {
        loop {
            let next = match self.next_timer() {
                Some(wait) => self.requests.recv_timeout(wait),
                None => self
                    .requests
                    .recv()
                    .map_err(|_| RecvTimeoutError::Disconnected),
            };
            self.set_busy(true);
            let (changed, reply) = match next {
                Ok((number, request)) => {
                    let (changed, reply) = self.handle(request);
                    (changed, Some((number, reply)))
                }
                Err(RecvTimeoutError::Timeout) => {
                    self.timers_ran = Instant::now();
                    (self.page.run_timers(), None)
                }
                Err(RecvTimeoutError::Disconnected) => return,
            };
            let frame = changed.then(|| Frame::of(&self.page, self.view.columns));
            let update = Update::from(&mut self.page, frame, reply);
            self.set_busy(false);
            if update.is_empty() {
                continue;
            }
            if self.updates.send(update).is_err() {
                return;
            }
            (self.wake)();
        }
    }

    /// How long until timers are to run, if they are.
    fn next_timer(&mut self) -> Option<Duration> {
        let timers = self.timers?;
        let wait = self.page.next_timer()?;
        match timers {
            Timers::Running => Some(wait),
            Timers::Paused => None,
            Timers::Throttled => {
                let allowed =
                    (self.timers_ran + THROTTLED_TIMERS).saturating_duration_since(Instant::now());
                Some(wait.max(allowed))
            }
        }
    }

    /// Does what `request` asks. Returns whether the page must be painted
    /// again, and the answer.
    fn handle(&mut self, request: Request) -> (bool, Reply) {
        let page = &mut self.page;
        match request {
            Request::View(view) => {
                let old = std::mem::replace(&mut self.view, view);
                if view.viewport != old.viewport {
                    page.resize(view.viewport);
                }
                if view.images_shown != old.images_shown {
                    page.set_images_shown(view.images_shown);
                }
                // Painted again even if nothing changed: a page coming back
                // from the history needs a frame.
                (true, Reply::Done)
            }
            Request::Timers(timers) => {
                if self.timers.is_some() {
                    self.timers = Some(timers);
                }
                (false, Reply::Done)
            }
            Request::Click(node) => {
                let clicked = page.click(node);
                (clicked.changed, Reply::Clicked(clicked.go_on))
            }
            Request::SetValue(node, value) => {
                page.set_value(node, &value);
                (true, Reply::Done)
            }
            Request::ChooseOption { select, option } => {
                page.choose_option(select, option);
                (true, Reply::Done)
            }
            Request::ResetForm(form) => {
                page.reset_form(form);
                (true, Reply::Done)
            }
            Request::Submit(node) => (false, Reply::Submission(page.submit(node))),
            Request::SubmitFromField(node) => {
                let submission = page.submit_from_field(node);
                // Its listeners may have changed the page.
                (page.scripting(), Reply::Submission(submission))
            }
            Request::Fetched(id, answer) => (page.fetched(id, answer), Reply::Done),
            Request::Images(images) => {
                let mut changed = false;
                for (url, size) in images {
                    changed |= match size {
                        Some((width, height)) => page.image_loaded(&url, width, height),
                        None => page.image_failed(&url),
                    };
                }
                (changed, Reply::Done)
            }
            Request::MovedWithin(url, state) => (page.moved_within(&url, state), Reply::Done),
            Request::SetHistory { length, index } => {
                page.set_history(length, index);
                (false, Reply::Done)
            }
            Request::ImageSources => (false, Reply::ImageSources(page.image_sources())),
            Request::NextTimer => (false, Reply::NextTimer(page.next_timer())),
            Request::RunTimers => {
                self.timers_ran = Instant::now();
                (page.run_timers(), Reply::Done)
            }
            Request::Sync => (false, Reply::Done),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scripted(html: &str) -> Page {
        let viewport = Viewport {
            scripting: true,
            ..Viewport::default()
        };
        let url = Url::parse("https://example.com/").expect("valid URL");
        Page::from_html(html, url, viewport)
    }

    fn view() -> View {
        View {
            viewport: Viewport::default(),
            columns: 40,
            images_shown: false,
        }
    }

    /// A screen that shows the page's colours as they are.
    fn screen() -> layout::ScreenColors {
        layout::ScreenColors {
            text: layout::Rgba {
                red: 255,
                green: 255,
                blue: 255,
                alpha: 255,
            },
            readable: Arc::new(|color, _, _| color),
        }
    }

    /// The first line of the latest frame among `updates`.
    fn first_line(updates: &[Update]) -> Option<String> {
        let frame = updates
            .iter()
            .rev()
            .find_map(|update| update.frame.as_ref())?;
        paint::Grid::new(&frame.display).lines().into_iter().next()
    }

    #[test]
    fn the_first_frame_is_ready_at_once() {
        let mut handle =
            Spawner::manual().spawn(scripted("<p>Hello</p>"), view(), screen(), Timers::Running);
        assert_eq!(first_line(&handle.updates()).as_deref(), Some("Hello"));
        // Nothing more until it is asked.
        assert!(handle.updates().is_empty());
    }

    #[test]
    fn clicks_are_answered_with_what_they_changed() {
        let page = scripted(
            "<p id=out>Before</p><a href=/x id=link>x</a>\
             <script>document.getElementById('link').onclick = (e) => {\
               e.preventDefault(); document.getElementById('out').textContent = 'After';\
             }</script>",
        );
        let mut handle = Spawner::manual().spawn(page, view(), screen(), Timers::Running);
        let link = match handle.updates()[0]
            .frame
            .as_ref()
            .map(|f| &f.display.links[0].target)
        {
            Some(paint::Target::Url { node, .. }) => *node,
            other => panic!("expected a link, got {other:?}"),
        };
        assert!(matches!(
            handle.call(Request::Click(link)),
            Some(Reply::Clicked(false))
        ));
        assert_eq!(first_line(&handle.updates()).as_deref(), Some("After"));
    }

    #[test]
    fn pages_run_their_own_timers() {
        let page = scripted(
            "<p id=out>Waiting</p>\
             <script>setTimeout(() => document.getElementById('out').textContent = 'Done', 10)</script>",
        );
        let (woken, wakes) = mpsc::channel();
        let spawner = Spawner::new(move || {
            let _ = woken.send(());
        });
        let mut handle = spawner.spawn(page, view(), screen(), Timers::Running);
        assert_eq!(first_line(&handle.updates()).as_deref(), Some("Waiting"));
        wakes
            .recv_timeout(Duration::from_secs(10))
            .expect("the page wakes the viewer");
        assert_eq!(first_line(&handle.updates()).as_deref(), Some("Done"));
    }

    #[test]
    fn paused_pages_run_no_timers() {
        let page = scripted(
            "<p id=out>Waiting</p>\
             <script>setTimeout(() => document.getElementById('out').textContent = 'Done', 0)</script>",
        );
        let spawner = Spawner::new(|| {});
        let mut handle = spawner.spawn(page, view(), screen(), Timers::Paused);
        handle.updates();
        std::thread::sleep(Duration::from_millis(200));
        assert!(handle.updates().is_empty());
        // Until they are allowed to.
        handle.set_timers(Timers::Running);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if first_line(&handle.updates()).as_deref() == Some("Done") {
                break;
            }
            assert!(Instant::now() < deadline, "the timer never ran");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// A page whose timers keep it busy for most of the time.
    const BUSY: &str = "<script>setInterval(() => {\
        const end = Date.now() + 80; while (Date.now() < end) {}\
    }, 0)</script>";

    /// Waits up to ten seconds for `done`.
    fn wait_until(mut done: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            if Instant::now() > deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        true
    }

    #[test]
    fn busy_pages_say_so() {
        let spawner = Spawner::new(|| {});
        let handle = spawner.spawn(scripted(BUSY), view(), screen(), Timers::Running);
        assert!(wait_until(|| handle.busy_for().is_some()));
        let idle = spawner.spawn(scripted("<p>Idle</p>"), view(), screen(), Timers::Running);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(idle.busy_for(), None);
    }

    #[test]
    fn dropping_a_page_stops_its_scripts_and_its_thread() {
        let spawner = Spawner::new(|| {});
        let handle = spawner.spawn(scripted(BUSY), view(), screen(), Timers::Running);
        assert_eq!(spawner.running(), 1);
        assert!(wait_until(|| handle.busy_for().is_some()));
        drop(handle);
        assert!(wait_until(|| spawner.running() == 0));
    }

    #[test]
    fn timers_may_run_for_longer_than_a_dump_allows() {
        let page = scripted(
            "<p id=out>Waiting</p>\
             <script>setTimeout(() => {\
               const end = Date.now() + 300; while (Date.now() < end) {}\
               document.getElementById('out').textContent = 'Done';\
             }, 0)</script>",
        );
        let mut handle = Spawner::manual().spawn(page, view(), screen(), Timers::Running);
        handle.call(Request::RunTimers);
        assert_eq!(first_line(&handle.updates()).as_deref(), Some("Done"));
    }
}
