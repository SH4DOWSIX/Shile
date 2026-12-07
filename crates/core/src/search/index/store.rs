//! Saving a [`NameIndex`] to a file and loading it back (Phase 5 task 5a), so the whole-PC search
//! answers at once when Shile starts instead of reading every drive again.
//!
//! The file is the index's lists written one after another in a small binary layout (below),
//! little-endian. It's only Shile's own memory of what's on the drive: losing it costs a rebuild,
//! nothing more. So:
//!
//! - **Never a half-written file:** [`save`] writes `<file>.tmp`, flushes it to disk, then swaps it
//!   in place in one step.
//! - **Never trust what's read:** [`load`] checks every number (counts against the file's length,
//!   names inside the text, each item's folder before it and really a folder, flags known), so a
//!   damaged or foreign file is refused ([`LoadError`]) and rebuilt, never a crash or a wrong path.
//!
//! The files live in `%APPDATA%\Shile\index` (safety rule S10); the app picks the folder.
//!
//! Layout: `SHILEIDX`, format version (u32), volume serial (u32), built at (u64 seconds),
//! unreadable folders (u64), root path (u32 length + UTF-8), item count (u32), name count (u32),
//! name text length (u32), the name text, name starts (`name count + 1` × u32), then per item:
//! folders (u32 each), names (u32), flags (u8), sizes (u64), dates (u32).

use std::io::{BufWriter, Read as _};
use std::path::{Path, PathBuf};

use super::names::NameTable;
use super::{IN_ROOT, ItemFlags, NameIndex};

/// The first bytes of every index file.
const MAGIC: &[u8; 8] = b"SHILEIDX";
/// The layout's version; a file with another one is rebuilt.
pub const FORMAT_VERSION: u32 = 1;

/// Why a saved index couldn't be used (in every case, it's rebuilt).
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// No file (never built, or removed).
    #[error("no saved list")]
    Missing,
    /// The file couldn't be read.
    #[error("the saved list couldn't be read: {0}")]
    Io(std::io::Error),
    /// Saved by a different version of Shile's layout.
    #[error("the saved list is from another version")]
    OtherVersion,
    /// Not an index file, or damaged.
    #[error("the saved list is damaged: {0}")]
    Damaged(&'static str),
}

/// The file for drive `letter`'s index in `folder` (`C.index`).
pub fn file_for(folder: &Path, letter: char) -> PathBuf {
    folder.join(format!("{}.index", letter.to_ascii_uppercase()))
}

/// Writes `index` to `path` safely (a temporary file swapped in place). Slow for a big drive
/// (tens of MB): call it on a background thread.
pub fn save(index: &NameIndex, path: &Path) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let written = (|| {
        let file = std::fs::File::create(&tmp)?;
        let mut out = BufWriter::with_capacity(1 << 20, file);
        write_index(index, &mut out)?;
        let file = out
            .into_inner()
            .map_err(std::io::IntoInnerError::into_error)?;
        file.sync_all()?;
        // On Windows this is MoveFileExW with MOVEFILE_REPLACE_EXISTING: one-step replace.
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        // Best effort: the saved list is untouched either way.
        if let Err(e) = std::fs::remove_file(&tmp) {
            log::warn!("could not remove {}: {e}", tmp.display());
        }
    }
    written
}

/// Reads the index saved at `path`, checking all of it.
pub fn load(path: &Path) -> Result<NameIndex, LoadError> {
    let mut bytes = Vec::new();
    match std::fs::File::open(path) {
        Ok(mut file) => file.read_to_end(&mut bytes).map_err(LoadError::Io)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(LoadError::Missing),
        Err(e) => return Err(LoadError::Io(e)),
    };
    decode(&bytes)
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
    let count = |n: usize| {
        u32::try_from(n).map_err(|_too_big| std::io::Error::other("the list is too big to save"))
    };
    out.write_all(MAGIC)?;
    out.write_all(&FORMAT_VERSION.to_le_bytes())?;
    out.write_all(&index.volume.to_le_bytes())?;
    out.write_all(&index.built_at.to_le_bytes())?;
    out.write_all(&index.unreadable.to_le_bytes())?;
    out.write_all(&count(root.len())?.to_le_bytes())?;
    out.write_all(root.as_bytes())?;
    out.write_all(&count(index.len())?.to_le_bytes())?;
    out.write_all(&count(index.names.len())?.to_le_bytes())?;
    out.write_all(&count(index.names.text().len())?.to_le_bytes())?;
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

/// Reads bytes off the front of a slice.
struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], LoadError> {
        if self.rest.len() < n {
            return Err(LoadError::Damaged("it ends too soon"));
        }
        let (taken, rest) = self.rest.split_at(n);
        self.rest = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], LoadError> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    fn u32(&mut self) -> Result<u32, LoadError> {
        self.array().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Result<u64, LoadError> {
        self.array().map(u64::from_le_bytes)
    }

    fn len(&mut self) -> Result<usize, LoadError> {
        self.u32().map(|n| n as usize)
    }

    /// `n` numbers of `WIDTH` bytes each, read with `read`. The length is checked first, so a
    /// damaged count can't ask for a huge allocation.
    fn many<T, const WIDTH: usize>(
        &mut self,
        n: usize,
        read: fn([u8; WIDTH]) -> T,
    ) -> Result<Vec<T>, LoadError> {
        let bytes = self.take(
            n.checked_mul(WIDTH)
                .ok_or(LoadError::Damaged("a count is too big"))?,
        )?;
        Ok(bytes
            .as_chunks::<WIDTH>()
            .0
            .iter()
            .map(|&one| read(one))
            .collect())
    }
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
