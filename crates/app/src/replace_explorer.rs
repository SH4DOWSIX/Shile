//! The setting that makes folders open with Shile instead of File Explorer (Phase 7 task 2): Win+E,
//! folders opened by other apps, folder shortcuts. Off until the user turns it on.
//!
//! Windows is changed first and the setting only once that worked, so the switch always says how
//! things are. At start-up the two are compared ([`begin`]): another app may have taken over, or
//! Shile may have been moved. Both happen on a background thread, one at a time.
//!
//! What's changed in Windows, and putting it back, is [`shile_core::replace_explorer`]'s.

use gpui::{App, AppContext as _, Global, SharedString};
use gpui_component::{WindowExt as _, notification::Notification};
use shile_core::data_folder::app_data_dir;
use shile_core::replace_explorer::{settle, turn_off, turn_off_for, turn_on};
use shile_core::settings::store::SettingsStore;
use shile_platform::registry::{self, CurrentUser};

use crate::strings::replace_explorer as text;
use crate::{settings, windows};

/// There while Windows is being looked at or changed.
struct Busy;

impl Global for Busy {}

/// Whether folders open with Shile.
pub fn is_on(cx: &App) -> bool {
    settings::current(cx).replace_explorer
}

/// At start-up, once the windows are open: makes Windows and the setting agree.
pub fn begin(cx: &mut App) {
    let wanted = is_on(cx);
    run(
        cx,
        move |program, owner| {
            let exists = |program: &str| std::path::Path::new(program).exists();
            settle(&CurrentUser::default(), wanted, program, owner, &exists)
        },
        move |result, cx| match result {
            Ok(on) if on != wanted => {
                settings::update(cx, |s| s.replace_explorer = on);
                tell(text::LOST_TITLE, text::LOST.into(), cx);
            }
            Ok(_) => {}
            Err(why) => log::warn!("couldn't check what opens folders: {why}"),
        },
    );
}

/// Makes folders open with Shile (`on`) or as before. Says so if Windows refuses.
pub fn set(on: bool, cx: &mut App) {
    run(
        cx,
        move |program, owner| {
            let registry = CurrentUser::default();
            let done = if on {
                turn_on(&registry, program, owner)
            } else {
                turn_off(&registry, owner)
            };
            registry::tell_windows();
            done
        },
        move |result, cx| match result {
            Ok(()) => settings::update(cx, |s| s.replace_explorer = on),
            Err(why) => {
                log::error!("couldn't change what opens folders: {why}");
                tell(text::COULDNT_TITLE, text::couldnt(on, &why).into(), cx);
            }
        },
    );
}

/// Puts Windows back if folders open with this program, which is about to be uninstalled. No window
/// is open: run before GPUI starts ([`crate::uninstall`]).
pub fn give_back() -> Result<(), String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    if !turn_off_for(&CurrentUser::default(), &program.to_string_lossy())? {
        return Ok(());
    }
    registry::tell_windows();
    // The settings may be kept for a later Shile, which shouldn't think it lost the folders.
    if let Some(store) = SettingsStore::default_dir().map(SettingsStore::in_dir) {
        let mut settings = store.load().value;
        settings.replace_explorer = false;
        if let Err(e) = store.save(1, &settings) {
            log::warn!("couldn't note that folders no longer open with Shile: {e}");
        }
    }
    Ok(())
}

/// Runs `work` (given this program and its data folder) in the background, then `then`. Does
/// nothing while an earlier one is still running.
fn run<T: Send + 'static>(
    cx: &mut App,
    work: impl FnOnce(&str, &str) -> Result<T, String> + Send + 'static,
    then: impl FnOnce(Result<T, String>, &mut App) + 'static,
) {
    if cx.has_global::<Busy>() {
        return;
    }
    cx.set_global(Busy);
    let working = cx.background_spawn(async move {
        let program = std::env::current_exe().map_err(|e| e.to_string())?;
        let owner = app_data_dir().ok_or_else(|| "%APPDATA% isn't set".to_owned())?;
        // A path that isn't proper text couldn't be written down exactly.
        let program = program.to_str().ok_or("Shile's path can't be used")?;
        work(program, &owner.to_string_lossy())
    });
    cx.spawn(async move |cx| {
        let result = working.await;
        cx.update(|cx| {
            cx.remove_global::<Busy>();
            then(result, cx);
        });
    })
    .detach();
}

/// Shows a notice in the window used last.
fn tell(title: &'static str, message: SharedString, cx: &mut App) {
    let Some(front) = windows::front(cx) else {
        return;
    };
    let told = front.handle.update(cx, |_, window, cx| {
        window.push_notification(
            Notification::warning(message).title(title).autohide(false),
            cx,
        );
    });
    if told.is_err() {
        log::debug!("the window closed before its notice about opening folders");
    }
}
