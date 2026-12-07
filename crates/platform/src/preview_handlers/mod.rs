//! Windows' own previewers (preview handlers: PDF, Word, Excel, Outlook mail…), shown live inside
//! Shile's preview pane by a separate helper process (Phase 4 task 4; PLAN.md §5.5, S8).
//!
//! Previewers are other programs' add-ons, loaded into whichever program shows them, so Shile
//! asks a helper, `shile.exe --preview-host`, whose box windows are placed inside Shile's window.
//! A previewer that crashes or hangs takes only the helper with it. The messages between the two
//! are [`shile_core::preview_host::protocol`].
//!
//! - [`lookup`]: which previewer a file has (read from Windows' settings, in Shile itself).
//! - [`client`]: Shile's side: [`PreviewHost`], the helper's keeper.
//! - [`host`]: the helper's side: [`host::run`] is its whole life.
//! - `hosted`: one previewer showing one file (used only by the helper).

pub mod client;
pub mod host;
mod hosted;
pub mod lookup;

pub use client::{HostEvent, HostSink, PreviewHost};
pub use lookup::{Previewer, Shows, is_from_internet, previewer_for, shows};

/// What Shile passes to its own exe to make it a preview helper.
pub const HOST_ARGUMENT: &str = "--preview-host";
