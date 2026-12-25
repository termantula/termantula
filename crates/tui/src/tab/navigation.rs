//! Moving through the tab's history and within a page: back and forward,
//! the page's own `history` calls, and `#fragment` links.

use super::*;

impl Tab {
    /// Back or Forward: goes to the previous or next place in the history.
    pub(crate) fn go(&mut self, direction: Direction) -> Outcome {
        let Some(target) = self.history.target(direction) else {
            return Outcome::Message(
                match direction {
                    Direction::Back => "Nothing to go back to",
                    Direction::Forward => "Nothing to go forward to",
                }
                .to_string(),
            );
        };
        self.go_to(target)
    }

    /// Goes `steps` places back (if negative) or forward in the history,
    /// as the page's scripts asked (`history.go`); 0 loads the page again.
    /// If the history doesn't go that far, nothing happens, as in other
    /// browsers.
    pub(crate) fn traverse(&mut self, steps: i64) -> Outcome {
        if steps == 0 {
            return self.reload();
        }
        match self.history.target_by(steps) {
            Some(target) => self.go_to(target),
            None => Outcome::Done,
        }
    }

    /// Goes to `target` in the history: another place on this page, or
    /// another page.
    pub(super) fn go_to(&mut self, target: Position) -> Outcome {
        let Some(place) = self.history.place_at(target).cloned() else {
            return Outcome::Done;
        };
        if self.history.is_on_this_page(target) {
            self.save_place();
            self.history.go(target, None);
            self.history_changed();
            self.tell_moved(&place.url, place.state);
            self.url = place.url;
            self.scroll = place.scroll.min(self.max_scroll());
            self.selected = place.selected;
            return Outcome::Done;
        }
        match self.history.take_page(target) {
            Some(content) => self.show_page(content, place, target),
            None => Outcome::Load(Request {
                address: place.url.to_string(),
                post: None,
                initiator: engine::Initiator::User,
                kind: LoadKind::History(target),
            }),
        }
    }

    /// Records how the page on screen is scrolled in the history, so that
    /// coming back to it returns to the same place.
    pub(super) fn save_place(&mut self) {
        self.history.save(Place {
            url: self.url.clone(),
            scroll: self.scroll,
            selected: self.selected,
            state: None,
        });
    }

    /// Tells the page how many places the history has now, for its
    /// scripts' `history.length`.
    pub(super) fn history_changed(&mut self) {
        let (length, index) = (self.history.len(), self.history.index());
        self.content
            .send(engine::Request::SetHistory { length, index });
    }

    /// Adds the places the page's scripts made with `pushState` to the
    /// history, or changes the one on screen (`replaceState`). The page
    /// stays where it is: only its address changes.
    pub(super) fn apply_history_changes(&mut self, changes: Vec<engine::HistoryChange>) {
        if changes.is_empty() {
            return;
        }
        for change in changes {
            if change.replace {
                self.history
                    .change_place(change.url.clone(), Some(change.state));
            } else {
                self.save_place();
                self.history.push_place(Place {
                    url: change.url.clone(),
                    scroll: self.scroll,
                    selected: self.selected,
                    state: Some(change.state),
                });
            }
            self.url = change.url;
        }
        self.history_changed();
    }

    /// What to do about where the page's scripts asked to go, if they
    /// asked: load a form's answer (or say why it can't be sent), load
    /// another address, move within the page, or load it again.
    pub(crate) fn take_navigation(&mut self) -> Option<Outcome> {
        Some(match self.navigation.take()? {
            Navigation::Form(result) => self.send(result),
            Navigation::Go { url, replace } => {
                if url.fragment().is_some() && same_document(&url, &self.url) {
                    self.move_within_page(url, replace)
                } else {
                    Outcome::Load(Request {
                        address: url.to_string(),
                        post: None,
                        initiator: engine::Initiator::Page(self.url.clone()),
                        kind: if replace {
                            LoadKind::Replace
                        } else {
                            LoadKind::New
                        },
                    })
                }
            }
            Navigation::Reload => self.reload(),
            Navigation::Traverse(steps) => self.traverse(steps),
        })
    }

    /// Moves to another place on the page on screen, `url` (with a
    /// `#fragment`), and scrolls there. It is a new place in the history,
    /// or with `replace`, takes the place of the one on screen. The page's
    /// scripts hear `hashchange`.
    pub(super) fn move_within_page(&mut self, url: Url, replace: bool) -> Outcome {
        self.save_place();
        if replace {
            self.history.save(Place::top(url.clone()));
        } else {
            self.history.push_place(Place::top(url.clone()));
        }
        self.history_changed();
        self.url = url.clone();
        self.selected = None;
        self.tell_moved(&url, None);
        self.jump_to_fragment()
    }

    /// Tells the page's scripts the page has moved within itself, to
    /// `url`, a place with the state numbered `state` if it has one, and
    /// draws it again if they changed it. Where they ask to go is taken
    /// on the browser's next turn.
    pub(super) fn tell_moved(&mut self, url: &Url, state: Option<u64>) {
        self.send_then(
            engine::Request::MovedWithin(url.clone(), state),
            After::Nothing,
        );
        self.navigation_waiting = true;
    }

    /// Scrolls to the element named by the URL's `#fragment`, if it has one.
    /// See <https://html.spec.whatwg.org/multipage/browsing-the-web.html#scroll-to-the-fragment-identifier>
    pub(super) fn jump_to_fragment(&mut self) -> Outcome {
        let Some(fragment) = self.url.fragment() else {
            return Outcome::Done;
        };
        // Look the id up as written, then percent-decoded (`%E2%80%93` is "–").
        let decoded = percent_decode(fragment);
        let line = self
            .page
            .anchors
            .get(fragment)
            .or_else(|| self.page.anchors.get(&decoded));

        if let Some(&line) = line {
            self.scroll = line.min(self.max_scroll());
        } else if fragment.is_empty() || fragment.eq_ignore_ascii_case("top") {
            self.scroll = 0;
        } else {
            return Outcome::Message(format!("No #{decoded} on this page"));
        }
        Outcome::Done
    }
}

/// Whether two URLs are the same document, ignoring their `#fragment`s.
pub(super) fn same_document(a: &Url, b: &Url) -> bool {
    let mut a = a.clone();
    let mut b = b.clone();
    a.set_fragment(None);
    b.set_fragment(None);
    a == b
}

/// Decodes `%XX` escapes in a URL fragment, such as `%E2%80%93` for "–".
/// Anything that is not a valid escape is kept as it is.
pub(super) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        // The two characters after a `%`, if they are both hex digits.
        let escape = bytes
            .get(index + 1..index + 3)
            .filter(|hex| hex.iter().all(u8::is_ascii_hexdigit))
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (bytes[index], escape) {
            (b'%', Some(byte)) => {
                decoded.push(byte);
                index += 3;
            }
            (byte, _) => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}
