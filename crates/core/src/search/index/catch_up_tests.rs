//! Tests for catching up: after changes the list only hears of by folder, it must be exactly what a
//! fresh read of the (fake) drive gives.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use super::*;
use crate::entry::Attributes;
use crate::fake::FakeFs;
use crate::file_ops::{Action, Writer as _, quiet};
use crate::search::index::{BuildJob, ItemId, build};

fn read(fs: &FakeFs) -> LiveIndex {
    let job = BuildJob {
        root: r"C:\".into(),
        volume: 7,
        threads: 1,
        prepare_thread: &|| {},
        now: UNIX_EPOCH,
    };
    let list = build(&job, fs, &AtomicBool::new(false), &mut |_| {}).expect("built");
    LiveIndex::new(Arc::new(list))
}

/// Every item a search would see, with its facts.
fn contents(live: &LiveIndex) -> BTreeMap<PathBuf, Facts> {
    let list = live.list();
    (0..list.len() as ItemId)
        .filter(|&id| !live.is_gone(id))
        .map(|id| (list.path_of(id), live.facts(id)))
        .chain(
            live.added()
                .map(|item| (item.path_in(live.root()), item.facts())),
        )
        .collect()
}

fn touched(folders: &[&str], made: &[&str]) -> Touched {
    let owned = |paths: &[&str]| paths.iter().map(|&p| p.to_owned()).collect();
    Touched {
        folders: owned(folders),
        made: owned(made),
        records: folders.len() + made.len(),
    }
}

fn caught_up(live: &mut LiveIndex, fs: &FakeFs, touched: &Touched) {
    catch_up(live, touched, fs, &AtomicBool::new(false)).expect("caught up");
    assert_eq!(contents(live), contents(&read(fs)));
}

fn delete(fs: &FakeFs, path: &str) {
    act(fs, Action::Delete { item: path.into() });
}

fn act(fs: &FakeFs, action: Action) {
    let done = fs.perform(&[action], &quiet());
    assert!(done.iter().all(Result::is_ok), "{done:?}");
}

/// Renames or moves `from` to `to`.
fn rename(fs: &FakeFs, from: &str, to: &str) {
    let (from, to) = (PathBuf::from(from), PathBuf::from(to));
    act(
        fs,
        if from.parent() == to.parent() {
            Action::Rename { from, to }
        } else {
            Action::Move { from, to }
        },
    );
}

fn sample() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\Docs\report.pdf", 10)
        .add_file(r"C:\Docs\Deep\old.txt", 5)
        .add_file(r"C:\A\only in a.txt", 1)
        .add_file(r"C:\B\only in b.txt", 1)
        .add_file(r"C:\top.txt", 1);
    fs
}

#[test]
fn files_made_written_and_deleted() {
    let fs = sample();
    let mut live = read(&fs);
    fs.add_file(r"C:\Docs\new.txt", 3)
        .add_file(r"C:\Docs\report.pdf", 999)
        .add_file(r"C:\in the root.txt", 2);
    delete(&fs, r"C:\Docs\Deep\old.txt");
    delete(&fs, r"C:\top.txt");
    caught_up(&mut live, &fs, &touched(&["Docs", r"Docs\Deep", ""], &[]));
    // Nothing new: nothing more is kept.
    let kept = live.changes();
    caught_up(&mut live, &fs, &touched(&["Docs", r"Docs\Deep", ""], &[]));
    assert_eq!(live.changes(), kept);
    // And on top of changes already kept beside the list.
    delete(&fs, r"C:\Docs\new.txt");
    caught_up(&mut live, &fs, &touched(&["Docs"], &[]));
}

/// A deleted folder can't be found by number: only the folder that held it is told.
#[test]
fn a_folder_deleted_with_its_contents() {
    let fs = sample();
    let mut live = read(&fs);
    delete(&fs, r"C:\Docs\Deep");
    caught_up(&mut live, &fs, &touched(&["Docs"], &[]));
    delete(&fs, r"C:\Docs");
    caught_up(&mut live, &fs, &touched(&[""], &[]));
}

#[test]
fn a_folder_renamed_twice_with_a_change_in_between() {
    let fs = sample();
    let mut live = read(&fs);
    rename(&fs, r"C:\Docs", r"C:\Second");
    fs.add_file(r"C:\Second\Deep\between.txt", 4);
    rename(&fs, r"C:\Second", r"C:\Third");
    caught_up(&mut live, &fs, &touched(&["", r"Third\Deep"], &["Third"]));
}

/// The root's listing is the same before and after: only "made or renamed" tells.
#[test]
fn two_folders_that_swapped_names() {
    let fs = sample();
    let mut live = read(&fs);
    rename(&fs, r"C:\A", r"C:\tmp");
    rename(&fs, r"C:\B", r"C:\A");
    rename(&fs, r"C:\tmp", r"C:\B");
    caught_up(&mut live, &fs, &touched(&[""], &["A", "B"]));
    assert!(contents(&live).contains_key(Path::new(r"C:\A\only in b.txt")));
}

#[test]
fn a_folder_moved_into_a_new_one() {
    let fs = sample();
    let mut live = read(&fs);
    fs.add_dir(r"C:\New\Inner");
    rename(&fs, r"C:\Docs", r"C:\New\Inner\Docs");
    // Whatever the order, and even if only the innermost is told.
    caught_up(
        &mut live,
        &fs,
        &touched(
            &[r"New\Inner", "New", ""],
            &[r"New\Inner\Docs", r"New\Inner", "New"],
        ),
    );
    let mut live = read(&sample());
    caught_up(&mut live, &fs, &touched(&["", r"New\Inner\Docs\Deep"], &[]));
}

#[test]
fn a_change_of_capitals_only() {
    let fs = sample();
    let mut live = read(&fs);
    delete(&fs, r"C:\top.txt");
    fs.add_file(r"C:\TOP.txt", 1);
    caught_up(&mut live, &fs, &touched(&[""], &[]));
}

#[test]
fn a_folder_gone_again_meanwhile_is_dropped() {
    let fs = sample();
    let mut live = read(&fs);
    delete(&fs, r"C:\Docs");
    caught_up(&mut live, &fs, &touched(&[r"Docs\Deep", "Docs"], &["Docs"]));
}

/// A folder that became hidden hides what's inside it too.
#[test]
fn a_folder_that_became_hidden() {
    let fs = sample();
    let mut live = read(&fs);
    let mut hidden = fs.metadata(Path::new(r"C:\Docs")).expect("there");
    hidden.attributes = Attributes {
        hidden: true,
        ..hidden.attributes
    };
    fs.add_entry(r"C:\", hidden);
    caught_up(&mut live, &fs, &touched(&[""], &[]));
}

/// Folders the list doesn't look into aren't looked into here either.
#[test]
fn folders_that_arent_read_stay_so() {
    let fs = sample();
    fs.add_file(r"C:\$Recycle.Bin\x\one.txt", 1);
    let mut live = read(&fs);
    fs.add_file(r"C:\$Recycle.Bin\x\two.txt", 1);
    let bin = [r"$Recycle.Bin\x", "$Recycle.Bin"];
    caught_up(&mut live, &fs, &touched(&bin, &[r"$Recycle.Bin\x"]));
}

/// Reading the drive couldn't look in either, so nothing is lost by going on.
#[test]
fn a_folder_that_may_not_be_read_is_passed_over() {
    let fs = sample();
    fs.add_file(r"C:\Private\x.txt", 1);
    let mut live = read(&fs);
    let before = contents(&live);
    fs.fail(r"C:\Private", FsError::AccessDenied);
    fs.add_file(r"C:\A\new.txt", 1);
    let go = AtomicBool::new(false);
    catch_up(&mut live, &touched(&["Private", "A"], &[]), &fs, &go).expect("caught up");
    let mut after = contents(&live);
    assert!(
        after
            .remove(Path::new(r"C:\A\new.txt"))
            .is_some_and(|facts| facts.size == 1)
    );
    assert_eq!(after.len(), before.len());
}

/// In doubt nothing is changed, and the caller reads the drive.
#[test]
fn a_folder_that_doesnt_answer_is_a_reason_to_read_the_drive() {
    for (folder, error) in [
        ("Docs", FsError::TimedOut),
        ("Docs", FsError::Other("a disk error".into())),
        // The drive itself gone mustn't empty the list.
        ("", FsError::NotFound),
        ("", FsError::AccessDenied),
    ] {
        let fs = sample();
        let mut live = read(&fs);
        fs.add_file(r"C:\A\new.txt", 1);
        fs.fail(Path::new(r"C:\").join(folder), error);
        let go = AtomicBool::new(false);
        let result = catch_up(&mut live, &touched(&["A", folder], &[]), &fs, &go);
        assert!(matches!(result, Err(JournalError::Unclear(_))), "{folder}");
        assert_eq!(live.changes(), 0);
    }
}

#[test]
fn too_many_differences_give_up() {
    let fs = sample();
    let mut live = read(&fs);
    let made: Vec<String> = (0..=super::super::batch::MAX_PATHS)
        .map(|i| format!("f{i}"))
        .collect();
    let touched = Touched {
        made,
        ..Touched::default()
    };
    let go = AtomicBool::new(false);
    assert_eq!(
        catch_up(&mut live, &touched, &fs, &go),
        Err(JournalError::TooMuch)
    );
    assert_eq!(live.changes(), 0);
}

#[test]
fn it_stops_when_asked() {
    let fs = sample();
    let mut live = read(&fs);
    fs.delay(r"C:\Docs", Duration::from_secs(60));
    let stop = AtomicBool::new(true);
    assert_eq!(
        catch_up(&mut live, &touched(&["Docs"], &[]), &fs, &stop),
        Err(JournalError::Stopped)
    );
}
