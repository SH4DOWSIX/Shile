//! The Recycle Bin as Windows' shell sees it.
//!
//! An item is brought back by moving it out of the Recycle Bin *folder* (as dragging it out in
//! Explorer does), which also removes the Bin's own record of it. Moving the stored file directly
//! would leave that record behind as a ghost entry, so a restore always finds the item here first.
//! Deleting an item for good from the Bin (task 11c) deletes this item too.
//!
//! Windows' engine, though, only takes the stored item: its record stays behind (found on this
//! PC in 2026-12; harmless, as a record without its item is never listed, but it piles up). So once
//! an item has left the Bin, [`forget_record`] takes its record away too, as the Bin itself does.
//! (The Recycle Bin view, Phase 3 task 11, builds on this.)

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::Path;

use shile_core::file_ops::paths;
use shile_core::recycle_bin;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_RecycleBinFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT,
    SHGetKnownFolderItem, SIGDN_FILESYSPATH,
};

use super::sink::name_of;

/// The Recycle Bin's own items for things recycled, from the ids recorded when they went there
/// (where Windows stores them), keyed by [`paths::key`] of the id. Ids not found are left out. Goes
/// through the Bin once however many are asked for (emptying a full Bin asks for every item); may
/// take a moment with a very full Bin: call on the worker.
pub(crate) fn find_all(bin_ids: &[&str]) -> windows::core::Result<BinItems> {
    let mut wanted: HashSet<Vec<OsString>> =
        bin_ids.iter().map(|id| paths::key(Path::new(id))).collect();
    let mut found = BinItems::new();
    if wanted.is_empty() {
        return Ok(found);
    }
    // SAFETY: plain shell calls on a thread with COM set up; every item and enumerator returned
    // is a live COM object owned here, and `next` gets room for exactly one item.
    unsafe {
        let bin: IShellItem =
            SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = bin.BindToHandler(None, &BHID_EnumItems)?;
        while !wanted.is_empty() {
            let mut next = [None];
            let mut fetched = 0;
            if items.Next(&mut next, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let Some(item) = next[0].take() else {
                break;
            };
            let Some(stored) = name_of(&item, SIGDN_FILESYSPATH) else {
                continue;
            };
            let key = paths::key(Path::new(&stored));
            if wanted.remove(&key) {
                found.insert(key, item);
            }
        }
    }
    Ok(found)
}

/// The Bin's items found by [`find_all`].
pub(crate) type BinItems = HashMap<Vec<OsString>, IShellItem>;

/// The item for `bin_id` among `found`, or "not found" (it left the Bin meanwhile).
pub(crate) fn item(found: &BinItems, bin_id: &str) -> windows::core::Result<IShellItem> {
    found
        .get(&paths::key(Path::new(bin_id)))
        .cloned()
        .ok_or_else(|| ERROR_FILE_NOT_FOUND.to_hresult().into())
}

/// Takes away Windows' record of the item that was stored at `bin_id`, once the item has left the
/// Bin (restored or deleted for good). Only ever a `$I` record in a `$Recycle.Bin` folder whose
/// `$R` item is gone ([`recycle_bin::record_of`]); anything else is left alone.
pub(super) fn forget_record(bin_id: &str) {
    let stored = Path::new(bin_id);
    let Some(record) = recycle_bin::record_of(stored) else {
        return;
    };
    if stored.symlink_metadata().is_ok() || record.symlink_metadata().is_err() {
        return;
    }
    if let Err(e) = std::fs::remove_file(&record) {
        log::warn!("couldn't take away the Recycle Bin's record {record:?}: {e}");
    }
}
