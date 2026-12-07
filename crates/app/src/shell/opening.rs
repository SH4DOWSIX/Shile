//! Which sides and tabs a window opens with ([`Opening`]): those of last time, a workspace's, a tab
//! dragged out of another window, or a folder asked for from outside Shile.

use gpui::App;
use shile_core::Location;
use shile_core::session::{StartPlan, StartTab, WorkspaceId};
use shile_core::split::SplitLayout;

use crate::pane::tab_moves::MovedTab;
use crate::{session, workspaces};

/// How a window's sides are chosen as it opens.
pub enum Opening {
    /// At start-up: the "Start in" setting decides, from what was open last time.
    Start,
    /// Later (Ctrl+N): the workspace's tabs as they were left, or a new tab.
    Later,
    /// For a tab dragged out of another window: one side holding just that tab.
    WithTab(MovedTab),
    /// For a folder asked for from outside Shile: one side showing it.
    Showing(Location),
}

impl Opening {
    /// How the window showing `workspace` is split.
    pub(super) fn layout(&self, workspace: WorkspaceId, cx: &App) -> SplitLayout {
        match self {
            Self::Start => session::start_split(workspace, cx),
            Self::Later => workspaces::split_of(workspace, cx),
            Self::WithTab(_) | Self::Showing(_) => SplitLayout::default(),
        }
    }

    /// The tabs of its side number `index`. `None` for a moved tab, which brings its own.
    pub(super) fn side(&self, workspace: WorkspaceId, index: usize, cx: &App) -> Option<StartPlan> {
        match self {
            Self::Start => Some(session::start_plan(workspace, index, cx)),
            Self::Later => Some(workspaces::side_plan(workspace, index, cx)),
            Self::WithTab(_) => None,
            Self::Showing(folder) => Some(StartPlan {
                tabs: vec![(StartTab::Folder(folder.clone()), false)],
                active: 0,
            }),
        }
    }
}
