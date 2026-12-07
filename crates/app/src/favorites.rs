//! The favorites, for the rest of the app (Phase 2 task 6): what the sidebar shows, and every way
//! of changing them (the star button, Ctrl+D, dragging, the favorites' menu).
//!
//! The list itself lives in the settings (`shile_core::favorites`), so it is saved like any
//! setting and every window sees the same list. Windows' known folders are placed through
//! [`Places`]. Changing a favorite never touches the folder it points at.

use gpui::App;
use shile_core::Location;
use shile_core::favorites::{Favorites, Shown, Target};
use shile_core::places::KnownFolder;

use crate::places::Places;
use crate::{settings, strings};

/// Where Windows keeps each known folder, as far as it has said yet.
fn known_locations(cx: &App) -> impl Fn(KnownFolder) -> Option<Location> + use<> {
    let places = Places::global(cx).read(cx).known_folders().to_vec();
    move |folder| {
        places
            .iter()
            .find(|place| place.folder == folder)
            .map(|place| place.location.clone())
    }
}

/// The favorites the sidebar shows, in order.
pub fn shown(cx: &App) -> Vec<Shown> {
    settings::current(cx)
        .favorites
        .shown(&known_locations(cx), |folder| {
            strings::known_folder(folder).to_owned()
        })
}

/// The favorites for the taskbar button's menu: those shown, without the ones taken out there.
pub fn for_taskbar(cx: &App) -> Vec<Shown> {
    let favorites = &settings::current(cx).favorites;
    let mut shown = shown(cx);
    shown.retain(|favorite| !favorites.is_off_taskbar(favorite.index));
    shown
}

/// Leaves the favorites at `paths` out of the taskbar button's menu from now on.
pub fn keep_off_taskbar(paths: &[String], cx: &mut App) {
    let taken_out: Vec<usize> = shown(cx)
        .iter()
        .filter(|favorite| paths.contains(&favorite.location.to_string()))
        .map(|favorite| favorite.index)
        .collect();
    change(cx, |favorites| {
        for index in taken_out {
            favorites.keep_off_taskbar(index);
        }
    });
}

/// Whether the favorite at `index` is still `location` (the list may have changed while a menu
/// about it was open).
pub fn is_at(index: usize, location: &Location, cx: &App) -> bool {
    shown(cx)
        .iter()
        .any(|shown| shown.index == index && shown.location == *location)
}

/// Whether `location` is a favorite.
pub fn contains(location: &Location, cx: &App) -> bool {
    settings::current(cx)
        .favorites
        .position(location, &known_locations(cx))
        .is_some()
}

/// Adds `location` to the end of the favorites, or removes it if it's there (the star button and
/// Ctrl+D).
pub fn toggle(location: &Location, cx: &mut App) {
    let known = known_locations(cx);
    change(cx, |favorites| {
        favorites.toggle(location, &known);
    });
}

/// Adds each of `locations` in turn from position `at` (the end when `None`), keeping their
/// order; those already favorites are left where they are, and take no place.
pub fn add_all_at(locations: &[Location], at: Option<usize>, cx: &mut App) {
    let known = known_locations(cx);
    change(cx, |favorites| {
        let mut at = at;
        for location in locations {
            if favorites.add(location, at, &known) {
                at = at.map(|at| at + 1);
            }
        }
    });
}

/// Moves the favorite at `from` to position `to` (a favorite dragged to a new place).
pub fn move_to(from: usize, to: usize, cx: &mut App) {
    change(cx, |favorites| favorites.move_to(from, to));
}

/// Names the favorite at `index` `text` (blank: its folder's own name, `default_label`), if it
/// still points at `target` (the list may have changed while the name was being typed).
pub fn rename(index: usize, target: &Target, text: &str, default_label: &str, cx: &mut App) {
    change(cx, |favorites| {
        if favorites
            .list()
            .get(index)
            .is_some_and(|favorite| &favorite.target == target)
        {
            favorites.rename(index, text, default_label);
        }
    });
}

/// What the favorite at `index` points at.
pub fn target(index: usize, cx: &App) -> Option<Target> {
    settings::current(cx)
        .favorites
        .list()
        .get(index)
        .map(|favorite| favorite.target.clone())
}

/// Whether any of Windows' main folders has been removed from the favorites.
pub fn can_restore_known(cx: &App) -> bool {
    settings::current(cx).favorites.can_restore_known()
}

/// Brings back Windows' main folders that were removed.
pub fn restore_known(cx: &mut App) {
    change(cx, Favorites::restore_known);
}

fn change(cx: &mut App, edit: impl FnOnce(&mut Favorites)) {
    settings::update(cx, |settings| edit(&mut settings.favorites));
}
