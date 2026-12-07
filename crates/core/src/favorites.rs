//! The user's favorites (Phase 2 task 6): the folders listed under FAVORITES in the sidebar, in
//! the user's order, each with an optional name of its own.
//!
//! A favorite is either one of Windows' known folders (Documents, Downloads…), followed wherever
//! Windows keeps it, or any other folder by its path. Out of the box the list holds the known
//! folders; they are ordinary favorites that can be moved, renamed or removed, and
//! [`Favorites::restore_known`] brings back any that were removed.
//!
//! Kept in the settings file as a list (`[{"known":"downloads"},{"folder":"D:\\Work",
//! "label":"Work"}]`). Reading is forgiving: an unusable item is dropped on its own, and a value
//! that isn't a list at all gives the default list.
//!
//! Only labels and paths are kept here: renaming a favorite never renames its folder.

use serde::{Deserialize, Deserializer, Serialize};

use crate::lenient::lenient;
use crate::navigation::Location;
use crate::places::KnownFolder;

/// What a favorite points at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// One of Windows' known folders, wherever Windows keeps it.
    Known(KnownFolder),
    /// Any folder, by its full path.
    Folder(String),
}

/// One favorite.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Favorite {
    /// What it points at.
    #[serde(flatten)]
    pub target: Target,
    /// The user's own name for it, if they gave one (otherwise the folder's name is shown).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The user took it out of the taskbar button's menu ([`crate::jump_list`]). Removing the
    /// favorite and adding it again brings it back there.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub off_taskbar: bool,
}

impl Favorite {
    fn known(folder: KnownFolder) -> Self {
        Self {
            target: Target::Known(folder),
            label: None,
            off_taskbar: false,
        }
    }
}

/// A favorite as the sidebar shows it: where it is and what it's called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// Its position in the list (what the editing methods take).
    pub index: usize,
    /// The folder.
    pub location: Location,
    /// The name shown: the user's own, or the folder's.
    pub label: String,
    /// The folder's own name, which a rename can go back to.
    pub default_label: String,
    /// Which known folder it is, if it is one (for its icon).
    pub known: Option<KnownFolder>,
}

/// Where each known folder is, as far as Windows has said (`None` while unknown or missing).
pub trait KnownLocations {
    /// Where `folder` is.
    fn locate(&self, folder: KnownFolder) -> Option<Location>;
}

impl<F: Fn(KnownFolder) -> Option<Location>> KnownLocations for F {
    fn locate(&self, folder: KnownFolder) -> Option<Location> {
        self(folder)
    }
}

/// The favorites, in the user's order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Favorites(Vec<Favorite>);

impl Default for Favorites {
    /// Windows' known folders, in their usual order.
    fn default() -> Self {
        Self(KnownFolder::ALL.into_iter().map(Favorite::known).collect())
    }
}

impl<'de> Deserialize<'de> for Favorites {
    /// Keeps every readable item; anything that isn't a list gives the default list.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let serde_json::Value::Array(items) = value else {
            log::warn!("the stored favorites weren't a list; using the default ones");
            return Ok(Self::default());
        };
        Ok(Self(
            items
                .into_iter()
                .filter_map(|item| match Favorite::deserialize(item) {
                    Ok(favorite) => Some(favorite),
                    Err(e) => {
                        log::warn!("dropped an unusable favorite: {e}");
                        None
                    }
                })
                .collect(),
        ))
    }
}

impl Favorites {
    /// A list holding exactly `favorites`.
    pub fn from_list(favorites: Vec<Favorite>) -> Self {
        Self(favorites)
    }

    /// Every favorite, in order.
    pub fn list(&self) -> &[Favorite] {
        &self.0
    }

    /// The favorites the sidebar can show, in order. A known folder Windows hasn't placed (yet)
    /// and a stored path that can't be read as a folder are left out, but kept in the list.
    /// `known_name` gives each known folder's usual name.
    pub fn shown(
        &self,
        known: &impl KnownLocations,
        known_name: impl Fn(KnownFolder) -> String,
    ) -> Vec<Shown> {
        self.0
            .iter()
            .enumerate()
            .filter_map(|(index, favorite)| {
                let (location, default_label, known_folder) = match &favorite.target {
                    Target::Known(folder) => {
                        (known.locate(*folder)?, known_name(*folder), Some(*folder))
                    }
                    Target::Folder(path) => {
                        let location = Location::parse(path, None).ok()?;
                        let name = location.name();
                        (location, name, None)
                    }
                };
                let label = favorite
                    .label
                    .clone()
                    .unwrap_or_else(|| default_label.clone());
                Some(Shown {
                    index,
                    location,
                    label,
                    default_label,
                    known: known_folder,
                })
            })
            .collect()
    }

    /// The position of the favorite for `location`, if it is one.
    pub fn position(&self, location: &Location, known: &impl KnownLocations) -> Option<usize> {
        self.0
            .iter()
            .position(|favorite| points_at(&favorite.target, location, known))
    }

    /// Adds `location` at position `at` (the end when `None` or past it). A folder that is
    /// already a favorite isn't added twice. A folder that is one of Windows' known folders is
    /// kept as that, so it follows the folder if Windows moves it. Returns whether it was added.
    pub fn add(
        &mut self,
        location: &Location,
        at: Option<usize>,
        known: &impl KnownLocations,
    ) -> bool {
        if self.position(location, known).is_some() {
            return false;
        }
        let target = KnownFolder::ALL
            .into_iter()
            .find(|folder| {
                known
                    .locate(*folder)
                    .is_some_and(|place| place.same_folder(location))
            })
            .map_or_else(|| Target::Folder(location.to_string()), Target::Known);
        let at = at.unwrap_or(self.0.len()).min(self.0.len());
        self.0.insert(
            at,
            Favorite {
                target,
                label: None,
                off_taskbar: false,
            },
        );
        true
    }

    /// Adds `location` at the end, or removes it if it's already a favorite. Returns whether it
    /// is a favorite afterwards.
    pub fn toggle(&mut self, location: &Location, known: &impl KnownLocations) -> bool {
        match self.position(location, known) {
            Some(index) => {
                self.0.remove(index);
                false
            }
            None => self.add(location, None, known),
        }
    }

    /// Removes the favorite at `index` (the folder itself is untouched).
    pub fn remove(&mut self, index: usize) -> Option<Favorite> {
        (index < self.0.len()).then(|| self.0.remove(index))
    }

    /// Leaves the favorite at `index` out of the taskbar button's menu.
    pub fn keep_off_taskbar(&mut self, index: usize) {
        if let Some(favorite) = self.0.get_mut(index) {
            favorite.off_taskbar = true;
        }
    }

    /// Whether the favorite at `index` is left out of the taskbar button's menu.
    pub fn is_off_taskbar(&self, index: usize) -> bool {
        self.0.get(index).is_some_and(|f| f.off_taskbar)
    }

    /// Moves the favorite at `from` so it ends up at position `to` (clamped to the list).
    pub fn move_to(&mut self, from: usize, to: usize) {
        if from >= self.0.len() {
            return;
        }
        let favorite = self.0.remove(from);
        let to = to.min(self.0.len());
        self.0.insert(to, favorite);
    }

    /// Gives the favorite at `index` the name `text`. Blank text, or the folder's own name
    /// (`default_label`), goes back to showing the folder's name.
    pub fn rename(&mut self, index: usize, text: &str, default_label: &str) {
        let Some(favorite) = self.0.get_mut(index) else {
            return;
        };
        let text = text.trim();
        favorite.label = (!text.is_empty() && text != default_label).then(|| text.to_owned());
    }

    /// Whether any of Windows' known folders has been removed (so it can be restored).
    pub fn can_restore_known(&self) -> bool {
        KnownFolder::ALL
            .into_iter()
            .any(|folder| !self.has_known(folder))
    }

    /// Brings back the known folders that were removed, each just after the known folder that
    /// usually comes before it (or before the first one, when none does).
    pub fn restore_known(&mut self) {
        for (n, folder) in KnownFolder::ALL.into_iter().enumerate() {
            if self.has_known(folder) {
                continue;
            }
            let after_earlier = KnownFolder::ALL[..n]
                .iter()
                .rev()
                .find_map(|earlier| self.index_of_known(*earlier))
                .map(|index| index + 1);
            let before_first = || {
                self.0
                    .iter()
                    .position(|f| matches!(f.target, Target::Known(_)))
            };
            let at = after_earlier.or_else(before_first).unwrap_or(0);
            self.0.insert(at, Favorite::known(folder));
        }
    }

    fn has_known(&self, folder: KnownFolder) -> bool {
        self.index_of_known(folder).is_some()
    }

    fn index_of_known(&self, folder: KnownFolder) -> Option<usize> {
        self.0
            .iter()
            .position(|f| f.target == Target::Known(folder))
    }
}

/// Whether `target` is the folder `location`.
fn points_at(target: &Target, location: &Location, known: &impl KnownLocations) -> bool {
    match target {
        Target::Known(folder) => known
            .locate(*folder)
            .is_some_and(|place| place.same_folder(location)),
        Target::Folder(path) => {
            Location::parse(path, None).is_ok_and(|place| place.same_folder(location))
        }
    }
}

#[cfg(test)]
#[path = "favorites_tests.rs"]
mod tests;
