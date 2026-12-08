//! Starting Shile, and being asked for folders from outside (Phase 7 task 1): only one Shile runs
//! at a time. A second one passes on what it was started to show and ends ([`start`]); the one
//! running opens it in a new tab or a new window, as the setting says ([`Launch::begin`]).
//!
//! A folder opens as itself, an archive like a folder, and any other file as its folder with the
//! file selected. Nothing is ever run or changed (S5). Which of them a path is gets looked up on a
//! helper thread, since a network folder can take long to answer; the window comes forward at once.
//!
//! While folders open with Shile ([`crate::replace_explorer`]), another app's "show in folder" opens
//! the folder first and says which item it meant a moment later: that's heard by the Shile Windows
//! started, also if it only passed the folder on, and the item is then selected in the tab just opened.
//!
//! The command line and the settings' choices live in [`shile_core::launch`], the passing on in
//! [`shile_platform::single_instance`].

use std::path::Path;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use futures::future::{Either, select};
use gpui::{App, Task};
use gpui_component::{WindowExt as _, notification::Notification};
use shile_core::Location;
use shile_core::data_folder::app_data_dir;
use shile_core::launch::{FROM_WINDOWS, How, OpenOutside, Request, instance_name, running_name};
use shile_platform::show_in_folder::wanted_item;
use shile_platform::single_instance::{self, Claim, Instance};

use crate::windows::ShileWindow;
use crate::{archives, settings, strings, windows};

/// How long a request waits for the one before it to have opened, so an item to select finds its
/// folder. (A server that doesn't answer mustn't hold up everything else.)
const IN_ORDER_FOR: Duration = Duration::from_secs(2);

/// What this Shile was started to show, and what later ones ask for.
pub struct Launch {
    first: Request,
    later: mpsc::UnboundedReceiver<Request>,
}

/// Lets the installer see that this program is open.
pub fn show_running() {
    match std::env::current_exe() {
        Ok(program) => single_instance::show_running(&running_name(&program.to_string_lossy())),
        Err(e) => log::warn!("couldn't tell which program this is: {e}"),
    }
}

/// Reads the command line and finds out whether Shile already runs. `None`: it does, and took over
/// what was asked, so this one ends. The [`Instance`] is kept until everything is saved.
pub fn start() -> Option<(Launch, Option<Instance>)> {
    let args = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned());
    let first = Request::from_args(args, &|path| match std::path::absolute(path) {
        Ok(full) => full.to_string_lossy().into_owned(),
        Err(_) => path.to_owned(),
    });
    let from_windows = std::env::args_os().any(|arg| arg == FROM_WINDOWS);
    let folder = first.paths.first().cloned().filter(|_| from_windows);
    let (sender, later) = mpsc::unbounded();
    let heard = sender.clone();
    let data_folder = app_data_dir().unwrap_or_default();
    let name = instance_name(
        &data_folder.to_string_lossy(),
        single_instance::is_elevated(),
    );
    let claim = single_instance::claim(&name, &first.encode(), move |message| {
        Request::decode(message).is_some_and(|request| sender.unbounded_send(request).is_ok())
    });
    let instance = match claim {
        Claim::First(instance) => Some(instance),
        Claim::Alone => None,
        Claim::HandedOver => {
            if let Some(folder) = folder {
                single_instance::leave_console();
                if let Some(request) = item_to_select(&folder)
                    && !single_instance::add(&name, &request.encode())
                {
                    log::warn!("the running Shile closed before an item could be selected");
                }
            }
            return None;
        }
    };
    if let Some(folder) = folder {
        listen_for_item(folder, heard);
    }
    Some((Launch { first, later }, instance))
}

/// Which item in `folder` the app that opened it wants selected. Waits for it to say.
fn item_to_select(folder: &str) -> Option<Request> {
    let item = wanted_item(Path::new(folder))?;
    Some(Request::select(item.to_string_lossy().into_owned()))
}

/// The same for the running Shile itself, on a helper thread.
fn listen_for_item(folder: String, heard: mpsc::UnboundedSender<Request>) {
    let spawned = std::thread::Builder::new()
        .name("item-to-select".into())
        .spawn(move || {
            if let Some(request) = item_to_select(&folder)
                && heard.unbounded_send(request).is_err()
            {
                log::debug!("Shile closed before an item could be selected");
            }
        });
    if let Err(e) = spawned {
        log::error!("could not listen for the item to select: {e}");
    }
}

impl Launch {
    /// Windows started Shile as the user signed in: no window is wanted.
    pub fn in_background(&self) -> bool {
        self.first.how == How::InBackground
    }

    /// Opens what Shile was started with (the windows are open), then follows later requests.
    pub fn begin(self, cx: &mut App) {
        // At start-up always a tab: a second window beside the first would be one too many.
        let mut opening =
            (!self.first.paths.is_empty()).then(|| open(self.first, OpenOutside::NewTab, cx));
        let mut later = self.later;
        cx.spawn(async move |cx| {
            while let Some(request) = later.next().await {
                if let Some(before) = opening.take() {
                    let timer = cx.background_executor().timer(IN_ORDER_FOR);
                    if let Either::Right((_, before)) = select(before, timer).await {
                        before.detach();
                    }
                }
                opening = Some(cx.update(|cx| {
                    let open_in = match request.how {
                        How::NewWindow => OpenOutside::NewWindow,
                        How::Open | How::Select | How::InBackground => {
                            settings::current(cx).open_outside
                        }
                    };
                    open(request, open_in, cx)
                }));
            }
        })
        .detach();
    }
}

/// Shows what `request` asks for. With no places in it: the window used last, or a new one. The
/// task is over once it shows.
fn open(request: Request, open_in: OpenOutside, cx: &mut App) -> Task<()> {
    match request.how {
        How::Select => {
            select_items(&request, cx);
            return Task::ready(());
        }
        // It runs already.
        How::InBackground => return Task::ready(()),
        How::Open | How::NewWindow => {}
    }
    // With no window open (Shile runs in the background) this is like a start: the windows come
    // back, and what's asked for goes in a tab.
    let starting = cx.windows().is_empty();
    let open_in = if starting {
        OpenOutside::NewTab
    } else {
        open_in
    };
    if open_in == OpenOutside::NewTab {
        windows::come_back(cx);
    }
    if request.paths.is_empty() {
        if open_in == OpenOutside::NewWindow {
            windows::new_window_beside_front(cx);
        }
        return Task::ready(());
    }
    let found = look_up(request);
    cx.spawn(async move |cx| {
        let Ok(found) = found.await else {
            return;
        };
        cx.update(|cx| show(found, open_in, cx));
    })
}

/// Selects the items in their folders, which were just opened in the window used last.
fn select_items(request: &Request, cx: &mut App) {
    for path in &request.paths {
        let Ok(item) = Location::parse_with(path, None, &|_| None) else {
            log::warn!("an item to select that isn't a path");
            continue;
        };
        let (Some(folder), Some(name)) = (item.parent(), item.name_in_parent()) else {
            continue;
        };
        let Some(front) = windows::front(cx) else {
            return;
        };
        let shell = front.shell.clone();
        let selected = front.handle.update(cx, |_, window, cx| {
            shell.update(cx, |shell, cx| shell.show_item(folder, name, window, cx))
        });
        if !matches!(selected, Ok(Ok(()))) {
            log::debug!("the window closed before an item was selected");
        }
    }
}

/// Where a path leads.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    folder: Location,
    /// The file in it to select.
    select: Option<String>,
}

/// Each path's place, or why it can't be one.
type AllFound = Vec<Result<Found, String>>;

/// Finds out where `request`'s paths lead, on a helper thread.
fn look_up(request: Request) -> oneshot::Receiver<AllFound> {
    let (sender, receiver) = oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("look-up-launch".into())
        .spawn(move || {
            let found = request.paths.iter().map(|path| find(path)).collect();
            if sender.send(found).is_err() {
                log::debug!("Shile closed before a folder asked for was found");
            }
        });
    if let Err(e) = spawned {
        log::error!("could not look up the folder asked for: {e}");
    }
    receiver
}

fn find(path: &str) -> Result<Found, String> {
    // A `%` is part of the name here, not a variable.
    let place = Location::parse_with(path, None, &|_| None).map_err(|e| e.to_string())?;
    let full = place.path();
    if is_plain_file(&full)
        && let (Some(folder), Some(name)) = (place.parent(), place.name_in_parent())
    {
        return Ok(Found {
            folder,
            select: Some(name),
        });
    }
    // One that's gone or unreachable opens too: the list says what's wrong.
    Ok(Found {
        folder: place,
        select: None,
    })
}

/// Whether `path` is a file that doesn't open like a folder. Asks the disk.
fn is_plain_file(path: &Path) -> bool {
    if path.is_dir() {
        archives::note_real_folder(path);
        return false;
    }
    path.is_file() && archives::opens_at(path).is_none()
}

/// Opens the places found, and says which couldn't be.
fn show(found: AllFound, open_in: OpenOutside, cx: &mut App) {
    let mut target = match open_in {
        OpenOutside::NewTab => windows::front(cx),
        OpenOutside::NewWindow => None,
    };
    for found in found {
        match (found, &target) {
            (Ok(found), Some(window)) => show_in(window, found, cx),
            (Ok(found), None) => {
                target = windows::open_showing(found.folder.clone(), cx);
                if let (Some(window), Some(name)) = (&target, found.select) {
                    select_in(window, found.folder, name, cx);
                }
            }
            (Err(why), _) => tell(why, cx),
        }
    }
}

/// Opens `found` in a new tab of `window`.
fn show_in(window: &ShileWindow, found: Found, cx: &mut App) {
    let shell = window.shell.clone();
    let shown = window.handle.update(cx, |_, window, cx| {
        shell.update(cx, |shell, cx| {
            shell.open_from_outside(found.folder, found.select, window, cx);
        })
    });
    if !matches!(shown, Ok(Ok(()))) {
        log::warn!("the window closed before a folder asked for could open in it");
    }
}

/// Selects `name` in `folder`, which `window` was just opened with.
fn select_in(window: &ShileWindow, folder: Location, name: String, cx: &mut App) {
    let shell = window.shell.clone();
    let selected = window.handle.update(cx, |_, window, cx| {
        shell.update(cx, |shell, cx| shell.select_in(folder, name, window, cx))
    });
    if !matches!(selected, Ok(Ok(()))) {
        log::debug!("the new window closed before its file was selected");
    }
}

/// Says why a path couldn't be opened, in the window used last.
fn tell(why: String, cx: &mut App) {
    let Some(front) = windows::front(cx) else {
        return;
    };
    let told = front.handle.update(cx, |_, window, cx| {
        window.push_notification(
            Notification::warning(why).title(strings::PATH_PROBLEM_TITLE),
            cx,
        );
    });
    if told.is_err() {
        log::debug!("the window closed before it could say what went wrong");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_shown_in_its_folder_and_the_rest_as_places() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let at = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        std::fs::write(at("100%TEMP%.txt"), "x").expect("a file");
        std::fs::write(at("packed.zip"), "x").expect("a file");
        std::fs::create_dir(at("folder.zip")).expect("a folder");

        let file = find(&at("100%TEMP%.txt")).expect("a place");
        assert_eq!(file.select.as_deref(), Some("100%TEMP%.txt"));
        assert_eq!(file.folder.path(), dir.path());

        for name in ["packed.zip", "folder.zip", "not there"] {
            let found = find(&at(name)).expect("a place");
            assert_eq!(found.select, None, "{name}");
            assert_eq!(found.folder.path(), dir.path().join(name));
        }
        assert!(!archives::is_archive(&dir.path().join("folder.zip")));
        assert!(find("no such thing").is_err());
    }
}
