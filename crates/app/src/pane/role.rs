//! A side's part in the window's layout (Phase 2 task 5, split view): whether the window is split
//! (and which way), whether this is the side in use, and whether it holds the window's bottom-right
//! corner, where the split button and the gear sit (in its status bar), and whether it's the first
//! side, whose toolbar reaches the window's left edge with the sidebar beneath it.
//!
//! The shell decides the roles; each side shares its role with the tabs it holds through a
//! [`SharedRole`], so a tab opened later reads the current role without being told.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{App, Rems, Window};
use shile_core::split::SplitMode;

/// What a side is doing in the window's layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SideRole {
    /// What the window shows: one side, or two.
    pub mode: SplitMode,
    /// Whether this is the side in use (the other one is faded).
    pub in_use: bool,
    /// Whether this side holds the window's bottom-right corner.
    pub corner: bool,
    /// Whether this is the first side (left or top): its toolbar runs to the window's left edge
    /// and the sidebar sits beneath it (DESIGN.md, "Layout").
    pub first: bool,
}

impl SideRole {
    /// The only side of a window that isn't split.
    pub const ALONE: Self = Self {
        mode: SplitMode::One,
        in_use: true,
        corner: true,
        first: true,
    };

    /// Whether the window is split.
    pub fn is_split(self) -> bool {
        self.mode != SplitMode::One
    }

    /// The room this side leaves at its left, under its toolbar (if it has one), for the window's
    /// sidebar. The first side always leaves it beside a folder view; beside the settings page only
    /// while split (a window with one side shows the settings page without the sidebar). This must
    /// agree with when the shell draws the sidebar ([`crate::shell`]).
    pub fn sidebar_room(self, folder_view: bool, window: &Window, cx: &App) -> Rems {
        if self.first && (folder_view || self.is_split()) {
            crate::pane_widths::sidebar(window, cx)
        } else {
            Rems::ZERO
        }
    }
}

/// A side's role, read by the tabs it holds.
pub type SharedRole = Rc<Cell<SideRole>>;
