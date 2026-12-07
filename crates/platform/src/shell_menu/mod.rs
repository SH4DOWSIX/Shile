//! Windows' full right-click menu, shown by a separate helper process (Phase 3 task 10; PLAN.md
//! §5.5, S8).
//!
//! Other programs' menu entries (7-Zip's, an editor's "Open with…") are add-ons Windows loads
//! into whichever program shows the menu. Shile shows it from a helper, `shile.exe --shell-host`,
//! so an add-on that crashes or hangs takes only the helper with it. The messages between the two
//! are [`shile_core::shell_menu`].
//!
//! - [`client`]: Shile's side: a spare helper kept ready, and [`client::show`].
//! - [`host`]: the helper's side: [`host::run`] is its whole life.
//! - `menu`: makes, shows and runs the menu, with Shile's own entries at the top.
//! - `keep_alive`: when a helper that ran an entry may quit (a Properties window keeps it).
//! - `dark`: dark or light menus, matching Shile (Windows' frame around the menu).
//! - `paint`: Windows' menu painted in Shile's colours, font and spacing.

pub mod client;
mod dark;
pub mod host;
mod keep_alive;
mod menu;
mod paint;

pub use client::{HOST_ARGUMENT, MenuError, show, warm_up};
