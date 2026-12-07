//! The Properties card's own logic (Phase 4 task 6; owner's pick P1): the parts that aren't
//! simply facts the listing already has.
//!
//! - [`space`]: where a folder's space goes (each folder inside measured, the rest grouped).
//! - [`fingerprint`]: a file's SHA-256, worked out on request.
//!
//! Pure: they read only through [`crate::Fs`] or a reader they're given, so they're tested on
//! the fake disk and in memory. The card itself is `app::explorer::properties`.

pub mod fingerprint;
pub mod space;
