//! Keeps the menu of Shile's taskbar button (Phase 7 task 3) current: the favorites, the folders
//! opened recently, and "New window". A click starts Shile with that folder, which then opens like
//! any folder asked for from outside ([`crate::launch`]).
//!
//! The menu is made again a moment after something in it changed, on a background thread, one at a
//! time. What the user took out of it there ("Remove from this list") stays out: a recent folder is
//! forgotten until it's opened again, a favorite stays a favorite but is marked as not for this menu.
//!
//! Which folders are listed is [`shile_core::jump_list`]'s, the talking to Windows
//! [`shile_platform::jump_list`]'s.

use std::time::Duration;

use gpui::{App, AppContext as _, Context, Entity, Global, Subscription, Task};
use shile_core::jump_list::{Folders, Item, is_among, opened_since};
use shile_core::launch::NEW_WINDOW;
use shile_core::recent_folders::RecentFolders;
use shile_platform::jump_list::{self, Wording};

use crate::places::Places;
use crate::strings::jump_list as text;
use crate::{favorites, kept_file, recent_folders, settings};

/// How long after a change the menu is made again, so a burst of changes is one.
const AFTER_CHANGE: Duration = Duration::from_secs(1);

const WORDING: Wording = Wording {
    favorites: text::FAVORITES,
    recent: text::RECENT,
    new_window: text::NEW_WINDOW,
    new_window_about: text::NEW_WINDOW_ABOUT,
    new_window_argument: NEW_WINDOW,
};

struct JumpList {
    /// What the menu was last made from.
    made: Option<Folders>,
    /// The next one, waiting or being made.
    making: Option<Task<()>>,
    _watching: [Subscription; 3],
}

/// Keeps the menu's keeper alive.
struct Keeper {
    _menu: Entity<JumpList>,
}

impl Global for Keeper {}

/// Makes the menu, and keeps it current from now on.
pub fn init(cx: &mut App) {
    let places = Places::global(cx);
    let menu = cx.new(|cx| {
        let mut menu = JumpList {
            made: None,
            making: None,
            _watching: [
                settings::observe(cx, JumpList::changed),
                kept_file::observe::<RecentFolders, _>(cx, JumpList::changed),
                cx.observe(&places, |menu: &mut JumpList, _, cx| menu.changed(cx)),
            ],
        };
        menu.changed(cx);
        menu
    });
    cx.set_global(Keeper { _menu: menu });
}

/// The folders for the menu, as things stand.
fn wanted(cx: &App) -> Folders {
    Folders {
        favorites: favorites::for_taskbar(cx).iter().map(Item::from).collect(),
        recent: recent_folders::list(cx).iter().map(Item::from).collect(),
    }
}

impl JumpList {
    /// Something in the menu may have changed. One already on its way looks again when it's done.
    fn changed(&mut self, cx: &mut Context<Self>) {
        if self.making.is_some() || self.made.as_ref() == Some(&wanted(cx)) {
            return;
        }
        self.making = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AFTER_CHANGE).await;
            let Ok(folders) = this.read_with(cx, |_, cx| wanted(cx)) else {
                return;
            };
            let (folders, removed) = cx
                .background_executor()
                .spawn(async move {
                    let removed = jump_list::set(&folders, &WORDING);
                    (folders, removed)
                })
                .await;
            let done = this.update(cx, |menu, cx| {
                let before = menu.made.take();
                let opened_again = match removed {
                    Ok(removed) => taken_out(&folders, before.as_ref(), &removed, cx),
                    Err(why) => {
                        log::warn!("couldn't make the taskbar button's menu: {why}");
                        false
                    }
                };
                // Windows refused those this once: the next menu, made straight away, has them.
                menu.made = (!opened_again).then_some(folders);
                menu.making = None;
                menu.changed(cx);
            });
            if done.is_err() {
                log::debug!("Shile closed while making the taskbar button's menu");
            }
        }));
    }
}

/// Remembers what the user took out of the menu (`removed`: the command lines), so it stays out.
/// Recent folders opened again since the menu was made (from `before`) aren't forgotten: says
/// whether there are any.
fn taken_out(
    folders: &Folders,
    before: Option<&Folders>,
    removed: &[String],
    cx: &mut App,
) -> bool {
    let opened_again = |item: &Item| {
        before.is_some_and(|before| opened_since(item, &before.recent, &folders.recent))
    };
    let listed_again = |item: &&Item| is_among(item, removed) && opened_again(item);
    let again: Vec<String> = folders
        .recent
        .iter()
        .filter(listed_again)
        .map(|item| item.path.clone())
        .collect();
    let gone = |items: &[Item]| -> Vec<String> {
        items
            .iter()
            .filter(|item| is_among(item, removed))
            .map(|item| item.path.clone())
            .collect()
    };
    let (gone_favorites, mut gone_recent) = (gone(&folders.favorites), gone(&folders.recent));
    gone_recent.retain(|path| !again.contains(path));
    if !gone_favorites.is_empty() {
        favorites::keep_off_taskbar(&gone_favorites, cx);
    }
    if !gone_recent.is_empty() {
        recent_folders::forget(&gone_recent, cx);
    }
    !again.is_empty()
}
