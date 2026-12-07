//! The files opened recently, shared by every Home page (Phase 2 task 8).
//!
//! Read from Windows' own Recent list ([`shile_platform::recent`]) on a helper thread, never on
//! the UI thread. A Home page asks for a fresh read whenever it's shown ([`RecentFiles::want`]);
//! reads closer together than [`FRESH_FOR`] are skipped, unless the user pressed F5. Nothing is
//! read while the Home page's Recent files section is hidden.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, Context, Entity, Global};
use shile_core::home_layout::HomeSection;
use shile_core::recent::RecentFile;

use crate::settings;

/// A list read this recently is good enough for another Home page.
const FRESH_FOR: Duration = Duration::from_secs(3);

/// The recent files, as last read.
#[derive(Default)]
pub struct RecentFiles {
    files: Arc<[RecentFile]>,
    /// Whether a read has finished at least once.
    read: bool,
    /// Whether Windows' own "recently opened items" switch was off at the last read (then the
    /// list stays empty, and the Home page says why).
    windows_off: bool,
    /// A read is running now.
    reading: bool,
    /// When the last read started.
    started: Option<Instant>,
}

struct GlobalRecent(Entity<RecentFiles>);

impl Global for GlobalRecent {}

impl RecentFiles {
    /// Creates the app-wide list (empty until a Home page asks for it).
    pub fn init(cx: &mut App) {
        let recent = cx.new(|_| Self::default());
        cx.set_global(GlobalRecent(recent));
    }

    /// The app-wide list.
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalRecent>().0.clone()
    }

    /// The files, newest first.
    pub fn files(&self) -> &Arc<[RecentFile]> {
        &self.files
    }

    /// Whether the list has been read yet (before that, the Home page says it's looking).
    pub fn is_read(&self) -> bool {
        self.read
    }

    /// Whether Windows itself isn't keeping a list (its switch was off at the last read).
    pub fn windows_off(&self) -> bool {
        self.windows_off
    }

    /// Reads the list again in the background, unless that was just done (`force`: F5 always
    /// reads) or the Recent files section is hidden.
    pub fn want(&mut self, force: bool, cx: &mut Context<Self>) {
        if !settings::current(cx).home.is_shown(HomeSection::Recent) || self.reading {
            return;
        }
        if !force && self.started.is_some_and(|at| at.elapsed() < FRESH_FOR) {
            return;
        }
        self.reading = true;
        self.started = Some(Instant::now());
        let (sender, receiver) = futures::channel::oneshot::channel();
        let spawned = std::thread::Builder::new()
            .name("recent-files".into())
            .spawn(move || {
                // The app may have closed meanwhile; then nobody needs the list.
                let keeps = shile_platform::recent::windows_keeps_list();
                let mut files = shile_platform::recent::files();
                // Copies opened from inside an archive don't stay.
                files.retain(|file| !crate::archives::take_out::is_passing(&file.path));
                if sender.send((files, keeps)).is_err() {}
            });
        if let Err(e) = spawned {
            log::error!("could not start reading the recent files: {e}");
            self.reading = false;
            return;
        }
        cx.spawn(async move |this, cx| {
            let (files, keeps) = receiver.await.unwrap_or((Vec::new(), true));
            let stored = this.update(cx, |this, cx| {
                this.files = files.into();
                this.windows_off = !keeps;
                this.read = true;
                this.reading = false;
                cx.notify();
            });
            if stored.is_err() {
                log::debug!("the recent files arrived after the app closed");
            }
        })
        .detach();
    }
}
