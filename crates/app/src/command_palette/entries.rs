//! Everything the palette can offer, gathered once as it opens: the commands that can run where
//! the keyboard was (each with its shortcut there), the workspaces not in use, the favorites, and the recent folders (not the
//! folder already shown, nor ones already listed as favorites).
//!
//! A command's shortcut is looked up where the keyboard was, so it's the key that would really
//! run it there; commands with no listener on that path (say, "Go back" on the settings page)
//! aren't offered.

use gpui::{Action, App, FocusHandle, SharedString, Window};
use shile_core::Location;
use shile_core::session::WorkspaceId;
use shile_ui::icons::Icon;

use super::commands::{self, Facts};
use super::rows::Section;

/// What choosing an entry does.
pub enum Target {
    /// Runs an action where the keyboard was.
    Run(Box<dyn Action>),
    /// Goes to a folder in the side in use.
    Go(Location),
}

impl Clone for Target {
    fn clone(&self) -> Self {
        match self {
            Self::Run(action) => Self::Run(action.boxed_clone()),
            Self::Go(location) => Self::Go(location.clone()),
        }
    }
}

/// One entry of the palette.
pub struct Entry {
    pub section: Section,
    pub label: SharedString,
    /// Other words that also find it (a command's extra words, a folder's full path); matches
    /// in the label still come first.
    pub keywords: String,
    /// Shown at the right: a command's shortcut, or a folder's full path.
    pub detail: Option<SharedString>,
    pub icon: Icon,
    pub target: Target,
}

/// Gathers the entries. `focus` is where the keyboard was; `shown` is the folder the side in use
/// shows (if any); `facts` decide how switches are worded; `here` is the window's workspace.
pub fn gather(
    focus: &FocusHandle,
    shown: Option<&Location>,
    facts: &Facts,
    here: WorkspaceId,
    window: &Window,
    cx: &App,
) -> Vec<Entry> {
    let mut entries: Vec<Entry> = commands::all(facts)
        .into_iter()
        .filter(|command| window.is_action_available_in(command.action.as_ref(), focus))
        .map(|command| {
            let shortcut = shortcut(command.action.as_ref(), focus, window);
            let text = command.text;
            Entry {
                section: Section::Commands,
                label: text.label.into(),
                keywords: text.keywords.to_owned(),
                detail: shortcut.map(Into::into),
                icon: Icon::ChevronRight,
                target: Target::Run(command.action),
            }
        })
        .collect();

    entries.extend(
        crate::workspaces::list(here, cx)
            .into_iter()
            .enumerate()
            .filter(|(_, workspace)| !workspace.here)
            .map(|(position, workspace)| Entry {
                section: Section::Workspaces,
                keywords: "workspace window".to_owned(),
                label: workspace.name.into(),
                detail: Some(
                    if workspace.elsewhere {
                        crate::strings::workspaces::in_other_window(workspace.tabs)
                    } else {
                        crate::strings::workspaces::tab_count(workspace.tabs)
                    }
                    .into(),
                ),
                icon: Icon::Workspace,
                target: Target::Run(Box::new(crate::keymap::SwitchWorkspace(position))),
            }),
    );

    let favorites = crate::favorites::shown(cx);
    entries.extend(favorites.iter().map(|favorite| {
        let path = favorite.location.to_string();
        Entry {
            section: Section::Favorites,
            label: favorite.label.clone().into(),
            keywords: path.clone(),
            detail: Some(path.into()),
            icon: favorite
                .known
                .map_or(Icon::Folder, crate::sidebar::folder_icon),
            target: Target::Go(favorite.location.clone()),
        }
    }));

    let listed = |location: &Location| {
        shown.is_some_and(|here| here.same_folder(location))
            || favorites.iter().any(|f| f.location.same_folder(location))
    };
    entries.extend(
        crate::recent_folders::list(cx)
            .into_iter()
            .filter(|location| !listed(location))
            .map(|location| {
                let (name, path) = (location.name(), location.to_string());
                Entry {
                    section: Section::Recent,
                    keywords: path.clone(),
                    label: name.into(),
                    detail: Some(path.into()),
                    icon: Icon::Folder,
                    target: Target::Go(location),
                }
            }),
    );
    entries
}

/// The key that runs `action` where `focus` is, written as Windows does ("Ctrl+Shift+T").
fn shortcut(action: &dyn Action, focus: &FocusHandle, window: &Window) -> Option<String> {
    let binding = window.highest_precedence_binding_for_action_in(action, focus)?;
    let keys = crate::shortcut_list::written(&binding);
    (!keys.is_empty()).then_some(keys)
}
