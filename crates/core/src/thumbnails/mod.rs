//! Thumbnails (Phase 4 task 1): the plain logic behind them, with no Windows calls.
//!
//! Windows makes thumbnails with add-ons from other programs (Office's, a codec pack's, an image
//! viewer's), so Shile asks a separate helper process for them, `shile.exe --thumb-host`, and an
//! add-on that crashes or hangs only takes the helper down (PLAN.md §5.5, S8). The helper sends
//! back plain pixels.
//!
//! - [`protocol`]: what Shile and the helper say to each other.
//! - [`cache`]: thumbnails kept in memory, the least recently used dropped first.
//! - [`pixels`]: Windows' pixels made ready to draw (transparency straightened out).
//! - [`queue`]: which thumbnail to ask for next; retrying and giving up after a helper crash.
//!
//! A thumbnail is asked for by [`ThumbKey`]: the file as it is now (its path, size and date, so
//! a changed file gets a new thumbnail) and a size from a short list of [`SIZES`], so zooming
//! the grid a little reuses what's already made.

pub mod cache;
pub mod pixels;
pub mod protocol;
pub mod queue;

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::entry::Entry;

/// The sizes thumbnails are made at, in real pixels (the longer side). A request is rounded up
/// to the next of these; the grid view shrinks it to the exact size. The two biggest are for Quick
/// Look's card (Phase 4 task 5).
pub const SIZES: [u32; 12] = [32, 48, 64, 96, 128, 192, 256, 384, 512, 768, 1024, 1600];

/// The biggest thumbnail made, in real pixels.
pub const MAX_SIZE: u32 = SIZES[SIZES.len() - 1];

/// The size a thumbnail drawn `wanted` pixels big is made at: the first of [`SIZES`] at least
/// that big (the biggest, for anything above it).
pub fn size_for(wanted: u32) -> u32 {
    SIZES
        .iter()
        .copied()
        .find(|&size| size >= wanted)
        .unwrap_or(MAX_SIZE)
}

/// A file as it is now. If it changes (a new date or size), so does its stamp, and the old
/// thumbnail is no longer used.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FileStamp {
    /// Where the file is (built from the entry's own name: [`crate::Entry::path_in`]).
    pub path: PathBuf,
    /// When it was last changed, if known.
    pub modified: Option<SystemTime>,
    /// Its size in bytes.
    pub len: u64,
    /// Its contents aren't on this PC (so once they are, it gets a thumbnail and a preview).
    pub online_only: bool,
}

impl FileStamp {
    /// The file `entry` listed in `dir`, as it is now.
    pub fn of(dir: &Path, entry: &Entry) -> Self {
        Self {
            path: entry.path_in(dir),
            modified: entry.modified,
            len: entry.size,
            online_only: entry.attributes.online_only,
        }
    }
}

/// A thumbnail asked for: which file, and at which of [`SIZES`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ThumbKey {
    pub file: FileStamp,
    /// One of [`SIZES`] (use [`size_for`]).
    pub size: u32,
}

impl ThumbKey {
    /// The key for drawing `file` `wanted` real pixels big.
    pub fn new(file: FileStamp, wanted: u32) -> Self {
        Self {
            file,
            size: size_for(wanted),
        }
    }
}

/// A thumbnail's pixels: `width × height`, 4 bytes per pixel in blue, green, red, alpha order,
/// rows from the top, alpha *not* multiplied in (see [`pixels::straighten`]). Its longer side is
/// at most the size asked for; the shorter one keeps the picture's shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl Thumbnail {
    /// Whether the pixels fill exactly `width × height`.
    pub fn is_whole(&self) -> bool {
        u64::from(self.width) * u64::from(self.height) * 4 == self.bgra.len() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_round_up_to_the_next_listed_one() {
        assert_eq!(size_for(0), 32);
        assert_eq!(size_for(32), 32);
        assert_eq!(size_for(33), 48);
        assert_eq!(size_for(200), 256);
        assert_eq!(size_for(768), 768);
        assert_eq!(size_for(5000), MAX_SIZE);
    }

    #[test]
    fn listed_sizes_grow() {
        assert!(SIZES.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn a_changed_file_has_a_new_key() {
        let file = FileStamp {
            path: PathBuf::from(r"C:\a.jpg"),
            modified: Some(SystemTime::UNIX_EPOCH),
            len: 10,
            online_only: false,
        };
        let changed = FileStamp {
            len: 11,
            ..file.clone()
        };
        assert_ne!(
            ThumbKey::new(file.clone(), 100),
            ThumbKey::new(changed, 100)
        );
        assert_eq!(ThumbKey::new(file.clone(), 100), ThumbKey::new(file, 128));
    }
}
