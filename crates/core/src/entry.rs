//! One item in a folder listing.
//!
//! An entry's `name` is what Shile shows. Windows names are UTF-16 and may (very rarely) hold
//! code units that aren't valid Unicode; such a name shows with a replacement character, and the
//! entry keeps Windows' own name beside it ([`Entry::os_name`]). Anything that opens, watches or
//! changes the item builds its path with [`Entry::path_in`] or [`Entry::location_in`], never from
//! the shown name, so the item can't be mistaken for another whose name happens to match what's
//! shown.
//!
//! An item shown inside a folder opened in the details list (Phase 4 task 9,
//! [`crate::inline_tree`]) also says which folder that is ([`Entry::within`]), so its path, its
//! place to go and its identity in the list ([`Entry::relative_path`]) are its own, never those of
//! an item with the same name in the folder listed.

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crate::cloud::CloudStatus;
use crate::navigation::Location;

/// What kind of item an [`Entry`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryKind {
    /// A regular file.
    File,
    /// A folder.
    Dir,
    /// A symbolic link, junction or other name-surrogate reparse point. Never followed
    /// automatically (no cycles, no double counting).
    Link,
}

/// File attributes Shile cares about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Attributes {
    /// Hidden attribute set (or a dot-file on other systems).
    pub hidden: bool,
    /// System attribute set.
    pub system: bool,
    /// Read-only attribute set.
    pub readonly: bool,
    /// Directory attribute set. For a link, this says whether it points to a folder.
    pub directory: bool,
    /// Archive attribute set (changed since the last backup, by the old convention).
    pub archive: bool,
    /// Stored compressed by NTFS.
    pub compressed: bool,
    /// Stored encrypted by Windows (EFS).
    pub encrypted: bool,
    /// Its contents aren't on this PC: reading them would download them (for a folder, listing it
    /// asks the cloud what's in it). Never read without the user asking (S5, S7).
    pub online_only: bool,
    /// Where it stands, when a cloud service keeps it ([`crate::cloud`]).
    pub cloud: Option<CloudStatus>,
}

impl Attributes {
    /// The most letters [`Attributes::letters`] can give.
    pub const MAX_LETTERS: usize = 6;

    /// The attributes as Explorer's Attributes column writes them, in its order: `R` read-only,
    /// `H` hidden, `S` system, `A` archive, `C` compressed, `E` encrypted ("HSA"). Unused bytes
    /// at the end are zero, so comparing two of these arrays compares the letters as text.
    pub fn letter_bytes(self) -> [u8; Self::MAX_LETTERS] {
        let flags = [
            (self.readonly, b'R'),
            (self.hidden, b'H'),
            (self.system, b'S'),
            (self.archive, b'A'),
            (self.compressed, b'C'),
            (self.encrypted, b'E'),
        ];
        let mut out = [0; Self::MAX_LETTERS];
        for (slot, (_, letter)) in out.iter_mut().zip(flags.iter().filter(|(on, _)| *on)) {
            *slot = *letter;
        }
        out
    }

    /// The attribute letters as text ("RA"; empty when none are set).
    pub fn letters(self) -> String {
        self.letter_bytes()
            .iter()
            .take_while(|&&b| b != 0)
            .map(|&b| char::from(b))
            .collect()
    }
}

/// One item in a folder listing: just what a listing returns, so no extra call per file is needed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The item's name as shown (not its full path). Exact unless [`Entry::os_name`] is set.
    pub name: String,
    /// Windows' own name for the item, kept only when it isn't valid Unicode, so `name` can't
    /// hold it exactly. `None` (nearly always) means `name` is exact. Set it with
    /// [`Entry::with_os_name`] or [`shown_name`].
    pub os_name: Option<Box<OsStr>>,
    /// File, folder or link.
    pub kind: EntryKind,
    /// Size in bytes (0 for folders).
    pub size: u64,
    /// Last modified time, when the file system reports it.
    pub modified: Option<SystemTime>,
    /// When the item was created, when the file system reports it.
    pub created: Option<SystemTime>,
    /// Attributes.
    pub attributes: Attributes,
    /// Where the item is below the folder listed: `None` (nearly always) when it's directly in
    /// it; for an item shown inside a folder opened in the list, that folder's path relative to
    /// the one listed (`sub` or `sub\inner`, built from real names).
    pub within: Option<Arc<Path>>,
}

impl Entry {
    /// A file entry with default attributes.
    pub fn file(name: impl Into<String>, size: u64) -> Self {
        Self {
            name: name.into(),
            os_name: None,
            kind: EntryKind::File,
            size,
            modified: None,
            created: None,
            attributes: Attributes::default(),
            within: None,
        }
    }

    /// A folder entry with default attributes.
    pub fn dir(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            os_name: None,
            kind: EntryKind::Dir,
            size: 0,
            modified: None,
            created: None,
            attributes: Attributes {
                directory: true,
                ..Attributes::default()
            },
            within: None,
        }
    }

    /// Whether this item is a real folder (not a link to one).
    pub fn is_dir(&self) -> bool {
        self.kind == EntryKind::Dir
    }

    /// Whether this item opens like a folder: a folder, or a link to one (a junction, say). Such
    /// items sort with the folders, as in Explorer.
    pub fn opens_as_folder(&self) -> bool {
        match self.kind {
            EntryKind::Dir => true,
            EntryKind::Link => self.attributes.directory,
            EntryKind::File => false,
        }
    }

    /// This entry with the name Windows gave it: the shown name and, when that can't be exact,
    /// the real one beside it.
    #[must_use]
    pub fn with_os_name(mut self, os_name: OsString) -> Self {
        (self.name, self.os_name) = shown_name(os_name);
        self
    }

    /// Whether the shown name is exactly Windows' name for the item.
    pub fn has_exact_name(&self) -> bool {
        self.os_name.is_none()
    }

    /// Windows' real name for the item.
    pub fn real_name(&self) -> Cow<'_, OsStr> {
        match &self.os_name {
            Some(os) => Cow::Borrowed(os),
            None => Cow::Borrowed(OsStr::new(&self.name)),
        }
    }

    /// Windows' real name for the item, borrowed.
    fn real_os(&self) -> &OsStr {
        match &self.os_name {
            Some(os) => os,
            None => OsStr::new(&self.name),
        }
    }

    /// The item's full path, when it's in the list of `dir` (directly, or inside a folder opened
    /// there: see [`Entry::within`]). Always the real item, even when its name can't be shown
    /// exactly.
    pub fn path_in(&self, dir: &Path) -> PathBuf {
        match &self.within {
            Some(within) => dir.join(within).join(self.real_os()),
            None => dir.join(self.real_os()),
        }
    }

    /// The item's path relative to the folder listed: its name, or for an item inside an opened
    /// folder `sub\name`. What the list knows the item by (two rows can share a name, never this).
    pub fn relative_path(&self) -> Cow<'_, Path> {
        match &self.within {
            Some(within) => Cow::Owned(within.join(self.real_os())),
            None => Cow::Borrowed(Path::new(self.real_os())),
        }
    }

    /// Whether this is the same item as `other` in the same list (same folder, same real name).
    pub fn same_item(&self, other: &Entry) -> bool {
        self.within == other.within && self.real_os() == other.real_os()
    }

    /// Whether the item is directly in the folder listed (not inside a folder opened there).
    pub fn is_top_level(&self) -> bool {
        self.within.is_none()
    }

    /// How deep inside opened folders the item is: 0 directly in the folder listed.
    pub fn depth(&self) -> usize {
        self.within
            .as_ref()
            .map_or(0, |within| within.components().count())
    }

    /// The item as a place to go, when it's in the list of `folder`. `None` when its name (or a
    /// folder it's inside) can't be shown exactly: locations are built from text, so it would
    /// name some other folder.
    pub fn location_in(&self, folder: &Location) -> Option<Location> {
        if !self.has_exact_name() {
            return None;
        }
        self.folder_in(folder)?.child(&self.name)
    }

    /// The folder holding the item, when it's in the list of `folder`: that folder itself, or
    /// the one below it the item is [`Entry::within`] (a search result's "Open file location").
    pub fn folder_in(&self, folder: &Location) -> Option<Location> {
        // A whole-PC search result carries its folder's full path.
        if let Some(within) = self.within.as_deref().filter(|w| w.is_absolute()) {
            return Location::parse_with(within.to_str()?, None, &|_| None).ok();
        }
        let mut at = folder.clone();
        if let Some(within) = &self.within {
            for part in within.components() {
                at = at.child(part.as_os_str().to_str()?)?;
            }
        }
        Some(at)
    }

    /// The extension after the last dot, without the dot (`""` when there is none). A name
    /// that starts with its only dot (`.gitignore`) has no extension, as in Explorer.
    pub fn extension(&self) -> &str {
        match self.name.rfind('.') {
            Some(0) | None => "",
            Some(i) => &self.name[i + 1..],
        }
    }
}

/// The name to show for Windows' name `os_name`, and the real name to keep beside it when the
/// shown one can't be exact (see [`Entry::os_name`]).
pub fn shown_name(os_name: OsString) -> (String, Option<Box<OsStr>>) {
    match os_name.into_string() {
        Ok(name) => (name, None),
        Err(os_name) => (
            os_name.to_string_lossy().into_owned(),
            Some(os_name.into_boxed_os_str()),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_names_are_exact() {
        let e = Entry::file("a.txt", 1).with_os_name("b.txt".into());
        assert_eq!(e.name, "b.txt");
        assert!(e.has_exact_name());
        assert_eq!(e.path_in(Path::new(r"C:\d")), PathBuf::from(r"C:\d\b.txt"));
        let here = Location::parse(r"C:\d", None).unwrap();
        assert_eq!(
            Entry::dir("sub").location_in(&here),
            Location::parse(r"C:\d\sub", None).ok()
        );
    }

    /// A name with a lone UTF-16 surrogate shows as "a\u{FFFD}", but its path is the real item,
    /// never the lookalike named with a real replacement character, and it isn't a place to go.
    #[cfg(windows)]
    #[test]
    fn names_that_arent_unicode_keep_the_real_one() {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let raw = OsString::from_wide(&[u16::from(b'a'), 0xD800]);
        let e = Entry::dir("x").with_os_name(raw.clone());
        assert_eq!(e.name, "a\u{FFFD}");
        assert!(!e.has_exact_name());
        assert_eq!(e.real_name(), raw.as_os_str());
        let path = e.path_in(Path::new(r"C:\d"));
        assert_eq!(path.file_name(), Some(raw.as_os_str()));
        assert_ne!(path, PathBuf::from("C:\\d\\a\u{FFFD}"));
        assert_eq!(path.as_os_str().encode_wide().last(), Some(0xD800));
        let here = Location::parse(r"C:\d", None).unwrap();
        assert_eq!(e.location_in(&here), None);
        // The lookalike itself is an ordinary, exact name.
        let lookalike = Entry::dir("x").with_os_name("a\u{FFFD}".into());
        assert!(lookalike.has_exact_name());
        assert!(lookalike.location_in(&here).is_some());
    }

    #[test]
    fn items_inside_opened_folders_know_where_they_are() {
        let mut e = Entry::file("a.txt", 1);
        assert!(e.is_top_level());
        assert_eq!(e.depth(), 0);
        assert_eq!(e.relative_path(), Path::new("a.txt"));
        e.within = Some(Arc::from(Path::new(r"sub\inner")));
        assert!(!e.is_top_level());
        assert_eq!(e.depth(), 2);
        assert_eq!(e.relative_path(), Path::new(r"sub\inner\a.txt"));
        assert_eq!(
            e.path_in(Path::new(r"C:\d")),
            PathBuf::from(r"C:\d\sub\inner\a.txt")
        );
        let here = Location::parse(r"C:\d", None).unwrap();
        assert_eq!(
            e.location_in(&here),
            Location::parse(r"C:\d\sub\inner\a.txt", None).ok()
        );
        // The same name directly in the folder is another item.
        let top = Entry::file("a.txt", 1);
        assert!(!e.same_item(&top));
        assert!(e.same_item(&e.clone()));
    }

    #[test]
    fn a_whole_pc_result_knows_its_full_place_from_any_folder() {
        let mut e = Entry::file("a.txt", 1);
        e.within = Some(Arc::from(Path::new(r"D:\Backup\Old")));
        assert_eq!(
            e.path_in(Path::new(r"C:\Users")),
            PathBuf::from(r"D:\Backup\Old\a.txt")
        );
        let here = Location::parse(r"C:\Users", None).unwrap();
        assert_eq!(
            e.folder_in(&here),
            Location::parse(r"D:\Backup\Old", None).ok()
        );
        assert_eq!(
            e.location_in(&here),
            Location::parse(r"D:\Backup\Old\a.txt", None).ok()
        );
        // In a drive's root.
        e.within = Some(Arc::from(Path::new(r"E:\")));
        assert_eq!(
            e.path_in(Path::new(r"C:\Users")),
            PathBuf::from(r"E:\a.txt")
        );
        assert_eq!(e.folder_in(&here), Location::drive('E'));
    }

    #[test]
    fn extension_rules() {
        assert_eq!(Entry::file("photo.JPG", 1).extension(), "JPG");
        assert_eq!(Entry::file("archive.tar.gz", 1).extension(), "gz");
        assert_eq!(Entry::file(".gitignore", 1).extension(), "");
        assert_eq!(Entry::file("README", 1).extension(), "");
        assert_eq!(Entry::file("trailing.", 1).extension(), "");
    }

    #[test]
    fn attribute_letters_follow_explorers_order() {
        assert_eq!(Attributes::default().letters(), "");
        let a = Attributes {
            archive: true,
            hidden: true,
            system: true,
            ..Attributes::default()
        };
        assert_eq!(a.letters(), "HSA");
        let all = Attributes {
            readonly: true,
            hidden: true,
            system: true,
            directory: true,
            archive: true,
            compressed: true,
            encrypted: true,
            ..Attributes::default()
        };
        assert_eq!(all.letters(), "RHSACE");
        // Byte arrays compare like the text: "A" < "HA" < "HSA" < "R".
        let read_only = Attributes {
            readonly: true,
            ..Attributes::default()
        };
        let hidden_archive = Attributes {
            hidden: true,
            archive: true,
            ..Attributes::default()
        };
        let archive = Attributes {
            archive: true,
            ..Attributes::default()
        };
        assert!(archive.letter_bytes() < hidden_archive.letter_bytes());
        assert!(hidden_archive.letter_bytes() < a.letter_bytes());
        assert!(a.letter_bytes() < read_only.letter_bytes());
        assert!(Attributes::default().letter_bytes() < archive.letter_bytes());
    }
}
