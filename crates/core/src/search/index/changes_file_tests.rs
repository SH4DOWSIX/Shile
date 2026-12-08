//! Tests for the changes file: what's saved comes back the same, and only beside its own list.

use std::sync::atomic::AtomicBool;
use std::time::{Duration, UNIX_EPOCH};

use super::*;
use crate::changes::RawChange;
use crate::fake::FakeFs;
use crate::file_ops::{Action, Writer as _, quiet};
use crate::search::index::{BuildJob, ChangeBatch, build, store};

const COMPLETE: Option<Complete> = Some(Complete {
    mark: JournalMark {
        journal: 0x01dc_0000_1234_5678,
        position: 987_654_321,
    },
    last_read: UNIX_EPOCH,
});

fn read(fs: &FakeFs, at: u64) -> (Arc<NameIndex>, Fingerprint) {
    let job = BuildJob {
        root: r"C:\".into(),
        volume: 7,
        threads: 1,
        prepare_thread: &|| {},
        now: UNIX_EPOCH + Duration::from_secs(at),
    };
    let list = build(&job, fs, &AtomicBool::new(false), &mut |_| {}).expect("built");
    let id = Fingerprint::of(&store::encode(&list));
    (Arc::new(list), id)
}

/// A list with something gone, updated and added (a folder with contents, and one in a listed
/// folder).
fn changed() -> (LiveIndex, Fingerprint) {
    let fs = FakeFs::new();
    fs.add_file(r"C:\Docs\old.txt", 10)
        .add_file(r"C:\Docs\log.txt", 5)
        .add_file(r"C:\top.txt", 1);
    let (list, id) = read(&fs, 1_000);
    let mut live = LiveIndex::new(list);
    let done = fs.perform(
        &[Action::Delete {
            item: r"C:\Docs\old.txt".into(),
        }],
        &quiet(),
    );
    assert!(done.iter().all(Result::is_ok), "{done:?}");
    fs.add_file(r"C:\Docs\log.txt", 500)
        .add_file(r"C:\Docs\Café.txt", 3)
        .add_file(r"C:\New\Deep\日本語.txt", 4);
    let mut batch = ChangeBatch::default();
    batch.add([
        RawChange::Removed(r"Docs\old.txt".into()),
        RawChange::Modified(r"Docs\log.txt".into()),
        RawChange::Added(r"Docs\Café.txt".into()),
        RawChange::Added("New".into()),
    ]);
    live.apply(&batch, &fs, &AtomicBool::new(false));
    let kept = live.kept();
    assert_eq!(
        (kept.gone.len(), kept.updated.len(), kept.added.len()),
        (1, 1, 4)
    );
    (live, id)
}

/// `bytes` with everything before the closing fingerprint changed by `change` and the fingerprint
/// made to fit, so only the checks behind it can refuse it.
fn resealed(bytes: &[u8], change: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut body = bytes[..bytes.len() - Fingerprint::LEN].to_vec();
    change(&mut body);
    let seal = Fingerprint::of(&body);
    body.extend(seal.0);
    body
}

/// Where the three counts start.
const COUNTS: usize = 8 + 4 + Fingerprint::LEN + 3 * 8;
/// Where the items gone start.
const ITEMS: usize = COUNTS + 12;

#[test]
fn changes_come_back_exactly_as_saved() {
    let (live, id) = changed();
    let dir = tempfile::tempdir().expect("temp dir");
    let path = file_for(&dir.path().join("index").join("C.index"));
    assert!(path.ends_with(r"index\C.changes"));
    assert!(matches!(
        load(&path, live.list(), id),
        Err(LoadError::Missing)
    ));
    let bytes = encode(&live, id, COMPLETE).expect("encoded");
    for flush in [Flush::Wait, Flush::Later] {
        let saved = save(&bytes, &path, flush).expect("saved");
        assert_eq!(saved.bytes, bytes.len() as u64);
        assert_eq!(saved.fingerprint, Fingerprint::of(&bytes));
    }
    let (back, complete) = load(&path, live.list(), id).expect("loaded");
    assert_eq!(complete, COMPLETE);
    assert_eq!(back.kept(), live.kept());
    assert_eq!(encode(&back, id, COMPLETE).expect("encoded"), bytes);
    let left = std::fs::read_dir(path.parent().expect("folder")).expect("listed");
    assert_eq!(left.count(), 1, "no temporary file left behind");
}

#[test]
fn no_changes_round_trip_too() {
    let (live, id) = changed();
    let none = LiveIndex::new(live.list().clone());
    let bytes = encode(&none, id, COMPLETE).expect("encoded");
    let back = decode(&bytes, live.list(), id).expect("loaded");
    assert_eq!(back, (Changes::default(), COMPLETE));
    let unknown = encode(&none, id, None).expect("encoded");
    let back = decode(&unknown, live.list(), id).expect("loaded");
    assert_eq!(back, (Changes::default(), None));
}

#[test]
fn another_lists_changes_are_refused() {
    let (live, id) = changed();
    let bytes = encode(&live, id, COMPLETE).expect("encoded");
    // The same drive with the same items, read a second later.
    let fs = FakeFs::new();
    fs.add_file(r"C:\Docs\old.txt", 10)
        .add_file(r"C:\Docs\log.txt", 5)
        .add_file(r"C:\top.txt", 1);
    let (list, other) = read(&fs, 1_001);
    assert_ne!(id, other);
    assert!(matches!(
        decode(&bytes, &list, other),
        Err(LoadError::OtherList)
    ));
}

#[test]
fn another_version_or_another_file_is_refused() {
    let (live, id) = changed();
    let bytes = encode(&live, id, COMPLETE).expect("encoded");
    let newer = resealed(&bytes, |body| body[8] = 99);
    assert!(matches!(
        decode(&newer, live.list(), id),
        Err(LoadError::OtherVersion)
    ));
    for other in [&b""[..], b"{}", &store::encode(live.list())] {
        assert!(matches!(
            decode(other, live.list(), id),
            Err(LoadError::Damaged(_))
        ));
    }
}

#[test]
fn any_damaged_byte_or_wrong_length_is_refused() {
    let (live, id) = changed();
    let bytes = encode(&live, id, COMPLETE).expect("encoded");
    for at in 0..bytes.len() {
        let mut damaged = bytes.clone();
        damaged[at] ^= 0x01;
        assert!(decode(&damaged, live.list(), id).is_err(), "byte {at}");
        assert!(
            decode(&bytes[..at], live.list(), id).is_err(),
            "cut to {at}"
        );
    }
    let mut padded = bytes.clone();
    padded.push(0);
    assert!(decode(&padded, live.list(), id).is_err());
    let padded = resealed(&bytes, |body| body.push(0));
    assert!(matches!(
        decode(&padded, live.list(), id),
        Err(LoadError::Damaged(_))
    ));
}

/// Even a file whose fingerprints fit can't crash loading, searching or folding.
#[test]
fn no_nonsense_behind_a_fitting_fingerprint_can_crash_it() {
    let (live, id) = changed();
    let bytes = encode(&live, id, COMPLETE).expect("encoded");
    for at in COUNTS..bytes.len() - Fingerprint::LEN {
        for flip in [0x01, 0x80, 0xff] {
            let odd = resealed(&bytes, |body| body[at] ^= flip);
            let Ok((changes, _)) = decode(&odd, live.list(), id) else {
                continue;
            };
            let back = LiveIndex::with_changes(live.list().clone(), changes);
            for item in back.added() {
                assert!(item.path_in(back.root()).starts_with(r"C:\"));
            }
            let folded = back.fold(UNIX_EPOCH).expect("folded");
            store::decode(&store::encode(&folded)).expect("a sound list");
        }
    }
}

#[test]
fn unknown_items_and_flags_are_refused() {
    let (live, id) = changed();
    let bytes = encode(&live, id, COMPLETE).expect("encoded");
    let refused = |at: usize, new: &[u8]| {
        let odd = resealed(&bytes, |body| body[at..at + new.len()].copy_from_slice(new));
        matches!(decode(&odd, live.list(), id), Err(LoadError::Damaged(_)))
    };
    let past_the_end = (live.list().len() as u32).to_le_bytes();
    assert!(refused(COUNTS, &u32::MAX.to_le_bytes()), "a huge count");
    assert!(refused(COUNTS + 4, &u32::MAX.to_le_bytes()), "a huge count");
    assert!(refused(COUNTS + 8, &u32::MAX.to_le_bytes()), "a huge count");
    assert!(refused(ITEMS, &past_the_end), "gone");
    assert!(refused(ITEMS + 4, &past_the_end), "updated");
    assert!(refused(ITEMS + 8, &[0x80]), "flags");
    assert!(refused(ITEMS + 8, &[ItemFlags::DIR.bits()]), "kind");
}

#[test]
fn paths_that_lead_elsewhere_are_refused() {
    for path in [
        "",
        r"\Windows",
        r"\\server\share",
        r"D:\x",
        "D:",
        r"Docs\..\..\x",
        r"Docs\\x",
        r"Docs\",
        "Docs/x",
        "a.txt:stream",
        ".",
    ] {
        assert!(!is_below_root(path), "{path}");
    }
    for path in ["a", r"Docs\new.txt", r"..dots\...\日本語"] {
        assert!(is_below_root(path), "{path}");
    }
}

#[test]
fn an_added_item_whose_folder_isnt_kept_is_left_out() {
    let (live, _) = changed();
    let file = Facts::default();
    let folder = Facts {
        flags: ItemFlags::DIR,
        ..file
    };
    let mut changes = live.kept().clone();
    for (path, facts) in [
        (r"Nowhere\a", folder),
        (r"Nowhere\a\b.txt", file),
        (r"top.txt\in a file.txt", file),
    ] {
        changes
            .added
            .insert(path.to_lowercase(), Added::new(path, facts));
    }
    let back = LiveIndex::with_changes(live.list().clone(), changes);
    assert_eq!(back.kept(), live.kept());
}
