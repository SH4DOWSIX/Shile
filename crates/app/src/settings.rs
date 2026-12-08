//! The app's live settings: read at start-up on a helper thread, changed only through [`update`],
//! and saved on a background thread after every change and once more when the app quits (the UI
//! thread never does I/O). Problems are shown to the user as notices, never only logged.
//!
//! The safe file handling (one-step replace, corrupt-file backups, retries) lives in
//! `shile_core::settings::store`; this module is just the glue to GPUI.

use std::sync::Arc;
use std::thread::JoinHandle;

use gpui::{App, Context, Global, SharedString, Subscription, Window};
use gpui_component::{WindowExt as _, notification::Notification};
use shile_core::Settings;
use shile_core::settings::{LoadProblem, SettingsStore};

use crate::strings;

/// What start-up read from disk.
pub struct Loaded {
    settings: Settings,
    store: Option<Arc<SettingsStore>>,
    problem: Option<LoadProblem>,
}

impl Loaded {
    /// The settings to start with.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }
}

/// Starts reading the settings file from `%APPDATA%\Shile` on a helper thread, so it overlaps
/// GPUI's own start-up. Collect the result with [`finish_loading`].
pub fn start_loading() -> std::io::Result<JoinHandle<Loaded>> {
    std::thread::Builder::new()
        .name("settings-load".into())
        .spawn(load)
}

/// Waits for [`start_loading`] to finish (only ever before the first window exists). Never fails:
/// any problem falls back to defaults.
pub fn finish_loading(loading: std::io::Result<JoinHandle<Loaded>>) -> Loaded {
    let joined = match loading {
        Ok(handle) => handle.join().ok(),
        Err(e) => {
            log::error!("could not start the settings thread ({e}); reading here instead");
            Some(load())
        }
    };
    joined.unwrap_or_else(|| {
        log::error!("reading settings crashed; using defaults without saving");
        Loaded {
            settings: Settings::default(),
            store: None,
            problem: Some(LoadProblem::Unreadable("internal error".into())),
        }
    })
}

fn load() -> Loaded {
    let Some(dir) = SettingsStore::default_dir() else {
        log::error!("%APPDATA% is not set; settings will not be saved this session");
        return Loaded {
            settings: Settings::default(),
            store: None,
            problem: Some(LoadProblem::NoSettingsFolder),
        };
    };
    let store = SettingsStore::in_dir(dir);
    let outcome = store.load();
    log::info!("settings file: {}", store.path().display());
    Loaded {
        settings: outcome.value,
        store: Some(Arc::new(store)),
        problem: outcome.problem,
    }
}

/// The current settings, app-wide.
struct AppSettings {
    current: Settings,
    /// Grows with every change, so an older background save can't overwrite a newer one.
    revision: u64,
    store: Option<Arc<SettingsStore>>,
    /// A load problem not yet shown to the user.
    unreported: Option<LoadProblem>,
    /// Whether the user has already been told that saving failed (told once per session).
    save_failure_reported: bool,
}

impl Global for AppSettings {}

/// Makes the loaded settings the app's current settings, and arranges a final save at quit.
pub fn init(loaded: Loaded, cx: &mut App) {
    cx.set_global(AppSettings {
        current: loaded.settings,
        revision: 0,
        store: loaded.store,
        unreported: loaded.problem,
        save_failure_reported: false,
    });
    // A save started just before quitting might not have finished: save the latest once more.
    // GPUI waits for this (up to 200 ms; a settings save takes a few).
    cx.on_app_quit(|cx| {
        let state = cx.global::<AppSettings>();
        let job = state
            .store
            .clone()
            .map(|store| (store, state.revision, state.current.clone()));
        let background = cx.background_executor().clone();
        async move {
            if let Some((store, revision, settings)) = job {
                let saved = background
                    .spawn(async move { store.save(revision, &settings) })
                    .await;
                if let Err(e) = saved {
                    log::error!("final settings save failed: {e}");
                }
            }
        }
    })
    .detach();
}

/// The current settings.
pub fn current(cx: &App) -> &Settings {
    &cx.global::<AppSettings>().current
}

/// Calls `on_change` on `view` whenever the settings may have changed (it should compare what it
/// cares about, since this also fires for unrelated bookkeeping).
pub fn observe<V: 'static>(
    cx: &mut Context<V>,
    mut on_change: impl FnMut(&mut V, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global::<AppSettings>(move |view, cx| on_change(view, cx))
}

/// Changes the settings, applies what's visible (theme, accent, backdrop,
/// UI scale, tab style and shortcuts), and saves in the background.
pub fn update(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let state = cx.global_mut::<AppSettings>();
    let before = state.current.clone();
    change(&mut state.current);
    if state.current == before {
        return;
    }
    state.revision += 1;
    let (snapshot, revision, store) = (state.current.clone(), state.revision, state.store.clone());

    shile_ui::theme::set_choice(snapshot.theme, snapshot.accent, cx);
    shile_ui::theme::want_backdrop(snapshot.mica, cx);
    shile_ui::theme::set_scale(snapshot.ui_scale, cx);
    if (snapshot.tab_style, snapshot.inactive_tab_fill)
        != (before.tab_style, before.inactive_tab_fill)
    {
        // Every window's tabs.
        cx.refresh_windows();
    }
    if snapshot.shortcuts != before.shortcuts {
        crate::custom_keys::apply(cx);
    }

    let Some(store) = store else { return };
    let save = cx
        .background_executor()
        .spawn(async move { store.save(revision, &snapshot) });
    cx.spawn(async move |cx| {
        if let Err(e) = save.await {
            log::error!("{e}");
            cx.update(|cx| report_save_failure(&e.to_string(), cx));
        }
    })
    .detach();
}

/// Tells the user, once per session, that a change couldn't be saved.
fn report_save_failure(reason: &str, cx: &mut App) {
    let state = cx.global_mut::<AppSettings>();
    if std::mem::replace(&mut state.save_failure_reported, true) {
        return;
    }
    notify_active_window(strings::settings_not_saved(reason).into(), cx);
}

/// Shows a settings notice in the active window (if there is one).
fn notify_active_window(message: SharedString, cx: &mut App) {
    let Some(window) = cx.active_window() else {
        return;
    };
    let shown = window.update(cx, |_, window, cx| show_notice(message, window, cx));
    if let Err(e) = shown {
        log::error!("could not show a settings notice: {e:#}");
    }
}

fn show_notice(message: SharedString, window: &mut Window, cx: &mut App) {
    window.push_notification(
        Notification::warning(message)
            .title(strings::SETTINGS_PROBLEM_TITLE)
            .autohide(false),
        cx,
    );
}

/// Tells the user, once, if the settings file couldn't be used. Call once the first window is fully
/// open (its gpui-component `Root` must exist, or gpui-component panics).
pub fn report_load_problem(window: &mut Window, cx: &mut App) {
    let Some(problem) = cx.global_mut::<AppSettings>().unreported.take() else {
        return;
    };
    let message = match problem {
        LoadProblem::Corrupt {
            backup: Some(backup),
        } => strings::settings_corrupt_backed_up(&backup.display().to_string()),
        LoadProblem::Corrupt { backup: None } => strings::SETTINGS_CORRUPT_NOT_BACKED_UP.into(),
        LoadProblem::Unreadable(reason) => strings::settings_unreadable(&reason),
        LoadProblem::NoSettingsFolder => strings::SETTINGS_NO_FOLDER.into(),
    };
    show_notice(message.into(), window, cx);
}
