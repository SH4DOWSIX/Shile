//! Searching inside files (Phase 5 task 6): the files whose names and filters fit a query with
//! `content:` words are read one after another, and those holding every word are results.
//!
//! - [`find`]: looking for the words in a file's text, and the line shown under its name.
//! - [`kinds`]: which files hold text, and how each is read, told from the name.
//! - [`run`]: the whole search: which files, reading several at once, results sent as found.
//! - [`seen`]: what reading each file gave, so running the search again is quick.
//! - [`message`]: what Shile and its PDF helper process say to each other.
//!
//! Nothing here opens a file: the app passes in the reader ([`Look`]), so the search is tested
//! without a disk and the readers (crate `formats`) without a search. Only real files are read,
//! never links, and never files that would first have to be downloaded (the reader skips them).

pub mod find;
pub mod kinds;
pub mod message;
pub mod run;
pub mod seen;

use std::path::Path;
use std::sync::atomic::AtomicBool;

pub use find::{Finder, Join, Snippet};
pub use kinds::{ReadAs, read_as};
pub use run::{Files, run};
pub use seen::Seen;

/// The most files a whole-PC search reads: the newest ones.
pub const MAX_TO_READ: usize = 100_000;

/// What reading a file gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Looked {
    /// It holds every word.
    Found(Snippet),
    /// It doesn't (or it isn't text after all).
    NotFound,
    /// It couldn't be read (open elsewhere, damaged, protected by a password, too big, too slow,
    /// not on this computer).
    Skipped,
}

/// Reads the file at the path and looks for the query's words in it. The flag is the search's
/// stop flag: set, the answer no longer matters.
pub type Look<'a> = dyn Fn(&Path, ReadAs, &AtomicBool) -> Looked + Sync + 'a;

/// How far a search inside files has got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inside {
    /// Files read so far.
    pub looked: u64,
    /// How many there are to read, once that's known.
    pub total: Option<u64>,
    /// Files that couldn't be read.
    pub skipped: u64,
    /// Only the newest [`MAX_TO_READ`] files are read: there were more.
    pub newest_only: bool,
}
