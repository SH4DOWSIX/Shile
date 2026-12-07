//! Loader tests on the fake file system: normal, denied, missing, slow, superseded, cancelled,
//! streamed and part-failed listings.

use std::ops::ControlFlow;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use super::*;
use crate::entry::Entry;
use crate::fake::FakeFs;
use crate::fs::{Fs, FsError};
use crate::sort::{SortKey, SortOrder};

const WAIT: Duration = Duration::from_secs(10);

fn harness(fs: Arc<dyn Fs>) -> (Loader, Receiver<Tagged>) {
    let (tx, rx) = channel();
    let sink: Sink = Arc::new(move |event| {
        // The receiver may be gone at the end of a test; that's fine.
        if tx.send(event).is_err() {}
    });
    (Loader::new(fs, sink), rx)
}

/// Applies events until loading finishes.
fn finish(rx: &Receiver<Tagged>, contents: &mut FolderContents) -> Vec<Tagged> {
    let mut seen = Vec::new();
    while *contents.status() == Status::Loading {
        let event = rx.recv_timeout(WAIT).expect("an event in time");
        seen.push(event.clone());
        contents.apply(event);
    }
    seen
}

fn names(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|e| e.name.as_str()).collect()
}

fn sample() -> Arc<FakeFs> {
    let fs = FakeFs::new();
    fs.add_file(r"C:\docs\b10.txt", 30)
        .add_file(r"C:\docs\b2.txt", 10)
        .add_file(r"C:\docs\a.txt", 20)
        .add_dir(r"C:\docs\Zeta folder")
        .add_dir(r"C:\docs\alpha folder");
    Arc::new(fs)
}

fn by_name() -> SortOrder {
    SortOrder::default()
}

#[test]
fn lists_and_sorts_folders_first_in_natural_order() {
    let (loader, rx) = harness(sample());
    let generation = loader.load(r"C:\docs".into(), by_name());
    let mut contents = FolderContents::start(r"C:\docs".into(), by_name(), generation);
    finish(&rx, &mut contents);
    assert_eq!(*contents.status(), Status::Ready);
    assert_eq!(
        names(contents.entries()),
        ["alpha folder", "Zeta folder", "a.txt", "b2.txt", "b10.txt"]
    );
    assert_eq!(contents.dir(), Path::new(r"C:\docs"));
}

#[test]
fn access_denied_and_missing_folders_fail_cleanly() {
    let fs = sample();
    fs.fail(r"C:\docs", FsError::AccessDenied);
    let (loader, rx) = harness(fs);
    for (dir, expected) in [
        (r"C:\docs", FsError::AccessDenied),
        (r"C:\nowhere", FsError::NotFound),
    ] {
        let generation = loader.load(dir.into(), by_name());
        let mut contents = FolderContents::start(dir.into(), by_name(), generation);
        finish(&rx, &mut contents);
        assert_eq!(*contents.status(), Status::Failed(expected));
        assert!(contents.entries().is_empty());
    }
}

#[test]
fn a_slow_folder_left_behind_never_shows_up() {
    let fs = sample();
    fs.add_file(r"C:\slow\late.txt", 1)
        .delay(r"C:\slow", Duration::from_millis(300));
    let (loader, rx) = harness(fs);

    let slow = loader.load(r"C:\slow".into(), by_name());
    let fast = loader.load(r"C:\docs".into(), by_name());
    assert!(!loader.is_current(slow) && loader.is_current(fast));

    let mut contents = FolderContents::start(r"C:\docs".into(), by_name(), fast);
    finish(&rx, &mut contents);
    // Wait past the slow folder's delay: nothing from it may arrive or be accepted.
    std::thread::sleep(Duration::from_millis(500));
    for late in rx.try_iter() {
        assert_ne!(late.generation, slow, "a stale job reported: {late:?}");
        assert!(!contents.apply(late));
    }
    assert!(names(contents.entries()).contains(&"a.txt"));
    assert!(!names(contents.entries()).contains(&"late.txt"));
}

#[test]
fn stale_events_are_ignored_by_the_contents() {
    let mut contents = FolderContents::start(r"C:\new".into(), by_name(), 7);
    let stale = Tagged {
        generation: 6,
        event: LoadEvent::Done {
            entries: vec![Entry::file("old.txt", 1)].into(),
            error: None,
        },
    };
    assert!(!contents.apply(stale));
    assert_eq!(*contents.status(), Status::Loading);
    assert!(contents.entries().is_empty());
    assert_eq!(contents.revision(), 0);
}

/// A file system that hands out a big folder one slow batch at a time and counts the batches.
struct Trickle {
    total: usize,
    pause: Duration,
    /// Fail with this after the first batch, if set.
    fail_after_first: Option<FsError>,
    batches_read: AtomicUsize,
}

impl Trickle {
    fn new(total: usize, pause: Duration) -> Self {
        Self {
            total,
            pause,
            fail_after_first: None,
            batches_read: AtomicUsize::new(0),
        }
    }
}

impl Fs for Trickle {
    fn read_dir(&self, _: &Path) -> Result<Vec<Entry>, FsError> {
        Ok((0..self.total)
            .map(|i| Entry::file(format!("f{i}"), i as u64))
            .collect())
    }

    fn read_dir_batched(
        &self,
        dir: &Path,
        batch_size: usize,
        on_batch: &mut dyn FnMut(Vec<Entry>) -> ControlFlow<()>,
    ) -> Result<(), FsError> {
        let all = self.read_dir(dir)?;
        for chunk in all.chunks(batch_size) {
            std::thread::sleep(self.pause);
            let n = self.batches_read.fetch_add(1, AtomicOrdering::SeqCst);
            if n == 1
                && let Some(e) = &self.fail_after_first
            {
                return Err(e.clone());
            }
            if on_batch(chunk.to_vec()).is_break() {
                return Ok(());
            }
        }
        Ok(())
    }

    fn metadata(&self, _: &Path) -> Result<Entry, FsError> {
        Err(FsError::NotFound)
    }

    fn download_note(&self, _: &Path) -> Result<Option<Vec<u8>>, FsError> {
        Ok(None)
    }
}

#[test]
fn a_slow_big_folder_streams_sorted_snapshots_then_finishes() {
    // 20 batches of 512, 20 ms apart: about 400 ms in all.
    let fs = Arc::new(Trickle::new(20 * BATCH, Duration::from_millis(20)));
    let (loader, rx) = harness(fs);
    let order = SortOrder::new(SortKey::Size, true);
    let generation = loader.load(r"C:\big".into(), order);
    let mut contents = FolderContents::start(r"C:\big".into(), order, generation);
    let events = finish(&rx, &mut contents);

    let progress: Vec<&Arc<[Entry]>> = events
        .iter()
        .filter_map(|t| match &t.event {
            LoadEvent::Progress(e) => Some(e),
            LoadEvent::Done { .. } => None,
        })
        .collect();
    assert!(!progress.is_empty(), "expected progress snapshots");
    for snapshot in &progress {
        assert!(
            snapshot.windows(2).all(|w| w[0].size >= w[1].size),
            "unsorted snapshot"
        );
    }
    assert!(
        progress.windows(2).all(|w| w[0].len() < w[1].len()),
        "snapshots must grow"
    );
    assert_eq!(contents.entries().len(), 20 * BATCH);
    assert_eq!(*contents.status(), Status::Ready);
    assert_eq!(contents.entries()[0].size, (20 * BATCH - 1) as u64);
}

#[test]
fn leaving_a_folder_stops_reading_it() {
    let fs = Arc::new(Trickle::new(50 * BATCH, Duration::from_millis(20)));
    let (loader, _rx) = harness(fs.clone());
    loader.load(r"C:\big".into(), by_name());
    std::thread::sleep(Duration::from_millis(100));
    loader.cancel();
    std::thread::sleep(Duration::from_millis(200));
    let read = fs.batches_read.load(AtomicOrdering::SeqCst);
    assert!(read < 20, "kept reading after cancel: {read} of 50 batches");
}

#[test]
fn a_failure_part_way_keeps_what_was_read() {
    let mut trickle = Trickle::new(5 * BATCH, Duration::from_millis(1));
    trickle.fail_after_first = Some(FsError::Other("network name no longer available".into()));
    let (loader, rx) = harness(Arc::new(trickle));
    let generation = loader.load(r"\\server\share".into(), by_name());
    let mut contents = FolderContents::start(r"\\server\share".into(), by_name(), generation);
    finish(&rx, &mut contents);
    assert!(matches!(
        contents.status(),
        Status::Partial(FsError::Other(_))
    ));
    assert_eq!(contents.entries().len(), BATCH);
}

#[test]
fn resorting_keeps_the_entries_and_changes_the_order() {
    let (loader, rx) = harness(sample());
    let generation = loader.load(r"C:\docs".into(), by_name());
    let mut contents = FolderContents::start(r"C:\docs".into(), by_name(), generation);
    finish(&rx, &mut contents);

    let by_size_desc = SortOrder::new(SortKey::Size, true);
    let generation = loader.resort(
        contents.dir().to_path_buf(),
        contents.entries().clone(),
        by_size_desc,
    );
    contents.resorting(by_size_desc, generation);
    // Still showing the old order until the new one arrives.
    assert_eq!(contents.entries().len(), 5);
    let event = rx.recv_timeout(WAIT).expect("sorted");
    assert!(contents.apply(event));
    // Folders stay first even descending (as in Explorer); among themselves, reversed by name.
    assert_eq!(
        names(contents.entries()),
        ["Zeta folder", "alpha folder", "b10.txt", "a.txt", "b2.txt"]
    );
    assert_eq!(contents.order(), by_size_desc);
}

#[test]
fn measured_folders_sort_by_size_when_listing_and_resorting() {
    let (loader, rx) = harness(sample());
    let sizes: super::FolderSizes = Arc::new(|dir: &std::path::Path| {
        assert_eq!(dir, std::path::Path::new(r"C:\docs"));
        [
            ("alpha folder".to_owned(), 5u64),
            ("zeta folder".to_owned(), 500),
        ]
        .into()
    });
    let loader = loader.with_folder_sizes(sizes);
    let by_size_desc = SortOrder::new(SortKey::Size, true);
    let generation = loader.load(r"C:\docs".into(), by_size_desc);
    let mut contents = FolderContents::start(r"C:\docs".into(), by_size_desc, generation);
    finish(&rx, &mut contents);
    assert_eq!(
        names(contents.entries()),
        ["Zeta folder", "alpha folder", "b10.txt", "a.txt", "b2.txt"]
    );
    let smallest_first = SortOrder::new(SortKey::Size, false);
    let generation = loader.resort(
        r"C:\docs".into(),
        contents.entries().clone(),
        smallest_first,
    );
    contents.resorting(smallest_first, generation);
    assert!(contents.apply(rx.recv_timeout(WAIT).expect("sorted")));
    assert_eq!(
        names(contents.entries()),
        ["alpha folder", "Zeta folder", "b2.txt", "a.txt", "b10.txt"]
    );
}

#[test]
fn reloading_keeps_the_old_entries_until_the_new_listing_is_complete() {
    let mut contents = FolderContents::start("C:/x".into(), by_name(), 1);
    let done = |generation, names: &[&str]| Tagged {
        generation,
        event: LoadEvent::Done {
            entries: names
                .iter()
                .map(|n| Entry::file(*n, 1))
                .collect::<Vec<_>>()
                .into(),
            error: None,
        },
    };
    assert!(contents.apply(done(1, &["a", "b"])));
    contents.reloading(2);
    assert_eq!(*contents.status(), Status::Loading);
    assert_eq!(contents.entries().len(), 2);
    let partial = Tagged {
        generation: 2,
        event: LoadEvent::Progress(vec![Entry::file("a", 1)].into()),
    };
    assert!(!contents.apply(partial));
    assert_eq!(contents.entries().len(), 2);
    assert!(contents.apply(done(2, &["a", "b", "c"])));
    assert_eq!(contents.entries().len(), 3);
    assert_eq!(*contents.status(), Status::Ready);
}

#[test]
fn a_late_progress_snapshot_never_replaces_the_finished_listing() {
    let mut contents = FolderContents::start(r"C:\x".into(), by_name(), 1);
    let done = Tagged {
        generation: 1,
        event: LoadEvent::Done {
            entries: vec![Entry::file("a", 1), Entry::file("b", 1)].into(),
            error: None,
        },
    };
    let late = Tagged {
        generation: 1,
        event: LoadEvent::Progress(vec![Entry::file("a", 1)].into()),
    };
    assert!(contents.apply(done));
    assert!(!contents.apply(late));
    assert_eq!(contents.entries().len(), 2);
}

#[test]
fn live_changes_merge_into_the_listing() {
    let fs = sample();
    let (loader, rx) = harness(fs.clone());
    let generation = loader.load("C:/docs".into(), by_name());
    let mut contents = FolderContents::start("C:/docs".into(), by_name(), generation);
    finish(&rx, &mut contents);

    // b2.txt deleted, new.txt created, a.txt grew; "ghost.txt" appeared and vanished again.
    fs.add_file("C:/docs/new.txt", 5)
        .add_file("C:/docs/a.txt", 99);
    let mut changes = crate::changes::ChangeSet::default();
    changes.add(vec![
        crate::changes::RawChange::Removed("b2.txt".into()),
        crate::changes::RawChange::Added("new.txt".into()),
        crate::changes::RawChange::Modified("a.txt".into()),
        crate::changes::RawChange::Added("ghost.txt".into()),
    ]);
    let generation = loader.apply_changes(
        "C:/docs".into(),
        contents.entries().clone(),
        changes,
        by_name(),
    );
    contents.updating(generation);
    assert!(!contents.is_settled());
    let event = rx.recv_timeout(WAIT).expect("merged");
    assert!(contents.apply(event));
    assert!(contents.is_settled());
    assert_eq!(
        names(contents.entries()),
        ["alpha folder", "Zeta folder", "a.txt", "b10.txt", "new.txt"]
    );
    let a = contents
        .entries()
        .iter()
        .find(|e| e.name == "a.txt")
        .map(|e| e.size);
    assert_eq!(a, Some(99));
}

#[test]
fn contents_are_settled_only_when_no_job_is_running() {
    let done = |generation| Tagged {
        generation,
        event: LoadEvent::Done {
            entries: vec![Entry::file("a", 1)].into(),
            error: None,
        },
    };
    let mut contents = FolderContents::start(r"C:\x".into(), by_name(), 1);
    assert!(!contents.is_settled());
    contents.apply(done(1));
    assert!(contents.is_settled());

    contents.resorting(by_name(), 2);
    assert!(!contents.is_settled());
    // A stale result doesn't settle it.
    contents.apply(done(1));
    assert!(!contents.is_settled());
    contents.apply(done(2));
    assert!(contents.is_settled());

    contents.reloading(3);
    assert!(!contents.is_settled());
    contents.apply(done(3));

    // Merging live changes keeps the status as it was (no "Loading" flash).
    contents.updating(4);
    assert!(!contents.is_settled());
    assert_eq!(*contents.status(), Status::Ready);
    contents.apply(done(4));
    assert!(contents.is_settled());
}
