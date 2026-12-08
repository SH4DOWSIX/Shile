//! Windows' change journal for one drive ("Quiet index" task 3), as an ordinary user may read it: the
//! real [`Journal`] behind the whole-PC search's catching up.
//!
//! NTFS notes every change in the journal, but for an ordinary user the notes never carry names, only
//! the number of the item and of the folder it's in. [`ChangeJournal::since`] turns those numbers
//! into paths, which Windows answers for whatever is still there:
//!
//! - every folder something was noted in;
//! - every folder made, moved or renamed (files aren't needed: their folder's listing shows them).
//!
//! An item that's gone can't be found by number, and needn't be: its own folder was noted too. One
//! that may not be looked at is somewhere the search list can't see into either. Any other trouble is
//! an error, and the drive is read in the ordinary way instead.
//!
//! **Only asks and reads.** Nothing here creates, changes or deletes a journal. The drive is opened
//! for each question and closed again, so it's never held open (Windows can dismount it). Only NTFS
//! drives: elsewhere the numbers work differently.

use std::collections::HashSet;
use std::ffi::c_void;
use std::fs::File;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use shile_core::search::index::{Journal, JournalError, JournalMark, Touched};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER,
    ERROR_JOURNAL_ENTRY_DELETED, ERROR_PATH_NOT_FOUND, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_ID_DESCRIPTOR, FILE_ID_DESCRIPTOR_0, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdType, GetFinalPathNameByHandleW,
    OpenFileById, SYNCHRONIZE, VOLUME_NAME_NONE,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_UNPRIVILEGED_USN_JOURNAL, READ_USN_JOURNAL_DATA_V0,
    USN_JOURNAL_DATA_V0, USN_REASON_FILE_CREATE, USN_REASON_RENAME_NEW_NAME,
    USN_REASON_RENAME_OLD_NAME,
};

use crate::errors::win32_code;
use crate::{drives, long_path};

/// Made, moved or renamed.
const MADE: u32 = USN_REASON_FILE_CREATE | USN_REASON_RENAME_OLD_NAME | USN_REASON_RENAME_NEW_NAME;
/// How much is read at a time: 256 KB, in 8-byte words (records are aligned to them).
const BUFFER_WORDS: usize = 256 * 1024 / 8;
/// A record's length without its name.
const RECORD_LEN: usize = 60;
/// Where NTFS keeps its own files (also ones being deleted): never in any listing.
const NTFS_OWN: &str = "$Extend";

/// One drive's change journal.
pub struct ChangeJournal {
    root: PathBuf,
}

impl ChangeJournal {
    /// The journal of the drive at `root` (`C:\`), if it's an NTFS drive with one. May be slow: call
    /// it off the UI thread.
    pub fn of(root: &Path) -> Option<Self> {
        if drives::file_system(root).as_deref() != Some("NTFS") {
            log::info!("{}: not NTFS, so no change journal", root.display());
            return None;
        }
        let journal = Self {
            root: root.to_owned(),
        };
        journal
            .newest()
            .inspect_err(|e| log::info!("{}: {e}", root.display()))
            .ok()?;
        Some(journal)
    }

    fn open(&self) -> Result<File, JournalError> {
        std::fs::OpenOptions::new()
            .access_mode((FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | SYNCHRONIZE).0)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(long_path::long(&self.root))
            .map_err(|e| JournalError::Unavailable(e.to_string()))
    }
}

impl Journal for ChangeJournal {
    fn newest(&self) -> Result<JournalMark, JournalError> {
        end_of(&state(&self.open()?)?)
    }

    fn since(
        &self,
        from: JournalMark,
        most: usize,
        stop: &AtomicBool,
    ) -> Result<(JournalMark, Touched), JournalError> {
        let root = self.open()?;
        let state = state(&root)?;
        let end = end_of(&state)?;
        check(from, &state)?;
        let noted = read(&root, from, end, most, stop)?;
        let paths = |ids: &HashSet<u64>| -> Result<Vec<String>, JournalError> {
            let mut found = Vec::new();
            for &id in ids {
                if stop.load(Ordering::Relaxed) {
                    return Err(JournalError::Stopped);
                }
                found.extend(path_of(&root, id)?);
            }
            Ok(found)
        };
        let touched = Touched {
            folders: paths(&noted.folders)?,
            made: paths(&noted.made)?,
            records: noted.records,
        };
        Ok((end, touched))
    }
}

/// The journal's number and positions.
fn state(root: &File) -> Result<USN_JOURNAL_DATA_V0, JournalError> {
    let mut data = USN_JOURNAL_DATA_V0::default();
    let mut got = 0;
    // SAFETY: the handle is open for the call; the output is `data`, with its size. The question
    // changes nothing.
    unsafe {
        DeviceIoControl(
            HANDLE(root.as_raw_handle()),
            FSCTL_QUERY_USN_JOURNAL,
            None,
            0,
            Some((&raw mut data).cast::<c_void>()),
            size_of::<USN_JOURNAL_DATA_V0>() as u32,
            Some(&mut got),
            None,
        )
    }
    .map_err(|e| JournalError::Unavailable(e.to_string()))?;
    if (got as usize) < size_of::<USN_JOURNAL_DATA_V0>() || data.UsnJournalID == 0 {
        return Err(JournalError::Unavailable("an incomplete answer".into()));
    }
    Ok(data)
}

/// Where the journal ends.
fn end_of(state: &USN_JOURNAL_DATA_V0) -> Result<JournalMark, JournalError> {
    Ok(JournalMark {
        journal: state.UsnJournalID,
        position: u64::try_from(state.NextUsn)
            .map_err(|e| JournalError::Unavailable(e.to_string()))?,
    })
}

/// Whether the journal still has everything from `from` on. (Windows itself says nothing about a
/// position past the end: there are just no records.)
fn check(from: JournalMark, state: &USN_JOURNAL_DATA_V0) -> Result<(), JournalError> {
    if from.journal != state.UsnJournalID {
        return Err(JournalError::OtherJournal);
    }
    match i64::try_from(from.position) {
        Ok(at) if at < state.FirstUsn.max(state.LowestValidUsn) => Err(JournalError::Dropped),
        Ok(at) if at <= state.NextUsn => Ok(()),
        _ => Err(JournalError::Ahead),
    }
}

/// The items noted, by number.
#[derive(Debug, Default, PartialEq, Eq)]
struct Noted {
    folders: HashSet<u64>,
    made: HashSet<u64>,
    records: usize,
}

/// Reads everything noted from `from` to `end` (or a little past it, which does no harm).
fn read(
    root: &File,
    from: JournalMark,
    end: JournalMark,
    most: usize,
    stop: &AtomicBool,
) -> Result<Noted, JournalError> {
    let mut noted = Noted::default();
    let mut buffer = vec![0_u64; BUFFER_WORDS];
    let mut at = from.position;
    while at < end.position {
        if stop.load(Ordering::Relaxed) {
            return Err(JournalError::Stopped);
        }
        let ask = READ_USN_JOURNAL_DATA_V0 {
            StartUsn: i64::try_from(at).map_err(|e| JournalError::Unclear(e.to_string()))?,
            ReasonMask: u32::MAX,
            ReturnOnlyOnClose: 0,
            Timeout: 0,
            BytesToWaitFor: 0,
            UsnJournalID: from.journal,
        };
        let mut got = 0;
        // SAFETY: the handle is open for the call, and both buffers are valid for the sizes given.
        // The journal is only read.
        unsafe {
            DeviceIoControl(
                HANDLE(root.as_raw_handle()),
                FSCTL_READ_UNPRIVILEGED_USN_JOURNAL,
                Some((&raw const ask).cast::<c_void>()),
                size_of::<READ_USN_JOURNAL_DATA_V0>() as u32,
                Some(buffer.as_mut_ptr().cast::<c_void>()),
                size_of_val(buffer.as_slice()) as u32,
                Some(&mut got),
                None,
            )
        }
        .map_err(|e| match win32_code(&e) {
            // Dropped while it was being read.
            Some(code) if code == ERROR_JOURNAL_ENTRY_DELETED.0 => JournalError::Dropped,
            _ => JournalError::Unavailable(e.to_string()),
        })?;
        let bytes: Vec<u8> = buffer
            .iter()
            .flat_map(|word| word.to_ne_bytes())
            .take(got as usize)
            .collect();
        let next = take_records(&bytes, &mut noted)?;
        if noted.records > most {
            return Err(JournalError::TooMuch);
        }
        if next <= at {
            return Err(JournalError::Unclear("the journal ended too soon".into()));
        }
        at = next;
    }
    Ok(noted)
}

/// Adds the records in one answer to `noted`; gives the position to go on from. Only version 2
/// records, the ones asked for, are understood.
fn take_records(bytes: &[u8], noted: &mut Noted) -> Result<u64, JournalError> {
    let odd = || JournalError::Unclear("a record isn't as expected".into());
    let (next, mut rest) = bytes.split_first_chunk::<8>().ok_or_else(odd)?;
    while !rest.is_empty() {
        let len = u32::from_le_bytes(field(rest, 0).ok_or_else(odd)?) as usize;
        if len < RECORD_LEN || len > rest.len() {
            return Err(odd());
        }
        let (record, after) = rest.split_at(len);
        let version = u16::from_le_bytes(field(record, 4).ok_or_else(odd)?);
        if version != 2 {
            return Err(odd());
        }
        let item = u64::from_le_bytes(field(record, 8).ok_or_else(odd)?);
        let folder = u64::from_le_bytes(field(record, 16).ok_or_else(odd)?);
        let reason = u32::from_le_bytes(field(record, 40).ok_or_else(odd)?);
        let attributes = u32::from_le_bytes(field(record, 52).ok_or_else(odd)?);
        noted.folders.insert(folder);
        // With no attributes given, it might be a folder.
        let maybe_folder = attributes == 0 || attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
        if maybe_folder && reason & MADE != 0 {
            noted.made.insert(item);
        }
        noted.records += 1;
        rest = after;
    }
    u64::try_from(i64::from_le_bytes(*next)).map_err(|e| JournalError::Unclear(e.to_string()))
}

/// The `N` bytes at `from`.
fn field<const N: usize>(bytes: &[u8], from: usize) -> Option<[u8; N]> {
    bytes.get(from..from + N)?.try_into().ok()
}

/// Where the item numbered `id` on `root`'s drive is now, below the root (`""` for the root itself).
/// `None` if it's gone, may not be looked at, or is nothing the search list would hold.
fn path_of(root: &File, id: u64) -> Result<Option<String>, JournalError> {
    let which = FILE_ID_DESCRIPTOR {
        dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32,
        Type: FileIdType,
        Anonymous: FILE_ID_DESCRIPTOR_0 {
            FileId: id.cast_signed(),
        },
    };
    // SAFETY: the drive's handle is open for the call; `which` is a complete descriptor of the size
    // and kind it says. Only the item's attributes are asked for (a link itself, not where it leads).
    let item = unsafe {
        OpenFileById(
            HANDLE(root.as_raw_handle()),
            &raw const which,
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
        )
    };
    let item = match item {
        // SAFETY: the handle was just opened here and is owned by nothing else.
        Ok(item) => File::from(unsafe { OwnedHandle::from_raw_handle(item.0) }),
        Err(e) if is_gone_or_denied(&e) => return Ok(None),
        Err(e) => return Err(JournalError::Unclear(e.to_string())),
    };
    let mut text = vec![0_u16; 512];
    loop {
        // SAFETY: the handle is open for the call; the buffer's length is passed with it.
        let len = unsafe {
            GetFinalPathNameByHandleW(HANDLE(item.as_raw_handle()), &mut text, VOLUME_NAME_NONE)
        } as usize;
        if len == 0 {
            let e = windows::core::Error::from_thread();
            // Deleted since it was opened.
            return if is_gone_or_denied(&e) {
                Ok(None)
            } else {
                Err(JournalError::Unclear(e.to_string()))
            };
        }
        if let Some(path) = text.get(..len).filter(|_| len < text.len()) {
            return Ok(below_root(path));
        }
        text.resize(len + 1, 0);
    }
}

/// Windows' answers for an item that no longer exists (an unknown number is an "invalid parameter")
/// or that this user may not look at.
fn is_gone_or_denied(error: &windows::core::Error) -> bool {
    win32_code(error).is_some_and(|code| {
        [
            ERROR_INVALID_PARAMETER,
            ERROR_FILE_NOT_FOUND,
            ERROR_PATH_NOT_FOUND,
            ERROR_ACCESS_DENIED,
        ]
        .iter()
        .any(|known| known.0 == code)
    })
}

/// `\Docs\new` as the index writes it, `Docs\new`. `None` for names that aren't valid Unicode (the
/// index leaves those out, with their contents) and NTFS' own files.
fn below_root(path: &[u16]) -> Option<String> {
    let path = String::from_utf16(path).ok()?;
    let below = path.strip_prefix('\\')?;
    let first = below.split('\\').next().unwrap_or_default();
    (!first.eq_ignore_ascii_case(NTFS_OWN)).then(|| below.to_owned())
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn record(version: u16, item: u64, folder: u64, reason: u32, attributes: u32) -> Vec<u8> {
        let mut out = vec![0_u8; 64];
        out[0..4].copy_from_slice(&64_u32.to_le_bytes());
        out[4..6].copy_from_slice(&version.to_le_bytes());
        out[8..16].copy_from_slice(&item.to_le_bytes());
        out[16..24].copy_from_slice(&folder.to_le_bytes());
        out[40..44].copy_from_slice(&reason.to_le_bytes());
        out[52..56].copy_from_slice(&attributes.to_le_bytes());
        out
    }

    fn answer(next: i64, records: &[Vec<u8>]) -> Vec<u8> {
        let mut out = next.to_le_bytes().to_vec();
        out.extend(records.iter().flatten());
        out
    }

    #[test]
    fn records_give_the_folders_to_look_at() {
        let mut noted = Noted::default();
        let bytes = answer(
            500,
            &[
                // A file made, a folder renamed, a folder's date, one with nothing said about it.
                record(2, 1, 10, USN_REASON_FILE_CREATE, 0x20),
                record(2, 2, 10, USN_REASON_RENAME_NEW_NAME, 0x10),
                record(2, 3, 11, 0x8000, 0x10),
                record(2, 4, 12, USN_REASON_FILE_CREATE, 0),
            ],
        );
        assert_eq!(take_records(&bytes, &mut noted), Ok(500));
        assert_eq!(noted.folders, HashSet::from([10, 11, 12]));
        assert_eq!(noted.made, HashSet::from([2, 4]));
        assert_eq!(noted.records, 4);
    }

    #[test]
    fn records_that_arent_understood_are_never_skipped() {
        let good = record(2, 1, 10, 0x100, 0x20);
        let mut cut = answer(1, std::slice::from_ref(&good));
        cut.truncate(40);
        let mut endless = good.clone();
        endless[0..4].copy_from_slice(&0_u32.to_le_bytes());
        for odd in [
            Vec::new(),
            cut,
            answer(1, &[endless]),
            answer(1, &[good.clone(), record(3, 1, 10, 0x100, 0x20)]),
            answer(-1, &[good]),
        ] {
            assert!(matches!(
                take_records(&odd, &mut Noted::default()),
                Err(JournalError::Unclear(_))
            ));
        }
    }

    #[test]
    fn a_position_the_journal_doesnt_have_is_noticed() {
        let state = USN_JOURNAL_DATA_V0 {
            UsnJournalID: 7,
            FirstUsn: 100,
            NextUsn: 200,
            ..USN_JOURNAL_DATA_V0::default()
        };
        let at = |journal, position| check(JournalMark { journal, position }, &state);
        assert_eq!(at(7, 100), Ok(()));
        assert_eq!(at(7, 200), Ok(()));
        assert_eq!(at(7, 99), Err(JournalError::Dropped));
        assert_eq!(at(7, 201), Err(JournalError::Ahead));
        assert_eq!(at(7, u64::MAX), Err(JournalError::Ahead));
        assert_eq!(at(8, 150), Err(JournalError::OtherJournal));
    }

    #[test]
    fn paths_are_below_the_root() {
        let below = |text: &str| below_root(&text.encode_utf16().collect::<Vec<_>>());
        assert_eq!(below(r"\").as_deref(), Some(""));
        assert_eq!(below(r"\Docs\Café").as_deref(), Some(r"Docs\Café"));
        assert_eq!(below(r"\$Extend\$Deleted\1"), None);
        assert_eq!(below_root(&[u16::from(b'\\'), 0xd800]), None);
    }

    /// On the real drive of the temporary folder, if it has a journal.
    #[test]
    fn real_changes_are_found() {
        let dir = tempfile::tempdir().expect("temp folder");
        // Its real path, as Windows answers (no short names).
        let real = std::fs::canonicalize(dir.path()).expect("real path");
        let text = real.to_str().expect("plain path").to_owned();
        let Some((drive, below)) = text
            .strip_prefix(r"\\?\")
            .and_then(|path| path.split_once('\\'))
        else {
            return;
        };
        let Some(journal) = ChangeJournal::of(Path::new(&format!("{drive}\\"))) else {
            return; // Not on an NTFS drive with a journal.
        };
        std::fs::create_dir(real.join("old")).expect("made");
        std::fs::create_dir(real.join("quiet")).expect("made");
        let from = journal.newest().expect("the journal's end");
        std::fs::write(real.join(r"old\a.txt"), "a").expect("written");
        std::fs::rename(real.join("old"), real.join("new")).expect("renamed");
        std::fs::create_dir(real.join("brief")).expect("made");
        std::fs::remove_dir(real.join("brief")).expect("removed");
        let go = AtomicBool::new(false);
        // The rest of the PC writes to the journal too, so a busy moment is tried again.
        let deadline = Instant::now() + Duration::from_secs(10);
        let (end, touched) = loop {
            match journal.since(from, 1_000_000, &go) {
                Ok(found) => break found,
                Err(e) => assert!(Instant::now() < deadline, "{e}"),
            }
        };
        assert!(end.position > from.position);
        let has = |list: &[String], path: &str| list.iter().any(|p| p == path);
        assert!(has(&touched.folders, below), "the folder itself");
        assert!(has(&touched.folders, &format!(r"{below}\new")));
        assert!(has(&touched.made, &format!(r"{below}\new")));
        for path in ["old", "quiet", "brief"] {
            let path = format!(r"{below}\{path}");
            assert!(!has(&touched.folders, &path) && !has(&touched.made, &path));
        }
        assert_eq!(journal.since(from, 0, &go), Err(JournalError::TooMuch));
        go.store(true, Ordering::Relaxed);
        assert_eq!(journal.since(from, 100, &go), Err(JournalError::Stopped));
    }
}
