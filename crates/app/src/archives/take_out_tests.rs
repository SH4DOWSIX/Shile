//! Tests for taking items out of an archive, on the real disk (in temporary folders). One test,
//! since what's taken out is kept app-wide.

use shile_core::archive::Kind;

use super::*;

/// Holds one file, "in/a.txt" ("hello").
const ZIP: &[u8] = include_bytes!("test.zip");

fn unpacked(found: Found) -> Vec<PathBuf> {
    match found {
        Found::Packed(packed) => packed.unpack(&Tracker::new()).expect("unpacked"),
        Found::Already(paths) => panic!("taken out before: {paths:?}"),
    }
}

#[test]
fn items_are_taken_out_once_and_cleared_unless_changed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let zip = dir.path().join("pack.zip");
    std::fs::write(&zip, ZIP).expect("written");
    let base = dir.path().join("unpacked");
    let from = Inside {
        archive: zip.clone(),
        kind: Kind::Zip,
        inner: PathBuf::new(),
    };
    let file = [PathBuf::from(r"in\a.txt")];
    let folder = [PathBuf::from("in")];
    let find = |items: &[PathBuf], purpose| find_in(&base, &from, items, purpose).expect("found");

    // To open: read-only, and the same copy the second time.
    let opened = unpacked(find(&file, For::Opening));
    assert_eq!(opened.len(), 1);
    assert_eq!(std::fs::read(&opened[0]).expect("read"), b"hello");
    let readonly = |p: &Path| {
        std::fs::metadata(p)
            .expect("there")
            .permissions()
            .readonly()
    };
    assert!(readonly(&opened[0]));
    assert!(matches!(find(&file, For::Opening), Found::Already(p) if p == opened));

    // To carry: ordinary files, folders with what's in them.
    let carried = unpacked(find(&folder, For::Carrying));
    let inside = carried[0].join("a.txt");
    assert!(carried[0].ends_with("in") && !readonly(&inside));
    assert!(matches!(find(&folder, For::Carrying), Found::Already(p) if p == carried));

    // Written to by another program: theirs stays, and a fresh copy is unpacked.
    std::fs::write(&inside, "edited").expect("written");
    let again = unpacked(find(&folder, For::Carrying));
    assert_ne!(again, carried);
    assert_eq!(
        std::fs::read(again[0].join("a.txt")).expect("read"),
        b"hello"
    );

    // Stopped part-way: nothing is kept.
    let stopped = Tracker::new();
    stopped.cancel();
    let Found::Packed(packed) = find(&file, For::Carrying) else {
        panic!("never taken out");
    };
    assert_eq!(packed.unpack(&stopped), Err(Trouble::Stopped));

    // To look at: read-only, and gone with the preview.
    let at = Inside {
        inner: file[0].clone(),
        ..from.clone()
    };
    let (staging, seen) = to_look_at_in(&base, &at, &Tracker::new()).expect("taken out");
    assert!(readonly(&seen));
    assert_eq!(std::fs::read(&seen).expect("read"), b"hello");
    drop(staging);
    assert!(!seen.exists());
    let late = Tracker::until(std::time::Instant::now());
    assert!(matches!(
        to_look_at_in(&base, &at, &late),
        Err(Trouble::Stopped)
    ));

    // Another archive under the same name isn't mistaken for it.
    let later = SystemTime::now() + std::time::Duration::from_secs(60);
    std::fs::File::options()
        .write(true)
        .open(&zip)
        .and_then(|f| f.set_modified(later))
        .expect("dated");
    unpacked(find(&file, For::Opening));

    // Closing clears everything but what was changed.
    let shelf = SHELF.lock().take().expect("in use");
    TAKEN.lock().clear();
    shelf.close();
    assert!(!opened[0].exists() && !again[0].exists());
    assert_eq!(std::fs::read(&inside).expect("kept"), b"edited");
    assert!(zip.exists());
}
