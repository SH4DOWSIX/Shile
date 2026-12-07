//! The number Windows gives every file and folder on an NTFS drive, which stays the same when it's
//! renamed or moved on that drive: how a tagged item is found again after another program moved it
//! ([`shile_core::tags`]).
//!
//! Written as text (`volume:file`, in hexadecimal) so it can be kept in Shile's own file. Only NTFS
//! and ReFS drives: elsewhere the numbers are used again for other files, so they'd lead to the
//! wrong one. Read-only: items are opened only to read their attributes, which never downloads an
//! online-only file or stands in another program's way.

use std::fs::File;
use std::os::windows::ffi::OsStringExt as _;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::path::{Component, Path, PathBuf, Prefix};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    ExtendedFileIdType, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_128,
    FILE_ID_DESCRIPTOR, FILE_ID_DESCRIPTOR_0, FILE_ID_INFO, FILE_READ_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdInfo,
    GETFINALPATHNAMEBYHANDLE_FLAGS, GetFileInformationByHandleEx, GetFinalPathNameByHandleW,
    GetVolumeInformationByHandleW, OpenFileById,
};

use crate::long_path;

/// What the item at `path` is known by on its drive. `None` if it's not there, or its drive's
/// numbers can't be relied on.
pub fn of(path: &Path) -> Option<String> {
    let item = open(path)?;
    if !keeps_numbers(&item) {
        return None;
    }
    let (volume, file) = numbers(&item)?;
    Some(format!("{volume:x}:{file:x}"))
}

/// Where the item known by `id`, last seen at `last_path`, is now. `None` if it's gone, in the
/// Recycle Bin, or its drive isn't the one at that letter any more.
pub fn find(id: &str, last_path: &Path) -> Option<PathBuf> {
    let (volume, file) = id.split_once(':')?;
    let volume = u64::from_str_radix(volume, 16).ok()?;
    let file = u128::from_str_radix(file, 16).ok()?;
    let root = open(&drive_root(last_path)?)?;
    if !keeps_numbers(&root) || numbers(&root)?.0 != volume {
        return None;
    }
    let wanted = FILE_ID_DESCRIPTOR {
        dwSize: u32::try_from(std::mem::size_of::<FILE_ID_DESCRIPTOR>()).ok()?,
        Type: ExtendedFileIdType,
        Anonymous: FILE_ID_DESCRIPTOR_0 {
            ExtendedFileId: FILE_ID_128 {
                Identifier: file.to_le_bytes(),
            },
        },
    };
    // SAFETY: the drive's handle is open for the call; `wanted` is a complete descriptor of the
    // size it says, holding the kind of id it says.
    let found = unsafe {
        OpenFileById(
            HANDLE(root.as_raw_handle()),
            &raw const wanted,
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
        )
    }
    .ok()?;
    // SAFETY: the handle was just opened here and is owned by nothing else.
    let found = File::from(unsafe { OwnedHandle::from_raw_handle(found.0) });
    let path = path_of(&found)?;
    let in_bin = path
        .components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case("$Recycle.Bin"));
    (!in_bin).then_some(path)
}

/// Opens an item (a file, a folder, or a link itself) to read its facts only.
fn open(path: &Path) -> Option<File> {
    std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(long_path::long(path))
        .ok()
}

/// `C:\` for a path on a drive with a letter.
fn drive_root(path: &Path) -> Option<PathBuf> {
    match path.components().next()? {
        Component::Prefix(prefix) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                Some(PathBuf::from(format!("{}:\\", char::from(letter))))
            }
            _ => None,
        },
        _ => None,
    }
}

/// The numbers of an open item: its drive's and its own.
fn numbers(item: &File) -> Option<(u64, u128)> {
    let mut info = FILE_ID_INFO::default();
    // SAFETY: the handle is open for the call; `info` is a local of the size passed, the kind of
    // record asked for.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(item.as_raw_handle()),
            FileIdInfo,
            (&raw mut info).cast(),
            u32::try_from(std::mem::size_of::<FILE_ID_INFO>()).ok()?,
        )
    }
    .ok()?;
    Some((
        info.VolumeSerialNumber,
        u128::from_le_bytes(info.FileId.Identifier),
    ))
}

/// Whether an open item's drive never gives a number to another file.
fn keeps_numbers(item: &File) -> bool {
    let mut name = [0u16; 32];
    // SAFETY: the handle is open for the call; `name` is a writable buffer whose length is passed
    // with it.
    let read = unsafe {
        GetVolumeInformationByHandleW(
            HANDLE(item.as_raw_handle()),
            None,
            None,
            None,
            None,
            Some(&mut name),
        )
    };
    let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    read.is_ok()
        && matches!(
            String::from_utf16_lossy(&name[..len]).as_str(),
            "NTFS" | "ReFS"
        )
}

/// An open item's path, as it's written everywhere else in Shile (no `\\?\`).
fn path_of(item: &File) -> Option<PathBuf> {
    // The longest a path can be.
    let mut buffer = vec![0u16; 32_768];
    // SAFETY: the handle is open for the call; the buffer's length is passed with it.
    let len = unsafe {
        GetFinalPathNameByHandleW(
            HANDLE(item.as_raw_handle()),
            &mut buffer,
            GETFINALPATHNAMEBYHANDLE_FLAGS(0),
        )
    };
    let text = buffer.get(..usize::try_from(len).ok()?)?;
    let prefix: Vec<u16> = r"\\?\".encode_utf16().collect();
    let path = text.strip_prefix(prefix.as_slice())?;
    let path = PathBuf::from(std::ffi::OsString::from_wide(path));
    // A drive without a letter isn't a place Shile shows.
    drive_root(&path).is_some().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_renamed_and_moved_item_is_found_by_its_number() {
        let dir = tempfile::tempdir().expect("temp folder");
        // The folder's real path: the one Windows answers with (no short names or links).
        let real = path_of(&open(dir.path()).expect("opens")).expect("a path");
        let old = real.join("old.txt");
        std::fs::write(&old, b"x").expect("written");
        let Some(id) = of(&old) else {
            return; // The temporary folder isn't on an NTFS drive.
        };
        assert_eq!(find(&id, &old), Some(old.clone()));
        let sub = real.join("sub");
        std::fs::create_dir(&sub).expect("made");
        let new = sub.join("new.txt");
        std::fs::rename(&old, &new).expect("moved");
        assert_eq!(of(&old), None);
        assert_eq!(of(&new), Some(id.clone()));
        assert_eq!(find(&id, &old), Some(new.clone()));
        // Another file under the old name is another item.
        std::fs::write(&old, b"y").expect("written");
        assert_ne!(of(&old), Some(id.clone()));
        std::fs::remove_file(&new).expect("deleted");
        assert_eq!(find(&id, &old), None);
        // Folders too.
        let id = of(&sub).expect("a folder's number");
        let moved = real.join("moved");
        std::fs::rename(&sub, &moved).expect("renamed");
        assert_eq!(find(&id, &sub), Some(moved));
    }

    #[test]
    fn nonsense_finds_nothing() {
        let here = Path::new(r"C:\x.txt");
        for id in ["", "7", "zz:1", "0:0", "1:ffffffff"] {
            assert_eq!(find(id, here), None, "{id}");
        }
        assert_eq!(find("1:1", Path::new(r"\\server\share\x")), None);
    }
}
