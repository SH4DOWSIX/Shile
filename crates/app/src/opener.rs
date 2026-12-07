//! Opening a file from the list (Enter or double-click), on a helper thread so the window never
//! waits for a program to start:
//!
//! - A shortcut (`.lnk`) to a folder opens that folder inside Shile.
//! - Anything else opens with the program Windows associates with it.
//!
//! Folders themselves never get here: the explorer view opens them in place. Safety rule S5: this
//! only runs for an item the user explicitly opened.

use std::path::PathBuf;

use shile_platform::shell_open;
use shile_platform::window_frame::WindowId;

/// What opening led to.
pub enum Outcome {
    /// A program was started (or Windows asked which one to use).
    Launched,
    /// The item was a shortcut to this folder: show it in Shile.
    Folder(PathBuf),
    /// It couldn't be opened, with Windows' reason.
    Failed(String),
}

/// Opens `path` on a new helper thread; the outcome arrives through the returned receiver.
pub fn open(
    path: PathBuf,
    owner: Option<WindowId>,
) -> futures::channel::oneshot::Receiver<Outcome> {
    let (sender, receiver) = futures::channel::oneshot::channel();
    let name = path.display().to_string();
    let spawned = std::thread::Builder::new()
        .name("open-file".into())
        .spawn(move || {
            let outcome = run(&path, owner);
            // The window may have closed meanwhile; then nobody needs the answer.
            if sender.send(outcome).is_err() {}
        });
    if let Err(e) = spawned {
        log::error!("could not start opening {name}: {e}");
    }
    receiver
}

fn run(path: &std::path::Path, owner: Option<WindowId>) -> Outcome {
    let is_shortcut = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"));
    if is_shortcut
        && let Some(target) = shell_open::shortcut_target(path)
        && target.is_dir()
    {
        return Outcome::Folder(target);
    }
    match shell_open::open(path, owner) {
        Ok(()) => Outcome::Launched,
        Err(e) => Outcome::Failed(e.0),
    }
}
