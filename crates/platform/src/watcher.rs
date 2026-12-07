//! Folder watching (Phase 1 task 11): Windows tells us when items in a folder are added, removed,
//! renamed or changed, so the list on screen stays current without re-reading the folder.
//!
//! A [`Watcher`] is one background thread waiting on one Windows *completion port*: every folder
//! it watches reports there, so a single thread serves any number of folders and uses no CPU while
//! nothing happens. The app keeps two (docs/PLAN.md §5.2): one for local folders and one for
//! network folders, so a slow server can't hold up local updates.
//!
//! [`Watcher::watch`] returns at once (it never touches the disk on the caller's thread) and gives
//! a [`WatchHandle`]; dropping the handle stops watching. Each folder reports through its own sink,
//! on the watcher thread:
//!
//! - [`WatchEvent::Changes`]: what changed, by name, in order.
//! - [`WatchEvent::Overflow`]: too much changed at once to report, or a changed name isn't valid
//!   Unicode (so it can't be passed on as text); re-read the folder.
//! - [`WatchEvent::Stopped`]: watching ended (the folder is gone, access was lost, the network
//!   dropped, the drive was ejected). Nothing more is sent for that folder.
//!
//! **Letting go of a drive** (Phase 3 task 13): a watched folder is held open, and Windows won't
//! eject a drive something holds open. So each watch listens for Windows' warnings
//! ([`crate::device_notice`]): when the drive is about to be ejected, locked or dismounted, the
//! folder is closed at once (quietly: the app isn't told); if that's called off, it's opened
//! again and reported as [`WatchEvent::Overflow`] (re-read it, changes may have been missed);
//! once the drive has gone, [`WatchEvent::Stopped`].
//!
//! **A whole drive** (Phase 5 task 5b, the search index): [`Watcher::watch_tree`] watches a folder
//! and every folder below it; changes then come as paths below it (`Users\me\notes.txt`), with a
//! bigger buffer (local drives only), since a drive changes far more than one folder.
//!
//! Only reads: watching never changes anything on disk.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak, mpsc};
use std::time::Duration;

use parking_lot::Mutex;
use shile_core::FsError;
use shile_core::changes::{RawChange, WatchEvent};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_NOTIFY_ENUM_DIR, HANDLE, INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
    FILE_NOTIFY_CHANGE, FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadDirectoryChangesW,
};
use windows::Win32::System::IO::{
    CancelIoEx, CreateIoCompletionPort, GetQueuedCompletionStatus, OVERLAPPED,
    PostQueuedCompletionStatus,
};
use windows::core::PCWSTR;

use crate::device_notice::{self, DeviceNotice, DeviceWatch};
use crate::errors::{to_fs_error, win32_code};
use crate::long_path;

/// Where one folder's events go. Called on the watcher thread, so it should be quick (hand the
/// event on and return).
pub type WatchSink = Box<dyn Fn(WatchEvent) + Send>;

/// Change buffer per folder: 64 KB, the most Windows allows for network folders.
const BUFFER_WORDS: usize = 64 * 1024 / 4;
/// Change buffer for a whole local drive ([`Watcher::watch_tree`]): 512 KB, so a burst of
/// changes (an installer, a big copy) is less likely to overflow it.
const TREE_BUFFER_WORDS: usize = 512 * 1024 / 4;
/// The completion-port key for "a command is waiting"; folder keys start at 1.
const COMMAND_KEY: usize = 0;
/// Wait forever.
const INFINITE: u32 = u32::MAX;
/// When shutting down, how long to wait for Windows to hand back the buffers of cancelled reads.
const SHUTDOWN_WAIT_MS: u32 = 2000;
/// How long Windows' warning that a drive is going waits for its folders to be let go of.
const RELEASE_WAIT: Duration = Duration::from_secs(2);

/// What is reported: names added, removed or renamed, and size, date or attribute changes.
const FILTER: FILE_NOTIFY_CHANGE = FILE_NOTIFY_CHANGE(
    FILE_NOTIFY_CHANGE_FILE_NAME.0
        | FILE_NOTIFY_CHANGE_DIR_NAME.0
        | FILE_NOTIFY_CHANGE_ATTRIBUTES.0
        | FILE_NOTIFY_CHANGE_SIZE.0
        | FILE_NOTIFY_CHANGE_LAST_WRITE.0,
);

/// One watcher thread, serving any number of folders.
pub struct Watcher {
    shared: Arc<Shared>,
    next_id: AtomicUsize,
}

impl Watcher {
    /// Starts a watcher thread called `name`.
    pub fn new(name: &str) -> Result<Self, FsError> {
        // SAFETY: creating a new, unattached completion port; no pointers are passed.
        let port = unsafe { CreateIoCompletionPort(INVALID_HANDLE_VALUE, None, 0, 1) }
            .map_err(|e| to_fs_error(&e))?;
        let shared = Arc::new(Shared {
            port: Port(port),
            commands: Mutex::default(),
        });
        let thread_shared = shared.clone();
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || run(&thread_shared))?;
        Ok(Self {
            shared,
            next_id: AtomicUsize::new(COMMAND_KEY + 1),
        })
    }

    /// Starts watching `dir` (not its subfolders), reporting to `sink`. Returns at once; if the
    /// folder can't be watched, `sink` gets [`WatchEvent::Stopped`].
    pub fn watch(&self, dir: PathBuf, sink: impl Fn(WatchEvent) + Send + 'static) -> WatchHandle {
        self.add(dir, false, Box::new(sink))
    }

    /// Starts watching `dir` **and every folder below it** (a local drive's root), reporting
    /// changes to `sink` by their path below `dir`. Returns at once; if the folder can't be
    /// watched, `sink` gets [`WatchEvent::Stopped`].
    pub fn watch_tree(
        &self,
        dir: PathBuf,
        sink: impl Fn(WatchEvent) + Send + 'static,
    ) -> WatchHandle {
        self.add(dir, true, Box::new(sink))
    }

    fn add(&self, dir: PathBuf, tree: bool, sink: WatchSink) -> WatchHandle {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.shared.send(Command::Add {
            id,
            dir,
            tree,
            sink,
        });
        WatchHandle {
            shared: self.shared.clone(),
            id,
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.shared.send(Command::Quit);
    }
}

/// Watching one folder. Dropping it stops watching; nothing more reaches the sink afterwards
/// (except, possibly, an event the watcher thread was already delivering).
pub struct WatchHandle {
    shared: Arc<Shared>,
    id: usize,
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        self.shared.send(Command::Remove(self.id));
    }
}

/// What the watcher thread and the handles share.
struct Shared {
    port: Port,
    commands: Mutex<VecDeque<Command>>,
}

impl Shared {
    /// Queues a command and wakes the watcher thread.
    fn send(&self, command: Command) {
        self.commands.lock().push_back(command);
        // SAFETY: the port handle stays open for as long as `self` exists.
        if let Err(e) = unsafe { PostQueuedCompletionStatus(self.port.0, 0, COMMAND_KEY, None) } {
            log::warn!("could not wake the folder watcher: {e}");
        }
    }
}

/// A completion port handle, closed when the last user is gone.
struct Port(HANDLE);

// SAFETY: a completion port handle may be used from any thread; Windows serialises access.
unsafe impl Send for Port {}
// SAFETY: as above.
unsafe impl Sync for Port {}

impl Drop for Port {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `Watcher::new` and is closed only here.
        if let Err(e) = unsafe { CloseHandle(self.0) } {
            log::debug!("closing a watcher port failed: {e}");
        }
    }
}

enum Command {
    Add {
        id: usize,
        dir: PathBuf,
        /// Every folder below it too.
        tree: bool,
        sink: WatchSink,
    },
    Remove(usize),
    /// The drive is about to go: close the folder now, then answer on `done`.
    Release {
        id: usize,
        done: mpsc::SyncSender<()>,
    },
    /// The drive stays after all: open the folder again.
    Reopen(usize),
    /// The drive has gone.
    Gone(usize),
    Quit,
}

/// One watched folder, owned by the watcher thread.
struct Watch {
    /// The folder.
    dir: PathBuf,
    /// Every folder below it is watched too.
    tree: bool,
    /// The open folder; `None` once closed.
    handle: Option<HANDLE>,
    /// Windows' warnings about the folder's drive, while it's open.
    device: Option<DeviceWatch>,
    /// Let go of because its drive is about to go: kept (quietly) in case it stays.
    released: bool,
    /// Asked to open it again while the cancelled read was still on its way back.
    reopen_when_back: bool,
    /// Windows writes into these while a read is pending, so they live in boxes that never move
    /// and are only freed once the read has completed (or been cancelled and reported back).
    overlapped: Box<OVERLAPPED>,
    buffer: Box<[u32]>,
    /// A read is in progress.
    pending: bool,
    /// Removed by its handle: report nothing more.
    closing: bool,
    sink: WatchSink,
}

impl Watch {
    /// Asks Windows for the next batch of changes; the answer arrives on the port.
    fn start_read(&mut self) -> windows::core::Result<()> {
        let Some(handle) = self.handle else {
            return Err(windows::core::Error::empty());
        };
        *self.overlapped = OVERLAPPED::default();
        let length = u32::try_from(self.buffer.len() * 4).unwrap_or(u32::MAX);
        // SAFETY: `buffer` and `overlapped` are heap boxes owned by this watch, which is only
        // dropped after the read completes (see `pending`); the handle is an open folder handle
        // attached to the watcher's port.
        unsafe {
            ReadDirectoryChangesW(
                handle,
                self.buffer.as_mut_ptr().cast(),
                length,
                self.tree,
                FILTER,
                None,
                Some(&raw mut *self.overlapped),
                None,
            )
        }?;
        self.pending = true;
        Ok(())
    }

    /// Cancels any read and closes the folder. A pending read still reports back (as cancelled),
    /// and only then may the buffers be freed.
    fn close(&mut self) {
        let Some(handle) = self.handle.take() else {
            return;
        };
        // SAFETY: `handle` is open (just taken, so closed exactly once here).
        unsafe {
            if self.pending
                && let Err(e) = CancelIoEx(handle, None)
            {
                log::debug!("cancelling a folder watch: {e}");
            }
            if let Err(e) = CloseHandle(handle) {
                log::debug!("closing a watched folder: {e}");
            }
        }
    }
}

/// The watcher thread: waits on the port for commands and folder reports.
fn run(shared: &Arc<Shared>) {
    let mut watches: HashMap<usize, Watch> = HashMap::new();
    let mut quitting = false;
    loop {
        if quitting && !watches.values().any(|w| w.pending) {
            break;
        }
        let mut bytes = 0u32;
        let mut key = 0usize;
        let mut overlapped: *mut OVERLAPPED = std::ptr::null_mut();
        let wait = if quitting { SHUTDOWN_WAIT_MS } else { INFINITE };
        // SAFETY: the out-pointers point to locals that outlive the call.
        let result = unsafe {
            GetQueuedCompletionStatus(shared.port.0, &mut bytes, &mut key, &mut overlapped, wait)
        };
        if overlapped.is_null() {
            match result {
                Ok(()) if key == COMMAND_KEY => {
                    let commands: Vec<Command> = shared.commands.lock().drain(..).collect();
                    for command in commands {
                        quitting |= handle_command(command, &mut watches, shared, quitting);
                    }
                }
                Ok(()) => {}
                Err(e) => {
                    if win32_code(&e) == Some(WAIT_TIMEOUT.0) && quitting {
                        log::warn!("folder watches didn't finish closing; leaving their memory");
                        for (_, watch) in watches.drain() {
                            // Windows may still write into them: never free them.
                            std::mem::forget(watch.overlapped);
                            std::mem::forget(watch.buffer);
                        }
                    } else {
                        log::error!("folder watcher stopped: {e}");
                    }
                    break;
                }
            }
            continue;
        }
        on_completion(&mut watches, key, bytes, result, shared);
    }
}

/// Carries out a command. Returns whether the watcher should shut down.
fn handle_command(
    command: Command,
    watches: &mut HashMap<usize, Watch>,
    shared: &Arc<Shared>,
    quitting: bool,
) -> bool {
    match command {
        Command::Add {
            id,
            dir,
            tree,
            sink,
        } => {
            if quitting {
                return false;
            }
            match open(id, &dir, tree, shared, sink) {
                Ok(watch) => {
                    watches.insert(id, watch);
                }
                Err((sink, e)) => {
                    log::debug!("can't watch {}: {e}", dir.display());
                    sink(WatchEvent::Stopped(e));
                }
            }
            false
        }
        Command::Remove(id) => {
            if let Some(watch) = watches.get_mut(&id) {
                watch.closing = true;
                watch.close();
                if !watch.pending {
                    watches.remove(&id);
                }
            }
            false
        }
        Command::Release { id, done } => {
            if let Some(watch) = watches.get_mut(&id)
                && !watch.closing
            {
                watch.close();
                watch.released = true;
            }
            // The other end gives up after a while; nothing to do then.
            if done.send(()).is_err() {
                log::debug!("a drive's warning stopped waiting for its folder to close");
            }
            false
        }
        Command::Reopen(id) => {
            if let Some(watch) = watches.get_mut(&id)
                && watch.released
                && !watch.closing
                && !quitting
            {
                if watch.pending {
                    watch.reopen_when_back = true;
                } else {
                    reopen(watches, id, shared);
                }
            }
            false
        }
        Command::Gone(id) => {
            if let Some(watch) = watches.get_mut(&id) {
                if watch.pending {
                    // Its cancelled read is still on the way back: tell now, free it then.
                    (watch.sink)(WatchEvent::Stopped(FsError::NotFound));
                    watch.closing = true;
                    watch.close();
                } else {
                    stop(watches, id, FsError::NotFound);
                }
            }
            false
        }
        Command::Quit => {
            for watch in watches.values_mut() {
                watch.closing = true;
                watch.close();
            }
            watches.retain(|_, w| w.pending);
            true
        }
    }
}

/// Opens `dir` (and, for a `tree`, every folder below it) for watching, attaches it to the port
/// under key `id` and starts the first read.
/// On failure, hands the sink back with the reason.
fn open(
    id: usize,
    dir: &std::path::Path,
    tree: bool,
    shared: &Arc<Shared>,
    sink: WatchSink,
) -> Result<Watch, (WatchSink, FsError)> {
    let words = if tree {
        TREE_BUFFER_WORDS
    } else {
        BUFFER_WORDS
    };
    let mut watch = Watch {
        dir: dir.to_owned(),
        tree,
        handle: None,
        device: None,
        released: false,
        reopen_when_back: false,
        overlapped: Box::default(),
        buffer: vec![0u32; words].into_boxed_slice(),
        pending: false,
        closing: false,
        sink,
    };
    match start(&mut watch, id, shared) {
        Ok(()) => Ok(watch),
        Err(e) => Err((watch.sink, e)),
    }
}

/// Opens the watch's folder, attaches it to the port under key `id`, listens for its drive's
/// warnings and starts the first read. On failure the folder is left closed.
fn start(watch: &mut Watch, id: usize, shared: &Arc<Shared>) -> Result<(), FsError> {
    let handle = open_folder(&watch.dir)?;
    watch.handle = Some(handle);
    // SAFETY: `handle` was just opened for overlapped I/O; the port is open.
    let attached = unsafe { CreateIoCompletionPort(handle, Some(shared.port.0), id, 0) };
    if let Err(e) = attached.and_then(|_| watch.start_read()) {
        watch.close();
        return Err(to_fs_error(&e));
    }
    watch.device = device_notices(shared, id, handle);
    Ok(())
}

/// Opens a folder for overlapped watching.
fn open_folder(dir: &std::path::Path) -> Result<HANDLE, FsError> {
    let wide = long_path::wide(dir);
    // SAFETY: `wide` is a null-terminated UTF-16 path that outlives the call.
    let opened = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            // Let others rename, change and delete the folder and its contents as usual.
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
            None,
        )
    };
    opened.map_err(|e| to_fs_error(&e))
}

/// Listens for warnings about the drive under the folder watched as `id` (open as `handle`), and
/// hands them to the watcher thread. A warning that the drive is about to go waits (a little)
/// for the folder to be closed, as Windows needs.
fn device_notices(shared: &Arc<Shared>, id: usize, handle: HANDLE) -> Option<DeviceWatch> {
    let shared: Weak<Shared> = Arc::downgrade(shared);
    device_notice::on_device(handle, move |notice| {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        match notice {
            DeviceNotice::Release => {
                let (done, closed) = mpsc::sync_channel(1);
                shared.send(Command::Release { id, done });
                drop(shared);
                if closed.recv_timeout(RELEASE_WAIT).is_err() {
                    log::warn!("a watched folder wasn't let go of in time");
                }
            }
            DeviceNotice::Reopen => shared.send(Command::Reopen(id)),
            DeviceNotice::Gone => shared.send(Command::Gone(id)),
        }
    })
}

/// Opens a released folder again (its drive stayed), and says to re-read it: changes made while
/// it was closed weren't seen. Stops the watch if it can't be opened.
fn reopen(watches: &mut HashMap<usize, Watch>, id: usize, shared: &Arc<Shared>) {
    let Some(watch) = watches.get_mut(&id) else {
        return;
    };
    watch.released = false;
    watch.reopen_when_back = false;
    // The old warnings were for the closed handle.
    watch.device = None;
    match start(watch, id, shared) {
        Ok(()) => (watch.sink)(WatchEvent::Overflow),
        Err(e) => stop(watches, id, e),
    }
}

/// A read finished for the folder with key `key`: report it and start the next one.
fn on_completion(
    watches: &mut HashMap<usize, Watch>,
    key: usize,
    bytes: u32,
    result: windows::core::Result<()>,
    shared: &Arc<Shared>,
) {
    let Some(watch) = watches.get_mut(&key) else {
        return;
    };
    watch.pending = false;
    if watch.closing {
        // The cancelled read is back: the buffers are free to go.
        watches.remove(&key);
        return;
    }
    if watch.released {
        // The read cancelled when the drive's warning came is back; open it again if the drive
        // stayed meanwhile.
        if watch.reopen_when_back {
            reopen(watches, key, shared);
        }
        return;
    }
    let event = match result {
        Ok(()) if bytes == 0 => WatchEvent::Overflow,
        Ok(()) => {
            parse(&watch.buffer, bytes as usize).map_or(WatchEvent::Overflow, WatchEvent::Changes)
        }
        Err(e) if win32_code(&e) == Some(ERROR_NOTIFY_ENUM_DIR.0) => WatchEvent::Overflow,
        Err(e) => {
            stop(watches, key, to_fs_error(&e));
            return;
        }
    };
    (watch.sink)(event);
    if let Err(e) = watch.start_read() {
        stop(watches, key, to_fs_error(&e));
    }
}

/// Ends a folder's watch after an error, telling its sink why.
fn stop(watches: &mut HashMap<usize, Watch>, key: usize, reason: FsError) {
    if let Some(mut watch) = watches.remove(&key) {
        // No read is pending (it just completed or failed to start), so the buffers can go now.
        watch.close();
        (watch.sink)(WatchEvent::Stopped(reason));
    }
}

/// Windows' change actions (`FILE_ACTION_*`).
mod action {
    pub const ADDED: u32 = 1;
    pub const REMOVED: u32 = 2;
    pub const MODIFIED: u32 = 3;
    pub const RENAMED_OLD_NAME: u32 = 4;
    pub const RENAMED_NEW_NAME: u32 = 5;
}

/// Reads the `FILE_NOTIFY_INFORMATION` records in the first `bytes` of `words`. Each record is
/// four-byte aligned: next-record offset, action, name length in bytes, then the UTF-16 name.
/// Read word by word, so a malformed buffer can only end the list early, never read out of bounds.
///
/// `None` when a name isn't valid Unicode: changes carry names as text, which would then name
/// some other item (a lookalike), so the folder must be re-read instead.
fn parse(words: &[u32], bytes: usize) -> Option<Vec<RawChange>> {
    let words = &words[..bytes.div_ceil(4).min(words.len())];
    let mut changes = Vec::new();
    let mut at = 0usize;
    while let Some(&[next, kind, name_bytes]) = words.get(at..at + 3) {
        let units = name_bytes as usize / 2;
        let Some(name_words) = words.get(at + 3..at + 3 + units.div_ceil(2)) else {
            break;
        };
        let utf16: Vec<u16> = name_words
            .iter()
            .flat_map(|w| [(*w & 0xFFFF) as u16, (*w >> 16) as u16])
            .take(units)
            .collect();
        let name = String::from_utf16(&utf16).ok()?;
        match kind {
            action::ADDED => changes.push(RawChange::Added(name)),
            action::REMOVED => changes.push(RawChange::Removed(name)),
            action::MODIFIED => changes.push(RawChange::Modified(name)),
            action::RENAMED_OLD_NAME => changes.push(RawChange::RenamedFrom(name)),
            action::RENAMED_NEW_NAME => changes.push(RawChange::RenamedTo(name)),
            _ => {}
        }
        if next == 0 || next % 4 != 0 {
            break;
        }
        at += next as usize / 4;
    }
    Some(changes)
}

#[cfg(test)]
#[path = "watcher_tests.rs"]
mod tests;
