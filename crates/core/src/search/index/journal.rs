//! Windows' change journal, as the index sees it ("Quiet index" task 3): the note NTFS keeps of
//! everything that changed on a drive, also while Shile was closed. The real one is in
//! `shile-platform`; tests use a pretend one.
//!
//! An ordinary user gets no names from it, only which folders had something changed in them and
//! which folders were made or renamed. [`super::catch_up`] looks at those again.

use std::sync::atomic::AtomicBool;

/// A place in one journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JournalMark {
    /// The journal's number (a journal made anew gets another one; never 0).
    pub journal: u64,
    /// The position in it: everything noted before it lies behind.
    pub position: u64,
}

/// What changed since a [`JournalMark`], by path below the drive's root (`""` for the root itself).
/// Only what's still there: a folder that's gone was noted in the folder that held it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Touched {
    /// Folders in which something was made, removed, renamed or written to.
    pub folders: Vec<String>,
    /// Folders made, moved or renamed: everything inside them may be new at that path.
    pub made: Vec<String>,
    /// How many notes it took (for the log).
    pub records: usize,
}

/// Why the journal can't say what changed. The drive is read instead.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum JournalError {
    /// No journal, not an NTFS drive, or it can't be read.
    #[error("the change journal can't be read: {0}")]
    Unavailable(String),
    /// The journal was made anew since.
    #[error("the drive has a new change journal")]
    OtherJournal,
    /// The journal has dropped what came right after the mark.
    #[error("the change journal doesn't reach back that far")]
    Dropped,
    /// The mark is past the journal's end (the drive was put back to an earlier state).
    #[error("the change journal ends before the saved position")]
    Ahead,
    /// So much changed that reading the drive is as quick.
    #[error("too much changed")]
    TooMuch,
    /// A change that can't be placed.
    #[error("a change can't be placed: {0}")]
    Unclear(String),
    /// Asked to stop.
    #[error("stopped")]
    Stopped,
}

/// One drive's change journal. Only ever read.
pub trait Journal {
    /// Where the journal ends now.
    fn newest(&self) -> Result<JournalMark, JournalError>;

    /// What changed from `from` up to where the journal ends now, and that end. Gives up past
    /// `most` notes.
    fn since(
        &self,
        from: JournalMark,
        most: usize,
        stop: &AtomicBool,
    ) -> Result<(JournalMark, Touched), JournalError>;
}
