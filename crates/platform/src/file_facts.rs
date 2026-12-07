//! Facts about one item that a folder listing doesn't give, for the Properties card (Phase 4
//! task 6): when it was last opened, how much room it takes up on the disk, and whether it's
//! blocked as downloaded from the internet (its note only read, [`shile_core::download_note`]).
//!
//! "Size on disk" is what Windows' own Properties shows: the space the drive has set aside for
//! the file (nothing for a tiny file kept inside the drive's own index; less than its size for a
//! compressed or sparse file). Read-only: the file is opened only to read its attributes, which
//! never downloads an online-only file. Slow on a network drive, so called on a helper thread.

use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::AsRawHandle as _;
use std::path::Path;
use std::time::SystemTime;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    FILE_STANDARD_INFO, FileStandardInfo, GetCompressedFileSizeW, GetDiskFreeSpaceW,
    GetFileInformationByHandleEx, GetVolumePathNameW, INVALID_FILE_SIZE,
};
use windows::core::PCWSTR;

use crate::long_path;

/// What [`read`] found out (each `None` when Windows wouldn't say).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// When the item was last opened (Windows updates this loosely, as Explorer's "Accessed").
    pub accessed: Option<SystemTime>,
    /// The room a file takes up on its drive (`None` for folders).
    pub on_disk: Option<u64>,
    /// A file downloaded from the internet and not unblocked yet.
    pub downloaded: bool,
}

/// The facts about the item at `path` (`file`: it's a file, so its room on disk is worked out).
pub fn read(path: &Path, file: bool) -> Facts {
    let accessed = std::fs::metadata(long_path::long(path))
        .and_then(|meta| meta.accessed())
        .ok();
    let on_disk = file.then(|| size_on_disk(path)).flatten();
    let downloaded =
        file && shile_core::download_note::blocked_by(&crate::file_ops::in_place::read_note(path));
    Facts {
        accessed,
        on_disk,
        downloaded,
    }
}

/// `FILE_READ_ATTRIBUTES`: opened to read its facts only, never its contents.
const READ_ATTRIBUTES: u32 = 0x80;
/// `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`: never in another program's way.
const SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;

/// The room the file at `path` takes up on its drive: the space set aside for it, or, for a
/// compressed or sparse file, what its data really uses (in whole blocks), whichever is less.
fn size_on_disk(path: &Path) -> Option<u64> {
    let block = cluster_size(path).unwrap_or(1).max(1);
    // Less than a block set aside: a tiny file kept inside the drive's own index, which takes
    // no blocks of its own (Explorer shows 0).
    let set_aside = allocation(path).map(|a| if a < block { 0 } else { a });
    let used = compressed_size(path).map(|used| used.div_ceil(block).saturating_mul(block));
    match (set_aside, used) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// The space the drive has set aside for the file at `path`.
fn allocation(path: &Path) -> Option<u64> {
    let file = std::fs::OpenOptions::new()
        .access_mode(READ_ATTRIBUTES)
        .share_mode(SHARE_ALL)
        .open(long_path::long(path))
        .ok()?;
    let mut info = FILE_STANDARD_INFO::default();
    // SAFETY: the handle is the open file's, alive for the call; `info` is a local of the size
    // passed, the kind of record asked for.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileStandardInfo,
            (&raw mut info).cast(),
            u32::try_from(std::mem::size_of::<FILE_STANDARD_INFO>()).ok()?,
        )
    }
    .ok()?;
    u64::try_from(info.AllocationSize).ok()
}

/// The bytes the file's data really uses (less than its size when compressed or sparse).
fn compressed_size(path: &Path) -> Option<u64> {
    let wide = long_path::wide(path);
    let mut high = 0u32;
    // SAFETY: `wide` is a nul-terminated path that outlives the call; `high` is a valid out slot.
    let low = unsafe { GetCompressedFileSizeW(PCWSTR(wide.as_ptr()), Some(&raw mut high)) };
    if low == INVALID_FILE_SIZE {
        // That value is also a real low half; only an error code says it failed.
        let failed = windows::core::Error::from_thread();
        if failed.code().is_err() {
            log::debug!("no size on disk for {}: {failed}", path.display());
            return None;
        }
    }
    Some((u64::from(high) << 32) | u64::from(low))
}

/// The size of one block (cluster) on the drive holding `path`.
fn cluster_size(path: &Path) -> Option<u64> {
    let wide = long_path::wide(path);
    let mut root = [0u16; 1024];
    // SAFETY: `wide` is nul-terminated; `root` is a writable buffer of the length passed.
    unsafe { GetVolumePathNameW(PCWSTR(wide.as_ptr()), &mut root) }.ok()?;
    let (mut sectors_per_cluster, mut bytes_per_sector) = (0u32, 0u32);
    // SAFETY: `root` was filled with a nul-terminated path; the out slots are valid.
    unsafe {
        GetDiskFreeSpaceW(
            PCWSTR(root.as_ptr()),
            Some(&raw mut sectors_per_cluster),
            Some(&raw mut bytes_per_sector),
            None,
            None,
        )
    }
    .ok()?;
    Some(u64::from(sectors_per_cluster) * u64::from(bytes_per_sector))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tiny_file_takes_up_at_most_one_block_and_a_big_one_whole_blocks() {
        let dir = tempfile::tempdir().expect("temp folder");
        let tiny = dir.path().join("five.txt");
        std::fs::write(&tiny, b"hello").expect("written");
        let block = cluster_size(&tiny).expect("cluster size");
        let facts = read(&tiny, true);
        // Kept inside the drive's index (0, as Explorer shows), or one block.
        let on_disk = facts.on_disk.expect("size on disk");
        assert!(
            on_disk.is_multiple_of(block) && on_disk <= block,
            "{on_disk}"
        );
        assert!(facts.accessed.is_some());

        let big = dir.path().join("big.bin");
        std::fs::write(&big, vec![1u8; 100_000]).expect("written");
        let on_disk = read(&big, true).on_disk.expect("size on disk");
        assert_eq!(on_disk, 100_000u64.div_ceil(block) * block);
    }

    #[test]
    fn folders_have_no_size_on_disk_and_missing_items_no_facts() {
        let dir = tempfile::tempdir().expect("temp folder");
        assert_eq!(read(dir.path(), false).on_disk, None);
        assert_eq!(read(&dir.path().join("gone.txt"), true), Facts::default());
    }
}
