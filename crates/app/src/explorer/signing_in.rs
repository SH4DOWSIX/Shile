//! Signing in to a shared folder that wants a user name and password (Phase 7 task 5): a button
//! under the message saying so, which opens **Windows' own sign-in window** (Shile never sees the
//! password, [`shile_platform::connections`]), then reads the folder again.
//!
//! Nothing is asked until the button is pressed: a tab reopened at start-up never brings up a
//! window by itself.

use gpui::{Context, IntoElement, Window};
use gpui_component::Disableable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use shile_core::loader::Status;
use shile_core::navigation::Root;
use shile_core::{FsError, Location};
use shile_platform::connections::{self, SignInError};

use super::ExplorerView;
use crate::file_ops::{self, notices::Notice};
use crate::places::Places;
use crate::strings::network as text;

/// The Sign in button, if the folder couldn't be read and signing in might help.
pub(super) fn button(
    view: &ExplorerView,
    cx: &mut Context<ExplorerView>,
) -> Option<impl IntoElement + use<>> {
    let Status::Failed(error) = view.contents().status() else {
        return None;
    };
    let shared = match view.folder().root() {
        Root::Server(_) | Root::Share { .. } => true,
        Root::Drive(_) => Places::global(cx)
            .read(cx)
            .drive_of(view.folder())
            .is_some_and(|drive| drive.share.is_some()),
    };
    if !shared || !may_help(error) || view.in_archive() {
        return None;
    }
    let busy = view.signing_in;
    Some(
        Button::new("sign-in")
            .primary()
            .label(if busy {
                text::SIGNING_IN
            } else {
                text::SIGN_IN
            })
            .disabled(busy)
            .on_click(cx.listener(|view, _, window, cx| view.sign_in(window, cx))),
    )
}

/// Whether another account could open a shared folder that failed with `error`. Computers often
/// say only "access denied" to an account they don't know.
fn may_help(error: &FsError) -> bool {
    matches!(error, FsError::NeedsSignIn | FsError::AccessDenied)
}

impl ExplorerView {
    /// Opens Windows' sign-in window for the folder shown; once signed in, reads the folder again.
    fn sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.signing_in {
            return;
        }
        let folder = self.folder().clone();
        let owner = crate::shell::native_window(window);
        let (sender, receiver) = futures::channel::oneshot::channel();
        let asked = folder.clone();
        let spawned = std::thread::Builder::new()
            .name("sign-in".into())
            .spawn(move || {
                // The receiver is gone if the tab was closed meanwhile; nothing to do then.
                if sender.send(connections::sign_in(&asked, owner)).is_err() {}
            });
        if let Err(e) = spawned {
            log::warn!("could not start signing in: {e}");
            let failed = SignInError::Failed(FsError::Other(e.to_string()));
            self.signed_in(&folder, &Err(failed), window, cx);
            return;
        }
        self.signing_in = true;
        cx.notify();
        cx.spawn_in(window, async move |view, cx| {
            let outcome = receiver.await.unwrap_or(Err(SignInError::Cancelled));
            let told = view.update_in(cx, |view, window, cx| {
                view.signing_in = false;
                view.signed_in(&folder, &outcome, window, cx);
            });
            if told.is_err() {
                log::debug!("a tab closed while signing in");
            }
        })
        .detach();
    }

    /// Windows' sign-in window for `folder` is done.
    fn signed_in(
        &mut self,
        folder: &Location,
        outcome: &Result<(), SignInError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(notice) = notice_for(outcome, &folder.root().to_string()) {
            file_ops::tell(&notice, window, cx);
        }
        // Only if the tab still shows it (not a place gone to meanwhile).
        if outcome.is_ok() && self.place().folder().is_some_and(|f| f.same_folder(folder)) {
            self.refresh(window, cx);
        }
        cx.notify();
    }
}

/// What to tell the user afterwards (nothing when it worked, or when they changed their mind).
fn notice_for(outcome: &Result<(), SignInError>, place: &str) -> Option<Notice> {
    let why = match outcome {
        Ok(()) | Err(SignInError::Cancelled) => return None,
        Err(SignInError::OtherAccount) => text::other_account(place),
        Err(SignInError::Failed(FsError::NeedsSignIn)) => {
            text::not_signed_in(place, text::NOT_ACCEPTED)
        }
        Err(SignInError::Failed(e)) => text::not_signed_in(place, &e.to_string()),
    };
    Some(Notice::warning(text::NOT_SIGNED_IN_TITLE.to_owned(), why))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signing_in_is_offered_only_where_an_account_matters() {
        assert!(may_help(&FsError::NeedsSignIn));
        assert!(may_help(&FsError::AccessDenied));
        assert!(!may_help(&FsError::Unreachable));
        assert!(!may_help(&FsError::NotFound));
    }

    #[test]
    fn only_real_failures_are_told() {
        let place = r"\\nas\media";
        assert_eq!(notice_for(&Ok(()), place), None);
        assert_eq!(notice_for(&Err(SignInError::Cancelled), place), None);
        let refused = SignInError::Failed(FsError::NeedsSignIn);
        let refused = notice_for(&Err(refused), place).expect("a notice");
        assert!(refused.text.contains("wasn't accepted"), "{refused:?}");
        let other = notice_for(&Err(SignInError::OtherAccount), place).expect("a notice");
        assert!(other.text.contains("another account"), "{other:?}");
    }
}
