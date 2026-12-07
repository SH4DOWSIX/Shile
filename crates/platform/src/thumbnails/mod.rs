//! Windows' thumbnails, made by a separate helper process (Phase 4 task 1; PLAN.md §5.5, S8).
//!
//! Windows makes thumbnails with other programs' add-ons (Office's, a codec pack's, an image
//! viewer's), loaded into whichever program asks. Shile asks from a helper,
//! `shile.exe --thumb-host`, so an add-on that crashes or hangs takes only the helper with it.
//! The messages between the two are [`shile_core::thumbnails::protocol`].
//!
//! - [`client`]: Shile's side: [`ThumbnailWorker`], the memory cache and the helper's keeper.
//! - [`host`]: the helper's side: [`host::run`] is its whole life.
//! - `extract`: asks Windows for one thumbnail (used only by the helper).

pub mod client;
pub(crate) mod extract;
pub mod host;

pub use client::{ThumbSink, ThumbnailWorker};

/// What Shile passes to its own exe to make it a thumbnail helper.
pub const HOST_ARGUMENT: &str = "--thumb-host";

/// How many thumbnails a helper makes at once (each on a thread of its own).
const PARALLEL: usize = 3;
