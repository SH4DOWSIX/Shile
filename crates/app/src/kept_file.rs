//! One of Shile's own JSON files kept app-wide while it runs (the session, the folder views): read
//! at start-up on a helper thread, changed only through [`change`], and saved in the background a
//! moment after a change and once more at quit (the UI thread never does I/O).
//!
//! The safe file handling lives in `shile_core::json_store`. A file that can't be used only means
//! nothing is remembered: it's logged (and a damaged one kept as a backup) without bothering the
//! user. The settings file has its own glue (`crate::settings`), because its problems are shown to
//! the user and its changes apply at once.

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use gpui::{App, Context, Global, Subscription};
use shile_core::json_store::{Document, JsonStore};

/// How long after a change the file is saved, so a burst of changes is one save.
const SAVE_DELAY: Duration = Duration::from_secs(2);

/// What a kept file must be: a document that can travel to the saving thread.
pub trait Keepable: Document + Send + 'static {}
impl<T: Document + Send + 'static> Keepable for T {}

/// Where a kept file lives (`None` if Windows doesn't say where `%APPDATA%` is).
pub type StoreFn<T> = fn() -> Option<JsonStore<T>>;

/// What start-up read from disk.
pub struct Loaded<T> {
    value: T,
    store: Option<Arc<JsonStore<T>>>,
}

impl<T> Loaded<T> {
    /// What was read (or the defaults).
    pub fn value(&self) -> &T {
        &self.value
    }
}

/// Starts reading the file on a helper thread, overlapping GPUI's own start-up. Collect the
/// result with [`finish_loading`].
pub fn start_loading<T: Keepable>(store: StoreFn<T>) -> std::io::Result<JoinHandle<Loaded<T>>> {
    std::thread::Builder::new()
        .name(format!("{}-load", T::NAME))
        .spawn(move || load(store))
}

/// Waits for [`start_loading`] (only ever before the first window exists). Never fails: any
/// problem means nothing is remembered.
pub fn finish_loading<T: Keepable>(
    loading: std::io::Result<JoinHandle<Loaded<T>>>,
    store: StoreFn<T>,
) -> Loaded<T> {
    let joined = match loading {
        Ok(handle) => handle.join().ok(),
        Err(e) => {
            log::error!("could not start the {} thread ({e}); reading here", T::NAME);
            Some(load(store))
        }
    };
    joined.unwrap_or_else(|| {
        log::error!(
            "reading {} crashed; starting afresh without saving it",
            T::NAME
        );
        Loaded {
            value: T::default(),
            store: None,
        }
    })
}

fn load<T: Keepable>(store: StoreFn<T>) -> Loaded<T> {
    let Some(store) = store() else {
        log::error!("%APPDATA% is not set; {} will not be saved", T::NAME);
        return Loaded {
            value: T::default(),
            store: None,
        };
    };
    let outcome = store.load();
    if let Some(problem) = &outcome.problem {
        log::warn!(
            "{} couldn't be used ({problem:?}); starting afresh",
            T::NAME
        );
    }
    Loaded {
        value: outcome.value,
        store: Some(Arc::new(store)),
    }
}

/// The file's contents as they stand, app-wide.
struct Kept<T> {
    current: T,
    /// Grows with every change, so an older background save can't overwrite a newer one.
    revision: u64,
    store: Option<Arc<JsonStore<T>>>,
    /// Whether a delayed save is already on its way (it saves whatever is current by then).
    save_pending: bool,
}

impl<T: 'static> Global for Kept<T> {}

/// Makes the loaded file the app's, and arranges a final save at quit.
pub fn init<T: Keepable>(loaded: Loaded<T>, cx: &mut App) {
    cx.set_global(Kept {
        current: loaded.value,
        revision: 0,
        store: loaded.store,
        save_pending: false,
    });
    // GPUI waits for this (up to 200 ms; these files save in a few).
    cx.on_app_quit(|cx| {
        let job = save_job::<T>(cx);
        let background = cx.background_executor().clone();
        async move {
            if let Some(job) = job {
                background.spawn(async move { job() }).await;
            }
        }
    })
    .detach();
}

/// The contents as they stand.
pub fn current<T: Keepable>(cx: &App) -> &T {
    &cx.global::<Kept<T>>().current
}

/// Calls `on_change` on `view` whenever the contents may have changed (it should compare what it
/// cares about, since this also fires for saving's own bookkeeping).
pub fn observe<T: Keepable, V: 'static>(
    cx: &mut Context<V>,
    mut on_change: impl FnMut(&mut V, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global::<Kept<T>>(move |view, cx| on_change(view, cx))
}

/// Applies `edit` and, if anything changed, saves a moment later.
pub fn change<T: Keepable + PartialEq>(cx: &mut App, edit: impl FnOnce(&mut T)) {
    let kept = cx.global::<Kept<T>>();
    let mut changed = kept.current.clone();
    edit(&mut changed);
    if changed == kept.current {
        return;
    }
    let kept = cx.global_mut::<Kept<T>>();
    kept.current = changed;
    kept.revision += 1;
    if kept.store.is_none() || std::mem::replace(&mut kept.save_pending, true) {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SAVE_DELAY).await;
        let job = cx.update(|cx| {
            cx.global_mut::<Kept<T>>().save_pending = false;
            save_job::<T>(cx)
        });
        if let Some(job) = job {
            cx.background_executor().spawn(async move { job() }).await;
        }
    })
    .detach();
}

/// A save of the current contents, to run off the UI thread (`None` if it can't be saved).
fn save_job<T: Keepable>(cx: &App) -> Option<impl FnOnce() + Send + use<T>> {
    let kept = cx.global::<Kept<T>>();
    let store = kept.store.clone()?;
    let (revision, value) = (kept.revision, kept.current.clone());
    Some(move || {
        if let Err(e) = store.save(revision, &value) {
            log::error!("could not save {}: {e}", T::NAME);
        }
    })
}
