//! Work the page's scripts ask for after loading: timers, settling a dump,
//! answering their fetches, and their navigation and history requests.

use std::time::Instant;

use super::*;

/// How long one of a dump's tasks (a timer, or the callbacks for a fetch)
/// may run before it is stopped: as long as a script in the page.
const DUMP_TASK_TIME_LIMIT: Duration = Duration::from_secs(2);

/// How long all the work a dump waits for may take together (see
/// [`Page::settle`]): past this, it shows the page as it is.
const DUMP_WORK_TIME_LIMIT: Duration = Duration::from_secs(10);

impl Page {
    /// How long until the page's next timer (`setTimeout`...) or animation
    /// frame is due: zero if one is due now, `None` if none is waiting or
    /// its scripts don't run. Then call [`Page::run_timers`].
    pub fn next_timer(&mut self) -> Option<Duration> {
        self.scripts.as_mut()?.next_timer()
    }

    /// Runs the page's timers and animation frame callbacks that are due,
    /// and restyles the page if they changed it. Returns whether they did.
    pub fn run_timers(&mut self) -> bool {
        let Some(engine) = &mut self.scripts else {
            return false;
        };
        engine.run_timers(&mut self.document);
        self.after_scripts()
    }

    /// Runs what the page's timers would do in the next `time`, without
    /// waiting for it: the page's clock is moved on to each timer as it
    /// comes due. For a dump, which shows the page once, as it is after
    /// its timers have shown what they are going to. The requests its
    /// scripts make (see [`Page::take_fetches`]) are sent with `client`
    /// as they come, and answered before the clock moves on. Each task may
    /// run for 2 seconds, and all of them for 10 together, not counting
    /// the time the requests take.
    pub fn settle(&mut self, time: Duration, client: &Client) {
        self.settle_within(time, client, DUMP_WORK_TIME_LIMIT);
    }

    /// [`Page::settle`], with the work it waits for taking at most
    /// `budget`.
    pub(super) fn settle_within(&mut self, time: Duration, client: &Client, budget: Duration) {
        let mut skipped = Duration::ZERO;
        let mut sent = 0;
        // The time the page's work has taken so far.
        let mut spent = Duration::ZERO;
        // An interval every 4 ms for a second is 250 runs; more than this
        // is a page that never settles.
        for _ in 0..1000 {
            let left = budget.saturating_sub(spent);
            if left.is_zero() {
                break;
            }
            // The last task may only have what is left.
            self.set_event_time_limit(left.min(DUMP_TASK_TIME_LIMIT));
            // Requests are answered first, without moving the clock on,
            // as if the network were very fast.
            let fetches = self.take_fetches();
            if !fetches.is_empty() {
                for FetchRequest { id, request } in fetches {
                    sent += 1;
                    let answer = if sent > MAX_DUMP_FETCHES {
                        Err("too many requests for a dump".to_string())
                    } else {
                        client.send(&request).map_err(|error| describe(&error))
                    };
                    let started = Instant::now();
                    self.answer(id, answer);
                    spent += started.elapsed();
                }
                continue;
            }
            let Some(engine) = &mut self.scripts else {
                return;
            };
            let Some(wait) = engine.next_timer() else {
                break;
            };
            skipped += wait;
            if skipped > time {
                break;
            }
            engine.skip(wait);
            let started = Instant::now();
            engine.run_timers(&mut self.document);
            self.after_scripts();
            spent += started.elapsed();
        }
        self.after_scripts();
    }

    /// Lets the page's listeners for an event, and its timers due at
    /// once, run for `limit` before they are stopped, rather than 100 ms
    /// (see [`script::Scripts::set_event_time_limit`]).
    pub(super) fn set_event_time_limit(&mut self, limit: Duration) {
        if let Some(engine) = &mut self.scripts {
            engine.set_event_time_limit(limit);
        }
    }

    /// Something another thread can stop the page's scripts with, for
    /// good (see [`script::Scripts::stopper`]); `None` if they don't run.
    pub(super) fn stopper(&self) -> Option<script::Stopper> {
        self.scripts.as_ref().map(script::Scripts::stopper)
    }

    /// The requests the page's scripts have made (`fetch`,
    /// `XMLHttpRequest`) since the last time, for the viewer to send, in
    /// the background, with [`Client::send`]. Hand each answer back with
    /// [`Page::fetched`].
    pub fn take_fetches(&mut self) -> Vec<FetchRequest> {
        std::mem::take(&mut self.fetches)
    }

    /// Hands the page's scripts the answer to their request `id` (see
    /// [`Page::take_fetches`]), or the error that stopped it, and restyles
    /// the page if they changed it. Returns whether they did. Then they
    /// may have made more requests, or sent a form
    /// ([`Page::take_navigation`]).
    pub fn fetched(&mut self, id: u64, answer: Result<net::Response, FetchError>) -> bool {
        self.answer(id, answer.map_err(|error| describe(&error)))
    }

    /// [`Page::fetched`], with the error already described.
    pub(super) fn answer(&mut self, id: u64, answer: Result<net::Response, String>) -> bool {
        let Some(engine) = &mut self.scripts else {
            return false;
        };
        engine.fetched(id, &answer, &mut self.document);
        self.after_scripts()
    }

    /// Keeps what scripts wrote to the console, and restyles the page if
    /// they changed it. Returns whether they did.
    pub(super) fn after_scripts(&mut self) -> bool {
        let Some(engine) = &mut self.scripts else {
            return false;
        };
        self.console.extend(engine.take_messages());
        // Keep the console from growing without end on a busy page.
        let excess = self.console.len().saturating_sub(MAX_CONSOLE);
        self.console.drain(..excess);
        let requests = engine.take_page_requests();
        self.fetches.extend(engine.take_fetches());
        let changed = engine.take_changed();
        // A later request replaces an earlier one, as a page can only go
        // to one place.
        for request in requests {
            self.navigation = Some(match request {
                script::PageRequest::Submit { form, submitter } => {
                    Navigation::Form(self.submission(form, submitter, false))
                }
                script::PageRequest::Invalid(control) => {
                    Navigation::Form(Err(SubmitError::Required(control)))
                }
                script::PageRequest::Go { url, replace } => Navigation::Go { url, replace },
                script::PageRequest::Reload => Navigation::Reload,
                script::PageRequest::Traverse(steps) => Navigation::Traverse(steps),
                // Not a navigation: the page stays, and every one is kept.
                script::PageRequest::History {
                    url,
                    state,
                    replace,
                } => {
                    self.address = url.clone();
                    self.history.push(HistoryChange {
                        url,
                        state,
                        replace,
                    });
                    continue;
                }
            });
        }
        if changed {
            self.restyle();
        }
        changed
    }

    /// Takes where the page's scripts last asked to go, if they asked: a
    /// form to send (`form.submit()`, or a click on a submit button they
    /// heard), or an address (`location.href = ...`). The viewer should go
    /// there, or say why it can't. (Pages without scripts are sent with
    /// [`Page::submit`].)
    pub fn take_navigation(&mut self) -> Option<Navigation> {
        self.navigation.take()
    }

    /// Moves the page to another place in its history, at `url`: one a
    /// `#fragment` link made (going there, or Back or Forward to it), or
    /// one its scripts made with `pushState`, whose state is numbered
    /// `state` (see [`HistoryChange`]). Its address becomes `url`, and its
    /// scripts hear `popstate`, then `hashchange` if the `#fragment`
    /// changed. Restyles the page if they changed it, and returns whether
    /// they did.
    pub fn moved_within(&mut self, url: &Url, state: Option<u64>) -> bool {
        self.address = url.clone();
        let Some(engine) = &mut self.scripts else {
            return false;
        };
        engine.moved_within(url, state, &mut self.document);
        self.after_scripts()
    }

    /// The places the page's scripts have added to the history, or
    /// changed, since the last time, oldest first.
    pub fn take_history_changes(&mut self) -> Vec<HistoryChange> {
        std::mem::take(&mut self.history)
    }

    /// Tells the page's scripts how many places the tab's history has,
    /// for `history.length`, and how many come before the one on screen.
    pub fn set_history(&mut self, length: usize, index: usize) {
        if let Some(engine) = &mut self.scripts {
            engine.set_history(length, index);
        }
    }
}
