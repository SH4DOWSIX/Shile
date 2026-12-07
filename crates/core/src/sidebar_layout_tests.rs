use super::*;
use Section::{Drives, Favorites, Network, Tags};

fn read(json: &str) -> SidebarLayout {
    serde_json::from_str(json).unwrap_or_default()
}

fn place(path: &str) -> Location {
    Location::parse(path, None).unwrap_or_else(|e| panic!("{path}: {e:?}"))
}

#[test]
fn starts_with_every_section_in_the_usual_order() {
    let layout = SidebarLayout::default();
    assert_eq!(layout.sections(), [Favorites, Tags, Drives, Network]);
    assert_eq!(layout.shown(), [Favorites, Tags, Drives, Network]);
    assert!(layout.hidden_places().is_empty());
}

#[test]
fn round_trips_through_json() {
    let mut layout = SidebarLayout::default();
    layout.move_section(Drives, Step::Up);
    layout.move_section(Drives, Step::Up);
    layout.set_shown(Network, false);
    layout.hide_place(&place(r"E:\"));
    let json = serde_json::to_string(&layout).unwrap_or_default();
    assert!(
        json.contains(r#""order":["drives","favorites","tags","network"]"#),
        "{json}"
    );
    assert_eq!(read(&json), layout);
}

#[test]
fn reading_drops_unknowns_and_repeats_and_fills_gaps() {
    let layout = read(r#"{"order":["network","moon","network",7]}"#);
    // The others were missing: Favorites goes first (nothing usually comes before
    // it), the others just after the one they usually follow.
    assert_eq!(layout.sections(), [Favorites, Tags, Drives, Network]);

    let layout = read(r#"{"order":["drives","network"]}"#);
    assert_eq!(layout.sections(), [Favorites, Tags, Drives, Network]);

    let layout = read(r#"{"order":["network","favorites"]}"#);
    assert_eq!(layout.sections(), [Network, Favorites, Tags, Drives]);
}

#[test]
fn an_unusable_layout_gives_the_usual_one() {
    assert_eq!(read(r#""sideways""#), SidebarLayout::default());
    assert_eq!(read(r#"{"order":"drives"}"#), SidebarLayout::default());
    let layout = read(r#"{"order":5,"hidden_sections":["drives","drives","x"]}"#);
    assert_eq!(layout.sections(), [Favorites, Tags, Drives, Network]);
    assert_eq!(layout.shown(), [Favorites, Tags, Network]);
}

#[test]
fn hiding_and_showing_sections() {
    let mut layout = SidebarLayout::default();
    layout.set_shown(Drives, false);
    layout.set_shown(Drives, false);
    assert!(!layout.is_shown(Drives));
    assert_eq!(layout.shown(), [Favorites, Tags, Network]);
    // A hidden section keeps its place.
    assert_eq!(layout.sections(), [Favorites, Tags, Drives, Network]);
    layout.set_shown(Drives, true);
    assert_eq!(layout.shown(), [Favorites, Tags, Drives, Network]);
    for &section in Section::ALL {
        layout.set_shown(section, false);
    }
    assert!(layout.shown().is_empty());
    layout.show_all_sections();
    assert_eq!(layout.shown(), [Favorites, Tags, Drives, Network]);
}

#[test]
fn moving_one_place() {
    let mut layout = SidebarLayout::default();
    assert!(!layout.can_move(Favorites, Step::Up));
    assert!(layout.can_move(Favorites, Step::Down));
    assert!(!layout.can_move(Network, Step::Down));
    layout.move_section(Drives, Step::Up);
    assert_eq!(layout.sections(), [Favorites, Drives, Tags, Network]);
    layout.move_section(Drives, Step::Down);
    layout.move_section(Drives, Step::Down);
    assert_eq!(layout.sections(), [Favorites, Tags, Network, Drives]);
    // At the end already: nothing happens.
    layout.move_section(Drives, Step::Down);
    assert_eq!(layout.sections(), [Favorites, Tags, Network, Drives]);
}

#[test]
fn moving_among_shown_skips_hidden_sections() {
    let mut layout = SidebarLayout::default();
    layout.set_shown(Drives, false);
    // Network's shown neighbour above is Tags, past the hidden Drives.
    assert!(layout.can_move_among_shown(Network, Step::Up));
    layout.move_among_shown(Network, Step::Up);
    assert_eq!(layout.sections(), [Favorites, Network, Tags, Drives]);
    assert_eq!(layout.shown(), [Favorites, Network, Tags]);
    // Tags has no shown section below it.
    assert!(!layout.can_move_among_shown(Tags, Step::Down));
    assert!(layout.can_move(Tags, Step::Down));
    layout.move_among_shown(Tags, Step::Down);
    assert_eq!(layout.sections(), [Favorites, Network, Tags, Drives]);
    layout.move_among_shown(Tags, Step::Up);
    assert_eq!(layout.sections(), [Favorites, Tags, Network, Drives]);
}

#[test]
fn hiding_places() {
    let mut layout = SidebarLayout::default();
    layout.hide_place(&place(r"E:\"));
    layout.hide_place(&place(r"e:\"));
    layout.hide_place(&place(r"\\nas"));
    assert_eq!(layout.hidden_places(), [r"E:\", r"\\nas"]);
    assert!(layout.is_place_hidden(&place("e:")));
    assert!(layout.is_place_hidden(&place(r"\\NAS")));
    assert!(!layout.is_place_hidden(&place(r"C:\")));
    layout.show_place(r"\\NAS");
    assert_eq!(layout.hidden_places(), [r"E:\"]);
    assert!(!layout.is_place_hidden(&place(r"\\nas")));
}

#[test]
fn stored_places_are_kept_once() {
    let layout = read(r#"{"hidden_places":["E:\\","e:\\",3,"\\\\nas"]}"#);
    assert_eq!(layout.hidden_places(), [r"E:\", r"\\nas"]);
}

#[test]
fn collapsing_is_separate_from_hiding() {
    let mut layout = SidebarLayout::default();
    assert!(Section::ALL.iter().all(|&s| layout.is_open(s)));
    layout.set_collapsed(Tags, true);
    layout.set_collapsed(Tags, true);
    assert!(layout.is_collapsed(Tags));
    assert!(!layout.is_open(Tags));
    // Still shown: its heading stays.
    assert_eq!(layout.shown(), [Favorites, Tags, Drives, Network]);
    // Hidden, shown again and moved: still collapsed.
    layout.set_shown(Tags, false);
    layout.show_all_sections();
    layout.move_section(Tags, Step::Down);
    assert!(layout.is_collapsed(Tags));
    layout.set_collapsed(Tags, false);
    assert!(layout.is_open(Tags));
    // A hidden section isn't open either.
    layout.set_shown(Drives, false);
    assert!(!layout.is_collapsed(Drives));
    assert!(!layout.is_open(Drives));
}

#[test]
fn collapsed_sections_are_remembered() {
    let mut layout = SidebarLayout::default();
    layout.set_collapsed(Network, true);
    layout.set_collapsed(Favorites, true);
    let json = serde_json::to_string(&layout).unwrap_or_default();
    assert_eq!(read(&json), layout);

    let layout = read(r#"{"collapsed_sections":["tags","moon","tags",7]}"#);
    assert!(layout.is_collapsed(Tags));
    assert!(layout.is_open(Drives));
    let mut once = SidebarLayout::default();
    once.set_collapsed(Tags, true);
    assert_eq!(layout, once);
    // Settings from before sections could collapse, or an unusable list: all open.
    assert_eq!(read(r#"{"hidden_sections":[]}"#), SidebarLayout::default());
    assert_eq!(
        read(r#"{"collapsed_sections":"tags"}"#),
        SidebarLayout::default()
    );
}
