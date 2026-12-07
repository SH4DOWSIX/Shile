//! Tests for the tray: gathering, what each button takes along, and (on the fake disk) what's left
//! in it once the items were really moved or recycled.

use super::*;
use crate::fake::FakeFs;
use crate::file_ops::{Choice, Record, Request, merge, plan, quiet, run};
use crate::fs::Fs as _;

fn p(path: &str) -> &Path {
    Path::new(path)
}

fn tray(paths: &[&str]) -> Tray {
    let mut tray = Tray::default();
    tray.add(paths.iter().filter_map(|path| Item::new(p(path), false)));
    tray
}

fn held(tray: &Tray) -> Vec<&str> {
    tray.items().iter().map(|item| item.path.as_str()).collect()
}

fn texts(paths: Vec<PathBuf>) -> Vec<String> {
    paths.iter().map(|p| p.display().to_string()).collect()
}

fn moved(from: &str, to: &str) -> Change {
    Change::Moved {
        from: from.into(),
        to: to.into(),
    }
}

fn disk() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\docs\a.txt", 1)
        .add_file(r"C:\pics\b.jpg", 2)
        .add_file(r"C:\pics\trip\c.jpg", 3)
        .add_file(r"C:\pics\trip\d.jpg", 4)
        .add_dir(r"C:\dest");
    fs
}

/// Moves the tray into `C:\dest` as the app does, answering clashes with `choice`.
fn move_to_dest(tray: &mut Tray, fs: &FakeFs, choice: Choice) -> Record {
    let dest = p(r"C:\dest");
    let gathered = tray.paths();
    let request = Request::Move {
        sources: tray.for_moving(dest),
        dest: dest.into(),
    };
    let mut plan = plan(&request, fs).unwrap();
    plan.choose_rest(choice);
    if plan.has_merges() {
        merge(&mut plan, fs);
        plan.choose_rest(Choice::Skip);
    }
    let record = run(&plan, fs, fs, &quiet()).record;
    tray.follow(&record.changes);
    tray.after_move(&gathered, dest, &record.changes);
    record
}

#[test]
fn each_item_is_gathered_once_and_can_be_taken_out() {
    let mut tray = tray(&[r"C:\a.txt", r"C:\b.txt", r"c:\A.TXT"]);
    assert_eq!(held(&tray), [r"C:\a.txt", r"C:\b.txt"]);
    assert!(tray.contains(p(r"C:\B.txt")));
    tray.take_out([p(r"C:\A.txt")]);
    assert_eq!(held(&tray), [r"C:\b.txt"]);
    assert!(!tray.contains(p(r"C:\a.txt")));
    tray.clear();
    assert!(tray.is_empty() && !tray.contains(p(r"C:\b.txt")));
}

#[test]
fn a_full_tray_says_how_many_had_no_room() {
    let mut tray = Tray::default();
    let many = (0..MAX_ITEMS + 3).map(|n| Item {
        path: format!(r"C:\{n}"),
        folder: false,
    });
    assert_eq!(tray.add(many), 3);
    assert_eq!(tray.items().len(), MAX_ITEMS);
}

#[test]
fn items_already_there_are_left_out_and_those_inside_others_go_with_them() {
    let tray = tray(&[
        r"C:\pics",
        r"C:\pics\b.jpg",
        r"C:\pics 2\x",
        r"C:\Dest\here",
    ]);
    let dest = p(r"c:\dest");
    assert_eq!(
        texts(tray.for_copying(dest)),
        [r"C:\pics", r"C:\pics\b.jpg", r"C:\pics 2\x"]
    );
    assert_eq!(texts(tray.for_moving(dest)), [r"C:\pics", r"C:\pics 2\x"]);
    assert_eq!(
        texts(tray.for_recycling()),
        [r"C:\pics", r"C:\pics 2\x", r"C:\Dest\here"]
    );
    // The folder stays where it is, so what's in it is moved out of it.
    assert_eq!(texts(tray.for_moving(p(r"C:\")))[0], r"C:\pics\b.jpg");
}

#[test]
fn renamed_and_moved_items_stay_and_removed_ones_leave() {
    let mut tray = tray(&[r"C:\pics\trip\c.jpg", r"C:\a", r"C:\b", r"C:\bin\x"]);
    tray.follow(&[
        moved(r"C:\Pics", r"D:\Photos"),
        // Two names that swapped places.
        moved(r"C:\a", r"C:\b"),
        moved(r"C:\b", r"C:\a"),
        Change::RecycledUnfound(r"C:\bin".into()),
        Change::Created(r"C:\new".into()),
    ]);
    assert_eq!(held(&tray), [r"D:\Photos\trip\c.jpg", r"C:\b", r"C:\a"]);
    tray.follow(&[Change::Deleted(r"C:\A".into())]);
    assert_eq!(held(&tray), [r"D:\Photos\trip\c.jpg", r"C:\b"]);
}

#[test]
fn a_move_empties_the_tray_and_undo_puts_the_files_back() {
    let fs = disk();
    fs.add_file(r"C:\dest\already.txt", 5);
    let mut tray = tray(&[
        r"C:\docs\a.txt",
        r"C:\pics\trip",
        r"C:\pics\trip\c.jpg",
        r"C:\dest\already.txt",
    ]);
    let record = move_to_dest(&mut tray, &fs, Choice::Skip);
    assert!(tray.is_empty(), "{:?}", held(&tray));
    for there in [r"C:\dest\a.txt", r"C:\dest\trip\c.jpg"] {
        assert!(fs.metadata(p(there)).is_ok(), "{there}");
    }
    assert!(fs.metadata(p(r"C:\docs\a.txt")).is_err());
    run(&record.undo_plan(), &fs, &fs, &quiet());
    for back in [r"C:\docs\a.txt", r"C:\pics\trip\c.jpg"] {
        assert!(fs.metadata(p(back)).is_ok(), "{back}");
    }
}

#[test]
fn drives_and_what_is_in_the_recycle_bin_cant_be_gathered() {
    assert!(Item::new(p(r"C:\a"), true).is_some());
    for path in [
        "D:\\",
        "a.txt",
        "",
        r"C:\$Recycle.Bin\S-1-5-21-1\$RABC123.txt",
    ] {
        assert_eq!(Item::new(p(path), false), None, "{path}");
    }
}

#[test]
fn what_was_skipped_or_is_missing_stays_in_the_tray() {
    let fs = disk();
    fs.add_file(r"C:\dest\a.txt", 99);
    let mut tray = tray(&[r"C:\docs\a.txt", r"C:\pics\b.jpg", r"C:\gone.txt"]);
    move_to_dest(&mut tray, &fs, Choice::Skip);
    assert_eq!(held(&tray), [r"C:\docs\a.txt", r"C:\gone.txt"]);
    // Nothing was replaced.
    assert_eq!(fs.metadata(p(r"C:\dest\a.txt")).unwrap().size, 99);
    assert_eq!(fs.metadata(p(r"C:\docs\a.txt")).unwrap().size, 1);
}

#[test]
fn a_replaced_name_leaves_the_tray_like_any_moved_item() {
    let fs = disk();
    fs.add_file(r"C:\dest\a.txt", 99);
    let mut tray = tray(&[r"C:\docs\a.txt"]);
    move_to_dest(&mut tray, &fs, Choice::Replace);
    assert!(tray.is_empty());
    assert_eq!(fs.metadata(p(r"C:\dest\a.txt")).unwrap().size, 1);
}

#[test]
fn a_merged_folder_leaves_the_tray_only_if_all_of_it_went() {
    let fs = disk();
    fs.add_dir(r"C:\dest\trip");
    let mut all = tray(&[r"C:\pics\trip", r"C:\pics\trip\c.jpg"]);
    move_to_dest(&mut all, &fs, Choice::Merge);
    assert!(all.is_empty(), "{:?}", held(&all));

    let fs = disk();
    fs.add_file(r"C:\dest\trip\d.jpg", 99);
    let mut part = tray(&[r"C:\pics\trip"]);
    move_to_dest(&mut part, &fs, Choice::Merge);
    assert_eq!(held(&part), [r"C:\pics\trip"]);
    assert!(fs.metadata(p(r"C:\pics\trip\d.jpg")).is_ok());
}

#[test]
fn recycling_empties_the_tray_of_what_went() {
    let fs = disk();
    let mut tray = tray(&[r"C:\pics\trip", r"C:\pics\trip\c.jpg", r"C:\gone.txt"]);
    let request = Request::Recycle {
        items: tray.for_recycling(),
    };
    let plan = plan(&request, &fs).unwrap();
    let changes = run(&plan, &fs, &fs, &quiet()).record.changes;
    assert!(
        changes
            .iter()
            .all(|change| matches!(change, Change::Recycled { .. }))
    );
    tray.follow(&changes);
    assert_eq!(held(&tray), [r"C:\gone.txt"]);
}

#[test]
fn the_file_reads_back_and_bad_items_are_dropped_alone() {
    let tray = tray(&[r"C:\a.txt", r"C:\b"]);
    let json = serde_json::to_string(&tray).unwrap();
    assert_eq!(serde_json::from_str::<Tray>(&json).unwrap(), tray);
    let read: Tray = serde_json::from_str(
        r#"{"version":1,"later":true,"items":[
            {"path":"C:\\a","folder":true},{"path":5},{"path":""},{"path":"b.txt"},{"path":"c:\\A"}]}"#,
    )
    .unwrap();
    assert_eq!(held(&read), [r"C:\a"]);
    assert!(read.items()[0].folder);
    assert!(serde_json::to_string(&read).unwrap().contains("later"));
}
