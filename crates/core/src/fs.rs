//! The file system abstraction every part of Shile goes through.
//!
//! The trait only reads. Changes go through [`crate::file_ops::Writer`], which plans and checks
//! with these reads first (docs/PLAN.md §3).

use std::ops::ControlFlow;
use std::path::Path;
use std::time::Duration;

use crate::entry::{Attributes, Entry, EntryKind};

/// Why a file system call failed, in terms the UI can explain to the user.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FsError {
    /// The path doesn't exist.
    #[error("not found")]
    NotFound,
    /// The user isn't allowed to read it.
    #[error("access denied")]
    AccessDenied,
    /// A folder was expected and this is something else.
    #[error("not a folder")]
    NotADirectory,
    /// A folder or network location didn't answer in time.
    #[error("it didn't answer in time")]
    TimedOut,
    /// A network location can't be reached (server off or asleep, share gone, network down).
    #[error("the network location can't be reached")]
    Unreachable,
    /// A shared folder wants a user name and password this PC hasn't given, or refused them.
    #[error("it needs a user name and password")]
    NeedsSignIn,
    /// Something with that name is already there (never replaced without the user's say-so).
    #[error("something with that name is already there")]
    AlreadyExists,
    /// Another program has the file open.
    #[error("it's open in another program")]
    InUse,
    /// The drive is full.
    #[error("there isn't enough space")]
    DiskFull,
    /// The user stopped the operation before this item was done.
    #[error("stopped before it was done")]
    Cancelled,
    /// Stopped (by the user or by a problem) after work on the item had begun, so part of it may
    /// already be done: a folder half copied, half moved or half emptied.
    #[error("stopped part-way through")]
    Interrupted,
    /// A folder being deleted for good is only part gone: some of what was in it is deleted, the
    /// rest is still there, and why.
    #[error("part of it was deleted for good, but not the rest ({0})")]
    PartlyDeleted(Box<FsError>),
    /// An item sent to the Recycle Bin is gone from its place, but Windows never said whether it's
    /// in the Bin.
    #[error("Windows didn't say whether it went to the Recycle Bin")]
    GoneUnconfirmed,
    /// Anything else, with the system's own message.
    #[error("{0}")]
    Other(String),
}

impl FsError {
    /// Whether trying again later might work (a connection problem, not a missing or forbidden
    /// folder).
    pub fn is_worth_retrying(&self) -> bool {
        matches!(self, Self::TimedOut | Self::Unreachable)
    }
}

impl From<std::io::Error> for FsError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        match e.kind() {
            K::NotFound => Self::NotFound,
            K::PermissionDenied => Self::AccessDenied,
            K::NotADirectory => Self::NotADirectory,
            K::TimedOut => Self::TimedOut,
            K::HostUnreachable | K::NetworkUnreachable | K::NetworkDown => Self::Unreachable,
            K::AlreadyExists => Self::AlreadyExists,
            K::ResourceBusy => Self::InUse,
            K::StorageFull => Self::DiskFull,
            _ => Self::Other(e.to_string()),
        }
    }
}

/// Read access to a file system. `Send + Sync` because listings run on background threads.
pub trait Fs: Send + Sync {
    /// Lists the items directly inside `dir`, in no particular order.
    fn read_dir(&self, dir: &Path) -> Result<Vec<Entry>, FsError>;

    /// Lists `dir` in batches of at most `batch_size` items, handing each batch to `on_batch` as
    /// soon as it's read, so a huge folder can show its first rows straight away. `on_batch`
    /// returns [`ControlFlow::Break`] to stop early (say, the user has left the folder).
    ///
    /// If reading fails part-way, the batches already handed over stay valid and the error is
    /// returned. The default reads everything with [`Fs::read_dir`] and then splits it up.
    fn read_dir_batched(
        &self,
        dir: &Path,
        batch_size: usize,
        on_batch: &mut dyn FnMut(Vec<Entry>) -> ControlFlow<()>,
    ) -> Result<(), FsError> {
        let mut entries = self.read_dir(dir)?.into_iter().peekable();
        while entries.peek().is_some() {
            let batch: Vec<Entry> = entries.by_ref().take(batch_size.max(1)).collect();
            if on_batch(batch).is_break() {
                break;
            }
        }
        Ok(())
    }

    /// Describes the item at `path` without following a final link.
    fn metadata(&self, path: &Path) -> Result<Entry, FsError>;

    /// The "downloaded from the internet" note kept beside the file at `path`
    /// ([`crate::download_note`]): its exact bytes, or `None` if it has none. A note longer than
    /// [`crate::download_note::MAX_LEN`] is an error (never taken away, since it couldn't be put
    /// back whole).
    fn download_note(&self, path: &Path) -> Result<Option<Vec<u8>>, FsError>;
}

/// Reads the note stream at `stream` (a file's path with `:Zone.Identifier` added): `None` when
/// there's none. Shared by the real file systems.
pub fn read_note_stream(stream: &std::ffi::OsStr) -> Result<Option<Vec<u8>>, FsError> {
    use std::io::Read as _;
    let file = match std::fs::File::open(stream) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut note = Vec::new();
    let limit = crate::download_note::MAX_LEN as u64 + 1;
    file.take(limit).read_to_end(&mut note)?;
    if note.len() > crate::download_note::MAX_LEN {
        return Err(FsError::Other(crate::download_note::TOO_LONG.to_owned()));
    }
    Ok(Some(note))
}

/// The real file system through `std`. On Windows the platform crate will replace listing with
/// batched `FindFirstFileExW` calls in Phase 1 (docs/RESEARCH.md §1).
#[derive(Clone, Copy, Debug, Default)]
pub struct RealFs;

impl RealFs {
    fn entry_from(os_name: std::ffi::OsString, meta: &std::fs::Metadata) -> Entry {
        let (name, os_name) = crate::entry::shown_name(os_name);
        let ft = meta.file_type();
        let kind = if ft.is_symlink() {
            EntryKind::Link
        } else if ft.is_dir() {
            EntryKind::Dir
        } else {
            EntryKind::File
        };
        Entry {
            size: if kind == EntryKind::File {
                meta.len()
            } else {
                0
            },
            modified: meta.modified().ok(),
            created: meta.created().ok(),
            attributes: attributes_of(&name, meta),
            name,
            os_name,
            kind,
            within: None,
        }
    }
}

#[cfg(windows)]
fn attributes_of(_name: &str, meta: &std::fs::Metadata) -> Attributes {
    use std::os::windows::fs::MetadataExt;
    const READONLY: u32 = 0x1;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    const DIRECTORY: u32 = 0x10;
    const ARCHIVE: u32 = 0x20;
    const COMPRESSED: u32 = 0x800;
    const ENCRYPTED: u32 = 0x4000;
    let a = meta.file_attributes();
    Attributes {
        hidden: a & HIDDEN != 0,
        system: a & SYSTEM != 0,
        readonly: a & READONLY != 0,
        directory: a & DIRECTORY != 0,
        archive: a & ARCHIVE != 0,
        compressed: a & COMPRESSED != 0,
        encrypted: a & ENCRYPTED != 0,
        ..Attributes::default()
    }
}

#[cfg(not(windows))]
fn attributes_of(name: &str, meta: &std::fs::Metadata) -> Attributes {
    Attributes {
        hidden: name.starts_with('.'),
        system: false,
        readonly: meta.permissions().readonly(),
        directory: meta.is_dir(),
        ..Attributes::default()
    }
}

impl Fs for RealFs {
    fn read_dir(&self, dir: &Path) -> Result<Vec<Entry>, FsError> {
        let mut out = Vec::new();
        for item in std::fs::read_dir(dir)? {
            let item = item?;
            // `DirEntry::metadata` doesn't follow links, and on Windows it comes from the
            // listing itself (no extra call per file).
            let meta = item.metadata()?;
            out.push(Self::entry_from(item.file_name(), &meta));
        }
        Ok(out)
    }

    fn metadata(&self, path: &Path) -> Result<Entry, FsError> {
        let meta = std::fs::symlink_metadata(path)?;
        let name = path.file_name().unwrap_or(path.as_os_str()).to_os_string();
        Ok(Self::entry_from(name, &meta))
    }

    fn download_note(&self, path: &Path) -> Result<Option<Vec<u8>>, FsError> {
        if cfg!(windows) {
            let mut stream = path.as_os_str().to_os_string();
            stream.push(":Zone.Identifier");
            read_note_stream(&stream)
        } else {
            Ok(None)
        }
    }
}

/// How long a fake slow folder takes to answer. Shared with [`crate::fake`].
pub(crate) fn sleep(d: Duration) {
    if !d.is_zero() {
        std::thread::sleep(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeFs;

    fn fake_with(n: usize) -> FakeFs {
        let fs = FakeFs::new();
        for i in 0..n {
            fs.add_file(format!(r"C:\big\file{i}.txt"), 1);
        }
        fs
    }

    #[test]
    fn batches_cover_everything_once_and_respect_the_size() {
        let fs = fake_with(25);
        let mut sizes = Vec::new();
        let mut names = std::collections::BTreeSet::new();
        let result = fs.read_dir_batched(Path::new(r"C:\big"), 10, &mut |batch| {
            sizes.push(batch.len());
            names.extend(batch.into_iter().map(|e| e.name));
            ControlFlow::Continue(())
        });
        assert_eq!(result, Ok(()));
        assert_eq!(sizes, [10, 10, 5]);
        assert_eq!(names.len(), 25);
    }

    #[test]
    fn listing_stops_when_asked() {
        let fs = fake_with(25);
        let mut batches = 0;
        let result = fs.read_dir_batched(Path::new(r"C:\big"), 10, &mut |_| {
            batches += 1;
            ControlFlow::Break(())
        });
        assert_eq!(result, Ok(()));
        assert_eq!(batches, 1);
    }

    #[test]
    fn empty_folder_gives_no_batches_and_errors_pass_through() {
        let fs = FakeFs::new();
        fs.add_dir(r"C:\empty");
        let mut batches = 0;
        let mut count = |_: Vec<Entry>| {
            batches += 1;
            ControlFlow::Continue(())
        };
        assert_eq!(
            fs.read_dir_batched(Path::new(r"C:\empty"), 10, &mut count),
            Ok(())
        );
        assert_eq!(
            fs.read_dir_batched(Path::new(r"C:\missing"), 10, &mut count),
            Err(FsError::NotFound)
        );
        assert_eq!(batches, 0);
    }
}
