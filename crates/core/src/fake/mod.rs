//! An in-memory file system for tests.
//!
//! Lets tests build any folder tree and inject the failures real disks produce (access denied,
//! missing folders, slow network shares) without touching real files. It can also be written to
//! ([`write`]: the file operations' [`crate::file_ops::Writer`], with a fake Recycle Bin), so the
//! safety rules are tested on it. Paths are compared the
//! way Windows does: case-insensitively, with `/` and `\` treated alike. A name that isn't valid
//! Unicode is matched by its real code units, so it's never confused with the lookalike that's
//! shown with a replacement character (such paths are matched exactly, apart from letter case).

use std::collections::{BTreeMap, HashMap};
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::time::Duration;

use parking_lot::RwLock;

use crate::entry::Entry;
use crate::fs::{Fs, FsError, sleep};

mod write;

pub use write::SHORTCUT_SIZE;

/// Normalised key for a path: lowercase, backslashes, no trailing separator.
fn key(path: &Path) -> String {
    let Some(text) = path.to_str() else {
        return odd_key(path.as_os_str());
    };
    let mut s = text.replace('/', "\\").to_lowercase();
    while s.len() > 1 && s.ends_with('\\') && !s.ends_with(":\\") {
        s.pop();
    }
    s
}

/// Key for one name inside a folder.
fn name_key(name: &OsStr) -> String {
    name.to_str()
        .map_or_else(|| odd_key(name), str::to_lowercase)
}

/// Key for text that isn't valid Unicode: its debug spelling, which writes the odd code units
/// as escapes (`\u{d800}`) and is quoted, so it can't equal any ordinary key.
fn odd_key(text: &OsStr) -> String {
    format!("{text:?}").to_lowercase()
}

fn split_parent(path: &Path) -> Option<(String, OsString)> {
    let parent = path.parent()?;
    let name = path.file_name()?.to_os_string();
    Some((key(parent), name))
}

#[derive(Default)]
struct State {
    /// Folder key → its children, by lowercase name.
    dirs: HashMap<String, BTreeMap<String, Entry>>,
    /// Paths whose reads fail with this error.
    failures: HashMap<String, FsError>,
    /// Paths whose reads take this long.
    delays: HashMap<String, Duration>,
    /// Files' "downloaded from the internet" notes, by path key. They stay with the path, not
    /// the item: a moved or renamed file leaves its note behind (no test needs more).
    notes: HashMap<String, Vec<u8>>,
    /// What the writer is told to do differently (see [`write`]).
    writes: write::WriteState,
}

/// An in-memory file system. Cheap to clone the handle via `Arc`.
#[derive(Default)]
pub struct FakeFs {
    state: RwLock<State>,
}

impl FakeFs {
    /// An empty file system.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates the folder at `path` and every missing parent.
    pub fn add_dir(&self, path: impl AsRef<Path>) -> &Self {
        let path = path.as_ref();
        let mut st = self.state.write();
        Self::ensure_dir(&mut st, path);
        self
    }

    /// Adds (or replaces) a file entry inside its parent folder, creating missing parents.
    pub fn add_entry(&self, dir: impl AsRef<Path>, entry: Entry) -> &Self {
        let dir = dir.as_ref();
        let mut st = self.state.write();
        Self::ensure_dir(&mut st, dir);
        if entry.is_dir() {
            Self::ensure_dir(&mut st, &entry.path_in(dir));
        }
        if let Some(children) = st.dirs.get_mut(&key(dir)) {
            children.insert(name_key(&entry.real_name()), entry);
        }
        self
    }

    /// Adds a file of `size` bytes at `path`.
    pub fn add_file(&self, path: impl AsRef<Path>, size: u64) -> &Self {
        let path = path.as_ref();
        if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
            let entry = Entry::file("", size).with_os_name(name.to_os_string());
            self.add_entry(parent, entry);
        }
        self
    }

    /// Gives the file at `path` a "downloaded from the internet" note with these bytes.
    pub fn add_download_note(&self, path: impl AsRef<Path>, note: &[u8]) -> &Self {
        self.state
            .write()
            .notes
            .insert(key(path.as_ref()), note.to_vec());
        self
    }

    /// Makes every read of `path` fail with `error`.
    pub fn fail(&self, path: impl AsRef<Path>, error: FsError) -> &Self {
        self.state
            .write()
            .failures
            .insert(key(path.as_ref()), error);
        self
    }

    /// Makes every read of `path` take `delay` (a slow network share).
    pub fn delay(&self, path: impl AsRef<Path>, delay: Duration) -> &Self {
        self.state.write().delays.insert(key(path.as_ref()), delay);
        self
    }

    fn ensure_dir(st: &mut State, path: &Path) {
        st.dirs.entry(key(path)).or_default();
        let mut child = path;
        while let Some((parent_key, name)) = split_parent(child) {
            let parent = st.dirs.entry(parent_key).or_default();
            parent
                .entry(name_key(&name))
                .or_insert_with(|| Entry::dir("").with_os_name(name));
            match child.parent() {
                Some(p) => child = p,
                None => break,
            }
        }
    }

    /// The failure and delay configured for `k`, applied before answering.
    fn gate(&self, k: &str) -> Result<(), FsError> {
        let (delay, failure) = {
            let st = self.state.read();
            (st.delays.get(k).copied(), st.failures.get(k).cloned())
        };
        if let Some(d) = delay {
            sleep(d);
        }
        failure.map_or(Ok(()), Err)
    }
}

impl Fs for FakeFs {
    fn read_dir(&self, dir: &Path) -> Result<Vec<Entry>, FsError> {
        let k = key(dir);
        self.gate(&k)?;
        let st = self.state.read();
        if let Some(children) = st.dirs.get(&k) {
            return Ok(children.values().cloned().collect());
        }
        // Exists as a file inside its parent?
        let is_file = split_parent(dir)
            .and_then(|(p, n)| st.dirs.get(&p).map(|c| c.contains_key(&name_key(&n))))
            .unwrap_or(false);
        Err(if is_file {
            FsError::NotADirectory
        } else {
            FsError::NotFound
        })
    }

    fn metadata(&self, path: &Path) -> Result<Entry, FsError> {
        let k = key(path);
        self.gate(&k)?;
        let st = self.state.read();
        let Some((parent, name)) = split_parent(path) else {
            // A drive's root has no entry of its own: it's there if it was made.
            return st
                .dirs
                .get(&k)
                .map(|_| Entry::dir(k.clone()))
                .ok_or(FsError::NotFound);
        };
        st.dirs
            .get(&parent)
            .and_then(|c| c.get(&name_key(&name)))
            .cloned()
            .ok_or(FsError::NotFound)
    }

    fn download_note(&self, path: &Path) -> Result<Option<Vec<u8>>, FsError> {
        let k = key(path);
        self.gate(&k)?;
        Ok(self.state.read().notes.get(&k).cloned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn names(mut v: Vec<Entry>) -> Vec<String> {
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v.into_iter().map(|e| e.name).collect()
    }

    #[test]
    fn builds_tree_with_parents() {
        let fs = FakeFs::new();
        fs.add_file(r"C:\Users\me\Docs\a.txt", 10);
        assert_eq!(
            names(fs.read_dir(Path::new(r"C:\Users\me")).unwrap_or_default()),
            ["Docs"]
        );
        assert_eq!(
            names(
                fs.read_dir(Path::new(r"C:\Users\me\Docs"))
                    .unwrap_or_default()
            ),
            ["a.txt"]
        );
        assert_eq!(
            fs.metadata(Path::new(r"C:\Users\me\Docs\a.txt"))
                .map(|e| e.size),
            Ok(10)
        );
    }

    #[test]
    fn paths_compare_like_windows() {
        let fs = FakeFs::new();
        fs.add_file(r"C:\Data\File.TXT", 1);
        assert!(fs.read_dir(Path::new("c:/data/")).is_ok());
        assert_eq!(
            fs.metadata(Path::new(r"C:\DATA\file.txt")).map(|e| e.name),
            Ok("File.TXT".into())
        );
    }

    /// A name that isn't valid Unicode and its lookalike (shown the same way) are two items.
    #[cfg(windows)]
    #[test]
    fn odd_names_are_not_their_lookalikes() {
        use std::os::windows::ffi::OsStringExt;
        let odd = OsString::from_wide(&[u16::from(b'a'), 0xD800]);
        let lookalike = "C:\\d\\a\u{FFFD}";
        let fs = FakeFs::new();
        fs.add_file(Path::new(r"C:\d").join(&odd), 1)
            .add_file(lookalike, 2);
        let listed = fs.read_dir(Path::new(r"C:\d")).unwrap_or_default();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed.iter().filter(|e| e.has_exact_name()).count(), 1);
        let odd_entry = listed.iter().find(|e| !e.has_exact_name());
        assert_eq!(odd_entry.map(|e| e.size), Some(1));
        assert_eq!(
            fs.metadata(&Path::new(r"C:\d").join(&odd)).map(|e| e.size),
            Ok(1)
        );
        assert_eq!(fs.metadata(Path::new(lookalike)).map(|e| e.size), Ok(2));
    }

    #[test]
    fn errors() {
        let fs = FakeFs::new();
        fs.add_file(r"C:\a\b.txt", 1)
            .fail(r"C:\secret", FsError::AccessDenied);
        fs.add_dir(r"C:\secret");
        assert_eq!(
            fs.read_dir(Path::new(r"C:\missing")),
            Err(FsError::NotFound)
        );
        assert_eq!(
            fs.read_dir(Path::new(r"C:\a\b.txt")),
            Err(FsError::NotADirectory)
        );
        assert_eq!(
            fs.read_dir(Path::new(r"C:\secret")),
            Err(FsError::AccessDenied)
        );
    }

    #[test]
    fn slow_folder_is_slow() {
        let fs = FakeFs::new();
        fs.add_dir(r"\\server\share")
            .delay(r"\\server\share", Duration::from_millis(50));
        let t = Instant::now();
        assert!(fs.read_dir(Path::new(r"\\server\share")).is_ok());
        assert!(t.elapsed() >= Duration::from_millis(50));
    }
}
