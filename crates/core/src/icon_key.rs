//! Which system icon a file needs, so icons are fetched once and shared where they can be.
//!
//! Most files look the same as every other file of their type, so one icon per extension serves
//! them all and no file has to be read. Programs, shortcuts and icon files each carry their own
//! picture, so those are fetched per file.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::entry::Entry;

/// Extensions whose files each have their own icon.
const OWN_ICON: [&str; 10] = [
    "exe",
    "lnk",
    "ico",
    "cur",
    "ani",
    "url",
    "scr",
    "cpl",
    "msc",
    "appref-ms",
];

/// What an icon is fetched and cached by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum IconKey {
    /// Shared by every file with this (lowercase) extension; `""` for no extension.
    Extension(String),
    /// This one file's own icon.
    File(PathBuf),
}

impl IconKey {
    /// The key for the file `entry` listed in `dir`. One whose contents aren't on this PC shows its
    /// type's icon: reading its own would download it.
    pub fn for_entry(dir: &Path, entry: &Entry) -> Self {
        if entry.attributes.online_only {
            return Self::Extension(entry.extension().to_lowercase());
        }
        // An item inside a folder opened in the list is in that folder.
        let nested = entry.within.as_ref().map(|within| dir.join(within));
        let dir = nested.as_deref().unwrap_or(dir);
        Self::for_file(dir, entry.real_name(), entry.extension())
    }

    /// The key for the file `name` (its real name, see `Entry::real_name`) inside `dir`.
    pub fn for_file(dir: &Path, name: impl AsRef<OsStr>, extension: &str) -> Self {
        let extension = extension.to_lowercase();
        if OWN_ICON.contains(&extension.as_str()) {
            Self::File(dir.join(name.as_ref()))
        } else {
            Self::Extension(extension)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_files_share_one_icon_per_extension() {
        let dir = Path::new(r"C:\docs");
        assert_eq!(
            IconKey::for_file(dir, "a.PDF", "PDF"),
            IconKey::Extension("pdf".into())
        );
        assert_eq!(
            IconKey::for_file(dir, "README", ""),
            IconKey::Extension(String::new())
        );
    }

    #[test]
    fn a_program_that_is_only_online_shares_its_types_icon() {
        let dir = Path::new(r"C:\cloud");
        let mut tool = Entry::file("Tool.EXE", 5);
        assert_eq!(
            IconKey::for_entry(dir, &tool),
            IconKey::File(dir.join("Tool.EXE"))
        );
        tool.within = Some(Path::new("sub").into());
        assert_eq!(
            IconKey::for_entry(dir, &tool),
            IconKey::File(dir.join(r"sub\Tool.EXE"))
        );
        tool.attributes.online_only = true;
        assert_eq!(
            IconKey::for_entry(dir, &tool),
            IconKey::Extension("exe".into())
        );
    }

    #[test]
    fn programs_and_shortcuts_get_their_own() {
        let dir = Path::new(r"C:\apps");
        assert_eq!(
            IconKey::for_file(dir, "Tool.EXE", "EXE"),
            IconKey::File(dir.join("Tool.EXE"))
        );
        assert_eq!(
            IconKey::for_file(dir, "Game.lnk", "lnk"),
            IconKey::File(dir.join("Game.lnk"))
        );
    }
}
