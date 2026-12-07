//! Copying across while comparing: the strip's two copy buttons.
//!
//! Each copies what's selected on the side it copies from, or with nothing selected there, all that's
//! missing or older on the other side ([`shile_core::compare::across`]). It's one file operation like
//! a paste ([`crate::file_ops`]): names already taken are asked about (S2), one Ctrl+Z takes it all
//! back (S3), and nothing is ever deleted to make the folders match.

use gpui::{AppContext as _, Context, WeakEntity, Window};
use shile_core::compare::Side;
use shile_core::file_ops::Request;

use super::Comparison;
use crate::file_ops::{self, Performed, notices::Notice};
use crate::strings::compare as text;

/// How one of the copy buttons shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Offer {
    /// It copies what's selected.
    pub selected: bool,
    /// It can be clicked: what it copies is known, and no copy is running.
    pub ready: bool,
}

impl Comparison {
    fn view_at(&self, side: Side) -> &WeakEntity<crate::explorer::ExplorerView> {
        &self.views[usize::from(side == Side::Right)]
    }

    /// The button copying away from `from`.
    pub(super) fn offer(&self, from: Side, cx: &gpui::App) -> Offer {
        let view = self.view_at(from).upgrade();
        let view = view.as_ref().map(|view| view.read(cx));
        Offer {
            selected: view.is_some_and(|view| view.sends_selected()),
            ready: !self.copying && view.is_some_and(|view| view.can_send_across()),
        }
    }

    /// Copies from the side `from` to the other.
    pub(super) fn copy_across(&mut self, from: Side, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.view_at(from).upgrade() else {
            return;
        };
        // Still looking into folders: never part of what's meant.
        if !self.offer(from, cx).ready {
            return;
        }
        let Some(items) = view.read(cx).to_send_across() else {
            return;
        };
        let selected = view.read(cx).sends_selected();
        if items.is_empty() {
            let why = text::nothing_to_copy(selected, from);
            file_ops::tell(&Notice::plain(why), window, cx);
            return;
        }
        let request = Request::CopyEach { items };
        let owner = crate::shell::native_window(window);
        let asker = file_ops::asking_in(window);
        let result = file_ops::perform_asking(request, owner, Some(asker), cx);
        self.copying = true;
        cx.notify();
        let handle = window.window_handle();
        let view = view.downgrade();
        // Seen through by the window: the comparison may be over before the copy is.
        cx.spawn(async move |this, cx| {
            let performed = result.await;
            let over = this.update(cx, |this, cx| {
                this.copying = false;
                cx.notify();
            });
            if over.is_err() {
                log::debug!("a copy across outlived its comparison");
            }
            // Gone only if the app is closing.
            let Ok(performed) = performed else { return };
            let all_done = matches!(&performed, Performed::Ran { report, .. } if report.all_done());
            if selected && all_done && view.update(cx, |view, cx| view.sent_across(cx)).is_err() {
                log::debug!("a copy across outlived its folder view");
            }
            let told = cx.update_window(handle, |_, window, cx| {
                if let Some(notice) = outcome(&performed, from) {
                    file_ops::tell(&notice, window, cx);
                }
            });
            if told.is_err() {
                log::debug!("a copy across finished after its window closed");
            }
        })
        .detach();
    }
}

/// What's said once it's over. That it worked is said too: much of it may be inside folders, where
/// it doesn't show.
fn outcome(performed: &Performed, from: Side) -> Option<Notice> {
    performed.notice().or_else(|| match performed {
        Performed::Ran { plan, report, .. }
            if report.done() > 0 && !file_ops::notices::has_problem(plan, report) =>
        {
            Some(Notice::info(text::copied(report.done(), from)))
        }
        _ => None,
    })
}
