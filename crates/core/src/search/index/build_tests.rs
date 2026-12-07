use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt as _;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, UNIX_EPOCH};

use super::*;
use crate::entry::Attributes;
use crate::fake::FakeFs;
use crate::visibility::Visibility;

fn no_prep() {}

fn job(root: &str, threads: usize) -> BuildJob<'static> {
    BuildJob {
        root: root.into(),
        volume: 0x1234_abcd,
        threads,
        prepare_thread: &no_prep,
        now: UNIX_EPOCH + Duration::from_secs(1_800_000_000),
    }
}

fn build_on(fs: &FakeFs, root: &str, threads: usize) -> Result<NameIndex, BuildError> {
    build(
        &job(root, threads),
        fs,
        &AtomicBool::new(false),
        &mut |_| {},
    )
}

/// Every item's full path, sorted.
fn paths(index: &NameIndex) -> Vec<String> {
    let mut all: Vec<String> = (0..index.len() as ItemId)
        .map(|id| index.path_of(id).to_string_lossy().into_owned())
        .collect();
    all.sort();
    all
}

/// The item at `path`.
fn find(index: &NameIndex, path: &str) -> ItemId {
    (0..index.len() as ItemId)
        .find(|&id| index.path_of(id) == Path::new(path))
        .unwrap_or_else(|| panic!("{path} not in the index"))
}

fn sample() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\docs\report.pdf", 10)
        .add_file(r"C:\docs\work\notes.txt", 5)
        .add_file(r"C:\docs\work\deep\notes.txt", 7)
        .add_dir(r"C:\empty")
        .add_file(r"C:\top.txt", 1);
    fs
}

#[test]
fn every_item_at_every_depth_with_its_path() {
    let index = build_on(&sample(), r"C:\", 4).expect("built");
    assert_eq!(
        paths(&index),
        [
            r"C:\docs",
            r"C:\docs\report.pdf",
            r"C:\docs\work",
            r"C:\docs\work\deep",
            r"C:\docs\work\deep\notes.txt",
            r"C:\docs\work\notes.txt",
            r"C:\empty",
            r"C:\top.txt",
        ]
    );
    assert_eq!(index.root(), Path::new(r"C:\"));
    assert_eq!(index.volume(), 0x1234_abcd);
    assert_eq!(
        index.built_at(),
        UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    );
}

#[test]
fn a_name_used_many_times_is_kept_once() {
    let index = build_on(&sample(), r"C:\", 2).expect("built");
    assert_eq!(index.len(), 8);
    // "notes.txt" twice, every other name once.
    assert_eq!(index.names().len(), 7);
}

#[test]
fn folders_come_before_what_is_inside_them() {
    let index = build_on(&sample(), r"C:\", 8).expect("built");
    for id in 0..index.len() as ItemId {
        if let Some(parent) = index.parent(id) {
            assert!(parent < id);
            assert!(index.flags(parent).contains(ItemFlags::DIR));
        }
    }
}

#[test]
fn one_thread_and_many_find_the_same() {
    let fs = FakeFs::new();
    for a in 0..6 {
        for b in 0..6 {
            fs.add_file(format!(r"C:\a{a}\b{b}\file{a}{b}.txt"), 1);
        }
    }
    let one = build_on(&fs, r"C:\", 1).expect("built");
    let many = build_on(&fs, r"C:\", 8).expect("built");
    assert_eq!(paths(&one), paths(&many));
    assert_eq!(one.len(), 6 + 36 + 36);
}

#[test]
fn sizes_dates_and_kinds_are_kept() {
    let fs = FakeFs::new();
    let mut file = Entry::file("photo.jpg", 4096);
    file.modified = Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000));
    fs.add_entry(r"C:\pics", file).add_dir(r"C:\pics\trip");
    let index = build_on(&fs, r"C:\", 2).expect("built");
    let photo = index.entry(find(&index, r"C:\pics\photo.jpg"));
    assert_eq!(photo.kind, EntryKind::File);
    assert_eq!(photo.size, 4096);
    assert_eq!(
        photo.modified,
        Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000))
    );
    let trip = index.entry(find(&index, r"C:\pics\trip"));
    assert_eq!(trip.kind, EntryKind::Dir);
    assert!(trip.attributes.directory);
    assert_eq!(trip.modified, None);
    assert_eq!(
        index.folder_of(find(&index, r"C:\pics\photo.jpg")),
        Path::new(r"C:\pics")
    );
}

#[test]
fn links_are_kept_by_name_but_never_followed() {
    let fs = sample();
    let mut link = Entry::dir("shortcut to docs");
    link.kind = EntryKind::Link;
    fs.add_entry(r"C:\", link);
    // Whatever the link's own listing would hold is never read.
    fs.add_file(r"C:\shortcut to docs\inside.txt", 1);
    let index = build_on(&fs, r"C:\", 2).expect("built");
    let id = find(&index, r"C:\shortcut to docs");
    assert!(index.flags(id).contains(ItemFlags::LINK));
    assert!(index.flags(id).contains(ItemFlags::LINK_TO_DIR));
    assert!(index.entry(id).opens_as_folder());
    assert!(!paths(&index).iter().any(|p| p.ends_with("inside.txt")));
}

#[test]
fn cloud_folders_never_opened_are_kept_by_name_and_not_asked_for() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\cloud\unlisted\inside.txt", 1);
    let mut unlisted = Entry::dir("unlisted");
    unlisted.attributes.online_only = true;
    fs.add_entry(r"C:\cloud", unlisted);
    let index = build_on(&fs, r"C:\", 2).expect("built");
    let found = paths(&index);
    assert!(found.iter().any(|p| p.ends_with("unlisted")), "{found:?}");
    assert!(!found.iter().any(|p| p.ends_with("inside.txt")));
}

fn with_attributes(mut entry: Entry, hidden: bool, system: bool) -> Entry {
    entry.attributes = Attributes {
        hidden,
        system,
        ..entry.attributes
    };
    entry
}

#[test]
fn hidden_folders_hide_their_contents_as_the_walk_does() {
    let fs = FakeFs::new();
    fs.add_entry(r"C:\", with_attributes(Entry::dir("AppData"), true, false))
        .add_file(r"C:\AppData\cache\a.tmp", 1)
        .add_entry(r"C:\", with_attributes(Entry::dir("$Sys"), true, true))
        .add_file(r"C:\$Sys\b.bin", 1)
        .add_entry(
            r"C:\",
            with_attributes(Entry::file("note.txt", 1), false, true),
        )
        .add_file(r"C:\plain.txt", 1);
    let index = build_on(&fs, r"C:\", 2).expect("built");
    let shown = |visibility: Visibility| {
        let mut shown: Vec<String> = (0..index.len() as ItemId)
            .filter(|&id| index.shows(id, &visibility))
            .map(|id| index.path_of(id).to_string_lossy().into_owned())
            .collect();
        shown.sort();
        shown
    };
    // System-only items always show, as in folder views.
    assert_eq!(
        shown(Visibility::default()),
        [r"C:\note.txt", r"C:\plain.txt"]
    );
    let hidden = Visibility {
        hidden: true,
        ..Visibility::default()
    };
    assert_eq!(
        shown(hidden),
        [
            r"C:\AppData",
            r"C:\AppData\cache",
            r"C:\AppData\cache\a.tmp",
            r"C:\note.txt",
            r"C:\plain.txt"
        ]
    );
    let protected_only = Visibility {
        protected: true,
        ..Visibility::default()
    };
    assert_eq!(
        shown(protected_only),
        [
            r"C:\$Sys",
            r"C:\$Sys\b.bin",
            r"C:\note.txt",
            r"C:\plain.txt"
        ]
    );
    let everything = Visibility {
        hidden: true,
        protected: true,
        ..Visibility::default()
    };
    assert_eq!(shown(everything).len(), index.len());
}

#[test]
fn a_protected_folder_inside_a_hidden_one_needs_both_switches() {
    let fs = FakeFs::new();
    fs.add_entry(r"C:\", with_attributes(Entry::dir("h"), true, false))
        .add_entry(r"C:\h", with_attributes(Entry::dir("p"), true, true))
        .add_file(r"C:\h\p\deep.txt", 1);
    let index = build_on(&fs, r"C:\", 1).expect("built");
    let deep = find(&index, r"C:\h\p\deep.txt");
    let only = |hidden, protected| Visibility {
        hidden,
        protected,
        ..Visibility::default()
    };
    assert!(!index.shows(deep, &only(true, false)));
    assert!(!index.shows(deep, &only(false, true)));
    assert!(index.shows(deep, &only(true, true)));
}

#[test]
fn an_unreadable_folder_is_counted_and_skipped() {
    let fs = sample();
    fs.fail(r"C:\docs\work", FsError::AccessDenied);
    let index = build_on(&fs, r"C:\", 3).expect("built");
    assert_eq!(index.unreadable(), 1);
    // The folder itself is kept; what's inside it isn't known.
    assert!(paths(&index).contains(&r"C:\docs\work".to_owned()));
    assert!(!paths(&index).iter().any(|p| p.contains("notes")));
}

#[test]
fn an_unreadable_drive_fails() {
    let fs = sample();
    fs.fail(r"C:\", FsError::AccessDenied);
    assert_eq!(
        build_on(&fs, r"C:\", 2),
        Err(BuildError::Unreadable(FsError::AccessDenied))
    );
}

#[test]
fn windows_bookkeeping_folders_are_kept_by_name_only() {
    let fs = sample();
    fs.add_file(r"C:\System Volume Information\tracking.log", 1)
        .add_file(r"C:\$RECYCLE.BIN\S-1-5\$Iabc.txt", 1)
        .add_file(r"C:\Windows\WinSxS\amd64_thing\notepad.exe", 1)
        .add_file(r"C:\Windows\notepad.exe", 1)
        .add_file(r"C:\docs\WinSxS\kept.txt", 1);
    let index = build_on(&fs, r"C:\", 2).expect("built");
    let all = paths(&index);
    for kept in [
        r"C:\System Volume Information",
        r"C:\$RECYCLE.BIN",
        r"C:\Windows\WinSxS",
        r"C:\Windows\notepad.exe",
        // Only the listed folders, not others with the same name.
        r"C:\docs\WinSxS\kept.txt",
    ] {
        assert!(all.contains(&kept.to_owned()), "{kept} missing");
    }
    for skipped in ["tracking.log", "$Iabc.txt", "amd64_thing"] {
        assert!(!all.iter().any(|p| p.contains(skipped)), "{skipped} read");
    }
}

#[test]
fn a_name_that_is_not_unicode_is_left_out_with_its_contents() {
    let fs = sample();
    let odd = OsString::from_wide(&[0x0062, 0xd800]);
    fs.add_entry(r"C:\docs", Entry::dir("").with_os_name(odd.clone()));
    fs.add_file(Path::new(r"C:\docs").join(&odd).join("inside.txt"), 1);
    let index = build_on(&fs, r"C:\", 2).expect("built");
    assert_eq!(index.len(), 8);
    assert!(!paths(&index).iter().any(|p| p.contains("inside")));
}

#[test]
fn stopping_ends_the_build() {
    let fs = sample();
    fs.delay(r"C:\docs", Duration::from_millis(300));
    let stop = AtomicBool::new(true);
    let result = build(&job(r"C:\", 2), &fs, &stop, &mut |_| {});
    assert_eq!(result, Err(BuildError::Stopped));
}

#[test]
fn the_last_progress_has_the_totals() {
    let fs = sample();
    fs.fail(r"C:\empty", FsError::AccessDenied);
    let mut last = Progress::default();
    let index = build(&job(r"C:\", 2), &fs, &AtomicBool::new(false), &mut |p| {
        last = p;
    })
    .expect("built");
    assert_eq!(
        last,
        Progress {
            folders: 4,
            items: index.len() as u64,
            unreadable: 1,
        }
    );
}

#[test]
fn each_reading_thread_is_prepared() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let prepared = AtomicUsize::new(0);
    let prepare = || {
        prepared.fetch_add(1, Ordering::Relaxed);
    };
    let job = BuildJob {
        prepare_thread: &prepare,
        ..job(r"C:\", 3)
    };
    assert!(build(&job, &sample(), &AtomicBool::new(false), &mut |_| {}).is_ok());
    assert_eq!(prepared.load(Ordering::Relaxed), 3);
}

/// A file system whose listing of one folder panics.
struct Panicky {
    fs: FakeFs,
    panics_at: &'static str,
}

impl Fs for Panicky {
    fn read_dir(&self, dir: &Path) -> Result<Vec<Entry>, FsError> {
        assert!(dir != Path::new(self.panics_at), "listing went wrong");
        self.fs.read_dir(dir)
    }

    fn metadata(&self, path: &Path) -> Result<Entry, FsError> {
        self.fs.metadata(path)
    }

    fn download_note(&self, path: &Path) -> Result<Option<Vec<u8>>, FsError> {
        self.fs.download_note(path)
    }
}

#[test]
fn a_listing_that_panics_counts_as_unreadable_and_the_build_ends() {
    let fs = Panicky {
        fs: sample(),
        panics_at: r"C:\docs\work",
    };
    let index = build(&job(r"C:\", 3), &fs, &AtomicBool::new(false), &mut |_| {}).expect("built");
    assert_eq!(index.unreadable(), 1);
    assert!(paths(&index).contains(&r"C:\docs\report.pdf".to_owned()));
}
