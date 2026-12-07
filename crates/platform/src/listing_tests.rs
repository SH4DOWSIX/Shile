//! Real-disk tests for [`super::WindowsFs`], in a temporary folder that is deleted afterwards.

use std::collections::BTreeMap;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use shile_core::{Entry, EntryKind, Fs, FsError, RealFs};
use windows::Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW};
use windows::core::PCWSTR;

use super::*;

fn temp() -> tempfile::TempDir {
    tempfile::tempdir().expect("temp dir")
}

fn write(path: &Path, bytes: usize) {
    std::fs::write(path, vec![b'x'; bytes]).expect("write file");
}

fn by_name(entries: Vec<Entry>) -> BTreeMap<String, Entry> {
    entries.into_iter().map(|e| (e.name.clone(), e)).collect()
}

fn set_attributes(path: &Path, bits: u32) {
    let wide = long_path::wide(path);
    // SAFETY: `wide` is a null-terminated path that outlives the call.
    unsafe { SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(bits)) }
        .expect("set attributes");
}

/// A directory junction (works without admin rights, unlike symbolic links).
fn junction(link: &Path, target: &Path) {
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .expect("run mklink");
    assert!(status.status.success(), "mklink failed: {status:?}");
}

#[test]
fn lists_files_and_folders_with_their_details() {
    let dir = temp();
    write(&dir.path().join("a.txt"), 1234);
    write(&dir.path().join("empty.bin"), 0);
    std::fs::create_dir(dir.path().join("Sub folder")).expect("mkdir");

    let entries = by_name(WindowsFs.read_dir(dir.path()).expect("list"));
    assert_eq!(
        entries.keys().collect::<Vec<_>>(),
        ["Sub folder", "a.txt", "empty.bin"]
    );
    assert_eq!(entries["a.txt"].kind, EntryKind::File);
    assert_eq!(entries["a.txt"].size, 1234);
    assert_eq!(entries["empty.bin"].size, 0);
    assert_eq!(entries["Sub folder"].kind, EntryKind::Dir);
    assert_eq!(entries["Sub folder"].size, 0);

    // Dates are real and recent.
    let modified = entries["a.txt"].modified.expect("has a date");
    let age = SystemTime::now()
        .duration_since(modified)
        .unwrap_or(Duration::ZERO);
    assert!(age < Duration::from_secs(120), "{age:?}");
    let created = entries["a.txt"].created.expect("has a creation date");
    let age = SystemTime::now()
        .duration_since(created)
        .unwrap_or(Duration::ZERO);
    assert!(age < Duration::from_secs(120), "{age:?}");
}

#[test]
fn matches_the_standard_library_listing() {
    let dir = temp();
    for i in 0..50 {
        write(&dir.path().join(format!("file {i}.dat")), i * 10);
    }
    std::fs::create_dir(dir.path().join("folder")).expect("mkdir");
    let ours = by_name(WindowsFs.read_dir(dir.path()).expect("ours"));
    let std = by_name(RealFs.read_dir(dir.path()).expect("std"));
    assert_eq!(ours.len(), std.len());
    for (name, theirs) in std {
        let mine = &ours[&name];
        assert_eq!((mine.kind, mine.size), (theirs.kind, theirs.size), "{name}");
        assert_eq!(mine.attributes, theirs.attributes, "{name}");
    }
}

#[test]
fn reports_hidden_system_and_readonly() {
    let dir = temp();
    let file = dir.path().join("secret.txt");
    write(&file, 1);
    set_attributes(&file, attr::HIDDEN | attr::SYSTEM | attr::READONLY);
    let entries = by_name(WindowsFs.read_dir(dir.path()).expect("list"));
    let a = entries["secret.txt"].attributes;
    assert!(a.hidden && a.system && a.readonly, "{a:?}");
    // Let the temp folder be deleted.
    set_attributes(&file, 0x80);
}

#[test]
fn junctions_are_links_and_are_not_followed() {
    let dir = temp();
    let target = dir.path().join("target");
    std::fs::create_dir(&target).expect("mkdir");
    write(&target.join("inside.txt"), 5);
    junction(&dir.path().join("link"), &target);

    let entries = by_name(WindowsFs.read_dir(dir.path()).expect("list"));
    assert_eq!(entries["link"].kind, EntryKind::Link);
    assert!(entries["link"].opens_as_folder());
    assert!(entries["target"].opens_as_folder());
    assert_eq!(entries["target"].kind, EntryKind::Dir);
    let meta = WindowsFs.metadata(&dir.path().join("link")).expect("meta");
    assert_eq!(meta.kind, EntryKind::Link);
    assert_eq!(meta.name, "link");
}

#[test]
fn empty_missing_and_not_a_folder() {
    let dir = temp();
    let mut batches = 0;
    let mut count = |_: Vec<Entry>| {
        batches += 1;
        ControlFlow::Continue(())
    };
    assert_eq!(
        WindowsFs.read_dir_batched(dir.path(), 10, &mut count),
        Ok(())
    );
    assert_eq!(
        WindowsFs.read_dir_batched(&dir.path().join("nope"), 10, &mut count),
        Err(FsError::NotFound)
    );
    write(&dir.path().join("file.txt"), 1);
    assert_eq!(
        WindowsFs.read_dir_batched(&dir.path().join("file.txt"), 10, &mut count),
        Err(FsError::NotADirectory)
    );
    assert_eq!(batches, 0);
}

#[test]
fn batches_arrive_in_the_requested_size_and_can_stop() {
    let dir = temp();
    for i in 0..25 {
        write(&dir.path().join(format!("{i}.txt")), 1);
    }
    let mut sizes = Vec::new();
    WindowsFs
        .read_dir_batched(dir.path(), 10, &mut |b| {
            sizes.push(b.len());
            ControlFlow::Continue(())
        })
        .expect("list");
    assert_eq!(sizes, [10, 10, 5]);

    let mut seen = 0;
    WindowsFs
        .read_dir_batched(dir.path(), 10, &mut |b| {
            seen += b.len();
            ControlFlow::Break(())
        })
        .expect("list");
    assert_eq!(seen, 10);
}

#[test]
fn paths_longer_than_260_characters_work() {
    let dir = temp();
    let mut deep: PathBuf = dir.path().to_path_buf();
    while deep.as_os_str().len() < 320 {
        deep.push("a_rather_long_folder_name_for_testing");
    }
    std::fs::create_dir_all(&deep).expect("deep mkdir");
    write(&deep.join("deep.txt"), 7);
    let entries = by_name(WindowsFs.read_dir(&deep).expect("list deep"));
    assert_eq!(entries["deep.txt"].size, 7);
    assert_eq!(
        WindowsFs
            .metadata(&deep.join("deep.txt"))
            .expect("meta")
            .size,
        7
    );
}

#[test]
fn unicode_names_round_trip() {
    let dir = temp();
    let names = ["résumé.txt", "日本語.txt", "emoji 📁.txt", "ünïcödé"];
    for n in names {
        write(&dir.path().join(n), 1);
    }
    let entries = by_name(WindowsFs.read_dir(dir.path()).expect("list"));
    for n in names {
        assert!(entries.contains_key(n), "{n} missing: {:?}", entries.keys());
    }
}

/// A real file whose name isn't valid Unicode (a lone surrogate), beside its lookalike "a�": the
/// listing keeps the odd one's real name, and its path and details lead to it, not the lookalike.
/// Run on both readers, Shile's own and the plain `std` one.
#[test]
fn names_that_arent_unicode_are_never_their_lookalikes() {
    use std::os::windows::ffi::OsStringExt as _;
    let dir = temp();
    let odd = std::ffi::OsString::from_wide(&[u16::from(b'a'), 0xD800]);
    write(&dir.path().join(&odd), 1);
    write(&dir.path().join("a\u{FFFD}"), 2);
    let check = |fs: &dyn Fs| {
        let listed = fs.read_dir(dir.path()).expect("list");
        assert_eq!(listed.len(), 2);
        let odd_entry = listed
            .iter()
            .find(|e| !e.has_exact_name())
            .expect("the odd name is kept");
        assert_eq!(odd_entry.name, "a\u{FFFD}");
        assert_eq!(odd_entry.real_name(), odd.as_os_str());
        assert_eq!(odd_entry.size, 1);
        let path = odd_entry.path_in(dir.path());
        assert_eq!(std::fs::metadata(&path).map(|m| m.len()).ok(), Some(1));
        let meta = fs.metadata(&path).expect("details of the odd item");
        assert_eq!((meta.size, meta.real_name()), (1, odd.as_os_str().into()));
        let lookalike = fs
            .metadata(&dir.path().join("a\u{FFFD}"))
            .expect("lookalike");
        assert_eq!((lookalike.size, lookalike.has_exact_name()), (2, true));
    };
    check(&WindowsFs);
    check(&RealFs);
}

#[test]
fn metadata_of_files_folders_roots_and_missing_items() {
    let dir = temp();
    write(&dir.path().join("f.txt"), 3);
    let file = WindowsFs.metadata(&dir.path().join("f.txt")).expect("file");
    assert_eq!(
        (file.name.as_str(), file.kind, file.size),
        ("f.txt", EntryKind::File, 3)
    );

    // A trailing separator doesn't matter.
    let with_slash = format!("{}\\", dir.path().display());
    assert_eq!(
        WindowsFs
            .metadata(Path::new(&with_slash))
            .expect("dir")
            .kind,
        EntryKind::Dir
    );

    let root = dir.path().ancestors().last().expect("root");
    let root_entry = WindowsFs.metadata(root).expect("root");
    assert_eq!(root_entry.kind, EntryKind::Dir);

    assert_eq!(
        WindowsFs.metadata(&dir.path().join("missing")),
        Err(FsError::NotFound)
    );
    // Wildcards never match some other item.
    assert_eq!(
        WindowsFs.metadata(&dir.path().join("f*")),
        Err(FsError::NotFound)
    );
}

#[test]
fn file_times_convert_correctly() {
    // 2000-01-01 00:00:00 UTC is 946684800 s after 1970.
    let ticks: u64 = 116_444_736_000_000_000 + 946_684_800 * 10_000_000;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let t = system_time(ft).expect("time");
    assert_eq!(
        t.duration_since(UNIX_EPOCH).expect("after 1970"),
        Duration::from_secs(946_684_800)
    );
    assert_eq!(system_time(FILETIME::default()), None);
}

#[test]
fn cloud_placeholders_are_not_links() {
    let mut data = WIN32_FIND_DATAW::default();
    for (i, c) in "cloud.docx".encode_utf16().enumerate() {
        data.cFileName[i] = c;
    }
    data.dwFileAttributes = attr::REPARSE_POINT;
    data.dwReserved0 = 0x9000_001A; // IO_REPARSE_TAG_CLOUD_6 (OneDrive): no name-surrogate bit
    assert_eq!(
        entry_from_find_data(&data).map(|e| e.kind),
        Some(EntryKind::File)
    );
    data.dwReserved0 = 0xA000_000C; // IO_REPARSE_TAG_SYMLINK
    assert_eq!(
        entry_from_find_data(&data).map(|e| e.kind),
        Some(EntryKind::Link)
    );
}

/// Speed comparison on a big real folder (read only). Not part of the normal run:
/// `cargo test -p shile-platform --release -- --ignored --nocapture speed`.
#[test]
#[ignore = "timing measurement; run by hand"]
fn speed_against_the_standard_library() {
    let dir = Path::new(r"C:\Windows\System32");
    for round in 0..3 {
        let t = std::time::Instant::now();
        let ours = WindowsFs.read_dir(dir).expect("ours");
        let ours_ms = t.elapsed().as_secs_f64() * 1000.0;
        let t = std::time::Instant::now();
        let mut first_batch_ms = 0.0;
        WindowsFs
            .read_dir_batched(dir, 500, &mut |_| {
                first_batch_ms = t.elapsed().as_secs_f64() * 1000.0;
                ControlFlow::Break(())
            })
            .expect("first batch");
        let t = std::time::Instant::now();
        let std = RealFs.read_dir(dir).expect("std");
        let std_ms = t.elapsed().as_secs_f64() * 1000.0;
        println!(
            "round {round}: {} items: ours {ours_ms:.1} ms (first 500 in {first_batch_ms:.1} ms), \
             std {} items {std_ms:.1} ms",
            ours.len(),
            std.len()
        );
    }
}
