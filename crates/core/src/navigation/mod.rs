//! Where a folder view is and how it moves (docs/PLAN.md, Phase 1 task 6). Pure logic: nothing here
//! touches the disk.
//!
//! - [`location`]: [`Location`], a clean folder path, read from what the user types or pastes.
//! - [`place`]: [`Place`], a folder or the Home page: where a tab can be.
//! - [`history`]: [`History`], back / forward / up.

pub mod history;
pub mod location;
pub mod place;

pub use history::History;
pub use location::{Location, ParseError, Root, Segment};
pub use place::Place;
