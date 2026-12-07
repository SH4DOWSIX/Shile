//! Opening and closing the command palette over the window, and doing what's chosen in it: the keyboard
//! goes back to where it was, and the command runs there.

use gpui::{AppContext as _, Context, Entity, FocusHandle, Subscription, Window};
use shile_core::{Location, Place};

use super::Shell;
use crate::command_palette::{self, CommandPalette, PaletteEvent, Target};
use crate::{explorer, settings};

/// The open command palette, and where the keyboard was before it opened.
pub(super) struct OpenPalette {
    pub(super) view: Entity<CommandPalette>,
    return_focus: FocusHandle,
    _subscription: Subscription,
}

impl Shell {
    /// Ctrl+Shift+P: opens the command palette, or closes it if it's open.
    pub(super) fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.close_palette(window, cx);
            return;
        }
        let Some(pane) = self.pane_in_use().cloned() else {
            return;
        };
        let return_focus = window
            .focused(cx)
            .unwrap_or_else(|| pane.read(cx).focus_handle().clone());
        let shown: Option<Location> =
            pane.read(cx)
                .active_folder()
                .and_then(|view| match view.read(cx).place() {
                    Place::Folder(location) => Some(location.clone()),
                    Place::Home | Place::RecycleBin | Place::Tagged(_) => None,
                });
        let current = settings::current(cx);
        let facts = command_palette::Facts {
            favorite: shown
                .as_ref()
                .map(|here| crate::favorites::contains(here, cx)),
            showing_hidden: current.show_hidden,
            showing_protected: current.show_protected_files,
            showing_extensions: !current.hide_extensions,
            preview_on: !current.hide_preview_pane,
            density: current.row_density,
            shading: current.shade_alternate_rows,
            expanding: current.expand_folders_in_list,
            split: self.layout.on,
            comparing: self.is_comparing(),
            pinned: pane.read(cx).active_is_pinned(),
            folder_tab: pane.read(cx).active_folder().is_some(),
            // Its own, and those no window shows ("Switch to the next workspace" needs two).
            workspaces: 1 + usize::from(crate::workspaces::next(self.workspace, cx).is_some()),
            undo: crate::file_ops::next_undo(cx),
            redo: crate::file_ops::next_redo(cx),
        };
        let here = self.workspace;
        let view = cx
            .new(|cx| CommandPalette::new(&return_focus, shown.as_ref(), &facts, here, window, cx));
        let subscription =
            cx.subscribe_in(&view, window, |shell, _, event, window, cx| match event {
                PaletteEvent::Dismissed => shell.close_palette(window, cx),
                PaletteEvent::Chose(target) => shell.palette_chose(target.clone(), window, cx),
            });
        self.palette = Some(OpenPalette {
            view,
            return_focus,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Closes the palette and gives the keyboard back to where it was.
    pub(super) fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.palette.take() {
            open.return_focus.focus(window, cx);
            cx.notify();
        }
    }

    /// Something was chosen in the palette: a command runs where the keyboard was, a folder opens
    /// in the side in use.
    pub(super) fn palette_chose(
        &mut self,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_palette(window, cx);
        match target {
            // Sent to the focused element, which is again where the keyboard was.
            Target::Run(action) => window.dispatch_action(action, cx),
            Target::Go(location) => {
                let Some(pane) = self.pane_in_use().cloned() else {
                    return;
                };
                let view = pane.read(cx).active_folder().cloned();
                match view {
                    Some(view) => view.update(cx, |view, cx| view.navigate(location, window, cx)),
                    None => pane.update(cx, |pane, cx| {
                        pane.open_place(location.into(), explorer::OpenIn::Here, window, cx);
                    }),
                }
            }
        }
    }
}
