//! Tests for the search inside files: which files are read, what comes back, stopping, and running
//! again. The "reader" is a function on the path, so no disk is needed.

use std::collections::HashSet;
use std::time::UNIX_EPOCH;

use super::*;
use crate::fake::FakeFs;
use crate::format::LocalTime;
use crate::search::inside::{ReadAs, Snippet};
use crate::search::query::Query;
use crate::visibility::Visibility;

fn no_time(_: SystemTime) -> Option<LocalTime> {
    None
}

fn by_name() -> ResultOrder {
    ResultOrder::default()
}

fn sample() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\docs\yes.txt", 10)
        .add_file(r"C:\docs\no.txt", 5)
        .add_file(r"C:\docs\empty yes.txt", 0)
        .add_file(r"C:\docs\yes.jpg", 9)
        .add_file(r"C:\docs\work\yes report.docx", 20)
        .add_file(r"C:\docs\work\deep\locked.pdf", 1)
        .add_dir(r"C:\docs\yes folder")
        .add_file(r"C:\outside\yes.txt", 3);
    fs
}

/// What a run gave: every snapshot, and the files opened.
struct Ran {
    sent: Vec<Snapshot>,
    opened: Vec<String>,
}

impl Ran {
    fn last(&self) -> &Snapshot {
        self.sent.last().expect("a last snapshot")
    }

    fn found(&self) -> Vec<String> {
        self.last()
            .as_typed
            .iter()
            .map(|e| e.relative_path().to_string_lossy().into_owned())
            .collect()
    }
}

/// Runs a search for `text` in `root`: files called "yes…" hold the words, "locked…" can't be
/// read.
fn search(fs: &FakeFs, root: &str, text: &str, seen: &Seen, stop: &AtomicBool) -> Ran {
    let query = Query::parse(text);
    let opened = Mutex::new(Vec::new());
    let look = |path: &Path, _: ReadAs, _: &AtomicBool| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        opened.lock().push(name.clone().into_owned());
        assert!(!name.starts_with("crash"), "a reader that panics");
        if name.starts_with("yes") {
            Looked::Found(Snippet {
                text: name.into_owned(),
                hits: vec![0..3],
            })
        } else if name.starts_with("locked") {
            Looked::Skipped
        } else {
            Looked::NotFound
        }
    };
    let walk = Job {
        root: root.into(),
        query: &query,
        visibility: Visibility::default(),
        now: LocalTime {
            year: 2026,
            month: 12,
            day: 6,
            hour: 12,
            minute: 0,
        },
        local_time: &no_time,
        order: &by_name,
    };
    let job = ReadJob {
        look: &look,
        seen,
        threads: 3,
        prepare_thread: &|| {},
        order: &by_name,
    };
    let mut sent = Vec::new();
    run(&job, Files::Walk(&walk, fs), stop, &mut |s| sent.push(s));
    let mut opened = opened.into_inner();
    opened.sort();
    Ran { sent, opened }
}

fn go(fs: &FakeFs, root: &str, text: &str) -> Ran {
    search(fs, root, text, &Seen::default(), &AtomicBool::new(false))
}

#[test]
fn reads_files_at_every_depth_and_only_those_that_can_hold_text() {
    let ran = go(&sample(), r"C:\docs", "content:x");
    assert_eq!(ran.found(), [r"work\yes report.docx", "yes.txt"]);
    // Not the picture, the empty file or anything outside.
    assert_eq!(
        ran.opened,
        ["locked.pdf", "no.txt", "yes report.docx", "yes.txt"]
    );
    let last = ran.last();
    assert!(last.done && !last.capped && last.error.is_none());
    assert_eq!(
        last.inside,
        Some(Inside {
            looked: 4,
            total: Some(4),
            skipped: 1,
            newest_only: false
        })
    );
}

#[test]
fn names_and_filters_choose_which_files_are_opened() {
    let ran = go(&sample(), r"C:\docs", "report content:x");
    assert_eq!(ran.opened, ["yes report.docx"]);
    let ran = go(&sample(), r"C:\docs", "content:x ext:txt");
    assert_eq!(ran.opened, ["no.txt", "yes.txt"]);
    // Near-misses ("rprt" is similar to "report") aren't opened.
    let ran = go(&sample(), r"C:\docs", "rprt content:x");
    assert!(ran.opened.is_empty() && ran.found().is_empty());
}

#[test]
fn a_second_run_only_reads_what_changed_or_failed() {
    let fs = sample();
    let seen = Seen::default();
    let stop = AtomicBool::new(false);
    let mut entries = Vec::new();
    for name in ["yes.txt", "no.txt", "locked.txt"] {
        let mut entry = Entry::file(name, 5);
        entry.modified = Some(UNIX_EPOCH + Duration::from_secs(1000));
        entries.push(entry);
    }
    let opened = Mutex::new(HashSet::new());
    let look = |path: &Path, _: ReadAs, _: &AtomicBool| {
        let name = path.to_string_lossy().into_owned();
        opened.lock().insert(name.clone());
        match name.as_str() {
            r"C:\docs\yes.txt" => Looked::Found(Snippet::default()),
            r"C:\docs\no.txt" => Looked::NotFound,
            _ => Looked::Skipped,
        }
    };
    let read = |files: Vec<Entry>| {
        let job = ReadJob {
            look: &look,
            seen: &seen,
            threads: 2,
            prepare_thread: &|| {},
            order: &by_name,
        };
        let files = Files::Listed {
            root: Path::new(r"C:\docs"),
            files,
            newest_only: true,
        };
        opened.lock().clear();
        let mut last = None;
        run(&job, files, &stop, &mut |s| last = Some(s));
        let mut opened: Vec<String> = opened.lock().iter().cloned().collect();
        opened.sort();
        (last.expect("done"), opened)
    };
    let (first, opened_first) = read(entries.clone());
    assert_eq!(opened_first.len(), 3);
    assert_eq!(first.as_typed.len(), 1);
    assert!(first.inside.is_some_and(|i| i.newest_only));
    entries[1].size = 6;
    let (again, opened_again) = read(entries);
    assert_eq!(opened_again, [r"C:\docs\locked.txt", r"C:\docs\no.txt"]);
    assert_eq!(again.as_typed.len(), 1, "still found, without reading it");
    drop(fs);
}

#[test]
fn a_reader_that_panics_skips_the_file() {
    let fs = sample();
    fs.add_file(r"C:\docs\crash.txt", 4);
    let ran = go(&fs, r"C:\docs", "content:x");
    assert_eq!(ran.found().len(), 2);
    assert_eq!(ran.last().inside.map(|i| i.skipped), Some(2));
}

#[test]
fn a_stopped_search_sends_nothing() {
    let ran = search(
        &sample(),
        r"C:\docs",
        "content:x",
        &Seen::default(),
        &AtomicBool::new(true),
    );
    assert!(ran.sent.is_empty());
}

#[test]
fn a_folder_that_cant_be_read_says_so() {
    let ran = go(&sample(), r"C:\gone", "content:x");
    assert!(ran.last().done && ran.last().error.is_some());
}

#[test]
fn many_files_all_arrive() {
    let fs = FakeFs::new();
    for n in 0..3000 {
        fs.add_file(format!(r"C:\many\{}\yes {n}.txt", n % 7), 1);
    }
    let ran = go(&fs, r"C:\many", "content:x");
    assert_eq!(ran.found().len(), 3000);
    assert_eq!(ran.last().inside.and_then(|i| i.total), Some(3000));
}
