//! Recently closed tabs, for "Reopen closed tab" (Ctrl+Shift+T; Phase 2 task 3).
//!
//! [`ClosedTabs`] keeps the last [`ClosedTabs::LIMIT`] closed tabs, newest last. Each remembers the
//! position it had and whether it was pinned, so it comes back where it was. Tabs closed together
//! ("close others") are stored so they reopen one by one from left to right, each at its old
//! place.

use std::collections::VecDeque;

use super::Removed;

/// A tab that was closed: what it showed, where it was, and whether it was pinned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedTab<S> {
    pub position: usize,
    pub pinned: bool,
    pub state: S,
}

/// The most recently closed tabs, newest last, at most [`Self::LIMIT`].
#[derive(Debug, Clone)]
pub struct ClosedTabs<S> {
    tabs: VecDeque<ClosedTab<S>>,
}

impl<S> Default for ClosedTabs<S> {
    fn default() -> Self {
        Self {
            tabs: VecDeque::new(),
        }
    }
}

impl<S> ClosedTabs<S> {
    /// How many closed tabs are remembered; older ones are forgotten.
    pub const LIMIT: usize = 20;

    /// Remembers one closed tab.
    pub fn push(&mut self, tab: ClosedTab<S>) {
        if self.tabs.len() == Self::LIMIT {
            self.tabs.pop_front();
        }
        self.tabs.push_back(tab);
    }

    /// Remembers tabs closed together (none of them pinned), given left to right with their
    /// positions. They reopen left to right, so each lands back at its old position.
    pub fn push_all(&mut self, removed: Removed<S>) {
        for (position, state) in removed.into_iter().rev() {
            self.push(ClosedTab {
                position,
                pinned: false,
                state,
            });
        }
    }

    /// Takes the tab to reopen next (the most recently closed).
    pub fn pop(&mut self) -> Option<ClosedTab<S>> {
        self.tabs.pop_back()
    }

    /// How many closed tabs are remembered.
    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    /// Whether there is nothing to reopen.
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tabs::Tabs;

    fn closed(position: usize, state: &'static str) -> ClosedTab<&'static str> {
        ClosedTab {
            position,
            pinned: false,
            state,
        }
    }

    #[test]
    fn the_newest_comes_back_first() {
        let mut list = ClosedTabs::default();
        list.push(closed(0, "a"));
        list.push(closed(1, "b"));
        assert_eq!(list.pop(), Some(closed(1, "b")));
        assert_eq!(list.pop(), Some(closed(0, "a")));
        assert_eq!(list.pop(), None);
    }

    #[test]
    fn only_the_last_twenty_are_kept() {
        let mut list = ClosedTabs::default();
        for n in 0..25 {
            list.push(closed(n, "x"));
        }
        assert_eq!(list.len(), ClosedTabs::<&str>::LIMIT);
        let mut oldest = None;
        while let Some(tab) = list.pop() {
            oldest = Some(tab.position);
        }
        assert_eq!(oldest, Some(5));
    }

    #[test]
    fn tabs_closed_together_reopen_in_their_old_places() {
        let mut tabs = Tabs::new("a");
        for name in ["b", "c", "d", "e"] {
            tabs.open_at_end(name);
        }
        let mut list = ClosedTabs::default();
        list.push_all(tabs.close_others(2));
        assert_eq!(tabs.iter().copied().collect::<Vec<_>>(), ["c"]);
        while let Some(tab) = list.pop() {
            tabs.insert(tab.position, tab.state, tab.pinned);
        }
        assert_eq!(
            tabs.iter().copied().collect::<Vec<_>>(),
            ["a", "b", "c", "d", "e"]
        );
    }
}
