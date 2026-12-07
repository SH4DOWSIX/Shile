//! Checking for a newer Shile (Phase 7 task 7), from Settings ▸ About: **only when the user clicks**
//! (safety rule S7), and each step is a click of its own: look, download, then close and install.
//!
//! What's published, and whether it's newer, is [`shile_core::update`]'s; going online
//! [`shile_platform::web`]'s; the downloaded installer [`shile_platform::update_file`]'s. Only a Shile
//! that was installed can update itself: a portable one is sent to the web page.
//!
//! Shile never closes while files are being copied or changed: [`install`] says so instead.

use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use futures::channel::oneshot;
use gpui::{App, AppContext as _, Context, Entity, Global};
use shile_core::data_folder::app_data_dir;
use shile_core::update::{Installer, Release, Source, Version};
use shile_core::whats_new::{self, Line};
use shile_platform::update_file::{self, Download};
use shile_platform::web::{self, WebError};

use crate::file_ops;
use crate::strings::updates as text;

/// The most an answer about the newest version may hold, in bytes.
const MAX_ANSWER: u64 = 4 * 1024 * 1024;
/// How often the page shows how far a download has got.
const TICK: Duration = Duration::from_millis(250);
/// How long after start-up an installer that did its work is cleared away: it has ended by then.
const CLEAR_AFTER: Duration = Duration::from_secs(20);

/// A newer version that Shile can install itself.
#[derive(Clone, Debug)]
pub struct Update {
    pub version: Version,
    installer: Installer,
    /// Where this Shile is installed.
    folder: PathBuf,
}

impl Update {
    /// The download's size in bytes.
    pub fn size(&self) -> u64 {
        self.installer.size
    }
}

/// How far a download has got, and asking it to stop.
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicU64,
    stop: AtomicBool,
}

impl Progress {
    /// Bytes downloaded so far.
    pub fn done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }

    /// Whether it was asked to stop.
    pub fn is_stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// Where things are.
#[derive(Clone, Debug, Default)]
pub enum State {
    /// Not looked yet.
    #[default]
    Idle,
    Checking,
    /// This is the newest version.
    Newest,
    /// A newer version to get from its web page: this Shile can't install it itself.
    OnPage(Version),
    Found(Update),
    Downloading(Update, Arc<Progress>),
    /// Downloaded and checked.
    Ready(Update),
    /// The installer is being started; Shile closes next.
    Installing,
    /// What went wrong, to show.
    Failed(String),
}

/// The app's one look for a newer version, shown by every settings page.
pub struct Updates {
    state: State,
    source: Source,
    /// The newest version found, and what changed in it.
    newer: Newer,
}

struct UpdatesGlobal(Entity<Updates>);

impl Global for UpdatesGlobal {}

/// Sets it up (without looking), and clears away an earlier update's installer a little later.
pub fn init(cx: &mut App) {
    let updates = cx.new(|_| Updates {
        state: State::Idle,
        source: source(),
        newer: None,
    });
    cx.set_global(UpdatesGlobal(updates));
    cx.spawn(async |cx| {
        cx.background_executor().timer(CLEAR_AFTER).await;
        let unused = cx.update(|cx| {
            let state = state(cx);
            !matches!(
                state,
                State::Downloading(..) | State::Ready(_) | State::Installing
            )
        });
        if unused {
            cx.background_spawn(async {
                if let Some(data) = app_data_dir()
                    && let Err(e) = update_file::clear(&data)
                {
                    log::debug!("the last update's installer stays for now: {e}");
                }
            })
            .await;
        }
    })
    .detach();
}

/// Where to look. A debug build can be given a pretend page on this PC, for trying updates out.
fn source() -> Source {
    #[cfg(debug_assertions)]
    if let Ok(address) = std::env::var("SHILE_PRETEND_UPDATES") {
        return Source::pretend(&address);
    }
    Source::github()
}

/// To observe or read.
pub fn global(cx: &App) -> Entity<Updates> {
    cx.global::<UpdatesGlobal>().0.clone()
}

/// Where things are now.
pub fn state(cx: &App) -> State {
    global(cx).read(cx).state.clone()
}

impl Updates {
    fn set(&mut self, state: State, cx: &mut Context<Self>) {
        self.state = state;
        cx.notify();
    }
}

/// Looks for a newer version. Nothing is downloaded but GitHub's answer.
pub fn check(cx: &mut App) {
    global(cx).update(cx, |updates, cx| {
        let busy = matches!(
            updates.state,
            State::Checking | State::Downloading(..) | State::Installing
        );
        if busy {
            return;
        }
        updates.set(State::Checking, cx);
        let source = updates.source.clone();
        let looking = on_a_thread("update check", move || look(&source));
        cx.spawn(async move |updates, cx| {
            let state = match looking.await {
                Ok(Ok((state, newer))) => {
                    if updates
                        .update(cx, |updates, _| updates.newer = newer)
                        .is_err()
                    {
                        return;
                    }
                    state
                }
                Ok(Err(why)) => {
                    log::warn!("couldn't look for a newer version: {why}");
                    State::Failed(text::couldnt_check(&why))
                }
                Err(_) => State::Failed(text::COULDNT_START.to_owned()),
            };
            show(&updates, state, cx);
        })
        .detach();
    });
}

/// A newer version and what changed in it.
type Newer = Option<(Version, Vec<Line>)>;

/// Asks what the newest version is, and says where that leaves this one.
fn look(source: &Source) -> Result<(State, Newer), WebError> {
    let mut answer = Vec::new();
    web::fetch(&source.newest, MAX_ANSWER, |piece| {
        answer.extend_from_slice(piece);
        Ok(())
    })?;
    let release = Release::read(&answer)
        .ok_or_else(|| WebError::Other("the answer couldn't be read".to_owned()))?;
    let installed = std::env::current_exe()
        .ok()
        .and_then(|program| update_file::installed_in(&program));
    let newer = (release.version, release.changes.clone());
    let state = judge(release, current(), installed);
    let is_newer = !matches!(state, State::Newest);
    Ok((state, is_newer.then_some(newer)))
}

/// The version to say what's new in, and what that is: the newer one found, else this one.
pub fn changes(cx: &App) -> Newer {
    let newer = global(cx).read(cx).newer.clone();
    newer.or_else(|| current().map(|version| (version, whats_new::of(version))))
}

/// This Shile's version.
pub fn current() -> Option<Version> {
    Version::parse(env!("CARGO_PKG_VERSION"))
}

/// What `release` means for the version `current`, installed in the folder `installed` (if it was).
fn judge(release: Release, current: Option<Version>, installed: Option<PathBuf>) -> State {
    let version = release.version;
    if current.is_some_and(|current| version <= current) {
        return State::Newest;
    }
    match (release.installer, installed) {
        (Some(installer), Some(folder)) => State::Found(Update {
            version,
            installer,
            folder,
        }),
        _ => State::OnPage(version),
    }
}

/// Downloads the version found, and checks it arrived whole.
pub fn download(cx: &mut App) {
    global(cx).update(cx, |updates, cx| {
        let State::Found(update) = updates.state.clone() else {
            return;
        };
        let progress = Arc::new(Progress::default());
        updates.set(
            State::Downloading(update.clone(), Arc::clone(&progress)),
            cx,
        );
        let url = updates.source.installer(update.version);
        let installer = update.installer.clone();
        let for_thread = Arc::clone(&progress);
        let mut getting = on_a_thread("update download", move || {
            get(&url, &installer, &for_thread)
        });
        cx.spawn(async move |updates, cx| {
            let ended = loop {
                let tick = cx.background_executor().timer(TICK);
                match futures::future::select(getting, tick).await {
                    futures::future::Either::Left((ended, _)) => break ended,
                    futures::future::Either::Right(((), still)) => getting = still,
                }
                if updates.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            };
            let state = match ended {
                Ok(Ok(())) => State::Ready(update),
                Ok(Err(_)) if progress.is_stopping() => State::Found(update),
                Ok(Err(why)) => {
                    log::warn!("couldn't download the newer version: {why}");
                    State::Failed(text::couldnt_download(&why))
                }
                Err(_) => State::Failed(text::COULDNT_START.to_owned()),
            };
            show(&updates, state, cx);
        })
        .detach();
    });
}

/// Downloads `installer` from `url` into Shile's folder. Nothing is left of one that fails.
fn get(url: &str, installer: &Installer, progress: &Progress) -> Result<(), WebError> {
    let data = app_data_dir().ok_or_else(|| io::Error::from(ErrorKind::NotFound))?;
    let mut file = Download::start(&data)?;
    let mut got = web::fetch(url, installer.size, |piece| {
        if progress.is_stopping() {
            return Err(ErrorKind::Interrupted.into());
        }
        file.add(piece)?;
        progress
            .done
            .fetch_add(piece.len() as u64, Ordering::Relaxed);
        Ok(())
    });
    drop(file);
    if got.is_ok() {
        got = update_file::check(&data, installer)
            .map(drop)
            .map_err(WebError::from);
    }
    if got.is_err()
        && let Err(e) = update_file::clear(&data)
    {
        log::warn!("couldn't clear away an unfinished download: {e}");
    }
    got
}

/// Stops the download (within moments: the piece on its way arrives first).
pub fn stop_download(cx: &mut App) {
    global(cx).update(cx, |updates, cx| {
        if let State::Downloading(_, progress) = &updates.state {
            progress.stop.store(true, Ordering::Relaxed);
            cx.notify();
        }
    });
}

/// Whether files are being copied or changed, so Shile mustn't close now.
pub fn must_wait(cx: &App) -> bool {
    file_ops::is_busy(cx)
}

/// Starts the downloaded installer and closes Shile; the installer opens the new one.
pub fn install(cx: &mut App) {
    if must_wait(cx) {
        return;
    }
    global(cx).update(cx, |updates, cx| {
        let State::Ready(update) = updates.state.clone() else {
            return;
        };
        updates.set(State::Installing, cx);
        let again = State::Ready(update.clone());
        let starting = on_a_thread("update install", move || {
            let data = app_data_dir().ok_or_else(|| io::Error::from(ErrorKind::NotFound))?;
            update_file::install(&data, &update.installer, &update.folder)
        });
        cx.spawn(async move |updates, cx| {
            let why = match starting.await {
                Ok(Ok(())) => {
                    // Saves everything first, as closing the last window does. If a copy began in
                    // the last moment, the installer waits, then asks for Shile to be closed; given
                    // up there, it can be started again here.
                    let staying = cx.update(|cx| {
                        let staying = must_wait(cx);
                        if !staying {
                            cx.quit();
                        }
                        staying
                    });
                    if staying {
                        show(&updates, again, cx);
                    }
                    return;
                }
                Ok(Err(why)) => {
                    log::error!("couldn't start the installer: {why}");
                    text::couldnt_install(&why)
                }
                Err(_) => text::COULDNT_START.to_owned(),
            };
            show(&updates, State::Failed(why), cx);
        })
        .detach();
    });
}

/// Opens the web page about `version` in the browser.
pub fn open_page(version: Version, cx: &mut App) {
    let page = global(cx).read(cx).source.about(version);
    cx.open_url(&page);
}

fn show(updates: &gpui::WeakEntity<Updates>, state: State, cx: &mut gpui::AsyncApp) {
    if updates
        .update(cx, |updates, cx| updates.set(state, cx))
        .is_err()
    {
        log::debug!("Shile closed before an update's news");
    }
}

/// Runs `work`, which may wait for the network, on a thread of its own. The answer is an error if no
/// thread could start.
fn on_a_thread<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> oneshot::Receiver<T> {
    let (send, receive) = oneshot::channel();
    let started = std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            if send.send(work()).is_err() {
                log::debug!("nobody waits for this update step any more");
            }
        });
    if let Err(e) = started {
        log::error!("couldn't start a thread: {e}");
    }
    receive
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(version: &str, installer: bool) -> Release {
        Release {
            version: Version::parse(version).expect("a version"),
            changes: Vec::new(),
            installer: installer.then(|| Installer {
                size: 1,
                sha256: "ab".repeat(32),
            }),
        }
    }

    #[test]
    fn only_a_newer_version_is_offered() {
        let current = Version::parse("0.2.0");
        let here = || Some(PathBuf::from("here"));
        for old in ["0.2.0", "0.1.9"] {
            assert!(matches!(
                judge(release(old, true), current, here()),
                State::Newest
            ));
        }
        assert!(matches!(
            judge(release("0.10.0", true), current, here()),
            State::Found(_)
        ));
    }

    #[test]
    fn without_an_installer_or_installation_the_page_is_offered() {
        let current = Version::parse("0.2.0");
        let here = Some(PathBuf::from("here"));
        assert!(matches!(
            judge(release("0.3.0", false), current, here),
            State::OnPage(_)
        ));
        assert!(matches!(
            judge(release("0.3.0", true), current, None),
            State::OnPage(_)
        ));
    }
}
