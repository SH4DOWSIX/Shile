//! What a drag and drop of files does (Phase 3 task 9): move, copy or make shortcuts, by
//! Explorer's rules, or nothing at all where a drop isn't safe or makes no sense.
//!
//! - **Plain drag**: items on the same drive as the folder they're dropped into are moved; from
//!   another drive (or another computer) they're copied.
//! - **Ctrl** copies, **Shift** moves, **Alt** or **Ctrl+Shift** makes shortcuts.
//! - The program the drag came from says what it allows ([`Effects`]): a plain drag falls back to
//!   another effect it allows (copy, then move, then shortcut); one forced with a key doesn't.
//! - **Refused** ([`Effect::None`]): moving items into the folder they're already in, putting a
//!   folder inside itself (a shortcut to it is fine), and anything inside the Recycle Bin's
//!   hidden folders (items there are brought back with the Recycle Bin's own Restore, never by
//!   moving its inner files). A whole drive or share can only get a shortcut.
//!
//! Drags Shile leaves to Windows' own drop handler ([`handed_over`] items, and drags with no plain
//! file list) only get a likely effect for the pointer ([`for_windows`]): Windows decides.
//!
//! The right mouse button doesn't change the effect: it only means a menu asks first
//! (`app::drag_drop`), offering what [`offer`] gives, with this effect as its default.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf, Prefix};

use crate::file_ops::{Request, paths};

/// One thing a drop can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Effect {
    /// Nothing: the drop is refused.
    None,
    Copy,
    Move,
    /// Shortcuts to the items are made in the folder.
    Link,
}

/// The effects a drag's source allows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effects {
    pub copy: bool,
    pub moving: bool,
    pub link: bool,
}

impl Effects {
    /// Every effect (what Shile's own drags and Explorer's allow).
    pub const ALL: Self = Self {
        copy: true,
        moving: true,
        link: true,
    };

    /// Copies only (items taken out of an archive: Shile's own passing copies, so neither a move
    /// nor a shortcut to them would last).
    pub const COPY_ONLY: Self = Self {
        copy: true,
        moving: false,
        link: false,
    };

    /// Shortcuts only (a drive or a computer's share: Explorer offers nothing else for them).
    pub const LINK_ONLY: Self = Self {
        copy: false,
        moving: false,
        link: true,
    };

    /// Whether `effect` is among them (never [`Effect::None`]).
    pub fn allows(self, effect: Effect) -> bool {
        match effect {
            Effect::None => false,
            Effect::Copy => self.copy,
            Effect::Move => self.moving,
            Effect::Link => self.link,
        }
    }
}

/// The keys and mouse button held during a drag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// The drag is made with the right mouse button (a menu asks on drop).
    pub right_button: bool,
}

/// What dropping `sources` into the folder `target` does, with `keys` held, when the drag's source
/// allows `allowed`.
pub fn choose(sources: &[PathBuf], target: &Path, keys: Keys, allowed: Effects) -> Effect {
    if !droppable(sources, target) {
        return Effect::None;
    }
    // A whole drive or share can only be linked to, as in Explorer.
    let allowed = if sources.iter().any(|s| s.parent().is_none()) {
        Effects {
            link: allowed.link,
            ..Effects::default()
        }
    } else {
        allowed
    };
    let effect = match forced(keys) {
        Some(effect) if allowed.allows(effect) => effect,
        Some(_) => return Effect::None,
        None => {
            let usual = if sources.iter().all(|s| same_volume(s, target)) {
                Effect::Move
            } else {
                Effect::Copy
            };
            [usual, Effect::Copy, Effect::Move, Effect::Link]
                .into_iter()
                .find(|e| allowed.allows(*e))
                .unwrap_or(Effect::None)
        }
    };
    // A folder can't go inside itself (nor onto itself); a shortcut to it can.
    if effect != Effect::Link && sources.iter().any(|s| paths::is_within(target, s)) {
        return Effect::None;
    }
    // Moved into the folder they're already in, they'd stay where they are.
    if effect == Effect::Move && sources.iter().all(|s| in_folder(s, target)) {
        return Effect::None;
    }
    effect
}

/// The effect `keys` force, if any: Alt or Ctrl+Shift a shortcut, Ctrl a copy, Shift a move.
fn forced(keys: Keys) -> Option<Effect> {
    if keys.alt || (keys.ctrl && keys.shift) {
        Some(Effect::Link)
    } else if keys.ctrl {
        Some(Effect::Copy)
    } else if keys.shift {
        Some(Effect::Move)
    } else {
        None
    }
}

/// What the pointer shows over the folder `target` for a drag that Windows' own drop handler
/// will take ([`handed_over`] `sources`, or none for a drag with no plain file list): what the
/// keys force, else Explorer's usual (a move from the same drive, otherwise a copy), as the
/// source allows. Windows decides for itself on the drop; this is the likely outcome. Nothing
/// goes into the Recycle Bin's insides.
pub fn for_windows(sources: &[PathBuf], target: &Path, keys: Keys, allowed: Effects) -> Effect {
    if in_recycle_bin(target) {
        return Effect::None;
    }
    match forced(keys) {
        Some(effect) if allowed.allows(effect) => effect,
        Some(_) => Effect::None,
        None => {
            let usual = if !sources.is_empty() && sources.iter().all(|s| same_volume(s, target)) {
                Effect::Move
            } else {
                Effect::Copy
            };
            [usual, Effect::Copy, Effect::Move, Effect::Link]
                .into_iter()
                .find(|e| allowed.allows(*e))
                .unwrap_or(Effect::None)
        }
    }
}

/// Whether the files a drag carries are only **handed over** for the drop: every one sits
/// inside one of Windows' temporary folders (`temp_folders`) and the source didn't describe them
/// as shell items (Explorer and Shile always do). FileZilla (an empty placeholder folder its
/// add-on watches for) and 7-Zip (files it unpacked for the drag and deletes afterwards) work
/// this way; only Windows' own drop handler, used during the drop, serves them.
pub fn handed_over(sources: &[PathBuf], temp_folders: &[PathBuf], shell_items: bool) -> bool {
    !shell_items
        && !sources.is_empty()
        && sources.iter().all(|source| {
            temp_folders
                .iter()
                .any(|temp| paths::is_within(source, temp) && !paths::same(source, temp))
        })
}

/// What a right-button drag's menu offers when let go (Explorer's "Copy here", "Move here",
/// "Create shortcuts here"), in that order, and which of them is the usual one (shown in bold).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// The effects the menu offers, in the menu's order.
    pub effects: Vec<Effect>,
    /// The one a left-button drag would have done (or, where that does nothing, the first
    /// offered): the pointer shows it while dragging.
    pub usual: Effect,
}

/// What a right-button drop of `sources` into `target` offers, with `keys` held: each effect that
/// a drop forced to it would do. `None` when nothing can be done there.
pub fn offer(sources: &[PathBuf], target: &Path, keys: Keys, allowed: Effects) -> Option<Offer> {
    let forced = |key: Keys| choose(sources, target, key, allowed);
    let plain = Keys::default();
    let effects: Vec<Effect> = [
        (
            Effect::Copy,
            Keys {
                ctrl: true,
                ..plain
            },
        ),
        (
            Effect::Move,
            Keys {
                shift: true,
                ..plain
            },
        ),
        (Effect::Link, Keys { alt: true, ..plain }),
    ]
    .into_iter()
    .filter(|(effect, key)| forced(*key) == *effect)
    .map(|(effect, _)| effect)
    .collect();
    let first = *effects.first()?;
    let usual = Some(choose(sources, target, keys, allowed))
        .filter(|e| effects.contains(e))
        .unwrap_or(first);
    Some(Offer { effects, usual })
}

/// The change a drop of `sources` into `dest` with `effect` asks for (`None` for
/// [`Effect::None`]).
pub fn request(effect: Effect, sources: Vec<PathBuf>, dest: PathBuf) -> Option<Request> {
    Some(match effect {
        Effect::None => return None,
        Effect::Copy => Request::Copy { sources, dest },
        Effect::Move => Request::Move { sources, dest },
        Effect::Link => Request::Shortcuts {
            items: sources,
            dest,
        },
    })
}

/// What a drag of `sources` out of Shile offers the place it's dropped on: everything, except
/// that a whole drive or share (something with no folder above it) only offers a shortcut, as
/// in Explorer, so it can't be copied or moved wholesale by mistake. Nothing for no sources.
pub fn offered(sources: &[PathBuf]) -> Effects {
    if sources.is_empty() {
        Effects::default()
    } else if sources.iter().any(|s| s.parent().is_none()) {
        Effects::LINK_ONLY
    } else {
        Effects::ALL
    }
}

/// Whether `sources` may be dropped into `target` at all, whatever the effect.
fn droppable(sources: &[PathBuf], target: &Path) -> bool {
    !sources.is_empty() && !in_recycle_bin(target) && !sources.iter().any(|s| in_recycle_bin(s))
}

/// Whether `path` sits directly in `folder`.
fn in_folder(path: &Path, folder: &Path) -> bool {
    path.parent()
        .is_some_and(|parent| paths::same(parent, folder))
}

/// Whether `path` is inside a drive's hidden `$Recycle.Bin` folder (where Windows keeps deleted
/// items under made-up names).
fn in_recycle_bin(path: &Path) -> bool {
    path.components().any(|c| match c {
        Component::Normal(name) => paths::same_name(name, OsStr::new("$Recycle.Bin")),
        _ => false,
    })
}

/// Whether two paths are on the same drive (or the same network share).
pub fn same_volume(a: &Path, b: &Path) -> bool {
    match (volume(a), volume(b)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// The drive or share a path is on, ready to compare: "c:" or "\\server\share" in lower case.
fn volume(path: &Path) -> Option<String> {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return None;
    };
    let letter = |l: u8| format!("{}:", char::from(l.to_ascii_lowercase()));
    let share = |server: &OsStr, share: &OsStr| {
        format!(
            r"\\{}\{}",
            server.to_string_lossy(),
            share.to_string_lossy()
        )
        .to_lowercase()
    };
    match prefix.kind() {
        Prefix::Disk(l) | Prefix::VerbatimDisk(l) => Some(letter(l)),
        Prefix::UNC(server, name) | Prefix::VerbatimUNC(server, name) => Some(share(server, name)),
        Prefix::Verbatim(_) | Prefix::DeviceNS(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    const PLAIN: Keys = Keys {
        ctrl: false,
        shift: false,
        alt: false,
        right_button: false,
    };
    const CTRL: Keys = Keys {
        ctrl: true,
        ..PLAIN
    };
    const SHIFT: Keys = Keys {
        shift: true,
        ..PLAIN
    };
    const ALT: Keys = Keys { alt: true, ..PLAIN };
    const CTRL_SHIFT: Keys = Keys {
        ctrl: true,
        shift: true,
        ..PLAIN
    };

    fn plain(sources: &[&str], target: &str) -> Effect {
        choose(&paths(sources), Path::new(target), PLAIN, Effects::ALL)
    }

    #[test]
    fn items_from_an_archive_are_only_ever_copied() {
        let sources = paths(&[r"C:\a\x.txt"]);
        let at = |keys| choose(&sources, Path::new(r"C:\b"), keys, Effects::COPY_ONLY);
        assert_eq!(at(PLAIN), Effect::Copy, "even on the same drive");
        let shift = Keys {
            shift: true,
            ..PLAIN
        };
        assert_eq!(at(shift), Effect::None);
    }

    #[test]
    fn drags_out_offer_everything_but_drives_and_shares_only_shortcuts() {
        assert_eq!(offered(&paths(&[r"C:\a\x.txt", r"C:\a\y"])), Effects::ALL);
        assert_eq!(offered(&paths(&[r"C:\"])), Effects::LINK_ONLY);
        assert_eq!(offered(&paths(&[r"\\nas\share"])), Effects::LINK_ONLY);
        assert_eq!(offered(&paths(&[r"\\nas\share\x.txt"])), Effects::ALL);
        assert_eq!(offered(&paths(&[r"C:\a", r"D:\"])), Effects::LINK_ONLY);
        assert_eq!(offered(&[]), Effects::default());
        // A drive dropped into a folder gets a shortcut, whatever its source offers.
        let drive = paths(&[r"D:\"]);
        assert_eq!(
            choose(&drive, Path::new(r"C:\b"), PLAIN, offered(&drive)),
            Effect::Link
        );
        assert_eq!(
            choose(&drive, Path::new(r"D:\b"), PLAIN, Effects::ALL),
            Effect::Link
        );
        assert_eq!(
            choose(&drive, Path::new(r"C:\b"), CTRL, Effects::ALL),
            Effect::None
        );
    }

    #[test]
    fn each_effect_asks_for_its_change() {
        let (sources, dest) = (paths(&[r"C:\a\x.txt"]), PathBuf::from(r"C:\b"));
        let ask = |effect| request(effect, sources.clone(), dest.clone());
        assert_eq!(ask(Effect::None), None);
        assert!(matches!(ask(Effect::Copy), Some(Request::Copy { .. })));
        assert!(matches!(ask(Effect::Move), Some(Request::Move { .. })));
        assert_eq!(
            ask(Effect::Link),
            Some(Request::Shortcuts {
                items: sources.clone(),
                dest: dest.clone()
            })
        );
    }

    #[test]
    fn same_drive_moves_and_another_drive_copies() {
        assert_eq!(plain(&[r"C:\a\x.txt"], r"C:\b"), Effect::Move);
        assert_eq!(plain(&[r"c:\a\x.txt"], r"C:\B"), Effect::Move);
        assert_eq!(plain(&[r"D:\a\x.txt"], r"C:\b"), Effect::Copy);
        assert_eq!(plain(&[r"\\nas\share\x.txt"], r"C:\b"), Effect::Copy);
        assert_eq!(
            plain(&[r"\\NAS\Share\x.txt"], r"\\nas\share\b"),
            Effect::Move
        );
        assert_eq!(
            plain(&[r"\\nas\other\x.txt"], r"\\nas\share\b"),
            Effect::Copy
        );
        // Long-path forms are the same drive as the plain ones.
        assert_eq!(plain(&[r"\\?\C:\a\x.txt"], r"C:\b"), Effect::Move);
        // One item from another drive makes the whole drop a copy.
        assert_eq!(plain(&[r"C:\a\x.txt", r"D:\y.txt"], r"C:\b"), Effect::Copy);
    }

    #[test]
    fn keys_force_the_effect() {
        let one = paths(&[r"C:\a\x.txt"]);
        let to = |keys| choose(&one, Path::new(r"D:\b"), keys, Effects::ALL);
        assert_eq!(to(CTRL), Effect::Copy);
        assert_eq!(to(SHIFT), Effect::Move);
        assert_eq!(to(ALT), Effect::Link);
        assert_eq!(to(CTRL_SHIFT), Effect::Link);
        // The right button alone changes nothing (a menu asks instead).
        let right = Keys {
            right_button: true,
            ..PLAIN
        };
        assert_eq!(to(right), Effect::Copy);
    }

    #[test]
    fn the_source_decides_what_is_allowed() {
        let one = paths(&[r"C:\a\x.txt"]);
        let copy_only = Effects {
            copy: true,
            ..Effects::default()
        };
        // A plain drag falls back to what's allowed; a forced one doesn't.
        assert_eq!(
            choose(&one, Path::new(r"C:\b"), PLAIN, copy_only),
            Effect::Copy
        );
        assert_eq!(
            choose(&one, Path::new(r"C:\b"), SHIFT, copy_only),
            Effect::None
        );
        let link_only = Effects {
            link: true,
            ..Effects::default()
        };
        assert_eq!(
            choose(&one, Path::new(r"C:\b"), PLAIN, link_only),
            Effect::Link
        );
        assert_eq!(
            choose(&one, Path::new(r"C:\b"), PLAIN, Effects::default()),
            Effect::None
        );
    }

    #[test]
    fn moving_into_the_same_folder_does_nothing() {
        assert_eq!(plain(&[r"C:\a\x.txt", r"C:\a\y"], r"C:\A"), Effect::None);
        assert_eq!(plain(&[r"C:\a\x.txt"], r"C:\a\"), Effect::None);
        // Copying there makes "x - Copy.txt", as in Explorer; a shortcut is fine too.
        let one = paths(&[r"C:\a\x.txt"]);
        assert_eq!(
            choose(&one, Path::new(r"C:\a"), CTRL, Effects::ALL),
            Effect::Copy
        );
        assert_eq!(
            choose(&one, Path::new(r"C:\a"), ALT, Effects::ALL),
            Effect::Link
        );
        // Some from elsewhere: those move, the rest are left where they are.
        assert_eq!(
            plain(&[r"C:\a\x.txt", r"C:\b\y.txt"], r"C:\a"),
            Effect::Move
        );
    }

    #[test]
    fn a_folder_never_goes_inside_itself() {
        assert_eq!(plain(&[r"C:\a"], r"C:\a"), Effect::None);
        assert_eq!(plain(&[r"C:\a"], r"C:\A\inner\deeper"), Effect::None);
        assert_eq!(plain(&[r"C:\x.txt", r"C:\a"], r"C:\a\inner"), Effect::None);
        let one = paths(&[r"C:\a"]);
        assert_eq!(
            choose(&one, Path::new(r"C:\a\inner"), CTRL, Effects::ALL),
            Effect::None
        );
        // A folder whose name merely starts the same is somewhere else.
        assert_eq!(plain(&[r"C:\a"], r"C:\ab"), Effect::Move);
        // A shortcut to a folder can go inside it (only when asked for).
        assert_eq!(
            choose(&one, Path::new(r"C:\a\inner"), ALT, Effects::ALL),
            Effect::Link
        );
    }

    #[test]
    fn the_right_drag_menu_offers_what_a_forced_drop_would_do() {
        let right = Keys {
            right_button: true,
            ..PLAIN
        };
        let offer_for = |sources: &[&str], target: &str, keys, allowed| {
            offer(&paths(sources), Path::new(target), keys, allowed)
        };
        let all = vec![Effect::Copy, Effect::Move, Effect::Link];
        // Same drive: everything, moving in bold.
        let same = offer_for(&[r"C:\a\x.txt"], r"C:\b", right, Effects::ALL).expect("offer");
        assert_eq!(same.effects, all);
        assert_eq!(same.usual, Effect::Move);
        // Another drive: copying in bold; keys held change the bold one.
        let other = offer_for(&[r"C:\a\x.txt"], r"D:\b", right, Effects::ALL).expect("offer");
        assert_eq!(other.usual, Effect::Copy);
        let alt = Keys { alt: true, ..right };
        let linked = offer_for(&[r"C:\a\x.txt"], r"D:\b", alt, Effects::ALL).expect("offer");
        assert_eq!(linked.usual, Effect::Link);
        // Its own folder: no moving; the usual one is then the first offered.
        let home = offer_for(&[r"C:\a\x.txt"], r"C:\a", right, Effects::ALL).expect("offer");
        assert_eq!(home.effects, vec![Effect::Copy, Effect::Link]);
        assert_eq!(home.usual, Effect::Copy);
        // A folder into itself: only a shortcut. A drive: only a shortcut.
        let inside = offer_for(&[r"C:\a"], r"C:\a\in", right, Effects::ALL).expect("offer");
        assert_eq!(inside.effects, vec![Effect::Link]);
        assert_eq!(inside.usual, Effect::Link);
        let drive = offer_for(&[r"D:\"], r"C:\b", right, Effects::ALL).expect("offer");
        assert_eq!(drive.effects, vec![Effect::Link]);
        // What the source allows is all that's offered.
        let copy_only = Effects {
            copy: true,
            ..Effects::default()
        };
        let limited = offer_for(&[r"C:\a\x.txt"], r"C:\b", right, copy_only).expect("offer");
        assert_eq!(limited.effects, vec![Effect::Copy]);
        assert_eq!(limited.usual, Effect::Copy);
        // Nothing to offer: no menu.
        assert_eq!(offer_for(&[], r"C:\b", right, Effects::ALL), None);
        assert_eq!(
            offer_for(&[r"C:\a\x.txt"], r"C:\$Recycle.Bin\x", right, Effects::ALL),
            None
        );
    }

    #[test]
    fn items_in_a_temporary_folder_not_described_as_shell_items_are_handed_over() {
        let temp = paths(&[
            r"C:\Users\me\AppData\Local\Temp",
            r"C:\Users\ME~1\AppData\Local\Temp",
        ]);
        let fz = paths(&[r"C:\Users\me\AppData\Local\Temp\fz3-123"]);
        assert!(handed_over(&fz, &temp, false));
        // Explorer (and Shile) describe their items as shell items.
        assert!(!handed_over(&fz, &temp, true));
        // The short form of the same folder, in other letter case.
        let short = paths(&[r"c:\users\me~1\appdata\local\temp\7zE1\a.txt"]);
        assert!(handed_over(&short, &temp, false));
        // One item elsewhere: an ordinary drop.
        let mixed = paths(&[r"C:\Users\me\AppData\Local\Temp\a", r"C:\Data\b"]);
        assert!(!handed_over(&mixed, &temp, false));
        // The temporary folder itself, a lookalike beside it, and nothing at all.
        assert!(!handed_over(&temp[..1], &temp, false));
        let beside = paths(&[r"C:\Users\me\AppData\Local\Temporary\a"]);
        assert!(!handed_over(&beside, &temp, false));
        assert!(!handed_over(&[], &temp, false));
    }

    #[test]
    fn drops_for_windows_show_a_copy_unless_keys_say_otherwise() {
        let folder = Path::new(r"D:\Inbox");
        let plain = Keys::default();
        let none: &[PathBuf] = &[];
        assert_eq!(for_windows(none, folder, plain, Effects::ALL), Effect::Copy);
        // Handed-over files on the same drive are moved, as Explorer does.
        let same = paths(&[r"D:\Temp\7zE1\a.txt"]);
        assert_eq!(
            for_windows(&same, folder, plain, Effects::ALL),
            Effect::Move
        );
        let other = paths(&[r"C:\Temp\7zE1\a.txt"]);
        assert_eq!(
            for_windows(&other, folder, plain, Effects::ALL),
            Effect::Copy
        );
        let move_only = Effects {
            moving: true,
            ..Effects::default()
        };
        assert_eq!(for_windows(none, folder, plain, move_only), Effect::Move);
        let shift = Keys {
            shift: true,
            ..plain
        };
        assert_eq!(for_windows(none, folder, shift, Effects::ALL), Effect::Move);
        let alt = Keys { alt: true, ..plain };
        assert_eq!(for_windows(none, folder, alt, move_only), Effect::None);
        assert_eq!(
            for_windows(none, folder, plain, Effects::default()),
            Effect::None
        );
        let bin = Path::new(r"C:\$Recycle.Bin\S-1-5");
        assert_eq!(for_windows(none, bin, plain, Effects::ALL), Effect::None);
    }

    #[test]
    fn the_recycle_bin_insides_are_never_dropped() {
        assert_eq!(
            plain(&[r"C:\$Recycle.Bin\S-1-5-21\$RABC.txt"], r"C:\b"),
            Effect::None
        );
        assert_eq!(
            plain(&[r"C:\a\x.txt"], r"C:\$RECYCLE.BIN\S-1"),
            Effect::None
        );
    }

    #[test]
    fn nothing_is_never_dropped_and_whole_drives_only_get_shortcuts() {
        assert_eq!(plain(&[], r"C:\b"), Effect::None);
        assert_eq!(plain(&[r"D:\"], r"C:\b"), Effect::Link);
        let only_moves = Effects {
            moving: true,
            ..Effects::default()
        };
        assert_eq!(
            choose(&paths(&[r"D:\"]), Path::new(r"C:\b"), PLAIN, only_moves),
            Effect::None
        );
    }
}
