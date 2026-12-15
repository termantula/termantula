//! What each key does: scrolling, links and hints, the URL bar and prompts,
//! tabs, and turning scripts on and off.

use super::*;

impl Browser {
    /// Handles one key press.
    pub(crate) fn handle_key(&mut self, key: KeyEvent) -> Command {
        match self.key(key) {
            Action::Continue => Command::Continue,
            Action::Quit => Command::Quit,
            Action::Load(request) => {
                let ticket = self.start_load(&request);
                Command::Load(ticket, request)
            }
        }
    }

    /// Works out what a key press asks for.
    pub(super) fn key(&mut self, key: KeyEvent) -> Action {
        self.message = None;
        if self.prompt.is_some() {
            return self.prompt_key(key);
        }
        if self.hints.is_some() {
            return self.hint_key(key);
        }
        if let Some(menu) = &mut self.menu {
            match menu.handle_key(key) {
                MenuResult::Open => {}
                MenuResult::Cancelled => self.menu = None,
                MenuResult::Chosen { select, option } => {
                    self.menu = None;
                    let outcome = self.tab().choose_option(select, option);
                    return self.apply(outcome);
                }
            }
            return Action::Continue;
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);

        // The second key of `gg`, `gt` or `gT`. Any other key just cancels
        // the `g`.
        if std::mem::take(&mut self.pending_g) {
            match key.code {
                KeyCode::Char('g') => self.tab().scroll_to_top(),
                KeyCode::Char('t') => self.switch_tab(1),
                KeyCode::Char('T') => self.switch_tab(self.tabs.len() - 1),
                _ => {}
            }
            return Action::Continue;
        }

        // Esc stops the tab on screen loading, if it is; otherwise it quits.
        if key.code == KeyCode::Esc {
            let tab = self.tabs[self.active].id;
            if self.cancel_loads(|load| load.tab == tab) {
                self.message = Some("Stopped loading".to_string());
                return Action::Continue;
            }
        }

        let tab = &mut self.tabs[self.active];
        let outcome = match key.code {
            // Raw mode turns off the usual Ctrl-C, so handle it ourselves.
            KeyCode::Char('c') if control => return Action::Quit,
            KeyCode::Char('q') | KeyCode::Esc => return Action::Quit,

            KeyCode::Char('j') | KeyCode::Down => {
                tab.scroll_down(1);
                Outcome::Done
            }
            KeyCode::Char('k') | KeyCode::Up => {
                tab.scroll_up(1);
                Outcome::Done
            }
            KeyCode::Char(' ') | KeyCode::PageDown => {
                tab.scroll_down(tab.page_step());
                Outcome::Done
            }
            KeyCode::Char('b') | KeyCode::PageUp => {
                tab.scroll_up(tab.page_step());
                Outcome::Done
            }
            KeyCode::Home => {
                tab.scroll_to_top();
                Outcome::Done
            }
            KeyCode::Char('G') | KeyCode::End => {
                tab.scroll_to_bottom();
                Outcome::Done
            }
            KeyCode::Char('g') => {
                self.pending_g = true;
                Outcome::Done
            }

            KeyCode::Tab => tab.select_next(),
            KeyCode::BackTab => tab.select_previous(),
            // Most terminals send Shift-Enter as plain Enter, so `T` does the
            // same.
            KeyCode::Enter if shift => self.open_link_in_new_tab(),
            KeyCode::Char('T') => self.open_link_in_new_tab(),
            KeyCode::Enter => tab.follow_selected(),
            KeyCode::Char('H') | KeyCode::Backspace => tab.go(Direction::Back),
            KeyCode::Char('L') => tab.go(Direction::Forward),

            // The URL bar: empty, or holding this page's address to edit.
            KeyCode::Char('o') => self.open_url_bar(String::new(), false),
            KeyCode::Char('O') => {
                let address = tab.url.to_string();
                self.open_url_bar(address, false)
            }
            KeyCode::Char('t') => self.open_url_bar(String::new(), true),
            KeyCode::Char('x') => self.close_tab(),
            KeyCode::Char('/') => {
                self.prompt = Some(BottomPrompt {
                    prompt: Prompt::new(SEARCH_LABEL, String::new()),
                    purpose: Purpose::Search,
                });
                Outcome::Done
            }
            KeyCode::Char('n') => tab.next_match(true),
            KeyCode::Char('N') => tab.next_match(false),
            KeyCode::Char('f') => self.show_hints(false),
            KeyCode::Char('F') => self.show_hints(true),
            KeyCode::Char('r') => tab.reload(),
            KeyCode::Char('J') => return self.toggle_js(),
            _ => Outcome::Done,
        };
        self.apply(outcome)
    }

    /// Turns the scripts of the site on screen on or off, remembering the
    /// choice, and loads the page again to show the difference.
    pub(super) fn toggle_js(&mut self) -> Action {
        let tab = &mut self.tabs[self.active];
        let url = tab.url.clone();
        let run = !tab.scripting();
        let outcome = tab.reload();
        self.js.set(&url, run);
        let site = match url.host_str() {
            Some(host) => host.to_string(),
            None => "local files".to_string(),
        };
        let mut message = format!("JavaScript {} for {site}", if run { "on" } else { "off" });
        if let Err(error) = self.js.save() {
            message.push_str(&format!(" (not saved for next time: {error})"));
        }
        // A page that can't be loaded again says why instead.
        let action = self.apply(outcome);
        if self.message.is_none() {
            self.message = Some(message);
        }
        action
    }

    /// Handles a key while the URL bar or search prompt is open.
    pub(super) fn prompt_key(&mut self, key: KeyEvent) -> Action {
        let Some(bar) = &mut self.prompt else {
            return Action::Continue;
        };
        match bar.prompt.handle_key(key) {
            PromptResult::Editing => Action::Continue,
            PromptResult::Cancelled => {
                self.prompt = None;
                Action::Continue
            }
            PromptResult::Submitted(text) => {
                let purpose = bar.purpose;
                self.prompt = None;
                match purpose {
                    Purpose::Edit { node } => {
                        let outcome = self.tab().set_value(node, &text);
                        self.apply(outcome)
                    }
                    Purpose::Open { .. } if text.trim().is_empty() => Action::Continue,
                    Purpose::Open { new_tab } => Action::Load(Request {
                        address: engine::address_from_input(&text, &self.search_url),
                        post: None,
                        initiator: engine::Initiator::User,
                        kind: if new_tab {
                            LoadKind::NewTab
                        } else {
                            LoadKind::New
                        },
                    }),
                    Purpose::Search => {
                        // An empty search repeats the last one, as in vim.
                        let query = match self.tab().last_search() {
                            Some(last) if text.is_empty() => last.to_string(),
                            _ => text,
                        };
                        if query.is_empty() {
                            return Action::Continue;
                        }
                        let outcome = self.tab().search(&query);
                        self.apply(outcome)
                    }
                }
            }
        }
    }

    /// `f` or `F`: labels the links on screen, to follow one (in a new tab
    /// for `F`) by typing its label.
    pub(super) fn show_hints(&mut self, new_tab: bool) -> Outcome {
        let links = self.tab().visible_links();
        if links.is_empty() {
            return Outcome::Message("No links on screen".to_string());
        }
        self.hints = Some(Hints::new(links, new_tab));
        Outcome::Done
    }

    /// Handles a key while link hints are on screen.
    pub(super) fn hint_key(&mut self, key: KeyEvent) -> Action {
        let Some(hints) = &mut self.hints else {
            return Action::Continue;
        };
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => self.hints = None,
            KeyCode::Char('c') if control => self.hints = None,
            KeyCode::Backspace => hints.backspace(),
            KeyCode::Char(letter) if !control => {
                if let Typed::Link(link) = hints.type_letter(letter) {
                    let new_tab = hints.new_tab;
                    self.hints = None;
                    // Select the link and follow it as Enter would, so that
                    // coming back selects it again.
                    self.tab().select_link(link);
                    let outcome = if new_tab {
                        self.open_link_in_new_tab()
                    } else {
                        self.tab().follow_selected()
                    };
                    return self.apply(outcome);
                }
            }
            _ => {}
        }
        Action::Continue
    }

    /// Opens the URL bar holding `text`, to load what is typed in this tab
    /// or a new one.
    pub(super) fn open_url_bar(&mut self, text: String, new_tab: bool) -> Outcome {
        let label = if new_tab { NEW_TAB_LABEL } else { OPEN_LABEL };
        self.prompt = Some(BottomPrompt {
            prompt: Prompt::new(label, text),
            purpose: Purpose::Open { new_tab },
        });
        Outcome::Done
    }

    /// `T`: opens the selected link in a new tab.
    pub(super) fn open_link_in_new_tab(&mut self) -> Outcome {
        let page = self.tab().url.clone();
        match self.tab().selected_link() {
            Ok(url) => Outcome::Load(Request {
                address: url.to_string(),
                post: None,
                initiator: engine::Initiator::Page(page),
                kind: LoadKind::NewTab,
            }),
            Err(message) => Outcome::Message(message),
        }
    }

    /// `x`: closes the tab on screen, unless it is the last one.
    pub(super) fn close_tab(&mut self) -> Outcome {
        if self.tabs.len() == 1 {
            return Outcome::Message("This is the last tab (q quits)".to_string());
        }
        let closed = self.tabs.remove(self.active);
        self.cancel_loads(|load| load.tab == closed.id);
        // The tab after it takes its place, or the one before at the end.
        self.active = self.active.min(self.tabs.len() - 1);
        self.fit_active_tab();
        Outcome::Done
    }

    /// Moves `steps` tabs to the right, wrapping around.
    pub(super) fn switch_tab(&mut self, steps: usize) {
        self.active = (self.active + steps) % self.tabs.len();
        self.fit_active_tab();
    }

    /// Fits the tab on screen to the room it has, which changes with the
    /// terminal's size and when the tab bar comes or goes. (Tabs not on
    /// screen are fitted when they come on screen, to save repainting
    /// them all.)
    pub(super) fn fit_active_tab(&mut self) {
        let (width, height, tab_count) = (self.width, self.height, self.tabs.len());
        self.tab().resize(
            width,
            page_height(height, tab_count),
            viewport(width, height),
        );
    }

    /// Acts on what a tab asked for.
    pub(super) fn apply(&mut self, outcome: Outcome) -> Action {
        match outcome {
            Outcome::Done => Action::Continue,
            Outcome::Message(message) => {
                self.message = Some(message);
                Action::Continue
            }
            Outcome::Load(request) => Action::Load(request),
            Outcome::Edit(edit) => {
                let prompt = if edit.secret {
                    Prompt::secret(&edit.label, edit.text)
                } else {
                    Prompt::new(&edit.label, edit.text)
                };
                self.prompt = Some(BottomPrompt {
                    prompt,
                    purpose: Purpose::Edit { node: edit.node },
                });
                Action::Continue
            }
            Outcome::Choose(choice) => {
                if choice.options.is_empty() {
                    self.message = Some("This menu has no options".to_string());
                } else {
                    self.menu = Some(Menu::new(choice));
                }
                Action::Continue
            }
        }
    }
}
