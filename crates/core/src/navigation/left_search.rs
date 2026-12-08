//! What was typed in the search box when a place was left, so Back and Forward can bring it back:
//! a search with its results, or the filter of a folder's own items.
//!
//! [`super::History`] keeps one with each place it remembers. It's never saved: searches are
//! forgotten once Shile is closed.

use std::path::PathBuf;

use crate::search::walk::Snapshot;
use crate::search::{Reach, ResultOrder};
use crate::sort::SortOrder;

/// A search (or filter) as it was when its place was left.
#[derive(Clone, Debug)]
pub struct LeftSearch {
    /// Where it reached; [`Reach::ThisFolder`] is the filter.
    pub reach: Reach,
    /// What was typed.
    pub text: String,
    /// The order the user chose for the results, if they did.
    pub own_order: Option<SortOrder>,
    /// Whether the user opened or closed "Similar results", if they did.
    pub similar_open: Option<bool>,
    /// The item under the cursor (its path as the list knows it).
    pub cursor: Option<PathBuf>,
    /// The results, shown again at once. `None` for a filter, or once let go to save memory.
    pub found: Option<Found>,
}

/// The results on screen when a search was left.
#[derive(Clone, Debug)]
pub struct Found {
    pub results: Snapshot,
    /// The order they were in. Opening a result makes it one that's opened often; searching again
    /// in this order keeps it from jumping to the top.
    pub order: ResultOrder,
    /// How far the list was scrolled (pixels; 0 or less, as the list counts).
    pub scrolled: f32,
}

impl LeftSearch {
    /// Whether it found items in other folders too (not only a filter).
    pub fn is_search(&self) -> bool {
        self.reach.reaches_other_folders()
    }
}
