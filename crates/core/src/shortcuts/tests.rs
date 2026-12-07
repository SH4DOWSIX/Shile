//! Tests for the user's own shortcuts.

use super::*;

const BACK: usize = 0;
const STAR: usize = 1;
const LOOK: usize = 2;
const UNDO: usize = 3;
const PIN: usize = 4;

fn commands() -> Vec<Command> {
    [
        ("GoBack", &["alt-left", "backspace"][..], false),
        ("ToggleFavorite", &["ctrl-d"], false),
        ("QuickLook", &["space"], false),
        ("Undo", &["ctrl-z"], true),
        ("TogglePinTab", &["ctrl-k p"], false),
    ]
    .map(|(id, defaults, fixed)| Command {
        id: id.to_owned(),
        defaults: defaults.iter().map(|&k| k.to_owned()).collect(),
        fixed,
    })
    .into()
}

fn read(json: &str) -> CustomKeys {
    serde_json::from_str(json).unwrap_or_default()
}

fn keys(custom: &CustomKeys, index: usize) -> Vec<String> {
    custom.resolve(&commands()).swap_remove(index)
}

#[test]
fn unchanged_commands_have_their_own_keys() {
    let all = commands();
    let now = CustomKeys::default().resolve(&all);
    for (command, keys) in all.iter().zip(now) {
        assert_eq!(command.defaults, keys);
    }
}

#[test]
fn one_key_is_replaced_and_the_other_kept() {
    let mut custom = CustomKeys::default();
    custom.give(&commands(), BACK, Some("backspace"), "f9");
    assert_eq!(keys(&custom, BACK), ["alt-left", "f9"]);
    custom.give(&commands(), BACK, None, "ctrl-j");
    assert_eq!(keys(&custom, BACK), ["alt-left", "f9", "ctrl-j"]);
    // Replaced by one it already has: once only.
    custom.give(&commands(), BACK, Some("alt-left"), "ctrl-j");
    assert_eq!(keys(&custom, BACK), ["ctrl-j", "f9"]);
}

#[test]
fn a_key_taken_from_another_command_runs_only_the_new_one() {
    let mut custom = CustomKeys::default();
    custom.give(&commands(), PIN, Some("ctrl-k p"), "ctrl-d");
    assert_eq!(keys(&custom, PIN), ["ctrl-d"]);
    assert!(keys(&custom, STAR).is_empty());
    // Given up again, its owner has it back.
    custom.give(&commands(), PIN, Some("ctrl-d"), "f8");
    assert_eq!(keys(&custom, STAR), ["ctrl-d"]);
}

#[test]
fn taking_a_key_the_user_chose_gives_the_loser_its_own_back() {
    let mut custom = CustomKeys::default();
    custom.give(&commands(), STAR, Some("ctrl-d"), "f8");
    custom.give(&commands(), PIN, Some("ctrl-k p"), "f8");
    assert_eq!(keys(&custom, PIN), ["f8"]);
    assert_eq!(keys(&custom, STAR), ["ctrl-d"]);
}

#[test]
fn putting_back_takes_the_keys_from_whoever_has_them() {
    let mut custom = CustomKeys::default();
    custom.give(&commands(), PIN, Some("ctrl-k p"), "ctrl-d");
    custom.reset(&commands(), STAR);
    assert_eq!(keys(&custom, STAR), ["ctrl-d"]);
    assert_eq!(keys(&custom, PIN), ["ctrl-k p"]);
    assert_eq!(custom, CustomKeys::default());
}

#[test]
fn putting_everything_back_in_any_order_leaves_nothing_changed() {
    let all = commands();
    for order in [[0, 1, 2, 3, 4], [4, 3, 2, 1, 0], [2, 4, 0, 1, 3]] {
        let mut custom = CustomKeys::default();
        custom.give(&all, PIN, Some("ctrl-k p"), "ctrl-d");
        custom.give(&all, STAR, None, "backspace");
        custom.give(&all, BACK, Some("alt-left"), "ctrl-k p");
        custom.take_away(&all, LOOK, "space");
        for index in order {
            custom.reset(&all, index);
        }
        assert_eq!(custom, CustomKeys::default(), "{order:?}");
    }
}

#[test]
fn a_command_can_have_no_key_and_get_one_again() {
    let mut custom = CustomKeys::default();
    custom.take_away(&commands(), LOOK, "space");
    assert!(keys(&custom, LOOK).is_empty());
    assert_eq!(read(r#"{"QuickLook":[]}"#), custom, "kept as none");
    // Space types, but it's Quick Look's own.
    custom.give(&commands(), LOOK, None, "space");
    assert_eq!(custom, CustomKeys::default());
}

#[test]
fn fixed_keys_are_never_changed_nor_taken() {
    let mut custom = CustomKeys::default();
    custom.give(&commands(), PIN, None, "ctrl-z");
    custom.give(&commands(), UNDO, None, "f8");
    custom.take_away(&commands(), UNDO, "ctrl-z");
    assert_eq!(custom, CustomKeys::default());
    let by_hand = read(r#"{"GoBack":["ctrl-z","f8"],"Undo":["f7"]}"#);
    assert_eq!(keys(&by_hand, UNDO), ["ctrl-z"]);
    assert_eq!(keys(&by_hand, BACK), ["f8"]);
}

#[test]
fn keys_that_cannot_be_shortcuts_are_never_given() {
    let mut custom = CustomKeys::default();
    for key in ["a", "space", "up", "ctrl-k", "win-e", "escape"] {
        custom.give(&commands(), PIN, None, key);
    }
    assert_eq!(custom, CustomKeys::default());
}

#[test]
fn a_file_changed_by_hand_is_read_as_far_as_possible() {
    let custom = read(
        r#"{"GoBack":["shift-ctrl-J","a","nonsense-x","ctrl-shift-j"],
            "ToggleFavorite":7,
            "TogglePinTab":["ctrl-shift-j"],
            "FromANewerShile":["ctrl-d"]}"#,
    );
    assert_eq!(keys(&custom, BACK), ["ctrl-shift-j"]);
    // Two want the same key: the first one listed has it.
    assert!(keys(&custom, PIN).is_empty());
    // An unknown command takes nothing, but is written back.
    assert_eq!(keys(&custom, STAR), ["ctrl-d"]);
    let json = serde_json::to_string(&custom).unwrap_or_default();
    assert!(json.contains("FromANewerShile"), "{json}");
}
