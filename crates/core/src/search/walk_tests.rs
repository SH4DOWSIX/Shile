use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::*;
use crate::entry::Attributes;
use crate::fake::FakeFs;
use crate::sort::{SortKey, SortOrder};

fn now() -> LocalTime {
    LocalTime {
        year: 2026,
        month: 12,
        day: 6,
        hour: 12,
        minute: 0,
    }
}

fn no_time(_: SystemTime) -> Option<LocalTime> {
    None
}

fn by_name() -> ResultOrder {
    ResultOrder::default()
}

/// Runs a search for `text` in `root` and returns every snapshot sent.
fn search_with(fs: &FakeFs, root: &str, text: &str, visibility: Visibility) -> Vec<Snapshot> {
    let query = Query::parse(text);
    let job = Job {
        root: root.into(),
        query: &query,
        visibility,
        now: now(),
        local_time: &no_time,
        order: &by_name,
    };
    let mut sent = Vec::new();
    run(&job, fs, &AtomicBool::new(false), &mut |s| sent.push(s));
    sent
}

fn search(fs: &FakeFs, root: &str, text: &str) -> Snapshot {
    search_with(fs, root, text, Visibility::default())
        .pop()
        .expect("a last snapshot")
}

/// Each item as `within\name` (just `name` in the folder searched).
fn shown(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|e| e.relative_path().to_string_lossy().into_owned())
        .collect()
}

fn sample() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\docs\report.pdf", 10)
        .add_file(r"C:\docs\notes.txt", 5)
        .add_file(r"C:\docs\work\report 2026.docx", 20)
        .add_file(r"C:\docs\work\deep\old report.txt", 1)
        .add_dir(r"C:\docs\reports")
        .add_file(r"C:\outside\report.pdf", 3);
    fs
}

#[test]
fn finds_items_at_every_depth_and_nowhere_else() {
    let found = search(&sample(), r"C:\docs", "report");
    assert!(found.done && found.error.is_none());
    assert_eq!(
        shown(&found.as_typed),
        [
            // Folders first, then names in order (the list's own order).
            "reports",
            r"work\deep\old report.txt",
            r"work\report 2026.docx",
            "report.pdf",
        ]
    );
    assert_eq!(found.folders, 4);
}

#[test]
fn found_items_have_their_real_paths() {
    let found = search(&sample(), r"C:\docs", "2026");
    let item = &found.as_typed[0];
    assert_eq!(
        item.path_in(Path::new(r"C:\docs")),
        Path::new(r"C:\docs\work\report 2026.docx")
    );
    assert_eq!(item.size, 20);
}

#[test]
fn near_misses_are_similar_not_as_typed() {
    let found = search(&sample(), r"C:\docs", "rprt");
    assert!(found.as_typed.is_empty());
    assert_eq!(found.similar.len(), 4);
    // An exact word has no near misses.
    let found = search(&sample(), r"C:\docs", "'rprt");
    assert!(found.as_typed.is_empty() && found.similar.is_empty());
}

#[test]
fn filters_apply_while_walking() {
    let fs = sample();
    let found = search(&fs, r"C:\docs", "report ext:pdf");
    assert_eq!(shown(&found.as_typed), ["report.pdf"]);
    let found = search(&fs, r"C:\docs", "folder:report");
    assert_eq!(shown(&found.as_typed), ["reports"]);
    let found = search(&fs, r"C:\docs", r"work\report");
    assert_eq!(
        shown(&found.as_typed),
        [r"work\deep\old report.txt", r"work\report 2026.docx"]
    );
}

#[test]
fn hidden_items_and_their_contents_follow_the_switches() {
    let fs = FakeFs::new();
    let hidden = Attributes {
        hidden: true,
        directory: true,
        ..Attributes::default()
    };
    let mut secret = Entry::dir("secret");
    secret.attributes = hidden;
    fs.add_entry(r"C:\top", secret)
        .add_file(r"C:\top\secret\plan.txt", 1)
        .add_file(r"C:\top\plan b.txt", 1);
    let found = search(&fs, r"C:\top", "plan");
    assert_eq!(shown(&found.as_typed), ["plan b.txt"]);
    let showing = Visibility {
        hidden: true,
        ..Visibility::default()
    };
    let found = search_with(&fs, r"C:\top", "plan", showing).pop().unwrap();
    assert_eq!(shown(&found.as_typed), ["plan b.txt", r"secret\plan.txt"]);
}

#[test]
fn links_are_found_but_never_followed() {
    let fs = FakeFs::new();
    let mut link = Entry::dir("loop");
    link.kind = EntryKind::Link;
    fs.add_entry(r"C:\top", link)
        .add_file(r"C:\top\loop\inside.txt", 1);
    let found = search(&fs, r"C:\top", "");
    assert_eq!(shown(&found.as_typed), ["loop"]);
    assert_eq!(found.folders, 1);
}

#[test]
fn unreadable_folders_are_counted_and_skipped() {
    let fs = sample();
    fs.fail(r"C:\docs\work", FsError::AccessDenied);
    let found = search(&fs, r"C:\docs", "report");
    assert_eq!(shown(&found.as_typed), ["reports", "report.pdf"]);
    assert_eq!(found.unreadable, 1);
    assert!(found.error.is_none());
}

#[test]
fn a_folder_that_cant_be_read_at_all_says_why() {
    let fs = sample();
    fs.fail(r"C:\docs", FsError::AccessDenied);
    let found = search(&fs, r"C:\docs", "report");
    assert!(found.done);
    assert_eq!(found.error, Some(FsError::AccessDenied));
    assert!(found.as_typed.is_empty());
}

#[test]
fn a_stopped_search_sends_nothing_more() {
    let query = Query::parse("report");
    let job = Job {
        root: r"C:\docs".into(),
        query: &query,
        visibility: Visibility::default(),
        now: now(),
        local_time: &no_time,
        order: &by_name,
    };
    let mut sent = 0;
    run(&job, &sample(), &AtomicBool::new(true), &mut |_| sent += 1);
    assert_eq!(sent, 0);
}

#[test]
fn slow_searches_send_snapshots_as_they_go() {
    let fs = FakeFs::new();
    for i in 0..6 {
        let dir = format!(r"C:\slow\d{i}");
        fs.add_file(format!(r"{dir}\match {i}.txt"), 1)
            .delay(&dir, Duration::from_millis(40));
    }
    let sent = search_with(&fs, r"C:\slow", "match", Visibility::default());
    assert!(sent.len() >= 2, "only {} snapshots", sent.len());
    let (last, earlier) = sent.split_last().unwrap();
    assert!(last.done && earlier.iter().all(|s| !s.done));
    // Each snapshot holds at least what the one before did.
    for pair in sent.windows(2) {
        assert!(pair[0].as_typed.len() <= pair[1].as_typed.len());
    }
    assert_eq!(last.as_typed.len(), 6);
}

#[test]
fn results_follow_the_order_asked_for() {
    let query = Query::parse("report");
    let newest_first = || SortOrder::new(SortKey::Size, true).into();
    let job = Job {
        root: r"C:\docs".into(),
        query: &query,
        visibility: Visibility::default(),
        now: now(),
        local_time: &no_time,
        order: &newest_first,
    };
    let mut last = None;
    run(&job, &sample(), &AtomicBool::new(false), &mut |s| {
        last = Some(s);
    });
    assert_eq!(
        shown(&last.unwrap().as_typed),
        [
            "reports",
            r"work\report 2026.docx",
            "report.pdf",
            r"work\deep\old report.txt",
        ]
    );
}

#[test]
fn equal_names_in_different_folders_keep_one_order() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\t\b\same.txt", 1)
        .add_file(r"C:\t\a\same.txt", 1)
        .add_file(r"C:\t\same.txt", 1);
    let found = search(&fs, r"C:\t", "same");
    assert_eq!(
        shown(&found.as_typed),
        ["same.txt", r"a\same.txt", r"b\same.txt"]
    );
}
