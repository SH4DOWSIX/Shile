//! Saving only the changes made since a drive's list was saved ("Quiet index" task 1), so keeping
//! the saved copy current costs a small file instead of the whole list (tens of MB).
//!
//! `C.changes` sits beside `C.index` and holds what a [`LiveIndex`] keeps beside its list: items
//! gone, items with new facts, items added. Items of the list are known by their number, so the
//! changes fit **that exact list and no other**: the file names it by its [`Fingerprint`], and one
//! for another list is refused ([`LoadError::OtherList`]). That's also what makes saving a new
//! list safe: it's swapped in first and the old changes removed afterwards, and if Shile ends in
//! between, the changes left over no longer fit and are ignored.
//!
//! Losing the file costs little (the drive is read again anyway), so nothing in it is trusted: it
//! ends with a fingerprint of everything before it, and every number, flag and path is checked as
//! well, so a damaged file is refused, never a crash or a path outside the drive.
//!
//! Layout, little-endian: `SHILECHG`, format version (u32), the list's fingerprint (32 bytes),
//! room for the change journal's number and position (2 × u64, 0 for now, not read yet), how many
//! are gone, updated and added (u32 each), the gone items' numbers (u32 each, rising), per updated
//! item its number (u32, rising) and facts, per added item its path below the root (u32 length +
//! UTF-8) and facts, then the fingerprint of all of that (32 bytes). Facts are flags (u8), size
//! (u64) and date (u32).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::live::{Added, Changes, LiveIndex};
use super::saved_file::{self, Fingerprint, Flush, LoadError, Reader, Saved, count};
use super::{Facts, ItemFlags, ItemId, NameIndex};

/// The first bytes of every changes file.
const MAGIC: &[u8; 8] = b"SHILECHG";
/// The layout's version; a file with another one isn't used.
pub const FORMAT_VERSION: u32 = 1;
/// The room kept for the change journal's number and position.
const JOURNAL_ROOM: usize = 16;

/// The changes file that goes with the list saved at `list_file` (`C.index` → `C.changes`).
pub fn file_for(list_file: &Path) -> PathBuf {
    list_file.with_extension("changes")
}

/// Writes the file holding `bytes` (from [`encode`]) safely: a temporary file swapped in place.
pub fn save(bytes: &[u8], path: &Path, flush: Flush) -> std::io::Result<Saved> {
    saved_file::write(path, flush, |out| out.write_all(bytes))
}

/// Removes the changes saved at `path`, if any (a new list was saved, which they don't fit).
pub fn remove(path: &Path) -> std::io::Result<()> {
    saved_file::remove(path)
}

/// `list` (saved with fingerprint `list_id`) with the changes saved at `path`, checking all of it.
pub fn load(
    path: &Path,
    list: &Arc<NameIndex>,
    list_id: Fingerprint,
) -> Result<LiveIndex, LoadError> {
    let changes = decode(&saved_file::read(path)?, list, list_id)?;
    Ok(LiveIndex::with_changes(list.clone(), changes))
}

/// The changes `live` keeps beside its list (saved with fingerprint `list_id`), as the file's
/// bytes. The same changes always give the same bytes.
pub fn encode(live: &LiveIndex, list_id: Fingerprint) -> std::io::Result<Vec<u8>> {
    let changes = live.kept();
    let mut out = Vec::new();
    out.extend(MAGIC);
    out.extend(FORMAT_VERSION.to_le_bytes());
    out.extend(list_id.0);
    out.extend([0; JOURNAL_ROOM]);
    out.extend(count(changes.gone.len())?);
    out.extend(count(changes.updated.len())?);
    out.extend(count(changes.added.len())?);
    let mut gone: Vec<ItemId> = changes.gone.iter().copied().collect();
    gone.sort_unstable();
    for id in gone {
        out.extend(id.to_le_bytes());
    }
    let mut updated: Vec<(ItemId, Facts)> = changes.updated.iter().map(|(&i, &f)| (i, f)).collect();
    updated.sort_unstable_by_key(|&(id, _)| id);
    for (id, facts) in updated {
        out.extend(id.to_le_bytes());
        write_facts(&mut out, facts);
    }
    for item in changes.added.values() {
        out.extend(count(item.below().len())?);
        out.extend(item.below().as_bytes());
        write_facts(&mut out, item.facts());
    }
    let seal = Fingerprint::of(&out);
    out.extend(seal.0);
    Ok(out)
}

fn write_facts(out: &mut Vec<u8>, facts: Facts) {
    out.push(facts.flags.bits());
    out.extend(facts.size.to_le_bytes());
    out.extend(facts.modified.to_le_bytes());
}

fn read_facts(r: &mut Reader<'_>) -> Result<Facts, LoadError> {
    let [flags] = r.array()?;
    Ok(Facts {
        flags: ItemFlags::from_bits(flags)
            .ok_or(LoadError::Damaged("an item has unknown flags"))?,
        size: r.u64()?,
        modified: r.u32()?,
    })
}

/// The changes in a file's bytes, checked against the `list` they must belong to.
fn decode(bytes: &[u8], list: &NameIndex, list_id: Fingerprint) -> Result<Changes, LoadError> {
    let mut r = Reader { rest: bytes };
    if r.take(MAGIC.len()).ok() != Some(MAGIC.as_slice()) {
        return Err(LoadError::Damaged("it isn't a Shile changes file"));
    }
    if r.u32()? != FORMAT_VERSION {
        return Err(LoadError::OtherVersion);
    }
    let (body, seal) = bytes
        .split_last_chunk::<{ Fingerprint::LEN }>()
        .ok_or(LoadError::Damaged("it ends too soon"))?;
    if Fingerprint::of(body).0 != *seal {
        return Err(LoadError::Damaged("its contents changed"));
    }
    if r.array()? != list_id.0 {
        return Err(LoadError::OtherList);
    }
    read_changes(&mut r, list)
}

/// Everything after the list's fingerprint, up to the file's own.
fn read_changes(r: &mut Reader<'_>, list: &NameIndex) -> Result<Changes, LoadError> {
    r.take(JOURNAL_ROOM)?;
    let (gone_count, updated_count, added_count) = (r.len()?, r.len()?, r.len()?);
    let gone = r.many(gone_count, u32::from_le_bytes)?;
    if !gone.is_sorted_by(|a, b| a < b) {
        return Err(LoadError::Damaged("the items gone are out of order"));
    }
    if gone.last().is_some_and(|&id| id as usize >= list.len()) {
        return Err(LoadError::Damaged("an unknown item is gone"));
    }
    // Filled one by one, so a damaged count can't ask for a huge allocation.
    let mut updated = HashMap::new();
    let mut last = None;
    for _ in 0..updated_count {
        let id = r.u32()?;
        let facts = read_facts(r)?;
        if last.is_some_and(|last| last >= id) {
            return Err(LoadError::Damaged("the updated items are out of order"));
        }
        if id as usize >= list.len() {
            return Err(LoadError::Damaged("an unknown item is updated"));
        }
        // A folder that stops being one is dropped and added again, never updated.
        if facts.is_dir() != list.facts(id).is_dir() {
            return Err(LoadError::Damaged("an updated item became another kind"));
        }
        last = Some(id);
        updated.insert(id, facts);
    }
    let mut added = BTreeMap::new();
    for _ in 0..added_count {
        let len = r.len()?;
        let path = std::str::from_utf8(r.take(len)?)
            .map_err(|_bad| LoadError::Damaged("an added item's path isn't readable"))?;
        if !is_below_root(path) {
            return Err(LoadError::Damaged("an added item isn't on the drive"));
        }
        let item = Added::new(path, read_facts(r)?);
        if added.insert(path.to_lowercase(), item).is_some() {
            return Err(LoadError::Damaged("an item was added twice"));
        }
    }
    if r.rest.len() != Fingerprint::LEN {
        return Err(LoadError::Damaged("there's more after the end"));
    }
    Ok(Changes {
        gone: gone.into_iter().collect::<HashSet<_>>(),
        updated,
        added,
    })
}

/// Whether `path` really leads below the folder it's put after: names only, nothing that starts
/// at another drive or goes back up.
fn is_below_root(path: &str) -> bool {
    path.split('\\')
        .all(|name| !matches!(name, "" | "." | "..") && !name.contains(['/', ':', '\0']))
}

#[cfg(test)]
#[path = "changes_file_tests.rs"]
mod tests;
