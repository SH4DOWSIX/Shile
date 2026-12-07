use super::*;
use crate::section_order::Step;
use crate::split::SplitLayout;

fn folder(path: &str) -> SavedTab {
    SavedTab {
        shows: Shows::Folder(path.into()),
        pinned: false,
    }
}

fn side(paths: &[&str]) -> SavedSide {
    SavedSide {
        tabs: paths.iter().map(|path| folder(path)).collect(),
        active: 0,
    }
}

/// The menu as the window showing `here` sees it: `*` marks its own, `+` one in another window.
fn names(session: &Session, here: WorkspaceId) -> Vec<String> {
    session
        .workspace_list(here)
        .into_iter()
        .map(|w| match (w.here, w.elsewhere) {
            (true, _) => format!("*{}", w.name),
            (false, true) => format!("+{}", w.name),
            (false, false) => w.name,
        })
        .collect()
}

/// The tabs of the workspace numbered `id`.
fn sides_of(session: &Session, id: WorkspaceId) -> Vec<SavedSide> {
    session
        .workspace(id)
        .map(|w| w.sides.clone())
        .unwrap_or_default()
}

/// A session in "Main" (number 1) showing `C:\a` and `C:\b`.
fn main_session() -> Session {
    let mut session = Session::default();
    session.set_side(MAIN, 0, side(&[r"C:\a", r"C:\b"]));
    session
}

const MAIN: WorkspaceId = 1;

/// A new workspace brought into the window showing `here`; returns its number.
fn add_here(session: &mut Session, here: WorkspaceId) -> WorkspaceId {
    let id = session.add_workspace();
    assert!(session.switch_workspace(here, id));
    id
}

/// A new workspace in a new window; returns its number.
fn add_window(session: &mut Session) -> WorkspaceId {
    let id = session.add_workspace();
    assert!(session.open_workspace(id));
    id
}

// ─── One workspace (as before workspaces existed)

#[test]
fn a_fresh_session_is_one_workspace_called_main_in_a_window() {
    let session = Session::default();
    assert_eq!(session.workspace_count(), 1);
    assert_eq!(names(&session, MAIN), ["*Main"]);
    assert_eq!(session.open_workspaces(), [MAIN]);
    assert_eq!(session.next_workspace(MAIN), None);
}

#[test]
fn a_session_from_before_workspaces_reads_as_main_with_its_tabs_and_window() {
    let json = r#"{"version":1,"window":{"x":10,"y":20,"width":900,"height":700},
        "sides":[{"tabs":[{"shows":{"folder":"C:\\a"}}],"active":0}]}"#;
    let session: Session = serde_json::from_str(json).unwrap();
    assert_eq!(session.version, VERSION);
    assert_eq!(names(&session, session.front), ["*Main"]);
    let main = &session.workspaces[0];
    assert!(main.open && main.named);
    assert_eq!(main.tab_count(), 1);
    assert_eq!(main.window.map(|w| w.area.width), Some(900.0));
}

#[test]
fn a_version_1_session_puts_the_one_in_use_back_in_its_place() {
    let json = r#"{"version":1,"workspace":"Photos","workspace_at":1,
        "sides":[{"tabs":[{"shows":{"folder":"E:\\photos"}}]}],
        "workspaces":[{"name":"Main","sides":[]},{"name":"Code","sides":[]}]}"#;
    let session: Session = serde_json::from_str(json).unwrap();
    let photos = session.workspaces[1].id;
    assert_eq!(names(&session, photos), ["Main", "*Photos", "Code"]);
    assert_eq!(session.open_workspaces(), [photos]);
    assert_eq!(session.front, photos);
    assert!(session.workspaces.iter().all(|w| w.named), "all were kept");
    let ids: std::collections::HashSet<_> = session.workspaces.iter().map(|w| w.id).collect();
    assert_eq!(ids.len(), 3, "each has its own number");
    let written = serde_json::to_value(&session).unwrap();
    for old_key in ["workspace_at", "workspace", "window", "sides", "split"] {
        assert!(
            written.get(old_key).is_none(),
            "{old_key} written: {written}"
        );
    }
}

#[test]
fn a_blank_or_damaged_name_reads_as_main() {
    let json = r#"{"version":2,"workspaces":[{"name":"   ","open":true},{"name":""},7]}"#;
    let session: Session = serde_json::from_str(json).unwrap();
    let here = session.front;
    assert_eq!(names(&session, here), ["*Main", "Main"]);
}

#[test]
fn a_session_with_no_window_shows_one() {
    let json = r#"{"version":2,"workspaces":[{"id":4,"name":"A"},{"id":4,"name":"B"}],"front":9}"#;
    let session: Session = serde_json::from_str(json).unwrap();
    assert_eq!(session.open_workspaces().len(), 1);
    assert_eq!(session.front, session.workspaces[0].id);
    assert_ne!(session.workspaces[0].id, session.workspaces[1].id);
}

#[test]
fn an_empty_list_reads_as_main() {
    let session: Session = serde_json::from_str(r#"{"version":2,"workspaces":[]}"#).unwrap();
    assert_eq!(names(&session, session.front), ["*Main"]);
}

#[test]
fn the_last_workspace_cant_be_deleted() {
    let mut session = main_session();
    assert_eq!(session.delete_workspace(0), None);
    assert_eq!(session.workspace_count(), 1);
}

#[test]
fn start_in_follows_the_setting_until_there_are_two_workspaces() {
    let mut session = main_session();
    for setting in StartIn::ALL {
        assert_eq!(session.start_in(setting), setting);
    }
    session.add_workspace();
    for setting in StartIn::ALL {
        assert_eq!(session.start_in(setting), StartIn::LastTabs);
    }
}

// ─── Adding and switching in one window

#[test]
fn a_new_workspace_comes_after_the_others_empty_and_unnamed() {
    let mut session = main_session();
    let two = add_here(&mut session, MAIN);
    assert_eq!(names(&session, two), ["Main", "*Workspace 2"]);
    let new = session.workspace(two).unwrap();
    assert!(new.sides.is_empty(), "a new workspace has no tabs yet");
    assert_eq!(new.split, SplitLayout::default());
    assert!(!new.named);
    let three = add_here(&mut session, two);
    assert_eq!(
        names(&session, three),
        ["Main", "Workspace 2", "*Workspace 3"]
    );
}

#[test]
fn switching_puts_the_tabs_away_and_brings_them_back_as_left() {
    let mut session = main_session();
    let mut split = SplitLayout::default();
    split.toggle();
    session.set_split(MAIN, split);
    session.set_side(MAIN, 1, side(&[r"D:\right"]));
    let two = add_here(&mut session, MAIN);
    session.set_side(two, 0, side(&[r"E:\photos"]));

    assert!(session.switch_workspace(two, MAIN));
    assert_eq!(names(&session, MAIN), ["*Main", "Workspace 2"]);
    assert_eq!(
        sides_of(&session, MAIN),
        vec![side(&[r"C:\a", r"C:\b"]), side(&[r"D:\right"])]
    );
    assert!(session.workspace(MAIN).unwrap().split.on, "Main was split");
    assert_eq!(session.workspace_list(MAIN)[0].tabs, 3);
    assert_eq!(sides_of(&session, two), vec![side(&[r"E:\photos"])]);
}

#[test]
fn the_window_keeps_its_place_through_a_switch() {
    let mut session = main_session();
    let placed = WindowPlacement {
        area: Area {
            x: 5.0,
            y: 6.0,
            width: 700.0,
            height: 500.0,
        },
        maximized: false,
    };
    session.set_window(MAIN, placed);
    let two = add_here(&mut session, MAIN);
    assert_eq!(session.workspace(two).unwrap().window, Some(placed));
    assert_eq!(session.front, two, "it's in the window that was in front");
}

#[test]
fn switching_to_itself_a_missing_one_or_one_in_another_window_does_nothing() {
    let mut session = main_session();
    let two = add_window(&mut session);
    let before = session.clone();
    assert!(!session.switch_workspace(MAIN, MAIN));
    assert!(!session.switch_workspace(MAIN, 99));
    assert!(
        !session.switch_workspace(MAIN, two),
        "another window shows it"
    );
    assert_eq!(session, before);
}

#[test]
fn next_goes_round_skipping_those_in_other_windows() {
    let mut session = main_session();
    let two = session.add_workspace();
    let three = session.add_workspace();
    assert_eq!(session.next_workspace(MAIN), Some(two));
    session.open_workspace(two);
    assert_eq!(session.next_workspace(MAIN), Some(three));
    assert_eq!(session.next_workspace(two), Some(three));
    session.switch_workspace(two, three);
    assert_eq!(session.next_workspace(three), Some(two));
    session.open_workspace(two);
    assert_eq!(
        session.next_workspace(three),
        None,
        "the others are all shown"
    );
}

#[test]
fn a_kept_second_side_doesnt_count_as_tabs_shown() {
    let mut session = main_session();
    session.set_side(MAIN, 1, side(&[r"D:\kept"]));
    assert_eq!(session.workspace_list(MAIN)[0].tabs, 2, "the split is off");
}

#[test]
fn workspaces_survive_saving_and_reading() {
    let mut session = main_session();
    let two = add_window(&mut session);
    session.set_side(two, 0, side(&[r"E:\photos"]));
    session.rename_workspace(1, "Photos");
    session.set_front(two);
    let json = serde_json::to_string(&session).unwrap();
    let read: Session = serde_json::from_str(&json).unwrap();
    assert_eq!(read, session);
    assert_eq!(names(&read, two), ["+Main", "*Photos"]);
    assert_eq!(
        read.open_workspaces(),
        [MAIN, two],
        "the front one opens last"
    );
}

// ─── Windows

#[test]
fn every_window_sees_its_own_and_the_others() {
    let mut session = main_session();
    let two = add_window(&mut session);
    let three = session.add_workspace();
    assert_eq!(
        names(&session, MAIN),
        ["*Main", "+Workspace 2", "Workspace 3"]
    );
    assert_eq!(
        names(&session, two),
        ["+Main", "*Workspace 2", "Workspace 3"]
    );
    assert!(!session.open_workspace(two), "already in a window");
    assert!(session.open_workspace(three));
    assert_eq!(
        session.open_workspaces(),
        [two, three, MAIN],
        "Main is in front"
    );
}

#[test]
fn closing_a_window_forgets_an_unnamed_workspace_and_keeps_a_named_one() {
    let mut session = main_session();
    let two = add_window(&mut session);
    let three = add_window(&mut session);
    session.rename_workspace(2, "Kept");
    session.set_front(two);

    session.window_closed(two, false);
    assert_eq!(session.workspace(two), None, "never named: forgotten");
    assert_ne!(session.front, two);
    session.window_closed(three, false);
    assert_eq!(names(&session, MAIN), ["*Main", "Kept"], "named: put away");
    assert!(!session.workspace(three).unwrap().open);
}

#[test]
fn the_last_window_to_close_comes_back() {
    let mut session = main_session();
    let two = add_window(&mut session);
    session.window_closed(MAIN, false);
    session.window_closed(two, true);
    assert_eq!(
        session.open_workspaces(),
        [two],
        "unnamed, but Shile quit with it"
    );
}

#[test]
fn the_only_workspace_is_never_forgotten() {
    let mut session = Session::default();
    session.workspaces[0].named = false;
    session.window_closed(MAIN, false);
    assert_eq!(session.workspace_count(), 1);
}

// ─── Renaming

#[test]
fn renaming_trims_ignores_blanks_and_numbers_repeats() {
    let mut session = main_session();
    let two = add_here(&mut session, MAIN);
    assert!(session.rename_workspace(0, "  Work  "));
    assert!(
        !session.rename_workspace(1, "   "),
        "a blank name changes nothing"
    );
    assert!(!session.workspace(two).unwrap().named);
    assert!(session.rename_workspace(1, "WORK"));
    assert!(session.workspace(two).unwrap().named);
    assert_eq!(names(&session, two), ["Work", "*WORK 2"]);
    assert!(
        !session.rename_workspace(0, "Work"),
        "its own name isn't taken"
    );
    assert!(!session.rename_workspace(9, "Nowhere"));
}

#[test]
fn keeping_the_offered_name_counts_as_naming() {
    let mut session = main_session();
    let two = add_window(&mut session);
    assert!(!session.rename_workspace(1, "Workspace 2"), "same name");
    assert!(session.workspace(two).unwrap().named);
}

#[test]
fn renaming_keeps_the_tabs() {
    let mut session = main_session();
    session.rename_workspace(0, "Code");
    assert_eq!(names(&session, MAIN), ["*Code"]);
    assert_eq!(sides_of(&session, MAIN), vec![side(&[r"C:\a", r"C:\b"])]);
}

#[test]
fn long_names_are_cut() {
    let mut session = main_session();
    session.rename_workspace(0, &"x".repeat(200));
    assert_eq!(
        session.workspace_name(MAIN).chars().count(),
        workspaces::MAX_NAME
    );
}

// ─── Deleting

#[test]
fn deleting_one_put_away_leaves_the_windows_alone() {
    let mut session = main_session();
    let two = session.add_workspace();
    let three = add_here(&mut session, MAIN);
    session.set_side(three, 0, side(&[r"F:\three"]));
    assert_eq!(
        session.delete_workspace(0),
        Some(Deleted {
            id: MAIN,
            was_open: false,
            replacement: None
        })
    );
    assert_eq!(names(&session, three), ["Workspace 2", "*Workspace 3"]);
    assert_eq!(sides_of(&session, three), vec![side(&[r"F:\three"])]);
    assert!(session.workspace(two).is_some());
}

#[test]
fn deleting_one_in_a_window_brings_in_the_next_one_put_away() {
    let mut session = main_session();
    let two = add_here(&mut session, MAIN);
    session.set_side(two, 0, side(&[r"E:\two"]));
    let three = add_here(&mut session, two);
    session.set_side(three, 0, side(&[r"F:\three"]));
    session.switch_workspace(three, two);

    let deleted = session.delete_workspace(1);
    assert_eq!(deleted.and_then(|d| d.replacement), Some(three));
    assert_eq!(names(&session, three), ["Main", "*Workspace 3"]);
    assert_eq!(session.front, three);

    let deleted = session.delete_workspace(1);
    assert_eq!(
        deleted.and_then(|d| d.replacement),
        Some(MAIN),
        "the one before"
    );
    assert_eq!(names(&session, MAIN), ["*Main"]);
    assert_eq!(sides_of(&session, MAIN), vec![side(&[r"C:\a", r"C:\b"])]);
}

#[test]
fn deleting_one_in_a_window_when_all_others_are_shown_closes_that_window() {
    let mut session = main_session();
    let two = add_window(&mut session);
    let deleted = session.delete_workspace(1);
    assert_eq!(
        deleted,
        Some(Deleted {
            id: two,
            was_open: true,
            replacement: None
        })
    );
    assert_eq!(session.open_workspaces(), [MAIN]);
}

// ─── Moving

#[test]
fn moving_keeps_each_window_on_its_workspace() {
    let mut session = main_session();
    let two = session.add_workspace();
    let three = add_here(&mut session, MAIN);
    assert_eq!(
        names(&session, three),
        ["Main", "Workspace 2", "*Workspace 3"]
    );
    assert!(session.move_workspace(2, Step::Up));
    assert_eq!(
        names(&session, three),
        ["Main", "*Workspace 3", "Workspace 2"]
    );
    assert!(session.move_workspace(0, Step::Down));
    assert_eq!(
        names(&session, three),
        ["*Workspace 3", "Main", "Workspace 2"]
    );
    assert!(!session.move_workspace(0, Step::Up));
    assert!(!session.move_workspace(2, Step::Down));
    assert_eq!(session.position_of(two), Some(2));
}
