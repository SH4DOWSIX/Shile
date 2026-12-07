//! The folders the user opened most recently, newest first (the command palette's "Recent
//! folders", Phase 2 task 11).
//!
//! A folder moves to the top each time it's shown; the same folder is never listed twice (matched
//! without regard to letter case, as Windows does), and only the newest [`MAX_FOLDERS`] are kept.
//! The Home page isn't a folder and isn't listed.
//!
//! Kept in `%APPDATA%\Shile\recent_folders.json` by the shared safe file store
//! ([`crate::json_store`]). Reading is forgiving: an entry that isn't a usable folder path is
//! dropped on its own. Nothing here touches the folders themselves.

use serde::{Deserialize, Serialize};

use crate::json_store::{Document, JsonStore};
use crate::lenient::{lenient, lenient_list};
use crate::navigation::Location;

/// The file format version, written into every file so future versions can migrate.
pub const VERSION: u32 = 1;

/// How many folders are remembered at most; the oldest goes first.
pub const MAX_FOLDERS: usize = 20;

/// The recent folders file at one location. Shared between threads (`Send + Sync`).
pub type RecentFoldersStore = JsonStore<RecentFolders>;

/// The most recently shown folders, newest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Stored")]
pub struct RecentFolders {
    version: u32,
    /// Full paths, newest first.
    folders: Vec<String>,
    /// Values this version doesn't know (written by a newer Shile), kept and written back.
    #[serde(flatten)]
    unknown: serde_json::Map<String, serde_json::Value>,
}

impl Default for RecentFolders {
    fn default() -> Self {
        Self {
            version: VERSION,
            folders: Vec::new(),
            unknown: serde_json::Map::new(),
        }
    }
}

impl Document for RecentFolders {
    const NAME: &'static str = "recent_folders";

    fn before_saving(&mut self) {
        self.version = self.version.max(VERSION);
    }
}

/// Reads a stored path back (no `%VARIABLES%` are expanded: these were real paths).
fn read(path: &str) -> Option<Location> {
    Location::parse_with(path, None, &|_| None).ok()
}

impl RecentFolders {
    /// `folder` was just shown: it goes to the top.
    pub fn visit(&mut self, folder: &Location) {
        let path = folder.to_string();
        let key = path.to_lowercase();
        self.folders.retain(|p| p.to_lowercase() != key);
        self.folders.insert(0, path);
        self.folders.truncate(MAX_FOLDERS);
    }

    /// Forgets `folder` (say, it no longer exists).
    pub fn forget(&mut self, folder: &Location) {
        let key = folder.to_string().to_lowercase();
        self.folders.retain(|p| p.to_lowercase() != key);
    }

    /// The folders, newest first.
    pub fn folders(&self) -> Vec<Location> {
        self.folders.iter().filter_map(|p| read(p)).collect()
    }

    /// How many folders are listed.
    pub fn len(&self) -> usize {
        self.folders.len()
    }

    /// Whether no folder is listed.
    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }
}

/// The file as read, before unusable entries and repeats are dropped.
#[derive(Deserialize)]
#[serde(default)]
struct Stored {
    #[serde(deserialize_with = "lenient")]
    version: u32,
    #[serde(deserialize_with = "lenient_list")]
    folders: Vec<String>,
    #[serde(flatten)]
    unknown: serde_json::Map<String, serde_json::Value>,
}

impl Default for Stored {
    fn default() -> Self {
        let empty = RecentFolders::default();
        Self {
            version: empty.version,
            folders: empty.folders,
            unknown: empty.unknown,
        }
    }
}

impl From<Stored> for RecentFolders {
    /// Keeps usable paths only, the first of each folder (the newest), at most [`MAX_FOLDERS`].
    fn from(stored: Stored) -> Self {
        let mut folders: Vec<String> = Vec::with_capacity(stored.folders.len());
        for location in stored.folders.iter().filter_map(|p| read(p)) {
            let path = location.to_string();
            let key = path.to_lowercase();
            if !folders.iter().any(|p| p.to_lowercase() == key) {
                folders.push(path);
            }
        }
        folders.truncate(MAX_FOLDERS);
        Self {
            // Never below this version (an unusable number reads as 0); a newer one is kept.
            version: stored.version.max(VERSION),
            folders,
            unknown: stored.unknown,
        }
    }
}

/// The store for `recent_folders.json` in Shile's folder, if Windows says where that is.
pub fn default_store() -> Option<RecentFoldersStore> {
    crate::data_folder::app_data_dir().map(RecentFoldersStore::in_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn location(path: &str) -> Location {
        match Location::parse_with(path, None, &|_| None) {
            Ok(location) => location,
            Err(e) => panic!("{path}: {e:?}"),
        }
    }

    fn paths(recent: &RecentFolders) -> Vec<String> {
        recent.folders().iter().map(ToString::to_string).collect()
    }

    #[test]
    fn newest_first_without_repeats() {
        let mut recent = RecentFolders::default();
        recent.visit(&location(r"C:\Windows"));
        recent.visit(&location(r"D:\Photos"));
        recent.visit(&location(r"c:\WINDOWS"));
        assert_eq!(paths(&recent), [r"C:\WINDOWS", r"D:\Photos"]);
        recent.forget(&location(r"d:\photos"));
        assert_eq!(paths(&recent), [r"C:\WINDOWS"]);
    }

    #[test]
    fn keeps_only_the_newest() {
        let mut recent = RecentFolders::default();
        for i in 0..MAX_FOLDERS + 5 {
            recent.visit(&location(&format!(r"D:\Folder {i}")));
        }
        assert_eq!(recent.len(), MAX_FOLDERS);
        let newest = format!(r"D:\Folder {}", MAX_FOLDERS + 4);
        assert_eq!(paths(&recent)[0], newest);
        assert!(!paths(&recent).contains(&r"D:\Folder 0".to_owned()));
    }

    #[test]
    fn network_folders_are_kept_too() {
        let mut recent = RecentFolders::default();
        recent.visit(&location(r"\\nas\media\Films"));
        let text = serde_json::to_string(&recent).unwrap();
        let back: RecentFolders = serde_json::from_str(&text).unwrap();
        assert_eq!(paths(&back), [r"\\nas\media\Films"]);
    }

    #[test]
    fn reading_is_forgiving() {
        let text = r#"{
            "version": "nonsense",
            "folders": ["C:\\Windows", 7, "not a path", "c:\\windows", "D:\\"],
            "from_the_future": true
        }"#;
        let recent: RecentFolders = serde_json::from_str(text).unwrap();
        assert_eq!(paths(&recent), [r"C:\Windows", r"D:\"]);
        assert_eq!(recent.version, VERSION);
        // What a newer version wrote is kept.
        let written = serde_json::to_value(&recent).unwrap();
        assert_eq!(written["from_the_future"], true);
    }

    #[test]
    fn a_damaged_file_reads_as_empty() {
        let recent: RecentFolders = serde_json::from_str(r#"{"folders": 5}"#).unwrap();
        assert!(recent.is_empty());
    }
}
