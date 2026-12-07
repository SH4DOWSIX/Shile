//! Where a tab can be: the Home page (Phase 2 task 8), the Recycle Bin (Phase 3 task 11), a
//! colour tag's items (Phase 6 task 3) or a folder.
//!
//! A tab's Back / Forward history ([`super::History`]) holds places, so Home and the Bin are
//! stops like any folder: open Home, click Documents, press Back, and Home is back.

use std::fmt;

use super::location::Location;
use crate::tags::Tag;

/// A place a tab can show.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// The Home page: favorites, drives and recent files.
    Home,
    /// The Recycle Bin: what was deleted, from every drive.
    RecycleBin,
    /// The items with a colour tag, from every folder.
    Tagged(Tag),
    /// A folder.
    Folder(Location),
}

impl Place {
    /// The folder, if this is one.
    pub fn folder(&self) -> Option<&Location> {
        match self {
            Self::Home | Self::RecycleBin | Self::Tagged(_) => None,
            Self::Folder(location) => Some(location),
        }
    }

    /// Whether this is the Home page.
    pub fn is_home(&self) -> bool {
        matches!(self, Self::Home)
    }

    /// Whether this is the Recycle Bin.
    pub fn is_recycle_bin(&self) -> bool {
        matches!(self, Self::RecycleBin)
    }

    /// The tag whose items these are, if they are a tag's.
    pub fn tag(&self) -> Option<Tag> {
        match self {
            Self::Tagged(tag) => Some(*tag),
            _ => None,
        }
    }

    /// Whether both are the same place (folders compare as Windows does, ignoring case).
    pub fn same_place(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Home, Self::Home) | (Self::RecycleBin, Self::RecycleBin) => true,
            (Self::Tagged(a), Self::Tagged(b)) => a == b,
            (Self::Folder(a), Self::Folder(b)) => a.same_folder(b),
            _ => false,
        }
    }

    /// The folder above, or `None` at the top (a drive, a computer, the Home page, the Bin).
    pub fn parent(&self) -> Option<Self> {
        self.folder()?.parent().map(Self::Folder)
    }

    /// The name this place is listed under in the folder above. `None` at the top.
    pub fn name_in_parent(&self) -> Option<String> {
        self.folder()?.name_in_parent()
    }
}

impl From<Location> for Place {
    fn from(location: Location) -> Self {
        Self::Folder(location)
    }
}

impl fmt::Display for Place {
    /// A folder's full path; the Home page is written `Home` and the Bin `Recycle Bin` (for logs
    /// and tests: the UI names them through its strings).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Home => write!(f, "Home"),
            Self::RecycleBin => write!(f, "Recycle Bin"),
            Self::Tagged(tag) => write!(f, "Tagged {tag:?}"),
            Self::Folder(location) => write!(f, "{location}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(path: &str) -> Place {
        Place::Folder(Location::parse_with(path, None, &|_| None).expect("valid path"))
    }

    #[test]
    fn home_and_folders_compare_as_places() {
        assert!(Place::Home.same_place(&Place::Home));
        assert!(folder(r"C:\Users").same_place(&folder(r"c:\users")));
        assert!(!Place::Home.same_place(&folder(r"C:\")));
        assert!(!folder(r"C:\").same_place(&Place::Home));
    }

    #[test]
    fn home_has_no_folder_and_nothing_above() {
        assert_eq!(Place::Home.folder(), None);
        assert!(Place::Home.is_home());
        assert_eq!(Place::Home.parent(), None);
        assert_eq!(Place::Home.name_in_parent(), None);
    }

    #[test]
    fn the_bin_is_its_own_place_with_nothing_above() {
        assert!(Place::RecycleBin.same_place(&Place::RecycleBin));
        assert!(!Place::RecycleBin.same_place(&Place::Home));
        assert!(!Place::RecycleBin.same_place(&folder(r"C:\")));
        assert!(Place::RecycleBin.is_recycle_bin());
        assert_eq!(Place::RecycleBin.folder(), None);
        assert_eq!(Place::RecycleBin.parent(), None);
    }

    #[test]
    fn each_tag_is_a_place_of_its_own() {
        let red = Place::Tagged(Tag::Red);
        assert!(red.same_place(&Place::Tagged(Tag::Red)));
        assert!(!red.same_place(&Place::Tagged(Tag::Blue)));
        assert!(!red.same_place(&Place::Home));
        assert_eq!(red.tag(), Some(Tag::Red));
        assert_eq!((red.folder(), red.parent()), (None, None));
        assert_eq!(folder(r"C:\").tag(), None);
    }

    #[test]
    fn a_folder_place_goes_up_like_its_folder() {
        let place = folder(r"C:\Users\me");
        assert!(!place.is_home());
        assert_eq!(place.parent(), Some(folder(r"C:\Users")));
        assert_eq!(place.name_in_parent().as_deref(), Some("me"));
        assert_eq!(folder(r"C:\").parent(), None);
    }
}
