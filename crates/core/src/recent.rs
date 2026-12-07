//! The files opened recently, for the Home page (Phase 2 task 8).
//!
//! Windows keeps its own list: a shortcut (`.lnk`) in the user's Recent folder for each file or
//! folder opened, touched again each time it's reopened. Shile only **reads** that list, never
//! changes it. This module picks what to show from it: newest first, files only (folders are
//! reached through favorites and the tree), each file once, at most a few. Reading the shortcuts
//! themselves is the platform layer's job (`shile_platform::recent`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// How many recent files the Home page shows.
pub const SHOWN: usize = 20;

/// How many of the newest shortcuts are read at most to find [`SHOWN`] files (the list also
/// holds folders, duplicates and shortcuts to things that aren't files).
pub const READ_AT_MOST: usize = 80;

/// One shortcut in Windows' Recent folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    /// The shortcut file itself.
    pub path: PathBuf,
    /// When it was last written: when its file was last opened.
    pub modified: SystemTime,
}

/// Where a shortcut points, as the shortcut itself records it (nothing at the target is read).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub path: PathBuf,
    pub is_folder: bool,
}

/// A file opened recently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentFile {
    /// The file's full path.
    pub path: PathBuf,
    /// When it was last opened.
    pub opened: SystemTime,
}

impl RecentFile {
    /// The file's name.
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.to_string_lossy().into_owned())
    }

    /// The folder holding it, if it has one.
    pub fn folder(&self) -> Option<&Path> {
        self.path.parent().filter(|dir| !dir.as_os_str().is_empty())
    }

    /// The file's extension, without the dot (empty if it has none).
    pub fn extension(&self) -> String {
        self.path
            .extension()
            .map(|ext| ext.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// Picks the recent files to show from `shortcuts`: newest first, reading at most
/// [`READ_AT_MOST`] of them through `resolve` (which says where one points, or `None` if it
/// points at nothing usable), skipping folders and files already listed, and stopping at
/// [`SHOWN`].
pub fn pick(
    mut shortcuts: Vec<Shortcut>,
    mut resolve: impl FnMut(&Path) -> Option<Target>,
) -> Vec<RecentFile> {
    shortcuts.sort_by_key(|shortcut| std::cmp::Reverse(shortcut.modified));
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    for shortcut in shortcuts.into_iter().take(READ_AT_MOST) {
        if files.len() == SHOWN {
            break;
        }
        let Some(target) = resolve(&shortcut.path) else {
            continue;
        };
        if target.is_folder || target.path.as_os_str().is_empty() {
            continue;
        }
        // Windows' names ignore case, so the same file may be listed twice in different cases.
        if !seen.insert(target.path.to_string_lossy().to_lowercase()) {
            continue;
        }
        files.push(RecentFile {
            path: target.path,
            opened: shortcut.modified,
        });
    }
    files
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    fn shortcut(name: &str, seconds: u64) -> Shortcut {
        Shortcut {
            path: PathBuf::from(format!(r"C:\Recent\{name}.lnk")),
            modified: at(seconds),
        }
    }

    /// Resolves `X.lnk` to `C:\files\X`; names starting with `dir` are folders, `web` is nothing.
    fn resolve(path: &Path) -> Option<Target> {
        let name = path.file_stem()?.to_string_lossy().into_owned();
        if name.starts_with("web") {
            return None;
        }
        Some(Target {
            path: PathBuf::from(format!(r"C:\files\{name}")),
            is_folder: name.starts_with("dir"),
        })
    }

    fn names(files: &[RecentFile]) -> Vec<String> {
        files.iter().map(RecentFile::name).collect()
    }

    #[test]
    fn newest_files_come_first_without_folders_or_dead_links() {
        let shortcuts = vec![
            shortcut("old.txt", 10),
            shortcut("dir Photos", 50),
            shortcut("new.pdf", 40),
            shortcut("web page", 60),
            shortcut("middle.docx", 20),
        ];
        let files = pick(shortcuts, resolve);
        assert_eq!(names(&files), ["new.pdf", "middle.docx", "old.txt"]);
        assert_eq!(files[0].opened, at(40));
    }

    #[test]
    fn a_file_listed_twice_shows_once_at_its_newest() {
        let shortcuts = vec![
            shortcut("Report.pdf", 10),
            shortcut("report.PDF", 30),
            shortcut("other.txt", 20),
        ];
        let files = pick(shortcuts, resolve);
        assert_eq!(names(&files), ["report.PDF", "other.txt"]);
    }

    #[test]
    fn at_most_a_few_are_shown_and_only_so_many_are_read() {
        let many: Vec<Shortcut> = (0..200).map(|n| shortcut(&format!("f{n}"), n)).collect();
        let mut read = 0;
        let files = pick(many, |path| {
            read += 1;
            resolve(path)
        });
        assert_eq!(files.len(), SHOWN);
        assert_eq!(read, SHOWN, "stops reading once enough are found");
        assert_eq!(files[0].name(), "f199");

        let folders: Vec<Shortcut> = (0..200).map(|n| shortcut(&format!("dir{n}"), n)).collect();
        let mut read = 0;
        let files = pick(folders, |path| {
            read += 1;
            resolve(path)
        });
        assert!(files.is_empty());
        assert_eq!(read, READ_AT_MOST, "gives up after reading enough");
    }

    #[test]
    fn a_recent_file_knows_its_name_folder_and_extension() {
        let file = RecentFile {
            path: PathBuf::from(r"D:\Work\plan.final.xlsx"),
            opened: at(0),
        };
        assert_eq!(file.name(), "plan.final.xlsx");
        assert_eq!(file.folder(), Some(Path::new(r"D:\Work")));
        assert_eq!(file.extension(), "xlsx");
    }
}
