//! Tests for [`super::Watcher`]: record parsing, and real-disk watching in temporary folders that
//! are deleted afterwards.

use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use super::*;

/// How long a test waits for Windows to report something.
const PATIENCE: Duration = Duration::from_secs(5);

fn temp() -> tempfile::TempDir {
    tempfile::tempdir().expect("temp dir")
}

/// Watches `dir`; events arrive on the returned channel.
fn watch(watcher: &Watcher, dir: &Path) -> (WatchHandle, Receiver<WatchEvent>) {
    let (sender, receiver) = channel();
    let handle = watcher.watch(dir.to_owned(), move |event| {
        // The test may have finished listening; that's fine.
        if sender.send(event).is_err() {}
    });
    (handle, receiver)
}

/// Gives Windows a moment to start the watch before the test changes anything.
fn settle() {
    std::thread::sleep(Duration::from_millis(150));
}

/// Collects changes until `done` is satisfied by everything seen so far; panics after a while.
fn wait_for(events: &Receiver<WatchEvent>, done: impl Fn(&[RawChange]) -> bool) -> Vec<RawChange> {
    let deadline = Instant::now() + PATIENCE;
    let mut seen = Vec::new();
    while !done(&seen) {
        let left = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(left) {
            Ok(WatchEvent::Changes(changes)) => seen.extend(changes),
            Ok(other) => panic!("unexpected {other:?} after {seen:?}"),
            Err(_) => panic!("timed out; saw {seen:?}"),
        }
    }
    seen
}

fn has(change: RawChange) -> impl Fn(&[RawChange]) -> bool {
    move |seen| seen.contains(&change)
}

// ─── Parsing

/// One `FILE_NOTIFY_INFORMATION` record as words; `last` leaves the next-offset at zero.
fn record(kind: u32, name: &str, last: bool) -> Vec<u32> {
    let utf16: Vec<u16> = name.encode_utf16().collect();
    let name_words: Vec<u32> = utf16
        .chunks(2)
        .map(|pair| u32::from(pair[0]) | (u32::from(*pair.get(1).unwrap_or(&0)) << 16))
        .collect();
    let total = 3 + name_words.len();
    let next = if last { 0 } else { (total * 4) as u32 };
    let mut words = vec![next, kind, (utf16.len() * 2) as u32];
    words.extend(name_words);
    words
}

#[test]
fn records_are_read_in_order() {
    let mut words = record(action::RENAMED_OLD_NAME, "old.txt", false);
    words.extend(record(action::RENAMED_NEW_NAME, "Résumé 2.docx", false));
    words.extend(record(99, "ignored", false));
    words.extend(record(action::REMOVED, "gone", true));
    let bytes = words.len() * 4;
    assert_eq!(
        parse(&words, bytes),
        Some(vec![
            RawChange::RenamedFrom("old.txt".into()),
            RawChange::RenamedTo("Résumé 2.docx".into()),
            RawChange::Removed("gone".into()),
        ])
    );
}

/// A name that isn't valid Unicode can't be passed on as text (it would name a lookalike), so the
/// whole buffer asks for a re-read.
#[test]
fn a_name_that_isnt_unicode_asks_for_a_re_read() {
    let mut words = record(action::ADDED, "fine", false);
    // "a" then a lone high surrogate.
    words.extend([0, action::ADDED, 4, 0xD800_0061]);
    let bytes = words.len() * 4;
    assert_eq!(parse(&words, bytes), None);
}

#[test]
fn a_broken_buffer_ends_the_list_without_reading_past_it() {
    let mut words = record(action::ADDED, "a", false);
    words.extend(record(action::ADDED, "much-longer-name", true));
    // Only the first record and part of the second were "filled in".
    let first = record(action::ADDED, "a", false).len() * 4;
    assert_eq!(
        parse(&words, first + 16),
        Some(vec![RawChange::Added("a".into())])
    );
    // A name length running past the end.
    let lying = vec![0, action::ADDED, 1000, 0x0062_0061];
    assert_eq!(parse(&lying, 16), Some(vec![]));
    assert_eq!(parse(&[], 0), Some(vec![]));
}

// ─── Watching a real folder

#[test]
fn adding_changing_renaming_and_removing_are_reported() {
    let dir = temp();
    let watcher = Watcher::new("test-watch").expect("watcher");
    let (_handle, events) = watch(&watcher, dir.path());
    settle();

    let file = dir.path().join("a.txt");
    std::fs::write(&file, b"one").expect("write");
    wait_for(&events, has(RawChange::Added("a.txt".into())));

    std::fs::write(&file, b"two, longer").expect("rewrite");
    wait_for(&events, has(RawChange::Modified("a.txt".into())));

    std::fs::rename(&file, dir.path().join("b.txt")).expect("rename");
    wait_for(&events, |seen| {
        seen.contains(&RawChange::RenamedFrom("a.txt".into()))
            && seen.contains(&RawChange::RenamedTo("b.txt".into()))
    });

    std::fs::create_dir(dir.path().join("Sub")).expect("mkdir");
    wait_for(&events, has(RawChange::Added("Sub".into())));

    std::fs::remove_file(dir.path().join("b.txt")).expect("delete");
    wait_for(&events, has(RawChange::Removed("b.txt".into())));
}

/// Watching a whole tree reports changes deep inside it, by their path below the folder watched;
/// a plain watch doesn't see them.
#[test]
fn a_tree_watch_reports_changes_below_by_path() {
    let dir = temp();
    std::fs::create_dir_all(dir.path().join(r"Docs\Work")).expect("mkdir");
    let watcher = Watcher::new("test-watch").expect("watcher");
    let (tree_events_in, tree_events) = channel();
    let _tree = watcher.watch_tree(dir.path().to_owned(), move |event| {
        if tree_events_in.send(event).is_err() {}
    });
    let (_plain, plain_events) = watch(&watcher, dir.path());
    settle();

    let deep = dir.path().join(r"Docs\Work\notes.txt");
    std::fs::write(&deep, b"hello").expect("write");
    wait_for(
        &tree_events,
        has(RawChange::Added(r"Docs\Work\notes.txt".into())),
    );
    std::fs::rename(&deep, dir.path().join(r"Docs\Work\plan.txt")).expect("rename");
    wait_for(&tree_events, |seen| {
        seen.contains(&RawChange::RenamedFrom(r"Docs\Work\notes.txt".into()))
            && seen.contains(&RawChange::RenamedTo(r"Docs\Work\plan.txt".into()))
    });
    // The plain watch saw at most the top folder's date change, never the deep file.
    while let Ok(event) = plain_events.try_recv() {
        if let WatchEvent::Changes(changes) = event {
            assert!(
                changes.iter().all(|c| !format!("{c:?}").contains("notes")),
                "{changes:?}"
            );
        }
    }
}

/// A file whose name isn't valid Unicode appears: reported as "re-read the folder", never as a
/// change to its lookalike "a�".
#[test]
fn an_odd_name_appearing_asks_for_a_re_read() {
    use std::os::windows::ffi::OsStringExt as _;
    let dir = temp();
    let watcher = Watcher::new("test-watch").expect("watcher");
    let (_handle, events) = watch(&watcher, dir.path());
    settle();
    let odd = std::ffi::OsString::from_wide(&[u16::from(b'a'), 0xD800]);
    std::fs::write(dir.path().join(odd), b"x").expect("write");
    let deadline = Instant::now() + PATIENCE;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(left) {
            Ok(WatchEvent::Overflow) => break,
            Ok(WatchEvent::Changes(changes)) => assert!(
                changes
                    .iter()
                    .all(|c| !format!("{c:?}").contains('\u{FFFD}')),
                "a lookalike name was reported: {changes:?}"
            ),
            Ok(other) => panic!("unexpected {other:?}"),
            Err(_) => panic!("timed out waiting for a re-read"),
        }
    }
}

#[test]
fn changes_inside_subfolders_are_not_reported_by_name() {
    let dir = temp();
    std::fs::create_dir(dir.path().join("Sub")).expect("mkdir");
    let watcher = Watcher::new("test-watch").expect("watcher");
    let (_handle, events) = watch(&watcher, dir.path());
    settle();
    std::fs::write(dir.path().join("Sub").join("deep.txt"), b"x").expect("write");
    std::fs::write(dir.path().join("marker"), b"x").expect("write");
    let seen = wait_for(&events, has(RawChange::Added("marker".into())));
    assert!(
        !seen
            .iter()
            .any(|c| matches!(c, RawChange::Added(n) if n.contains("deep"))),
        "{seen:?}"
    );
}

#[test]
fn one_watcher_serves_several_folders_separately() {
    let (one, two) = (temp(), temp());
    let watcher = Watcher::new("test-watch").expect("watcher");
    let (_h1, events1) = watch(&watcher, one.path());
    let (_h2, events2) = watch(&watcher, two.path());
    settle();
    std::fs::write(one.path().join("in-one"), b"x").expect("write");
    std::fs::write(two.path().join("in-two"), b"x").expect("write");
    let seen1 = wait_for(&events1, has(RawChange::Added("in-one".into())));
    let seen2 = wait_for(&events2, has(RawChange::Added("in-two".into())));
    assert!(!seen1.contains(&RawChange::Added("in-two".into())));
    assert!(!seen2.contains(&RawChange::Added("in-one".into())));
}

#[test]
fn dropping_the_handle_stops_the_reports() {
    let dir = temp();
    let watcher = Watcher::new("test-watch").expect("watcher");
    let (handle, events) = watch(&watcher, dir.path());
    settle();
    drop(handle);
    settle();
    std::fs::write(dir.path().join("after"), b"x").expect("write");
    std::thread::sleep(Duration::from_millis(300));
    let late: Vec<WatchEvent> = events.try_iter().collect();
    assert!(late.is_empty(), "{late:?}");
    // The folder isn't held open: it can be deleted.
    let path = dir.path().to_owned();
    dir.close().expect("delete the folder");
    assert!(!path.exists());
}

#[test]
fn a_missing_folder_reports_stopped() {
    let dir = temp();
    let watcher = Watcher::new("test-watch").expect("watcher");
    let (_handle, events) = watch(&watcher, &dir.path().join("nope"));
    let event = events.recv_timeout(PATIENCE).expect("an event");
    assert_eq!(event, WatchEvent::Stopped(FsError::NotFound));
}

#[test]
fn a_watched_folder_can_be_deleted_and_the_watch_then_stops() {
    let parent = temp();
    let dir = parent.path().join("Watched");
    std::fs::create_dir(&dir).expect("mkdir");
    std::fs::write(dir.join("f"), b"x").expect("write");
    let watcher = Watcher::new("test-watch").expect("watcher");
    let (_handle, events) = watch(&watcher, &dir);
    settle();
    // Watching must not stop the user from deleting the folder.
    std::fs::remove_dir_all(&dir).expect("delete the watched folder");
    let deadline = Instant::now() + PATIENCE;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(left).expect("watch should stop") {
            WatchEvent::Stopped(_) => break,
            WatchEvent::Changes(_) | WatchEvent::Overflow => {}
        }
    }
    assert!(!dir.exists());
}

#[test]
fn dropping_the_watcher_with_live_watches_shuts_down_cleanly() {
    let dir = temp();
    let watcher = Watcher::new("test-watch").expect("watcher");
    let handles: Vec<_> = (0..5).map(|_| watch(&watcher, dir.path())).collect();
    settle();
    drop(watcher);
    settle();
    // Handles outliving their watcher are harmless.
    drop(handles);
}

// ─── Letting go of a drive (its warnings are played here as the commands they become)

/// Whether `dir` can be opened with nobody else allowed in: only when nothing holds it open.
fn nobody_holds(dir: &Path) -> bool {
    let wide = long_path::wide(dir);
    // SAFETY: `wide` is a null-terminated path that outlives the call.
    let opened = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            windows::Win32::Storage::FileSystem::FILE_SHARE_MODE(0),
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    };
    match opened {
        Ok(handle) => {
            // SAFETY: opened just above, closed once.
            unsafe { CloseHandle(handle) }.expect("closes");
            true
        }
        Err(_) => false,
    }
}

/// Plays Windows' "the drive is about to go" for watch `id`, as the warning's callback does.
fn release(watcher: &Watcher, id: usize) {
    let (done, closed) = mpsc::sync_channel(1);
    watcher.shared.send(Command::Release { id, done });
    closed
        .recv_timeout(PATIENCE)
        .expect("the folder is let go of");
}

#[test]
fn a_folder_is_let_go_of_when_its_drive_is_going_and_watched_again_if_it_stays() {
    let watcher = Watcher::new("test-release").expect("watcher");
    let dir = temp();
    let (handle, events) = watch(&watcher, dir.path());
    settle();
    assert!(!nobody_holds(dir.path()), "watched, so held open");

    release(&watcher, handle.id);
    assert!(nobody_holds(dir.path()), "let go of");
    // Quietly: nothing is reported while it waits.
    std::fs::write(dir.path().join("while-away.txt"), b"x").expect("write");
    assert!(events.recv_timeout(Duration::from_millis(300)).is_err());

    // The eject was called off: watched again, and re-read (what happened meanwhile was missed).
    watcher.shared.send(Command::Reopen(handle.id));
    match events.recv_timeout(PATIENCE) {
        Ok(WatchEvent::Overflow) => {}
        other => panic!("expected a re-read, got {other:?}"),
    }
    assert!(!nobody_holds(dir.path()), "held open again");
    std::fs::write(dir.path().join("after.txt"), b"x").expect("write");
    wait_for(&events, has(RawChange::Added("after.txt".into())));
}

#[test]
fn a_folder_whose_drive_has_gone_stops_being_watched() {
    let watcher = Watcher::new("test-gone").expect("watcher");
    let dir = temp();
    let (handle, events) = watch(&watcher, dir.path());
    settle();
    release(&watcher, handle.id);
    watcher.shared.send(Command::Gone(handle.id));
    match events.recv_timeout(PATIENCE) {
        Ok(WatchEvent::Stopped(FsError::NotFound)) => {}
        other => panic!("expected stopped, got {other:?}"),
    }
    // Calling it off afterwards changes nothing.
    watcher.shared.send(Command::Reopen(handle.id));
    assert!(events.recv_timeout(Duration::from_millis(300)).is_err());
    assert!(nobody_holds(dir.path()));
}

#[test]
fn a_folder_gone_while_its_read_is_on_the_way_back_still_says_so_once() {
    let watcher = Watcher::new("test-gone-at-once").expect("watcher");
    let dir = temp();
    let (handle, events) = watch(&watcher, dir.path());
    settle();
    // Release and Gone together: the cancelled read may still be on its way back.
    let (done, _closed) = mpsc::sync_channel(1);
    watcher.shared.send(Command::Release {
        id: handle.id,
        done,
    });
    watcher.shared.send(Command::Gone(handle.id));
    match events.recv_timeout(PATIENCE) {
        Ok(WatchEvent::Stopped(_)) => {}
        other => panic!("expected stopped, got {other:?}"),
    }
    assert!(events.recv_timeout(Duration::from_millis(300)).is_err());
}
