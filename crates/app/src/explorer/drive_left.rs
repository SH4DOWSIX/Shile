//! A tab showing a drive that leaves (ejected, pulled out, or a disc drive's tray opened) goes to
//! the Home page instead of staying on a folder that can't be read (owner, 2026-12-04; Explorer
//! closes its windows on the drive). Back still leads to the folder, for when the drive returns.

use gpui::{Context, Subscription, Window};
use shile_core::navigation::Root;
use shile_core::{Location, Place};

use super::ExplorerView;
use crate::places::{DrivesLeft, Places};

/// Makes the view go Home when its drive leaves.
pub(super) fn follow(window: &mut Window, cx: &mut Context<ExplorerView>) -> Subscription {
    cx.subscribe_in(
        &Places::global(cx),
        window,
        |view, _, DrivesLeft(letters), window, cx| {
            if view.place().folder().is_some_and(|f| is_on(f, letters)) {
                view.navigate(Place::Home, window, cx);
            }
        },
    )
}

/// Whether `folder` is on one of the drives `letters`.
fn is_on(folder: &Location, letters: &[char]) -> bool {
    match folder.root() {
        Root::Drive(letter) => letters.iter().any(|l| l.eq_ignore_ascii_case(letter)),
        Root::Server(_) | Root::Share { .. } => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(path: &str) -> Location {
        Location::parse(path, None).expect("a location")
    }

    #[test]
    fn only_folders_on_a_drive_that_left_are_affected() {
        assert!(is_on(&at(r"H:\"), &['H']));
        assert!(is_on(&at(r"H:\photos\2024"), &['D', 'H']));
        assert!(!is_on(&at(r"C:\Users"), &['H']));
        assert!(!is_on(&at(r"\\nas\share"), &['H']));
    }
}
