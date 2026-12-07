//! The session: what was open when Shile last closed (Phase 2 task 4), kept in
//! `%APPDATA%\Shile\session.json` by the shared safe file store ([`crate::json_store`]).
//!
//! It holds every workspace ([`workspaces`]): its name, each side's tabs (the folder each shows,
//! or the Home page, or the settings page; which are pinned; which was chosen), its split view
//! ([`crate::split::SplitLayout`]), where its window was, and whether a window shows it. Back and
//! Forward history isn't kept. A side's tabs are kept while the split is off, so splitting again
//! brings them back. Reading is forgiving: a tab that can't be read is dropped on its own, and
//! anything unusable falls back to "nothing remembered".
//!
//! - [`start`]: what a window opens with at start-up, from the session and the "Start in" setting.
//! - [`placement`]: whether a remembered window position can still be seen (a screen may have
//!   been unplugged since).
//! - [`workspaces`]: named sets of tabs (Phase 2 task 14), each shown in at most one window (task
//!   15).
//! - `stored`: how the file is read, including the layout from before windows had a workspace each
//!   (version 1).

pub mod placement;
pub mod start;
mod stored;
#[cfg(test)]
mod tests;
pub mod workspaces;
#[cfg(test)]
mod workspaces_tests;

use serde::{Deserialize, Serialize};

use crate::json_store::{Document, JsonStore};
use crate::lenient::{lenient, lenient_list};

pub use placement::{Area, WindowPlacement};
pub use start::{NewTabShows, StartIn, StartPlan, StartTab, plan_start};
pub use workspaces::{Deleted, Workspace, WorkspaceId, WorkspaceInfo};

/// The session file format version, written into every file so future versions can migrate.
/// Version 2 (Phase 2 task 15) gives every workspace its own window; version 1 kept the
/// workspace in use apart from the others.
pub const VERSION: u32 = 2;

/// The session file at one location. Shared between threads (`Send + Sync`).
pub type SessionStore = JsonStore<Session>;

/// What was open when Shile last closed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "stored::Stored")]
pub struct Session {
    /// Format version of the file this was read from or will be written as.
    pub version: u32,
    /// Every workspace, in the order the menu lists them. Never empty.
    pub workspaces: Vec<Workspace>,
    /// The workspace whose window was last in front (opened last at start-up, so it's on top).
    pub front: WorkspaceId,
    /// Values this version doesn't know (written by a newer Shile), kept and written back.
    #[serde(flatten)]
    pub unknown: serde_json::Map<String, serde_json::Value>,
}

impl Default for Session {
    fn default() -> Self {
        let main = Workspace::first();
        Self {
            version: VERSION,
            front: main.id,
            workspaces: vec![main],
            unknown: serde_json::Map::new(),
        }
    }
}

impl Document for Session {
    const NAME: &'static str = "session";

    fn before_saving(&mut self) {
        self.version = self.version.max(VERSION);
    }
}

/// One side of the window: its tabs in order, and which was chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedSide {
    #[serde(deserialize_with = "lenient_list")]
    pub tabs: Vec<SavedTab>,
    /// Position of the chosen tab in `tabs`.
    #[serde(deserialize_with = "lenient")]
    pub active: usize,
}

/// One remembered tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedTab {
    pub shows: Shows,
    #[serde(default)]
    pub pinned: bool,
}

/// What a remembered tab showed. Stored as `"home"`, `"recycle_bin"`, `{"tagged": "red"}`, `{"folder": "C:\\Users"}`
/// or `"settings"`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shows {
    /// The Home page.
    Home,
    /// The Recycle Bin.
    RecycleBin,
    /// The items with a colour tag.
    Tagged(crate::tags::Tag),
    /// A folder, by its full path.
    Folder(String),
    /// The settings page.
    Settings,
}

/// The store for `session.json` in Shile's folder, if Windows says where that is.
pub fn default_store() -> Option<SessionStore> {
    crate::data_folder::app_data_dir().map(SessionStore::in_dir)
}
