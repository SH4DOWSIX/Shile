use super::*;
use crate::navigation::Location;
use crate::split::{Orientation, SplitLayout};

fn location(path: &str) -> Location {
    match Location::parse_with(path, None, &|_| None) {
        Ok(location) => location,
        Err(e) => panic!("{path}: {e:?}"),
    }
}

fn folder(path: &str, pinned: bool) -> SavedTab {
    SavedTab {
        shows: Shows::Folder(path.into()),
        pinned,
    }
}

fn settings(pinned: bool) -> SavedTab {
    SavedTab {
        shows: Shows::Settings,
        pinned,
    }
}

fn home_page(pinned: bool) -> SavedTab {
    SavedTab {
        shows: Shows::Home,
        pinned,
    }
}

fn side(tabs: Vec<SavedTab>, active: usize) -> SavedSide {
    SavedSide { tabs, active }
}

/// The plan's tabs as text, for easy comparison: `"C:\x"`, `"home"`, `"settings"`, pinned ones
/// with `*`.
fn shown(plan: &StartPlan) -> Vec<String> {
    plan.tabs
        .iter()
        .map(|(tab, pinned)| {
            let name = match tab {
                StartTab::Home => "home".into(),
                StartTab::RecycleBin => "bin".into(),
                StartTab::Tagged(tag) => format!("{tag:?}"),
                StartTab::Folder(location) => location.to_string(),
                StartTab::Settings => "settings".into(),
            };
            if *pinned { format!("*{name}") } else { name }
        })
        .collect()
}

fn home() -> Location {
    location(r"C:\Users\me")
}

// ─── Start-up plans

#[test]
fn last_tabs_come_back_with_the_same_one_chosen() {
    let saved = side(
        vec![
            folder(r"D:\Music", true),
            folder(r"C:\Work", false),
            settings(false),
            folder(r"E:\", false),
        ],
        2,
    );
    let plan = plan_start(Some(&saved), StartIn::LastTabs, None, &home());
    assert_eq!(shown(&plan), [r"*D:\Music", r"C:\Work", "settings", r"E:\"]);
    assert_eq!(plan.active, 2);
}

#[test]
fn with_nothing_remembered_the_home_page_or_the_users_folder_opens() {
    for (start_in, opens) in [
        (StartIn::HomePage, "home"),
        (StartIn::LastTabs, "home"),
        (StartIn::UserFolder, r"C:\Users\me"),
        (StartIn::Folder, r"C:\Users\me"),
    ] {
        let plan = plan_start(None, start_in, None, &home());
        assert_eq!(shown(&plan), [opens], "{start_in:?}");
        assert_eq!(plan.active, 0);
    }
    let empty = side(Vec::new(), 3);
    let plan = plan_start(Some(&empty), StartIn::LastTabs, None, &home());
    assert_eq!(shown(&plan), ["home"]);
}

#[test]
fn the_home_page_is_the_default_and_opens_after_the_pinned_tabs() {
    assert_eq!(StartIn::default(), StartIn::HomePage);
    let saved = side(
        vec![
            folder(r"D:\Music", true),
            home_page(false),
            folder(r"C:\Work", false),
        ],
        2,
    );
    let plan = plan_start(Some(&saved), StartIn::HomePage, None, &home());
    assert_eq!(shown(&plan), [r"*D:\Music", "home"]);
    assert_eq!(plan.active, 1);
}

#[test]
fn home_page_tabs_come_back_with_the_last_tabs() {
    let saved = side(vec![home_page(true), folder(r"C:\Work", false)], 1);
    let plan = plan_start(Some(&saved), StartIn::LastTabs, None, &home());
    assert_eq!(shown(&plan), ["*home", r"C:\Work"]);
    assert_eq!(plan.active, 1);
}

#[test]
fn recycle_bin_tabs_come_back_and_are_stored_by_name() {
    let bin = SavedTab {
        shows: Shows::RecycleBin,
        pinned: false,
    };
    assert_eq!(
        serde_json::to_string(&bin.shows).ok().as_deref(),
        Some(r#""recycle_bin""#)
    );
    let saved = side(vec![folder(r"C:\Work", false), bin], 1);
    let plan = plan_start(Some(&saved), StartIn::LastTabs, None, &home());
    assert_eq!(shown(&plan), [r"C:\Work", "bin"]);
    assert_eq!(plan.active, 1);
}

#[test]
fn the_users_folder_keeps_the_pinned_tabs_and_opens_after_them() {
    let saved = side(
        vec![
            folder(r"D:\Music", true),
            settings(true),
            folder(r"C:\Work", false),
        ],
        2,
    );
    let plan = plan_start(Some(&saved), StartIn::UserFolder, None, &home());
    assert_eq!(shown(&plan), [r"*D:\Music", "*settings", r"C:\Users\me"]);
    assert_eq!(plan.active, 2);
}

#[test]
fn a_chosen_folder_opens_after_the_pinned_tabs() {
    let saved = side(
        vec![folder(r"D:\Music", true), folder(r"C:\Work", false)],
        0,
    );
    let chosen = location(r"\\nas\media");
    let plan = plan_start(Some(&saved), StartIn::Folder, Some(&chosen), &home());
    assert_eq!(shown(&plan), [r"*D:\Music", r"\\nas\media"]);
    assert_eq!(plan.active, 1);
}

#[test]
fn a_chosen_folder_that_was_never_set_means_home() {
    let plan = plan_start(None, StartIn::Folder, None, &home());
    assert_eq!(shown(&plan), [r"C:\Users\me"]);
}

#[test]
fn unreadable_paths_are_dropped_and_the_choice_moves_to_the_next_tab() {
    let saved = side(
        vec![
            folder(r"C:\One", false),
            folder("", false),
            folder(r"C:\Three", false),
        ],
        1,
    );
    let plan = plan_start(Some(&saved), StartIn::LastTabs, None, &home());
    assert_eq!(shown(&plan), [r"C:\One", r"C:\Three"]);
    assert_eq!(plan.active, 1);

    // The chosen tab was the last and was dropped: the new last is chosen.
    let saved = side(vec![folder(r"C:\One", false), folder("", false)], 1);
    let plan = plan_start(Some(&saved), StartIn::LastTabs, None, &home());
    assert_eq!(shown(&plan), [r"C:\One"]);
    assert_eq!(plan.active, 0);

    // Nothing usable left: the Home page.
    let saved = side(vec![folder("", false)], 0);
    let plan = plan_start(Some(&saved), StartIn::LastTabs, None, &home());
    assert_eq!(shown(&plan), ["home"]);
}

#[test]
fn a_chosen_position_past_the_end_falls_back_to_the_last_tab() {
    let saved = side(vec![folder(r"C:\One", false), folder(r"C:\Two", false)], 9);
    let plan = plan_start(Some(&saved), StartIn::LastTabs, None, &home());
    assert_eq!(plan.active, 1);
}

#[test]
fn only_one_settings_tab_comes_back() {
    let saved = side(
        vec![settings(false), folder(r"C:\A", false), settings(false)],
        2,
    );
    let plan = plan_start(Some(&saved), StartIn::LastTabs, None, &home());
    assert_eq!(shown(&plan), ["settings", r"C:\A"]);
}

#[test]
fn pinned_tabs_are_moved_left_and_the_chosen_tab_follows() {
    let saved = side(
        vec![
            folder(r"C:\A", false),
            folder(r"C:\B", true),
            folder(r"C:\A", false),
        ],
        2,
    );
    let plan = plan_start(Some(&saved), StartIn::LastTabs, None, &home());
    assert_eq!(shown(&plan), [r"*C:\B", r"C:\A", r"C:\A"]);
    // The second "C:\A" was chosen, not the first.
    assert_eq!(plan.active, 2);
}

#[test]
fn percent_signs_in_remembered_paths_are_kept_as_written() {
    let saved = side(vec![folder(r"C:\100%USERPROFILE%done", false)], 0);
    let plan = plan_start(Some(&saved), StartIn::LastTabs, None, &home());
    assert_eq!(shown(&plan), [r"C:\100%USERPROFILE%done"]);
}

#[test]
fn start_in_labels_round_trip() {
    for choice in StartIn::ALL {
        assert_eq!(StartIn::from_label(choice.label()), Some(choice));
    }
    assert_eq!(StartIn::from_label("nowhere"), None);
    for choice in NewTabShows::ALL {
        assert_eq!(NewTabShows::from_label(choice.label()), Some(choice));
    }
}

#[test]
fn start_in_keeps_reading_the_users_folder_from_before_the_home_page() {
    let read = |json: &str| serde_json::from_str::<StartIn>(json).ok();
    assert_eq!(read(r#""home""#), Some(StartIn::UserFolder));
    assert_eq!(read(r#""home_page""#), Some(StartIn::HomePage));
    assert_eq!(read(r#""last_tabs""#), Some(StartIn::LastTabs));
    assert_eq!(
        serde_json::to_string(&StartIn::UserFolder).ok().as_deref(),
        Some(r#""home""#)
    );
}

// ─── The file

#[test]
fn a_session_round_trips_through_json() {
    let mut session = Session::default();
    let main = &mut session.workspaces[0];
    main.window = Some(WindowPlacement {
        area: Area {
            x: -1900.0,
            y: 20.0,
            width: 1280.0,
            height: 760.0,
        },
        maximized: true,
    });
    main.sides = vec![
        side(
            vec![folder(r"C:\Work", true), settings(false), home_page(false)],
            1,
        ),
        side(vec![folder(r"D:\", false)], 0),
    ];
    main.split = SplitLayout {
        on: true,
        orientation: Orientation::TopBottom,
        fraction: 0.375,
        in_use: 1,
    };
    let json = serde_json::to_string(&session).unwrap_or_default();
    assert!(json.contains(r#""folder":"C:\\Work""#), "{json}");
    assert!(json.contains(r#""shows":"settings""#), "{json}");
    assert!(json.contains(r#""shows":"home""#), "{json}");
    assert_eq!(serde_json::from_str::<Session>(&json).ok(), Some(session));
}

#[test]
fn one_bad_tab_is_dropped_without_losing_the_others() {
    let json = r#"{
        "version": 2,
        "workspaces": [{
            "name": "Main",
            "open": true,
            "window": {"x": "left", "y": 0, "width": 800, "height": 600},
            "sides": [{"tabs": [
                {"shows": {"folder": "C:\\A"}},
                {"shows": {"nowhere": 1}},
                {"pinned": true},
                {"shows": "settings", "pinned": "yes"}
            ], "active": "second"}],
            "split": "vertical"
        }],
        "tab_groups": ["later"]
    }"#;
    let session: Session = serde_json::from_str(json).unwrap_or_default();
    let main = &session.workspaces[0];
    assert_eq!(main.window, None, "a broken window is forgotten");
    assert_eq!(main.sides.len(), 1);
    assert_eq!(main.sides[0].tabs, [folder(r"C:\A", false)]);
    assert_eq!(main.sides[0].active, 0);
    assert_eq!(
        main.split,
        SplitLayout::default(),
        "a broken split is forgotten"
    );
    assert_eq!(
        session.unknown["tab_groups"][0], "later",
        "kept for a newer Shile"
    );
}

#[test]
fn the_store_saves_and_loads_a_session() {
    let dir = match tempfile::tempdir() {
        Ok(dir) => dir,
        Err(e) => panic!("no temp dir: {e}"),
    };
    let store = SessionStore::in_dir(dir.path());
    assert_eq!(store.load().value, Session::default());
    let mut session = Session::default();
    session.workspaces[0].sides = vec![side(vec![folder(r"C:\Work", false)], 0)];
    assert!(matches!(store.save(1, &session), Ok(true)));
    assert!(store.path().ends_with("session.json"));
    assert_eq!(SessionStore::in_dir(dir.path()).load().value, session);

    // A broken file is put aside, not lost, and saving carries on.
    assert!(std::fs::write(store.path(), "{ not json").is_ok());
    let outcome = store.load();
    assert_eq!(outcome.value, Session::default());
    assert!(matches!(
        outcome.problem,
        Some(crate::json_store::LoadProblem::Corrupt { backup: Some(_) })
    ));
    assert!(matches!(store.save(2, &session), Ok(true)));
}

// ─── Window placement

fn placed(x: f32, y: f32, width: f32, height: f32) -> WindowPlacement {
    WindowPlacement {
        area: Area {
            x,
            y,
            width,
            height,
        },
        maximized: false,
    }
}

fn screens() -> Vec<Area> {
    vec![
        Area {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        },
        // A second screen to the left.
        Area {
            x: -1280.0,
            y: 100.0,
            width: 1280.0,
            height: 1024.0,
        },
    ]
}

#[test]
fn a_window_on_a_screen_fits() {
    assert!(placed(100.0, 100.0, 1280.0, 760.0).fits_on(&screens()));
    assert!(placed(-1200.0, 200.0, 800.0, 600.0).fits_on(&screens()));
    // Mostly off the right edge, but enough title bar to grab.
    assert!(placed(1700.0, 500.0, 1280.0, 760.0).fits_on(&screens()));
}

#[test]
fn a_window_whose_screen_is_gone_does_not_fit() {
    assert!(!placed(2500.0, 100.0, 800.0, 600.0).fits_on(&screens()));
    assert!(!placed(-1200.0, 200.0, 800.0, 600.0).fits_on(&screens()[..1]));
    // Title bar above the top of every screen.
    assert!(!placed(100.0, -500.0, 800.0, 600.0).fits_on(&screens()));
    // Only a sliver of title bar showing.
    assert!(!placed(1850.0, 100.0, 800.0, 600.0).fits_on(&screens()));
    assert!(!placed(100.0, 100.0, 800.0, 600.0).fits_on(&[]));
}

#[test]
fn broken_numbers_do_not_fit() {
    assert!(!placed(f32::NAN, 0.0, 800.0, 600.0).fits_on(&screens()));
    assert!(!placed(0.0, 0.0, 10.0, 600.0).fits_on(&screens()));
    assert!(!placed(0.0, 0.0, 800.0, f32::INFINITY).fits_on(&screens()));
    assert!(!placed(0.0, 0.0, 1e9, 600.0).fits_on(&screens()));
}
