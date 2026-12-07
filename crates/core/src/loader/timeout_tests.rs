//! Network resilience tests (Phase 1 task 14): folders that never answer, stall part-way, or can't
//! be reached at all, on the fake file system.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use super::*;
use crate::entry::Entry;
use crate::fake::FakeFs;
use crate::fs::{Fs, FsError};

const SHARE: &str = r"\\nas\media";

fn harness(fs: Arc<dyn Fs>) -> (Loader, Receiver<Tagged>) {
    let (tx, rx) = channel();
    let sink: Sink = Arc::new(move |event| {
        // The receiver may be gone at the end of a test; that's fine.
        if tx.send(event).is_err() {}
    });
    (Loader::new(fs, sink), rx)
}

fn order() -> SortOrder {
    SortOrder::default()
}

fn files(names: &[&str]) -> Arc<[Entry]> {
    names.iter().map(|n| Entry::file(*n, 1)).collect()
}

fn done(generation: u64, names: &[&str]) -> Tagged {
    Tagged {
        generation,
        event: LoadEvent::Done {
            entries: files(names),
            error: None,
        },
    }
}

#[test]
fn a_share_that_never_answers_is_given_up_on_and_its_late_answer_ignored() {
    let fs = FakeFs::new();
    fs.add_file(format!(r"{SHARE}\film.mkv"), 10)
        .delay(SHARE, Duration::from_millis(400));
    let (loader, rx) = harness(Arc::new(fs));
    let generation = loader.load(SHARE.into(), order());
    let mut contents = FolderContents::start(SHARE.into(), order(), generation);

    // The view's patience runs out before the share answers.
    loader.cancel();
    assert!(contents.time_out(generation));
    assert_eq!(*contents.status(), Status::Failed(FsError::TimedOut));
    assert!(contents.entries().is_empty());
    assert!(contents.is_settled());

    // The share answers later: the cancelled job sends nothing...
    assert!(rx.recv_timeout(Duration::from_millis(800)).is_err());
    // ...and even an answer already on its way is ignored.
    assert!(!contents.apply(done(generation, &["film.mkv"])));
    assert_eq!(*contents.status(), Status::Failed(FsError::TimedOut));
}

#[test]
fn a_listing_that_stalls_part_way_keeps_what_arrived() {
    let mut contents = FolderContents::start(SHARE.into(), order(), 1);
    assert!(contents.apply(Tagged {
        generation: 1,
        event: LoadEvent::Progress(files(&["a", "b"])),
    }));
    assert!(contents.time_out(1));
    assert_eq!(*contents.status(), Status::Partial(FsError::TimedOut));
    assert_eq!(contents.entries().len(), 2);
    assert!(contents.is_settled());
}

#[test]
fn a_re_read_that_times_out_shows_the_failure_not_the_old_list() {
    let mut contents = FolderContents::start(SHARE.into(), order(), 1);
    assert!(contents.apply(done(1, &["a", "b"])));
    contents.reloading(2);
    assert!(contents.time_out(2));
    assert_eq!(*contents.status(), Status::Failed(FsError::TimedOut));
    assert!(contents.entries().is_empty());
}

#[test]
fn a_merge_or_sort_that_times_out_keeps_the_list_as_it_was() {
    let mut contents = FolderContents::start(SHARE.into(), order(), 1);
    assert!(contents.apply(done(1, &["a", "b"])));

    contents.updating(2);
    assert!(contents.time_out(2));
    assert_eq!(*contents.status(), Status::Ready);
    assert_eq!(contents.entries().len(), 2);
    assert!(contents.is_settled());

    contents.resorting(order(), 3);
    assert!(contents.time_out(3));
    assert_eq!(*contents.status(), Status::Ready);
    assert_eq!(contents.entries().len(), 2);
}

#[test]
fn timing_out_a_finished_or_superseded_job_changes_nothing() {
    let mut contents = FolderContents::start(SHARE.into(), order(), 1);
    assert!(contents.apply(done(1, &["a"])));
    let revision = contents.revision();
    assert!(!contents.time_out(1), "already finished");

    contents.reloading(2);
    assert!(!contents.time_out(1), "an older job");
    assert_eq!(*contents.status(), Status::Loading);
    assert!(contents.revision() > revision);
    assert!(contents.apply(done(2, &["a", "b"])));
    assert_eq!(*contents.status(), Status::Ready);
}

#[test]
fn an_unreachable_share_fails_with_a_reason_worth_retrying() {
    let fs = FakeFs::new();
    fs.add_dir(SHARE).fail(SHARE, FsError::Unreachable);
    let (loader, rx) = harness(Arc::new(fs));
    let generation = loader.load(SHARE.into(), order());
    let mut contents = FolderContents::start(SHARE.into(), order(), generation);
    let event = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("an answer in time");
    assert!(contents.apply(event));
    assert_eq!(*contents.status(), Status::Failed(FsError::Unreachable));
    assert!(FsError::Unreachable.is_worth_retrying());
    assert!(FsError::TimedOut.is_worth_retrying());
    assert!(!FsError::NotFound.is_worth_retrying());
    assert!(!FsError::AccessDenied.is_worth_retrying());
}
