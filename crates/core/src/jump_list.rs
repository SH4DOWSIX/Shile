//! The menu of Shile's taskbar button (its "jump list", Phase 7 task 3): which favorites and recent
//! folders it lists, and the command line each one starts Shile with.
//!
//! Windows keeps and shows the menu itself, also while Shile is closed; `platform::jump_list` hands
//! it over and `app::jump_list` keeps it current. An item the user took out there ("Remove from
//! this list") must not be listed again: Windows says which those were when the next list is made.

use crate::favorites::Shown;
use crate::navigation::{Location, Root};
use crate::places::KnownFolder;

/// How many recent folders keep their place however many favorites there are.
const RECENT_AT_LEAST: usize = 4;

/// The longest command line listed, in UTF-16 units: Windows cuts longer ones short, which would
/// lead somewhere else.
const MAX_ARGUMENT: usize = 1000;

/// The picture beside an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    Folder,
    Drive,
    /// A computer on the network, or one of its shares.
    Network,
    Known(KnownFolder),
}

/// A folder in the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub title: String,
    /// The full path: what opens, and the hint while pointing at it.
    pub path: String,
    pub picture: Picture,
}

impl Item {
    /// What Shile is started with when the item is clicked.
    pub fn argument(&self) -> String {
        quoted(&self.path)
    }

    fn fits(&self) -> bool {
        self.argument().encode_utf16().count() <= MAX_ARGUMENT
    }
}

impl From<&Shown> for Item {
    fn from(favorite: &Shown) -> Self {
        Self {
            title: favorite.label.clone(),
            picture: favorite
                .known
                .map_or_else(|| picture_of(&favorite.location), Picture::Known),
            path: favorite.location.to_string(),
        }
    }
}

impl From<&Location> for Item {
    fn from(folder: &Location) -> Self {
        Self {
            title: folder.name(),
            path: folder.to_string(),
            picture: picture_of(folder),
        }
    }
}

fn picture_of(folder: &Location) -> Picture {
    match (folder.root(), folder.parent()) {
        (Root::Drive(_), None) => Picture::Drive,
        (Root::Server(_), _) => Picture::Network,
        (Root::Share { .. }, above) if above.as_ref().is_some_and(Location::is_server) => {
            Picture::Network
        }
        _ => Picture::Folder,
    }
}

/// The folders in the menu, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folders {
    pub favorites: Vec<Item>,
    pub recent: Vec<Item>,
}

impl Folders {
    /// What is really listed: nothing whose command line is in `removed` (taken out by the user), no
    /// folder twice, and no more than `slots` in all.
    pub fn fitted(&self, removed: &[String], slots: usize) -> Self {
        let usable = |item: &&Item| item.fits() && !is_among(item, removed);
        let mut favorites: Vec<Item> = self.favorites.iter().filter(usable).cloned().collect();
        let mut recent: Vec<Item> = self
            .recent
            .iter()
            .filter(usable)
            .filter(|item| !self.favorites.iter().any(|f| same(&f.path, &item.path)))
            .cloned()
            .collect();
        let kept_for_recent = recent.len().min(RECENT_AT_LEAST).min(slots / 2);
        favorites.truncate(slots - kept_for_recent);
        recent.truncate(slots - favorites.len());
        Self { favorites, recent }
    }
}

/// Whether `item` is one of those the user took out of the menu (`removed`: their command lines).
pub fn is_among(item: &Item, removed: &[String]) -> bool {
    let argument = item.argument();
    removed.iter().any(|gone| same(gone, &argument))
}

/// Whether the recent folder `item` was opened again after the menu was made from `before`: opening
/// a folder puts it ahead of those that were ahead of it, and that's how it stands in `now`.
pub fn opened_since(item: &Item, before: &[Item], now: &[Item]) -> bool {
    let at = |list: &[Item], path: &str| list.iter().position(|i| same(&i.path, path));
    let Some(now_at) = at(now, &item.path) else {
        return false;
    };
    let Some(before_at) = at(before, &item.path) else {
        return true;
    };
    before[..before_at]
        .iter()
        .any(|ahead| at(now, &ahead.path).is_some_and(|ahead| ahead > now_at))
}

/// Letter case doesn't matter in Windows' paths.
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// `path` as one word of a command line. A backslash before the closing quote would escape it
/// (`"C:\"`), so those at the end are doubled.
fn quoted(path: &str) -> String {
    let at_end = path.len() - path.trim_end_matches('\\').len();
    format!("\"{path}{}\"", "\\".repeat(at_end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(paths: &[&str]) -> Vec<Item> {
        paths
            .iter()
            .map(|path| Item::from(&Location::parse(path, None).unwrap()))
            .collect()
    }

    fn many(letter: char, count: usize) -> Vec<Item> {
        let paths: Vec<String> = (0..count).map(|n| format!(r"{letter}:\{n}")).collect();
        items(&paths.iter().map(String::as_str).collect::<Vec<_>>())
    }

    fn paths(items: &[Item]) -> Vec<&str> {
        items.iter().map(|item| item.path.as_str()).collect()
    }

    #[test]
    fn the_command_line_keeps_a_drives_backslash() {
        assert_eq!(quoted(r"C:\"), r#""C:\\""#);
        assert_eq!(quoted(r"D:\My Files"), r#""D:\My Files""#);
    }

    #[test]
    fn a_favorite_has_its_own_name_and_picture() {
        let mut favorite = Shown {
            index: 0,
            location: Location::parse(r"D:\Docs", None).unwrap(),
            label: "Papers".into(),
            default_label: "Documents".into(),
            known: Some(KnownFolder::Documents),
        };
        let item = Item::from(&favorite);
        assert_eq!(item.title, "Papers");
        assert_eq!(item.path, r"D:\Docs");
        assert_eq!(item.picture, Picture::Known(KnownFolder::Documents));
        favorite.known = None;
        assert_eq!(Item::from(&favorite).picture, Picture::Folder);
        let pictures: Vec<Picture> = items(&[r"C:\", r"\\nas\media", r"\\nas\media\x"])
            .iter()
            .map(|item| item.picture)
            .collect();
        assert_eq!(
            pictures,
            [Picture::Drive, Picture::Network, Picture::Folder]
        );
    }

    #[test]
    fn what_was_taken_out_and_repeats_are_left_out() {
        let folders = Folders {
            favorites: items(&[r"D:\Work", r"D:\Music"]),
            recent: items(&[r"d:\work", r"D:\Old", r"C:\", r"D:\MUSIC"]),
        };
        let removed = [r#""d:\old""#.to_owned(), r#""D:\Music""#.to_owned()];
        let fitted = folders.fitted(&removed, 10);
        assert_eq!(paths(&fitted.favorites), [r"D:\Work"]);
        assert_eq!(paths(&fitted.recent), [r"C:\"]);
    }

    #[test]
    fn a_folder_opened_again_is_told_from_one_that_only_moved_up() {
        let before = items(&[r"D:\A", r"D:\B", r"D:\C"]);
        let since =
            |path: &str, now: &[&str]| opened_since(&items(&[path])[0], &before, &items(now));
        assert!(since(r"D:\C", &[r"d:\c", r"D:\A", r"D:\B"]));
        assert!(since(r"D:\New", &[r"D:\New", r"D:\A", r"D:\B", r"D:\C"]));
        // Another one was opened, or forgotten.
        assert!(!since(r"D:\B", &[r"D:\C", r"D:\A", r"D:\B"]));
        assert!(!since(r"D:\C", &[r"D:\B", r"D:\C"]));
        assert!(!since(r"D:\C", &[r"D:\A"]));
    }

    #[test]
    fn many_favorites_leave_room_for_recent_folders() {
        let count = |favorites, recent, slots| {
            let folders = Folders {
                favorites: many('D', favorites),
                recent: many('E', recent),
            };
            let fitted = folders.fitted(&[], slots);
            (fitted.favorites.len(), fitted.recent.len())
        };
        assert_eq!(count(20, 20, 10), (6, 4));
        assert_eq!(count(20, 1, 10), (9, 1));
        assert_eq!(count(3, 20, 10), (3, 7));
        assert_eq!(count(20, 20, 3), (2, 1));
        assert_eq!(count(2, 2, 0), (0, 0));
    }

    #[test]
    fn a_path_too_long_for_windows_is_left_out() {
        let long = format!(r"D:\{}", vec!["folder"; 200].join(r"\"));
        let folders = Folders {
            favorites: items(&[&long, r"D:\Short"]),
            recent: Vec::new(),
        };
        assert_eq!(paths(&folders.fitted(&[], 10).favorites), [r"D:\Short"]);
    }
}
