//! Ejecting a drive (Phase 3 task 13): the eject button beside each USB drive, memory card and
//! disc drive in the sidebar (owner's choice: always shown) calls [`eject`].
//!
//! Shile won't eject a drive while one of its own copies or moves works on it (the user is told
//! to wait). Otherwise Windows is asked on a thread of its own (it can take a few seconds: it asks
//! every program to let go of the drive, and Shile's own folder watches do, see
//! `shile_platform::watcher`). Meanwhile the button shows it's busy. Then a notice says the drive
//! can be unplugged, or why it wasn't ejected; a disc drive's tray just opens. The drive list is
//! read again at once, so the drive leaves the sidebar.
//!
//! Windows' own Eject (the drive's right-click menu, the taskbar, Explorer) works too: the same
//! folder watches let go of the drive for it.

use std::collections::HashSet;

use gpui::{App, AppContext as _, Global, Window};
use shile_core::places::Drive;
use shile_platform::eject::{self as platform_eject, EjectError, Ejected};

use crate::file_ops::{self, notices::Notice};
use crate::places::Places;
use crate::strings::drives as text;

/// The drives being ejected right now.
#[derive(Default)]
struct Ejecting(HashSet<char>);

impl Global for Ejecting {}

/// Whether drive `letter` is being ejected (its button shows it's busy).
pub fn is_ejecting(letter: char, cx: &App) -> bool {
    cx.try_global::<Ejecting>()
        .is_some_and(|ejecting| ejecting.0.contains(&letter))
}

/// Ejects `drive`, telling the outcome in `window`.
pub fn eject(drive: &Drive, window: &mut Window, cx: &mut App) {
    let (letter, kind) = (drive.letter, drive.kind);
    let name = drive.label(crate::strings::drive_kind);
    if is_ejecting(letter, cx) {
        return;
    }
    if crate::operations::board(cx).read(cx).uses_drive(letter) {
        let notice = Notice::warning(text::NOT_EJECTED_TITLE.to_owned(), text::busy(&name));
        file_ops::tell(&notice, window, cx);
        return;
    }
    let (sender, receiver) = futures::channel::oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name(format!("eject-{letter}"))
        .spawn(move || {
            // The receiver is gone only if the app is closing; nothing to do then.
            if sender.send(platform_eject::eject(letter, kind)).is_err() {}
        });
    if let Err(e) = spawned {
        log::warn!("could not start ejecting {letter}: {e}");
        let notice = Notice::warning(
            text::NOT_EJECTED_TITLE.to_owned(),
            text::failed(&name, &e.to_string()),
        );
        file_ops::tell(&notice, window, cx);
        return;
    }
    cx.default_global::<Ejecting>().0.insert(letter);
    cx.refresh_windows();
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let outcome = receiver
            .await
            .unwrap_or_else(|_gone| Err(EjectError::Failed("it stopped part-way".to_owned())));
        cx.update(|cx| {
            cx.default_global::<Ejecting>().0.remove(&letter);
            Places::global(cx).update(cx, |places, cx| {
                places.refresh();
                // A disc drive keeps its letter: its tabs are sent Home here.
                if matches!(outcome, Ok(Ejected::TrayOpened)) {
                    places.drive_left(letter, cx);
                }
            });
            cx.refresh_windows();
            let Some(notice) = notice_for(&outcome, &name) else {
                return;
            };
            let shown =
                cx.update_window(handle, |_, window, cx| file_ops::tell(&notice, window, cx));
            if shown.is_err() {
                log::debug!("a drive was ejected after its window closed");
            }
        });
    })
    .detach();
}

/// What to tell the user after an eject (nothing when a disc tray simply opened).
fn notice_for(outcome: &Result<Ejected, EjectError>, name: &str) -> Option<Notice> {
    let failed = |text: String| Notice::warning(text::NOT_EJECTED_TITLE.to_owned(), text);
    match outcome {
        Ok(Ejected::TrayOpened) => None,
        Ok(Ejected::SafeToRemove) => Some(Notice::info_titled(
            text::SAFE_TITLE.to_owned(),
            text::safe_to_remove(name),
        )),
        Err(EjectError::InUse) => Some(failed(text::in_use(name))),
        Err(e @ (EjectError::NotEjectable | EjectError::Failed(_))) => {
            Some(failed(text::failed(name, &e.to_string())))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_outcome_is_told_in_plain_words() {
        let name = "USB Drive (H:)";
        assert_eq!(notice_for(&Ok(Ejected::TrayOpened), name), None);
        let safe = notice_for(&Ok(Ejected::SafeToRemove), name).expect("a notice");
        assert_eq!(safe.text, "USB Drive (H:) can be unplugged now.");
        let busy = notice_for(&Err(EjectError::InUse), name).expect("a notice");
        assert!(
            busy.text.contains("still open in another program"),
            "{busy:?}"
        );
        let odd = notice_for(&Err(EjectError::Failed("no".into())), name).expect("a notice");
        assert_eq!(odd.text, "Windows couldn't eject USB Drive (H:): no.");
    }
}
