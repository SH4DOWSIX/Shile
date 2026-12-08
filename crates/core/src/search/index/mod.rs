//! The whole-PC name index (Phase 5 task 5): a ready-made list of every file and folder name on a
//! drive, so a whole-PC search answers at once instead of walking millions of folders (Arke's
//! idea, RESEARCH.md §5; ideas only).
//!
//! One [`NameIndex`] covers one drive. It's kept **compact**, since a drive can hold millions of
//! items: each distinct name is stored once ([`names`]), and each item is a handful of numbers in
//! side-by-side lists (its folder's item number, its name's number, a few flags, size, date), 21
//! bytes an item. A full path is put together only when it's needed ([`NameIndex::path_of`]).
//! Folders always come before the items inside them, so an item's folder has a smaller number.
//!
//! - [`names`]: the distinct names.
//! - [`build`]: reading a drive into an index, on several threads.
//! - [`store`]: saving an index to a file and loading it back, checked.
//! - [`changes_file`]: saving only the changes made since, beside it.
//! - [`saved_file`]: what both files share (safe writing, fingerprints, checked reading).
//! - [`choice`]: the user's switch and drive ticks.
//! - [`lookup`]: finding an item by its path (for changes reported by path).
//! - [`batch`]: a burst of reported changes, boiled down to one job per path.
//! - [`live`]: an index plus the changes made since it was read, folded in now and then.
//! - [`journal`]: what Windows' change journal can tell, also about the time Shile was closed.
//! - [`catch_up`]: bringing a list up to date from that.
//! - `saver`: a drive's two saved files, kept fitting each other.
//! - [`keeper`]: keeping one drive's index current while Shile runs (task 5b).
//! - [`answer`]: answering a search from the lists (task 5c).
//!
//! Hidden items are kept, with flags saying whether they or a folder above them are hidden or
//! protected, so a search follows the "show" switches exactly as the subfolder walk does
//! ([`NameIndex::shows`]).

pub mod answer;
pub mod batch;
pub mod build;
pub mod catch_up;
pub mod changes_file;
pub mod choice;
pub mod journal;
pub mod keeper;
pub mod live;
pub mod lookup;
pub mod names;
pub mod saved_file;
mod saver;
pub mod store;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::entry::{Attributes, Entry, EntryKind};
use crate::visibility::Visibility;

pub use batch::ChangeBatch;
pub use build::{BuildError, BuildJob, Progress, build};
pub use choice::IndexChoice;
pub use journal::{Journal, JournalError, JournalMark, Touched};
pub use keeper::{KeepJob, Report, Timing};
pub use live::{Added, LiveIndex};
pub use names::{NameId, NameTable, NameTableBuilder, TooMany};

/// An item's number in its [`NameIndex`].
pub type ItemId = u32;

/// The "folder" of items directly in the drive's root.
pub const IN_ROOT: ItemId = ItemId::MAX;

/// An item's flags, one byte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ItemFlags(u8);

impl ItemFlags {
    /// A real folder (read in turn while building).
    pub const DIR: Self = Self(1);
    /// A link or junction (never followed).
    pub const LINK: Self = Self(1 << 1);
    /// A link to a folder (opens as one).
    pub const LINK_TO_DIR: Self = Self(1 << 2);
    /// Has the hidden attribute.
    pub const HIDDEN: Self = Self(1 << 3);
    /// Has the system attribute.
    pub const SYSTEM: Self = Self(1 << 4);
    /// A folder above it is hidden (not protected).
    pub const UNDER_HIDDEN: Self = Self(1 << 5);
    /// A folder above it is protected (hidden and system).
    pub const UNDER_PROTECTED: Self = Self(1 << 6);

    /// Every flag there is (anything else in a saved file means it's damaged).
    pub const ALL: Self = Self(0x7f);

    /// No flags.
    pub const fn empty() -> Self {
        Self(0)
    }

    /// The raw byte (for saving).
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Flags from a saved byte, if every bit in it is known.
    pub const fn from_bits(bits: u8) -> Option<Self> {
        if bits & !Self::ALL.0 == 0 {
            Some(Self(bits))
        } else {
            None
        }
    }

    /// Whether every flag in `other` is set.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// These flags and `other`'s.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The flags an entry gets from its own kind and attributes.
    pub fn of(entry: &Entry) -> Self {
        let mut flags = Self::empty();
        match entry.kind {
            EntryKind::Dir => flags = flags.with(Self::DIR),
            EntryKind::Link => {
                flags = flags.with(Self::LINK);
                if entry.attributes.directory {
                    flags = flags.with(Self::LINK_TO_DIR);
                }
            }
            EntryKind::File => {}
        }
        if entry.attributes.hidden {
            flags = flags.with(Self::HIDDEN);
        }
        if entry.attributes.system {
            flags = flags.with(Self::SYSTEM);
        }
        flags
    }

    /// Only the "a folder above is hidden / protected" flags (what the item got from its
    /// folders, not from itself).
    pub const fn inherited(self) -> Self {
        Self(self.0 & (Self::UNDER_HIDDEN.0 | Self::UNDER_PROTECTED.0))
    }

    /// The "a folder above is hidden / protected" flags the items inside a folder with these
    /// flags get: its own inherited ones, plus its own hiddenness.
    pub fn for_contents(self) -> Self {
        let mut inherited = self.inherited();
        match (self.contains(Self::HIDDEN), self.contains(Self::SYSTEM)) {
            (true, true) => inherited = inherited.with(Self::UNDER_PROTECTED),
            (true, false) => inherited = inherited.with(Self::UNDER_HIDDEN),
            (false, _) => {}
        }
        inherited
    }

    /// Whether an item with these flags shows under the switches `visibility`: it shows itself
    /// (as [`Visibility::shows`] decides) and no folder above it is hidden by them.
    pub fn shows(self, visibility: &Visibility) -> bool {
        let itself = match (self.contains(Self::HIDDEN), self.contains(Self::SYSTEM)) {
            (true, true) => visibility.protected,
            (true, false) => visibility.hidden,
            (false, _) => true,
        };
        itself
            && (visibility.hidden || !self.contains(Self::UNDER_HIDDEN))
            && (visibility.protected || !self.contains(Self::UNDER_PROTECTED))
    }
}

/// What the index knows about one item besides its name and folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// Its kind, attributes and the hidden folders above it.
    pub flags: ItemFlags,
    /// Its size in bytes (0 for folders and links).
    pub size: u64,
    /// Its last change, in seconds since 1970 (0 when unknown; see [`stored_time`]).
    pub modified: u32,
}

impl Facts {
    /// The facts the index keeps for `entry`, inside a folder whose contents get `inherited`
    /// ([`ItemFlags::for_contents`]).
    pub fn of(entry: &Entry, inherited: ItemFlags) -> Self {
        Self {
            flags: ItemFlags::of(entry).with(inherited),
            size: if entry.kind == EntryKind::File {
                entry.size
            } else {
                0
            },
            modified: stored_time(entry.modified),
        }
    }

    /// An item called `name` with these facts, as a list row (what the index keeps; created dates
    /// and the other attributes aren't).
    pub fn entry(self, name: &str) -> Entry {
        let flags = self.flags;
        let kind = if flags.contains(ItemFlags::DIR) {
            EntryKind::Dir
        } else if flags.contains(ItemFlags::LINK) {
            EntryKind::Link
        } else {
            EntryKind::File
        };
        Entry {
            name: name.to_owned(),
            os_name: None,
            kind,
            size: self.size,
            modified: (self.modified > 0)
                .then(|| UNIX_EPOCH + Duration::from_secs(self.modified.into())),
            created: None,
            attributes: Attributes {
                hidden: flags.contains(ItemFlags::HIDDEN),
                system: flags.contains(ItemFlags::SYSTEM),
                directory: flags.contains(ItemFlags::DIR) || flags.contains(ItemFlags::LINK_TO_DIR),
                ..Attributes::default()
            },
            within: None,
        }
    }

    /// Whether it's a real folder (one whose contents are kept).
    pub fn is_dir(self) -> bool {
        self.flags.contains(ItemFlags::DIR)
    }
}

/// Every item on one drive (or below one folder), compact.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameIndex {
    /// The folder read (a drive's root, `C:\`).
    root: PathBuf,
    /// The drive's serial number when it was read, so a different disk given the same letter
    /// isn't mistaken for it (0 when unknown).
    volume: u32,
    /// When it last matched the drive, in seconds since 1970: when it was read, or when changes
    /// seen while watching the drive throughout were folded in ([`live::LiveIndex::fold`]).
    built_at: u64,
    /// Folders that couldn't be read (their contents are missing).
    unreadable: u64,
    names: NameTable,
    /// Each item's folder ([`IN_ROOT`] for the root's own items).
    parents: Vec<ItemId>,
    /// Each item's name.
    name_ids: Vec<NameId>,
    /// Each item's flags.
    flags: Vec<ItemFlags>,
    /// Each file's size in bytes (0 for folders).
    sizes: Vec<u64>,
    /// Each item's last change, in seconds since 1970 (0 when unknown).
    modified: Vec<u32>,
}

impl NameIndex {
    /// How many items it holds.
    pub fn len(&self) -> usize {
        self.parents.len()
    }

    /// Whether it holds none.
    pub fn is_empty(&self) -> bool {
        self.parents.is_empty()
    }

    /// The folder read (a drive's root).
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The drive's serial number when it was read (0 when unknown).
    pub fn volume(&self) -> u32 {
        self.volume
    }

    /// When it last matched the drive (read, or changes folded in while watching).
    pub fn built_at(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(self.built_at)
    }

    /// Folders that couldn't be read while building.
    pub fn unreadable(&self) -> u64 {
        self.unreadable
    }

    /// The distinct names.
    pub fn names(&self) -> &NameTable {
        &self.names
    }

    /// Item `id`'s name ("" for a number past the end).
    pub fn name(&self, id: ItemId) -> &str {
        self.name_ids
            .get(id as usize)
            .map_or("", |&name| self.names.get(name))
    }

    /// Item `id`'s name number.
    pub fn name_id(&self, id: ItemId) -> Option<NameId> {
        self.name_ids.get(id as usize).copied()
    }

    /// The folder holding item `id`: `None` for the root's own items (and a number past the end).
    pub fn parent(&self, id: ItemId) -> Option<ItemId> {
        self.parents
            .get(id as usize)
            .copied()
            .filter(|&p| p != IN_ROOT)
    }

    /// Item `id`'s flags.
    pub fn flags(&self, id: ItemId) -> ItemFlags {
        self.flags.get(id as usize).copied().unwrap_or_default()
    }

    /// Item `id`'s size in bytes (0 for folders).
    pub fn size(&self, id: ItemId) -> u64 {
        self.sizes.get(id as usize).copied().unwrap_or(0)
    }

    /// Item `id`'s last change, if known.
    pub fn modified(&self, id: ItemId) -> Option<SystemTime> {
        match self.modified.get(id as usize) {
            Some(&secs) if secs > 0 => Some(UNIX_EPOCH + Duration::from_secs(secs.into())),
            _ => None,
        }
    }

    /// Whether item `id` shows under the switches `visibility` (hidden folders hide what's in
    /// them too).
    pub fn shows(&self, id: ItemId, visibility: &Visibility) -> bool {
        self.flags(id).shows(visibility)
    }

    /// The path of the folder holding item `id` (the root for the root's own items).
    pub fn folder_of(&self, id: ItemId) -> PathBuf {
        match self.parent(id) {
            Some(parent) => self.path_of(parent),
            None => self.root.clone(),
        }
    }

    /// Item `id`'s full path, put together from its folders' names.
    pub fn path_of(&self, id: ItemId) -> PathBuf {
        let mut chain = Vec::new();
        let mut at = Some(id);
        // Folders always have smaller numbers than what's inside them (checked when loading),
        // so this ends; the length check guards against a loop all the same.
        while let Some(item) = at {
            if chain.len() > self.len() {
                break;
            }
            chain.push(self.name(item));
            at = self.parent(item);
        }
        let mut path = self.root.clone();
        path.extend(chain.iter().rev());
        path
    }

    /// Item `id`'s flags, size and date together.
    pub fn facts(&self, id: ItemId) -> Facts {
        Facts {
            flags: self.flags(id),
            size: self.size(id),
            modified: self.modified.get(id as usize).copied().unwrap_or(0),
        }
    }

    /// Item `id` as a list row: its name, kind, size, date and attributes (what the index
    /// keeps; created dates and the other attributes aren't).
    pub fn entry(&self, id: ItemId) -> Entry {
        self.facts(id).entry(self.name(id))
    }

    /// An empty index for the drive at `root`, last matching it at `built_at` (seconds since
    /// 1970), to be filled with [`Self::push`] and ended with [`Self::finish`].
    fn starting(root: PathBuf, volume: u32, built_at: u64, unreadable: u64) -> Self {
        Self {
            root,
            volume,
            built_at,
            unreadable,
            ..Self::default()
        }
    }

    /// Adds an item called `name` inside `folder` (an item already added, or [`IN_ROOT`]),
    /// giving its number.
    fn push(
        &mut self,
        names: &mut NameTableBuilder,
        folder: ItemId,
        name: &str,
        facts: Facts,
    ) -> Result<ItemId, TooMany> {
        let id = ItemId::try_from(self.parents.len())
            .ok()
            .filter(|&id| id != IN_ROOT)
            .ok_or(TooMany::Items)?;
        let name = names.intern(name)?;
        self.parents.push(folder);
        self.name_ids.push(name);
        self.flags.push(facts.flags);
        self.sizes.push(facts.size);
        self.modified.push(facts.modified);
        Ok(id)
    }

    /// Ends filling: takes the names and trims the lists to size.
    fn finish(&mut self, names: NameTableBuilder) {
        self.names = names.finish();
        self.parents.shrink_to_fit();
        self.name_ids.shrink_to_fit();
        self.flags.shrink_to_fit();
        self.sizes.shrink_to_fit();
        self.modified.shrink_to_fit();
    }

    /// The memory the index uses, in bytes (its lists; the few fixed fields aside).
    pub fn memory_bytes(&self) -> usize {
        self.names.memory_bytes()
            + self.parents.capacity() * size_of::<ItemId>()
            + self.name_ids.capacity() * size_of::<NameId>()
            + self.flags.capacity() * size_of::<ItemFlags>()
            + self.sizes.capacity() * size_of::<u64>()
            + self.modified.capacity() * size_of::<u32>()
    }
}

/// A moment as the index keeps it: whole seconds since 1970, 0 when unknown or before 1970,
/// held at the largest value past 2106.
pub fn stored_time(time: Option<SystemTime>) -> u32 {
    time.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| u32::try_from(d.as_secs()).unwrap_or(u32::MAX))
}

#[cfg(test)]
#[path = "index_tests.rs"]
mod tests;
