//! Drag and drop of files (Phase 3 task 9), the way Explorer does it, with Explorer, other
//! programs, other Shile windows and within a window alike.
//!
//! Every Shile window takes Windows' own drags ([`install`], through
//! [`shile_platform::drop_target`]), so one path serves files dragged from anywhere:
//!
//! - [`zones`]: the places that take drops (folder rows, the file list's empty space, tree
//!   folders, favorites, drives, tabs), which one is under the mouse, and its highlight.
//! - `incoming`: answers Windows while files are dragged over a window: move, copy or "no", by
//!   Explorer's rules ([`shile_core::drop_effect`]), with Explorer's caption ("Move to
//!   Documents").
//! - `landing`: what a drop does: a copy, move or new shortcuts, like a paste (names already
//!   taken asked about, a card in the corner if it takes a while, one Ctrl+Z to take it back), or
//!   new favorites.
//! - `resting`: a drag held still over a tab for a moment switches to that tab.
//! - [`drop_menu`]: a right-button drop's menu (Copy here / Move here / Create shortcuts here /
//!   Cancel), which asks before `landing` does anything.
//!
//! - [`outgoing`]: dragging files *out* (file list rows, tree folders), with Windows' own drag,
//!   to Explorer, other programs, other Shile windows or Shile itself (back through `incoming`).
//!
//! Alt (or Ctrl+Shift) while dragging makes shortcuts (`.lnk` files, "report.pdf - Shortcut"), as
//! in Explorer.

pub mod drop_menu;
mod incoming;
mod landing;
pub mod outgoing;
mod resting;
pub mod zones;

use gpui::{App, Window};
use shile_platform::drop_target::{self, Registration};

/// Makes `window` take files dragged onto it. The answer keeps that up until it's dropped.
pub fn install(window: &Window, cx: &App) -> Option<Registration> {
    let native = crate::shell::native_window(window)?;
    let handler = incoming::for_window(window, cx);
    drop_target::install(native, Box::new(handler))
        .inspect_err(|e| log::warn!("files can't be dropped on this window: {e}"))
        .ok()
}
