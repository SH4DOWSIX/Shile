use super::*;

fn loc(text: &str) -> Location {
    Location::parse(text, None).unwrap_or_default()
}

/// Windows' known folders as on a typical PC (Music is missing, as on some PCs).
fn windows(folder: KnownFolder) -> Option<Location> {
    let path = match folder {
        KnownFolder::Home => r"C:\Users\Sam",
        KnownFolder::Desktop => r"C:\Users\Sam\Desktop",
        KnownFolder::Documents => r"D:\Docs",
        KnownFolder::Downloads => r"C:\Users\Sam\Downloads",
        KnownFolder::Pictures => r"C:\Users\Sam\Pictures",
        KnownFolder::Music => return None,
        KnownFolder::Videos => r"C:\Users\Sam\Videos",
    };
    Some(loc(path))
}

fn name(folder: KnownFolder) -> String {
    format!("{folder:?}")
}

fn labels(favorites: &Favorites) -> Vec<String> {
    favorites
        .shown(&windows, name)
        .into_iter()
        .map(|shown| shown.label)
        .collect()
}

fn targets(favorites: &Favorites) -> Vec<Target> {
    favorites.list().iter().map(|f| f.target.clone()).collect()
}

#[test]
fn starts_with_the_known_folders_and_skips_unplaced_ones() {
    let favorites = Favorites::default();
    assert_eq!(favorites.list().len(), 7);
    assert_eq!(
        labels(&favorites),
        [
            "Home",
            "Desktop",
            "Documents",
            "Downloads",
            "Pictures",
            "Videos"
        ]
    );
    let shown = favorites.shown(&windows, name);
    assert_eq!(shown[2].location.to_string(), r"D:\Docs");
    assert_eq!(shown[2].known, Some(KnownFolder::Documents));
    // Videos is after the missing Music, so its index still counts Music.
    assert_eq!(shown[5].index, 6);
}

#[test]
fn adds_a_folder_once_at_the_end_or_a_position() {
    let mut favorites = Favorites::default();
    assert!(favorites.add(&loc(r"E:\Projects\Shile"), None, &windows));
    assert!(!favorites.add(&loc(r"e:\projects\SHILE"), Some(0), &windows));
    assert_eq!(labels(&favorites).last().map(String::as_str), Some("Shile"));
    assert!(favorites.add(&loc(r"E:\Photos"), Some(1), &windows));
    assert_eq!(labels(&favorites)[1], "Photos");
    assert!(favorites.add(&loc(r"\\nas\media"), Some(99), &windows));
    assert_eq!(
        labels(&favorites).last().map(String::as_str),
        Some(r"\\nas\media")
    );
    // A known folder is already there, under its own name.
    assert!(!favorites.add(&loc(r"d:\docs"), None, &windows));
    assert_eq!(favorites.position(&loc(r"D:\DOCS"), &windows), Some(3));
}

#[test]
fn a_removed_known_folder_comes_back_as_itself_when_added_by_path() {
    let mut favorites = Favorites::default();
    favorites.remove(3);
    assert!(favorites.add(&loc(r"C:\Users\Sam\Downloads"), None, &windows));
    assert_eq!(
        favorites.list().last().map(|f| &f.target),
        Some(&Target::Known(KnownFolder::Downloads))
    );
}

#[test]
fn toggles_a_folder_in_and_out() {
    let mut favorites = Favorites::default();
    let work = loc(r"D:\Work");
    assert!(favorites.toggle(&work, &windows));
    assert!(favorites.position(&work, &windows).is_some());
    assert!(!favorites.toggle(&work, &windows));
    assert_eq!(favorites.position(&work, &windows), None);
    // A known folder can be toggled out too.
    assert!(!favorites.toggle(&loc(r"C:\Users\Sam\Desktop"), &windows));
    assert!(!labels(&favorites).contains(&"Desktop".to_owned()));
}

#[test]
fn moves_like_dragging() {
    let mut favorites = Favorites::default();
    favorites.move_to(3, 0);
    assert_eq!(labels(&favorites)[..3], ["Downloads", "Home", "Desktop"]);
    favorites.move_to(0, 99);
    assert_eq!(
        labels(&favorites).last().map(String::as_str),
        Some("Downloads")
    );
    let before = favorites.clone();
    favorites.move_to(42, 0);
    assert_eq!(
        favorites, before,
        "a position that doesn't exist changes nothing"
    );
}

#[test]
fn renames_only_the_label() {
    let mut favorites = Favorites::default();
    favorites.rename(2, "  My papers ", "Documents");
    let shown = favorites.shown(&windows, name);
    assert_eq!(shown[2].label, "My papers");
    assert_eq!(shown[2].default_label, "Documents");
    assert_eq!(shown[2].location.to_string(), r"D:\Docs");
    // Back to the folder's own name: blank, or the same as the folder's name.
    favorites.rename(2, "   ", "Documents");
    assert_eq!(favorites.list()[2].label, None);
    favorites.rename(2, "x", "Documents");
    favorites.rename(2, "Documents", "Documents");
    assert_eq!(favorites.list()[2].label, None);
    favorites.rename(99, "nothing", "nothing");
}

#[test]
fn restores_removed_known_folders_in_their_usual_places() {
    let mut favorites = Favorites::default();
    assert!(!favorites.can_restore_known());
    favorites.add(&loc(r"E:\Work"), Some(0), &windows);
    favorites.move_to(4, 1); // Downloads right after Work
    favorites.remove(2); // Home
    favorites.remove(3); // Documents (Desktop moved up)
    favorites.remove(4); // Music
    assert!(favorites.can_restore_known());
    assert_eq!(
        targets(&favorites),
        [
            Target::Folder(r"E:\Work".into()),
            Target::Known(KnownFolder::Downloads),
            Target::Known(KnownFolder::Desktop),
            Target::Known(KnownFolder::Pictures),
            Target::Known(KnownFolder::Videos),
        ]
    );
    favorites.restore_known();
    assert!(!favorites.can_restore_known());
    assert_eq!(
        targets(&favorites),
        [
            Target::Folder(r"E:\Work".into()),
            // Home: no known folder usually comes before it, so before the first one.
            Target::Known(KnownFolder::Home),
            Target::Known(KnownFolder::Downloads),
            Target::Known(KnownFolder::Desktop),
            // Documents: after Desktop.
            Target::Known(KnownFolder::Documents),
            Target::Known(KnownFolder::Pictures),
            // Music: after Pictures.
            Target::Known(KnownFolder::Music),
            Target::Known(KnownFolder::Videos),
        ]
    );
}

#[test]
fn restores_into_an_empty_list() {
    let mut favorites = Favorites::from_list(Vec::new());
    favorites.restore_known();
    assert_eq!(favorites, Favorites::default());
}

#[test]
fn reads_and_writes_readable_json() {
    let mut favorites = Favorites::from_list(vec![Favorite::known(KnownFolder::Downloads)]);
    favorites.add(&loc(r"D:\Work"), None, &windows);
    favorites.rename(1, "Job", "Work");
    let json = serde_json::to_string(&favorites).unwrap_or_default();
    assert_eq!(
        json,
        r#"[{"known":"downloads"},{"folder":"D:\\Work","label":"Job"}]"#
    );
    let back: Favorites = serde_json::from_str(&json).unwrap_or_default();
    assert_eq!(back, favorites);
}

#[test]
fn reading_is_forgiving() {
    let read = |json: &str| serde_json::from_str::<Favorites>(json).unwrap_or_default();
    let favorites = read(
        r#"[{"known":"music"},{"known":"attic"},7,{"folder":"E:\\A","label":"A!"},{"label":"x"}]"#,
    );
    assert_eq!(
        targets(&favorites),
        [
            Target::Known(KnownFolder::Music),
            Target::Folder(r"E:\A".into())
        ]
    );
    assert_eq!(favorites.list()[1].label.as_deref(), Some("A!"));
    assert_eq!(read(r#""lots""#), Favorites::default());
    assert_eq!(read("[]"), Favorites::from_list(Vec::new()));
}

#[test]
fn one_taken_out_of_the_taskbar_menu_stays_a_favorite() {
    let read = |json: &str| serde_json::from_str::<Favorites>(json).unwrap_or_default();
    let mut favorites = read(r#"[{"known":"home"},{"folder":"E:\\A","off_taskbar":"maybe"}]"#);
    assert_eq!(favorites.list().len(), 2);
    assert!(!favorites.is_off_taskbar(1));
    favorites.keep_off_taskbar(1);
    let text = serde_json::to_string(&favorites).unwrap_or_default();
    assert_eq!(
        text,
        r#"[{"known":"home"},{"folder":"E:\\A","off_taskbar":true}]"#
    );
    assert_eq!(read(&text), favorites);
    // Added again, it's back in the menu.
    let folder = loc(r"E:\A");
    favorites.toggle(&folder, &windows);
    favorites.toggle(&folder, &windows);
    assert_eq!(favorites.list().len(), 2);
    assert!(!favorites.is_off_taskbar(1));
}

#[test]
fn a_path_that_isnt_a_folder_is_kept_but_not_shown() {
    let favorites = Favorites::from_list(vec![
        Favorite {
            target: Target::Folder("not a path".into()),
            label: None,
            off_taskbar: false,
        },
        Favorite::known(KnownFolder::Home),
    ]);
    let shown = favorites.shown(&windows, name);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].index, 1);
    assert_eq!(favorites.list().len(), 2);
}
