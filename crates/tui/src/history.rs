//! A tab's session history: the places Back and Forward go to.
//!
//! The history is a list of *visits*, one for each page loaded, oldest
//! first. Following a `#id` link stays in the same visit but adds a
//! *place* to it, so Back can return to where you were on the page; so
//! does a page's script calling `history.pushState`.
//! Back steps through the places of a visit before going to the visit
//! before it; Forward does the opposite. Going somewhere new drops
//! everything ahead of where you are, as in other browsers.
//! See <https://html.spec.whatwg.org/multipage/browsing-the-web.html#session-history>
//!
//! The history keeps the parsed pages of the [`KEPT_PAGES`] visits nearest
//! to the one on screen, so going back to them is instant. Pages further
//! away are dropped to save memory, and loaded again if you go back to them,
//! except pages that answered a form sent with POST, which are always kept.

use engine::PageHandle;
use url::Url;

/// How many parsed pages a tab keeps, counting the one on screen.
pub(crate) const KEPT_PAGES: usize = 10;

/// A place in the history: an address, and how the page was scrolled
/// and which link was selected when you left it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) url: Url,
    pub(crate) scroll: usize,
    pub(crate) selected: Option<usize>,
    /// The number of the state the page's scripts gave the place with
    /// `pushState` or `replaceState`, if they did.
    pub(crate) state: Option<u64>,
}

impl Place {
    /// The top of the page at `url`, with no link selected.
    pub(crate) fn top(url: Url) -> Place {
        Place {
            url,
            scroll: 0,
            selected: None,
            state: None,
        }
    }
}

/// Which way to move through the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    Back,
    Forward,
}

/// A position in the history: a visit, and a place in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Position {
    visit: usize,
    place: usize,
}

/// One loaded page and the places visited in it.
struct Visit {
    /// The parsed page, while it is kept and not on screen. (The tab holds
    /// the page on screen.)
    page: Option<PageHandle>,
    /// The places visited, in order. Never empty.
    places: Vec<Place>,
    /// The place we are at, or were at when we left this visit.
    at: usize,
}

/// A tab's session history.
pub(crate) struct History {
    visits: Vec<Visit>,
    /// The visit on screen.
    current: usize,
}

impl History {
    /// A history holding just the page on screen, at `place`.
    pub(crate) fn new(place: Place) -> History {
        History {
            visits: vec![Visit {
                page: None,
                places: vec![place],
                at: 0,
            }],
            current: 0,
        }
    }

    /// The place on screen.
    #[cfg(test)]
    fn place(&self) -> &Place {
        let visit = &self.visits[self.current];
        &visit.places[visit.at]
    }

    /// Where in the history the place on screen is.
    pub(crate) fn position(&self) -> Position {
        Position {
            visit: self.current,
            place: self.visits[self.current].at,
        }
    }

    /// Records how the page on screen is scrolled, before moving away.
    /// The place keeps its state.
    pub(crate) fn save(&mut self, place: Place) {
        let visit = &mut self.visits[self.current];
        let state = visit.places[visit.at].state;
        visit.places[visit.at] = Place { state, ..place };
    }

    /// Changes the address and state of the place on screen, as
    /// `replaceState` does.
    pub(crate) fn change_place(&mut self, url: Url, state: Option<u64>) {
        let visit = &mut self.visits[self.current];
        let place = &mut visit.places[visit.at];
        place.url = url;
        place.state = state;
    }

    /// How many places the history has, on every page: `history.length`.
    pub(crate) fn len(&self) -> usize {
        self.visits.iter().map(|visit| visit.places.len()).sum()
    }

    /// How many places come before the one on screen.
    pub(crate) fn index(&self) -> usize {
        let before: usize = self.visits[..self.current]
            .iter()
            .map(|visit| visit.places.len())
            .sum();
        before + self.visits[self.current].at
    }

    /// Where one step in `direction` goes, if there is anywhere to go.
    pub(crate) fn target(&self, direction: Direction) -> Option<Position> {
        self.step_from(self.position(), direction)
    }

    /// Where `steps` steps back (if negative) or forward go, if the
    /// history goes that far.
    pub(crate) fn target_by(&self, steps: i64) -> Option<Position> {
        let direction = if steps < 0 {
            Direction::Back
        } else {
            Direction::Forward
        };
        let mut position = self.position();
        for _ in 0..steps.unsigned_abs() {
            position = self.step_from(position, direction)?;
        }
        Some(position)
    }

    /// Where one step in `direction` from `from` goes. Coming to another
    /// visit, that is the place you were at in it.
    fn step_from(&self, from: Position, direction: Direction) -> Option<Position> {
        let visit = self.visits.get(from.visit)?;
        match direction {
            Direction::Back if from.place > 0 => Some(Position {
                visit: from.visit,
                place: from.place - 1,
            }),
            Direction::Back => {
                let previous = from.visit.checked_sub(1)?;
                Some(Position {
                    visit: previous,
                    place: self.visits[previous].at,
                })
            }
            Direction::Forward if from.place + 1 < visit.places.len() => Some(Position {
                visit: from.visit,
                place: from.place + 1,
            }),
            Direction::Forward => {
                let next = from.visit + 1;
                Some(Position {
                    visit: next,
                    place: self.visits.get(next)?.at,
                })
            }
        }
    }

    /// The place at `position`, if it is in the history.
    pub(crate) fn place_at(&self, position: Position) -> Option<&Place> {
        self.visits.get(position.visit)?.places.get(position.place)
    }

    /// Whether `position` is on the page on screen.
    pub(crate) fn is_on_this_page(&self, position: Position) -> bool {
        position.visit == self.current
    }

    /// Takes the kept page at `position` out of the history, if it is still
    /// kept, to put it on screen with [`History::go`].
    pub(crate) fn take_page(&mut self, position: Position) -> Option<PageHandle> {
        self.visits.get_mut(position.visit)?.page.take()
    }

    /// Moves to `position`. If that is on another page, `leaving` is the
    /// page on screen, which the history keeps (memory allowing).
    pub(crate) fn go(&mut self, position: Position, leaving: Option<PageHandle>) {
        let Some(visit) = self.visits.get(position.visit) else {
            return;
        };
        if position.place >= visit.places.len() {
            return;
        }
        if position.visit != self.current {
            self.visits[self.current].page = leaving;
            self.current = position.visit;
        }
        self.visits[self.current].at = position.place;
        self.drop_far_pages();
    }

    /// Goes to a new page, at `place`. `leaving` is the page on screen,
    /// which the history keeps (memory allowing). Everything ahead is
    /// dropped.
    pub(crate) fn push_page(&mut self, place: Place, leaving: PageHandle) {
        self.drop_ahead();
        self.visits[self.current].page = Some(leaving);
        self.visits.push(Visit {
            page: None,
            places: vec![place],
            at: 0,
        });
        self.current += 1;
        self.drop_far_pages();
    }

    /// Goes to a new page, at `place`, in place of the page on screen,
    /// which is forgotten. What is ahead is kept, as in other browsers.
    pub(crate) fn replace_page(&mut self, place: Place) {
        self.visits[self.current] = Visit {
            page: None,
            places: vec![place],
            at: 0,
        };
    }

    /// Goes to another place on the page on screen, such as after a `#id`
    /// link. Everything ahead is dropped.
    pub(crate) fn push_place(&mut self, place: Place) {
        self.drop_ahead();
        let visit = &mut self.visits[self.current];
        visit.places.push(place);
        visit.at += 1;
    }

    /// Drops the places and visits ahead of the place on screen.
    fn drop_ahead(&mut self) {
        self.visits.truncate(self.current + 1);
        let visit = &mut self.visits[self.current];
        visit.places.truncate(visit.at + 1);
    }

    /// Drops kept pages, furthest from the one on screen first, until at
    /// most [`KEPT_PAGES`] are left, counting the one on screen.
    fn drop_far_pages(&mut self) {
        let current = self.current;
        // A page from sending a form with POST is always kept: loading its
        // address again wouldn't send the form, and sending it again
        // could, say, buy something twice.
        let mut kept: Vec<usize> = (0..self.visits.len())
            .filter(|&index| {
                self.visits[index]
                    .page
                    .as_ref()
                    .is_some_and(|page| !page.posted())
            })
            .collect();
        // Nearest first.
        kept.sort_by_key(|&index| index.abs_diff(current));
        for &index in kept.iter().skip(KEPT_PAGES - 1) {
            self.visits[index].page = None;
        }
    }

    /// How many pages the history keeps, not counting the one on screen.
    #[cfg(test)]
    fn kept_pages(&self) -> usize {
        self.visits
            .iter()
            .filter(|visit| visit.page.is_some())
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(path: &str) -> Url {
        Url::parse("https://example.com/")
            .and_then(|base| base.join(path))
            .expect("valid URL")
    }

    fn page(path: &str) -> PageHandle {
        spawn(engine::Page::from_html(
            "<p>x</p>",
            url(path),
            engine::Viewport::default(),
        ))
    }

    /// `page` on a thread of its own, as tabs keep pages.
    fn spawn(page: engine::Page) -> PageHandle {
        let view = engine::View {
            viewport: engine::Viewport::default(),
            columns: 80,
            images_shown: false,
        };
        let screen = crate::Background::Dark.screen_colors();
        engine::Spawner::manual().spawn(page, view, screen, engine::Timers::Paused)
    }

    /// Goes one step in `direction`, taking the page there if it is kept,
    /// as a tab would. Returns the place, and whether its page was kept.
    fn step(history: &mut History, direction: Direction) -> Option<(String, bool)> {
        let target = history.target(direction)?;
        let place = history.place_at(target)?.url.path().to_string();
        if history.is_on_this_page(target) {
            history.go(target, None);
            return Some((place, true));
        }
        let page = history.take_page(target);
        let kept = page.is_some();
        // The page on screen goes into the history.
        history.go(target, Some(page.unwrap_or_else(|| self::page("/loaded"))));
        Some((place, kept))
    }

    fn here(history: &History) -> String {
        history.place().url.path().to_string()
    }

    #[test]
    fn back_and_forward_between_pages() {
        let mut history = History::new(Place::top(url("/a")));
        assert_eq!(history.target(Direction::Back), None);
        assert_eq!(history.target(Direction::Forward), None);

        history.push_page(Place::top(url("/b")), page("/a"));
        history.push_page(Place::top(url("/c")), page("/b"));
        assert_eq!(here(&history), "/c");

        assert_eq!(
            step(&mut history, Direction::Back),
            Some(("/b".into(), true))
        );
        assert_eq!(
            step(&mut history, Direction::Back),
            Some(("/a".into(), true))
        );
        assert_eq!(step(&mut history, Direction::Back), None);
        assert_eq!(
            step(&mut history, Direction::Forward),
            Some(("/b".into(), true))
        );
        assert_eq!(
            step(&mut history, Direction::Forward),
            Some(("/c".into(), true))
        );
        assert_eq!(step(&mut history, Direction::Forward), None);
    }

    #[test]
    fn going_somewhere_new_drops_what_is_ahead() {
        let mut history = History::new(Place::top(url("/a")));
        history.push_page(Place::top(url("/b")), page("/a"));
        step(&mut history, Direction::Back);
        history.push_page(Place::top(url("/c")), page("/a"));
        assert_eq!(history.target(Direction::Forward), None);
        assert_eq!(
            step(&mut history, Direction::Back),
            Some(("/a".into(), true))
        );
    }

    #[test]
    fn places_on_a_page_come_before_other_pages() {
        let mut history = History::new(Place::top(url("/a")));
        history.push_page(Place::top(url("/b")), page("/a"));
        history.save(Place {
            state: None,
            url: url("/b"),
            scroll: 7,
            selected: Some(2),
        });
        history.push_place(Place::top(url("/b#notes")));

        let target = history
            .target(Direction::Back)
            .expect("a place to go back to");
        assert!(history.is_on_this_page(target));
        let place = history.place_at(target).expect("the place").clone();
        assert_eq!((place.scroll, place.selected), (7, Some(2)));
        history.go(target, None);

        assert_eq!(
            step(&mut history, Direction::Back),
            Some(("/a".into(), true))
        );
        // Forward comes back to the top of /b, then its #notes.
        assert_eq!(
            step(&mut history, Direction::Forward),
            Some(("/b".into(), true))
        );
        assert_eq!(history.place().scroll, 7);
        let target = history.target(Direction::Forward).expect("#notes");
        assert!(history.is_on_this_page(target));
        history.go(target, None);
        assert_eq!(history.place().url.fragment(), Some("notes"));
    }

    #[test]
    fn steps_count_places_on_every_page() {
        let mut history = History::new(Place::top(url("/a")));
        history.push_place(Place::top(url("/a#x")));
        history.push_page(Place::top(url("/b")), page("/a"));
        history.push_place(Place {
            state: Some(7),
            ..Place::top(url("/b/pushed"))
        });
        assert_eq!((history.len(), history.index()), (4, 3));
        let target = history.target_by(-3).expect("three back");
        assert_eq!(history.place_at(target).map(|p| p.url.path()), Some("/a"));
        assert_eq!(history.target_by(-4), None);
        assert_eq!(history.target_by(1), None);
        assert_eq!(history.target_by(0), Some(history.position()));
        // replaceState changes the place on screen, and saving keeps its
        // state.
        history.change_place(url("/b/replaced"), Some(8));
        history.save(Place::top(url("/b/replaced")));
        let here = history.place_at(history.position()).expect("here");
        assert_eq!((here.url.path(), here.state), ("/b/replaced", Some(8)));
    }

    #[test]
    fn pages_from_a_post_are_always_kept() {
        let mut history = History::new(Place::top(url("/0")));
        for n in 1..=15 {
            let mut left = engine::Page::from_html(
                "<p>x</p>",
                url(&format!("/{}", n - 1)),
                engine::Viewport::default(),
            );
            left.posted = n == 2;
            history.push_page(Place::top(url(&format!("/{n}"))), spawn(left));
        }
        assert_eq!(history.kept_pages(), KEPT_PAGES, "the nearest, and /1");
        for _ in 0..13 {
            step(&mut history, Direction::Back);
        }
        assert_eq!(
            step(&mut history, Direction::Back),
            Some(("/1".into(), true)),
            "the form is not sent again"
        );
    }

    #[test]
    fn only_the_nearest_pages_are_kept() {
        let mut history = History::new(Place::top(url("/0")));
        for n in 1..=15 {
            history.push_page(
                Place::top(url(&format!("/{n}"))),
                page(&format!("/{}", n - 1)),
            );
        }
        // Page 15 is on screen; 6 to 14 are kept, 0 to 5 are not.
        assert_eq!(history.kept_pages(), KEPT_PAGES - 1);
        for n in (6..=14).rev() {
            assert_eq!(
                step(&mut history, Direction::Back),
                Some((format!("/{n}"), true))
            );
        }
        assert_eq!(
            step(&mut history, Direction::Back),
            Some(("/5".into(), false)),
            "page 5 has to be loaded again"
        );
        // Moving back keeps the nearest pages on both sides.
        assert_eq!(history.kept_pages(), KEPT_PAGES - 1);
        assert_eq!(
            step(&mut history, Direction::Forward),
            Some(("/6".into(), true))
        );
    }
}
