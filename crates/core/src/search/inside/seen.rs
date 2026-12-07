//! What reading each file for a set of `content:` words gave ([`super`]).
//!
//! A search is run again whenever Shile changes something where it searched, when a filter is
//! added, or on F5. Reading every file again each time would keep a deleted result on screen for
//! as long as the first search took; so what a file gave is kept and used again while its size and
//! date stay the same and the words are the same. The list draws its snippets from here too.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::RwLock;

use super::{Looked, Snippet};
use crate::entry::Entry;

/// Files without the words are only remembered up to this many.
const MAX_WITHOUT: usize = 200_000;
/// A file changed this shortly before it was read may change again without its date showing it
/// (dates are compared by the second), so what it gave isn't relied on.
const TOO_FRESH: Duration = Duration::from_secs(3);

/// What a file was like when it was read, and what that gave.
#[derive(Debug)]
struct Past {
    size: u64,
    /// Its date in whole seconds (the whole-PC index keeps no more).
    modified: Option<u64>,
    /// The date may not show a change made since.
    unsure: bool,
    snippet: Option<Arc<Snippet>>,
}

/// What files gave, for one set of words.
#[derive(Debug, Default)]
pub struct Seen {
    words: Vec<String>,
    files: RwLock<HashMap<PathBuf, Past>>,
}

fn seconds(at: Option<SystemTime>) -> Option<u64> {
    at?.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
}

impl Seen {
    /// Nothing seen yet, for `words`.
    pub fn new(words: &[String]) -> Self {
        Self {
            words: words.to_vec(),
            files: RwLock::default(),
        }
    }

    /// Whether this is about exactly `words`.
    pub fn is_for(&self, words: &[String]) -> bool {
        self.words == words
    }

    /// The line to show under the file at `path`, if it holds the words.
    pub fn snippet(&self, path: &Path) -> Option<Arc<Snippet>> {
        self.files.read().get(path)?.snippet.clone()
    }

    /// Whether the file `entry` at `path` holds the words, if it was read and hasn't changed
    /// since.
    pub(super) fn recall(&self, path: &Path, entry: &Entry) -> Option<bool> {
        let files = self.files.read();
        let past = files.get(path)?;
        let same = !past.unsure
            && past.size == entry.size
            && past.modified.is_some()
            && past.modified == seconds(entry.modified);
        same.then_some(past.snippet.is_some())
    }

    /// Keeps what reading `entry` at `path` gave (`read_at`: when reading it began).
    pub(super) fn keep(&self, path: PathBuf, entry: &Entry, looked: &Looked, read_at: SystemTime) {
        let snippet = match looked {
            Looked::Found(snippet) => Some(Arc::new(snippet.clone())),
            Looked::NotFound => None,
            // It may well be readable next time.
            Looked::Skipped => {
                self.files.write().remove(&path);
                return;
            }
        };
        let mut files = self.files.write();
        if snippet.is_none() && files.len() >= MAX_WITHOUT {
            files.remove(&path);
            return;
        }
        let unsure = entry.modified.is_none_or(|at| at + TOO_FRESH > read_at);
        files.insert(
            path,
            Past {
                size: entry.size,
                modified: seconds(entry.modified),
                unsure,
                snippet,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn file(size: u64, modified: u64) -> Entry {
        let mut e = Entry::file("a.txt", size);
        e.modified = Some(at(modified));
        e
    }

    #[test]
    fn a_file_is_remembered_until_it_changes() {
        let seen = Seen::new(&["word".to_owned()]);
        assert!(seen.is_for(&["word".to_owned()]) && !seen.is_for(&[]));
        let path = Path::new(r"C:\a.txt");
        assert_eq!(seen.recall(path, &file(5, 100)), None);
        let found = Looked::Found(Snippet::default());
        seen.keep(path.into(), &file(5, 100), &found, at(1000));
        assert_eq!(seen.recall(path, &file(5, 100)), Some(true));
        assert!(seen.snippet(path).is_some());
        assert_eq!(seen.recall(path, &file(6, 100)), None, "another size");
        assert_eq!(seen.recall(path, &file(5, 101)), None, "another date");
        seen.keep(path.into(), &file(5, 100), &Looked::NotFound, at(1000));
        assert_eq!(seen.recall(path, &file(5, 100)), Some(false));
        assert!(seen.snippet(path).is_none());
        seen.keep(path.into(), &file(5, 100), &Looked::Skipped, at(1000));
        assert_eq!(seen.recall(path, &file(5, 100)), None, "tried again");
    }

    #[test]
    fn a_file_changed_just_before_it_was_read_is_read_again() {
        let seen = Seen::new(&[]);
        let path = Path::new(r"C:\a.txt");
        seen.keep(path.into(), &file(5, 999), &Looked::NotFound, at(1000));
        assert_eq!(seen.recall(path, &file(5, 999)), None);
        // A file without a date is never relied on.
        seen.keep(
            path.into(),
            &Entry::file("a", 5),
            &Looked::NotFound,
            at(1000),
        );
        assert_eq!(seen.recall(path, &Entry::file("a", 5)), None);
    }
}
