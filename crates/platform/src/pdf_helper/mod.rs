//! PDFs searched in a separate helper process (Phase 5 task 6; PLAN.md §5.5).
//!
//! Taking a PDF apart needs a big library, and PDFs come from anywhere, so a damaged or hostile
//! one could crash it or use up the memory. Shile therefore asks a helper, `shile.exe --pdf-host`,
//! which may only use so much memory ([`host::MAX_MEMORY`]) and is stopped when a file takes too
//! long. The messages are [`shile_core::search::inside::message`]; the reading itself is the
//! app's (crate `formats`), handed to [`host::run`].
//!
//! - [`client`]: Shile's side: [`look`], and the helpers kept ready for the next file.
//! - [`host`]: the helper's side: [`host::run`] is its whole life.

pub mod client;
pub mod host;

pub use client::{PdfHelpers, look};

/// What Shile passes to its own exe to make it a PDF helper.
pub const HOST_ARGUMENT: &str = "--pdf-host";
