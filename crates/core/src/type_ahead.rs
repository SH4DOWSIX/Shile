//! Type-ahead (Phase 1 task 12): typing letters while the file list has the keyboard jumps to the
//! first item whose name starts with them, as in Explorer.
//!
//! - Letters typed in quick succession build up one search ("rep" finds "Report.pdf"); after a
//!   short pause ([`PAUSE`]) the next letter starts a new search.
//! - Pressing the same letter again and again steps through the items starting with it.
//! - The search starts at the focused item and wraps around the end of the list.
//! - A space only counts once a search has started (a lone space does nothing).
//!
//! Time is passed in by the caller, so the rules are tested without waiting.

use std::time::{Duration, Instant};

use crate::entry::Entry;

/// How long a pause ends a search, about what Explorer allows.
pub const PAUSE: Duration = Duration::from_millis(1000);

/// The letters typed so far and when the last one came.
#[derive(Clone, Debug, Default)]
pub struct TypeAhead {
    typed: String,
    last: Option<Instant>,
}

impl TypeAhead {
    /// No search under way.
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets the letters typed (another folder was opened, say).
    pub fn reset(&mut self) {
        self.typed.clear();
        self.last = None;
    }

    /// The letters typed so far in the current search.
    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// Whether a search is under way at `now`: letters were typed and the pause that ends a
    /// search hasn't passed. A space then belongs to the search (Space alone opens Quick Look).
    pub fn under_way(&self, now: Instant) -> bool {
        !self.typed.is_empty()
            && self
                .last
                .is_some_and(|last| now.saturating_duration_since(last) < PAUSE)
    }

    /// Handles one typed character at `now` and returns the row to jump to, if any. `cursor` is
    /// the focused row. When nothing matches, the cursor should stay where it is.
    pub fn key(
        &mut self,
        ch: char,
        now: Instant,
        entries: &[Entry],
        cursor: Option<usize>,
    ) -> Option<usize> {
        if ch.is_control() {
            return None;
        }
        let paused = self
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= PAUSE);
        if paused {
            self.typed.clear();
        }
        if ch == ' ' && self.typed.is_empty() {
            return None;
        }
        self.last = Some(now);
        self.typed.extend(ch.to_lowercase());

        let len = entries.len();
        if len == 0 {
            return None;
        }
        // The same letter over and over: step to the next item starting with it.
        let mut chars = self.typed.chars();
        let first = chars.next()?;
        let repeated = self.typed.chars().count() > 1 && chars.all(|c| c == first);
        let (prefix, start) = if repeated {
            let mut one = String::new();
            one.push(first);
            (one, cursor.map_or(0, |c| c + 1))
        } else {
            // Start at the focused item, so a longer search can stay on it.
            (self.typed.clone(), cursor.unwrap_or(0))
        };
        (0..len)
            .map(|offset| (start + offset) % len)
            .find(|&row| starts_with_ignoring_case(&entries[row].name, &prefix))
    }
}

/// Whether `name` starts with `prefix` (already lowercase), ignoring case.
fn starts_with_ignoring_case(name: &str, prefix: &str) -> bool {
    let mut name = name.chars().flat_map(char::to_lowercase);
    prefix.chars().all(|p| name.next() == Some(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(names: &[&str]) -> Vec<Entry> {
        names.iter().map(|n| Entry::file(*n, 1)).collect()
    }

    /// Types `text` with `gap` between keys, moving the cursor as the view would.
    fn type_text(
        ta: &mut TypeAhead,
        text: &str,
        start: Instant,
        gap: Duration,
        list: &[Entry],
        cursor: &mut Option<usize>,
    ) -> Instant {
        let mut now = start;
        for ch in text.chars() {
            if let Some(row) = ta.key(ch, now, list, *cursor) {
                *cursor = Some(row);
            }
            now += gap;
        }
        now
    }

    const QUICK: Duration = Duration::from_millis(100);

    #[test]
    fn a_search_is_under_way_until_the_pause() {
        let list = entries(&["my file.txt", "notes.txt"]);
        let mut ta = TypeAhead::new();
        let start = Instant::now();
        assert!(!ta.under_way(start));
        // A lone space starts nothing.
        ta.key(' ', start, &list, None);
        assert!(!ta.under_way(start));
        ta.key('m', start, &list, None);
        assert!(ta.under_way(start + QUICK));
        assert!(!ta.under_way(start + PAUSE));
        ta.reset();
        assert!(!ta.under_way(start));
    }

    #[test]
    fn letters_build_up_one_search() {
        let list = entries(&["apple", "Report 2023.pdf", "report.txt", "Reports", "zebra"]);
        let mut ta = TypeAhead::new();
        let mut cursor = None;
        type_text(&mut ta, "rep", Instant::now(), QUICK, &list, &mut cursor);
        assert_eq!(cursor, Some(1));
        assert_eq!(ta.typed(), "rep");
        // Adding letters stays on the item while it still matches, then moves on.
        let mut cursor = None;
        type_text(
            &mut ta,
            "REPORTS",
            Instant::now() + PAUSE * 5,
            QUICK,
            &list,
            &mut cursor,
        );
        assert_eq!(cursor, Some(3));
    }

    #[test]
    fn a_pause_starts_a_new_search() {
        let list = entries(&["apple", "banana", "zebra"]);
        let mut ta = TypeAhead::new();
        let mut cursor = None;
        let now = type_text(&mut ta, "b", Instant::now(), QUICK, &list, &mut cursor);
        assert_eq!(cursor, Some(1));
        // "z" right away would search "bz" (nothing): the cursor stays.
        let mut quick = ta.clone();
        let mut stays = cursor;
        type_text(&mut quick, "z", now, QUICK, &list, &mut stays);
        assert_eq!(stays, Some(1));
        // After a pause, "z" is a fresh search.
        type_text(&mut ta, "z", now + PAUSE, QUICK, &list, &mut cursor);
        assert_eq!(cursor, Some(2));
        assert_eq!(ta.typed(), "z");
    }

    #[test]
    fn same_letter_steps_through_and_wraps() {
        let list = entries(&["a1", "b1", "b2", "c1", "b3"]);
        let mut ta = TypeAhead::new();
        let mut cursor = None;
        type_text(&mut ta, "b", Instant::now(), QUICK, &list, &mut cursor);
        assert_eq!(cursor, Some(1));
        let now = Instant::now() + PAUSE * 2;
        type_text(&mut ta, "bb", now, QUICK, &list, &mut cursor);
        // "b" again (fresh, from row 1 inclusive) stays on b1, then the repeat moves to b2.
        assert_eq!(cursor, Some(2));
        type_text(&mut ta, "b", now + QUICK * 2, QUICK, &list, &mut cursor);
        assert_eq!(cursor, Some(4));
        type_text(&mut ta, "b", now + QUICK * 3, QUICK, &list, &mut cursor);
        assert_eq!(cursor, Some(1), "wraps around");
    }

    #[test]
    fn search_starts_at_the_cursor_and_wraps() {
        let list = entries(&["cat", "dog", "cow"]);
        let mut ta = TypeAhead::new();
        let mut cursor = Some(1);
        type_text(&mut ta, "c", Instant::now(), QUICK, &list, &mut cursor);
        assert_eq!(cursor, Some(2));
        let mut cursor = Some(2);
        ta.reset();
        type_text(&mut ta, "ca", Instant::now(), QUICK, &list, &mut cursor);
        assert_eq!(cursor, Some(0));
    }

    #[test]
    fn spaces_count_only_inside_a_search() {
        let list = entries(&["my file", "myfile"]);
        let mut ta = TypeAhead::new();
        assert_eq!(ta.key(' ', Instant::now(), &list, None), None);
        assert_eq!(ta.typed(), "");
        let mut cursor = Some(1);
        type_text(&mut ta, "my ", Instant::now(), QUICK, &list, &mut cursor);
        assert_eq!(cursor, Some(0));
    }

    #[test]
    fn no_match_and_empty_lists_do_nothing() {
        let mut ta = TypeAhead::new();
        assert_eq!(ta.key('x', Instant::now(), &entries(&["a"]), Some(0)), None);
        assert_eq!(ta.key('x', Instant::now(), &[], None), None);
        assert_eq!(
            ta.key('\u{8}', Instant::now(), &entries(&["a"]), None),
            None
        );
    }

    #[test]
    fn unicode_names() {
        let list = entries(&["apple", "Éclair", "Ölfarbe"]);
        let mut ta = TypeAhead::new();
        assert_eq!(ta.key('é', Instant::now(), &list, None), Some(1));
        ta.reset();
        assert_eq!(ta.key('Ö', Instant::now(), &list, None), Some(2));
    }
}
