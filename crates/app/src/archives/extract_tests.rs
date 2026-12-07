//! Tests for extracting on the real disk (in temporary folders), from unpacking to undo.

use std::path::{Path, PathBuf};

use shile_core::archive::Kind;
use shile_core::file_ops::{Choice, Outcome, plan, quiet, run};
use shile_platform::file_ops::ShellWriter;

use super::*;

/// Holds one file, "in/a.txt" ("hello").
const ZIP: &[u8] = include_bytes!("test.zip");

fn job(archive: &Path, wanted: Wanted, new_folder: bool) -> Job {
    Job {
        from: Inside {
            archive: archive.to_path_buf(),
            kind: Kind::Zip,
            inner: PathBuf::new(),
        },
        wanted,
        dest: archive.parent().expect("a folder").to_path_buf(),
        new_folder,
    }
}

fn sandbox(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("temp dir");
    let zip = dir.path().join("pack.zip");
    std::fs::write(&zip, bytes).expect("written");
    (dir, zip)
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("listed")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn an_archive_is_extracted_with_its_note_and_undone() {
    let (dir, zip) = sandbox(ZIP);
    let note = b"[ZoneTransfer]\r\nZoneId=3\r\n";
    let mut stream = zip.clone().into_os_string();
    stream.push(":Zone.Identifier");
    std::fs::write(stream, note).expect("noted");
    let ready = get_ready(job(&zip, Wanted::All, true)).expect("ready");
    assert_eq!((ready.total().files, ready.total().bytes), (1, 5));
    let staging = unpack(&ready, &Tracker::new()).expect("unpacked");
    let planned = plan(&ready.request(), &WindowsFs).expect("planned");
    let report = run(&planned, &WindowsFs, &ShellWriter::default(), &quiet());
    assert!(report.all_done(), "{:?}", report.outcomes);
    drop(staging);
    assert_eq!(names(dir.path()), ["pack", "pack.zip"]);
    let a = dir.path().join(r"pack\in\a.txt");
    assert_eq!(std::fs::read(&a).expect("read"), b"hello");
    assert_eq!(WindowsFs.download_note(&a), Ok(Some(note.to_vec())));
    let undo = report.record.undo_plan();
    let undone = run(&undo, &WindowsFs, &ShellWriter::default(), &quiet());
    assert!(undone.all_done(), "{:?}", undone.outcomes);
    assert_eq!(names(dir.path()), ["pack.zip"]);
}

#[test]
fn a_taken_name_is_kept_and_replaced_only_when_chosen() {
    let (dir, zip) = sandbox(ZIP);
    let mine = dir.path().join("a.txt");
    std::fs::write(&mine, "mine").expect("written");
    let wanted = Wanted::Items(vec![PathBuf::from(r"in\a.txt")]);
    for (choice, after) in [(None, "mine"), (Some(Choice::Replace), "hello")] {
        let ready = get_ready(job(&zip, wanted.clone(), false)).expect("ready");
        let staging = unpack(&ready, &Tracker::new()).expect("unpacked");
        let mut planned = plan(&ready.request(), &WindowsFs).expect("planned");
        assert_eq!(planned.clashes().count(), 1);
        if let Some(choice) = choice {
            planned.choose(0, choice);
        }
        let report = run(&planned, &WindowsFs, &ShellWriter::default(), &quiet());
        assert_eq!(
            matches!(report.outcomes[0], Outcome::Done(_)),
            choice.is_some()
        );
        drop(staging);
        assert_eq!(std::fs::read_to_string(&mine).expect("read"), after);
        assert_eq!(names(dir.path()), ["a.txt", "pack.zip"]);
    }
}

#[test]
fn stopped_damaged_or_too_big_leaves_nothing_behind() {
    let (dir, zip) = sandbox(ZIP);
    let stopped = Tracker::new();
    stopped.cancel();
    let ready = get_ready(job(&zip, Wanted::All, true)).expect("ready");
    assert_eq!(unpack(&ready, &stopped).err(), Some(Trouble::Stopped));
    assert_eq!(names(dir.path()), ["pack.zip"]);

    // It says it holds more than any drive has room for.
    let mut huge = get_ready(job(&zip, Wanted::All, true)).expect("ready");
    huge.picked.bytes = u64::MAX;
    let refused = unpack(&huge, &Tracker::new()).err();
    assert!(matches!(refused, Some(Trouble::NoRoom { .. })));
    assert_eq!(names(dir.path()), ["pack.zip"]);

    // It holds more, or less, than it said.
    for said in [2, 9] {
        let mut lying = get_ready(job(&zip, Wanted::All, true)).expect("ready");
        lying.picked.files[0].size = said;
        let went = unpack(&lying, &Tracker::new()).err();
        assert!(
            matches!(&went, Some(Trouble::Unreadable { file: Some(f), .. }) if f == "a.txt"),
            "{went:?}"
        );
        assert_eq!(names(dir.path()), ["pack.zip"]);
    }
    assert_eq!(
        get_ready(job(&zip, Wanted::Items(vec![PathBuf::from("nope")]), false)).err(),
        Some(Trouble::Empty)
    );
}
