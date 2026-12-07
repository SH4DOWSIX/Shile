//! The column (Miller) view's rules (Phase 4 task 10): which folders show as columns beside the
//! folder shown, which item each one marks, and the listings those columns hold.
//!
//! The folder shown is the live column, with all the list's features; the columns at its left
//! are the folders above it (from the drive or share root down, each marking the folder on the
//! way), and a column at its right shows what's inside the folder under the cursor. Those side
//! columns only look: their listings are kept here, sorted each in its own folder's order, with
//! the show switches applied when they're drawn. A computer (`\\server`) is never a column: its
//! list of shares is read differently, and a share's root is as far up as a trail goes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::Entry;
use crate::navigation::Location;
use crate::sort::SortOrder;
use crate::visibility::Visibility;

/// The folders above `folder`, the top one first, as far up as a drive's or share's root (never
/// a computer).
pub fn trail(folder: &Location) -> Vec<Location> {
    let mut above = Vec::new();
    let mut at = folder.parent();
    while let Some(location) = at {
        if location.is_server() {
            break;
        }
        at = location.parent();
        above.push(location);
    }
    above.reverse();
    above
}

/// The name column `k` of `trail` marks: the next folder down the path (the folder shown, for
/// the last one).
pub fn marked_name(trail: &[Location], folder: &Location, k: usize) -> Option<String> {
    trail.get(k + 1).unwrap_or(folder).name_in_parent()
}

/// Where the item named `name` is in `entries` (letter case aside, as Windows names are).
pub fn find(entries: &[Entry], name: &str) -> Option<usize> {
    let name = name.to_lowercase();
    entries.iter().position(|e| e.name.to_lowercase() == name)
}

/// What a side column holds, ready to draw.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    /// Being read for the first time.
    Loading,
    /// Its items, in order, the show switches applied.
    Ready(Arc<[Entry]>),
    /// It couldn't be read, and why.
    Failed(String),
}

/// One folder's listing, kept for a column.
#[derive(Debug)]
struct Slot {
    path: PathBuf,
    /// `None` until the first listing arrives.
    listing: Option<Result<Arc<[Entry]>, String>>,
    /// Which listing is awaited: an older one arriving is ignored.
    ticket: u64,
    /// Read it again (F5, or Shile changed something in it); what's there shows meanwhile.
    stale: bool,
    /// The items left after the show switches, worked out once for the switches in use.
    visible: Option<(Visibility, Arc<[Entry]>)>,
}

/// The side columns' listings, by folder (letter case aside).
#[derive(Debug, Default)]
pub struct Listings {
    slots: HashMap<String, Slot>,
    tickets: u64,
}

fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

impl Listings {
    /// Keeps only the listings of `paths` (the columns showing now) and says which of them to
    /// read, each with the ticket its listing must come back with: those never read, and those
    /// marked stale.
    pub fn keep_only(&mut self, paths: &[PathBuf]) -> Vec<(PathBuf, u64)> {
        let wanted: HashMap<String, &PathBuf> = paths.iter().map(|p| (key(p), p)).collect();
        self.slots.retain(|k, _| wanted.contains_key(k));
        let mut to_read = Vec::new();
        for (k, path) in wanted {
            let slot = self.slots.entry(k).or_insert_with(|| Slot {
                path: path.clone(),
                listing: None,
                ticket: 0,
                stale: true,
                visible: None,
            });
            if slot.stale {
                self.tickets += 1;
                slot.ticket = self.tickets;
                slot.stale = false;
                to_read.push((slot.path.clone(), slot.ticket));
            }
        }
        to_read.sort();
        to_read
    }

    /// A listing of `path` arrived: kept, sorted in `order`, if it's the one awaited. Returns
    /// whether it was.
    pub fn arrived(
        &mut self,
        path: &Path,
        ticket: u64,
        result: Result<Vec<Entry>, String>,
        order: SortOrder,
    ) -> bool {
        let Some(slot) = self.slots.get_mut(&key(path)) else {
            return false;
        };
        if slot.ticket != ticket {
            return false;
        }
        slot.listing = Some(result.map(|mut entries| {
            order.sort(&mut entries);
            entries.into()
        }));
        slot.visible = None;
        true
    }

    /// Keeps a listing already in hand (sorted): the folder just left, which becomes a side
    /// column. Not kept if a column doesn't want it at the next [`Self::keep_only`].
    pub fn seed(&mut self, path: &Path, entries: Arc<[Entry]>) {
        self.tickets += 1;
        self.slots.insert(
            key(path),
            Slot {
                path: path.to_path_buf(),
                listing: Some(Ok(entries)),
                ticket: self.tickets,
                stale: false,
                visible: None,
            },
        );
    }

    /// Reads `path` again at the next [`Self::keep_only`], if a column shows it.
    pub fn mark_stale(&mut self, path: &Path) {
        if let Some(slot) = self.slots.get_mut(&key(path)) {
            slot.stale = true;
        }
    }

    /// Reads every column again at the next [`Self::keep_only`] (F5).
    pub fn mark_all_stale(&mut self) {
        for slot in self.slots.values_mut() {
            slot.stale = true;
        }
    }

    /// Forgets everything (another layout).
    pub fn clear(&mut self) {
        self.slots.clear();
    }

    /// What the column for `path` shows with the switches `visibility`.
    pub fn shown(&mut self, path: &Path, visibility: Visibility) -> Shown {
        let Some(slot) = self.slots.get_mut(&key(path)) else {
            return Shown::Loading;
        };
        let entries = match &slot.listing {
            None => return Shown::Loading,
            Some(Err(reason)) => return Shown::Failed(reason.clone()),
            Some(Ok(entries)) => entries,
        };
        match &slot.visible {
            Some((made_for, visible)) if made_for.same_items_as(&visibility) => {
                Shown::Ready(visible.clone())
            }
            _ => {
                let (visible, _) = visibility.apply(entries);
                slot.visible = Some((visibility, visible.clone()));
                Shown::Ready(visible)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sort::SortKey;

    fn at(text: &str) -> Location {
        Location::parse(text, None).unwrap()
    }

    fn names(shown: &Shown) -> Vec<&str> {
        match shown {
            Shown::Ready(entries) => entries.iter().map(|e| e.name.as_str()).collect(),
            other => panic!("not ready: {other:?}"),
        }
    }

    #[test]
    fn the_trail_runs_from_the_root_down_to_the_folder_above() {
        let trail = trail(&at(r"C:\Users\me\Documents"));
        let paths: Vec<String> = trail.iter().map(ToString::to_string).collect();
        assert_eq!(paths, [r"C:\", r"C:\Users", r"C:\Users\me"]);
        assert!(super::trail(&at(r"C:\")).is_empty());
    }

    #[test]
    fn a_trail_stops_at_a_share_never_reaching_the_computer() {
        let trail = trail(&at(r"\\nas\media\films"));
        let paths: Vec<String> = trail.iter().map(ToString::to_string).collect();
        assert_eq!(paths, [r"\\nas\media"]);
        assert!(super::trail(&at(r"\\nas\media")).is_empty());
    }

    #[test]
    fn each_column_marks_the_next_folder_down() {
        let folder = at(r"C:\Users\me");
        let trail = trail(&folder);
        assert_eq!(marked_name(&trail, &folder, 0).as_deref(), Some("Users"));
        assert_eq!(marked_name(&trail, &folder, 1).as_deref(), Some("me"));
        let entries = [Entry::dir("Public"), Entry::dir("Me")];
        assert_eq!(find(&entries, "me"), Some(1));
        assert_eq!(find(&entries, "nobody"), None);
    }

    #[test]
    fn listings_are_read_once_and_dropped_when_no_column_shows_them() {
        let mut listings = Listings::default();
        let (a, b) = (PathBuf::from(r"C:\a"), PathBuf::from(r"C:\b"));
        let to_read = listings.keep_only(&[a.clone(), b.clone()]);
        assert_eq!(to_read.len(), 2);
        // Asked again: nothing new to read.
        assert!(listings.keep_only(&[a.clone(), b.clone()]).is_empty());
        assert_eq!(listings.shown(&a, Visibility::default()), Shown::Loading);
        // B no longer shows: its listing is forgotten, and arrives for nobody.
        listings.keep_only(std::slice::from_ref(&a));
        let b_ticket = to_read.iter().find(|(p, _)| *p == b).unwrap().1;
        assert!(!listings.arrived(&b, b_ticket, Ok(vec![]), SortOrder::default()));
    }

    #[test]
    fn a_listing_arrives_sorted_and_an_old_one_is_ignored() {
        let mut listings = Listings::default();
        let a = PathBuf::from(r"C:\a");
        let first = listings.keep_only(std::slice::from_ref(&a))[0].1;
        listings.mark_stale(&a);
        let second = listings.keep_only(std::slice::from_ref(&a))[0].1;
        assert!(!listings.arrived(&a, first, Ok(vec![]), SortOrder::default()));
        let items = vec![
            Entry::file("b.txt", 1),
            Entry::dir("z"),
            Entry::file("a.txt", 1),
        ];
        assert!(listings.arrived(&a, second, Ok(items), SortOrder::default()));
        assert_eq!(
            names(&listings.shown(&a, Visibility::default())),
            ["z", "a.txt", "b.txt"]
        );
        // Sorted by size, largest first, folders still first.
        listings.mark_stale(&a);
        let third = listings.keep_only(std::slice::from_ref(&a))[0].1;
        let items = vec![Entry::file("small", 1), Entry::file("big", 9)];
        let by_size = SortOrder::new(SortKey::Size, true);
        assert!(listings.arrived(&a, third, Ok(items), by_size));
        assert_eq!(
            names(&listings.shown(&a, Visibility::default())),
            ["big", "small"]
        );
    }

    #[test]
    fn a_stale_listing_keeps_showing_until_the_new_one_arrives() {
        let mut listings = Listings::default();
        let a = PathBuf::from(r"C:\a");
        listings.seed(&a, vec![Entry::file("old.txt", 1)].into());
        assert!(listings.keep_only(std::slice::from_ref(&a)).is_empty());
        listings.mark_all_stale();
        let ticket = listings.keep_only(std::slice::from_ref(&a))[0].1;
        assert_eq!(
            names(&listings.shown(&a, Visibility::default())),
            ["old.txt"]
        );
        listings.arrived(
            &a,
            ticket,
            Ok(vec![Entry::file("new.txt", 1)]),
            SortOrder::default(),
        );
        assert_eq!(
            names(&listings.shown(&a, Visibility::default())),
            ["new.txt"]
        );
    }

    #[test]
    fn a_failure_says_why_and_hidden_items_follow_the_switches() {
        let mut listings = Listings::default();
        let (a, b) = (PathBuf::from(r"C:\a"), PathBuf::from(r"C:\b"));
        let tickets = listings.keep_only(&[a.clone(), b.clone()]);
        let ticket_of = |p: &PathBuf| tickets.iter().find(|(q, _)| q == p).unwrap().1;
        listings.arrived(
            &a,
            ticket_of(&a),
            Err("Access is denied.".into()),
            SortOrder::default(),
        );
        assert_eq!(
            listings.shown(&a, Visibility::default()),
            Shown::Failed("Access is denied.".into())
        );
        let mut hidden = Entry::file("secret", 1);
        hidden.attributes.hidden = true;
        let items = vec![hidden, Entry::file("plain", 1)];
        listings.arrived(&b, ticket_of(&b), Ok(items), SortOrder::default());
        assert_eq!(names(&listings.shown(&b, Visibility::default())), ["plain"]);
        let all = Visibility {
            hidden: true,
            ..Visibility::default()
        };
        assert_eq!(names(&listings.shown(&b, all)), ["plain", "secret"]);
    }
}
