//! A burst of a drive's changes, boiled down to one job per path (Phase 5 task 5b).
//!
//! Watching a whole drive, Windows reports each change by its path below the drive's root
//! ([`RawChange`]), often many for the same item (a file written in pieces, a download renamed
//! as it finishes). [`ChangeBatch`] gathers a short burst and keeps, for each path, the most the
//! index has to do:
//!
//! - [`Job::Update`]: only its size, date or attributes changed (Windows said "modified"): the
//!   item is looked at again, but a folder's contents aren't read.
//! - [`Job::Recheck`]: it appeared, went or was renamed: whatever the index has at that path is
//!   dropped, with everything inside it, and the path is looked at (and a folder read) afresh.
//!
//! Paths are compared ignoring case, as Windows does. Too many paths at once and the batch gives
//! up ([`ChangeBatch::overflowed`]): reading the drive again is then quicker and surer.

use std::collections::BTreeMap;

use crate::changes::RawChange;

/// The most paths one batch keeps before it gives up.
pub const MAX_PATHS: usize = 100_000;

/// What has to be done for one path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Job {
    /// Look at the item again (size, date, attributes), not inside it.
    Update,
    /// Drop what's there and look again, inside folders too.
    Recheck,
}

/// One path's job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathJob {
    /// The path below the drive's root, as Windows last wrote it.
    pub path: String,
    /// What to do.
    pub job: Job,
}

/// A burst of changes, one job per path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeBatch {
    /// Lowercase path → its job.
    paths: BTreeMap<String, PathJob>,
    /// Gave up: too many changes, or Windows said some were lost.
    overflowed: bool,
}

impl ChangeBatch {
    /// Adds changes in the order Windows reported them.
    pub fn add(&mut self, changes: impl IntoIterator<Item = RawChange>) {
        if self.overflowed {
            return;
        }
        for change in changes {
            let (path, job) = match change {
                RawChange::Modified(path) => (path, Job::Update),
                RawChange::Added(path)
                | RawChange::Removed(path)
                | RawChange::RenamedFrom(path)
                | RawChange::RenamedTo(path) => (path, Job::Recheck),
            };
            let path = path.trim_matches('\\').to_owned();
            if path.is_empty() {
                continue;
            }
            let key = path.to_lowercase();
            match self.paths.get_mut(&key) {
                Some(known) => {
                    known.job = known.job.max(job);
                    known.path = path;
                }
                None => {
                    self.paths.insert(key, PathJob { path, job });
                }
            }
        }
        if self.paths.len() > MAX_PATHS {
            self.overflow();
        }
    }

    /// Gives up: the drive has to be read again.
    pub fn overflow(&mut self) {
        self.paths.clear();
        self.overflowed = true;
    }

    /// Whether it gave up.
    pub fn overflowed(&self) -> bool {
        self.overflowed
    }

    /// How many paths it holds.
    pub fn len(&self) -> usize {
        self.paths.len()
    }

    /// Whether it holds nothing to do (and didn't give up).
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && !self.overflowed
    }

    /// Empties it, ready for the next burst.
    pub fn clear(&mut self) {
        self.paths.clear();
        self.overflowed = false;
    }

    /// Each path with its lowercase key and job, folders before what's inside them (fewer
    /// levels first).
    pub fn in_order(&self) -> Vec<(&str, &PathJob)> {
        let mut all: Vec<(&str, &PathJob)> = self
            .paths
            .iter()
            .map(|(key, job)| (key.as_str(), job))
            .collect();
        // Stable, so paths at one level stay in name order.
        all.sort_by_key(|(key, _)| key.matches('\\').count());
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jobs(batch: &ChangeBatch) -> Vec<(String, Job)> {
        batch
            .in_order()
            .into_iter()
            .map(|(_, job)| (job.path.clone(), job.job))
            .collect()
    }

    #[test]
    fn each_path_keeps_the_biggest_job_and_its_latest_spelling() {
        let mut batch = ChangeBatch::default();
        batch.add([
            RawChange::Modified(r"Docs\log.txt".into()),
            RawChange::Modified(r"Docs\log.txt".into()),
            RawChange::RenamedFrom(r"Docs\Old".into()),
            RawChange::RenamedTo(r"Docs\new".into()),
            RawChange::Added(r"docs\report.PDF".into()),
            RawChange::Modified(r"Docs\Report.pdf".into()),
        ]);
        assert_eq!(
            jobs(&batch),
            [
                (r"Docs\log.txt".into(), Job::Update),
                (r"Docs\new".into(), Job::Recheck),
                (r"Docs\Old".into(), Job::Recheck),
                (r"Docs\Report.pdf".into(), Job::Recheck),
            ]
        );
    }

    #[test]
    fn folders_come_before_their_contents() {
        let mut batch = ChangeBatch::default();
        batch.add([
            RawChange::Added(r"a\b\c.txt".into()),
            RawChange::Added(r"a\b".into()),
            RawChange::Added("a".into()),
            RawChange::Added("z.txt".into()),
        ]);
        let order: Vec<String> = jobs(&batch).into_iter().map(|(p, _)| p).collect();
        assert_eq!(order, ["a", "z.txt", r"a\b", r"a\b\c.txt"]);
    }

    #[test]
    fn too_many_paths_give_up() {
        let mut batch = ChangeBatch::default();
        batch.add((0..=MAX_PATHS).map(|i| RawChange::Added(format!("f{i}"))));
        assert!(batch.overflowed());
        assert!(!batch.is_empty());
        assert_eq!(batch.len(), 0);
        batch.add([RawChange::Added("more".into())]);
        assert_eq!(batch.len(), 0);
        batch.clear();
        assert!(batch.is_empty());
    }

    #[test]
    fn empty_paths_are_ignored() {
        let mut batch = ChangeBatch::default();
        batch.add([RawChange::Modified(String::new())]);
        assert!(batch.is_empty());
    }
}
