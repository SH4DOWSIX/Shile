//! The user's own shortcuts at work (Phase 6 task 8): installs every shortcut at start-up, and
//! again whenever one is changed, so a change works at once in every window.
//!
//! Which command has which key is worked out in `shile_core::shortcuts` from Shile's own keys
//! ([`crate::keymap::defaults`]) and the user's changes (a setting). Here those answers become
//! GPUI's bindings. A command keeps its places whatever its key: where it worked before, it works
//! still, and text fields stay as safe from it as they were ([`bound`]).
//!
//! Some keys can't be changed: Windows' own for editing ([`is_fixed`]; messages all over Shile
//! promise that Ctrl+Z undoes), runs of keys (Ctrl+1 to Ctrl+8), and the list's arrows and Escape.

use std::rc::Rc;

use gpui::{
    Action, App, Context, Global, KeyBinding, KeyBindingContextPredicate, Subscription, Window,
};
use shile_core::shortcuts::{Command, key};

use crate::keymap::{self, EXPLORER, FIELD_KEYS, FIELDS, PANE, SHELL};
use crate::{settings, shortcut_list};

/// Every command's keys as they are now.
struct Shortcuts {
    /// What gpui-component bound for its own controls (text fields, menus): kept as it is.
    base: Vec<KeyBinding>,
    commands: Vec<Command>,
    /// The keys each of `commands` has.
    keys: Vec<Vec<String>>,
}

impl Global for Shortcuts {}

/// Installs the shortcuts. Call once, after the settings are loaded and gpui-component is ready.
pub fn init(cx: &mut App) {
    let base = cx.key_bindings().borrow().bindings().cloned().collect();
    cx.set_global(Shortcuts {
        base,
        commands: commands(),
        keys: Vec::new(),
    });
    apply(cx);
}

/// Installs the shortcuts again, as the settings now have them.
pub fn apply(cx: &mut App) {
    let custom = settings::current(cx).shortcuts.clone();
    let state = cx.global_mut::<Shortcuts>();
    state.keys = custom.resolve(&state.commands);
    let mut all = state.base.clone();
    let bound = bound(&state.commands, &state.keys);
    let own = bound
        .into_iter()
        .filter_map(|b| {
            KeyBinding::load(&b.key, b.action, b.place, false, None, cx)
                .inspect_err(|e| log::warn!("could not bind {}: {e}", b.key))
                .ok()
        })
        .collect();
    all.extend(keymap::with_ctrl_held(own, cx));
    cx.clear_key_bindings();
    cx.bind_keys(all);
}

/// Calls `on_change` whenever shortcuts change (for text that names a key and isn't drawn anew).
pub fn observe_in<V: 'static>(
    window: &Window,
    cx: &mut Context<V>,
    on_change: impl FnMut(&mut V, &mut Window, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global_in::<Shortcuts>(window, on_change)
}

/// Every command that has keys of its own.
pub fn all(cx: &App) -> &[Command] {
    &cx.global::<Shortcuts>().commands
}

/// Where `action`'s command is in [`all`].
pub fn index_of(action: &dyn Action, cx: &App) -> Option<usize> {
    let id = id(action);
    all(cx).iter().position(|command| command.id == id)
}

/// The keys the command at `index` of [`all`] has now, the familiar one first.
pub fn keys(index: usize, cx: &App) -> &[String] {
    cx.global::<Shortcuts>()
        .keys
        .get(index)
        .map_or(&[], Vec::as_slice)
}

/// Which command has `key` now.
pub fn holder(key: &str, cx: &App) -> Option<usize> {
    cx.global::<Shortcuts>()
        .keys
        .iter()
        .position(|keys| keys.iter().any(|k| k == key))
}

/// The name of `action`'s command in the settings file. A run of keys (Ctrl+1 to Ctrl+8) is one
/// command. Renaming an action loses the user's key for it: don't.
pub fn id(action: &dyn Action) -> String {
    let name = action.name();
    let name = name.rsplit("::").next().unwrap_or(name);
    if let Some(keymap::SortBy(key)) = action.as_any().downcast_ref() {
        return format!("{name}.{key:?}");
    }
    if let Some(keymap::ActivateTab(9)) = action.as_any().downcast_ref() {
        return format!("{name}.Last");
    }
    name.to_owned()
}

/// Windows' own keys for editing, the same in every program.
fn is_fixed(action: &dyn Action) -> bool {
    let fixed: [&dyn Action; 6] = [
        &keymap::Undo,
        &keymap::Redo,
        &keymap::CutSelected,
        &keymap::CopySelected,
        &keymap::PasteHere,
        &keymap::SelectAll,
    ];
    fixed.iter().any(|f| f.partial_eq(action))
}

/// Every command Shile has a key for: those in the list of shortcuts can be changed.
fn commands() -> Vec<Command> {
    let changeable: Vec<String> = shortcut_list::groups()
        .iter()
        .flat_map(|group| &group.rows)
        .filter(|row| matches!(row.keys, shortcut_list::Keys::Of(_)) && !is_fixed(row.action()))
        .map(|row| id(row.action()))
        .collect();
    let mut commands: Vec<Command> = Vec::new();
    // The familiar key of each is bound last.
    for binding in keymap::defaults().iter().rev().filter(|b| is_main(b)) {
        let (id, key) = (id(binding.action()), kept(binding));
        match commands.iter_mut().find(|command| command.id == id) {
            Some(command) if command.defaults.contains(&key) => {}
            Some(command) => command.defaults.push(key),
            None => commands.push(Command {
                fixed: !changeable.contains(&id),
                id,
                defaults: vec![key],
            }),
        }
    }
    commands
}

fn kept(binding: &KeyBinding) -> String {
    let key = shortcut_list::as_kept(binding);
    key::canonical(&key).unwrap_or(key)
}

/// Whether `binding` belongs to a part of the window that commands work in (not a card or field
/// with a few keys of its own).
fn is_main(binding: &KeyBinding) -> bool {
    binding
        .predicate()
        .is_some_and(|place| [SHELL, PANE, EXPLORER].contains(&place.to_string().as_str()))
}

/// The command whose key `binding` follows: its own, or for a card's "the same key closes it
/// again", the one that opens the card.
fn followed(binding: &KeyBinding, commands: &[Command]) -> Option<usize> {
    let id = if is_main(binding) {
        id(binding.action())
    } else {
        let action = binding.action();
        let opener: &dyn Action = if action.partial_eq(&keymap::CloseQuickLook) {
            &keymap::QuickLook
        } else if action.partial_eq(&keymap::CloseProperties) {
            &keymap::ShowProperties
        } else {
            return None;
        };
        id(opener)
    };
    let index = commands.iter().position(|command| command.id == id)?;
    commands[index]
        .defaults
        .contains(&kept(binding))
        .then_some(index)
}

/// A binding still to be made.
struct Bound {
    key: String,
    action: Box<dyn Action>,
    place: Option<Rc<KeyBindingContextPredicate>>,
}

/// Every binding with `keys` for `commands`, in the order they're bound.
fn bound(commands: &[Command], keys: &[Vec<String>]) -> Vec<Bound> {
    let mut all: Vec<Bound> = Vec::new();
    // The command, action and place of those already given their changed keys.
    let mut done: Vec<(String, Option<Rc<KeyBindingContextPredicate>>)> = Vec::new();
    let changed = |i: usize| !commands[i].fixed && keys[i] != commands[i].defaults;
    for binding in keymap::defaults() {
        let place = binding.predicate();
        let Some(index) = followed(&binding, commands).filter(|&i| changed(i)) else {
            all.push(Bound {
                key: shortcut_list::as_kept(&binding),
                action: binding.action().boxed_clone(),
                place,
            });
            continue;
        };
        let spot = (id(binding.action()), place.clone());
        if done.contains(&spot) {
            continue;
        }
        done.push(spot);
        // The familiar one last, as in the keymap.
        for key in keys[index].iter().rev().flat_map(|key| key::forms(key)) {
            all.push(Bound {
                key,
                action: binding.action().boxed_clone(),
                place: place.clone(),
            });
        }
    }
    // Text fields keep a command's new key from the list behind them if they kept its old one, or
    // if the key means something to them (see `keymap::defaults`).
    for (command, keys) in commands.iter().zip(keys) {
        if command.fixed || *keys == command.defaults {
            continue;
        }
        let was_kept = command
            .defaults
            .iter()
            .any(|key| FIELD_KEYS.contains(&key.as_str()));
        let keep = keys
            .iter()
            .filter(|key| !FIELD_KEYS.contains(&key.as_str()))
            .filter(|key| was_kept || key::edits_text(key));
        for (key, field) in keep
            .flat_map(|key| key::forms(key))
            .flat_map(|key| FIELDS.map(|field| (key.clone(), field)))
        {
            all.push(Bound {
                key,
                action: Box::new(keymap::StayInField),
                place: KeyBindingContextPredicate::parse(field).ok().map(Rc::new),
            });
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use shile_core::shortcuts::CustomKeys;

    fn find(commands: &[Command], action: &dyn Action) -> usize {
        let id = id(action);
        commands.iter().position(|c| c.id == id).unwrap_or_default()
    }

    /// Gives each action its key in place of its familiar one, and binds everything.
    fn with(changes: &[(&dyn Action, &str)]) -> Vec<Bound> {
        let commands = commands();
        let mut custom = CustomKeys::default();
        for (action, key) in changes {
            let index = find(&commands, *action);
            let old = commands[index].defaults[0].clone();
            custom.give(&commands, index, Some(&old), key);
        }
        bound(&commands, &custom.resolve(&commands))
    }

    fn keys_of(bound: &[Bound], action: &dyn Action, place: &str) -> Vec<String> {
        bound
            .iter()
            .filter(|b| b.action.partial_eq(action))
            .filter(|b| b.place.as_ref().is_some_and(|p| p.to_string() == place))
            .map(|b| b.key.clone())
            .collect()
    }

    #[test]
    fn with_nothing_changed_every_key_is_shiles_own() {
        let commands = commands();
        let keys = CustomKeys::default().resolve(&commands);
        for (command, keys) in commands.iter().zip(&keys) {
            assert_eq!(&command.defaults, keys, "{}", command.id);
        }
        let bound = bound(&commands, &keys);
        let defaults = keymap::defaults();
        assert_eq!(bound.len(), defaults.len());
        for (bound, default) in bound.iter().zip(defaults) {
            assert_eq!(bound.key, shortcut_list::as_kept(&default));
            assert!(bound.action.partial_eq(default.action()));
            assert_eq!(bound.place, default.predicate());
        }
    }

    #[test]
    fn every_listed_command_is_known_by_a_name_of_its_own() {
        let commands = commands();
        let mut ids = Vec::new();
        for row in shortcut_list::groups().iter().flat_map(|g| &g.rows) {
            let id = id(row.action());
            assert!(commands.iter().any(|c| c.id == id), "{id}");
            assert!(!ids.contains(&id), "{id} twice");
            ids.push(id);
        }
        // The names in the settings file: these must never change.
        for id in ["NewTab", "SortBy.Name", "ActivateTab.Last", "DeleteForGood"] {
            assert!(ids.iter().any(|known| known == id), "{id}");
        }
    }

    #[test]
    fn standard_keys_and_runs_of_keys_are_fixed() {
        let commands = commands();
        let fixed: [&dyn Action; 7] = [
            &keymap::Undo,
            &keymap::PasteHere,
            &keymap::ActivateTab(3),
            &keymap::UseIcons(48),
            &keymap::MoveUp,
            &keymap::ClearFilter,
            &keymap::SelectAll,
        ];
        for action in fixed {
            assert!(commands[find(&commands, action)].fixed, "{}", id(action));
        }
        assert!(!commands[find(&commands, &keymap::DeleteSelected)].fixed);
        assert!(!commands[find(&commands, &keymap::ActivateTab(9))].fixed);
    }

    #[test]
    fn a_changed_key_works_where_the_old_one_did_and_the_old_one_stops() {
        let bound = with(&[(&keymap::NewTab, "f9")]);
        assert_eq!(keys_of(&bound, &keymap::NewTab, PANE), ["f9"]);
        assert!(!bound.iter().any(|b| b.key == "ctrl-t"));
    }

    #[test]
    fn a_key_given_away_is_bound_once() {
        let bound = with(&[(&keymap::NewTab, "ctrl-d")]);
        assert_eq!(keys_of(&bound, &keymap::NewTab, PANE), ["ctrl-d"]);
        assert!(keys_of(&bound, &keymap::ToggleFavorite, EXPLORER).is_empty());
    }

    #[test]
    fn the_same_key_still_closes_a_card_it_opens() {
        let bound = with(&[(&keymap::QuickLook, "f9"), (&keymap::ShowProperties, "f10")]);
        assert_eq!(
            keys_of(&bound, &keymap::CloseQuickLook, keymap::QUICK_LOOK),
            ["f9", "escape"]
        );
        assert_eq!(
            keys_of(&bound, &keymap::CloseProperties, keymap::PROPERTIES),
            ["escape", "f10"]
        );
    }

    #[test]
    fn text_fields_stay_safe_from_a_moved_delete() {
        let bound = with(&[
            (&keymap::DeleteSelected, "ctrl-j"),
            (&keymap::GoUp, "ctrl-backspace"),
            (&keymap::NewTab, "f9"),
        ]);
        for field in FIELDS {
            let kept = keys_of(&bound, &keymap::StayInField, field);
            for key in ["ctrl-j", "ctrl-backspace", "delete", "backspace"] {
                assert!(kept.iter().any(|k| k == key), "{key} in {field}");
            }
            assert!(!kept.iter().any(|k| k == "f9"));
        }
    }

    #[test]
    fn a_shifted_digit_is_bound_by_every_name() {
        let bound = with(&[(&keymap::NewTab, "ctrl-shift-8")]);
        assert_eq!(
            keys_of(&bound, &keymap::NewTab, PANE),
            ["ctrl-*", "ctrl-shift-8"]
        );
    }
}
