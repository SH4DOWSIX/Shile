//! Search words (Phase 5 task 2): reading what's typed in the search box and testing items
//! against it. Pure logic: the walks, the index and the readers (tasks 3, 5, 6) feed items in.
//!
//! - [`words`]: splitting the text into words; the filter buttons' edits to it.
//! - [`query`]: the text read into a [`Query`] (name words, `folder\name`, filters).
//! - [`size`], [`date`], [`kinds`]: `size:`, `dm:` and `type:`.
//! - [`matcher`]: an item tested against a query, as typed or similar; `contains`: whether a name
//!   holds a word, and where.
//! - [`reach`]: where a search looks (this folder, subfolders, the whole PC).
//! - [`walk`]: searching a folder and everything below it, results sent as they're found.
//! - [`opened`]: what the user opens, with weights that fade; [`order`]: how results are listed,
//!   the items opened most first.
//! - [`inside`]: searching inside files (`content:`).
//! - [`index`]: the whole-PC name index: every name on a drive, built, saved and loaded.
//!
//! The words follow Everything's and Arke's (ideas only; RESEARCH.md §5) so they're familiar.

mod contains;
pub mod date;
pub mod index;
pub mod inside;
pub mod kinds;
pub mod matcher;
pub mod opened;
pub mod order;
pub mod query;
pub mod reach;
pub mod size;
pub mod walk;
pub mod words;

pub use matcher::{Facts, Found, Highlighter, ItemMatcher};
pub use order::{OpenedMost, ResultOrder};
pub use query::{NameWord, Only, Problem, ProblemKind, Query};
pub use reach::Reach;
pub use words::{FilterGroup, choose, chosen, toggle};
