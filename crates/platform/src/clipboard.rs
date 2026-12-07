//! The Windows clipboard, for files: what Ctrl+C, Ctrl+X and Ctrl+V use (Phase 3 task 6).
//!
//! Files go on the clipboard the way Explorer puts them there, so copying and pasting work both
//! ways between Shile, Explorer and other programs:
//!
//! - **`CF_HDROP`**: the list of full paths (a `DROPFILES` header, then each path in UTF-16, each
//!   ending in a nul, then one more nul).
//! - **"Preferred DropEffect"**: whether they were copied or cut. Explorer writes "copy" as
//!   copy + link (5) and "cut" as move (2); anything that doesn't say "move" alone is a copy, so a
//!   program that writes no effect at all gets its files copied, never moved.
//!
//! Also plain text ([`put_text`], for Copy path), the clipboard's change counter
//! ([`sequence`]: cut items are drawn faded until something else is put on the clipboard), and
//! [`clear_if_unchanged`] (after cut items are pasted, as in Explorer, so they can't be moved
//! twice).
//!
//! Another program may hold the clipboard open for a moment: every call tries a few times before
//! giving up with [`ClipboardError::Busy`]. Reading may wait for the program that put the data
//! there to produce it, so **call these off the UI thread** (all but [`sequence`], which only
//! reads a counter).

use std::path::PathBuf;
use std::time::Duration;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::HDROP;
use windows::core::w;

use crate::hdrop;

/// The "Preferred DropEffect" values Explorer uses.
mod effect {
    /// The items are to be copied.
    pub const COPY: u32 = 1;
    /// The items are to be moved (they were cut).
    pub const MOVE: u32 = 2;
    /// A shortcut may be made instead (Explorer adds it to "copy").
    pub const LINK: u32 = 4;
}

/// How many times to try opening the clipboard, and how long to wait between tries.
const OPEN_TRIES: u32 = 10;
const OPEN_PAUSE: Duration = Duration::from_millis(25);

/// Why the clipboard couldn't be used.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ClipboardError {
    /// Another program kept the clipboard open the whole time.
    #[error("another program is using the clipboard")]
    Busy,
    /// Windows refused, in its own words.
    #[error("{0}")]
    Windows(String),
}

impl From<windows::core::Error> for ClipboardError {
    fn from(e: windows::core::Error) -> Self {
        Self::Windows(e.message())
    }
}

/// Files found on the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardFiles {
    /// Their full paths, exactly as given (names that aren't valid Unicode included).
    pub paths: Vec<PathBuf>,
    /// Whether they were cut (to be moved) rather than copied.
    pub cut: bool,
    /// The clipboard's [`sequence`] when they were read, for [`clear_if_unchanged`].
    pub sequence: u32,
}

/// The clipboard's change counter: it goes up whenever anything (Shile or another program)
/// changes what's on the clipboard. Cheap, never waits: fine on the UI thread.
pub fn sequence() -> u32 {
    // SAFETY: no arguments; reads a counter.
    unsafe { GetClipboardSequenceNumber() }
}

/// Puts `paths` on the clipboard as files, copied or `cut`, replacing what was there. Returns
/// the clipboard's [`sequence`] afterwards. **Blocks** briefly: call off the UI thread.
pub fn put_files(paths: &[PathBuf], cut: bool) -> Result<u32, ClipboardError> {
    let list = global(&hdrop::encode(paths))?;
    let chosen = if cut {
        effect::MOVE
    } else {
        effect::COPY | effect::LINK
    };
    let chosen = global(&chosen.to_le_bytes())?;
    {
        let _open = Open::new()?;
        // SAFETY: the clipboard is open on this thread.
        unsafe { EmptyClipboard() }?;
        give(u32::from(CF_HDROP.0), list)?;
        give(preferred_drop_effect(), chosen)?;
    }
    Ok(sequence())
}

/// Puts `text` on the clipboard as plain text, replacing what was there. **Blocks** briefly:
/// call off the UI thread.
pub fn put_text(text: &str) -> Result<(), ClipboardError> {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let data = global(&hdrop::wide_bytes(&wide))?;
    let _open = Open::new()?;
    // SAFETY: the clipboard is open on this thread.
    unsafe { EmptyClipboard() }?;
    give(u32::from(CF_UNICODETEXT.0), data)
}

/// The files on the clipboard, or `None` when it holds something else (or nothing).
/// **Blocks**, perhaps for a while (the program that put them there may be asked to produce
/// them): call off the UI thread.
pub fn files() -> Result<Option<ClipboardFiles>, ClipboardError> {
    let _open = Open::new()?;
    let sequence = sequence();
    // SAFETY: plain query.
    if unsafe { IsClipboardFormatAvailable(u32::from(CF_HDROP.0)) }.is_err() {
        return Ok(None);
    }
    // SAFETY: the clipboard is open on this thread; the handle stays the clipboard's (it's only
    // read, before the clipboard closes).
    let handle = unsafe { GetClipboardData(u32::from(CF_HDROP.0)) }?;
    // SAFETY: the clipboard's `CF_HDROP` data, valid while the clipboard is open.
    let paths = unsafe { hdrop::decode(HDROP(handle.0)) };
    let cut = read_effect().is_some_and(|e| e & effect::MOVE != 0 && e & effect::COPY == 0);
    Ok(Some(ClipboardFiles {
        paths,
        cut,
        sequence,
    }))
}

/// Empties the clipboard, but only if nothing has changed it since its [`sequence`] was
/// `seen`. Returns whether it was emptied. **Blocks** briefly: call off the UI thread.
pub fn clear_if_unchanged(seen: u32) -> Result<bool, ClipboardError> {
    let _open = Open::new()?;
    if sequence() != seen {
        return Ok(false);
    }
    // SAFETY: the clipboard is open on this thread.
    unsafe { EmptyClipboard() }?;
    Ok(true)
}

/// The clipboard, open on this thread until dropped.
struct Open;

impl Open {
    fn new() -> Result<Self, ClipboardError> {
        for attempt in 0..OPEN_TRIES {
            // SAFETY: no owner window (Shile doesn't render clipboard data later); closed on drop.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Self);
            }
            if attempt + 1 < OPEN_TRIES {
                std::thread::sleep(OPEN_PAUSE);
            }
        }
        Err(ClipboardError::Busy)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened by `Open::new` on this thread.
        if let Err(e) = unsafe { CloseClipboard() } {
            log::warn!("could not close the clipboard: {e}");
        }
    }
}

/// The registered "Preferred DropEffect" format.
fn preferred_drop_effect() -> u32 {
    // SAFETY: a constant, nul-terminated name.
    unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) }
}

/// The "Preferred DropEffect" on the (open) clipboard, if there is one.
fn read_effect() -> Option<u32> {
    let format = preferred_drop_effect();
    // SAFETY: the caller holds the clipboard open; the memory is only read while locked.
    unsafe {
        let handle = GetClipboardData(format).ok()?;
        let memory = HGLOBAL(handle.0);
        if GlobalSize(memory) < 4 {
            return None;
        }
        let data = GlobalLock(memory).cast::<u8>();
        if data.is_null() {
            return None;
        }
        let mut bytes = [0u8; 4];
        std::ptr::copy_nonoverlapping(data, bytes.as_mut_ptr(), 4);
        unlock(memory);
        Some(u32::from_le_bytes(bytes))
    }
}

/// Global memory that's still Shile's: freed when dropped, unless the clipboard took it
/// ([`give`]). So no early return (clipboard busy, a refusal) can leak it.
struct Memory(HGLOBAL);

impl Drop for Memory {
    fn drop(&mut self) {
        free(self.0);
    }
}

/// Hands `data` to the (open) clipboard as `format`. The clipboard owns it once accepted; if
/// refused, it's freed when `data` drops.
fn give(format: u32, data: Memory) -> Result<(), ClipboardError> {
    // SAFETY: the caller holds the clipboard open; `data` is movable global memory, unlocked.
    unsafe { SetClipboardData(format, Some(HANDLE(data.0.0))) }?;
    // The clipboard owns it now: it mustn't be freed here.
    std::mem::forget(data);
    Ok(())
}

/// Unlocks global memory locked once. Windows reports "failure" with no error when the lock
/// count reaches zero, which is what's expected here.
fn unlock(memory: HGLOBAL) {
    // SAFETY: `memory` was locked by the caller.
    if let Err(e) = unsafe { GlobalUnlock(memory) }
        && e.code().is_err()
    {
        log::warn!("could not unlock clipboard memory: {e}");
    }
}

/// Frees global memory that's still Shile's (never handed to the clipboard).
fn free(memory: HGLOBAL) {
    // SAFETY: the caller owns `memory` and doesn't use it again.
    if let Err(e) = unsafe { GlobalFree(Some(memory)) } {
        log::warn!("could not free clipboard memory: {e}");
    }
}

/// Movable global memory holding `bytes` (what the clipboard takes).
fn global(bytes: &[u8]) -> Result<Memory, ClipboardError> {
    // SAFETY: allocated with room for `bytes`, written only while locked, unlocked before it's
    // handed on; freed here if it can't be locked.
    unsafe {
        let memory = Memory(GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))?);
        let target = GlobalLock(memory.0).cast::<u8>();
        if target.is_null() {
            return Err(ClipboardError::Windows("out of memory".to_owned()));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        unlock(memory.0);
        Ok(memory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt as _;

    /// The list as Windows reads it, without going near the real clipboard.
    fn read_back(paths: &[PathBuf]) -> Vec<PathBuf> {
        let memory = global(&hdrop::encode(paths)).expect("memory");
        // Never handed to the clipboard, so freed when `memory` drops.
        // SAFETY: valid `CF_HDROP` data, owned here for the whole call.
        unsafe { hdrop::decode(HDROP(memory.0.0)) }
    }

    #[test]
    fn windows_reads_back_the_file_list_exactly() {
        // A name that isn't valid Unicode (a lone surrogate) must come back as itself.
        let odd = PathBuf::from(OsString::from_wide(&[
            u16::from(b'C'),
            u16::from(b':'),
            u16::from(b'\\'),
            u16::from(b'a'),
            0xD800,
        ]));
        let paths = vec![
            PathBuf::from(r"C:\sandbox\report.pdf"),
            PathBuf::from(r"C:\sandbox\a folder with spaces"),
            PathBuf::from(r"\\server\share\naïve café.txt"),
            odd,
        ];
        assert_eq!(read_back(&paths), paths);
    }

    #[test]
    fn an_empty_list_reads_back_empty() {
        assert!(read_back(&[]).is_empty());
    }

    /// Uses the real clipboard (replacing whatever is on it), so it only runs when asked:
    /// `cargo test -p shile-platform clipboard -- --ignored`.
    #[test]
    #[ignore = "replaces what's on the clipboard"]
    fn files_go_round_the_real_clipboard() {
        let paths = vec![PathBuf::from(r"C:\sandbox\a.txt"), PathBuf::from(r"C:\b")];
        let after = put_files(&paths, true).expect("put");
        let read = files().expect("read").expect("files");
        assert_eq!(read.paths, paths);
        assert!(read.cut);
        assert_eq!(read.sequence, after);
        put_files(&paths, false).expect("put");
        assert!(!files().expect("read").expect("files").cut);
        put_text("hello").expect("text");
        assert_eq!(files().expect("read"), None);
        let seen = put_files(&paths, true).expect("put");
        assert!(!clear_if_unchanged(seen.wrapping_sub(1)).expect("clear"));
        assert!(clear_if_unchanged(seen).expect("clear"));
        assert_eq!(files().expect("read"), None);
    }
}
