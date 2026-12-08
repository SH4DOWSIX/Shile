//! Making shortcut files (`.lnk`, Phase 3 task 9c) with Windows' own shortcut object, the one
//! Explorer uses, so the shortcut works everywhere a shortcut does.
//!
//! **Never overwrites** (rule S2): the shortcut is put together in memory first, then written to a
//! file that's created only if no item has that name (`create_new`). If writing fails part-way,
//! the part-written file (which Shile itself just made) is taken away again, so no broken
//! shortcut is left behind (S4). The item the shortcut leads to is only looked at, never changed.

use std::io::Write as _;
use std::os::windows::ffi::OsStrExt as _;
use std::path::Path;

use shile_core::FsError;
use shile_core::file_ops::Done;
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistStream};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface as _, PCWSTR};

use crate::errors::to_fs_error;

/// Makes a shortcut at `at` leading to `leads_to` (a file, folder, drive or share). Fails with
/// [`FsError::AlreadyExists`] if anything is already called `at`. Call on a thread with COM set
/// up (the file-operation threads).
pub(crate) fn make(at: &Path, leads_to: &Path) -> Result<Done, FsError> {
    make_with(at, leads_to, "")
}

/// The same, for a program that's started with `arguments`.
pub(crate) fn make_with(at: &Path, leads_to: &Path, arguments: &str) -> Result<Done, FsError> {
    // Windows would happily make a shortcut to nothing.
    if leads_to.symlink_metadata().is_err() && !leads_to.exists() {
        return Err(FsError::NotFound);
    }
    let bytes = shortcut_bytes(leads_to, arguments).map_err(|e| to_fs_error(&e))?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(at)?;
    let written = file.write_all(&bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written {
        // Only the file just made here (create_new guarantees it was nobody else's).
        if let Err(gone) = std::fs::remove_file(at) {
            log::warn!("a part-written shortcut stays at {}: {gone}", at.display());
        }
        return Err(e.into());
    }
    Ok(Done::at(at))
}

/// The contents of a shortcut file leading to `leads_to` with `arguments`, put together in memory.
fn shortcut_bytes(leads_to: &Path, arguments: &str) -> windows::core::Result<Vec<u8>> {
    let target: Vec<u16> = leads_to.as_os_str().encode_wide().chain([0]).collect();
    // The program's starting folder: the folder the item is in, as Explorer sets it.
    let folder: Option<Vec<u16>> = leads_to
        .parent()
        .map(|p| p.as_os_str().encode_wide().chain([0]).collect());
    // SAFETY: standard COM creation on a COM-initialised thread; every string passed is
    // null-terminated and outlives its call; the stream owns its memory (freed when released),
    // which is only read while locked.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(PCWSTR(target.as_ptr()))?;
        if !arguments.is_empty() {
            link.SetArguments(&HSTRING::from(arguments))?;
        }
        if let Some(folder) = &folder {
            link.SetWorkingDirectory(PCWSTR(folder.as_ptr()))?;
        }
        let persist: IPersistStream = link.cast()?;
        let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
        persist.Save(&stream, true)?;
        // The stream's memory may be bigger than what was written: the written length is where
        // the stream stands now.
        let mut written = 0u64;
        stream.Seek(
            0,
            windows::Win32::System::Com::STREAM_SEEK_CUR,
            Some(&raw mut written),
        )?;
        let memory = GetHGlobalFromStream(&stream)?;
        let size = GlobalSize(memory);
        let start = GlobalLock(memory).cast::<u8>();
        if start.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        let len = usize::try_from(written).unwrap_or(size).min(size);
        let bytes = std::slice::from_raw_parts(start, len).to_vec();
        // "Failure" with no error just means the memory is unlocked now.
        let _unlocked = GlobalUnlock(memory);
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_is_made_and_leads_to_its_item_without_replacing_anything() {
        crate::shell_open::com();
        let dir = tempfile::tempdir().expect("temp");
        let item = dir.path().join("notes.txt");
        std::fs::write(&item, "keep me").expect("write");
        let folder = dir.path().join("Projects");
        std::fs::create_dir(&folder).expect("mkdir");

        let link = dir.path().join("notes.txt - Shortcut.lnk");
        assert_eq!(make(&link, &item), Ok(Done::at(&link)));
        let (target, is_folder) = crate::shell_open::shortcut_details(&link).expect("readable");
        assert_eq!(target, item);
        assert!(!is_folder);
        assert_eq!(std::fs::read_to_string(&item).expect("item"), "keep me");

        let to_folder = dir.path().join("Projects - Shortcut.lnk");
        make(&to_folder, &folder).expect("folder shortcut");
        let (target, is_folder) =
            crate::shell_open::shortcut_details(&to_folder).expect("readable");
        assert_eq!(target, folder);
        assert!(is_folder);

        // A name already taken is refused, and what's there is untouched.
        let taken = dir.path().join("taken.lnk");
        std::fs::write(&taken, "precious").expect("write");
        assert_eq!(make(&taken, &item), Err(FsError::AlreadyExists));
        // Nor is a shortcut made to an item that isn't there.
        let nowhere = dir.path().join("gone.txt - Shortcut.lnk");
        assert_eq!(
            make(&nowhere, &dir.path().join("gone.txt")),
            Err(FsError::NotFound)
        );
        assert!(!nowhere.exists());
        assert_eq!(std::fs::read_to_string(&taken).expect("kept"), "precious");
    }

    #[test]
    fn a_shortcut_to_a_drive_works() {
        crate::shell_open::com();
        let dir = tempfile::tempdir().expect("temp");
        let link = dir.path().join("Drive (C) - Shortcut.lnk");
        make(&link, Path::new(r"C:\")).expect("drive shortcut");
        let (target, is_folder) = crate::shell_open::shortcut_details(&link).expect("readable");
        assert_eq!(target, Path::new(r"C:\"));
        assert!(is_folder);
    }
}
