//! Colour tags on files and folders (Phase 6 task 3): six colours, each with a name, any number on
//! an item. Kept by Shile in `%APPDATA%\Shile\tags.json`; the files themselves are never touched.
//!
//! An item is known by its path. So that its tags survive a rename or a move:
//!
//! - what Shile itself changes is followed exactly ([`Tags::follow`]): moves and renames (with
//!   everything inside a folder), the Recycle Bin (tags wait there for the item to come back) and
//!   deleting for good;
//! - for what other programs change, the number Windows gives a file on its drive is kept beside
//!   the path ([`Item::id`]): an item no longer at its path is looked for by it, and what was
//!   found is handed to [`Tags::checked`].
//!
//! What's at the path always wins: a program that saves by writing a new file over the old one
//! gives it a new number, and the tags stay. Reading the file is forgiving: an unusable item is
//! dropped on its own.

mod following;

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::json_store::{Document, JsonStore};
use crate::lenient::{lenient, lenient_list};

pub use following::{Checked, Found};

/// The file format version, written into every file so future versions can migrate.
pub const VERSION: u32 = 1;
/// The most items in the Recycle Bin whose tags are remembered.
const MAX_BINNED: usize = 2_000;

/// The file at one location. Shared between threads (`Send + Sync`).
pub type TagStore = JsonStore<Tags>;

/// A tag, by its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tag {
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
}

impl Tag {
    /// Every tag, in the order they're listed and drawn.
    pub const ALL: [Self; 6] = [
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Blue,
        Self::Purple,
    ];

    fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// The tags on one item.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<Tag>", into = "Vec<Tag>")]
pub struct TagSet(u8);

impl TagSet {
    /// Every tag.
    pub const ALL: Self = Self(0b11_1111);

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn contains(self, tag: Tag) -> bool {
        self.0 & tag.bit() != 0
    }

    /// The tags in it, in [`Tag::ALL`]'s order.
    pub fn iter(self) -> impl Iterator<Item = Tag> {
        Tag::ALL.into_iter().filter(move |tag| self.contains(*tag))
    }

    /// This set with `tag` put on or taken off.
    #[must_use]
    pub fn with(self, tag: Tag, on: bool) -> Self {
        Self(if on {
            self.0 | tag.bit()
        } else {
            self.0 & !tag.bit()
        })
    }

    /// The tags in both.
    #[must_use]
    pub fn and(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// The tags in either.
    #[must_use]
    pub fn or(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl From<Vec<Tag>> for TagSet {
    fn from(tags: Vec<Tag>) -> Self {
        tags.into_iter()
            .fold(Self::default(), |set, tag| set.with(tag, true))
    }
}

impl From<TagSet> for Vec<Tag> {
    fn from(set: TagSet) -> Self {
        set.iter().collect()
    }
}

/// One tagged item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// Its full path.
    pub path: String,
    #[serde(deserialize_with = "some_tags")]
    pub tags: TagSet,
    /// What Windows knows it by on its drive (written by the platform crate), if that's known:
    /// how it's found again after another program renames or moves it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// It wasn't there when last looked for (its drive unplugged, deleted by another program):
    /// not counted, but its tags are kept in case it comes back. Found out afresh each run.
    #[serde(skip)]
    pub missing: bool,
}

/// Reads a list of tags, leaving out any this version doesn't know.
fn some_tags<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<TagSet, D::Error> {
    lenient_list::<D, Tag>(deserializer).map(TagSet::from)
}

/// Items by their path in lowercase (paths are the same whatever their letter case), so those
/// inside a folder are next to each other.
type Items = BTreeMap<String, Item>;

/// Every tagged item.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Stored", into = "Stored")]
pub struct Tags {
    items: Items,
    /// Items Shile sent to the Recycle Bin, by the path they had: their tags come back with them,
    /// and aren't on another item that takes the name meanwhile.
    binned: Items,
    version: u32,
    /// Values this version doesn't know (written by a newer Shile), kept and written back.
    unknown: serde_json::Map<String, serde_json::Value>,
}

impl Document for Tags {
    const NAME: &'static str = "tags";

    fn before_saving(&mut self) {
        self.version = self.version.max(VERSION);
    }
}

fn key(path: &str) -> String {
    path.to_lowercase()
}

impl Tags {
    /// Whether nothing is tagged.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The tags on the item at `path`.
    pub fn of(&self, path: &Path) -> TagSet {
        if self.items.is_empty() {
            return TagSet::default();
        }
        path.to_str()
            .and_then(|path| self.items.get(&key(path)))
            .map(|item| item.tags)
            .unwrap_or_default()
    }

    /// The tags every one of `paths` has (none for no paths).
    pub fn on_all<'p>(&self, paths: impl IntoIterator<Item = &'p Path>) -> TagSet {
        paths
            .into_iter()
            .map(|path| self.of(path))
            .reduce(TagSet::and)
            .unwrap_or_default()
    }

    /// Puts `tag` on each of `paths`, or takes it off. A path that can't be held exactly as text
    /// is left out (it couldn't be recognised again).
    pub fn set<'p>(&mut self, paths: impl IntoIterator<Item = &'p Path>, tag: Tag, on: bool) {
        self.change(paths, |tags| tags.with(tag, on));
    }

    /// Takes every tag off each of `paths`.
    pub fn clear<'p>(&mut self, paths: impl IntoIterator<Item = &'p Path>) {
        self.change(paths, |_| TagSet::default());
    }

    fn change<'p>(
        &mut self,
        paths: impl IntoIterator<Item = &'p Path>,
        edit: impl Fn(TagSet) -> TagSet,
    ) {
        for path in paths.into_iter().filter_map(Path::to_str) {
            let key = key(path);
            let tags = edit(self.items.get(&key).map(|i| i.tags).unwrap_or_default());
            if tags.is_empty() {
                self.items.remove(&key);
            } else if let Some(item) = self.items.get_mut(&key) {
                item.tags = tags;
            } else {
                let item = Item {
                    path: path.to_owned(),
                    tags,
                    id: None,
                    missing: false,
                };
                self.items.insert(key, item);
            }
        }
    }

    /// Every tagged item, by path.
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.items.values()
    }

    /// The items with `tag`, those missing too.
    pub fn with_tag(&self, tag: Tag) -> impl Iterator<Item = &Item> {
        self.items().filter(move |item| item.tags.contains(tag))
    }

    /// The tagged item at `path` and those inside it.
    pub fn at_or_inside(&self, path: &Path) -> Vec<Item> {
        let Some(path) = path.to_str() else {
            return Vec::new();
        };
        let at = key(path);
        let start = following::inside(&at);
        let inside = self
            .items
            .range(start.clone()..)
            .take_while(|(key, _)| key.starts_with(&start))
            .map(|(_, item)| item);
        self.items
            .get(&at)
            .into_iter()
            .chain(inside)
            .cloned()
            .collect()
    }

    /// How many items have `tag` (not counting those missing).
    pub fn count(&self, tag: Tag) -> usize {
        self.with_tag(tag).filter(|item| !item.missing).count()
    }
}

/// The file as written: the items as lists.
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    #[serde(deserialize_with = "lenient")]
    version: u32,
    #[serde(deserialize_with = "lenient_list")]
    items: Vec<Item>,
    #[serde(
        deserialize_with = "lenient_list",
        skip_serializing_if = "Vec::is_empty"
    )]
    in_recycle_bin: Vec<Item>,
    #[serde(flatten)]
    unknown: serde_json::Map<String, serde_json::Value>,
}

impl Default for Stored {
    fn default() -> Self {
        Self {
            version: VERSION,
            items: Vec::new(),
            in_recycle_bin: Vec::new(),
            unknown: serde_json::Map::new(),
        }
    }
}

impl From<Stored> for Tags {
    fn from(stored: Stored) -> Self {
        let usable = |items: Vec<Item>| -> Items {
            items
                .into_iter()
                .filter(|item| !item.path.is_empty() && !item.tags.is_empty())
                .map(|item| (key(&item.path), item))
                .collect()
        };
        Self {
            items: usable(stored.items),
            binned: usable(stored.in_recycle_bin),
            version: stored.version,
            unknown: stored.unknown,
        }
    }
}

impl From<Tags> for Stored {
    fn from(tags: Tags) -> Self {
        Self {
            version: tags.version,
            items: tags.items.into_values().collect(),
            in_recycle_bin: tags.binned.into_values().collect(),
            unknown: tags.unknown,
        }
    }
}

/// The store for `tags.json` in Shile's folder, if Windows says where that is.
pub fn default_store() -> Option<TagStore> {
    crate::data_folder::app_data_dir().map(TagStore::in_dir)
}

#[cfg(test)]
mod tests;
