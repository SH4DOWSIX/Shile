//! Back / forward / up for one tab, like a web browser's history. The places are folders and the
//! Home page ([`Place`]). Each keeps the search that was showing when it was left ([`LeftSearch`]).

use super::left_search::LeftSearch;
use super::place::Place;

/// How many places back (and forward) are remembered.
const LIMIT: usize = 100;
/// How many places back (and forward) keep their search's results, which can be tens of thousands
/// of items; further away, the search is run afresh.
const KEEP_FOUND: usize = 5;

/// A place in the history, with the search left there.
#[derive(Clone, Debug)]
pub struct Stop {
    place: Place,
    left: Option<Box<LeftSearch>>,
}

impl Stop {
    fn new(place: Place) -> Self {
        Self { place, left: None }
    }

    /// The place.
    pub fn place(&self) -> &Place {
        &self.place
    }

    /// The search (or filter) showing when it was left.
    pub fn left(&self) -> Option<&LeftSearch> {
        self.left.as_deref()
    }
}

/// Where a view has been and where it is.
#[derive(Clone, Debug)]
pub struct History {
    /// Earlier locations, oldest first.
    back: Vec<Stop>,
    current: Stop,
    /// Places gone back from, nearest last.
    forward: Vec<Stop>,
}

impl History {
    /// A history that starts at `start`.
    pub fn new(start: impl Into<Place>) -> Self {
        Self {
            back: Vec::new(),
            current: Stop::new(start.into()),
            forward: Vec::new(),
        }
    }

    /// Where the view is now.
    pub fn current(&self) -> &Place {
        &self.current.place
    }

    /// Keeps `left` with the current place, which is about to be left.
    pub fn leave(&mut self, left: Option<LeftSearch>) {
        self.current.left = left.map(Box::new);
    }

    /// Takes the search that was left at the current place (just come back to), if there was one.
    pub fn take_left(&mut self) -> Option<LeftSearch> {
        self.current.left.take().map(|left| *left)
    }

    /// Lets go of every search's results, keeping what was typed (for a closed tab).
    pub fn forget_found(&mut self) {
        let stops = self.back.iter_mut().chain(&mut self.forward);
        for left in stops.filter_map(|stop| stop.left.as_mut()) {
            left.found = None;
        }
    }

    /// Lets go of the results of searches left many places away.
    fn trim_found(&mut self) {
        for list in [&mut self.back, &mut self.forward] {
            for stop in list.iter_mut().rev().skip(KEEP_FOUND) {
                if let Some(left) = &mut stop.left {
                    left.found = None;
                }
            }
        }
    }

    /// Goes to `to`, like clicking a folder: it can be gone back from, and the forward list is
    /// cleared. Returns `false` (and changes nothing) if `to` is already the current place, unless
    /// search results from other folders were showing there: then the place itself is a step on.
    pub fn navigate(&mut self, to: impl Into<Place>) -> bool {
        let to = to.into();
        let searched = self.current.left().is_some_and(LeftSearch::is_search);
        if to.same_place(&self.current.place) && !searched {
            return false;
        }
        let from = std::mem::replace(&mut self.current, Stop::new(to));
        self.back.push(from);
        if self.back.len() > LIMIT {
            self.back.remove(0);
        }
        self.forward.clear();
        self.trim_found();
        true
    }

    /// Goes to the folder above. Returns the name of the folder just left, so the view can select
    /// it (as Explorer does). `None` at a drive root, a computer (`\\server`) or the Home page; a
    /// share's root goes up to its computer.
    pub fn up(&mut self) -> Option<String> {
        let parent = self.current.place.parent()?;
        let left = self.current.place.name_in_parent()?;
        self.navigate(parent);
        Some(left)
    }

    /// Goes back one step. `None` if there is nowhere to go back to.
    pub fn back(&mut self) -> Option<&Place> {
        self.go_back(1)
    }

    /// Goes forward one step. `None` if there is nowhere to go forward to.
    pub fn forward(&mut self) -> Option<&Place> {
        self.go_forward(1)
    }

    /// Goes back `steps` steps at once (from the history list). `None` if there aren't that many.
    pub fn go_back(&mut self, steps: usize) -> Option<&Place> {
        if steps == 0 || steps > self.back.len() {
            return None;
        }
        for _ in 0..steps {
            let previous = self.back.pop()?;
            let left = std::mem::replace(&mut self.current, previous);
            self.forward.push(left);
        }
        self.trim_found();
        Some(&self.current.place)
    }

    /// Goes forward `steps` steps at once. `None` if there aren't that many.
    pub fn go_forward(&mut self, steps: usize) -> Option<&Place> {
        if steps == 0 || steps > self.forward.len() {
            return None;
        }
        for _ in 0..steps {
            let next = self.forward.pop()?;
            let left = std::mem::replace(&mut self.current, next);
            self.back.push(left);
        }
        self.trim_found();
        Some(&self.current.place)
    }

    /// Whether Back would do anything.
    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// Whether Forward would do anything.
    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Whether Up would do anything.
    pub fn can_go_up(&self) -> bool {
        self.current.place.parent().is_some()
    }

    /// The places Back leads to, nearest first (for the history list).
    pub fn back_list(&self) -> impl Iterator<Item = &Stop> {
        self.back.iter().rev()
    }

    /// The places Forward leads to, nearest first.
    pub fn forward_list(&self) -> impl Iterator<Item = &Stop> {
        self.forward.iter().rev()
    }
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
