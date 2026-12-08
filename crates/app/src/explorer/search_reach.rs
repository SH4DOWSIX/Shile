//! Where the search box reaches ([`Reach`]): choosing it (Ctrl+F, Ctrl+Shift+F, F3, the panel), and
//! what it goes back to when a search ends: the folder shown, or the whole PC on the Home page,
//! which has no folder to search. The searching itself is in [`super::searching`].

use gpui::{Context, Div, InteractiveElement as _, Stateful, Window};
use shile_core::search::Reach;

use super::ExplorerView;
use crate::keymap;

/// Adds the search box's keys to the view's element (the Recycle Bin has its own).
pub(super) fn listen(view: Stateful<Div>, cx: &mut Context<ExplorerView>) -> Stateful<Div> {
    view.on_action(cx.listener(|v, _: &keymap::FocusFilter, w, cx| {
        v.choose_reach(Reach::ThisFolder, w, cx);
    }))
    .on_action(cx.listener(|v, _: &keymap::SearchSubfolders, w, cx| {
        v.choose_reach(Reach::Subfolders, w, cx);
    }))
    .on_action(cx.listener(|v, _: &keymap::SearchWholePc, w, cx| {
        v.choose_reach(Reach::WholePc, w, cx);
    }))
}

impl ExplorerView {
    /// Where the search box reaches now.
    pub(crate) fn search_reach(&self) -> Reach {
        self.search.reach
    }

    /// Whether the box can search here: in a folder, or from the Home page.
    pub(super) fn can_search(&self) -> bool {
        self.shows_folder() || self.at_home()
    }

    /// Where the box reaches when nothing else was chosen.
    fn resting_reach(&self) -> Reach {
        if self.at_home() {
            Reach::WholePc
        } else {
            Reach::ThisFolder
        }
    }

    /// Sets the box to reach what it does here until something else is chosen.
    pub(super) fn rest_reach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let reach = self.resting_reach();
        self.search.reach = reach;
        self.filter_box
            .update(cx, |b, cx| b.set_reach(reach, window, cx));
    }

    /// Ctrl+F / Ctrl+Shift+F: the box reaches `reach`, gets the keyboard, and what's typed is
    /// filtered or searched for there.
    pub(super) fn choose_reach(
        &mut self,
        reach: Reach,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A tag's items are only filtered.
        let reach = if self.shown_tag().is_some() {
            Reach::ThisFolder
        } else if self.at_home() {
            // No folder to search.
            Reach::WholePc
        } else {
            reach
        };
        self.filter_box.update(cx, |b, cx| {
            b.set_reach(reach, window, cx);
            b.focus(window, cx);
        });
        if reach == self.search.reach || !self.can_search() {
            return;
        }
        let typed = self.filter_box.read(cx).text(cx);
        self.search.reach = reach;
        self.search.own_order = None;
        self.search.first_as_left = None;
        self.search.similar_open = None;
        if reach.reaches_other_folders() {
            // The filter gives way to the search.
            self.set_filter("", cx);
            self.search_typed(&typed, cx);
        } else {
            self.stop_search();
            self.search.text.clear();
            self.refresh_search_rows(cx);
            self.set_filter(&typed, cx);
        }
        cx.notify();
    }
}
