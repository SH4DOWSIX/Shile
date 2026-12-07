//! Every command the palette offers: its name, the words that also find it, and the action it
//! runs (the same action a shortcut or button runs, so the palette never does anything its own
//! way).
//!
//! Every command with a shortcut is here (the list of shortcuts is [`crate::shortcut_list`]);
//! "Use this folder's view for every folder" is here without one.
//!
//! A switch is offered as what it would do now ("Show hidden items" or "Stop showing hidden
//! items"), from the [`Facts`] at the moment the palette opens. Commands that can't run where the
//! keyboard was (say, "Go back" on the settings page) are left out by the palette itself.

use gpui::Action;
use shile_core::file_ops::Kind;
use shile_core::grouping::GroupBy;
use shile_core::row_density::RowDensity;
use shile_core::sort::SortKey;
use shile_core::tags::Tag;
use shile_core::view_layout::IconSize;

use crate::keymap;
use crate::strings::compare as compare_text;
use crate::strings::palette::{self as text, CommandText};
use crate::strings::workspaces as workspace_text;

/// What the commands' wording depends on, as things stand when the palette opens.
#[derive(Clone, Copy, Debug, Default)]
pub struct Facts {
    /// Whether the folder shown is a favorite (`None` when no folder is shown).
    pub favorite: Option<bool>,
    /// Whether hidden items are being shown.
    pub showing_hidden: bool,
    /// Whether protected system files are being shown.
    pub showing_protected: bool,
    /// Whether file extensions are being shown.
    pub showing_extensions: bool,
    /// Whether the preview pane is switched on.
    pub preview_on: bool,
    /// The rows' density now (the other two are offered).
    pub density: RowDensity,
    /// Whether alternate rows are shaded.
    pub shading: bool,
    /// Whether folders open in place in the details list.
    pub expanding: bool,
    /// Whether the window is split.
    pub split: bool,
    /// Whether its two sides' folders are being compared.
    pub comparing: bool,
    /// Whether the current tab is pinned.
    pub pinned: bool,
    /// Whether the current tab shows a folder or the Home page (not settings): only those can
    /// be duplicated.
    pub folder_tab: bool,
    /// What Ctrl+Z would undo now, and what Ctrl+Y would redo (each offered only if there is
    /// something).
    pub undo: Option<Kind>,
    pub redo: Option<Kind>,
    /// How many workspaces this window could show: its own and those no window shows ("Switch to
    /// the next workspace" needs two).
    pub workspaces: usize,
}

/// `on` or `off`'s wording, as the switch stands.
fn either(now_on: bool, off: CommandText, on: CommandText) -> CommandText {
    if now_on { off } else { on }
}

/// One command.
pub struct Command {
    pub text: CommandText,
    pub action: Box<dyn Action>,
}

fn command(text: CommandText, action: impl Action) -> Command {
    Command {
        text,
        action: Box::new(action),
    }
}

/// Every command, in the order listed while nothing is typed.
pub fn all(facts: &Facts) -> Vec<Command> {
    let mut commands = vec![
        // Moving around
        command(text::GO_BACK, keymap::GoBack),
        command(text::GO_FORWARD, keymap::GoForward),
        command(text::GO_UP, keymap::GoUp),
        command(text::GO_HOME, keymap::GoHome),
        command(text::EDIT_PATH, keymap::EditPath),
        command(text::FOCUS_FILTER, keymap::FocusFilter),
        command(text::SEARCH_SUBFOLDERS, keymap::SearchSubfolders),
        command(text::SEARCH_WHOLE_PC, keymap::SearchWholePc),
        command(text::OPEN_SEARCH_SETTINGS, keymap::OpenSearchSettings),
        command(text::REFRESH, keymap::Refresh),
        // The list
        command(text::OPEN_SELECTED, keymap::OpenSelected),
        command(text::OPEN_IN_NEW_TAB, keymap::OpenSelectedInNewTab),
        command(text::QUICK_LOOK, keymap::QuickLook),
        command(text::SHOW_PROPERTIES, keymap::ShowProperties),
        command(text::SELECT_ALL, keymap::SelectAll),
        // Changing files
        command(text::RENAME_SELECTED, keymap::RenameSelected),
        command(text::COMPRESS_SELECTED, keymap::CompressSelected),
        command(text::NEW_FOLDER, keymap::NewFolder),
        command(text::NEW_FILE, keymap::NewFile),
        command(text::COPY_SELECTED, keymap::CopySelected),
        command(text::CUT_SELECTED, keymap::CutSelected),
        command(text::PASTE_HERE, keymap::PasteHere),
        command(text::COPY_PATH, keymap::CopyPath),
        command(text::DELETE_SELECTED, keymap::DeleteSelected),
        command(text::DELETE_FOR_GOOD, keymap::DeleteForGood),
    ];
    if let Some(kind) = facts.undo {
        commands.push(command(text::step_command(true, kind), keymap::Undo));
    }
    if let Some(kind) = facts.redo {
        commands.push(command(text::step_command(false, kind), keymap::Redo));
    }
    // What shows
    if let Some(favorite) = facts.favorite {
        let wording = if favorite {
            text::REMOVE_FAVORITE
        } else {
            text::ADD_FAVORITE
        };
        commands.push(command(wording, keymap::ToggleFavorite));
        commands.push(command(text::OPEN_IN_EXPLORER, keymap::OpenInExplorer));
    }
    commands.extend([
        command(
            either(facts.showing_hidden, text::HIDE_HIDDEN, text::SHOW_HIDDEN),
            keymap::ToggleHidden,
        ),
        command(
            either(
                facts.showing_protected,
                text::HIDE_PROTECTED,
                text::SHOW_PROTECTED,
            ),
            keymap::ToggleProtected,
        ),
        command(
            either(
                facts.showing_extensions,
                text::HIDE_EXTENSIONS,
                text::SHOW_EXTENSIONS,
            ),
            keymap::ToggleExtensions,
        ),
        command(
            either(facts.preview_on, text::HIDE_PREVIEW, text::SHOW_PREVIEW),
            keymap::TogglePreviewPane,
        ),
    ]);
    // How the rows look
    commands.extend(
        RowDensity::ALL
            .into_iter()
            .filter(|&density| density != facts.density)
            .map(|density| command(text::use_density(density), keymap::SetRowDensity(density))),
    );
    // The layout
    commands.push(command(text::USE_DETAILS, keymap::UseDetails));
    commands.push(command(text::USE_COLUMNS, keymap::UseColumns));
    commands.extend(
        IconSize::NAMED
            .iter()
            .zip(text::USE_ICONS)
            .map(|((size, _), text)| command(text, keymap::UseIcons(size.px()))),
    );
    // Grouping
    commands.extend(
        GroupBy::ALL
            .into_iter()
            .map(|by| command(text::group_by(by), keymap::SetGroupBy(by))),
    );
    commands.extend([
        command(text::CYCLE_GROUP_BY, keymap::CycleGroupBy),
        command(text::COLLAPSE_GROUPS, keymap::CollapseAllGroups),
        command(text::EXPAND_GROUPS, keymap::ExpandAllGroups),
    ]);
    commands.extend([
        command(text::CYCLE_DENSITY, keymap::CycleRowDensity),
        command(
            either(facts.shading, text::STOP_SHADING, text::SHADE_ROWS),
            keymap::ToggleRowShading,
        ),
        command(
            either(facts.expanding, text::STOP_EXPANDING, text::EXPAND_FOLDERS),
            keymap::ToggleExpandFolders,
        ),
    ]);
    // Tags
    commands.extend(
        Tag::ALL
            .into_iter()
            .map(|tag| command(text::toggle_tag(tag), keymap::ToggleTag(tag))),
    );
    commands.push(command(text::CLEAR_TAGS, keymap::ClearTags));
    // The tray
    commands.extend([
        command(text::TOGGLE_IN_TRAY, keymap::ToggleInTray),
        command(text::COPY_TRAY_HERE, keymap::CopyTrayHere),
        command(text::MOVE_TRAY_HERE, keymap::MoveTrayHere),
        command(text::RECYCLE_TRAY, keymap::RecycleTray),
        command(text::EMPTY_TRAY, keymap::EmptyTray),
    ]);
    // Sorting and the folder's view
    commands.extend(
        SortKey::ALL
            .into_iter()
            .map(|key| command(text::sort_by(key), keymap::SortBy(key))),
    );
    commands.extend([
        command(text::REVERSE_SORT, keymap::ReverseSort),
        command(text::RESET_VIEW, keymap::ResetFolderView),
        command(text::USE_VIEW_EVERYWHERE, keymap::UseViewEverywhere),
        // Tabs
        command(text::NEW_TAB, keymap::NewTab),
        command(text::CLOSE_TAB, keymap::CloseTab),
        command(text::REOPEN_TAB, keymap::ReopenClosedTab),
        command(text::NEXT_TAB, keymap::NextTab),
        command(text::PREVIOUS_TAB, keymap::PreviousTab),
    ]);
    if facts.folder_tab {
        commands.push(command(text::DUPLICATE_TAB, keymap::DuplicateTab));
    }
    commands.extend([
        command(
            either(facts.pinned, text::UNPIN_TAB, text::PIN_TAB),
            keymap::TogglePinTab,
        ),
        command(text::CLOSE_OTHER_TABS, keymap::CloseOtherTabs),
        command(text::CLOSE_TABS_RIGHT, keymap::CloseTabsToRight),
        // The window
        command(
            either(facts.split, text::SPLIT_OFF, text::SPLIT_ON),
            keymap::ToggleSplit,
        ),
        command(text::SPLIT_CYCLE, keymap::CycleSplit),
        command(
            either(facts.comparing, compare_text::STOP, compare_text::START),
            keymap::ToggleCompare,
        ),
        command(text::TOGGLE_OPERATIONS, keymap::ToggleOperations),
        command(text::SCALE_UP, keymap::ScaleUp),
        command(text::SCALE_DOWN, keymap::ScaleDown),
        command(text::SCALE_RESET, keymap::ResetScale),
    ]);
    if facts.split {
        commands.push(command(text::SWITCH_SIDE, keymap::SwitchSide));
    }
    // Workspaces
    if facts.workspaces > 1 {
        commands.push(command(
            workspace_text::NEXT_WORKSPACE,
            keymap::NextWorkspace,
        ));
    }
    commands.extend([
        command(workspace_text::NEW_WORKSPACE, keymap::NewWorkspace),
        command(workspace_text::NEW_WINDOW_COMMAND, keymap::NewWindow),
        command(workspace_text::QUIT, keymap::QuitShile),
        command(workspace_text::RENAME_WORKSPACE, keymap::RenameWorkspace),
        command(
            workspace_text::WORKSPACE_SETTINGS,
            keymap::OpenWorkspaceSettings,
        ),
    ]);
    // Settings
    commands.extend([
        command(text::OPEN_SETTINGS, keymap::OpenSettings),
        command(text::SIDEBAR_SETTINGS, keymap::OpenSidebarSettings),
        command(text::HOME_SETTINGS, keymap::OpenHomeSettings),
        command(text::SHOW_SHORTCUTS, keymap::ShowShortcuts),
    ]);
    commands
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_wording() -> Vec<Vec<Command>> {
        let mut all_facts = Vec::new();
        for favorite in [None, Some(false), Some(true)] {
            for flags in 0..64u8 {
                all_facts.push(Facts {
                    favorite,
                    showing_hidden: flags & 1 != 0,
                    preview_on: flags & 2 != 0,
                    split: flags & 4 != 0,
                    comparing: flags & 12 == 12,
                    showing_protected: flags & 8 != 0,
                    showing_extensions: flags & 16 != 0,
                    pinned: flags & 32 != 0,
                    folder_tab: true,
                    workspaces: usize::from(flags % 3),
                    density: RowDensity::ALL[usize::from(flags) % 3],
                    shading: flags & 1 != 0,
                    expanding: flags & 2 != 0,
                    undo: Some(Kind::Rename),
                    redo: Some(Kind::Rename),
                });
            }
        }
        all_facts.iter().map(all).collect()
    }

    #[test]
    fn names_are_never_repeated_or_blank() {
        for commands in every_wording() {
            let mut labels: Vec<&str> = commands.iter().map(|c| c.text.label).collect();
            assert!(labels.iter().all(|l| !l.trim().is_empty()));
            labels.sort_unstable();
            let count = labels.len();
            labels.dedup();
            assert_eq!(labels.len(), count, "a command name is listed twice");
        }
    }

    #[test]
    fn switches_say_what_they_would_do() {
        let labels = |facts: Facts| -> Vec<&'static str> {
            all(&facts).iter().map(|c| c.text.label).collect()
        };
        let plain = labels(Facts::default());
        assert!(plain.contains(&text::SHOW_HIDDEN.label));
        assert!(plain.contains(&text::SHOW_EXTENSIONS.label));
        assert!(plain.contains(&text::PIN_TAB.label));
        assert!(plain.contains(&text::SPLIT_ON.label));
        assert!(!plain.contains(&text::SWITCH_SIDE.label));
        assert!(!plain.contains(&workspace_text::NEXT_WORKSPACE.label));
        assert!(
            !plain.contains(&text::ADD_FAVORITE.label),
            "no folder shown"
        );
        let flipped = labels(Facts {
            favorite: Some(true),
            showing_hidden: true,
            showing_protected: true,
            showing_extensions: true,
            preview_on: true,
            split: true,
            comparing: true,
            pinned: true,
            folder_tab: true,
            workspaces: 2,
            density: RowDensity::Compact,
            shading: true,
            expanding: true,
            undo: Some(Kind::Rename),
            redo: None,
        });
        assert!(flipped.contains(&text::STOP_SHADING.label));
        assert!(flipped.contains(&text::STOP_EXPANDING.label));
        assert!(plain.contains(&text::EXPAND_FOLDERS.label));
        assert!(flipped.contains(&"Undo rename"));
        assert!(
            !flipped.iter().any(|l| l.starts_with("Redo")),
            "nothing to redo"
        );
        assert!(
            !plain.iter().any(|l| l.starts_with("Undo")),
            "nothing to undo"
        );
        assert!(!flipped.contains(&text::use_density(RowDensity::Compact).label));
        assert!(flipped.contains(&text::use_density(RowDensity::Comfortable).label));
        assert!(plain.contains(&text::SHADE_ROWS.label));
        assert!(!plain.contains(&text::use_density(RowDensity::Standard).label));
        assert!(flipped.contains(&text::HIDE_PROTECTED.label));
        assert!(flipped.contains(&text::HIDE_EXTENSIONS.label));
        assert!(flipped.contains(&text::UNPIN_TAB.label));
        assert!(flipped.contains(&text::HIDE_HIDDEN.label));
        assert!(flipped.contains(&text::HIDE_PREVIEW.label));
        assert!(flipped.contains(&text::REMOVE_FAVORITE.label));
        assert!(flipped.contains(&text::SPLIT_OFF.label));
        assert!(flipped.contains(&text::SWITCH_SIDE.label));
        assert!(flipped.contains(&workspace_text::NEXT_WORKSPACE.label));
    }

    #[test]
    fn the_palette_does_not_list_itself() {
        for commands in every_wording() {
            assert!(
                commands
                    .iter()
                    .all(|c| !c.action.partial_eq(&keymap::ToggleCommandPalette))
            );
        }
    }
}
