//! The Recycle Bin as a place the folder view shows (Phase 3 task 11a): the page
//! ([`crate::recycle_bin::RecycleBinPage`]) is made when the Bin is shown and dropped when the
//! view goes elsewhere, so its watches stop with it.
//!
//! While it shows, the view keeps its toolbar (Back / Forward / Up, the path field naming the Bin,
//! the filter box) and status bar, and passes the list's keys (arrows, Page Up / Down, Home / End,
//! Ctrl+A, Ctrl+F, Escape), Del and Shift+Del (both ask, then delete for good: task 11c) and the
//! filter box's text on to the page. None of the folder's own actions are listened for here.

use gpui::{
    AppContext as _, Context, Div, Entity, InteractiveElement as _, ParentElement as _, Stateful,
    Styled as _, Subscription, Window,
};
use gpui_component::v_flex;

use super::filter_box::FilterBoxEvent;
use super::{ExplorerView, status_bar, toolbar};
use crate::keymap;
use crate::recycle_bin::RecycleBinPage;

/// The Bin's page while it shows, and the view's watch on it (its status bar follows the page).
pub(super) struct BinShown {
    page: Entity<RecycleBinPage>,
    _redraw: Subscription,
}

impl ExplorerView {
    /// The Bin's page, while it shows.
    pub(super) fn bin_page(&self) -> Option<&Entity<RecycleBinPage>> {
        self.bin.as_ref().map(|bin| &bin.page)
    }

    /// Shows the Recycle Bin: the folder's list stops, and the Bin is read.
    pub(super) fn show_recycle_bin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_listing(window, cx);
        if self.bin.is_none() {
            let focus = self.focus.clone();
            let page = cx.new(|cx| RecycleBinPage::new(focus, cx));
            let redraw = cx.observe(&page, |_, _, cx| cx.notify());
            self.bin = Some(BinShown {
                page,
                _redraw: redraw,
            });
        }
        cx.notify();
    }

    /// Passes the filter box on to the Bin's page. Returns `false` if the Bin isn't showing.
    pub(super) fn bin_filter_box(
        &mut self,
        event: &FilterBoxEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(page) = self.bin_page().cloned() else {
            return false;
        };
        match event {
            FilterBoxEvent::Changed(text) => page.update(cx, |page, cx| page.set_filter(text, cx)),
            FilterBoxEvent::Submit => {
                page.update(cx, |page, cx| page.filter_submitted(cx));
                self.focus.focus(window, cx);
            }
            FilterBoxEvent::Done => self.focus.focus(window, cx),
            FilterBoxEvent::FocusChanged => {}
        }
        true
    }

    /// The status bar's text while the Bin shows.
    pub(super) fn bin_status(&self, cx: &gpui::App) -> Option<String> {
        self.bin_page().map(|page| page.read(cx).status_text())
    }
}

/// Draws the view while the Bin shows: `view` is its element with the keys every place has;
/// `sidebar_room` the room left for the sidebar beneath the toolbar.
pub(super) fn render(
    explorer: &ExplorerView,
    view: Stateful<Div>,
    page: Entity<RecycleBinPage>,
    sidebar_room: gpui::Rems,
    cx: &mut Context<ExplorerView>,
) -> Stateful<Div> {
    let on = |page: &Entity<RecycleBinPage>,
              act: fn(&mut RecycleBinPage, &mut Context<RecycleBinPage>)| {
        let page = page.downgrade();
        move |_: &ExplorerView, cx: &mut Context<ExplorerView>| {
            if page.update(cx, act).is_err() {
                log::debug!("a key reached the Recycle Bin after its page closed");
            }
        }
    };
    let p = &page;
    view.on_action(listen::<keymap::MoveUp>(
        on(p, |b, cx| b.move_cursor(-1, false, cx)),
        cx,
    ))
    .on_action(listen::<keymap::MoveDown>(
        on(p, |b, cx| b.move_cursor(1, false, cx)),
        cx,
    ))
    .on_action(listen::<keymap::MovePageUp>(
        on(p, |b, cx| b.move_page(-1, false, cx)),
        cx,
    ))
    .on_action(listen::<keymap::MovePageDown>(
        on(p, |b, cx| b.move_page(1, false, cx)),
        cx,
    ))
    .on_action(listen::<keymap::MoveHome>(
        on(p, |b, cx| b.move_to_end(false, false, cx)),
        cx,
    ))
    .on_action(listen::<keymap::MoveEnd>(
        on(p, |b, cx| b.move_to_end(true, false, cx)),
        cx,
    ))
    .on_action(listen::<keymap::ExtendUp>(
        on(p, |b, cx| b.move_cursor(-1, true, cx)),
        cx,
    ))
    .on_action(listen::<keymap::ExtendDown>(
        on(p, |b, cx| b.move_cursor(1, true, cx)),
        cx,
    ))
    .on_action(listen::<keymap::ExtendPageUp>(
        on(p, |b, cx| b.move_page(-1, true, cx)),
        cx,
    ))
    .on_action(listen::<keymap::ExtendPageDown>(
        on(p, |b, cx| b.move_page(1, true, cx)),
        cx,
    ))
    .on_action(listen::<keymap::ExtendHome>(
        on(p, |b, cx| b.move_to_end(false, true, cx)),
        cx,
    ))
    .on_action(listen::<keymap::ExtendEnd>(
        on(p, |b, cx| b.move_to_end(true, true, cx)),
        cx,
    ))
    .on_action(listen::<keymap::SelectAll>(
        on(p, RecycleBinPage::select_all),
        cx,
    ))
    .on_action(delete_key::<keymap::DeleteSelected>(p, cx))
    .on_action(delete_key::<keymap::DeleteForGood>(p, cx))
    .on_action(cx.listener(|v, _: &keymap::FocusFilter, w, cx| {
        v.filter_box.update(cx, |f, cx| f.focus(w, cx));
    }))
    .on_action(cx.listener(|v, _: &keymap::ClearFilter, w, cx| {
        if !v.clear_filter(w, cx) {
            cx.propagate();
        }
    }))
    .child(toolbar::render(explorer, cx))
    .child(
        v_flex()
            .flex_1()
            .min_h_0()
            .pl(sidebar_room)
            .child(page)
            .child(status_bar::render(explorer, cx)),
    )
}

/// Del or Shift+Del (`A`): in the Bin both ask, then delete the selected items for good.
fn delete_key<A: gpui::Action>(
    page: &Entity<RecycleBinPage>,
    cx: &mut Context<ExplorerView>,
) -> impl Fn(&A, &mut Window, &mut gpui::App) + 'static {
    let page = page.downgrade();
    cx.listener(move |_, _: &A, window, cx| {
        if page
            .update(cx, |page, cx| page.ask_delete_selected(window, cx))
            .is_err()
        {
            log::debug!("a key reached the Recycle Bin after its page closed");
        }
    })
}

/// A listener for the action `A` that runs `act` on the view.
fn listen<A: gpui::Action>(
    act: impl Fn(&ExplorerView, &mut Context<ExplorerView>) + 'static,
    cx: &mut Context<ExplorerView>,
) -> impl Fn(&A, &mut Window, &mut gpui::App) + 'static {
    cx.listener(move |view, _: &A, _, cx| act(view, cx))
}
