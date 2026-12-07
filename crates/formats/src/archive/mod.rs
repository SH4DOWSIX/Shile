//! Reading archives (Phase 6 task 2), and making them ([`pack`]). Reading: what a zip, 7z or tar file holds ([`list`]), and what's in
//! its files ([`unpack`], which hands the contents over piece by piece and writes nothing itself).
//!
//! A zip and a 7z keep a list, so these are quick whatever their size. A tar has none: it's read
//! from end to end (a `.tar.gz` unpacked on the way, nothing kept), which takes a while for a big
//! one, so the caller is asked all along whether to go on.
//!
//! Paths come exactly as the archive writes them, and can't be trusted: whoever uses them gives
//! each a safe place first (`shile_core::archive::tree`).

pub mod pack;
mod sevenz;
mod tarball;
mod zipped;

#[cfg(test)]
mod pack_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod unpack_tests;

use std::io::Read;
use std::path::Path;
use std::time::SystemTime;

/// The most items an archive may hold (a hostile one can claim billions).
const MAX_ITEMS: usize = 1_000_000;

/// How an archive is packed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Packing {
    Zip,
    SevenZip,
    Tar,
    TarGz,
}

/// One item as the archive lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Its path, exactly as written in the archive.
    pub path: String,
    pub what: What,
    /// Unpacked size in bytes.
    pub size: u64,
    pub modified: Option<Stamp>,
}

/// What an item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    File,
    Folder,
    /// A link to somewhere else, or a device: nothing Shile unpacks.
    Other,
}

/// When an item was last changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stamp {
    /// A moment.
    Moment(SystemTime),
    /// What the clock on the wall said, wherever the archive was made (older zips).
    Clock {
        year: u16,
        month: u8,
        day: u8,
        hour: u8,
        minute: u8,
        second: u8,
    },
}

/// Why an archive couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum Problem {
    /// The file itself couldn't be read.
    #[error(transparent)]
    Io(std::io::Error),
    #[error("it's damaged, or isn't what its name says")]
    Damaged,
    #[error("it's packed in a way Shile can't read")]
    Unsupported,
    #[error("its list of files is locked with a password")]
    Locked,
    /// A file in it is locked, and no password was given.
    #[error("it's locked with a password")]
    NeedsPassword,
    /// The password given doesn't open it.
    #[error("the password isn't right")]
    WrongPassword,
    #[error("it holds too many files")]
    TooMany,
    /// The caller said not to go on.
    #[error("stopped")]
    Stopped,
}

/// Takes what [`unpack`] hands over: for each file it wants, [`Self::start`], its contents in
/// pieces, then [`Self::finish`] once they've all been read (and checked against the archive's
/// checksum). Any of them may answer [`Enough`] to stop; whoever does knows why.
pub trait Receiver {
    /// Whether the file at `index` (as [`list`] counts) is wanted.
    fn wants(&self, index: usize) -> bool;
    fn start(&mut self, index: usize) -> Result<(), Enough>;
    fn piece(&mut self, bytes: &[u8]) -> Result<(), Enough>;
    fn finish(&mut self) -> Result<(), Enough>;
    /// Whether to stop, asked while reading past files that aren't wanted.
    fn stopped(&self) -> bool;
}

/// The receiver doesn't want any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Enough;

impl From<Enough> for Problem {
    fn from(_: Enough) -> Self {
        Self::Stopped
    }
}

/// Hands the files `receiver` wants out of the archive at `path` to it, in whatever order is
/// quickest. Folders, links and devices are never handed over.
pub fn unpack(
    path: &Path,
    packing: Packing,
    password: Option<&str>,
    receiver: &mut dyn Receiver,
) -> Result<(), Problem> {
    let file = open(path)?;
    match packing {
        Packing::Zip => zipped::unpack(file, password, receiver),
        Packing::SevenZip => sevenz::unpack(file, password, receiver),
        Packing::Tar => tarball::unpack(file, receiver),
        Packing::TarGz => tarball::unpack(flate2::bufread::MultiGzDecoder::new(file), receiver),
    }
}

fn open(path: &Path) -> Result<std::io::BufReader<std::fs::File>, Problem> {
    let file = std::fs::File::open(path).map_err(Problem::Io)?;
    Ok(std::io::BufReader::with_capacity(64 * 1024, file))
}

/// Hands one file's `contents` over.
fn hand_over(
    index: usize,
    contents: &mut dyn Read,
    receiver: &mut dyn Receiver,
) -> Result<(), HandOver> {
    receiver.start(index)?;
    let mut piece = vec![0; 256 * 1024];
    loop {
        match contents.read(&mut piece) {
            Ok(0) => break,
            Ok(n) => receiver.piece(&piece[..n])?,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(HandOver::Read(e)),
        }
    }
    receiver.finish()?;
    Ok(())
}

/// Why a file wasn't handed over.
enum HandOver {
    Enough,
    /// Reading (or unpacking) it failed.
    Read(std::io::Error),
}

impl From<Enough> for HandOver {
    fn from(_: Enough) -> Self {
        Self::Enough
    }
}

/// Everything in the archive at `path`; `password` unlocks a locked list of files. `go_on` is asked
/// again and again; `false` stops it.
pub fn list(
    path: &Path,
    packing: Packing,
    password: Option<&str>,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<Vec<Item>, Problem> {
    let file = open(path)?;
    match packing {
        Packing::Zip => zipped::list(file, go_on),
        Packing::SevenZip => sevenz::list(file, password, go_on),
        Packing::Tar => tarball::list(file, go_on),
        Packing::TarGz => tarball::list(flate2::bufread::MultiGzDecoder::new(file), go_on),
    }
}

/// Whether one more item may be added to `items`.
fn check(items: &[Item], go_on: &mut dyn FnMut() -> bool) -> Result<(), Problem> {
    if items.len() >= MAX_ITEMS {
        return Err(Problem::TooMany);
    }
    if items.len().is_multiple_of(256) && !go_on() {
        return Err(Problem::Stopped);
    }
    Ok(())
}

/// Whether reading the disk failed, rather than making sense of what was read.
fn is_disk(e: &std::io::Error) -> bool {
    e.raw_os_error().is_some()
}
