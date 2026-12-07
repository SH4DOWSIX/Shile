//! What the first window opens with (Phase 2 task 4): the "Start in" setting decides between the
//! Home page (task 8; the default), the tabs from last time, the user's own folder and a chosen
//! folder. Also what a new tab shows ([`NewTabShows`]).
//!
//! **Pinned tabs always come back**, whatever the setting: pinning a tab means keeping it. With
//! "Home page", "Your user folder" or "A chosen folder", that opens in a new tab after the pinned
//! ones and is chosen. With "Tabs from last time", every tab comes back and the one chosen last
//! time is chosen again. A remembered folder path that can't be read is dropped, and only one
//! settings tab is kept. If nothing is left, the Home page opens.

use serde::{Deserialize, Serialize};

use super::{SavedSide, Shows};
use crate::navigation::Location;

/// The "Start in" setting. Stored as `"home_page"`, `"last_tabs"`, `"home"` (the user's own
/// folder: its name from before the Home page existed) or `"folder"`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartIn {
    /// The Home page (owner's choice for the default, 2026-12-03).
    #[default]
    HomePage,
    /// The tabs that were open when Shile closed.
    LastTabs,
    /// The user's own folder.
    #[serde(rename = "home")]
    UserFolder,
    /// A folder the user chose (the `start_folder` setting); the user's folder until one is chosen.
    Folder,
}

impl StartIn {
    /// Every choice, in the order the UI offers them.
    pub const ALL: [Self; 4] = [
        Self::HomePage,
        Self::LastTabs,
        Self::UserFolder,
        Self::Folder,
    ];

    /// The name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::HomePage => "Home page",
            Self::LastTabs => "Tabs from last time",
            Self::UserFolder => "Your user folder",
            Self::Folder => "A chosen folder",
        }
    }

    /// The choice whose [`label`](Self::label) is `label` (a menu hands back the label picked).
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.label() == label)
    }
}

/// What a new tab shows (Ctrl+T, the `+` button). Stored as `"home_page"` or `"user_folder"`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NewTabShows {
    /// The Home page.
    #[default]
    HomePage,
    /// The user's own folder.
    UserFolder,
}

impl NewTabShows {
    /// Every choice, in the order the UI offers them.
    pub const ALL: [Self; 2] = [Self::HomePage, Self::UserFolder];

    /// The name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::HomePage => "Home page",
            Self::UserFolder => "Your user folder",
        }
    }

    /// The choice whose [`label`](Self::label) is `label`.
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.label() == label)
    }
}

/// What a tab opens with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartTab {
    Home,
    RecycleBin,
    Tagged(crate::tags::Tag),
    Folder(Location),
    Settings,
}

/// The tabs to open a side with: each with whether it's pinned (pinned ones first), and which is
/// chosen. Never empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartPlan {
    pub tabs: Vec<(StartTab, bool)>,
    pub active: usize,
}

/// Decides what a side opens with. `saved` is what it had last time (if anything), `chosen` the
/// "A chosen folder" setting's folder (if set) and `user_folder` the user's own folder.
pub fn plan_start(
    saved: Option<&SavedSide>,
    start_in: StartIn,
    chosen: Option<&Location>,
    user_folder: &Location,
) -> StartPlan {
    let mut tabs: Vec<(StartTab, bool)> = Vec::new();
    // Where last time's chosen tab ends up: its position if kept, else the next kept tab's
    // (`usize::MAX` until met, so a chosen position past the end means the last tab).
    let mut active = usize::MAX;
    if let Some(side) = saved {
        let mut kept_settings = false;
        for (index, tab) in side.tabs.iter().enumerate() {
            if index == side.active {
                active = tabs.len();
            }
            if start_in != StartIn::LastTabs && !tab.pinned {
                continue;
            }
            let opens = match &tab.shows {
                Shows::Home => StartTab::Home,
                Shows::RecycleBin => StartTab::RecycleBin,
                Shows::Tagged(tag) => StartTab::Tagged(*tag),
                Shows::Folder(path) => match read_path(path) {
                    Some(location) => StartTab::Folder(location),
                    None => continue,
                },
                Shows::Settings if kept_settings => continue,
                Shows::Settings => {
                    kept_settings = true;
                    StartTab::Settings
                }
            };
            tabs.push((opens, tab.pinned));
        }
    }
    // Pinned tabs sit at the left. They were saved that way, but a hand-edited file may not be.
    // (A stable sort; `order` says where each tab came from, to follow the chosen one.)
    let mut order: Vec<usize> = (0..tabs.len()).collect();
    order.sort_by_key(|&index| !tabs[index].1);
    let active = order.iter().position(|&index| index == active);
    let mut tabs: Vec<(StartTab, bool)> =
        order.into_iter().map(|index| tabs[index].clone()).collect();

    let start_tab = match start_in {
        StartIn::LastTabs if !tabs.is_empty() => None,
        StartIn::LastTabs | StartIn::HomePage => Some(StartTab::Home),
        StartIn::UserFolder => Some(StartTab::Folder(user_folder.clone())),
        StartIn::Folder => Some(StartTab::Folder(chosen.unwrap_or(user_folder).clone())),
    };
    if let Some(start_tab) = start_tab {
        tabs.push((start_tab, false));
        return StartPlan {
            active: tabs.len() - 1,
            tabs,
        };
    }
    // Last time's chosen tab, or (if it was dropped) the one after it, or the last.
    let active = active.unwrap_or(usize::MAX).min(tabs.len() - 1);
    StartPlan { tabs, active }
}

/// Reads a remembered folder path exactly as written: `%` signs are part of the name, not
/// variables to expand.
fn read_path(path: &str) -> Option<Location> {
    match Location::parse_with(path, None, &|_| None) {
        Ok(location) => Some(location),
        Err(e) => {
            log::warn!("a remembered tab's folder couldn't be read ({e:?}); dropped it");
            None
        }
    }
}
