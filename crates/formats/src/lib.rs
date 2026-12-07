//! Shile's readers for previews and searching inside files (docs/PLAN.md §5.1): pure logic that turns a file's
//! bytes into something to show. No UI and no Windows calls: the app reads the bytes (through
//! `platform`) and draws the result.
//!
//! - [`archive`]: what a zip, 7z or tar file holds.
//! - [`kind`]: what kind of preview a file gets, from its name.
//! - [`text`]: the start of a file as text (any common encoding), or "not text".
//! - [`highlight`]: which parts of code are comments, strings, keywords…
//! - [`content`]: a file's text piece by piece, for searching inside files.
//! - [`svg`]: SVG pictures drawn into pixels, never reading other files.

pub mod archive;
pub mod content;
pub mod highlight;
pub mod kind;
pub mod svg;
pub mod text;
