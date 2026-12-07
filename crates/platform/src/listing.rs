//! Fast folder listing with `FindFirstFileExW` (docs/RESEARCH.md §1): basic info only (no short
//! 8.3 names) and Windows' "large fetch" mode, so a folder is read in big chunks and each item's
//! name, size, date and attributes come straight from the listing, with no extra call per file.
//!
//! [`WindowsFs`] is the real-disk implementation of Shile's [`Fs`] interface. It only reads.
//!
//! - Links (symbolic links, junctions, mount points) are reported as [`EntryKind::Link`] and never
//!   followed. Cloud placeholders (OneDrive "online-only" files) are *not* links: they're listed
//!   as the files and folders they are, without being downloaded, with where each one stands
//!   ([`crate::cloud`]).
//! - Paths longer than 260 characters work (see [`crate::long_path`]).
//! - A network drive Windows hasn't connected yet is connected first (see [`crate::connections`]).
//! - A bare computer (`\server`) lists its shared folders (see [`crate::shares`]).

use std::ffi::OsString;
use std::ops::ControlFlow;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use shile_core::{Attributes, Entry, EntryKind, Fs, FsError};
use windows::Win32::Foundation::{FILETIME, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FIND_FIRST_EX_LARGE_FETCH, FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW,
    FindNextFileW, GetFileAttributesExW, GetFileExInfoStandard, WIN32_FILE_ATTRIBUTE_DATA,
    WIN32_FIND_DATAW,
};
use windows::core::PCWSTR;

use crate::errors::{is_not_found, to_fs_error, win32_code};
use crate::{cloud, connections, long_path, shares};

/// File attribute bits (from `winnt.h`).
mod attr {
    pub const READONLY: u32 = 0x1;
    pub const HIDDEN: u32 = 0x2;
    pub const SYSTEM: u32 = 0x4;
    pub const DIRECTORY: u32 = 0x10;
    pub const ARCHIVE: u32 = 0x20;
    pub const REPARSE_POINT: u32 = 0x400;
    pub const COMPRESSED: u32 = 0x800;
    pub const ENCRYPTED: u32 = 0x4000;
}

/// Reparse tags with this bit point somewhere else (links, junctions, mount points), as opposed to
/// tags that only mark special storage, like cloud placeholders and deduplicated files.
const NAME_SURROGATE_BIT: u32 = 0x2000_0000;

/// `ERROR_NO_MORE_FILES`: the normal end of a listing.
const NO_MORE_FILES: u32 = 18;

/// The real file system, read through Windows' fastest listing calls.
#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsFs;

impl Fs for WindowsFs {
    fn read_dir(&self, dir: &Path) -> Result<Vec<Entry>, FsError> {
        let mut all = Vec::new();
        self.read_dir_batched(dir, 4096, &mut |batch| {
            all.extend(batch);
            ControlFlow::Continue(())
        })?;
        Ok(all)
    }

    fn read_dir_batched(
        &self,
        dir: &Path,
        batch_size: usize,
        on_batch: &mut dyn FnMut(Vec<Entry>) -> ControlFlow<()>,
    ) -> Result<(), FsError> {
        // A bare computer (`\server`) has no folder to list: its items are its shared folders.
        if let Some(server) = shares::server_only(dir) {
            let shares = shares::list(server)?;
            if !shares.is_empty() {
                // One batch is all there is, so whether the caller wants more doesn't matter.
                match on_batch(shares) {
                    ControlFlow::Continue(()) | ControlFlow::Break(()) => {}
                }
            }
            return Ok(());
        }
        // A network drive Windows remembers but hasn't connected yet.
        connections::connect_if_needed(dir)?;
        let batch_size = batch_size.max(1);
        let _seen = cloud::Seen::new();
        let pattern = long_path::wide_pattern(dir);
        let mut data = WIN32_FIND_DATAW::default();
        // SAFETY: `pattern` is a null-terminated UTF-16 string that outlives the call, and `data`
        // is a properly sized WIN32_FIND_DATAW, which is what FindExInfoBasic fills in.
        let first = unsafe {
            FindFirstFileExW(
                PCWSTR(pattern.as_ptr()),
                FindExInfoBasic,
                (&raw mut data).cast(),
                FindExSearchNameMatch,
                None,
                FIND_FIRST_EX_LARGE_FETCH,
            )
        };
        let search = match first {
            Ok(handle) => Search(handle),
            // A drive root with nothing on it has no entries at all (not even "." and ".."),
            // which Windows reports as "not found": tell that apart from a missing folder.
            Err(e) if is_not_found(&e) => return empty_or_missing(dir),
            Err(e) => return Err(to_fs_error(&e)),
        };

        let mut batch = Vec::with_capacity(batch_size.min(4096));
        loop {
            if let Some(entry) = entry_from_find_data(&data) {
                batch.push(entry);
                if batch.len() >= batch_size && on_batch(std::mem::take(&mut batch)).is_break() {
                    return Ok(());
                }
            }
            // SAFETY: `search.0` is the open search handle from above (closed only on drop), and
            // `data` is a valid WIN32_FIND_DATAW for Windows to overwrite.
            match unsafe { FindNextFileW(search.0, &mut data) } {
                Ok(()) => {}
                Err(e) if win32_code(&e) == Some(NO_MORE_FILES) => break,
                Err(e) => {
                    // Hand over what was read before the failure, then report it.
                    if !batch.is_empty() && on_batch(batch).is_break() {
                        return Ok(());
                    }
                    return Err(to_fs_error(&e));
                }
            }
        }
        if !batch.is_empty() && on_batch(batch).is_break() {
            return Ok(());
        }
        Ok(())
    }

    fn metadata(&self, path: &Path) -> Result<Entry, FsError> {
        // Worked on as Windows' own UTF-16 units, so a name that isn't valid Unicode stays exact.
        let mut units: Vec<u16> = path.as_os_str().encode_wide().collect();
        // Windows would treat these as wildcards and describe some other item.
        if units
            .iter()
            .any(|&c| c == u16::from(b'*') || c == u16::from(b'?'))
        {
            return Err(FsError::NotFound);
        }
        while units
            .last()
            .is_some_and(|&c| c == u16::from(b'\\') || c == u16::from(b'/'))
        {
            units.pop();
        }
        let trimmed = PathBuf::from(OsString::from_wide(&units));
        let Some(name) = trimmed.file_name() else {
            // A drive or share root ("C:\", "\\server\share"): it has no entry of its own.
            return root_metadata(path);
        };
        let name = name.to_os_string();
        let wide = long_path::wide(&trimmed);
        let _seen = cloud::Seen::new();
        let mut data = WIN32_FIND_DATAW::default();
        // SAFETY: as in `read_dir_batched`; without a wildcard the search finds just this item.
        let found = unsafe {
            FindFirstFileExW(
                PCWSTR(wide.as_ptr()),
                FindExInfoBasic,
                (&raw mut data).cast(),
                FindExSearchNameMatch,
                None,
                Default::default(),
            )
        };
        match found {
            Ok(handle) => {
                drop(Search(handle));
                let entry = entry_from_find_data(&data).ok_or(FsError::NotFound)?;
                // Named as the caller knows it (Windows may answer in another letter case),
                // as before; only the real units are now kept when they aren't valid Unicode.
                Ok(entry.with_os_name(name))
            }
            Err(e) => Err(to_fs_error(&e)),
        }
    }

    fn download_note(&self, path: &Path) -> Result<Option<Vec<u8>>, FsError> {
        crate::file_ops::in_place::read_note(path)
    }
}

/// Closes a search when dropped, whatever happens.
struct Search(HANDLE);

impl Drop for Search {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful FindFirstFileExW and is closed only here.
        if let Err(e) = unsafe { FindClose(self.0) } {
            log::warn!("could not close a folder search: {e}");
        }
    }
}

/// After "not found" from a listing: an existing empty folder lists as nothing; otherwise it's
/// missing, or not a folder.
fn empty_or_missing(dir: &Path) -> Result<(), FsError> {
    let attributes = file_attributes(dir)?;
    if attributes.dwFileAttributes & attr::DIRECTORY == 0 {
        return Err(FsError::NotADirectory);
    }
    Ok(())
}

/// A drive or share root described as a folder entry named after the path itself.
fn root_metadata(path: &Path) -> Result<Entry, FsError> {
    let data = file_attributes(path)?;
    let mut entry = Entry::dir(path.to_string_lossy().into_owned());
    entry.attributes = attributes(data.dwFileAttributes);
    entry.modified = system_time(data.ftLastWriteTime);
    entry.created = system_time(data.ftCreationTime);
    Ok(entry)
}

fn file_attributes(path: &Path) -> Result<WIN32_FILE_ATTRIBUTE_DATA, FsError> {
    let wide = long_path::wide(path);
    let mut data = WIN32_FILE_ATTRIBUTE_DATA::default();
    // SAFETY: `wide` is null-terminated and outlives the call; `data` is the structure that
    // GetFileExInfoStandard fills in.
    unsafe {
        GetFileAttributesExW(
            PCWSTR(wide.as_ptr()),
            GetFileExInfoStandard,
            (&raw mut data).cast(),
        )
    }
    .map_err(|e| to_fs_error(&e))?;
    Ok(data)
}

/// One listing record as an [`Entry`]; `None` for the "." and ".." pseudo-entries.
fn entry_from_find_data(data: &WIN32_FIND_DATAW) -> Option<Entry> {
    let len = data
        .cFileName
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(data.cFileName.len());
    let name_units = data.cFileName.get(..len)?;
    if name_units == [u16::from(b'.')] || name_units == [u16::from(b'.'), u16::from(b'.')] {
        return None;
    }
    let a = data.dwFileAttributes;
    // `dwReserved0` holds the reparse tag, but only when the item is a reparse point (otherwise
    // it's left over from another item).
    let tag = if a & attr::REPARSE_POINT == 0 {
        0
    } else {
        data.dwReserved0
    };
    let is_link = tag & NAME_SURROGATE_BIT != 0;
    let kind = if is_link {
        EntryKind::Link
    } else if a & attr::DIRECTORY != 0 {
        EntryKind::Dir
    } else {
        EntryKind::File
    };
    let size = if kind == EntryKind::File {
        (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow)
    } else {
        0
    };
    // Names that aren't valid Unicode (very rare) show with a replacement character, and the
    // entry keeps the real one (see `Entry::os_name`).
    let (name, os_name) = match String::from_utf16(name_units) {
        Ok(name) => (name, None),
        Err(_) => (
            String::from_utf16_lossy(name_units),
            Some(OsString::from_wide(name_units).into_boxed_os_str()),
        ),
    };
    Some(Entry {
        name,
        os_name,
        kind,
        size,
        modified: system_time(data.ftLastWriteTime),
        created: system_time(data.ftCreationTime),
        attributes: Attributes {
            cloud: cloud::status(a, tag),
            ..attributes(a)
        },
        within: None,
    })
}

fn attributes(a: u32) -> Attributes {
    Attributes {
        hidden: a & attr::HIDDEN != 0,
        system: a & attr::SYSTEM != 0,
        readonly: a & attr::READONLY != 0,
        directory: a & attr::DIRECTORY != 0,
        archive: a & attr::ARCHIVE != 0,
        compressed: a & attr::COMPRESSED != 0,
        encrypted: a & attr::ENCRYPTED != 0,
        online_only: cloud::is_online_only(a),
        cloud: None,
    }
}

/// A Windows file time (100 ns ticks since 1601) as a [`SystemTime`]; `None` when unset.
fn system_time(ft: FILETIME) -> Option<SystemTime> {
    /// Ticks between 1601-01-01 and 1970-01-01.
    const UNIX_OFFSET: u64 = 116_444_736_000_000_000;
    let ticks = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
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
#[path = "listing_tests.rs"]
mod tests;
