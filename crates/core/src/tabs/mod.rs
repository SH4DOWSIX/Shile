//! The rules for a row of tabs (Phase 2 tasks 1 and 3), kept apart from drawing so they can be
//! tested.
//!
//! [`Tabs`] holds the tabs in order and knows which one is active. It follows browser habits:
//! a new tab (Ctrl+T) goes at the end and becomes active; a folder opened "in a new tab"
//! (middle-click) goes just after the active tab, behind any opened that way before it, and
//! stays in the background; closing the active tab moves to its right-hand neighbour (or the left
//! one at the end of the row); Ctrl+1–8 pick a tab by position and Ctrl+9 the last one.
//!
//! **Pinned tabs** always sit together at the left. Dragging moves a tab within its own group
//! (pinned or not), and "close others" / "close to the right" leave pinned tabs alone. Whether
//! Ctrl+W may close a pinned tab is the caller's choice (Shile says no).
//!
//! A row is never empty: closing the only tab is refused with [`Close::WasLast`], so the caller can
//! close the window instead. [`closed`] remembers recently closed tabs for Ctrl+Shift+T.
//!
//! A tab dragged in from another window lands where [`drop_index`] says, then
//! [`Tabs::insert`] keeps it within its group.

pub mod closed;

#[cfg(test)]
mod tests;

/// Where a tab dropped at `x` goes in a row whose tabs have their middles at `middles` (left
/// to right): before the first tab whose middle is past `x`, or at the end.
pub fn drop_index(middles: &[f32], x: f32) -> usize {
    middles.iter().take_while(|&&middle| middle <= x).count()
}

/// A row of tabs holding `T` (in the app, a folder view), one of them active.
#[derive(Debug, Clone)]
pub struct Tabs<T> {
    items: Vec<T>,
    active: usize,
    /// How many tabs were opened in the background beside the active one since it became active,
    /// so the next one goes after them and they keep the order they were opened in.
    beside_run: usize,
    /// How many tabs at the left are pinned.
    pinned: usize,
}

/// What [`Tabs::close`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Close<T> {
    /// The tab was removed and is handed back.
    Closed(T),
    /// It was the only tab, so nothing changed: the caller should close the window.
    WasLast,
    /// There is no tab at that position.
    NoSuchTab,
}

/// Tabs removed together ("close others", "close to the right"): each with the position it had,
/// left to right.
pub type Removed<T> = Vec<(usize, T)>;

impl<T> Tabs<T> {
    /// A row with one tab, active.
    pub fn new(first: T) -> Self {
        Self {
            items: vec![first],
            active: 0,
            beside_run: 0,
            pinned: 0,
        }
    }

    /// How many tabs there are (always at least one).
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Always `false`: a row keeps at least one tab. (Present because `len` is.)
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The position of the active tab.
    pub fn active_index(&self) -> usize {
        self.active
    }

    /// The active tab.
    pub fn active(&self) -> &T {
        &self.items[self.active]
    }

    /// The tab at `index`, if there is one.
    pub fn get(&self, index: usize) -> Option<&T> {
        self.items.get(index)
    }

    /// The tabs in order.
    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter()
    }

    /// The position of the first tab matching `is_it`.
    pub fn position(&self, is_it: impl Fn(&T) -> bool) -> Option<usize> {
        self.items.iter().position(is_it)
    }

    /// How many tabs are pinned (they are the first ones in the row).
    pub fn pinned_count(&self) -> usize {
        self.pinned
    }

    /// Whether the tab at `index` is pinned.
    pub fn is_pinned(&self, index: usize) -> bool {
        index < self.pinned
    }

    /// Adds a tab at the end and makes it active (Ctrl+T, the `+` button). Returns its position.
    pub fn open_at_end(&mut self, item: T) -> usize {
        self.items.push(item);
        self.set_active(self.items.len() - 1);
        self.active
    }

    /// Adds a background tab just after the active one (but never among the pinned tabs), behind
    /// any others opened this way since the active tab was chosen (middle-click on a folder).
    /// Returns its position.
    pub fn open_beside(&mut self, item: T) -> usize {
        let at = (self.beside_start() + self.beside_run).min(self.items.len());
        self.items.insert(at, item);
        self.beside_run += 1;
        at
    }

    /// Adds a tab at `index` and makes it active (duplicate, reopen a closed tab). A pinned tab
    /// goes among the pinned ones, an unpinned one after them, as near `index` as that allows.
    /// Returns where it went.
    pub fn insert(&mut self, index: usize, item: T, pinned: bool) -> usize {
        let at = if pinned {
            index.min(self.pinned)
        } else {
            index.clamp(self.pinned, self.items.len())
        };
        self.items.insert(at, item);
        if pinned {
            self.pinned += 1;
        }
        self.set_active(at);
        at
    }

    /// Makes the tab at `index` active. Returns `false` (and changes nothing) if there is none.
    pub fn activate(&mut self, index: usize) -> bool {
        if index >= self.items.len() {
            return false;
        }
        if index != self.active {
            self.set_active(index);
        }
        true
    }

    /// Moves to the next tab, wrapping from the last to the first (Ctrl+Tab).
    pub fn activate_next(&mut self) {
        self.set_active((self.active + 1) % self.items.len());
    }

    /// Moves to the previous tab, wrapping from the first to the last (Ctrl+Shift+Tab).
    pub fn activate_previous(&mut self) {
        let len = self.items.len();
        self.set_active((self.active + len - 1) % len);
    }

    /// Ctrl+`number`: 1–8 pick that tab (if it exists), 9 picks the last tab. Returns whether the
    /// number meant a tab.
    pub fn activate_number(&mut self, number: usize) -> bool {
        match number {
            9 => self.activate(self.items.len() - 1),
            1..=8 => self.activate(number - 1),
            _ => false,
        }
    }

    /// Moves the tab at `from` to position `to` (dragging), keeping it within its own group:
    /// a pinned tab stays among the pinned ones, an unpinned one after them. The active tab stays
    /// active wherever it ends up. Returns where the tab went, or `None` if there's no tab at
    /// `from`.
    pub fn move_tab(&mut self, from: usize, to: usize) -> Option<usize> {
        if from >= self.items.len() {
            return None;
        }
        let to = if self.is_pinned(from) {
            to.min(self.pinned - 1)
        } else {
            to.clamp(self.pinned, self.items.len() - 1)
        };
        self.relocate(from, to);
        Some(to)
    }

    /// Pins the tab at `index`: it moves to the end of the pinned group. Returns where it went
    /// (`None` if there's no such tab). Pinning a pinned tab changes nothing.
    pub fn pin(&mut self, index: usize) -> Option<usize> {
        if index >= self.items.len() {
            return None;
        }
        if self.is_pinned(index) {
            return Some(index);
        }
        let to = self.pinned;
        self.relocate(index, to);
        self.pinned += 1;
        Some(to)
    }

    /// Unpins the tab at `index`: it moves to the start of the unpinned tabs. Returns where it
    /// went (`None` if there's no such tab). Unpinning an unpinned tab changes nothing.
    pub fn unpin(&mut self, index: usize) -> Option<usize> {
        if index >= self.items.len() {
            return None;
        }
        if !self.is_pinned(index) {
            return Some(index);
        }
        let to = self.pinned - 1;
        self.relocate(index, to);
        self.pinned -= 1;
        Some(to)
    }

    /// Closes the tab at `index`. Closing the active tab moves to its right-hand neighbour, or the
    /// left one when it was last in the row.
    pub fn close(&mut self, index: usize) -> Close<T> {
        if index >= self.items.len() {
            return Close::NoSuchTab;
        }
        if self.items.len() == 1 {
            return Close::WasLast;
        }
        let beside = self.beside_start()..self.beside_start() + self.beside_run;
        let removed = self.items.remove(index);
        if index < self.pinned {
            self.pinned -= 1;
        }
        if index < self.active {
            self.active -= 1;
        } else if index == self.active {
            self.active = index.min(self.items.len() - 1);
            self.beside_run = 0;
        } else if beside.contains(&index) {
            // One of the background tabs opened beside the active one.
            self.beside_run -= 1;
        }
        Close::Closed(removed)
    }

    /// Closes every unpinned tab except the one at `keep`, which becomes active ("Close other
    /// tabs"). Returns the closed tabs with their positions, left to right.
    pub fn close_others(&mut self, keep: usize) -> Removed<T> {
        if keep >= self.items.len() {
            return Vec::new();
        }
        let removed = self.remove_where(|index| index != keep);
        let before_keep = removed.iter().filter(|(index, _)| *index < keep).count();
        self.set_active(keep - before_keep);
        removed
    }

    /// Closes every unpinned tab after the one at `index` ("Close tabs to the right"). If the
    /// active tab was one of them, the tab at `index` becomes active. Returns the closed tabs with
    /// their positions, left to right.
    pub fn close_to_right(&mut self, index: usize) -> Removed<T> {
        if index >= self.items.len() {
            return Vec::new();
        }
        let active = self.active;
        let removed = self.remove_where(|i| i > index);
        if active > index && removed.iter().any(|(i, _)| *i == active) {
            self.set_active(index);
        } else {
            let before_active = removed.iter().filter(|(i, _)| *i < active).count();
            self.set_active(active - before_active);
        }
        removed
    }

    /// Removes the unpinned tabs whose position matches `chosen`. Leaves `active` to the caller.
    fn remove_where(&mut self, chosen: impl Fn(usize) -> bool) -> Removed<T> {
        let mut removed = Vec::new();
        for index in (self.pinned..self.items.len()).rev() {
            if chosen(index) {
                removed.push((index, self.items.remove(index)));
            }
        }
        removed.reverse();
        removed
    }

    /// Moves the tab at `from` to `to` (both valid), keeping the active tab active.
    fn relocate(&mut self, from: usize, to: usize) {
        if from != to {
            let item = self.items.remove(from);
            self.items.insert(to, item);
            self.active = if self.active == from {
                to
            } else if from < self.active && self.active <= to {
                self.active - 1
            } else if to <= self.active && self.active < from {
                self.active + 1
            } else {
                self.active
            };
        }
        self.beside_run = 0;
    }

    /// Where tabs opened beside the active one start: right after it, but never among the pinned.
    fn beside_start(&self) -> usize {
        (self.active + 1).max(self.pinned)
    }

    fn set_active(&mut self, index: usize) {
        self.active = index;
        self.beside_run = 0;
    }
}
