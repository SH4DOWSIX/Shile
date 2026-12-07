//! Tests for making archives on the real disk (in temporary folders), from packing to undo.

use shile_core::Fs as _;
use shile_core::file_ops::{plan, quiet, run};
use shile_formats::archive::list;
use shile_platform::file_ops::ShellWriter;

use super::*;

fn sandbox() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp folder");
    let at = |name: &str| dir.path().join(name);
    std::fs::create_dir_all(at(r"in\empty")).expect("made");
    std::fs::write(at(r"in\a.txt"), "hello").expect("written");
    std::fs::write(at("b.txt"), "again and ".repeat(50_000)).expect("written");
    dir
}

fn job(dir: &Path, kind: Kind, password: &str) -> Job {
    Job::new(
        vec![dir.join("in"), dir.join("b.txt")],
        dir.to_path_buf(),
        format!("new{}", kind.ending()),
        kind,
        Effort::Normal,
        password.to_owned(),
    )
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
fn an_archive_is_made_and_undone_and_the_originals_stay() {
    for kind in [Kind::Zip, Kind::SevenZip, Kind::TarGz] {
        let dir = sandbox();
        let job = job(dir.path(), kind, "");
        let tracker = Tracker::new();
        let (staging, links) = make(&job, &tracker).expect("made");
        assert_eq!(links, 0);
        tracker.finish();
        let counts = tracker.counts();
        assert_eq!((counts.files, counts.bytes), (2, 500_005));
        assert!(
            !dir.path().join(&job.name).exists(),
            "not before it's whole"
        );

        let planned = plan(&job.request(), &WindowsFs).expect("planned");
        let report = run(&planned, &WindowsFs, &ShellWriter::default(), &quiet());
        assert!(report.all_done(), "{:?}", report.outcomes);
        drop(staging);
        assert_eq!(names(dir.path()), ["b.txt", "in", &job.name]);
        let made = dir.path().join(&job.name);
        let listed = list(&made, browse::packing(kind), None, &mut || true).expect("listed");
        let a = listed
            .iter()
            .find(|i| i.path == "in/a.txt")
            .expect("it's in");
        let on_disk = WindowsFs
            .metadata(&dir.path().join(r"in\a.txt"))
            .expect("there");
        let Some(Stamp::Moment(kept)) = a.modified else {
            panic!("no date: {a:?}");
        };
        let apart = on_disk.modified.expect("a date").duration_since(kept);
        assert!(apart.expect("not later").as_secs() < 1);

        let undo = report.record.undo_plan();
        let undone = run(&undo, &WindowsFs, &ShellWriter::default(), &quiet());
        assert!(undone.all_done(), "{:?}", undone.outcomes);
        assert_eq!(names(dir.path()), ["b.txt", "in"]);
        let a = std::fs::read_to_string(dir.path().join(r"in\a.txt"));
        assert_eq!(a.expect("read"), "hello");
    }
}

#[test]
fn a_password_locks_only_what_can_be_locked() {
    let dir = sandbox();
    assert!(job(dir.path(), Kind::Zip, "").password.is_none());
    assert!(job(dir.path(), Kind::TarGz, "x").password.is_none());
    let job = job(dir.path(), Kind::SevenZip, "x");
    let (_staging, _) = make(&job, &Tracker::new()).expect("made");
    let made = job.staged.join(&job.name);
    let listed = list(&made, browse::packing(Kind::SevenZip), None, &mut || true);
    assert!(matches!(listed, Err(Problem::Locked)));
}

#[test]
fn stopped_or_unreadable_leaves_nothing_behind() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let dir = sandbox();
    let stopped = Tracker::new();
    stopped.cancel();
    let job = job(dir.path(), Kind::Zip, "");
    assert_eq!(make(&job, &stopped).err(), Some(Trouble::Stopped));
    assert_eq!(names(dir.path()), ["b.txt", "in"]);

    // Another program has it to itself.
    let b = dir.path().join("b.txt");
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&b)
        .expect("held");
    let trouble = make(&job, &Tracker::new()).err();
    assert_eq!(
        trouble,
        Some(Trouble::Unreadable(b.clone(), FsError::InUse))
    );
    drop(held);
    assert_eq!(names(dir.path()), ["b.txt", "in"]);

    std::fs::remove_file(&b).expect("removed");
    let trouble = make(&job, &Tracker::new()).err();
    assert_eq!(trouble, Some(Trouble::Unreadable(b, FsError::NotFound)));
    assert_eq!(names(dir.path()), ["in"]);
}
