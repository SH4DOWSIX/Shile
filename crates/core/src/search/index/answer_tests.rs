//! Tests for answering searches from the index: below a folder it must give exactly what the
//! subfolder walk gives on the same disk (same items, same `within`, same order), before and
//! after changes; the whole PC gives full folder paths.

use std::sync::atomic::AtomicBool;
use std::time::{Duration, UNIX_EPOCH};

use super::*;
use crate::changes::RawChange;
use crate::entry::{Attributes, EntryKind};
use crate::fake::FakeFs;
use crate::file_ops::{Action, Writer as _, quiet};
use crate::search::index::{BuildJob, ChangeBatch, build};
use crate::search::opened::Opened;
use crate::search::walk::{Job, run};
use crate::sort::SortKey;

fn now() -> LocalTime {
    LocalTime {
        year: 2026,
        month: 12,
        day: 6,
        hour: 12,
        minute: 0,
    }
}

/// Local time as UTC minutes (enough for the date filters to be exercised).
fn local(at: SystemTime) -> Option<LocalTime> {
    let secs = at.duration_since(UNIX_EPOCH).ok()?.as_secs();
    let day = secs / 86_400;
    Some(LocalTime {
        year: 2026,
        month: 12,
        day: u8::try_from(day.min(28)).ok()?.max(1),
        hour: u8::try_from((secs / 3600) % 24).ok()?,
        minute: u8::try_from((secs / 60) % 60).ok()?,
    })
}

fn by_name() -> ResultOrder {
    ResultOrder::default()
}

fn read(fs: &FakeFs, root: &str) -> Arc<LiveIndex> {
    let job = BuildJob {
        root: root.into(),
        volume: 7,
        threads: 2,
        prepare_thread: &|| {},
        now: UNIX_EPOCH + Duration::from_secs(1_000),
    };
    let list = build(&job, fs, &AtomicBool::new(false), &mut |_| {}).expect("built");
    Arc::new(LiveIndex::new(Arc::new(list)))
}

fn answer_job<'a>(query: &'a Query, visibility: Visibility) -> AnswerJob<'a> {
    AnswerJob {
        query,
        visibility,
        now: now(),
        local_time: &local,
        order: &by_name,
        prepare_thread: &|| {},
    }
}

fn walked(fs: &FakeFs, root: &str, text: &str, visibility: Visibility) -> Snapshot {
    let query = Query::parse(text);
    let job = Job {
        root: root.into(),
        query: &query,
        visibility,
        now: now(),
        local_time: &local,
        order: &by_name,
    };
    let mut last = None;
    run(&job, fs, &AtomicBool::new(false), &mut |s| last = Some(s));
    last.expect("the walk finished")
}

fn answered(live: &LiveIndex, root: &str, text: &str, visibility: Visibility) -> Option<Snapshot> {
    let query = Query::parse(text);
    below(
        &answer_job(&query, visibility),
        live,
        Path::new(root),
        &AtomicBool::new(false),
    )
}

/// Each item as `within\name`, with its kind and size.
fn shown(entries: &[Entry]) -> Vec<(String, EntryKind, u64)> {
    entries
        .iter()
        .map(|e| {
            (
                e.relative_path().to_string_lossy().into_owned(),
                e.kind,
                e.size,
            )
        })
        .collect()
}

fn with_attributes(mut entry: Entry, hidden: bool, system: bool) -> Entry {
    entry.attributes = Attributes {
        hidden,
        system,
        ..entry.attributes
    };
    entry
}

fn dated(mut entry: Entry, secs: u64) -> Entry {
    entry.modified = Some(UNIX_EPOCH + Duration::from_secs(secs));
    entry
}

fn sample() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\Docs\report.pdf", 10)
        .add_file(r"C:\Docs\notes.txt", 5)
        .add_file(r"C:\Docs\Work\report 2026.docx", 2_000_000)
        .add_file(r"C:\Docs\Work\Deep\old report.txt", 1)
        .add_entry(
            r"C:\Docs\Work",
            dated(Entry::file("today.jpg", 300), 6 * 86_400),
        )
        .add_dir(r"C:\Docs\Reports")
        .add_file(r"C:\Outside\report.pdf", 3)
        .add_file(r"C:\Outside\photo.png", 4)
        .add_entry(
            r"C:\Docs",
            with_attributes(Entry::dir("Cache"), true, false),
        )
        .add_file(r"C:\Docs\Cache\report.tmp", 2)
        .add_entry(
            r"C:\Docs",
            with_attributes(Entry::dir("$Guard"), true, true),
        )
        .add_file(r"C:\Docs\$Guard\report.sys", 2)
        .add_entry(
            r"C:\Docs",
            with_attributes(Entry::file("secret report.txt", 9), true, false),
        )
        .add_file(r"C:\café.txt", 1)
        .add_file(r"C:\top report.md", 1);
    let mut link = Entry::dir("report link");
    link.kind = EntryKind::Link;
    fs.add_entry(r"C:\Docs", link);
    fs
}

const SEARCHES: &[&str] = &[
    "report",
    "REPORT",
    "rprt",
    "'rprt",
    "cafe",
    "ext:pdf",
    "*.txt report",
    "type:folder",
    "type:image",
    "file:",
    "folder:",
    "size:>1mb",
    "size:<10",
    "work\\report",
    "docs\\",
    "dm:today",
    "old report",
    "nothing like this",
];

fn all_visibilities() -> Vec<Visibility> {
    [(false, false), (true, false), (false, true), (true, true)]
        .into_iter()
        .map(|(hidden, protected)| Visibility {
            hidden,
            protected,
            extensions: true,
        })
        .collect()
}

/// The answer below `root` matches the walk's in everything shown.
fn check_same(fs: &FakeFs, live: &LiveIndex, root: &str) {
    for visibility in all_visibilities() {
        for &text in SEARCHES {
            let walked = walked(fs, root, text, visibility);
            let Some(answered) = answered(live, root, text, visibility) else {
                panic!("no answer for {text:?} in {root} ({visibility:?})");
            };
            let what = format!("{text:?} in {root} ({visibility:?})");
            assert_eq!(shown(&answered.as_typed), shown(&walked.as_typed), "{what}");
            assert_eq!(shown(&answered.similar), shown(&walked.similar), "{what}");
            assert_eq!(answered.folders, walked.folders, "folders for {what}");
            assert!(answered.done && !answered.capped, "{what}");
        }
    }
}

#[test]
fn below_a_folder_it_finds_what_the_walk_finds() {
    let fs = sample();
    let live = read(&fs, r"C:\");
    for root in [
        r"C:\",
        r"C:\Docs",
        r"C:\Docs\Work",
        r"C:\Outside",
        r"C:\Docs\Reports",
    ] {
        check_same(&fs, &live, root);
    }
}

#[test]
fn a_folder_typed_in_another_case_is_found() {
    let fs = sample();
    let live = read(&fs, r"C:\");
    check_same(&fs, &live, r"c:\docs\WORK");
}

#[test]
fn after_changes_it_still_finds_what_the_walk_finds() {
    let fs = sample();
    let mut live = (*read(&fs, r"C:\")).clone();
    fs.add_file(r"C:\Docs\Work\Deep\new report.txt", 4)
        .add_file(r"C:\Docs\Fresh\report fresh.pdf", 6)
        .add_file(r"C:\new top report.txt", 2);
    let done = fs.perform(
        &[
            Action::Delete {
                item: r"C:\Outside\report.pdf".into(),
            },
            Action::Delete {
                item: r"C:\Docs\Work\Deep\old report.txt".into(),
            },
        ],
        &quiet(),
    );
    assert!(done.iter().all(Result::is_ok), "{done:?}");
    let mut batch = ChangeBatch::default();
    batch.add([
        RawChange::Added(r"Docs\Work\Deep\new report.txt".into()),
        RawChange::Added(r"Docs\Fresh".into()),
        RawChange::Added("new top report.txt".into()),
        RawChange::Removed(r"Outside\report.pdf".into()),
        RawChange::Removed(r"Docs\Work\Deep\old report.txt".into()),
    ]);
    live.apply(&batch, &fs, &AtomicBool::new(false));
    assert!(live.changes() > 0);
    for root in [r"C:\", r"C:\Docs", r"C:\Docs\Work", r"C:\Outside"] {
        check_same(&fs, &live, root);
    }
}

#[test]
fn a_removed_folder_takes_its_contents_out_of_the_answers() {
    let fs = sample();
    let mut live = (*read(&fs, r"C:\")).clone();
    let done = fs.perform(
        &[Action::Delete {
            item: r"C:\Docs\Work".into(),
        }],
        &quiet(),
    );
    assert!(done.iter().all(Result::is_ok), "{done:?}");
    let mut batch = ChangeBatch::default();
    batch.add([RawChange::Removed(r"Docs\Work".into())]);
    live.apply(&batch, &fs, &AtomicBool::new(false));
    check_same(&fs, &live, r"C:\");
    // The folder itself is no longer there to search below.
    assert!(answered(&live, r"C:\Docs\Work", "report", Visibility::default()).is_none());
}

#[test]
fn folders_it_cant_answer_for_are_left_to_the_walk() {
    let fs = sample();
    let live = read(&fs, r"C:\");
    let none = Visibility::default();
    // Not in the list, a link (never read), another drive.
    assert!(answered(&live, r"C:\Nowhere", "report", none).is_none());
    assert!(answered(&live, r"C:\Docs\report link", "report", none).is_none());
    assert!(answered(&live, r"D:\Docs", "report", none).is_none());
    // Inside a hidden folder while hidden items are hidden: the walk shows its items anyway.
    assert!(answered(&live, r"C:\Docs\Cache", "report", none).is_none());
    let hidden = Visibility {
        hidden: true,
        ..none
    };
    assert!(answered(&live, r"C:\Docs\Cache", "report", hidden).is_some());
    // A file isn't a folder to search in.
    assert!(answered(&live, r"C:\Docs\notes.txt", "report", none).is_none());
}

#[test]
fn windows_bookkeeping_folders_are_left_to_the_walk() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\Windows\WinSxS\amd64_thing\file.dll", 1)
        .add_file(r"C:\Windows\notepad.exe", 1);
    let live = read(&fs, r"C:\");
    let none = Visibility::default();
    assert!(answered(&live, r"C:\Windows\WinSxS", "file", none).is_none());
    assert!(answered(&live, r"C:\Windows", "notepad", none).is_some());
}

#[test]
fn the_whole_pc_searches_every_drive_with_full_folder_paths() {
    let fs = sample();
    fs.add_file(r"D:\Backup\report.pdf", 8)
        .add_file(r"D:\report.txt", 1);
    let drives = [read(&fs, r"C:\"), read(&fs, r"D:\")];
    let query = Query::parse("report ext:pdf");
    let found = whole(
        &answer_job(&query, Visibility::default()),
        &drives,
        &AtomicBool::new(false),
    )
    .expect("answered");
    let paths: Vec<String> = found
        .as_typed
        .iter()
        // Any folder will do: the result's own folder is a full path.
        .map(|e| e.path_in(Path::new(r"X:\elsewhere")).display().to_string())
        .collect();
    assert_eq!(
        paths,
        // The same name: by folder.
        [
            r"C:\Docs\report.pdf",
            r"C:\Outside\report.pdf",
            r"D:\Backup\report.pdf",
        ]
    );
    assert!(found.done && found.error.is_none());
}

#[test]
fn whole_pc_results_in_a_drive_root_have_the_root_as_their_folder() {
    let fs = sample();
    let drives = [read(&fs, r"C:\")];
    let query = Query::parse("'top report");
    let found = whole(
        &answer_job(&query, Visibility::default()),
        &drives,
        &AtomicBool::new(false),
    )
    .expect("answered");
    assert_eq!(found.as_typed.len(), 1);
    let within = found.as_typed[0].within.as_deref().expect("a folder");
    assert_eq!(within, Path::new(r"C:\"));
}

#[test]
fn whole_pc_follows_the_show_switches() {
    let fs = sample();
    let drives = [read(&fs, r"C:\")];
    let query = Query::parse("report");
    let count = |visibility| {
        whole(
            &answer_job(&query, visibility),
            &drives,
            &AtomicBool::new(false),
        )
        .expect("answered")
        .as_typed
        .len()
    };
    let none = Visibility::default();
    let hidden = Visibility {
        hidden: true,
        ..none
    };
    let both = Visibility {
        hidden: true,
        protected: true,
        ..none
    };
    assert!(count(none) < count(hidden));
    assert!(count(hidden) < count(both));
}

#[test]
fn a_huge_answer_is_capped() {
    let fs = FakeFs::new();
    for n in 0..(MAX_FOUND + 10) {
        fs.add_file(format!(r"C:\many\item {n}.txt"), 1);
    }
    let drives = [read(&fs, r"C:\")];
    let query = Query::parse("item");
    let found = whole(
        &answer_job(&query, Visibility::default()),
        &drives,
        &AtomicBool::new(false),
    )
    .expect("answered");
    assert_eq!(found.as_typed.len(), MAX_FOUND);
    assert!(found.capped);
}

/// What the user opens most is listed first even when it's past where a huge answer is cut off,
/// on any drive, in the list or added since; other items of the same name aren't.
#[test]
fn items_opened_most_are_found_past_the_cap() {
    let fs = FakeFs::new();
    for n in 0..(MAX_FOUND + 10) {
        fs.add_file(format!(r"C:\many\item {n}.txt"), 1);
    }
    fs.add_file(r"C:\zz\used\my item.txt", 1);
    fs.add_file(r"C:\zz\not used\my item.txt", 1);
    fs.add_file(r"D:\zz\other item.txt", 1);
    let drives = [read(&fs, r"C:\"), read(&fs, r"D:\")];
    let mut opened = Opened::default();
    opened.open(r"D:\zz\other item.txt", 1_000);
    opened.open(r"C:\zz\used\my item.txt", 1_000);
    opened.open(r"C:\zz\used\my item.txt", 2_000);
    let first = OpenedMost::new(&opened, Path::new(r"E:\"), 2_000).map(Arc::new);
    let order = move || ResultOrder {
        first: first.clone(),
        ..ResultOrder::default()
    };
    let query = Query::parse("item");
    let mut job = answer_job(&query, Visibility::default());
    job.order = &order;
    let found = whole(&job, &drives, &AtomicBool::new(false)).expect("answered");
    assert_eq!(found.as_typed.len(), MAX_FOUND);
    assert!(found.capped);
    let paths: Vec<String> = found
        .as_typed
        .iter()
        .map(|e| e.relative_path().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        paths[..2],
        [r"C:\zz\used\my item.txt", r"D:\zz\other item.txt"]
    );
    assert!(!paths.contains(&r"C:\zz\not used\my item.txt".to_owned()));
}

#[test]
fn a_stopped_search_gives_nothing() {
    let fs = sample();
    let drives = [read(&fs, r"C:\")];
    let query = Query::parse("report");
    let job = answer_job(&query, Visibility::default());
    assert!(whole(&job, &drives, &AtomicBool::new(true)).is_none());
    assert!(
        below(
            &job,
            &drives[0],
            Path::new(r"C:\Docs"),
            &AtomicBool::new(true)
        )
        .is_none()
    );
}

#[test]
fn results_follow_the_order_asked_for() {
    let fs = sample();
    let drives = [read(&fs, r"C:\")];
    let query = Query::parse("report");
    let mut job = answer_job(&query, Visibility::default());
    job.order = &|| SortOrder::new(SortKey::Size, true).into();
    let found = whole(&job, &drives, &AtomicBool::new(false)).expect("answered");
    let sizes: Vec<u64> = found
        .as_typed
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.size)
        .collect();
    let mut sorted = sizes.clone();
    sorted.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(sizes, sorted);
}

/// The files to read for `content:`: newest first, only those that can hold text, the same ones
/// whether the folder or the whole PC is searched.
#[test]
fn files_to_read_are_the_readable_ones_newest_first() {
    let fs = FakeFs::new();
    let at = |secs| UNIX_EPOCH + Duration::from_secs(secs);
    for (name, size, secs) in [
        ("old.txt", 5, 100),
        ("new.docx", 5, 900),
        ("mid.rs", 5, 500),
        ("photo.jpg", 5, 950),
        ("empty.txt", 0, 960),
    ] {
        let mut entry = Entry::file(name, size);
        entry.modified = Some(at(secs));
        fs.add_entry(r"C:\docs", entry);
    }
    let live = read(&fs, r"C:\");
    let query = Query::parse("content:budget");
    let job = answer_job(&query, Visibility::default());
    let stop = AtomicBool::new(false);
    let names = |to_read: ToRead| {
        assert!(!to_read.newest_only);
        to_read
            .files
            .iter()
            .map(|e| e.name.clone())
            .collect::<Vec<_>>()
    };
    let below = below_to_read(&job, &live, Path::new(r"C:\docs"), &stop).expect("answered");
    assert_eq!(names(below), ["new.docx", "mid.rs", "old.txt"]);
    let whole = whole_to_read(&job, &[live], &stop).expect("answered");
    assert!(
        whole
            .files
            .iter()
            .all(|e| e.path_in(Path::new(r"D:\else")).starts_with(r"C:\docs"))
    );
    assert_eq!(names(whole), ["new.docx", "mid.rs", "old.txt"]);
}
