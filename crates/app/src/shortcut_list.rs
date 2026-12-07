//! The list of keyboard shortcuts the user sees (Phase 2 task 12): which commands it names, in
//! which groups, and how keys are written ("Ctrl+Shift+T", "Ctrl+K, P").
//!
//! The keys themselves are never written here: they're read from the keymap ([`crate::keymap`]),
//! so the list always shows what the keys really do. The settings page shows it (its Shortcuts
//! category, F1); the command palette writes each command's key the same way ([`written`]).
//!
//! Left out on purpose: the keys that move the cursor in the list (arrows, Page Up / Down, Home /
//! End, with Shift to select), and the Escape / Backspace handling inside fields.

use gpui::{Action, App, KeyBinding, Keymap, Keystroke, OperatingSystem};
use gpui_component::kbd::Kbd;
use shile_core::shortcuts::key;
use shile_core::sort::SortKey;
use shile_core::tags::Tag;
use shile_core::view_layout::IconSize;

use crate::keymap;
use crate::strings::palette::{self as text, CommandText};
use crate::strings::shortcuts as list;
use crate::strings::workspaces as workspace_text;

/// A group of the list: its heading and its rows.
pub struct Group {
    pub title: &'static str,
    pub rows: Vec<Row>,
}

/// One row: a command's name and what runs it.
pub struct Row {
    pub text: CommandText,
    pub keys: Keys,
}

impl Row {
    /// The command it's about; a range's first one (they share an id, [`crate::custom_keys::id`]).
    pub fn action(&self) -> &dyn Action {
        match &self.keys {
            Keys::Of(action) | Keys::Range(action, _) => action.as_ref(),
        }
    }
}

/// What a row's keys are.
pub enum Keys {
    /// Every key bound to the action.
    Of(Box<dyn Action>),
    /// The keys of the first action "to" those of the last (Ctrl+1 to Ctrl+8).
    Range(Box<dyn Action>, Box<dyn Action>),
}

fn row(text: CommandText, action: impl Action) -> Row {
    Row {
        text,
        keys: Keys::Of(Box::new(action)),
    }
}

/// The whole list, in order.
pub fn groups() -> Vec<Group> {
    let mut sorting: Vec<Row> = SortKey::ALL
        .into_iter()
        .map(|key| row(text::sort_by(key), keymap::SortBy(key)))
        .collect();
    sorting.extend([
        row(text::REVERSE_SORT, keymap::ReverseSort),
        row(text::RESET_VIEW, keymap::ResetFolderView),
    ]);
    vec![
        Group {
            title: list::GROUP_MOVING,
            rows: vec![
                row(text::GO_BACK, keymap::GoBack),
                row(text::GO_FORWARD, keymap::GoForward),
                row(text::GO_UP, keymap::GoUp),
                row(text::GO_HOME, keymap::GoHome),
                row(text::EDIT_PATH, keymap::EditPath),
                row(text::FOCUS_FILTER, keymap::FocusFilter),
                row(text::SEARCH_SUBFOLDERS, keymap::SearchSubfolders),
                row(text::SEARCH_WHOLE_PC, keymap::SearchWholePc),
                row(text::REFRESH, keymap::Refresh),
            ],
        },
        Group {
            title: list::GROUP_LIST,
            rows: vec![
                row(text::OPEN_SELECTED, keymap::OpenSelected),
                row(text::QUICK_LOOK, keymap::QuickLook),
                row(text::SHOW_PROPERTIES, keymap::ShowProperties),
                row(text::OPEN_IN_NEW_TAB, keymap::OpenSelectedInNewTab),
                row(text::SELECT_ALL, keymap::SelectAll),
                row(list::CONTEXT_MENU, keymap::ShowContextMenu),
            ],
        },
        Group {
            title: list::GROUP_FILES,
            rows: vec![
                row(text::RENAME_SELECTED, keymap::RenameSelected),
                row(text::COMPRESS_SELECTED, keymap::CompressSelected),
                row(text::NEW_FOLDER, keymap::NewFolder),
                row(text::NEW_FILE, keymap::NewFile),
                row(text::COPY_SELECTED, keymap::CopySelected),
                row(text::CUT_SELECTED, keymap::CutSelected),
                row(text::PASTE_HERE, keymap::PasteHere),
                row(text::COPY_PATH, keymap::CopyPath),
                row(text::DELETE_SELECTED, keymap::DeleteSelected),
                row(text::DELETE_FOR_GOOD, keymap::DeleteForGood),
                Row {
                    text: list::TOGGLE_TAGS,
                    keys: Keys::Range(
                        Box::new(keymap::ToggleTag(Tag::Red)),
                        Box::new(keymap::ToggleTag(Tag::Purple)),
                    ),
                },
                row(text::CLEAR_TAGS, keymap::ClearTags),
                row(text::TOGGLE_IN_TRAY, keymap::ToggleInTray),
                row(text::COPY_TRAY_HERE, keymap::CopyTrayHere),
                row(text::MOVE_TRAY_HERE, keymap::MoveTrayHere),
                row(list::UNDO, keymap::Undo),
                row(list::REDO, keymap::Redo),
            ],
        },
        Group {
            title: list::GROUP_SHOWS,
            rows: vec![
                row(list::TOGGLE_HIDDEN, keymap::ToggleHidden),
                row(list::TOGGLE_PROTECTED, keymap::ToggleProtected),
                row(list::TOGGLE_EXTENSIONS, keymap::ToggleExtensions),
                row(list::TOGGLE_PREVIEW, keymap::TogglePreviewPane),
                row(text::USE_DETAILS, keymap::UseDetails),
                row(text::USE_COLUMNS, keymap::UseColumns),
                Row {
                    text: list::USE_ICONS,
                    keys: Keys::Range(
                        Box::new(keymap::UseIcons(IconSize::NAMED[3].0.px())),
                        Box::new(keymap::UseIcons(IconSize::NAMED[0].0.px())),
                    ),
                },
                row(text::CYCLE_DENSITY, keymap::CycleRowDensity),
                row(text::CYCLE_GROUP_BY, keymap::CycleGroupBy),
                row(list::TOGGLE_SHADING, keymap::ToggleRowShading),
                row(list::TOGGLE_EXPAND_FOLDERS, keymap::ToggleExpandFolders),
                row(list::TOGGLE_FAVORITE, keymap::ToggleFavorite),
            ],
        },
        Group {
            title: list::GROUP_SORTING,
            rows: sorting,
        },
        Group {
            title: list::GROUP_TABS,
            rows: vec![
                row(text::NEW_TAB, keymap::NewTab),
                row(text::CLOSE_TAB, keymap::CloseTab),
                row(text::REOPEN_TAB, keymap::ReopenClosedTab),
                row(text::NEXT_TAB, keymap::NextTab),
                row(text::PREVIOUS_TAB, keymap::PreviousTab),
                Row {
                    text: list::GO_TO_TAB,
                    keys: Keys::Range(
                        Box::new(keymap::ActivateTab(1)),
                        Box::new(keymap::ActivateTab(8)),
                    ),
                },
                row(list::LAST_TAB, keymap::ActivateTab(9)),
                row(text::DUPLICATE_TAB, keymap::DuplicateTab),
                row(list::TOGGLE_PIN, keymap::TogglePinTab),
                row(text::CLOSE_OTHER_TABS, keymap::CloseOtherTabs),
                row(text::CLOSE_TABS_RIGHT, keymap::CloseTabsToRight),
            ],
        },
        Group {
            title: workspace_text::SECTION,
            rows: vec![
                row(workspace_text::NEXT_WORKSPACE, keymap::NextWorkspace),
                row(workspace_text::NEW_WORKSPACE, keymap::NewWorkspace),
                row(workspace_text::NEW_WINDOW_COMMAND, keymap::NewWindow),
                row(workspace_text::RENAME_WORKSPACE, keymap::RenameWorkspace),
            ],
        },
        Group {
            title: list::GROUP_WINDOW,
            rows: vec![
                row(list::TOGGLE_SPLIT, keymap::ToggleSplit),
                row(text::SPLIT_CYCLE, keymap::CycleSplit),
                row(text::SWITCH_SIDE, keymap::SwitchSide),
                row(crate::strings::compare::START, keymap::ToggleCompare),
                row(text::TOGGLE_OPERATIONS, keymap::ToggleOperations),
                row(list::PALETTE, keymap::ToggleCommandPalette),
                row(text::OPEN_SETTINGS, keymap::OpenSettings),
                row(text::SHOW_SHORTCUTS, keymap::ShowShortcuts),
                row(text::SCALE_UP, keymap::ScaleUp),
                row(text::SCALE_DOWN, keymap::ScaleDown),
                row(text::SCALE_RESET, keymap::ResetScale),
            ],
        },
    ]
}

/// A binding's keys as Windows writes them: "Ctrl+Shift+T", or "Ctrl+K, P" for two in a row.
pub fn written(binding: &KeyBinding) -> String {
    let keys = as_kept(binding);
    write_key(&key::canonical(&keys).unwrap_or(keys))
}

/// A binding's keys as the settings file has them ("ctrl-k p"), by whichever name it's bound.
pub fn as_kept(binding: &KeyBinding) -> String {
    binding
        .keystrokes()
        .iter()
        .map(|key| key.inner().unparse(OperatingSystem::Windows))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A key of the settings file ("ctrl-k p") as Windows writes it ("Ctrl+K, P").
pub fn write_key(key: &str) -> String {
    key.split_whitespace()
        .map(
            |press| match Keystroke::parse_with_os(press, OperatingSystem::Windows) {
                Ok(press) => Kbd::format(&press),
                Err(_) => press.to_owned(),
            },
        )
        .collect::<Vec<_>>()
        .join(", ")
}

/// Every key that runs `action`, the familiar one first (the keymap binds it last), each once.
pub fn keys_in(keymap: &Keymap, action: &dyn Action) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for binding in keymap.bindings_for_action(action).rev() {
        let key = written(binding);
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

/// A row's keys, as shown: each key separately, or a range as one ("Ctrl+1 to Ctrl+8").
pub fn row_keys(keymap: &Keymap, keys: &Keys) -> Vec<String> {
    match keys {
        Keys::Of(action) => keys_in(keymap, action.as_ref()),
        Keys::Range(first, last) => {
            let first = keys_in(keymap, first.as_ref());
            let last = keys_in(keymap, last.as_ref());
            match (first.first(), last.first()) {
                (Some(first), Some(last)) => vec![list::key_range(first, last)],
                _ => Vec::new(),
            }
        }
    }
}

/// The familiar key of `action` as things are bound now, for a menu's hint.
pub fn hint(action: &dyn Action, cx: &App) -> Option<String> {
    keys_in(&cx.key_bindings().borrow(), action)
        .into_iter()
        .next()
}

/// A button's tooltip: its name, and the key that does the same as things are bound now.
pub fn tip(name: &str, action: &dyn Action, cx: &App) -> String {
    crate::strings::action_buttons::tooltip(name, hint(action, cx).as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_keymap() -> Keymap {
        Keymap::new(keymap::defaults())
    }

    #[test]
    fn every_listed_command_has_a_key() {
        let keymap = default_keymap();
        for group in groups() {
            assert!(!group.rows.is_empty(), "{} is empty", group.title);
            for row in &group.rows {
                assert!(
                    !row_keys(&keymap, &row.keys).is_empty(),
                    "{} has no key",
                    row.text.label
                );
            }
        }
    }

    #[test]
    fn names_are_never_repeated() {
        let mut labels: Vec<&str> = groups()
            .iter()
            .flat_map(|g| g.rows.iter().map(|r| r.text.label))
            .collect();
        let count = labels.len();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), count);
    }

    #[test]
    fn keys_are_written_as_windows_does() {
        let keymap = default_keymap();
        assert_eq!(keys_in(&keymap, &keymap::ReopenClosedTab), ["Ctrl+Shift+T"]);
        assert_eq!(keys_in(&keymap, &keymap::TogglePinTab), ["Ctrl+K, P"]);
        // The familiar key first.
        assert_eq!(keys_in(&keymap, &keymap::GoBack), ["Alt+Left", "Backspace"]);
        assert_eq!(
            keys_in(&keymap, &keymap::SortBy(SortKey::Name)),
            ["Ctrl+K, 1"]
        );
        let tabs = Keys::Range(
            Box::new(keymap::ActivateTab(1)),
            Box::new(keymap::ActivateTab(8)),
        );
        assert_eq!(row_keys(&keymap, &tabs), ["Ctrl+1 to Ctrl+8"]);
    }

    #[test]
    fn ctrl_held_twins_are_not_listed() {
        let mut bindings = vec![gpui::KeyBinding::new(
            "ctrl-k ctrl-f",
            keymap::NewFile,
            Some(keymap::EXPLORER),
        )];
        bindings.extend(keymap::defaults());
        let keymap = Keymap::new(bindings);
        assert_eq!(keys_in(&keymap, &keymap::NewFile), ["Ctrl+K, F"]);
        // Ctrl+F (no Ctrl+K first) is no twin.
        assert_eq!(keys_in(&keymap, &keymap::FocusFilter), ["Ctrl+F", "Ctrl+E"]);
    }

    #[test]
    fn no_two_commands_share_a_key_in_one_place() {
        let bindings = keymap::defaults();
        for (i, a) in bindings.iter().enumerate() {
            for b in &bindings[i + 1..] {
                let same_keys = a.keystrokes() == b.keystrokes();
                let same_place = a.predicate() == b.predicate();
                assert!(
                    !(same_keys && same_place),
                    "{} is bound twice in one place",
                    written(a)
                );
            }
        }
    }

    #[test]
    fn use_everywhere_has_no_key() {
        // It forgets every folder's own view, so it's never one slip of the keys away.
        assert!(keys_in(&default_keymap(), &keymap::UseViewEverywhere).is_empty());
    }
}
