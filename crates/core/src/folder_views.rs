//! Per-folder view memory (Phase 2 task 9): each folder can keep its own sort order, its own
//! column layout, (Phase 4 task 2) its own layout (details or icons) and picture size, and
//! (Phase 4 task 8) its own grouping; every other folder uses the defaults from the settings
//! (`sort`, `columns`, `layout`, `icon_size`, `group_by`).
//!
//! A folder gets its own sort when the user sorts it, and its own columns when the user resizes
//! or moves a column in it. The two are kept apart, so a folder sorted by date still follows the
//! default columns. Choosing exactly the default again forgets that part, so "own view" always
//! means "differs from the default". "Use this view for every folder" (in the app) makes one
//! folder's view the default and forgets every folder's own view ([`FolderViews::clear`]).
//!
//! Kept in `%APPDATA%\Shile\folder_views.json` by the shared safe file store
//! ([`crate::json_store`]), most recently changed folder first, at most [`MAX_FOLDERS`] of them
//! (the oldest is dropped). Folders are matched without regard to letter case, as Windows does.
//! Reading is forgiving: an entry that can't be read is dropped on its own, and a bad sort or
//! column list falls back to the default for that folder only.

use serde::{Deserialize, Serialize};

use crate::columns::ColumnLayout;
use crate::grouping::GroupBy;
use crate::json_store::{Document, JsonStore};
use crate::lenient::{lenient, lenient_list};
use crate::navigation::Location;
use crate::sort::SortOrder;
use crate::view_layout::{IconSize, Layout};

/// The file format version, written into every file so future versions can migrate.
pub const VERSION: u32 = 1;

/// How many folders are remembered at most; the one changed longest ago goes first.
pub const MAX_FOLDERS: usize = 1000;

/// The folder views file at one location. Shared between threads (`Send + Sync`).
pub type FolderViewsStore = JsonStore<FolderViews>;

/// One folder's own view. A part that is `None` follows the default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderView {
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub sort: Option<SortOrder>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub columns: Option<ColumnLayout>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub icon_size: Option<IconSize>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub group: Option<GroupBy>,
}

impl FolderView {
    /// Whether nothing here differs from the defaults.
    fn is_empty(&self) -> bool {
        self.sort.is_none()
            && self.columns.is_none()
            && self.layout.is_none()
            && self.icon_size.is_none()
            && self.group.is_none()
    }
}

/// One remembered folder: `{"folder":"D:\\Photos","sort":{...},"columns":[...]}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Remembered {
    folder: String,
    #[serde(flatten)]
    view: FolderView,
    /// `folder` in lower case, for matching (not stored).
    #[serde(skip)]
    key: String,
}

/// Every folder with a view of its own, most recently changed first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Stored")]
pub struct FolderViews {
    version: u32,
    folders: Vec<Remembered>,
    /// Values this version doesn't know (written by a newer Shile), kept and written back.
    #[serde(flatten)]
    unknown: serde_json::Map<String, serde_json::Value>,
}

impl Default for FolderViews {
    fn default() -> Self {
        Self {
            version: VERSION,
            folders: Vec::new(),
            unknown: serde_json::Map::new(),
        }
    }
}

impl Document for FolderViews {
    const NAME: &'static str = "folder_views";

    fn before_saving(&mut self) {
        self.version = self.version.max(VERSION);
    }
}

/// How a folder is matched: its full path, in lower case.
fn key_of(folder: &Location) -> String {
    folder.to_string().to_lowercase()
}

impl FolderViews {
    /// The folder's own view, if it has one.
    pub fn get(&self, folder: &Location) -> Option<&FolderView> {
        let key = key_of(folder);
        self.folders.iter().find(|r| r.key == key).map(|r| &r.view)
    }

    /// The sort order `folder` is shown in: its own, or `default`.
    pub fn sort_for(&self, folder: &Location, default: SortOrder) -> SortOrder {
        self.get(folder).and_then(|v| v.sort).unwrap_or(default)
    }

    /// The column layout `folder` is shown with: its own, or `default`.
    pub fn columns_for<'a>(
        &'a self,
        folder: &Location,
        default: &'a ColumnLayout,
    ) -> &'a ColumnLayout {
        self.get(folder)
            .and_then(|v| v.columns.as_ref())
            .unwrap_or(default)
    }

    /// The layout `folder` is shown in: its own, or `default`.
    pub fn layout_for(&self, folder: &Location, default: Layout) -> Layout {
        self.get(folder).and_then(|v| v.layout).unwrap_or(default)
    }

    /// The picture size of `folder`'s icons view: its own, or `default`.
    pub fn icon_size_for(&self, folder: &Location, default: IconSize) -> IconSize {
        self.get(folder)
            .and_then(|v| v.icon_size)
            .unwrap_or(default)
    }

    /// What `folder`'s list is grouped by: its own, or `default`.
    pub fn group_for(&self, folder: &Location, default: GroupBy) -> GroupBy {
        self.get(folder).and_then(|v| v.group).unwrap_or(default)
    }

    /// How many folders have a view of their own.
    pub fn len(&self) -> usize {
        self.folders.len()
    }

    /// Whether no folder has a view of its own.
    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    /// Remembers `order` as `folder`'s sort (forgetting it if it's the `default`).
    pub fn set_sort(&mut self, folder: &Location, order: SortOrder, default: SortOrder) {
        let own = (order != default).then_some(order);
        self.change(folder, |view| view.sort = own);
    }

    /// Remembers `layout` as `folder`'s columns (forgetting them if they're the `default`).
    pub fn set_columns(&mut self, folder: &Location, layout: ColumnLayout, default: &ColumnLayout) {
        let own = (&layout != default).then_some(layout);
        self.change(folder, |view| view.columns = own);
    }

    /// Remembers `layout` as `folder`'s layout (forgetting it if it's the `default`).
    pub fn set_layout(&mut self, folder: &Location, layout: Layout, default: Layout) {
        let own = (layout != default).then_some(layout);
        self.change(folder, |view| view.layout = own);
    }

    /// Remembers `size` as `folder`'s picture size (forgetting it if it's the `default`).
    pub fn set_icon_size(&mut self, folder: &Location, size: IconSize, default: IconSize) {
        let own = (size != default).then_some(size);
        self.change(folder, |view| view.icon_size = own);
    }

    /// Remembers `group` as `folder`'s grouping (forgetting it if it's the `default`).
    pub fn set_group(&mut self, folder: &Location, group: GroupBy, default: GroupBy) {
        let own = (group != default).then_some(group);
        self.change(folder, |view| view.group = own);
    }

    /// Forgets `folder`'s own view: it follows the defaults again.
    pub fn forget(&mut self, folder: &Location) {
        let key = key_of(folder);
        self.folders.retain(|r| r.key != key);
    }

    /// Forgets `layout` wherever a folder remembers it (those folders follow the default layout
    /// again; the rest of their views stay). Leaving the column view does this (Phase 4 task 10),
    /// so no folder goes back into columns by itself afterwards.
    pub fn forget_layout(&mut self, layout: Layout) {
        for remembered in &mut self.folders {
            if remembered.view.layout == Some(layout) {
                remembered.view.layout = None;
            }
        }
        self.folders.retain(|r| !r.view.is_empty());
    }

    /// Forgets every folder's own view.
    pub fn clear(&mut self) {
        self.folders.clear();
    }

    /// Applies `edit` to `folder`'s view, which then counts as the most recently changed (or is
    /// dropped if nothing in it differs from the defaults any more).
    fn change(&mut self, folder: &Location, edit: impl FnOnce(&mut FolderView)) {
        let key = key_of(folder);
        let mut remembered = match self.folders.iter().position(|r| r.key == key) {
            Some(index) => self.folders.remove(index),
            None => Remembered {
                folder: folder.to_string(),
                view: FolderView::default(),
                key,
            },
        };
        edit(&mut remembered.view);
        if !remembered.view.is_empty() {
            self.folders.insert(0, remembered);
            self.folders.truncate(MAX_FOLDERS);
        }
    }
}

/// The file as read, before matching keys are worked out and repeats dropped.
#[derive(Deserialize)]
#[serde(default)]
struct Stored {
    #[serde(deserialize_with = "lenient")]
    version: u32,
    #[serde(deserialize_with = "lenient_list")]
    folders: Vec<Remembered>,
    #[serde(flatten)]
    unknown: serde_json::Map<String, serde_json::Value>,
}

impl Default for Stored {
    fn default() -> Self {
        let empty = FolderViews::default();
        Self {
            version: empty.version,
            folders: empty.folders,
            unknown: empty.unknown,
        }
    }
}

impl From<Stored> for FolderViews {
    /// Keeps the first entry for each folder (the newest), drops empty ones, and keeps at most
    /// [`MAX_FOLDERS`].
    fn from(stored: Stored) -> Self {
        let mut folders: Vec<Remembered> = Vec::with_capacity(stored.folders.len());
        for mut remembered in stored.folders {
            remembered.key = remembered.folder.to_lowercase();
            if remembered.view.is_empty() || folders.iter().any(|r| r.key == remembered.key) {
                continue;
            }
            folders.push(remembered);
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

/// The store for `folder_views.json` in Shile's folder, if Windows says where that is.
pub fn default_store() -> Option<FolderViewsStore> {
    crate::data_folder::app_data_dir().map(FolderViewsStore::in_dir)
}

#[cfg(test)]
#[path = "folder_views_tests.rs"]
mod tests;
