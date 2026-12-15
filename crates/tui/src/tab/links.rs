//! Selecting links and following them: Tab, Enter and link hints.

use super::*;

impl Tab {
    /// The first line a link is on, if it is shown at all.
    pub(super) fn link_line(&self, link: usize) -> Option<usize> {
        self.page.links[link].spans.first().map(|span| span.row)
    }

    /// Whether any of a link is on screen.
    pub(super) fn link_is_visible(&self, link: usize) -> bool {
        let screen = self.scroll..self.scroll + self.height;
        self.page.links[link]
            .spans
            .iter()
            .any(|span| screen.contains(&span.row))
    }

    /// Tab: selects the next link. If the selected link is off screen,
    /// starts from the first link on screen instead.
    pub(crate) fn select_next(&mut self) -> Outcome {
        let count = self.page.links.len();
        let next = match self.selected {
            Some(selected) if self.link_is_visible(selected) => Some((selected + 1) % count),
            _ => (0..count)
                .find(|&link| self.link_line(link).is_some_and(|line| line >= self.scroll))
                .or(if count > 0 { Some(0) } else { None }),
        };
        self.select(next)
    }

    /// Shift-Tab: selects the previous link, or the last link on screen.
    pub(crate) fn select_previous(&mut self) -> Outcome {
        let count = self.page.links.len();
        let bottom = self.scroll + self.height;
        let previous = match self.selected {
            Some(selected) if self.link_is_visible(selected) => {
                Some((selected + count - 1) % count)
            }
            _ => (0..count)
                .rev()
                .find(|&link| self.link_line(link).is_some_and(|line| line < bottom))
                .or(count.checked_sub(1)),
        };
        self.select(previous)
    }

    /// Selects a link and scrolls it into view.
    pub(super) fn select(&mut self, link: Option<usize>) -> Outcome {
        let Some(link) = link else {
            return Outcome::Message("No links on this page".to_string());
        };
        self.selected = Some(link);
        if let Some(line) = self.link_line(link) {
            if line < self.scroll {
                self.scroll = line;
            } else if line >= self.scroll + self.height {
                self.scroll = line + 1 - self.height;
            }
            self.scroll = self.scroll.min(self.max_scroll());
        }
        Outcome::Done
    }

    /// Enter: follows the selected link, or uses the selected form control.
    /// The page's scripts hear the click first, and may cancel it, so
    /// what it does may come later (see [`Tab::poll`]).
    pub(crate) fn follow_selected(&mut self) -> Outcome {
        if let Some(node) = self.selected_control() {
            return self.click_then(node, Then::Control(node));
        }
        let target = match self.selected_link() {
            Ok(target) => target,
            Err(message) => return Outcome::Message(message),
        };
        match self.selected.and_then(|link| self.link_node(link)) {
            Some(node) => self.click_then(node, Then::Link(target)),
            None => self.follow(target),
        }
    }

    /// Tells the page's scripts you clicked `node`, then, unless they
    /// cancel it, does `then`. A page that can't answer does `then` at
    /// once.
    pub(super) fn click_then(&mut self, node: NodeId, then: Then) -> Outcome {
        if !self.content.alive() {
            return match then {
                Then::Link(target) => self.follow(target),
                Then::Control(node) => self.use_control(node),
            };
        }
        self.send_then(engine::Request::Click(node), After::Clicked(then))
    }

    /// Follows a link to `target`: loads it, or scrolls, if it is another
    /// place on this page.
    pub(super) fn follow(&mut self, target: Url) -> Outcome {
        // `javascript:` links are for their click listeners: running the
        // link's own code is not supported yet.
        if target.scheme() == "javascript" {
            return if self.scripting() {
                Outcome::Done
            } else {
                Outcome::Message(NEEDS_JS.to_string())
            };
        }

        // A link to another place on this page (`#history`) just scrolls.
        if target.fragment().is_some() && same_document(&target, &self.url) {
            return self.move_within_page(target, false);
        }
        Outcome::Load(Request {
            address: target.to_string(),
            post: None,
            initiator: engine::Initiator::Page(self.url.clone()),
            kind: LoadKind::New,
        })
    }

    /// The links on screen, for link hints: each link's index, and the row
    /// on screen (from 0) and column where it first shows.
    pub(crate) fn visible_links(&self) -> Vec<(usize, usize, usize)> {
        let screen = self.scroll..self.scroll + self.height;
        self.page
            .links
            .iter()
            .enumerate()
            .filter_map(|(index, link)| {
                let span = link.spans.iter().find(|span| screen.contains(&span.row))?;
                Some((index, span.row - self.scroll, span.start))
            })
            .collect()
    }

    /// The element link `link` (an index in the page's links) is: the
    /// `<a>`, or the form control.
    pub(super) fn link_node(&self, link: usize) -> Option<NodeId> {
        match self.page.links.get(link)?.target {
            paint::Target::Url { node, .. } | paint::Target::Control(node) => Some(node),
        }
    }

    /// Selects link `link` (an index in the page's links), without
    /// scrolling.
    pub(crate) fn select_link(&mut self, link: usize) {
        if link < self.page.links.len() {
            self.selected = Some(link);
        }
    }

    /// The selected link's address, or a message saying why there is none.
    pub(crate) fn selected_link(&self) -> Result<Url, String> {
        let Some(selected) = self.selected else {
            return Err("Press Tab to select a link".to_string());
        };
        let Some(address) = self.page.links.get(selected).and_then(|link| link.url()) else {
            return Err("That is a form field, not a link".to_string());
        };
        Url::parse(address).map_err(|_| format!("Not a valid address: {address}"))
    }
}
