//! Folders asked for from outside Shile ([`crate::launch`]), shown in this window: opened in a new
//! tab, with an item in them selected.

use gpui::{Context, Window};
use shile_core::Location;

use super::Shell;
use crate::explorer;

impl Shell {
    /// Opens `folder` (asked for from outside Shile) in a new tab of the side in use, with the
    /// item `select` selected.
    pub fn open_from_outside(
        &mut self,
        folder: Location,
        select: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_palette(window, cx);
        let Some(side) = self.sides.get(self.layout.in_use()) else {
            return;
        };
        side.pane.clone().update(cx, |pane, cx| {
            pane.open_place(folder.clone().into(), explorer::OpenIn::Here, window, cx);
        });
        if let Some(name) = select {
            self.select_in(folder, name, window, cx);
        }
    }

    /// Selects the item `name` in `folder`: in the tab in use if it shows that folder (it was just
    /// opened for this), otherwise in a new one.
    pub fn show_item(
        &mut self,
        folder: Location,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shows_it = self.sides.get(self.layout.in_use()).is_some_and(|side| {
            side.pane.read(cx).active_folder().is_some_and(|view| {
                let view = view.read(cx);
                view.shows_folder() && *view.folder() == folder
            })
        });
        if shows_it {
            self.select_in(folder, name, window, cx);
        } else {
            self.open_from_outside(folder, Some(name), window, cx);
        }
    }

    /// Selects the item `name` in `folder`, which the side in use was just opened with.
    pub fn select_in(
        &mut self,
        folder: Location,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self
            .sides
            .get(self.layout.in_use())
            .and_then(|side| side.pane.read(cx).active_folder().cloned());
        if let Some(view) = view {
            view.update(cx, |view, cx| {
                view.navigate_and_select(folder, name, window, cx);
            });
        }
    }
}
