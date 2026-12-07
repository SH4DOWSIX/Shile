//! What the user opens (Phase 5 task 7): the files opened and the folders visited in Shile, each
//! with a weight, so a search can put the copy actually used first ([`super::order`]).
//!
//! Each opening adds 1 to the item's weight, and weights fade: after [`HALF_LIFE`] half is left.
//! So something opened every day stays well above something opened once, and what hasn't been
//! opened for a few months drops out by itself ([`FORGET_BELOW`]). Going in and out of a folder
//! is one visit: openings within [`SAME_VISIT`] of the last counted one add nothing. At most
//! [`MAX_ITEMS`] are kept; the lightest go first.
//!
//! Kept in `%APPDATA%\Shile\opened.json`, apart from the settings (it holds paths on this PC), by
//! the shared safe file store ([`crate::json_store`]). Settings ▸ Search turns it off and clears
//! it. Reading is forgiving: an unusable item is dropped on its own. Nothing here touches the
//! files themselves, and an item that's gone simply matches nothing.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::json_store::{Document, JsonStore};
use crate::lenient::{lenient, lenient_list};

/// The file format version, written into every file so future versions can migrate.
pub const VERSION: u32 = 1;
/// How long until half of a weight is left.
pub const HALF_LIFE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Openings this soon after the last counted one are the same visit.
pub const SAME_VISIT: Duration = Duration::from_secs(5 * 60);
/// An item lighter than this is forgotten (one opening gets there after 100 days).
pub const FORGET_BELOW: f64 = 0.1;
/// The most items remembered.
pub const MAX_ITEMS: usize = 500;
/// No weight grows past this (nor is a bigger one believed when read).
const MAX_WEIGHT: f64 = 10_000.;

/// The file at one location. Shared between threads (`Send + Sync`).
pub type OpenedStore = JsonStore<Opened>;

/// One file or folder opened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Item {
    /// Its full path.
    path: String,
    /// Its weight when it was last counted.
    weight: f64,
    /// When that was, in seconds since 1970.
    at: u64,
}

impl Item {
    /// Its weight at `now`. A time still to come (the clock was set back) counts as now.
    fn weight_at(&self, now: u64) -> f64 {
        let age = now.saturating_sub(self.at) as f64;
        self.weight * (-age / HALF_LIFE.as_secs_f64()).exp2()
    }

    fn usable(&self) -> bool {
        !self.path.is_empty() && self.weight > 0. && self.weight <= MAX_WEIGHT
    }
}

/// The files and folders opened, with their weights.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "Stored")]
pub struct Opened {
    version: u32,
    items: Vec<Item>,
    /// Values this version doesn't know (written by a newer Shile), kept and written back.
    #[serde(flatten)]
    unknown: serde_json::Map<String, serde_json::Value>,
}

impl Default for Opened {
    fn default() -> Self {
        Self {
            version: VERSION,
            items: Vec::new(),
            unknown: serde_json::Map::new(),
        }
    }
}

impl Document for Opened {
    const NAME: &'static str = "opened";

    fn before_saving(&mut self) {
        self.version = self.version.max(VERSION);
    }
}

impl Opened {
    /// The item at `path` (a full path) was opened at `now` (seconds since 1970).
    pub fn open(&mut self, path: &str, now: u64) {
        let key = path.to_lowercase();
        let before = self
            .items
            .iter()
            .position(|item| item.path.to_lowercase() == key)
            .map(|at| self.items.remove(at));
        let item = match before {
            // The same visit still.
            Some(item) if item.at <= now && now - item.at < SAME_VISIT.as_secs() => item,
            before => Item {
                path: path.to_owned(),
                weight: (before.map_or(0., |item| item.weight_at(now)) + 1.).min(MAX_WEIGHT),
                at: now,
            },
        };
        self.items.retain(|i| i.weight_at(now) >= FORGET_BELOW);
        if self.items.len() >= MAX_ITEMS {
            self.items
                .sort_by(|a, b| b.weight_at(now).total_cmp(&a.weight_at(now)));
            self.items.truncate(MAX_ITEMS - 1);
        }
        self.items.push(item);
    }

    /// Every item still remembered at `now`, with its weight then.
    pub fn weights(&self, now: u64) -> impl Iterator<Item = (&str, f64)> {
        self.items
            .iter()
            .map(move |item| (item.path.as_str(), item.weight_at(now)))
            .filter(|(_, weight)| *weight >= FORGET_BELOW)
    }

    /// Forgets everything.
    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// How many items are remembered.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether nothing is remembered.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// The file as read, before unusable items and repeats are dropped.
#[derive(Deserialize)]
#[serde(default)]
struct Stored {
    #[serde(deserialize_with = "lenient")]
    version: u32,
    #[serde(deserialize_with = "lenient_list")]
    items: Vec<Item>,
    #[serde(flatten)]
    unknown: serde_json::Map<String, serde_json::Value>,
}

impl Default for Stored {
    fn default() -> Self {
        let empty = Opened::default();
        Self {
            version: empty.version,
            items: empty.items,
            unknown: empty.unknown,
        }
    }
}

impl From<Stored> for Opened {
    /// Keeps usable items only, the first of each path, at most [`MAX_ITEMS`].
    fn from(stored: Stored) -> Self {
        let mut seen = std::collections::HashSet::new();
        let mut items = stored.items;
        items.retain(|item| item.usable() && seen.insert(item.path.to_lowercase()));
        items.truncate(MAX_ITEMS);
        Self {
            version: stored.version.max(VERSION),
            items,
            unknown: stored.unknown,
        }
    }
}

/// The store for `opened.json` in Shile's folder, if Windows says where that is.
pub fn default_store() -> Option<OpenedStore> {
    crate::data_folder::app_data_dir().map(OpenedStore::in_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 60 * 60;
    const NOW: u64 = 1_800_000_000;

    fn weight(opened: &Opened, path: &str, now: u64) -> Option<f64> {
        opened.weights(now).find(|(p, _)| *p == path).map(|w| w.1)
    }

    fn close(a: Option<f64>, b: f64) -> bool {
        a.is_some_and(|a| (a - b).abs() < 1e-6)
    }

    #[test]
    fn openings_add_up_and_fade() {
        let mut opened = Opened::default();
        opened.open(r"C:\a.txt", NOW);
        assert!(close(weight(&opened, r"C:\a.txt", NOW), 1.));
        assert!(close(weight(&opened, r"C:\a.txt", NOW + 30 * DAY), 0.5));
        // Another letter case is the same file; the newest spelling is kept.
        opened.open(r"c:\A.TXT", NOW + 30 * DAY);
        assert_eq!(opened.len(), 1);
        assert!(close(weight(&opened, r"c:\A.TXT", NOW + 30 * DAY), 1.5));
    }

    #[test]
    fn often_beats_once_lately_and_old_habits_fade_out() {
        let mut opened = Opened::default();
        for day in 0..5 {
            opened.open("often", NOW + day * DAY);
        }
        opened.open("once", NOW + 6 * DAY);
        let at = NOW + 6 * DAY;
        assert!(weight(&opened, "often", at) > weight(&opened, "once", at));
        assert_eq!(opened.weights(NOW + 400 * DAY).count(), 0);
        // Forgotten for good at the next opening.
        opened.open("new", NOW + 400 * DAY);
        assert_eq!(opened.len(), 1);
    }

    #[test]
    fn in_and_out_again_is_one_visit() {
        let mut opened = Opened::default();
        opened.open("folder", NOW);
        opened.open("folder", NOW + 60);
        opened.open("folder", NOW + 200);
        assert!(close(weight(&opened, "folder", NOW), 1.));
        opened.open("folder", NOW + 600);
        assert!(weight(&opened, "folder", NOW + 600).is_some_and(|w| w > 1.9));
    }

    #[test]
    fn a_clock_set_back_does_no_harm() {
        let mut opened = Opened::default();
        opened.open("file", NOW + 100 * DAY);
        assert!(close(weight(&opened, "file", NOW), 1.));
        opened.open("file", NOW);
        assert!(close(weight(&opened, "file", NOW), 2.));
        assert!(close(weight(&opened, "file", NOW + 30 * DAY), 1.));
    }

    #[test]
    fn the_lightest_go_first_but_never_the_one_just_opened() {
        let mut opened = Opened::default();
        for i in 0..MAX_ITEMS {
            opened.open(&format!("{i}"), NOW);
            if i != 7 {
                opened.open(&format!("{i}"), NOW + DAY);
            }
        }
        opened.open("new", NOW + DAY);
        assert_eq!(opened.len(), MAX_ITEMS);
        assert!(weight(&opened, "new", NOW + DAY).is_some());
        assert!(weight(&opened, "7", NOW + DAY).is_none());
        assert!(weight(&opened, "0", NOW + DAY).is_some());
    }

    #[test]
    fn kept_exactly_and_read_forgivingly() {
        let mut opened = Opened::default();
        opened.open(r"\\nas\media\Café.mkv", NOW);
        let text = serde_json::to_string(&opened).unwrap();
        assert_eq!(serde_json::from_str::<Opened>(&text).unwrap(), opened);

        let text = r#"{
            "version": "nonsense",
            "items": [
                {"path": "C:\\a", "weight": 2.5, "at": 5},
                {"path": "c:\\A", "weight": 9, "at": 5},
                {"path": "C:\\b", "weight": -1, "at": 5},
                {"path": "C:\\c", "weight": 1e300, "at": 5},
                {"path": "", "weight": 1, "at": 5},
                {"path": "C:\\d", "at": 5},
                7
            ],
            "from_the_future": true
        }"#;
        let opened: Opened = serde_json::from_str(text).unwrap();
        assert_eq!(opened.weights(5).collect::<Vec<_>>(), [(r"C:\a", 2.5)]);
        assert_eq!(opened.version, VERSION);
        let written = serde_json::to_value(&opened).unwrap();
        assert_eq!(written["from_the_future"], true);
        let damaged: Opened = serde_json::from_str(r#"{"items": 5}"#).unwrap();
        assert!(damaged.is_empty());
    }

    #[test]
    fn clearing_forgets_everything() {
        let mut opened = Opened::default();
        opened.open("file", NOW);
        opened.clear();
        assert!(opened.is_empty());
        assert_eq!(opened.weights(NOW).count(), 0);
    }
}
