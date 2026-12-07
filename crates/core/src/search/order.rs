//! The order search results are listed in: a sort order, and (unless the user chose the order
//! themselves) the items they open most before all others ([`OpenedMost`], Phase 5 task 7).
//!
//! Items opened most come heaviest first, files and folders alike; everything else follows in the
//! sort order, untouched.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::opened::Opened;
use crate::entry::Entry;
use crate::sort::SortOrder;

/// How results are listed.
#[derive(Clone, Debug, Default)]
pub struct ResultOrder {
    /// The column and direction.
    pub sort: SortOrder,
    /// Items listed before the others, if any are.
    pub first: Option<Arc<OpenedMost>>,
}

impl From<SortOrder> for ResultOrder {
    /// The sort order alone.
    fn from(sort: SortOrder) -> Self {
        Self { sort, first: None }
    }
}

impl ResultOrder {
    /// Puts results in this order.
    pub fn sort(&self, entries: &mut [Entry]) {
        sort(entries, self.sort);
        if let Some(first) = &self.first {
            first.put_first(entries);
        }
    }
}

/// Sorts results by `order` alone, then (for equal names in different folders) by the folder
/// below the one searched, so the order never changes between snapshots.
pub fn sort(entries: &mut [Entry], order: SortOrder) {
    entries.sort_unstable_by(|a, b| {
        crate::sort::compare(a, b, order).then_with(|| compare_within(a, b))
    });
}

fn compare_within(a: &Entry, b: &Entry) -> Ordering {
    let text = |e: &Entry| {
        e.within
            .as_ref()
            .map(|w| w.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    crate::sort::natural_cmp(&text(a), &text(b)).then_with(|| text(a).cmp(&text(b)))
}

/// The weights of what the user opens, ready to look results up in.
#[derive(Debug)]
pub struct OpenedMost {
    /// The folder searched: results' paths start there (a whole-PC result carries its own).
    root: PathBuf,
    /// Lowercase names, so nearly every result is settled without putting its path together.
    names: HashSet<String>,
    /// Lowercase full paths.
    weights: HashMap<String, f64>,
}

impl OpenedMost {
    /// What `opened` holds at `now` (seconds since 1970), for results of a search in `root`.
    /// `None` when there's nothing to put first.
    pub fn new(opened: &Opened, root: &Path, now: u64) -> Option<Self> {
        let weights: HashMap<String, f64> = opened
            .weights(now)
            .map(|(path, weight)| (path.to_lowercase(), weight))
            .collect();
        let names: HashSet<String> = weights
            .keys()
            .filter_map(|path| path.rsplit('\\').next())
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
        (!names.is_empty()).then(|| Self {
            root: root.to_path_buf(),
            names,
            weights,
        })
    }

    /// Whether anything opened is called `name` (so an item called that may be it).
    pub fn knows_name(&self, name: &str) -> bool {
        self.names.contains(&name.to_lowercase())
    }

    /// The weight of the result `entry`, if it's remembered.
    pub fn weight(&self, entry: &Entry) -> Option<f64> {
        if !self.knows_name(&entry.name) {
            return None;
        }
        let path = entry.path_in(&self.root);
        self.weights.get(&path.to_str()?.to_lowercase()).copied()
    }

    /// Moves the remembered items in `entries` to the front, heaviest first, keeping the order of
    /// all others (and of equally heavy ones).
    fn put_first(&self, entries: &mut [Entry]) {
        let mut found: Vec<(usize, f64)> = entries
            .iter()
            .enumerate()
            .filter_map(|(at, entry)| Some((at, self.weight(entry)?)))
            .collect();
        let Some(&(last, _)) = found.last() else {
            return;
        };
        // The others move back over the gaps, from the last gap up.
        let places: HashSet<usize> = found.iter().map(|(at, _)| *at).collect();
        found.sort_by(|a, b| b.1.total_cmp(&a.1));
        let front: Vec<Entry> = found.iter().map(|(at, _)| entries[*at].clone()).collect();
        let mut to = last + 1;
        for from in (0..=last).rev() {
            if !places.contains(&from) {
                to -= 1;
                entries.swap(from, to);
            }
        }
        for (place, entry) in entries.iter_mut().zip(front) {
            *place = entry;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    /// A result from its path below the folder searched, or its full path.
    fn result(path: &str) -> Entry {
        let (folder, name) = match path.rsplit_once('\\') {
            Some((folder, name)) => (Some(folder), name),
            None => (None, path),
        };
        let mut entry = Entry::file(name, 1);
        entry.within = folder.map(|f| Path::new(f).into());
        entry
    }

    /// `opened`: each path and how many times it was opened.
    fn listed(opened: &[(&str, u64)], results: &[&str], sort: SortOrder) -> Vec<String> {
        let mut history = Opened::default();
        for (path, times) in opened {
            for time in 0..*times {
                history.open(path, NOW + time * 3600);
            }
        }
        let first = OpenedMost::new(&history, Path::new(r"C:\Work"), NOW + 24 * 3600);
        let order = ResultOrder {
            sort,
            first: first.map(Arc::new),
        };
        let mut entries: Vec<Entry> = results.iter().map(|r| result(r)).collect();
        order.sort(&mut entries);
        entries
            .iter()
            .map(|e| e.relative_path().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn the_copy_used_comes_first_and_the_rest_keep_their_order() {
        let results = ["e", r"a\plan", r"b\plan", r"c\plan", "d", "f"];
        assert_eq!(
            listed(
                &[
                    (r"c:\work\B\Plan", 1),
                    (r"C:\Work\f", 3),
                    (r"C:\Other\d", 9)
                ],
                &results,
                SortOrder::default()
            ),
            ["f", r"b\plan", "d", "e", r"a\plan", r"c\plan"]
        );
    }

    #[test]
    fn whole_pc_results_are_known_by_their_own_folder() {
        assert_eq!(
            listed(
                &[(r"D:\New\plan", 2)],
                &[r"C:\Old\plan", r"D:\New\plan"],
                SortOrder::default()
            ),
            [r"D:\New\plan", r"C:\Old\plan"]
        );
    }

    #[test]
    fn every_mix_of_places_keeps_every_item_once() {
        let names = ["a", "b", "c", "d", "e", "f"];
        for mask in 0..(1_u32 << names.len()) {
            let paths: Vec<String> = names.iter().map(|n| format!(r"C:\Work\{n}")).collect();
            let opened: Vec<(&str, u64)> = paths
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, p)| (p.as_str(), 1))
                .collect();
            let is_opened = |i: &usize| mask & (1 << i) != 0;
            let (front, back): (Vec<usize>, Vec<usize>) = (0..names.len()).partition(is_opened);
            let expected: Vec<&str> = front.iter().chain(&back).map(|&i| names[i]).collect();
            assert_eq!(listed(&opened, &names, SortOrder::default()), expected);
        }
    }

    #[test]
    fn nothing_opened_means_nothing_to_put_first() {
        let mut opened = Opened::default();
        assert!(OpenedMost::new(&opened, Path::new(r"C:\"), NOW).is_none());
        // A drive is never a result.
        opened.open(r"D:\", NOW);
        assert!(OpenedMost::new(&opened, Path::new(r"C:\"), NOW).is_none());
    }
}
