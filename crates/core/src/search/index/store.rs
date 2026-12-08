//! Saving a [`NameIndex`] to a file and loading it back (Phase 5 task 5a), so the whole-PC search
//! answers at once when Shile starts instead of reading every drive again.
//!
//! The file is the index's lists written one after another in a small binary layout (below),
//! little-endian. It's only Shile's own memory of what's on the drive: losing it costs a rebuild,
//! nothing more. So:
//!
//! - **Never a half-written file:** [`save`] writes `<file>.tmp`, flushes it to disk, then swaps it
//!   in place in one step ([`super::saved_file`]).
//! - **Never trust what's read:** [`load`] checks every number (counts against the file's length,
//!   names inside the text, each item's folder before it and really a folder, flags known), so a
//!   damaged or foreign file is refused ([`LoadError`]) and rebuilt, never a crash or a wrong path.
//!
//! Changes made since are saved beside it, in a small file of their own
//! ([`super::changes_file`]).
//!
//! The files live in `%APPDATA%\Shile\index` (safety rule S10); the app picks the folder.
//!
//! Layout: `SHILEIDX`, format version (u32), volume serial (u32), built at (u64 seconds),
//! unreadable folders (u64), root path (u32 length + UTF-8), item count (u32), name count (u32),
//! name text length (u32), the name text, name starts (`name count + 1` × u32), then per item:
//! folders (u32 each), names (u32), flags (u8), sizes (u64), dates (u32).

use std::path::{Path, PathBuf};

use super::names::NameTable;
use super::saved_file::{self, Fingerprint, Flush, Reader, Saved, count};
use super::{IN_ROOT, ItemFlags, NameIndex};

pub use super::saved_file::LoadError;

/// The first bytes of every index file.
const MAGIC: &[u8; 8] = b"SHILEIDX";
/// The layout's version; a file with another one is rebuilt.
pub const FORMAT_VERSION: u32 = 1;

/// The file for drive `letter`'s index in `folder` (`C.index`).
pub fn file_for(folder: &Path, letter: char) -> PathBuf {
    folder.join(format!("{}.index", letter.to_ascii_uppercase()))
}

/// Writes `index` to `path` safely (a temporary file swapped in place). Slow for a big drive
/// (tens of MB): call it on a background thread.
pub fn save(index: &NameIndex, path: &Path) -> std::io::Result<Saved> {
    saved_file::write(path, Flush::Wait, |out| write_index(index, out))
}

/// Reads the index saved at `path`, checking all of it; with the file's fingerprint, which the
/// changes saved beside it name ([`super::changes_file`]).
pub fn load(path: &Path) -> Result<(NameIndex, Fingerprint), LoadError> {
    let bytes = saved_file::read(path)?;
    Ok((decode(&bytes)?, Fingerprint::of(&bytes)))
}

/// The index as the file's bytes.
pub fn encode(index: &NameIndex) -> Vec<u8> {
    let mut out = Vec::new();
    // Writing to memory fails only for a list too big to save, which then gives no bytes.
    if write_index(index, &mut out).is_err() {
        out.clear();
    }
    out
}

fn write_index(index: &NameIndex, out: &mut dyn std::io::Write) -> std::io::Result<()> {
    let root = index.root.to_string_lossy();
    out.write_all(MAGIC)?;
    out.write_all(&FORMAT_VERSION.to_le_bytes())?;
    out.write_all(&index.volume.to_le_bytes())?;
    out.write_all(&index.built_at.to_le_bytes())?;
    out.write_all(&index.unreadable.to_le_bytes())?;
    out.write_all(&count(root.len())?)?;
    out.write_all(root.as_bytes())?;
    out.write_all(&count(index.len())?)?;
    out.write_all(&count(index.names.len())?)?;
    out.write_all(&count(index.names.text().len())?)?;
    out.write_all(index.names.text().as_bytes())?;
    for &start in index.names.starts() {
        out.write_all(&start.to_le_bytes())?;
    }
    for &parent in &index.parents {
        out.write_all(&parent.to_le_bytes())?;
    }
    for &name in &index.name_ids {
        out.write_all(&name.to_le_bytes())?;
    }
    let flags: Vec<u8> = index.flags.iter().map(|f| f.bits()).collect();
    out.write_all(&flags)?;
    for &size in &index.sizes {
        out.write_all(&size.to_le_bytes())?;
    }
    for &modified in &index.modified {
        out.write_all(&modified.to_le_bytes())?;
    }
    Ok(())
}

/// The index in a file's bytes, checked.
pub fn decode(bytes: &[u8]) -> Result<NameIndex, LoadError> {
    let mut r = Reader { rest: bytes };
    if r.take(MAGIC.len()).ok() != Some(MAGIC.as_slice()) {
        return Err(LoadError::Damaged("it isn't a Shile list"));
    }
    if r.u32()? != FORMAT_VERSION {
        return Err(LoadError::OtherVersion);
    }
    let volume = r.u32()?;
    let built_at = r.u64()?;
    let unreadable = r.u64()?;
    let root_len = r.len()?;
    let root = std::str::from_utf8(r.take(root_len)?)
        .map_err(|_bad| LoadError::Damaged("the drive's name isn't readable"))?;
    let items = r.len()?;
    let name_count = r.len()?;
    let text_len = r.len()?;
    let text = std::str::from_utf8(r.take(text_len)?)
        .map_err(|_bad| LoadError::Damaged("the names aren't readable"))?
        .to_owned();
    let starts = r.many(name_count + 1, u32::from_le_bytes)?;
    let names = NameTable::from_parts(text, starts).map_err(LoadError::Damaged)?;
    let parents = r.many(items, u32::from_le_bytes)?;
    let name_ids = r.many(items, u32::from_le_bytes)?;
    let flags = r
        .many(items, |[b]: [u8; 1]| ItemFlags::from_bits(b))?
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or(LoadError::Damaged("an item has unknown flags"))?;
    let sizes = r.many(items, u64::from_le_bytes)?;
    let modified = r.many(items, u32::from_le_bytes)?;
    if !r.rest.is_empty() {
        return Err(LoadError::Damaged("there's more after the end"));
    }
    if name_ids.iter().any(|&n| n as usize >= name_count) {
        return Err(LoadError::Damaged("an item has an unknown name"));
    }
    for (i, &parent) in parents.iter().enumerate() {
        if parent == IN_ROOT {
            continue;
        }
        let is_folder = (parent as usize) < i
            && flags
                .get(parent as usize)
                .is_some_and(|f| f.contains(ItemFlags::DIR));
        if !is_folder {
            return Err(LoadError::Damaged(
                "an item's folder isn't a folder before it",
            ));
        }
    }
    Ok(NameIndex {
        root: PathBuf::from(root),
        volume,
        built_at,
        unreadable,
        names,
        parents,
        name_ids,
        flags,
        sizes,
        modified,
    })
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
