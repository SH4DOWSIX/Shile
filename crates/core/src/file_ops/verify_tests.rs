//! Tests for checking copies against their originals, on the fake file system (which only knows
//! sizes: the contents are kept here).

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use super::plan::{Choice, Plan, Request, plan};
use super::run::{Report, run};
use super::verify::{Checked, Contents, Mismatch, verify};
use super::{Progress, Quiet, quiet};
use crate::entry::{Entry, EntryKind};
use crate::fake::FakeFs;
use crate::fs::{Fs, FsError};
use crate::measure::Measured;

/// Every file is zeros of its size, unless given other contents or an error.
struct Bytes<'a> {
    fs: &'a FakeFs,
    other: HashMap<PathBuf, Result<Vec<u8>, FsError>>,
}

impl<'a> Bytes<'a> {
    fn new(fs: &'a FakeFs) -> Self {
        Self {
            fs,
            other: HashMap::new(),
        }
    }

    fn with(mut self, path: &str, bytes: Result<Vec<u8>, FsError>) -> Self {
        self.other.insert(PathBuf::from(path), bytes);
        self
    }

    fn open(&self, path: &Path) -> Result<Box<dyn Read>, FsError> {
        let bytes = match self.other.get(path) {
            Some(bytes) => bytes.clone()?,
            None => vec![0; usize::try_from(self.fs.metadata(path)?.size).unwrap()],
        };
        Ok(Box::new(Cursor::new(bytes)))
    }
}

impl Contents for Bytes<'_> {
    fn original(&self, path: &Path) -> Result<Box<dyn Read>, FsError> {
        self.open(path)
    }

    fn copy(&self, path: &Path) -> Result<Box<dyn Read>, FsError> {
        self.open(path)
    }
}

/// Two files and a folder with one deeper, copied to another drive.
fn copied() -> (FakeFs, Plan, Report) {
    let fs = FakeFs::new();
    fs.add_file(r"C:\src\a.txt", 5)
        .add_file(r"C:\src\empty.txt", 0)
        .add_file(r"C:\src\photos\trip\one.jpg", 9)
        .add_dir(r"E:\to");
    let (plan, report) = copy(&fs, &["a.txt", "empty.txt", "photos"], None);
    (fs, plan, report)
}

fn copy(fs: &FakeFs, names: &[&str], choice: Option<Choice>) -> (Plan, Report) {
    let request = Request::Copy {
        sources: names.iter().map(|n| Path::new(r"C:\src").join(n)).collect(),
        dest: PathBuf::from(r"E:\to"),
    };
    let mut plan = plan(&request, fs).unwrap();
    let clashes: Vec<usize> = plan.clashes().map(|(i, _)| i).collect();
    for i in clashes {
        plan.choose(i, choice.unwrap());
    }
    let report = run(&plan, fs, fs, &quiet());
    assert!(report.all_done(), "{:?}", report.outcomes);
    (plan, report)
}

fn only_problem(checked: &Checked) -> (&Path, &Mismatch) {
    assert_eq!(checked.problems.len(), 1, "{checked:?}");
    (&checked.problems[0].copy, &checked.problems[0].why)
}

#[test]
fn good_copies_match_at_any_depth() {
    let (fs, plan, report) = copied();
    let before = fs.snapshot();
    let checked = verify(
        &plan,
        &report,
        SystemTime::now(),
        &fs,
        &Bytes::new(&fs),
        &Quiet,
    );
    assert_eq!(checked.matching, 3);
    assert!(checked.all_match());
    assert_eq!(fs.snapshot(), before, "checking changes nothing");
}

#[test]
fn one_wrong_byte_is_found_and_the_copy_left_alone() {
    let (fs, plan, report) = copied();
    let before = fs.snapshot();
    let bad = r"E:\to\photos\trip\one.jpg";
    let bytes = Bytes::new(&fs).with(bad, Ok(vec![0, 0, 0, 0, 0, 0, 0, 0, 1]));
    let checked = verify(&plan, &report, SystemTime::now(), &fs, &bytes, &Quiet);
    assert_eq!(checked.matching, 2);
    assert_eq!(only_problem(&checked), (Path::new(bad), &Mismatch::Differs));
    assert!(!checked.all_match());
    assert_eq!(fs.snapshot(), before);
}

#[test]
fn a_copy_cut_short_or_too_long_is_found() {
    let (fs, plan, report) = copied();
    for len in [4, 6, 0] {
        let bytes = Bytes::new(&fs).with(r"E:\to\a.txt", Ok(vec![0; len]));
        let checked = verify(&plan, &report, SystemTime::now(), &fs, &bytes, &Quiet);
        assert_eq!(only_problem(&checked).1, &Mismatch::Differs, "{len}");
    }
}

#[test]
fn a_wrong_byte_far_into_a_big_file_is_found() {
    let fs = FakeFs::new();
    let size = (4 << 20) * 2 + 3;
    fs.add_file(r"C:\src\big.bin", size as u64)
        .add_dir(r"E:\to");
    let (plan, report) = copy(&fs, &["big.bin"], None);
    assert!(
        verify(
            &plan,
            &report,
            SystemTime::now(),
            &fs,
            &Bytes::new(&fs),
            &Quiet
        )
        .all_match()
    );
    let mut wrong = vec![0; size];
    wrong[size - 1] = 7;
    let bytes = Bytes::new(&fs).with(r"E:\to\big.bin", Ok(wrong));
    let checked = verify(&plan, &report, SystemTime::now(), &fs, &bytes, &Quiet);
    assert_eq!(only_problem(&checked).1, &Mismatch::Differs);
}

#[test]
fn a_folder_that_isnt_there_is_one_problem() {
    let (fs, plan, report) = copied();
    fs.fail(r"E:\to\photos", FsError::NotFound);
    let checked = verify(
        &plan,
        &report,
        SystemTime::now(),
        &fs,
        &Bytes::new(&fs),
        &Quiet,
    );
    let (copy, why) = only_problem(&checked);
    assert_eq!(copy, Path::new(r"E:\to\photos"));
    assert_eq!(why, &Mismatch::Missing);
    assert_eq!(checked.matching, 2);
}

#[test]
fn which_side_cant_be_read_is_told_apart() {
    let (fs, plan, report) = copied();
    let bytes = Bytes::new(&fs)
        .with(r"E:\to\a.txt", Err(FsError::InUse))
        .with(r"C:\src\empty.txt", Err(FsError::AccessDenied));
    let checked = verify(&plan, &report, SystemTime::now(), &fs, &bytes, &Quiet);
    let whys: Vec<&Mismatch> = checked.problems.iter().map(|p| &p.why).collect();
    assert_eq!(
        whys,
        [
            &Mismatch::CopyUnreadable(FsError::InUse),
            &Mismatch::OriginalUnreadable(FsError::AccessDenied)
        ]
    );
    assert!(whys[0].worth_copying_again());
    assert!(!whys[1].worth_copying_again());
}

#[test]
fn an_original_gone_since_is_said_not_passed() {
    let (fs, plan, report) = copied();
    fs.fail(r"C:\src\a.txt", FsError::NotFound);
    let checked = verify(
        &plan,
        &report,
        SystemTime::now(),
        &fs,
        &Bytes::new(&fs),
        &Quiet,
    );
    assert_eq!(
        only_problem(&checked).1,
        &Mismatch::OriginalUnreadable(FsError::NotFound)
    );
}

#[test]
fn a_file_changed_since_isnt_called_a_bad_copy() {
    let (fs, plan, report) = copied();
    let now = SystemTime::now();
    let dated = |seconds| {
        let mut entry = Entry::file("a.txt", 5);
        entry.modified = Some(now + Duration::from_secs(seconds));
        entry
    };
    let bytes = Bytes::new(&fs).with(r"C:\src\a.txt", Ok(vec![1; 5]));
    fs.add_entry(r"C:\src", dated(60))
        .add_entry(r"E:\to", dated(0));
    let checked = verify(&plan, &report, SystemTime::now(), &fs, &bytes, &Quiet);
    assert_eq!(only_problem(&checked).1, &Mismatch::ChangedSince);
    // A USB stick's rounding isn't a change.
    fs.add_entry(r"C:\src", dated(2));
    let checked = verify(&plan, &report, SystemTime::now(), &fs, &bytes, &Quiet);
    assert_eq!(only_problem(&checked).1, &Mismatch::Differs);
}

#[test]
fn what_was_added_while_copying_isnt_called_missing() {
    let (fs, plan, report) = copied();
    let began = SystemTime::now();
    let made = |name: &str, created| {
        let mut entry = Entry::file(name, 3);
        entry.created = Some(created);
        entry
    };
    let check = || verify(&plan, &report, began, &fs, &Bytes::new(&fs), &Quiet);
    let later = began + Duration::from_secs(1);
    fs.add_entry(r"C:\src\photos", made("new.jpg", later));
    let checked = check();
    let (copy, why) = only_problem(&checked);
    assert_eq!(copy, Path::new(r"E:\to\photos\new.jpg"));
    assert_eq!(why, &Mismatch::AddedSince);
    assert!(!why.worth_copying_again());
    // One that was there before should have been copied.
    let before = began - Duration::from_secs(1);
    fs.add_entry(r"C:\src\photos", made("new.jpg", before));
    assert_eq!(only_problem(&check()).1, &Mismatch::Missing);
}

#[test]
fn keep_both_and_replace_check_the_new_copy() {
    for (choice, at) in [
        (Choice::KeepBoth, r"E:\to\a (2).txt"),
        (Choice::Replace, r"E:\to\a.txt"),
    ] {
        let fs = FakeFs::new();
        fs.add_file(r"C:\src\a.txt", 5).add_file(r"E:\to\a.txt", 50);
        let (plan, report) = copy(&fs, &["a.txt"], Some(choice));
        assert!(
            verify(
                &plan,
                &report,
                SystemTime::now(),
                &fs,
                &Bytes::new(&fs),
                &Quiet
            )
            .all_match()
        );
        let bytes = Bytes::new(&fs).with(at, Ok(vec![3; 5]));
        let checked = verify(&plan, &report, SystemTime::now(), &fs, &bytes, &Quiet);
        assert_eq!(only_problem(&checked).0, Path::new(at));
    }
}

#[test]
fn links_and_items_not_copied_are_left_out() {
    let fs = FakeFs::new();
    let mut link = Entry::dir("link");
    link.kind = EntryKind::Link;
    fs.add_file(r"C:\src\a.txt", 5)
        .add_file(r"C:\src\b.txt", 5)
        .add_dir(r"E:\to");
    let (plan, mut report) = copy(&fs, &["a.txt", "b.txt"], None);
    report.outcomes[1] = super::run::Outcome::NotStarted;
    fs.add_entry(r"C:\src", {
        let mut entry = link;
        entry.name = "a.txt".into();
        entry
    });
    let checked = verify(
        &plan,
        &report,
        SystemTime::now(),
        &fs,
        &Bytes::new(&fs),
        &Quiet,
    );
    assert_eq!(checked, Checked::default());
}

/// Stops once a file has been begun `after` times, and notes what it hears.
#[derive(Default)]
struct Stops {
    after: usize,
    begun: Mutex<Vec<u64>>,
    total: Mutex<Option<Measured>>,
}

impl Progress for Stops {
    fn stopped(&self) -> bool {
        self.begun.lock().unwrap().len() >= self.after
    }

    fn checking(&self, total: Measured) {
        *self.total.lock().unwrap() = Some(total);
    }

    fn check_file(&self, size: u64) {
        self.begun.lock().unwrap().push(size);
    }
}

#[test]
fn stopping_is_never_taken_for_a_match() {
    let (fs, plan, report) = copied();
    for after in 0..=3 {
        let stops = Stops {
            after,
            ..Stops::default()
        };
        let checked = verify(
            &plan,
            &report,
            SystemTime::now(),
            &fs,
            &Bytes::new(&fs),
            &stops,
        );
        assert!(checked.stopped, "{after}");
        assert!(checked.problems.is_empty());
        assert_eq!(checked.matching, after.saturating_sub(1) as u64);
    }
}

#[test]
fn the_card_hears_how_much_there_is() {
    let (fs, plan, report) = copied();
    let hears = Stops {
        after: usize::MAX,
        ..Stops::default()
    };
    assert!(
        verify(
            &plan,
            &report,
            SystemTime::now(),
            &fs,
            &Bytes::new(&fs),
            &hears
        )
        .all_match()
    );
    let total = hears.total.lock().unwrap().unwrap();
    assert_eq!((total.files, total.bytes), (3, 14));
    assert_eq!(hears.begun.lock().unwrap().iter().sum::<u64>(), 14);
}
