//! Changes made to an item where it is (Phase 4 task 6b): its Read-only / Hidden marks, and its
//! "downloaded from the internet" note (unblocking, and putting the note back for undo).
//! Windows' copy engine can't do these, so Shile makes them itself, one item at a time.
//!
//! Nothing here touches a file's contents, and nothing is ever replaced:
//! - A mark is one attribute bit changed; every other attribute is passed back as it was (so a
//!   OneDrive file stays pinned or online-only, say).
//! - Unblocking deletes only the `Zone.Identifier` stream, never the file (Windows deletes a
//!   stream alone when given `file:stream`).
//! - Putting a note back makes a new stream (`create_new`: refused if one is there) and then
//!   restores the file's modified and opened dates, which writing a stream would change.
//! - Windows won't change a read-only file's streams, so for unblocking and putting a note back a
//!   read-only mark is lifted for that moment and put back afterwards, whatever happens.

use std::ffi::OsString;
use std::io::Write as _;
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::Path;
use std::time::SystemTime;

use shile_core::FsError;
use shile_core::file_ops::{Action, Done, Mark};
use windows::Win32::Storage::FileSystem::{
    DeleteFileW, FILE_FLAGS_AND_ATTRIBUTES, GetFileAttributesW, INVALID_FILE_ATTRIBUTES,
    SetFileAttributesW,
};
use windows::core::PCWSTR;

use crate::errors::to_fs_error;
use crate::long_path;

/// The name of the stream holding the note.
const NOTE_STREAM: &str = ":Zone.Identifier";

/// Attribute bits (from `winnt.h`).
const READONLY: u32 = 0x1;
const HIDDEN: u32 = 0x2;
/// Windows turns this on by itself whenever a file is made or its contents are written to.
const ARCHIVE: u32 = 0x20;
/// "No other attributes": what Windows wants when none are left.
const NORMAL: u32 = 0x80;

/// `FILE_WRITE_ATTRIBUTES`: opened to set the dates back only, never the contents.
const WRITE_ATTRIBUTES: u32 = 0x100;
/// `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`: never in another program's way.
const SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;

/// Carries out one in-place action (`None` if `action` isn't one).
pub(super) fn perform(action: &Action) -> Option<Result<Done, FsError>> {
    let result = match action {
        Action::SetMark { item, mark, on } => set_mark(item, *mark, *on),
        Action::Unblock { item, .. } => unblock(item),
        Action::Block { item, note } => block(item, note),
        _ => return None,
    };
    let item = action.in_place()?;
    Some(result.map(|()| Done::at(item)))
}

/// Turns `mark` on or off for the item at `item`, leaving its other attributes as they are.
fn set_mark(item: &Path, mark: Mark, on: bool) -> Result<(), FsError> {
    let bit = match mark {
        Mark::ReadOnly => READONLY,
        Mark::Hidden => HIDDEN,
    };
    let now = attributes(item)?;
    let wanted = if on { now | bit } else { now & !bit };
    if wanted == now {
        return Ok(());
    }
    set_attributes(item, wanted)
}

/// Marks the file at `item`, which Shile just made itself, so that [`changed_since`] can tell
/// later whether anything wrote to it; `read_only` as asked.
pub(super) fn settle(item: &Path, read_only: bool) -> Result<(), FsError> {
    let now = attributes(item)? & !(ARCHIVE | NORMAL | READONLY);
    set_attributes(item, if read_only { now | READONLY } else { now })
}

/// Whether the file at `item` was written to (or replaced by another) since it was [`settle`]d.
pub(super) fn changed_since(item: &Path) -> Result<bool, FsError> {
    Ok(attributes(item)? & ARCHIVE != 0)
}

/// Lifts the read-only mark off the file at `item`, if it has one, while `work` (deleting it) is
/// done, and puts it back if the file is still there. Says whether the file is gone.
pub(super) fn writable_for(item: &Path, work: impl FnOnce() -> std::io::Result<()>) -> bool {
    let before = attributes(item).unwrap_or(0);
    if before & READONLY != 0
        && let Err(e) = set_attributes(item, before & !READONLY)
    {
        log::debug!("a read-only mark couldn't be lifted: {e}");
    }
    let gone = match work() {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    };
    if !gone
        && before & READONLY != 0
        && let Err(e) = set_attributes(item, before)
    {
        log::debug!("a read-only mark couldn't be put back: {e}");
    }
    gone
}

/// Takes the note away from the file at `item` (its contents are untouched).
fn unblock(item: &Path) -> Result<(), FsError> {
    // It must still be there: deleting the stream of a missing file is "not found" anyway, but
    // this says so for the file, not the note.
    let before = attributes(item)?;
    with_read_only_lifted(item, before, || delete_note(item))
}

/// Gives the file at `item` this note, if it has none (a note there is never replaced), keeping
/// its dates as they were. Once the note is written the action has happened, so dates that can't
/// be put back are only logged: reporting a failure would lose the record of the note, and with
/// it undo and redo.
fn block(item: &Path, note: &[u8]) -> Result<(), FsError> {
    let before = attributes(item)?;
    let meta = std::fs::metadata(long_path::long(item))?;
    let dates = (meta.modified().ok(), meta.accessed().ok());
    with_read_only_lifted(item, before, || {
        write_note(item, note)?;
        if let Err(e) = set_dates(item, dates) {
            log::warn!("a file's dates couldn't be put back after its download note: {e}");
        }
        Ok(())
    })
}

/// Does `work` on the item at `item` (whose attributes are `before`): Windows won't change a
/// read-only file's streams, so a read-only mark is lifted for that moment and put back on
/// afterwards, whatever happened.
fn with_read_only_lifted(
    item: &Path,
    before: u32,
    work: impl FnOnce() -> Result<(), FsError>,
) -> Result<(), FsError> {
    if before & READONLY == 0 {
        return work();
    }
    set_attributes(item, before & !READONLY)?;
    let worked = work();
    let put_back = set_attributes(item, before);
    if let Err(e) = &put_back {
        log::error!("a read-only mark couldn't be put back: {e}");
    }
    worked.and(put_back)
}

/// Deletes the note's stream (only the stream: Windows deletes a stream alone when named).
fn delete_note(item: &Path) -> Result<(), FsError> {
    let stream = wide(&note_stream(item));
    // SAFETY: `stream` is a null-terminated wide string that outlives the call.
    unsafe { DeleteFileW(PCWSTR(stream.as_ptr())) }.map_err(|e| to_fs_error(&e))
}

/// Writes `note` as a new stream (refused if there's one). A stream left part-written is taken
/// away again, so there's never half a note (S4).
pub(super) fn write_note(item: &Path, note: &[u8]) -> Result<(), FsError> {
    let mut stream = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(note_stream(item))?;
    let written = stream.write_all(note).and_then(|()| stream.flush());
    drop(stream);
    if let Err(e) = written {
        // It's the stream just made, so it's this one's to take away.
        if let Err(left) = delete_note(item) {
            log::warn!("a part-written download note couldn't be taken away: {left}");
        }
        return Err(e.into());
    }
    Ok(())
}

/// Sets the file's modified and opened dates back to `dates` (those known).
fn set_dates(item: &Path, dates: (Option<SystemTime>, Option<SystemTime>)) -> Result<(), FsError> {
    let mut times = std::fs::FileTimes::new();
    if let Some(modified) = dates.0 {
        times = times.set_modified(modified);
    }
    if let Some(accessed) = dates.1 {
        times = times.set_accessed(accessed);
    }
    let file = std::fs::OpenOptions::new()
        .access_mode(WRITE_ATTRIBUTES)
        .share_mode(SHARE_ALL)
        .open(long_path::long(item))?;
    file.set_times(times)?;
    Ok(())
}

/// The item's attributes as Windows keeps them.
fn attributes(item: &Path) -> Result<u32, FsError> {
    let path = long_path::wide(item);
    // SAFETY: `path` is a null-terminated wide string that outlives the call.
    let attributes = unsafe { GetFileAttributesW(PCWSTR(path.as_ptr())) };
    if attributes == INVALID_FILE_ATTRIBUTES {
        return Err(to_fs_error(&windows::core::Error::from_thread()));
    }
    Ok(attributes)
}

/// Gives the item exactly these attributes (Windows ignores the bits it doesn't set this way,
/// such as "folder").
fn set_attributes(item: &Path, attributes: u32) -> Result<(), FsError> {
    let path = long_path::wide(item);
    let attributes = if attributes == 0 { NORMAL } else { attributes };
    // SAFETY: `path` is a null-terminated wide string that outlives the call.
    unsafe { SetFileAttributesW(PCWSTR(path.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(attributes)) }
        .map_err(|e| to_fs_error(&e))
}

/// The note's stream for the file at `item` (long-path form).
fn note_stream(item: &Path) -> OsString {
    let mut stream = long_path::long(item).into_os_string();
    stream.push(NOTE_STREAM);
    stream
}

/// `text` as a null-terminated wide string.
fn wide(text: &OsString) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

/// The note kept beside the file at `item`, if it has one (for [`crate::WindowsFs`]).
pub(crate) fn read_note(item: &Path) -> Result<Option<Vec<u8>>, FsError> {
    shile_core::fs::read_note_stream(&note_stream(item))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.com/a.exe\r\n";

    fn file_with_note() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("temp folder");
        let file = dir.path().join("a.exe");
        std::fs::write(&file, b"contents").expect("written");
        std::fs::write(note_stream(&file), NOTE).expect("note written");
        (dir, file)
    }

    fn act(action: &Action) -> Result<Done, FsError> {
        perform(action).expect("an in-place action")
    }

    #[test]
    fn marks_turn_on_and_off_and_leave_the_rest() {
        let (_dir, file) = file_with_note();
        let mark = |mark, on| Action::SetMark {
            item: file.clone(),
            mark,
            on,
        };
        let before = attributes(&file).expect("attributes");
        act(&mark(Mark::Hidden, true)).expect("hidden");
        act(&mark(Mark::ReadOnly, true)).expect("read-only");
        assert_eq!(
            attributes(&file).expect("attributes"),
            before | HIDDEN | READONLY
        );
        act(&mark(Mark::ReadOnly, false)).expect("not read-only");
        act(&mark(Mark::Hidden, false)).expect("not hidden");
        assert_eq!(attributes(&file).expect("attributes"), before);
        assert_eq!(std::fs::read(&file).expect("read"), b"contents");
        assert_eq!(read_note(&file), Ok(Some(NOTE.to_vec())));
    }

    #[test]
    fn a_folder_can_be_hidden_and_shown() {
        let dir = tempfile::tempdir().expect("temp folder");
        let folder = dir.path().join("sub");
        std::fs::create_dir(&folder).expect("folder made");
        let hide = |on| Action::SetMark {
            item: folder.clone(),
            mark: Mark::Hidden,
            on,
        };
        act(&hide(true)).expect("hidden");
        assert_ne!(attributes(&folder).expect("attributes") & HIDDEN, 0);
        act(&hide(false)).expect("shown");
        assert_eq!(attributes(&folder).expect("attributes") & HIDDEN, 0);
    }

    #[test]
    fn unblocking_and_blocking_again_keep_the_contents_and_dates() {
        let (_dir, file) = file_with_note();
        let old = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        set_dates(&file, (Some(old), None)).expect("dated");
        act(&Action::Unblock {
            item: file.clone(),
            note: NOTE.to_vec(),
        })
        .expect("unblocked");
        assert_eq!(read_note(&file), Ok(None));
        act(&Action::Block {
            item: file.clone(),
            note: NOTE.to_vec(),
        })
        .expect("blocked again");
        assert_eq!(read_note(&file), Ok(Some(NOTE.to_vec())));
        assert_eq!(std::fs::read(&file).expect("read"), b"contents");
        let modified = std::fs::metadata(&file)
            .and_then(|m| m.modified())
            .expect("date");
        assert_eq!(modified, old, "putting the note back keeps the date");
    }

    #[test]
    fn a_note_is_never_replaced() {
        let (_dir, file) = file_with_note();
        let other = act(&Action::Block {
            item: file.clone(),
            note: b"[ZoneTransfer]\r\nZoneId=4\r\n".to_vec(),
        });
        assert_eq!(other, Err(FsError::AlreadyExists));
        assert_eq!(read_note(&file), Ok(Some(NOTE.to_vec())));
    }

    #[test]
    fn a_read_only_file_can_be_unblocked_and_blocked_again_and_stays_read_only() {
        let (_dir, file) = file_with_note();
        act(&Action::SetMark {
            item: file.clone(),
            mark: Mark::ReadOnly,
            on: true,
        })
        .expect("read-only");
        act(&Action::Unblock {
            item: file.clone(),
            note: NOTE.to_vec(),
        })
        .expect("unblocked");
        act(&Action::Block {
            item: file.clone(),
            note: NOTE.to_vec(),
        })
        .expect("blocked again");
        assert_eq!(read_note(&file), Ok(Some(NOTE.to_vec())));
        assert_ne!(attributes(&file).expect("attributes") & READONLY, 0);
        // Let the temp folder go.
        set_attributes(&file, attributes(&file).expect("attributes") & !READONLY)
            .expect("writable again");
    }

    #[test]
    fn missing_files_are_not_found() {
        let dir = tempfile::tempdir().expect("temp folder");
        let gone = dir.path().join("gone.exe");
        assert_eq!(
            act(&Action::Unblock {
                item: gone.clone(),
                note: NOTE.to_vec(),
            }),
            Err(FsError::NotFound)
        );
        assert_eq!(
            act(&Action::Block {
                item: gone.clone(),
                note: NOTE.to_vec(),
            }),
            Err(FsError::NotFound)
        );
        assert!(!gone.exists(), "nothing made");
        assert_eq!(
            act(&Action::SetMark {
                item: gone,
                mark: Mark::Hidden,
                on: true,
            }),
            Err(FsError::NotFound)
        );
    }

    /// Through the whole engine, as the Properties card does it: plan, run, undo, redo.
    #[test]
    fn unblock_and_hidden_through_the_engine_undo_and_redo() {
        use shile_core::file_ops::{Request, plan, quiet, run};

        let (_dir, file) = file_with_note();
        let go = |request: &Request| {
            let planned = plan(request, &crate::WindowsFs).expect("planned");
            run(
                &planned,
                &crate::WindowsFs,
                &super::super::ShellWriter::default(),
                &quiet(),
            )
        };
        let unblocked = go(&Request::Unblock {
            items: vec![file.clone()],
        });
        assert!(unblocked.all_done(), "{:?}", unblocked.outcomes);
        assert_eq!(read_note(&file), Ok(None));
        let hidden = go(&Request::SetMark {
            items: vec![file.clone()],
            mark: Mark::Hidden,
            on: true,
        });
        assert!(hidden.all_done(), "{:?}", hidden.outcomes);
        assert_ne!(attributes(&file).expect("attributes") & HIDDEN, 0);

        let writer = super::super::ShellWriter::default();
        let undo = |report: &shile_core::file_ops::Report| {
            run(
                &report.record.undo_plan(),
                &crate::WindowsFs,
                &writer,
                &quiet(),
            )
        };
        assert!(undo(&hidden).all_done());
        assert_eq!(attributes(&file).expect("attributes") & HIDDEN, 0);
        assert!(undo(&unblocked).all_done());
        assert_eq!(read_note(&file), Ok(Some(NOTE.to_vec())));
        let redone = run(&unblocked.record.redo, &crate::WindowsFs, &writer, &quiet());
        assert!(redone.all_done(), "{:?}", redone.outcomes);
        assert_eq!(read_note(&file), Ok(None));
        assert_eq!(std::fs::read(&file).expect("read"), b"contents");
    }
}
