//! What the index's saved files share ([`super::store`]: a drive's list; [`super::changes_file`]:
//! the changes beside it): writing one safely, knowing its exact contents again, and reading it
//! without trusting it.
//!
//! - [`write`] fills `<file>.tmp`, then swaps it in place in one step, so there's never a
//!   half-written file under the real name.
//! - A [`Fingerprint`] (SHA-256 of every byte) tells one saved file from any other: the changes
//!   file names the list it belongs to by it.
//! - [`Reader`] takes numbers off the front of a file's bytes, checking the length first.

use std::io::{BufWriter, Read as _, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest as _, Sha256};

/// Why a saved file couldn't be used (a list is then rebuilt, changes are left out).
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// No file (never saved, or removed).
    #[error("nothing is saved")]
    Missing,
    /// The file couldn't be read.
    #[error("the saved file couldn't be read: {0}")]
    Io(std::io::Error),
    /// Saved by a different version of Shile's layout.
    #[error("the saved file is from another version")]
    OtherVersion,
    /// Changes saved for another list than the one there now.
    #[error("the saved changes belong to another list")]
    OtherList,
    /// Not one of Shile's files, or damaged.
    #[error("the saved file is damaged: {0}")]
    Damaged(&'static str),
}

/// A file's exact contents, boiled down to 32 bytes: two different files never share one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fingerprint(pub(super) [u8; 32]);

impl Fingerprint {
    /// How many bytes it takes in a file.
    pub(super) const LEN: usize = 32;

    /// The fingerprint of `bytes`.
    pub fn of(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).into())
    }
}

/// What was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saved {
    /// The file's fingerprint.
    pub fingerprint: Fingerprint,
    /// Its length.
    pub bytes: u64,
}

/// Whether [`write`] waits until the disk really has the bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flush {
    /// Wait: after a power cut the file is the old or the new one.
    Wait,
    /// Leave it to Windows (quick): after a power cut the file may be damaged. Only for a file
    /// that's checked against its own fingerprint and can be done without.
    Later,
}

/// Counts and fingerprints what passes through to the file.
struct Counting {
    file: std::fs::File,
    hasher: Sha256,
    bytes: u64,
}

impl Write for Counting {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.file.write(buf)?;
        self.hasher.update(&buf[..n]);
        self.bytes += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

/// Writes the file at `path` safely, with what `contents` writes (a temporary file swapped in
/// place; its folder is made if needed).
pub(super) fn write(
    path: &Path,
    flush: Flush,
    contents: impl FnOnce(&mut dyn Write) -> std::io::Result<()>,
) -> std::io::Result<Saved> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let written = (|| {
        let counting = Counting {
            file: std::fs::File::create(&tmp)?,
            hasher: Sha256::new(),
            bytes: 0,
        };
        let mut out = BufWriter::with_capacity(1 << 20, counting);
        contents(&mut out)?;
        let Counting {
            file,
            hasher,
            bytes,
        } = out
            .into_inner()
            .map_err(std::io::IntoInnerError::into_error)?;
        if flush == Flush::Wait {
            file.sync_all()?;
        }
        drop(file);
        // On Windows this is MoveFileExW with MOVEFILE_REPLACE_EXISTING: one-step replace.
        std::fs::rename(&tmp, path)?;
        Ok(Saved {
            fingerprint: Fingerprint(hasher.finalize().into()),
            bytes,
        })
    })();
    if written.is_err() {
        // Best effort: the saved file is untouched either way.
        if let Err(e) = std::fs::remove_file(&tmp) {
            log::warn!("could not remove {}: {e}", tmp.display());
        }
    }
    written
}

/// Removes the saved file at `path`, if there is one.
pub(super) fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// All the bytes of the file at `path`.
pub(super) fn read(path: &Path) -> Result<Vec<u8>, LoadError> {
    let mut bytes = Vec::new();
    match std::fs::File::open(path) {
        Ok(mut file) => file.read_to_end(&mut bytes).map_err(LoadError::Io)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(LoadError::Missing),
        Err(e) => return Err(LoadError::Io(e)),
    };
    Ok(bytes)
}

/// `n` as the files keep counts.
pub(super) fn count(n: usize) -> std::io::Result<[u8; 4]> {
    u32::try_from(n)
        .map(u32::to_le_bytes)
        .map_err(|_too_big| std::io::Error::other("the list is too big to save"))
}

/// Reads bytes off the front of a slice.
pub(super) struct Reader<'a> {
    pub rest: &'a [u8],
}

impl<'a> Reader<'a> {
    /// The next `n` bytes.
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], LoadError> {
        if self.rest.len() < n {
            return Err(LoadError::Damaged("it ends too soon"));
        }
        let (taken, rest) = self.rest.split_at(n);
        self.rest = rest;
        Ok(taken)
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], LoadError> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    pub fn u32(&mut self) -> Result<u32, LoadError> {
        self.array().map(u32::from_le_bytes)
    }

    pub fn u64(&mut self) -> Result<u64, LoadError> {
        self.array().map(u64::from_le_bytes)
    }

    /// A count.
    pub fn len(&mut self) -> Result<usize, LoadError> {
        self.u32().map(|n| n as usize)
    }

    /// `n` numbers of `WIDTH` bytes each, read with `read`. The length is checked first, so a
    /// damaged count can't ask for a huge allocation.
    pub fn many<T, const WIDTH: usize>(
        &mut self,
        n: usize,
        read: fn([u8; WIDTH]) -> T,
    ) -> Result<Vec<T>, LoadError> {
        let bytes = self.take(
            n.checked_mul(WIDTH)
                .ok_or(LoadError::Damaged("a count is too big"))?,
        )?;
        Ok(bytes
            .as_chunks::<WIDTH>()
            .0
            .iter()
            .map(|&one| read(one))
            .collect())
    }
}
