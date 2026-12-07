//! What each of the two lists shows while comparing (mockup M1): the same lines on both sides, an
//! item or a gap on each.
//!
//! [`line_up`] pairs two lists, drops what neither side should show, and counts what differs;
//! [`side`] then gives one side's rows, where its gaps go, and how each row compares. Both lists are
//! made from the same [`Lines`], so they always have the same number of lines. A gap has no row
//! ([`Arrangement::with_gaps`]): it can't be selected or acted on.

use std::collections::HashMap;
use std::ffi::OsString;
use std::sync::Arc;
use std::time::SystemTime;

use super::{Inside, Pair, Side, Verdict, pair, sort};
use crate::entry::Entry;
use crate::filter::NameFilter;
use crate::grouping::Arrangement;
use crate::sort::SortOrder;
use crate::visibility::Visibility;

/// When the two folders of a pair were last changed, as their lists said (left, right). If it's no
/// longer so, they have to be looked into again.
pub type Dates = (Option<SystemTime>, Option<SystemTime>);

/// What was found inside the folders on both sides, by [`folder_key`].
pub type Insides = HashMap<OsString, (Dates, Inside)>;

/// What a pair of folders is known by: the left one's exact name.
pub fn folder_key(pair: &Pair) -> Option<OsString> {
    let left = pair.on(Side::Left)?;
    Some(left.real_name().into_owned())
}

/// When a pair's two items were last changed.
pub fn dates(pair: &Pair) -> Dates {
    let modified = |side| pair.on(side).and_then(|entry: &Entry| entry.modified);
    (modified(Side::Left), modified(Side::Right))
}

/// What shows, and in which order.
#[derive(Clone, Copy)]
pub struct Rules<'a> {
    /// The order of the lines.
    pub order: SortOrder,
    /// Leave out what's the same on both sides.
    pub hide_same: bool,
    /// The show switches. An item hidden on one side only shows on both: leaving it out on one
    /// would say it isn't there.
    pub visibility: &'a Visibility,
    /// What's typed in the two sides' filter boxes: both filter both lists.
    pub filters: [Option<&'a NameFilter>; 2],
}

/// How many pairs compare how ([`Rules::hide_same`] left out of account).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Only on the left.
    pub only_left: usize,
    /// Only on the right.
    pub only_right: usize,
    /// On both sides, not the same.
    pub changed: usize,
    /// The same.
    pub same: usize,
    /// Can't be told.
    pub unsure: usize,
    /// Folders not looked into yet.
    pub pending: usize,
}

impl Tally {
    fn count(&mut self, verdict: Verdict) {
        *match verdict {
            Verdict::OnlyIn(Side::Left) => &mut self.only_left,
            Verdict::OnlyIn(Side::Right) => &mut self.only_right,
            Verdict::Newer(_) | Verdict::Differs | Verdict::OtherKind => &mut self.changed,
            Verdict::Same => &mut self.same,
            Verdict::Unsure => &mut self.unsure,
            Verdict::Pending => &mut self.pending,
        } += 1;
    }

    /// Whether everything is known to be the same.
    pub fn all_same(&self) -> bool {
        let Self {
            only_left,
            only_right,
            changed,
            unsure,
            pending,
            ..
        } = self;
        only_left + only_right + changed + unsure + pending == 0
    }
}

/// The lines both lists show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lines {
    /// One per line.
    pub pairs: Vec<Pair>,
    /// What they come to.
    pub tally: Tally,
}

/// Lines up the lists `left` and `right`, with what's known of the folders on both sides.
pub fn line_up(left: &[Entry], right: &[Entry], insides: &Insides, rules: &Rules<'_>) -> Lines {
    let mut matchers = rules.filters.map(|filter| filter.map(NameFilter::matcher));
    let mut tally = Tally::default();
    let mut pairs = pair(left, right);
    pairs.retain_mut(|pair| {
        let on_either = |test: &mut dyn FnMut(&Entry) -> bool| {
            Side::BOTH
                .into_iter()
                .filter_map(|side| pair.on(side))
                .any(test)
        };
        let shows = on_either(&mut |entry| rules.visibility.shows(entry))
            && matchers.iter_mut().flatten().all(|matches| {
                // Both names are the same, but for letter case.
                on_either(&mut |entry| matches(&entry.name))
            });
        if !shows {
            return false;
        }
        settle(pair, insides);
        tally.count(pair.verdict);
        !(rules.hide_same && pair.verdict == Verdict::Same)
    });
    sort(&mut pairs, rules.order);
    Lines { pairs, tally }
}

/// Gives a pair of folders the verdict found inside them, if they haven't changed since.
fn settle(pair: &mut Pair, insides: &Insides) {
    if pair.verdict == Verdict::Pending
        && let Some((then, inside)) = folder_key(pair).and_then(|key| insides.get(&key))
        && *then == dates(pair)
    {
        pair.verdict = inside.verdict;
    }
}

/// One list.
#[derive(Clone, Debug)]
pub struct OneSide {
    /// Its items.
    pub rows: Arc<[Entry]>,
    /// Where its gaps are among them.
    pub arrangement: Arrangement,
    /// How each row compares.
    pub verdicts: Vec<Verdict>,
}

/// What the list on `side` shows of `lines`.
pub fn side(lines: &Lines, side: Side) -> OneSide {
    let mut rows = Vec::with_capacity(lines.pairs.len());
    let mut verdicts = Vec::with_capacity(lines.pairs.len());
    let mut gaps = Vec::new();
    for (line, pair) in lines.pairs.iter().enumerate() {
        match pair.on(side) {
            Some(entry) => {
                rows.push(entry.clone());
                verdicts.push(pair.verdict);
            }
            None => gaps.push(line),
        }
    }
    OneSide {
        arrangement: Arrangement::with_gaps(rows.len(), gaps),
        rows: rows.into(),
        verdicts,
    }
}

#[cfg(test)]
#[path = "lines_tests.rs"]
mod tests;
