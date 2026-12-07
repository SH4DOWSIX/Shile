//! Moving through the folder view's list with the keyboard: the arrow keys, Page Up / Page Down
//! and Home / End move the cursor (selecting the row it lands on); with Shift they extend the
//! selection instead. In the icons view the arrows move across and down the grid of cards
//! ([`shile_core::card_grid`]), and a page is the lines of cards on screen. In the details list
//! with "Expand folders in the list" on, → and ← open and close folders in place
//! ([`super::inline_folders`]). In the column view ← goes up and → into the folder under the
//! cursor ([`super::column_view`]). The keys are in [`crate::keymap`]; they're listened for only
//! while a folder shows.

use gpui::{App, Context, Div, InteractiveElement as _, ScrollStrategy, Stateful};
use shile_core::card_grid::Step;
use shile_ui::metrics;

use super::ExplorerView;
use crate::keymap;

/// Adds the cursor keys to the folder view's element.
pub(super) fn listen(view: Stateful<Div>, cx: &mut Context<ExplorerView>) -> Stateful<Div> {
    view.on_action(cx.listener(|v, _: &keymap::MoveUp, _, cx| v.go(Key::Up, false, cx)))
        .on_action(cx.listener(|v, _: &keymap::MoveDown, _, cx| v.go(Key::Down, false, cx)))
        .on_action(cx.listener(|v, _: &keymap::MoveLeft, w, cx| {
            if !v.columns_key(false, w, cx) && !v.inline_key(false, w, cx) {
                v.go(Key::Left, false, cx);
            }
        }))
        .on_action(cx.listener(|v, _: &keymap::MoveRight, w, cx| {
            if !v.columns_key(true, w, cx) && !v.inline_key(true, w, cx) {
                v.go(Key::Right, false, cx);
            }
        }))
        .on_action(cx.listener(|v, _: &keymap::MovePageUp, _, cx| v.go(Key::PageUp, false, cx)))
        .on_action(cx.listener(|v, _: &keymap::MovePageDown, _, cx| {
            v.go(Key::PageDown, false, cx);
        }))
        .on_action(cx.listener(|v, _: &keymap::MoveHome, _, cx| {
            v.move_to_end(false, false, cx);
        }))
        .on_action(cx.listener(|v, _: &keymap::MoveEnd, _, cx| {
            v.move_to_end(true, false, cx);
        }))
        .on_action(cx.listener(|v, _: &keymap::ExtendUp, _, cx| v.go(Key::Up, true, cx)))
        .on_action(cx.listener(|v, _: &keymap::ExtendDown, _, cx| v.go(Key::Down, true, cx)))
        .on_action(cx.listener(|v, _: &keymap::ExtendLeft, _, cx| v.go(Key::Left, true, cx)))
        .on_action(cx.listener(|v, _: &keymap::ExtendRight, _, cx| v.go(Key::Right, true, cx)))
        .on_action(cx.listener(|v, _: &keymap::ExtendPageUp, _, cx| v.go(Key::PageUp, true, cx)))
        .on_action(cx.listener(|v, _: &keymap::ExtendPageDown, _, cx| {
            v.go(Key::PageDown, true, cx);
        }))
        .on_action(cx.listener(|v, _: &keymap::ExtendHome, _, cx| {
            v.move_to_end(false, true, cx);
        }))
        .on_action(cx.listener(|v, _: &keymap::ExtendEnd, _, cx| {
            v.move_to_end(true, true, cx);
        }))
}

/// A key that moves the cursor (Home and End aside).
#[derive(Clone, Copy)]
enum Key {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
}

impl ExplorerView {
    /// Moves the cursor as `key` says, selecting or extending (with Shift): by rows in the
    /// details list (Left and Right do nothing there, unless they open or close a folder in
    /// place), across and down the grid in the icons view.
    fn go(&mut self, key: Key, extend: bool, cx: &mut Context<Self>) {
        if !self.shows_icons(cx) {
            let delta = match key {
                Key::Up => -1,
                Key::Down => 1,
                Key::PageUp => -self.page(cx),
                Key::PageDown => self.page(cx),
                Key::Left | Key::Right => return,
            };
            self.move_cursor(delta, extend, cx);
            return;
        }
        let step = match key {
            Key::Up => Step::Up,
            Key::Down => Step::Down,
            Key::Left => Step::Left,
            Key::Right => Step::Right,
            Key::PageUp => Step::LinesUp(self.grid_page(cx)),
            Key::PageDown => Step::LinesDown(self.grid_page(cx)),
        };
        let Some(target) = self.grid_target(step, cx) else {
            return;
        };
        self.selection.move_to(target, extend);
        self.reveal_row(target, ScrollStrategy::Nearest, cx);
        cx.notify();
    }

    /// Moves the cursor by `delta` rows (or to an end), selecting or extending.
    pub(super) fn move_cursor(&mut self, delta: isize, extend: bool, cx: &mut Context<Self>) {
        let len = self.rows.len();
        let Some(target) = self.selection.target(delta, len) else {
            return;
        };
        self.selection.move_to(target, extend);
        self.reveal_row(target, ScrollStrategy::Nearest, cx);
        cx.notify();
    }

    /// Home / End: the first or last row, selecting it (or extending to it with Shift).
    fn move_to_end(&mut self, last: bool, extend: bool, cx: &mut Context<Self>) {
        let len = self.rows.len();
        if len == 0 {
            return;
        }
        let target = if last { len - 1 } else { 0 };
        self.selection.move_to(target, extend);
        self.reveal_row(target, ScrollStrategy::Nearest, cx);
        cx.notify();
    }

    /// How many rows fit on screen (for Page Up / Page Down).
    fn page(&self, cx: &App) -> isize {
        let height = self.scroll.0.borrow().base_handle.bounds().size.height;
        let row = metrics::Scaled::current(cx).px(self.list_row_height(cx));
        let rows = (height / row).floor() as isize;
        rows.max(1) - 1
    }
}
