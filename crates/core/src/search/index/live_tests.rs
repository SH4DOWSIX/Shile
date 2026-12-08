//! Tests for the live index: after each kind of change, the list plus its changes (and the list
//! folded from them) must hold exactly what a fresh read of the disk gives.

use std::sync::atomic::AtomicBool;
use std::time::{Duration, UNIX_EPOCH};

use super::*;
use crate::changes::RawChange;
use crate::fake::FakeFs;
use crate::file_ops::{Action, Mark, Writer as _, quiet};
use crate::fs::FsError;
use crate::search::index::saved_file::{Fingerprint, Flush};
use crate::search::index::{BuildJob, build, changes_file, store};

const ROOT: &str = r"C:\";

fn read(fs: &FakeFs) -> NameIndex {
    let job = BuildJob {
        root: ROOT.into(),
        volume: 7,
        threads: 2,
        prepare_thread: &|| {},
        now: UNIX_EPOCH + Duration::from_secs(1_000),
    };
    build(&job, fs, &AtomicBool::new(false), &mut |_| {}).expect("built")
}

fn live(fs: &FakeFs) -> LiveIndex {
    LiveIndex::new(Arc::new(read(fs)))
}

/// Every item with its facts, sorted.
fn contents(index: &NameIndex) -> Vec<(String, Facts)> {
    let mut all: Vec<_> = (0..index.len() as ItemId)
        .map(|id| (index.path_of(id).display().to_string(), index.facts(id)))
        .collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

/// Every item a search would see in `live`, with its facts, sorted.
fn live_contents(live: &LiveIndex) -> Vec<(String, Facts)> {
    let list = live.list();
    let mut all: Vec<_> = (0..list.len() as ItemId)
        .filter(|&id| !live.is_gone(id))
        .map(|id| (list.path_of(id).display().to_string(), live.facts(id)))
        .chain(live.added().map(|item| {
            (
                item.path_in(live.root()).display().to_string(),
                item.facts(),
            )
        }))
        .collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

/// Applies `changes` and checks the live index and its fold against a fresh read.
fn apply_and_check(live: &mut LiveIndex, fs: &FakeFs, changes: Vec<RawChange>) {
    let mut batch = ChangeBatch::default();
    batch.add(changes);
    live.apply(&batch, fs, &AtomicBool::new(false));
    let fresh = contents(&read(fs));
    assert_eq!(
        live_contents(live),
        fresh,
        "live index differs from the disk"
    );
    // Saved beside the list and loaded back, the changes are the same.
    let id = Fingerprint::of(&store::encode(live.list()));
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.changes");
    let bytes = changes_file::encode(live, id, None).expect("encoded");
    changes_file::save(&bytes, &file, Flush::Later).expect("saved");
    let (back, _) = changes_file::load(&file, live.list(), id).expect("loaded");
    assert_eq!(back.kept(), live.kept(), "saved changes differ");
    let folded = live.fold(UNIX_EPOCH).expect("folded");
    assert_eq!(
        contents(&folded),
        fresh,
        "folded list differs from the disk"
    );
    // A folded list is as sound as a read one: it saves and loads back.
    let loaded = store::decode(&store::encode(&folded)).expect("folded list loads");
    assert_eq!(loaded, folded);
}

fn perform(fs: &FakeFs, action: Action) {
    let done = fs.perform(&[action], &quiet());
    assert!(done.iter().all(Result::is_ok), "{done:?}");
}

fn sample() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\Docs\report.pdf", 10)
        .add_file(r"C:\Docs\Work\notes.txt", 5)
        .add_file(r"C:\Docs\Work\Deep\plan.txt", 7)
        .add_file(r"C:\top.txt", 1);
    fs
}

fn added(path: &str) -> RawChange {
    RawChange::Added(path.into())
}

fn removed(path: &str) -> RawChange {
    RawChange::Removed(path.into())
}

fn modified(path: &str) -> RawChange {
    RawChange::Modified(path.into())
}

#[test]
fn a_new_file_is_added() {
    let fs = sample();
    let mut live = live(&fs);
    fs.add_file(r"C:\Docs\Work\new.txt", 3);
    apply_and_check(&mut live, &fs, vec![added(r"Docs\Work\new.txt")]);
    assert_eq!(live.changes(), 1);
}

#[test]
fn a_new_file_at_the_top_is_added() {
    let fs = sample();
    let mut live = live(&fs);
    fs.add_file(r"C:\fresh.txt", 3);
    apply_and_check(&mut live, &fs, vec![added("fresh.txt")]);
}

#[test]
fn a_deleted_folder_takes_its_contents_with_it_in_any_report_order() {
    let fs = sample();
    let mut live = live(&fs);
    perform(
        &fs,
        Action::Delete {
            item: r"C:\Docs\Work".into(),
        },
    );
    apply_and_check(
        &mut live,
        &fs,
        vec![
            removed(r"Docs\Work\Deep\plan.txt"),
            removed(r"Docs\Work"),
            removed(r"Docs\Work\notes.txt"),
            removed(r"Docs\Work\Deep"),
        ],
    );
    // One folder marked gone covers what's inside it.
    assert_eq!(live.changes(), 1);
}

#[test]
fn a_renamed_folder_is_read_again_under_its_new_name() {
    let fs = sample();
    let mut live = live(&fs);
    perform(
        &fs,
        Action::Rename {
            from: r"C:\Docs\Work".into(),
            to: r"C:\Docs\Projects".into(),
        },
    );
    apply_and_check(
        &mut live,
        &fs,
        vec![
            RawChange::RenamedFrom(r"Docs\Work".into()),
            RawChange::RenamedTo(r"Docs\Projects".into()),
        ],
    );
}

#[test]
fn a_rename_that_only_changes_letter_case_takes_the_new_spelling() {
    let fs = sample();
    let mut live = live(&fs);
    perform(
        &fs,
        Action::Rename {
            from: r"C:\top.txt".into(),
            to: r"C:\TOP.txt".into(),
        },
    );
    apply_and_check(
        &mut live,
        &fs,
        vec![
            RawChange::RenamedFrom("top.txt".into()),
            RawChange::RenamedTo("TOP.txt".into()),
        ],
    );
    assert!(live_contents(&live).iter().any(|(p, _)| p == r"C:\TOP.txt"));
}

#[test]
fn a_file_written_to_gets_its_new_size_without_moving() {
    let fs = sample();
    let mut live = live(&fs);
    fs.add_file(r"C:\Docs\report.pdf", 99);
    apply_and_check(&mut live, &fs, vec![modified(r"Docs\report.pdf")]);
    assert_eq!(live.added().count(), 0, "kept in the list, not added again");
    assert_eq!(live.changes(), 1);
}

#[test]
fn a_folder_hidden_hides_what_is_inside_it() {
    let fs = sample();
    let mut live = live(&fs);
    perform(
        &fs,
        Action::SetMark {
            item: r"C:\Docs\Work".into(),
            mark: Mark::Hidden,
            on: true,
        },
    );
    apply_and_check(&mut live, &fs, vec![modified(r"Docs\Work")]);
    let visibility = crate::visibility::Visibility::default();
    let notes = live
        .added()
        .find(|item| item.name() == "notes.txt")
        .expect("notes.txt read again");
    assert!(!notes.facts().flags.shows(&visibility));
}

#[test]
fn a_folder_changed_only_in_date_is_not_read_again() {
    let fs = sample();
    let mut live = live(&fs);
    apply_and_check(&mut live, &fs, vec![modified(r"Docs\Work")]);
    assert_eq!(live.changes(), 0);
}

#[test]
fn a_change_inside_a_folder_not_yet_known_reads_that_folder() {
    let fs = sample();
    let mut live = live(&fs);
    fs.add_file(r"C:\Docs\New\Inner\a.txt", 1)
        .add_file(r"C:\Docs\New\b.txt", 2);
    // The folders' own reports were lost; only the deepest file's arrived.
    apply_and_check(&mut live, &fs, vec![added(r"Docs\New\Inner\a.txt")]);
}

#[test]
fn a_new_folder_is_read_with_everything_inside() {
    let fs = sample();
    let mut live = live(&fs);
    fs.add_file(r"C:\Music\Album\one.mp3", 1)
        .add_file(r"C:\Music\Album\two.mp3", 2)
        .add_file(r"C:\Music\cover.jpg", 3);
    apply_and_check(
        &mut live,
        &fs,
        vec![
            added("Music"),
            added(r"Music\Album"),
            added(r"Music\Album\one.mp3"),
        ],
    );
}

#[test]
fn bookkeeping_folders_stay_unread() {
    let fs = sample();
    fs.add_dir(r"C:\$Recycle.Bin");
    let mut live = live(&fs);
    fs.add_file(r"C:\$Recycle.Bin\S-1-5\$R123.txt", 1)
        .add_file(r"C:\Windows\WinSxS\x86\a.dll", 1);
    apply_and_check(
        &mut live,
        &fs,
        vec![
            added(r"$Recycle.Bin\S-1-5"),
            added(r"$Recycle.Bin\S-1-5\$R123.txt"),
            added("Windows"),
            added(r"Windows\WinSxS"),
            added(r"Windows\WinSxS\x86"),
            added(r"Windows\WinSxS\x86\a.dll"),
        ],
    );
}

#[test]
fn an_item_that_cant_be_looked_at_is_kept_as_it_was() {
    let fs = sample();
    let mut live = live(&fs);
    fs.fail(r"C:\Docs\report.pdf", FsError::AccessDenied);
    let mut batch = ChangeBatch::default();
    batch.add([removed(r"Docs\report.pdf")]);
    live.apply(&batch, &fs, &AtomicBool::new(false));
    assert_eq!(live.changes(), 0);
}

#[test]
fn a_path_that_was_never_there_changes_nothing() {
    let fs = sample();
    let mut live = live(&fs);
    apply_and_check(&mut live, &fs, vec![removed(r"Docs\ghost.txt")]);
    assert_eq!(live.changes(), 0);
}

#[test]
fn nothing_is_kept_below_a_link() {
    let fs = sample();
    let mut link = Entry::file("Linked", 0);
    link.kind = EntryKind::Link;
    link.attributes.directory = true;
    fs.add_entry(r"C:\Docs", link);
    let mut live = live(&fs);
    let mut batch = ChangeBatch::default();
    batch.add([added(r"Docs\Linked\inside.txt")]);
    live.apply(&batch, &fs, &AtomicBool::new(false));
    assert_eq!(live.changes(), 0);
}

#[test]
fn rounds_of_changes_and_folds_keep_matching_the_disk() {
    let fs = sample();
    let mut live = live(&fs);
    fs.add_file(r"C:\Docs\Work\a.txt", 1);
    apply_and_check(&mut live, &fs, vec![added(r"Docs\Work\a.txt")]);
    live = LiveIndex::new(Arc::new(live.fold(UNIX_EPOCH).expect("folded")));
    // Changes on top of a folded list, which keeps a folder's items in more than one run.
    fs.add_file(r"C:\Docs\Work\b.txt", 2);
    perform(
        &fs,
        Action::Rename {
            from: r"C:\Docs\Work\a.txt".into(),
            to: r"C:\Docs\Work\c.txt".into(),
        },
    );
    apply_and_check(
        &mut live,
        &fs,
        vec![
            added(r"Docs\Work\b.txt"),
            RawChange::RenamedFrom(r"Docs\Work\a.txt".into()),
            RawChange::RenamedTo(r"Docs\Work\c.txt".into()),
        ],
    );
    live = LiveIndex::new(Arc::new(live.fold(UNIX_EPOCH).expect("folded")));
    perform(
        &fs,
        Action::Delete {
            item: r"C:\Docs".into(),
        },
    );
    apply_and_check(&mut live, &fs, vec![removed("Docs")]);
}

#[test]
fn a_change_applied_twice_or_late_gives_the_same_result() {
    let fs = sample();
    let mut live = live(&fs);
    fs.add_file(r"C:\Docs\x.txt", 1);
    apply_and_check(&mut live, &fs, vec![added(r"Docs\x.txt")]);
    apply_and_check(&mut live, &fs, vec![added(r"Docs\x.txt")]);
    // Reported as added, but it's gone again by the time it's looked at.
    perform(
        &fs,
        Action::Delete {
            item: r"C:\Docs\x.txt".into(),
        },
    );
    apply_and_check(&mut live, &fs, vec![added(r"Docs\x.txt")]);
}

#[test]
fn folding_keeps_the_drive_and_takes_the_time_given() {
    let fs = sample();
    let live = live(&fs);
    let when = UNIX_EPOCH + Duration::from_secs(5_000);
    let folded = live.fold(when).expect("folded");
    assert_eq!(folded.built_at(), when);
    assert_eq!(folded.volume(), 7);
    assert_eq!(folded.root(), Path::new(ROOT));
}

#[test]
fn stopping_ends_the_work_early() {
    let fs = sample();
    let mut live = live(&fs);
    fs.add_file(r"C:\new.txt", 1);
    let mut batch = ChangeBatch::default();
    batch.add([added("new.txt")]);
    live.apply(&batch, &fs, &AtomicBool::new(true));
    assert_eq!(live.changes(), 0);
}
