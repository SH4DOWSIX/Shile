//! Choosing a new key for a command on the Shortcuts category (Phase 6 task 8): from the click on
//! its keys until new ones are pressed, every press in that window comes here first and does
//! nothing else, so even Ctrl+W can be chosen without closing the tab.
//!
//! It ends when a free key is pressed, with Escape, with a click anywhere else, and when the
//! window or the page goes away. A key another command has is asked about first
//! ([`Trouble::Taken`]).

use gpui::{App, Context, Global, KeystrokeEvent, OperatingSystem, Subscription, Window, WindowId};
use shile_core::shortcuts::{self, key};

use super::SettingsPage;
use crate::strings::shortcuts as text;
use crate::{custom_keys, settings, shortcut_list};

/// The key being chosen.
pub struct Capture {
    window: WindowId,
    /// Which command, in [`custom_keys::all`].
    pub command: usize,
    /// The key to be replaced; none adds one.
    pub replacing: Option<String>,
    /// Ctrl+K was pressed: the second key comes next.
    pub after_lead: bool,
    pub trouble: Option<Trouble>,
    _keys: Subscription,
}

/// Why the keys last pressed weren't taken at once.
#[derive(Clone)]
pub enum Trouble {
    /// They can't be used: what to say about it.
    No(String),
    /// Another command has them and can give them up.
    Taken { key: String, says: String },
}

#[derive(Default)]
struct Current(Option<Capture>);

impl Global for Current {}

/// Draws the page again whenever this changes.
pub fn observe(cx: &mut Context<SettingsPage>) -> Subscription {
    cx.default_global::<Current>();
    cx.observe_global::<Current>(|_, cx| cx.notify())
}

/// The key being chosen for the command at `index` of [`custom_keys::all`] in this window.
pub fn of<'a>(index: usize, window: &Window, cx: &'a App) -> Option<&'a Capture> {
    let capture = cx.try_global::<Current>()?.0.as_ref()?;
    (capture.command == index && capture.window == window.window_handle().window_id())
        .then_some(capture)
}

/// Waits for new keys for `command`, in place of `replacing` or beside its others.
pub fn start(command: usize, replacing: Option<String>, window: &Window, cx: &mut App) {
    let keys = cx.intercept_keystrokes(pressed);
    cx.set_global(Current(Some(Capture {
        window: window.window_handle().window_id(),
        command,
        replacing,
        after_lead: false,
        trouble: None,
        _keys: keys,
    })));
}

/// Leaves everything as it was.
pub fn stop(cx: &mut App) {
    if cx.try_global::<Current>().is_some_and(|c| c.0.is_some()) {
        cx.set_global(Current(None));
    }
}

/// Every press in any window, before anything else hears it.
fn pressed(event: &KeystrokeEvent, window: &mut Window, cx: &mut App) {
    let here = window.window_handle().window_id();
    let Some(capture) = cx.global::<Current>().0.as_ref() else {
        return;
    };
    if capture.window != here {
        return;
    }
    let (command, after_lead) = (capture.command, capture.after_lead);
    cx.stop_propagation();
    let press = event.keystroke.unparse(OperatingSystem::Windows);
    match key::hear(&press, after_lead) {
        None => {}
        Some(key::Heard::Cancel) => stop(cx),
        Some(key::Heard::Lead) => change(cx, |capture| {
            capture.after_lead = true;
            capture.trouble = None;
        }),
        Some(key::Heard::Key(key)) => match judge(command, &key, cx) {
            Ok(key) => take(&key, cx),
            Err(trouble) => change(cx, |capture| {
                capture.after_lead = false;
                capture.trouble = Some(trouble);
            }),
        },
    }
}

fn change(cx: &mut App, change: impl FnOnce(&mut Capture)) {
    if let Some(capture) = cx.global_mut::<Current>().0.as_mut() {
        change(capture);
    }
}

/// Whether `command` can simply have `key`.
fn judge(command: usize, key: &str, cx: &App) -> Result<String, Trouble> {
    let all = custom_keys::all(cx);
    let Some(wanting) = all.get(command) else {
        return Err(Trouble::No(String::new()));
    };
    let key = shortcuts::allowed(wanting, key).map_err(|why| {
        let shown = key::canonical(key).unwrap_or_else(|| key.to_owned());
        Trouble::No(text::refused(&shortcut_list::write_key(&shown), why))
    })?;
    let Some(holder) = custom_keys::holder(&key, cx).filter(|&holder| holder != command) else {
        return Ok(key);
    };
    let shown = shortcut_list::write_key(&key);
    let name = shortcut_list::groups()
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| custom_keys::id(row.action()) == all[holder].id)
        .map(|row| row.text.label);
    Err(match name {
        Some(name) if !all[holder].fixed => Trouble::Taken {
            says: text::taken(&shown, name),
            key,
        },
        name => Trouble::No(text::taken_for_good(&shown, name)),
    })
}

/// Gives the command being changed `key`, whoever has it now, and is done.
pub fn take(key: &str, cx: &mut App) {
    let Some(capture) = cx.global_mut::<Current>().0.take() else {
        return;
    };
    let all = custom_keys::all(cx).to_vec();
    settings::update(cx, |s| {
        let replacing = capture.replacing.as_deref();
        s.shortcuts.give(&all, capture.command, replacing, key);
    });
}

/// Takes the key being replaced away from its command, and is done.
pub fn remove(cx: &mut App) {
    let Some(capture) = cx.global_mut::<Current>().0.take() else {
        return;
    };
    let Some(key) = capture.replacing else { return };
    let all = custom_keys::all(cx).to_vec();
    settings::update(cx, |s| {
        s.shortcuts.take_away(&all, capture.command, &key);
    });
}
