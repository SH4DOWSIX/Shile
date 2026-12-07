//! The Recycle Bin's contents (Phase 3 task 11): reading Windows' record of each recycled item,
//! and the Bin view's columns, sort order and filter.
//!
//! Windows keeps each recycled item in the drive's `$Recycle.Bin\<user>` folder under a made-up
//! name starting `$R` (`$R4QK2M1.pdf`), beside a small record starting `$I` with the same rest
//! (`$I4QK2M1.pdf`) that says where it came from, when it was deleted and how big it is (a folder:
//! everything in it). [`parse_record`] reads such a record; [`stored_name`] gives the item's
//! name from the record's. Finding the folders and reading the files is `platform::recycle_bin`.
//!
//! An item's identity in the Bin is where Windows stores it ([`Recycled::stored`]): two items
//! deleted from different folders can share a name, never a stored path.

use std::cmp::Ordering;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::entry::Entry;
use crate::filter::NameFilter;
use crate::sort::natural_cmp;

/// What a `$I` record says about one recycled item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The item's full path before it was deleted.
    pub original: OsString,
    /// Its size in bytes (for a folder, everything inside it).
    pub size: u64,
    /// When it was deleted, if the record says.
    pub deleted: Option<SystemTime>,
}

/// Reads a `$I` record: version 2 (Windows 10 and later: the path's length, then the path) or
/// version 1 (Windows Vista to 8.1: the path in a fixed 260-character field, still found on
/// drives last used by an older Windows). `None` if it's neither, or cut short.
pub fn parse_record(bytes: &[u8]) -> Option<Record> {
    let version = read_u64(bytes, 0)?;
    let size = read_u64(bytes, 8)?;
    let deleted = filetime(read_u64(bytes, 16)?);
    let units: Vec<u16> = match version {
        1 => units_at(bytes.get(24..24 + 520)?),
        2 => {
            let chars = usize::try_from(read_u32(bytes, 24)?).ok()?;
            units_at(bytes.get(28..28 + chars.checked_mul(2)?)?)
        }
        _ => return None,
    };
    // The path ends at its first null (version 2 counts the null in its length).
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    if end == 0 {
        return None;
    }
    Some(Record {
        original: from_wide(&units[..end]),
        size,
        deleted,
    })
}

/// The name Windows stores a recycled item under, from its record's name: `$IAB12CD.txt` →
/// `$RAB12CD.txt`. `None` for a name that isn't a record's.
pub fn stored_name(record_name: &OsStr) -> Option<OsString> {
    let text = record_name.to_str()?;
    let rest = text.strip_prefix("$I")?;
    (!rest.is_empty()).then(|| OsString::from(format!("$R{rest}")))
}

/// Where Windows keeps the record of the item stored at `stored`: `…\$Recycle.Bin\<user>\$RAB12CD.txt`
/// → `…\$IAB12CD.txt` beside it. `None` for anything that isn't an item stored directly in a
/// user's folder of a `$Recycle.Bin` (so nothing else is ever taken for a record).
pub fn record_of(stored: &Path) -> Option<PathBuf> {
    let name = stored.file_name()?.to_str()?;
    let rest = name.strip_prefix("$R").filter(|rest| !rest.is_empty())?;
    let bin = stored.parent()?.parent()?.file_name()?.to_str()?;
    bin.eq_ignore_ascii_case("$Recycle.Bin")
        .then(|| stored.with_file_name(format!("$I{rest}")))
}

/// One item in the Recycle Bin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recycled {
    /// The item as the list shows it: its original name, kind, size (for a folder, everything
    /// inside it, from the record) and dates (from the stored item).
    pub entry: Entry,
    /// The folder it was deleted from.
    pub original_folder: PathBuf,
    /// When it was deleted, if known.
    pub deleted: Option<SystemTime>,
    /// Where Windows keeps it (the `$R…` item): what names it in the Bin.
    pub stored: PathBuf,
}

impl Recycled {
    /// The item from its record and what a listing of the stored item says (`stored_entry`, whose
    /// name is the stored one). `None` if the record's path has no folder and name.
    pub fn new(record: Record, stored: PathBuf, stored_entry: Entry) -> Option<Self> {
        let original = PathBuf::from(record.original);
        let name = original.file_name()?.to_owned();
        let original_folder = original.parent()?.to_path_buf();
        let entry = Entry {
            size: record.size,
            ..stored_entry
        }
        .with_os_name(name);
        Some(Self {
            entry,
            original_folder,
            deleted: record.deleted,
            stored,
        })
    }

    /// The folder it came from as text (shown, sorted and searched by).
    pub fn original_text(&self) -> String {
        self.original_folder.to_string_lossy().into_owned()
    }

    /// Where it was before it was deleted.
    pub fn original_path(&self) -> PathBuf {
        self.entry.path_in(&self.original_folder)
    }

    /// The item restored into `folder` instead of where it came from (cut in the Bin and pasted
    /// there, or dragged there: task 11d), keeping its original name.
    #[must_use]
    pub fn going_to(self, folder: &Path) -> Self {
        Self {
            original_folder: folder.to_path_buf(),
            ..self
        }
    }
}

/// Whether `path` is where the Recycle Bin stores an item (`…\$Recycle.Bin\<user>\$R…`): pasted or
/// dropped somewhere, it's restored there under its original name, never moved under its stored one.
pub fn is_stored_item(path: &Path) -> bool {
    record_of(path).is_some()
}

/// One of the Bin view's columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinColumn {
    /// Icon and original name.
    Name,
    /// The folder it was deleted from.
    OriginalLocation,
    /// When it was deleted.
    Deleted,
    /// Its size (a folder's too: everything inside it).
    Size,
    /// Its type ("PDF file", "Folder").
    Type,
    /// When it was last changed.
    Modified,
}

impl BinColumn {
    /// Every column, left to right (as in Explorer's Recycle Bin).
    pub const ALL: [BinColumn; 6] = [
        Self::Name,
        Self::OriginalLocation,
        Self::Deleted,
        Self::Size,
        Self::Type,
        Self::Modified,
    ];

    /// Its width in design pixels, or `None` for the Name column (which fills the room left).
    pub const fn width(self) -> Option<f32> {
        match self {
            Self::Name => None,
            Self::OriginalLocation => Some(260.),
            Self::Deleted | Self::Modified => Some(150.),
            Self::Size => Some(90.),
            Self::Type => Some(130.),
        }
    }

    /// Whether the first click on its heading sorts newest / largest first.
    pub const fn starts_descending(self) -> bool {
        matches!(self, Self::Deleted | Self::Modified | Self::Size)
    }
}

/// How the Bin view is sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BinOrder {
    /// The column.
    pub key: BinColumn,
    /// Largest, newest or last first.
    pub descending: bool,
}

impl Default for BinOrder {
    /// The most recently deleted first: usually what's being looked for.
    fn default() -> Self {
        Self {
            key: BinColumn::Deleted,
            descending: true,
        }
    }
}

impl BinOrder {
    /// The order after clicking `key`'s heading: the same column flips direction; another starts
    /// in its usual direction.
    #[must_use]
    pub fn clicked(self, key: BinColumn) -> Self {
        if key == self.key {
            Self {
                key,
                descending: !self.descending,
            }
        } else {
            Self {
                key,
                descending: key.starts_descending(),
            }
        }
    }

    /// The order after choosing `key` from a menu: the same column keeps its direction; another
    /// starts in its usual one.
    #[must_use]
    pub fn chosen(self, key: BinColumn) -> Self {
        if key == self.key {
            self
        } else {
            self.clicked(key)
        }
    }

    /// This order turned the given way.
    #[must_use]
    pub fn with_descending(self, descending: bool) -> Self {
        Self { descending, ..self }
    }

    /// Sorts `items`: folders first, then the column, then the name, then where it's stored (so
    /// the order never depends on how the Bin was read).
    pub fn sort(self, items: &mut [Recycled]) {
        items.sort_by(|a, b| self.compare(a, b));
    }

    fn compare(self, a: &Recycled, b: &Recycled) -> Ordering {
        let folders_first = b.entry.opens_as_folder().cmp(&a.entry.opens_as_folder());
        if folders_first != Ordering::Equal {
            return folders_first;
        }
        let by_key = match self.key {
            BinColumn::Name => Ordering::Equal,
            BinColumn::OriginalLocation => natural_cmp(&a.original_text(), &b.original_text()),
            BinColumn::Deleted => a.deleted.cmp(&b.deleted),
            BinColumn::Size => a.entry.size.cmp(&b.entry.size),
            BinColumn::Type => natural_cmp(a.entry.extension(), b.entry.extension()),
            BinColumn::Modified => a.entry.modified.cmp(&b.entry.modified),
        };
        let ord = by_key.then_with(|| natural_cmp(&a.entry.name, &b.entry.name));
        let ord = if self.descending { ord.reverse() } else { ord };
        ord.then_with(|| a.stored.cmp(&b.stored))
    }
}

/// The items `filter` keeps, in their order: matched on the name or the folder it came from.
pub fn filtered(items: &[Recycled], filter: &NameFilter) -> Vec<Recycled> {
    items
        .iter()
        .filter(|item| filter.matches(&item.entry.name) || filter.matches(&item.original_text()))
        .cloned()
        .collect()
}

/// Everything in `items` together, in bytes.
pub fn total_size(items: &[Recycled]) -> u64 {
    items.iter().map(|item| item.entry.size).sum()
}

fn read_u64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn units_at(bytes: &[u8]) -> Vec<u16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect()
}

#[cfg(windows)]
fn from_wide(units: &[u16]) -> OsString {
    use std::os::windows::ffi::OsStringExt;
    OsString::from_wide(units)
}

#[cfg(not(windows))]
fn from_wide(units: &[u16]) -> OsString {
    OsString::from(String::from_utf16_lossy(units))
}

/// A Windows file time (100 ns ticks since 1601) as a [`SystemTime`]; `None` when unset.
fn filetime(ticks: u64) -> Option<SystemTime> {
    /// Ticks between 1601-01-01 and 1970-01-01.
    const UNIX_OFFSET: u64 = 116_444_736_000_000_000;
    if ticks == 0 {
        return None;
    }
    if ticks >= UNIX_OFFSET {
        UNIX_EPOCH.checked_add(Duration::from_nanos(
            (ticks - UNIX_OFFSET).saturating_mul(100),
        ))
    } else {
        UNIX_EPOCH.checked_sub(Duration::from_nanos(
            (UNIX_OFFSET - ticks).saturating_mul(100),
        ))
    }
}

#[cfg(test)]
#[path = "recycle_bin_tests.rs"]
mod tests;
