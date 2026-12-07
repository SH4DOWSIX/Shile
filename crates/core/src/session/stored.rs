//! How a session file is read: forgivingly (one unusable value falls back on its own), and
//! including the layout written before every window had a workspace of its own.
//!
//! **Version 1** (Phase 2 tasks 4 and 14) kept the workspace in use apart from the others: its
//! tabs in `sides` and `split`, its name in `workspace`, the window in `window`, and its place in
//! the menu in `workspace_at`; `workspaces` held only the ones put away. Reading such a file puts
//! the one in use back into the list, shown in a window where the window was. Those keys are never
//! written again.
//!
//! After reading, [`Session::tidy`] makes the rest safe to use: at least one workspace, each with
//! its own number, and at least one shown in a window.

use serde::Deserialize;

use super::placement::WindowPlacement;
use super::workspaces::{Workspace, WorkspaceId};
use super::{SavedSide, Session, VERSION};
use crate::lenient::{lenient, lenient_list};
use crate::split::SplitLayout;

/// A session file as written, by this version or by version 1.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Stored {
    #[serde(deserialize_with = "lenient")]
    version: u32,
    #[serde(deserialize_with = "lenient_list")]
    workspaces: Vec<Workspace>,
    #[serde(deserialize_with = "lenient")]
    front: WorkspaceId,

    // Version 1: the workspace in use, kept apart.
    #[serde(deserialize_with = "lenient")]
    window: Option<WindowPlacement>,
    #[serde(deserialize_with = "lenient_list")]
    sides: Vec<SavedSide>,
    #[serde(deserialize_with = "lenient")]
    split: SplitLayout,
    #[serde(deserialize_with = "lenient")]
    workspace: String,
    #[serde(deserialize_with = "lenient")]
    workspace_at: usize,

    #[serde(flatten)]
    unknown: serde_json::Map<String, serde_json::Value>,
}

impl From<Stored> for Session {
    fn from(stored: Stored) -> Self {
        let mut workspaces = stored.workspaces;
        if stored.version < 2 {
            let in_use = Workspace {
                name: stored.workspace,
                sides: stored.sides,
                split: stored.split,
                window: stored.window,
                open: true,
                ..Workspace::default()
            };
            let at = stored.workspace_at.min(workspaces.len());
            workspaces.insert(at, in_use);
        }
        let mut session = Session {
            version: stored.version.max(VERSION),
            workspaces,
            front: stored.front,
            unknown: stored.unknown,
        };
        session.tidy();
        session
    }
}
