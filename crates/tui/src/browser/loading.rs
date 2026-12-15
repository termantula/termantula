//! Loading pages: starting loads in a tab, cancelling them, and showing
//! what arrives.

use super::*;

impl Browser {
    /// Shows a page loaded for the [`Command::Load`] with `ticket`, or
    /// `error` if it failed. A load that is no longer wanted (cancelled, or
    /// for a tab since closed) is ignored.
    pub(crate) fn finished(&mut self, ticket: engine::Ticket, result: Result<Page, String>) {
        let Some(index) = self.pending.iter().position(|load| load.ticket == ticket) else {
            return;
        };
        let load = self.pending.remove(index);
        let Some(tab) = self.tabs.iter().position(|tab| tab.id == load.tab) else {
            return;
        };
        match result {
            Ok(content) => self.show_loaded(tab, load.kind, content),
            // Said even if the tab isn't on screen, so it isn't missed.
            Err(error) => self.message = Some(error),
        }
    }

    /// Shows a loaded page in the tab at `index` in `tabs`, or, for
    /// [`LoadKind::NewTab`], in a new tab after it.
    pub(super) fn show_loaded(&mut self, index: usize, kind: LoadKind, content: Page) {
        let on_screen = index == self.active;
        let outcome = if kind == LoadKind::NewTab {
            let tab_count = self.tabs.len() + 1;
            let (tab, outcome) = Tab::new(
                self.next_tab_id,
                content,
                self.width,
                page_height(self.height, tab_count),
                viewport(self.width, self.height),
                self.images.shown(),
                self.background.screen_colors(),
                self.spawner.clone(),
            );
            self.next_tab_id += 1;
            self.tabs.insert(index + 1, tab);
            // The new tab comes on screen if it was opened from the tab on
            // screen. Otherwise the tab on screen stays, though its place in
            // `tabs` moves along if the new tab went before it.
            if index <= self.active {
                self.active += 1;
            }
            outcome
        } else {
            self.tabs[index].loaded(kind, content)
        };
        // The tab bar may have just come, taking a row from the page.
        self.fit_active_tab();
        if on_screen {
            self.message = None;
            self.apply(outcome);
        }
        // Its scripts may have sent a form as it loaded, as pages that
        // pass you on to another site do.
        let shown = if kind == LoadKind::NewTab {
            index + 1
        } else {
            index
        };
        if let Some(outcome) = self.tabs[shown].take_navigation() {
            self.navigate(shown, outcome);
        }
    }

    /// Acts on what the page in the tab at `index` asked for by itself: a
    /// page to load (into that tab), or a message, which is shown if the
    /// tab is on screen.
    pub(super) fn navigate(&mut self, index: usize, outcome: Outcome) {
        match outcome {
            Outcome::Load(request) => {
                let ticket = self.start_load_in(self.tabs[index].id, &request);
                self.started.push((ticket, request));
            }
            Outcome::Message(message) if index == self.active => self.message = Some(message),
            _ => {}
        }
    }

    /// The requests the pages' scripts have made since the last time, in
    /// every tab, each with a ticket, for the event loop to send. Their
    /// answers go to [`Browser::fetched`].
    pub(crate) fn take_fetches(&mut self) -> Vec<(engine::Ticket, engine::FetchRequest)> {
        let mut fetches = Vec::new();
        for tab in &mut self.tabs {
            let page = tab.page_id();
            for fetch in tab.take_fetches() {
                let ticket = engine::Ticket(self.next_ticket);
                self.next_ticket += 1;
                self.fetches.insert(ticket, (page, fetch.id));
                fetches.push((ticket, fetch));
            }
        }
        fetches
    }

    /// Hands the answer to the request with `ticket` (see
    /// [`Browser::take_fetches`]) to the page that made it, if it is still
    /// on screen in its tab. (Pages in a tab's history are paused.)
    pub(crate) fn fetched(
        &mut self,
        ticket: engine::Ticket,
        answer: Result<engine::Response, engine::FetchError>,
    ) {
        let Some((page, id)) = self.fetches.remove(&ticket) else {
            return;
        };
        let Some(index) = self.tabs.iter().position(|tab| tab.page_id() == page) else {
            return;
        };
        if let Some(outcome) = self.tabs[index].fetched(id, answer) {
            self.navigate(index, outcome);
        }
    }

    /// The `sessionStorage` store for the load with `ticket`: that of the
    /// page on screen in its tab, or a new one for a new tab, as in
    /// browsers, where a tab opened from another starts with its own.
    pub(crate) fn session_for(&self, ticket: engine::Ticket) -> engine::Storage {
        let Some(load) = self.pending.iter().find(|load| load.ticket == ticket) else {
            return engine::Storage::in_memory();
        };
        if load.kind == LoadKind::NewTab {
            return engine::Storage::in_memory();
        }
        self.tabs
            .iter()
            .find(|tab| tab.id == load.tab)
            .map_or_else(engine::Storage::in_memory, |tab| {
                tab.session_storage().clone()
            })
    }

    /// The loads pages have asked for since the last time, each with its
    /// ticket, for the event loop to start.
    pub(crate) fn take_started(&mut self) -> Vec<(engine::Ticket, Request)> {
        std::mem::take(&mut self.started)
    }

    /// Shows a page loaded for a [`Request`] of the given kind, for the tab
    /// on screen, as if it had been loaded in the background.
    #[cfg(test)]
    pub(crate) fn loaded(&mut self, kind: LoadKind, content: Page) {
        self.show_loaded(self.active, kind, content);
    }

    /// Records a load for the tab on screen and gives it a ticket. A load
    /// into the tab replaces any it was already waiting for; a load into a
    /// new tab doesn't, nor is it replaced.
    pub(super) fn start_load(&mut self, request: &Request) -> engine::Ticket {
        self.start_load_in(self.tabs[self.active].id, request)
    }

    /// Records a load for the tab with [`Tab::id`] `tab`, as
    /// [`Browser::start_load`] does for the tab on screen.
    pub(super) fn start_load_in(&mut self, tab: u64, request: &Request) -> engine::Ticket {
        if request.kind != LoadKind::NewTab {
            self.cancel_loads(|load| load.tab == tab && load.kind != LoadKind::NewTab);
        }
        let ticket = engine::Ticket(self.next_ticket);
        self.next_ticket += 1;
        self.pending.push(Pending {
            ticket,
            tab,
            kind: request.kind,
            address: request.address.clone(),
            post: request.post.is_some(),
        });
        ticket
    }

    /// Forgets the pending loads `which` picks, and hands them to the event
    /// loop to cancel. Says whether there were any.
    pub(super) fn cancel_loads(&mut self, which: impl Fn(&Pending) -> bool) -> bool {
        let before = self.cancelled.len();
        let cancelled = &mut self.cancelled;
        self.pending.retain(|load| {
            if which(load) {
                cancelled.push(load.ticket);
                false
            } else {
                true
            }
        });
        self.cancelled.len() > before
    }

    /// The loads that are no longer wanted, for the event loop to cancel.
    pub(crate) fn take_cancelled(&mut self) -> Vec<engine::Ticket> {
        std::mem::take(&mut self.cancelled)
    }

    /// The newest load the tab on screen is waiting for, if any.
    pub(super) fn active_load(&self) -> Option<&Pending> {
        let tab = self.tabs[self.active].id;
        self.pending.iter().rev().find(|load| load.tab == tab)
    }
}
