//! The "name already exists" question's logic, without a window: what each clash offers, what
//! it starts as, which of the two is newer, and the plan with the answers in it. Tested here.

use std::path::Path;

use shile_core::EntryKind;
use shile_core::file_ops::{Choice, Plan, Step, paths};
use shile_core::same_time::is_later;

/// The three choices a clash's row offers, in the switch's order: replace (merge, for a folder
/// meeting a folder), keep both, skip. "For all" picks the same column on every row.
pub fn options(step: &Step) -> [Choice; 3] {
    let first = if step.can_merge() {
        Choice::Merge
    } else {
        Choice::Replace
    };
    [first, Choice::KeepBoth, Choice::Skip]
}

/// Which column of the switch `choice` is on this row.
pub fn column_of(step: &Step, choice: Choice) -> Option<usize> {
    options(step).iter().position(|&c| c == choice)
}

/// What a clash starts as: folders merge, two files that look the same are skipped, anything
/// else keeps both. One already there that's `known_wrong` (a copy just found not to match its
/// original) is never taken for the same. Never "replace": pressing Enter without reading can't put anything in the
/// Recycle Bin (rule S2).
pub fn starting_choice(step: &Step, known_wrong: bool) -> Choice {
    if step.can_merge() {
        Choice::Merge
    } else if looks_same(step) && !known_wrong {
        Choice::Skip
    } else {
        Choice::KeepBoth
    }
}

/// Which of the two items was changed more recently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Newer {
    Existing,
    Incoming,
    /// The same time, or not known.
    Neither,
}

/// Which of the two items is newer (files only: a folder's date says little).
pub fn newer(step: &Step) -> Newer {
    let (Some(existing), Some(incoming)) = (&step.existing, &step.incoming) else {
        return Newer::Neither;
    };
    if existing.kind != EntryKind::File || incoming.kind != EntryKind::File {
        return Newer::Neither;
    }
    let (Some(old), Some(new)) = (existing.modified, incoming.modified) else {
        return Newer::Neither;
    };
    if is_later(new, old) {
        Newer::Incoming
    } else if is_later(old, new) {
        Newer::Existing
    } else {
        Newer::Neither
    }
}

/// Whether both are files of the same size and date: most likely the same file.
pub fn looks_same(step: &Step) -> bool {
    let (Some(existing), Some(incoming)) = (&step.existing, &step.incoming) else {
        return false;
    };
    existing.kind == EntryKind::File
        && incoming.kind == EntryKind::File
        && existing.size == incoming.size
        && existing.modified.is_some()
        && newer(step) == Newer::Neither
}

/// A note under a row, when there's something worth knowing before choosing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    ExistingIsNewer,
    LooksTheSame,
    /// The one there is a copy that was checked, and doesn't match.
    KnownWrong,
}

pub fn note(step: &Step, known_wrong: bool) -> Option<Note> {
    if known_wrong {
        Some(Note::KnownWrong)
    } else if looks_same(step) {
        Some(Note::LooksTheSame)
    } else if newer(step) == Newer::Existing {
        Some(Note::ExistingIsNewer)
    } else {
        None
    }
}

/// `plan` with each clash at `rows[i]` answered `chosen[i]`.
pub fn answered(mut plan: Plan, rows: &[usize], chosen: &[Choice]) -> Plan {
    for (&row, &choice) in rows.iter().zip(chosen) {
        plan.choose(row, choice);
    }
    plan
}

/// How many items will go ahead with these answers: none blocked, none skipped (now, or in an
/// earlier round of the question).
pub fn going_ahead(plan: &Plan, rows: &[usize], chosen: &[Choice]) -> usize {
    plan.steps
        .iter()
        .enumerate()
        .filter(|(i, step)| {
            let choice = match rows.iter().position(|r| r == i) {
                Some(n) => Some(chosen[n]),
                None => step.choice,
            };
            // A folder a restore makes again for its items isn't one of them.
            plan.is_item(step) && step.blocked.is_none() && choice != Some(Choice::Skip)
        })
        .count()
}

/// The folder every clash is in, if they share one (they don't once folders inside merged
/// folders clash).
pub fn common_folder<'p>(plan: &'p Plan, rows: &[usize]) -> Option<&'p Path> {
    let mut folders = rows
        .iter()
        .filter_map(|&r| plan.steps.get(r))
        .filter_map(|s| s.action.target())
        .filter_map(Path::parent);
    let first = folders.next()?;
    folders
        .all(|f| shile_core::file_ops::paths::same(f, first))
        .then_some(first)
}

/// Where each clash is, when they're in several folders: "sub\deep" below the folder holding them
/// all, or that folder's own name. Nothing when they share one (the title names it).
pub fn places(plan: &Plan, rows: &[usize]) -> Vec<Option<String>> {
    if common_folder(plan, rows).is_some() {
        return vec![None; rows.len()];
    }
    let folder = |row: &usize| plan.steps.get(*row)?.action.target()?.parent();
    let all = paths::common(rows.iter().filter_map(folder));
    let place = |row: &usize| {
        let mine = folder(row)?;
        let Some(all) = all else {
            return Some(mine.display().to_string());
        };
        let below = paths::rebased(mine, all, Path::new(""));
        Some(if below.as_os_str().is_empty() {
            super::display_name(all)
        } else {
            below.display().to_string()
        })
    };
    rows.iter().map(place).collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use shile_core::Entry;
    use shile_core::file_ops::{Action, Kind};

    use super::*;

    /// A modified time `secs` seconds after a fixed moment.
    fn at(secs: u64) -> Option<std::time::SystemTime> {
        Some(
            std::time::SystemTime::UNIX_EPOCH
                + std::time::Duration::from_secs(1_700_000_000 + secs),
        )
    }

    fn file(name: &str, size: u64, secs: u64) -> Entry {
        let mut e = Entry::file(name, size);
        e.modified = at(secs);
        e
    }

    fn clash(incoming: Entry, existing: Entry) -> Step {
        let name = incoming.name.clone();
        Step {
            existing: Some(existing),
            ..Step::ready(
                Action::Copy {
                    from: PathBuf::from(r"C:\src").join(&name),
                    to: PathBuf::from(r"C:\dest").join(&name),
                },
                Some(incoming),
            )
        }
    }

    #[test]
    fn clashes_in_several_folders_say_where() {
        let at = |to: &str| {
            let (from, to) = (PathBuf::from(r"C:\src\a"), PathBuf::from(to));
            Step::ready(Action::Copy { from, to }, None)
        };
        let steps = vec![at(r"E:\Backup\a"), at(r"E:\Backup\sub\deep\a")];
        let plan = Plan::new(Kind::Copy, steps);
        let said = |text: &str| Some(text.to_owned());
        assert_eq!(places(&plan, &[0, 1]), [said("Backup"), said(r"sub\deep")]);
        assert_eq!(places(&plan, &[1]), [None], "the title names the folder");
    }

    #[test]
    fn folders_merge_and_files_keep_both_or_skip_never_replace() {
        let folders = clash(Entry::dir("photos"), Entry::dir("photos"));
        assert_eq!(starting_choice(&folders, false), Choice::Merge);
        assert_eq!(options(&folders)[0], Choice::Merge);

        let newer_file = clash(file("a.jpg", 3, 100), file("a.jpg", 2, 0));
        assert_eq!(starting_choice(&newer_file, false), Choice::KeepBoth);
        assert_eq!(newer(&newer_file), Newer::Incoming);
        assert_eq!(note(&newer_file, false), None);
        assert_eq!(options(&newer_file)[0], Choice::Replace);

        let same = clash(file("b.txt", 3, 1), file("b.txt", 3, 0));
        assert!(looks_same(&same), "a second apart counts as the same");
        assert_eq!(starting_choice(&same, false), Choice::Skip);
        // Unless checking has shown it isn't.
        assert_eq!(starting_choice(&same, true), Choice::KeepBoth);
        assert_eq!(note(&same, true), Some(Note::KnownWrong));
        assert_eq!(note(&same, false), Some(Note::LooksTheSame));

        let older = clash(file("c.txt", 3, 0), file("c.txt", 4, 50));
        assert_eq!(note(&older, false), Some(Note::ExistingIsNewer));

        // A file meeting a folder can't merge.
        let mixed = clash(file("d", 1, 0), Entry::dir("d"));
        assert_eq!(options(&mixed)[0], Choice::Replace);
        assert_eq!(starting_choice(&mixed, false), Choice::KeepBoth);
        assert_eq!(newer(&mixed), Newer::Neither);
    }

    #[test]
    fn answers_and_counts() {
        let plan = Plan::new(
            Kind::Copy,
            vec![
                clash(file("a.jpg", 3, 100), file("a.jpg", 2, 0)),
                Step::ready(
                    Action::Copy {
                        from: PathBuf::from(r"C:\src\x"),
                        to: PathBuf::from(r"C:\dest\x"),
                    },
                    Some(file("x", 1, 0)),
                ),
                clash(Entry::dir("photos"), Entry::dir("photos")),
            ],
        );
        let rows = [0, 2];
        let mut earlier = plan.clone();
        earlier.choose(1, Choice::Skip);
        assert_eq!(
            going_ahead(&earlier, &rows, &[Choice::Replace, Choice::Merge]),
            2,
            "skipped in an earlier round"
        );
        assert_eq!(common_folder(&plan, &rows), Some(Path::new(r"C:\dest")));
        assert_eq!(going_ahead(&plan, &rows, &[Choice::Skip, Choice::Merge]), 2);
        assert_eq!(column_of(&plan.steps[2], Choice::Merge), Some(0));
        assert_eq!(column_of(&plan.steps[2], Choice::Replace), None);
        let done = answered(plan, &rows, &[Choice::Replace, Choice::Merge]);
        assert_eq!(done.steps[0].choice, Some(Choice::Replace));
        assert_eq!(done.steps[1].choice, None);
        assert_eq!(done.steps[2].choice, Some(Choice::Merge));
        assert!(done.has_merges());
        assert_eq!(done.clashes().count(), 0);
    }
}
