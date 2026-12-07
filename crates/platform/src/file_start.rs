//! Reads the start of a file for a preview (Phase 4 task 3), or opens a whole file to read it
//! through (the Properties card's fingerprint, Phase 4 task 6), carefully.
//!
//! - For a preview, only up to a given number of bytes are read, so a huge file costs no more than a small one.
//! - The file is opened for reading with every sharing mode allowed, so a program writing to it,
//!   renaming or deleting it meanwhile is never blocked by the preview.
//! - Files that aren't really on this computer (OneDrive's and other cloud services' online-only
//!   files, files moved to offline storage) are **not** read: reading would download them (S7,
//!   principle 5). [`Start::NotHere`] says so instead.

use std::io::Read as _;
use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Component, Path, PathBuf, Prefix};

use shile_core::FsError;
use shile_core::places::DriveKind;

use crate::{cloud, drives, long_path, shell_open};

/// `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`.
const SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
/// `FILE_FLAG_SEQUENTIAL_SCAN`: read once from the start (a hint for Windows' cache).
const SEQUENTIAL_SCAN: u32 = 0x0800_0000;

/// What reading the start of a file gave.
#[derive(Debug, PartialEq, Eq)]
pub enum Start {
    /// The bytes read; `whole` says whether that's the whole file.
    Read { bytes: Vec<u8>, whole: bool },
    /// The file's contents aren't on this computer, so they weren't read (that would download
    /// them).
    NotHere,
}

/// Whether the file's contents are on this computer (`false`: reading them would download them).
pub fn is_here(path: &Path) -> Result<bool, FsError> {
    let attributes = std::fs::metadata(long_path::long(path))?.file_attributes();
    Ok(!cloud::is_online_only(attributes))
}

/// Whether Windows can draw the file's own picture (its icon or thumbnail) without downloading
/// anything: the file is on this computer, and so is what it points to if it's a shortcut, whose
/// picture is its target's. `Err`: something it needs isn't here, and this is the file it needs.
///
/// A shortcut's target across the network isn't looked at: a computer that's off takes long to say
/// so, and the icons of everything else in the folder would wait for it.
pub(crate) fn picture_is_here(path: &Path) -> Result<(), PathBuf> {
    if is_here(path) == Ok(false) {
        return Err(path.to_owned());
    }
    let shortcut = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
    match shortcut
        .then(|| shell_open::shortcut_target(path))
        .flatten()
    {
        Some(target) if !is_across_network(&target) && is_here(&target) == Ok(false) => Err(target),
        _ => Ok(()),
    }
}

/// Whether `path` is on another computer, going by its drive or beginning alone (instant).
fn is_across_network(path: &Path) -> bool {
    match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::UNC(..) | Prefix::VerbatimUNC(..) => true,
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                drives::kind_of(char::from(letter)) == DriveKind::Network
            }
            _ => false,
        },
        _ => false,
    }
}

/// Opens the file at `path` to read all of it, start to end (`None` if its contents aren't on
/// this computer: reading would download them).
pub fn open_whole(path: &Path) -> Result<Option<std::fs::File>, FsError> {
    if !is_here(path)? {
        return Ok(None);
    }
    open_shared(path).map(Some).map_err(|e| {
        // Windows' own number tells "in use" from the rest.
        let code = e.raw_os_error().and_then(|code| u32::try_from(code).ok());
        code.map_or_else(|| e.into(), crate::errors::from_win32)
    })
}

/// Opens `path` for reading, never blocking other programs, read from the start.
fn open_shared(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(SHARE_ALL)
        .custom_flags(SEQUENTIAL_SCAN)
        .open(long_path::long(path))
}

/// Reads up to `limit` bytes from the start of the file at `path`.
pub fn read_start(path: &Path, limit: usize) -> Result<Start, FsError> {
    if !is_here(path)? {
        return Ok(Start::NotHere);
    }
    let file = open_shared(path)?;
    let mut bytes = Vec::new();
    // One byte more than asked for tells whether there's more.
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    let whole = bytes.len() <= limit;
    bytes.truncate(limit);
    Ok(Start::Read { bytes, whole })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_up_to_the_limit_and_says_whether_that_was_all() {
        let dir = tempfile::tempdir().expect("temp folder");
        let file = dir.path().join("a.txt");
        std::fs::write(&file, b"hello world").expect("written");
        assert_eq!(
            read_start(&file, 5),
            Ok(Start::Read {
                bytes: b"hello".to_vec(),
                whole: false
            })
        );
        assert_eq!(
            read_start(&file, 11),
            Ok(Start::Read {
                bytes: b"hello world".to_vec(),
                whole: true
            })
        );
    }

    #[test]
    fn a_file_open_for_writing_elsewhere_can_still_be_read_and_isnt_blocked() {
        let dir = tempfile::tempdir().expect("temp folder");
        let file = dir.path().join("log.txt");
        let mut writer = std::fs::File::create(&file).expect("created");
        std::io::Write::write_all(&mut writer, b"line").expect("written");
        assert!(matches!(read_start(&file, 100), Ok(Start::Read { .. })));
        std::io::Write::write_all(&mut writer, b" two").expect("still writable");
    }

    #[test]
    fn files_kept_elsewhere_are_not_read() {
        use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, SetFileAttributesW};
        use windows::core::PCWSTR;
        let dir = tempfile::tempdir().expect("temp folder");
        let file = dir.path().join("cloud.txt");
        std::fs::write(&file, b"far away").expect("written");
        let wide = long_path::wide(&file);
        // SAFETY: `wide` is null-terminated and outlives the call.
        unsafe { SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_ATTRIBUTE_OFFLINE) }
            .expect("marked offline");
        assert_eq!(read_start(&file, 100), Ok(Start::NotHere));
    }

    #[test]
    fn other_computers_are_told_by_the_path_alone() {
        for far in [r"\\nas\media\film.mkv", r"\\?\UNC\nas\media\film.mkv"] {
            assert!(is_across_network(Path::new(far)), "{far}");
        }
        let here = std::env::temp_dir();
        assert!(!is_across_network(&here));
        assert!(!is_across_network(&long_path::long(&here)));
    }

    #[test]
    fn missing_files_are_an_error() {
        let dir = tempfile::tempdir().expect("temp folder");
        assert_eq!(
            read_start(&dir.path().join("gone.txt"), 10),
            Err(FsError::NotFound)
        );
    }

    #[test]
    fn long_paths_work() {
        let dir = tempfile::tempdir().expect("temp folder");
        let mut deep = dir.path().to_path_buf();
        for _ in 0..12 {
            deep.push("a-folder-name-of-some-length");
        }
        std::fs::create_dir_all(long_path::long(&deep)).expect("made");
        let file = deep.join("x.txt");
        assert!(file.as_os_str().len() > 300);
        std::fs::write(long_path::long(&file), b"deep").expect("written");
        assert!(matches!(
            read_start(&file, 10),
            Ok(Start::Read { whole: true, .. })
        ));
    }
}
