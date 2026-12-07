//! Which rows of a list are selected, following Windows' rules for clicks and keys:
//!
//! - Click selects one row. Ctrl+click toggles a row. Shift+click selects from the *anchor* (the
//!   row last clicked without Shift) to the clicked row. Ctrl+Shift+click adds that range.
//! - Arrow keys move the *cursor* (the focused row) and select it; with Shift they extend the
//!   selection from the anchor instead.
//! - Pressing an item that's already selected keeps the selection until the button comes up
//!   ([`Selection::press`], [`Selection::release`]), so a selection of several can be dragged.
//! - A box drawn with the mouse selects the rows it touches ([`Selection::with_box`]; the
//!   arithmetic is in [`crate::box_select`]).
//!
//! Rows are identified by their position in the sorted list. When the list changes (re-sorted,
//! refreshed), [`Selection::remap`] carries the selection over by name.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::hash::Hash;

use crate::box_select::{BoxMode, Hit};
use crate::entry::Entry;
use crate::file_ops::paths;

/// The selected rows, the cursor and the anchor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    selected: BTreeSet<usize>,
    /// The focused row (where arrow keys move from).
    cursor: Option<usize>,
    /// Where Shift-selections start.
    anchor: Option<usize>,
}

impl Selection {
    /// Nothing selected.
    pub fn new() -> Self {
        Self::default()
    }

    /// A plain click: selects just `row`.
    pub fn click(&mut self, row: usize) {
        self.selected.clear();
        self.selected.insert(row);
        self.cursor = Some(row);
        self.anchor = Some(row);
    }

    /// Ctrl+click: toggles `row`, leaving the rest as is.
    pub fn ctrl_click(&mut self, row: usize) {
        if !self.selected.remove(&row) {
            self.selected.insert(row);
        }
        self.cursor = Some(row);
        self.anchor = Some(row);
    }

    /// Shift+click: selects from the anchor to `row`, replacing the selection.
    pub fn shift_click(&mut self, row: usize) {
        let anchor = self.anchor.unwrap_or(row);
        self.selected = range(anchor, row).collect();
        self.cursor = Some(row);
        self.anchor = Some(anchor);
    }

    /// Ctrl+Shift+click: adds the rows from the anchor to `row`.
    pub fn ctrl_shift_click(&mut self, row: usize) {
        let anchor = self.anchor.unwrap_or(row);
        self.selected.extend(range(anchor, row));
        self.cursor = Some(row);
        self.anchor = Some(anchor);
    }

    /// The left button pressed on `row`, with Ctrl / Shift as given. As in Explorer, pressing an
    /// item that's already selected (without Shift) leaves the selection as it is, so it can all
    /// be dragged: the click it would make is returned instead, for [`Self::release`] when the
    /// button comes up without a drag. Anything else acts at once, and `None` is returned.
    pub fn press(&mut self, row: usize, ctrl: bool, shift: bool) -> Option<Release> {
        match (ctrl, shift) {
            (false, false) if self.is_selected(row) => {
                self.cursor = Some(row);
                Some(Release::Click(row))
            }
            (true, false) if self.is_selected(row) => {
                self.cursor = Some(row);
                Some(Release::Toggle(row))
            }
            (false, false) => {
                self.click(row);
                None
            }
            (true, false) => {
                self.ctrl_click(row);
                None
            }
            (false, true) => {
                self.shift_click(row);
                None
            }
            (true, true) => {
                self.ctrl_shift_click(row);
                None
            }
        }
    }

    /// The button came up without a drag: does the click a [`Self::press`] held back.
    pub fn release(&mut self, held: Release) {
        match held {
            Release::Click(row) => self.click(row),
            Release::Toggle(row) => self.ctrl_click(row),
        }
    }

    /// What a box drawn with the mouse makes of this selection (the one from before the box
    /// started): `hit` is what the box covers now (`None`: nothing) and `mode` how it combines
    /// with this one. The cursor and anchor go where `hit` says; with nothing touched they stay
    /// where they were.
    pub fn with_box(&self, hit: Option<Hit>, mode: BoxMode) -> Self {
        let mut boxed = match mode {
            BoxMode::Replace => Self {
                selected: BTreeSet::new(),
                ..self.clone()
            },
            BoxMode::Toggle | BoxMode::Add => self.clone(),
        };
        let Some(hit) = hit else {
            return boxed;
        };
        for row in hit.items {
            if mode == BoxMode::Toggle && self.selected.contains(&row) {
                boxed.selected.remove(&row);
            } else {
                boxed.selected.insert(row);
            }
        }
        boxed.cursor = Some(hit.cursor);
        boxed.anchor = Some(hit.anchor);
        boxed
    }

    /// Moves the cursor to `row` (arrow keys, Home, End, Page Up/Down). With `extend` (Shift held),
    /// selects from the anchor to `row`; otherwise selects just `row`.
    pub fn move_to(&mut self, row: usize, extend: bool) {
        if extend {
            self.shift_click(row);
        } else {
            self.click(row);
        }
    }

    /// Ctrl+A: selects all `len` rows, keeping the cursor.
    pub fn select_all(&mut self, len: usize) {
        self.selected = (0..len).collect();
        if len > 0 && self.cursor.is_none() {
            self.cursor = Some(0);
            self.anchor = Some(0);
        }
    }

    /// Selects nothing.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Whether `row` is selected.
    pub fn is_selected(&self, row: usize) -> bool {
        self.selected.contains(&row)
    }

    /// How many rows are selected.
    pub fn count(&self) -> usize {
        self.selected.len()
    }

    /// The focused row.
    pub fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    /// The selected rows, in order.
    pub fn rows(&self) -> impl Iterator<Item = usize> + '_ {
        self.selected.iter().copied()
    }

    /// The row to select once the selected rows are taken out of a list of `len` (deleted), as
    /// Explorer does: the first row left after the first selected one (what slides into its
    /// place), or failing that the nearest row left above. `None` if nothing is selected or
    /// nothing would be left. The row is counted in the list as it is now.
    pub fn after_removing(&self, len: usize) -> Option<usize> {
        let first = *self.selected.first()?;
        let left = |row: &usize| !self.selected.contains(row);
        (first..len)
            .find(left)
            .or_else(|| (0..first).rev().find(left))
    }

    /// Where `cursor` lands after moving by `delta` rows in a list of `len` (clamped to the ends).
    /// With no cursor yet, any move lands on the first row.
    pub fn target(&self, delta: isize, len: usize) -> Option<usize> {
        let last = len.checked_sub(1)?;
        Some(match self.cursor {
            None => 0,
            Some(at) => at.saturating_add_signed(delta).min(last),
        })
    }

    /// Carries the selection from `old` to `new` (the same folder, re-sorted or refreshed) by
    /// matching real names (see `Entry::real_name`), so a selected item can never turn into a
    /// lookalike. Rows that disappeared drop out.
    pub fn remap(&mut self, old: &[Entry], new: &[Entry]) {
        // By where each is below the folder listed: an item inside an opened folder (Phase 4
        // task 9) is never taken for one with the same name elsewhere in the list.
        self.remap_by(old, new, |e| e.relative_path());
    }

    /// Carries the selection from `old` to `new` by what `key` says each row is (its identity:
    /// in the Recycle Bin, where an item is stored, since names can repeat there). Rows that
    /// disappeared drop out.
    pub fn remap_by<'a, T, K: Hash + Eq>(
        &mut self,
        old: &'a [T],
        new: &'a [T],
        key: impl Fn(&'a T) -> K,
    ) {
        if self.selected.is_empty() && self.cursor.is_none() {
            return;
        }
        let position: HashMap<K, usize> =
            new.iter().enumerate().map(|(i, e)| (key(e), i)).collect();
        let find = |row: usize| old.get(row).and_then(|e| position.get(&key(e)).copied());
        self.selected = self.selected.iter().filter_map(|&r| find(r)).collect();
        self.cursor = self.cursor.and_then(find);
        self.anchor = self.anchor.and_then(find).or(self.cursor);
    }

    /// Selects the row named `name` (case-insensitive), if present: used to highlight the folder
    /// just left after going up.
    pub fn select_named(&mut self, entries: &[Entry], name: &str) -> Option<usize> {
        let wanted = name.to_lowercase();
        let row = entries.iter().position(|e| {
            e.is_top_level()
                && e.has_exact_name()
                && (e.name == name || e.name.to_lowercase() == wanted)
        })?;
        self.click(row);
        Some(row)
    }

    /// Selects every row whose real name is among `names` (as [`paths::part`] gives them, so
    /// letter case is ignored, as Windows does), with the cursor and anchor on the first: used to
    /// select pasted items. Returns that first row; `None` (and the selection left as it was) if
    /// none of them is listed.
    pub fn select_real_names(
        &mut self,
        entries: &[Entry],
        names: &HashSet<OsString>,
    ) -> Option<usize> {
        let found: BTreeSet<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.is_top_level() && names.contains(&paths::part(&e.real_name())))
            .map(|(i, _)| i)
            .collect();
        let first = *found.first()?;
        self.selected = found;
        self.cursor = Some(first);
        self.anchor = Some(first);
        Some(first)
    }
}

/// A click held back while the button is down on a selected item ([`Selection::press`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Release {
    /// Select just this row.
    Click(usize),
    /// Take this row out of the selection (Ctrl was held).
    Toggle(usize),
}

/// The rows between `a` and `b`, both included, whichever is larger.
fn range(a: usize, b: usize) -> std::ops::RangeInclusive<usize> {
    a.min(b)..=a.max(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    fn rows(s: &Selection) -> Vec<usize> {
        s.rows().collect()
    }

    /// What a box over the rows `touched` hits, dragged down or up.
    fn boxed(touched: std::ops::RangeInclusive<usize>, downward: bool) -> Option<Hit> {
        let (first, last) = (*touched.start(), *touched.end());
        let (anchor, cursor) = if downward {
            (first, last)
        } else {
            (last, first)
        };
        Some(Hit {
            items: touched.collect(),
            anchor,
            cursor,
        })
    }

    #[test]
    fn a_plain_box_replaces_the_selection_with_its_rows() {
        let mut before = Selection::new();
        before.click(7);
        let s = before.with_box(boxed(2..=4, true), BoxMode::Replace);
        assert_eq!(rows(&s), vec![2, 3, 4]);
        // Dragged down: the cursor follows the moving corner, the anchor stays at the start.
        assert_eq!(s.cursor(), Some(4));
        let mut extended = s.clone();
        extended.shift_click(6);
        assert_eq!(rows(&extended), vec![2, 3, 4, 5, 6]);
        // Dragged up: the other way round.
        let up = before.with_box(boxed(2..=4, false), BoxMode::Replace);
        assert_eq!(up.cursor(), Some(2));
        // Touching nothing: nothing selected, the cursor left where it was.
        let none = before.with_box(None, BoxMode::Replace);
        assert_eq!(rows(&none), Vec::<usize>::new());
        assert_eq!(none.cursor(), Some(7));
    }

    #[test]
    fn a_ctrl_box_toggles_its_rows_and_a_shift_box_adds_them() {
        let mut before = Selection::new();
        before.click(1);
        before.ctrl_click(3);
        let toggled = before.with_box(boxed(2..=4, true), BoxMode::Toggle);
        assert_eq!(rows(&toggled), vec![1, 2, 4]);
        let added = before.with_box(boxed(2..=4, true), BoxMode::Add);
        assert_eq!(rows(&added), vec![1, 2, 3, 4]);
        // Touching nothing leaves the selection as it was.
        assert_eq!(before.with_box(None, BoxMode::Toggle), before);
        // The box shrinking back gives rows back as they were (worked out from `before` each time).
        let shrunk = before.with_box(boxed(2..=2, true), BoxMode::Toggle);
        assert_eq!(rows(&shrunk), vec![1, 2, 3]);
    }

    #[test]
    fn remap_by_follows_each_rows_identity_even_with_repeated_names() {
        // Two "a.txt" told apart by where they're kept.
        let old = [("a.txt", 1), ("a.txt", 2), ("b.txt", 3)];
        let new = [("b.txt", 3), ("a.txt", 2), ("a.txt", 1)];
        let mut s = Selection::new();
        s.click(1);
        s.ctrl_click(2);
        s.remap_by(&old, &new, |row| row.1);
        assert_eq!(rows(&s), vec![0, 1]);
        assert_eq!(s.cursor(), Some(0));
        // Gone rows drop out.
        s.remap_by(&new, &[("a.txt", 2)], |row| row.1);
        assert_eq!(rows(&s), vec![0]);
        assert_eq!(s.cursor(), None);
    }

    #[test]
    fn click_ctrl_click_and_shift_click() {
        let mut s = Selection::new();
        s.click(3);
        assert_eq!(rows(&s), [3]);
        s.ctrl_click(5);
        assert_eq!(rows(&s), [3, 5]);
        s.ctrl_click(3);
        assert_eq!(rows(&s), [5]);
        // Anchor is now 3 (the last plain/ctrl click), so Shift+click 1 selects 1..=3.
        s.shift_click(1);
        assert_eq!(rows(&s), [1, 2, 3]);
        // Shift again from the same anchor replaces the range.
        s.shift_click(6);
        assert_eq!(rows(&s), [3, 4, 5, 6]);
        assert_eq!(s.cursor(), Some(6));
    }

    #[test]
    fn ctrl_shift_click_adds_a_range() {
        let mut s = Selection::new();
        s.click(0);
        s.ctrl_click(5);
        s.ctrl_shift_click(7);
        assert_eq!(rows(&s), [0, 5, 6, 7]);
    }

    #[test]
    fn pressing_a_selected_item_keeps_the_selection_until_release() {
        let mut s = Selection::new();
        s.click(1);
        s.ctrl_click(3);
        // A plain press on a selected item: still both, so both can be dragged.
        let held = s.press(3, false, false);
        assert_eq!(held, Some(Release::Click(3)));
        assert_eq!(rows(&s), [1, 3]);
        assert_eq!(s.cursor(), Some(3));
        // Let go without a drag: just that one.
        if let Some(held) = held {
            s.release(held);
        }
        assert_eq!(rows(&s), [3]);
        // Ctrl+press on a selected item: taken out only on release.
        s.ctrl_click(5);
        let held = s.press(5, true, false);
        assert_eq!(held, Some(Release::Toggle(5)));
        assert_eq!(rows(&s), [3, 5]);
        if let Some(held) = held {
            s.release(held);
        }
        assert_eq!(rows(&s), [3]);
        // Pressing an item that isn't selected acts at once.
        assert_eq!(s.press(0, false, false), None);
        assert_eq!(rows(&s), [0]);
        assert_eq!(s.press(2, true, false), None);
        assert_eq!(rows(&s), [0, 2]);
        // Shift always acts at once, selected or not.
        assert_eq!(s.press(2, false, true), None);
        assert_eq!(rows(&s), [2]);
    }

    #[test]
    fn keyboard_moves_and_shift_extends() {
        let mut s = Selection::new();
        assert_eq!(s.target(1, 10), Some(0));
        s.move_to(0, false);
        let down = s.target(1, 10).unwrap_or_default();
        s.move_to(down, true);
        let down = s.target(1, 10).unwrap_or_default();
        s.move_to(down, true);
        assert_eq!(rows(&s), [0, 1, 2]);
        s.move_to(s.target(-1, 10).unwrap_or_default(), false);
        assert_eq!(rows(&s), [1]);
        // Clamped at both ends.
        assert_eq!(s.target(-100, 10), Some(0));
        assert_eq!(s.target(100, 10), Some(9));
        assert_eq!(s.target(1, 0), None);
    }

    #[test]
    fn after_removing_picks_what_slides_into_place() {
        let mut s = Selection::new();
        assert_eq!(s.after_removing(5), None);
        // One row in the middle: the next one.
        s.click(2);
        assert_eq!(s.after_removing(5), Some(3));
        // Rows 1 and 3: row 2 sits between them, left over.
        s.click(1);
        s.ctrl_click(3);
        assert_eq!(s.after_removing(5), Some(2));
        // A run up to the end: the row above it.
        s.click(3);
        s.shift_click(4);
        assert_eq!(s.after_removing(5), Some(2));
        // Everything: nothing is left.
        s.select_all(5);
        assert_eq!(s.after_removing(5), None);
        // The last row of one.
        s.click(0);
        assert_eq!(s.after_removing(1), None);
    }

    #[test]
    fn select_all_and_clear() {
        let mut s = Selection::new();
        s.select_all(4);
        assert_eq!(s.count(), 4);
        assert_eq!(s.cursor(), Some(0));
        s.clear();
        assert_eq!(s.count(), 0);
        assert_eq!(s.cursor(), None);
        s.select_all(0);
        assert_eq!(s.cursor(), None);
    }

    #[test]
    fn selection_follows_names_through_a_resort() {
        let old = vec![
            Entry::file("a", 1),
            Entry::file("b", 2),
            Entry::file("c", 3),
        ];
        let new = vec![
            Entry::file("c", 3),
            Entry::file("b", 2),
            Entry::file("d", 4),
        ];
        let mut s = Selection::new();
        s.click(0); // a: gone after the refresh
        s.ctrl_click(2); // c: moves to row 0
        s.remap(&old, &new);
        assert_eq!(rows(&s), [0]);
        assert_eq!(s.cursor(), Some(0));
    }

    /// A selected item whose real name isn't valid Unicode stays selected through a refresh
    /// that reorders it and its lookalike "a\u{FFFD}" (shown the same way); it never turns into
    /// the lookalike, and going up never picks the odd one by its shown name.
    #[cfg(windows)]
    #[test]
    fn selection_never_moves_to_a_lookalike() {
        use std::os::windows::ffi::OsStringExt;
        let odd = std::ffi::OsString::from_wide(&[u16::from(b'a'), 0xD800]);
        let odd_entry = Entry::file("", 1).with_os_name(odd);
        let lookalike = Entry::file("a\u{FFFD}", 2);
        let old = vec![odd_entry.clone(), lookalike.clone()];
        let new = vec![lookalike, odd_entry];
        let mut s = Selection::new();
        s.click(0);
        s.remap(&old, &new);
        assert_eq!(rows(&s), [1]);
        assert_eq!(new[1].size, 1);
        assert_eq!(s.select_named(&old, "a\u{FFFD}"), Some(1));
    }

    #[test]
    fn select_named_finds_the_folder_left() {
        let entries = vec![Entry::dir("Docs"), Entry::dir("Music")];
        let mut s = Selection::new();
        assert_eq!(s.select_named(&entries, "music"), Some(1));
        assert_eq!(rows(&s), [1]);
        assert_eq!(s.select_named(&entries, "nope"), None);
    }

    #[test]
    fn pasted_items_are_selected_by_real_name() {
        let entries = vec![
            Entry::file("a.txt", 1),
            Entry::file("a - Copy.txt", 1),
            Entry::dir("Docs"),
            Entry::file("b.txt", 1),
        ];
        let names: HashSet<OsString> = ["A - COPY.TXT", "b.txt", "gone.txt"]
            .into_iter()
            .map(|n| paths::part(OsStr::new(n)))
            .collect();
        let mut s = Selection::new();
        s.click(2);
        assert_eq!(s.select_real_names(&entries, &names), Some(1));
        assert_eq!(rows(&s), [1, 3]);
        assert_eq!(s.cursor(), Some(1));
        let none: HashSet<OsString> = HashSet::from([paths::part(OsStr::new("x"))]);
        assert_eq!(s.select_real_names(&entries, &none), None);
        assert_eq!(rows(&s), [1, 3]);
    }
}
