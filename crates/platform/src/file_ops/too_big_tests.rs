//! Deleting items too big for the Recycle Bin, against real Windows.
//!
//! Windows asks (its own window) whether to delete such an item for good, so these are
//! `#[ignore]`d and need someone, or a script, to answer. Set `SHILE_BIG_TEST_DRIVE` to a drive
//! whose Recycle Bin is **empty** (`F:\`), so nothing in it could be pushed out. The big files are
//! hollow (sparse): they claim a size but take no space. Run with
//! `cargo test -p shile-platform too_big_tests::yes -- --ignored --test-threads=1` (then `::no`).

use std::fs;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use shile_core::FsError;
use shile_core::file_ops::{Change, Outcome, Report, Request, plan, quiet, run};

use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WINDOW_STYLE,
};
use windows::core::w;

use super::ShellWriter;
use crate::WindowsFs;
use crate::window_frame::WindowId;

/// Each hollow file's size: one is more than the Bin's limit on a 1 TB drive (about 49 GB).
const BIG: u64 = 80 << 30;

/// A new throwaway folder on the drive named by `SHILE_BIG_TEST_DRIVE`.
fn sandbox() -> tempfile::TempDir {
    let drive = std::env::var("SHILE_BIG_TEST_DRIVE").expect("SHILE_BIG_TEST_DRIVE is set");
    tempfile::Builder::new()
        .prefix("shile-big-test-")
        .tempdir_in(drive)
        .unwrap_or_else(|e| panic!("{e}"))
}

fn hollow(path: &Path) {
    let file = fs::File::create(path).unwrap_or_else(|e| panic!("{e}"));
    let marked = Command::new("fsutil")
        .args(["sparse", "setflag"])
        .arg(path)
        .status();
    assert!(marked.is_ok_and(|s| s.success()), "fsutil");
    file.set_len(BIG).unwrap_or_else(|e| panic!("{e}"));
}

/// A folder too big for the Bin, with a subfolder.
fn too_big(root: &Path) -> PathBuf {
    let folder = root.join("too big");
    fs::create_dir_all(folder.join("sub")).unwrap_or_else(|e| panic!("{e}"));
    hollow(&folder.join("one.bin"));
    hollow(&folder.join("sub").join("two.bin"));
    folder
}

fn recycle(items: Vec<PathBuf>) -> Report {
    let plan = plan(&Request::Recycle { items }, &WindowsFs).unwrap_or_else(|e| panic!("{e}"));
    run(&plan, &WindowsFs, &ShellWriter::default(), &quiet())
}

#[test]
#[ignore = "Windows asks: answer Yes"]
fn yes_folder_is_deleted_for_good() {
    let dir = sandbox();
    let folder = too_big(dir.path());
    let report = recycle(vec![folder.clone()]);
    assert_eq!(report.outcomes, [Outcome::Done(folder.clone())]);
    assert!(!folder.exists());
    assert_eq!(report.record.changes, [Change::Deleted(folder)]);
    assert!(!report.record.can_undo());
}

#[test]
#[ignore = "Windows asks: answer Yes"]
fn yes_file_is_deleted_for_good() {
    let dir = sandbox();
    let file = dir.path().join("big.bin");
    hollow(&file);
    let report = recycle(vec![file.clone()]);
    assert_eq!(report.outcomes, [Outcome::Done(file.clone())]);
    assert!(!file.exists());
    assert_eq!(report.record.changes, [Change::Deleted(file)]);
    assert!(!report.record.can_undo());
}

#[test]
#[ignore = "Windows asks: answer Yes"]
fn yes_with_a_file_in_use_is_partly_deleted() {
    let dir = sandbox();
    let folder = too_big(dir.path());
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(folder.join("sub").join("two.bin"))
        .unwrap_or_else(|e| panic!("{e}"));
    let report = recycle(vec![folder.clone()]);
    drop(held);
    assert_eq!(
        report.outcomes,
        [Outcome::Failed {
            error: FsError::PartlyDeleted(Box::new(FsError::InUse)),
            leftover: Some(folder.clone()),
        }]
    );
    assert!(!folder.join("one.bin").exists());
    assert!(folder.join("sub").join("two.bin").exists());
}

#[test]
#[ignore = "Windows asks: answer No"]
fn no_leaves_the_folder_untouched() {
    let dir = sandbox();
    let folder = too_big(dir.path());
    let report = recycle(vec![folder.clone()]);
    assert_eq!(report.outcomes, [Outcome::NotStarted]);
    assert!(folder.join("one.bin").exists());
    assert!(folder.join("sub").join("two.bin").exists());
    assert!(report.record.changes.is_empty());
}

/// The window that asked for the delete closed before Windows could ask (Shile keeps running in
/// the background). Windows must ask all the same: nothing goes for good without a yes (S1).
#[test]
#[ignore = "Windows asks: answer No"]
fn no_when_the_window_has_gone_leaves_the_file() {
    let dir = sandbox();
    let file = dir.path().join("big.bin");
    hollow(&file);
    // SAFETY: a plain hidden window of Windows' own class, made and destroyed on this thread.
    let gone = unsafe {
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!(""),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        DestroyWindow(window).unwrap_or_else(|e| panic!("{e}"));
        WindowId(window.0 as isize)
    };
    let items = vec![file.clone()];
    let plan = plan(&Request::Recycle { items }, &WindowsFs).unwrap_or_else(|e| panic!("{e}"));
    let writer = ShellWriter { owner: Some(gone) };
    let report = run(&plan, &WindowsFs, &writer, &quiet());
    assert!(file.exists(), "{:?}", report.outcomes);
    assert_eq!(report.outcomes, [Outcome::NotStarted]);
}
