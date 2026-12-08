//! The sidebar's folder tree (Phase 1 task 19): an arrow beside each drive opens the folders
//! inside it, indented below, and so on down. Clicking a folder's name goes there; clicking its
//! arrow only opens or closes it. The folders above the current one open on their own (and close
//! again when the user moves elsewhere; see [`FolderTree`]), unless the user turned the setting
//! "Open to the current folder" off (Phase 2 task 7).
//!
//! [`SidebarTree`] holds the state (one per folder view) and lists folders on helper threads, one
//! per listing, so a slow drive or network folder never holds up anything else. The rest of this
//! module draws the arrows and rows for the sidebar. A folder row can be dragged out
//! ([`crate::drag_drop::outgoing`]): onto FAVORITES, another folder, Explorer or other programs.

use shile_ui::metrics::dp;
use std::cell::Cell;

use gpui::{
    AnyElement, Context, ElementId, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div,
};
use shile_core::folder_tree::{Arrow, Fold, FolderTree};
use shile_core::navigation::Root;
use shile_core::{Entry, Fs as _, FsError, Location, Visibility};
use shile_platform::WindowsFs;
use shile_ui::components::text_tooltip;
use shile_ui::{Colors, icons::Icon, metrics};

use super::{MenuFor, OnMenu, OnNavigate, drop_id, drop_into, goes_to, item, label, opens_menu};
use crate::{drag_drop, settings, strings};

/// The folder tree's state for one folder view.
#[derive(Default)]
pub struct SidebarTree {
    tree: FolderTree,
    /// The sidebar's scroll position, so a revealed folder can be scrolled into view.
    scroll: ScrollHandle,
    /// A folder was revealed and its row hasn't been scrolled into view yet (it may still be
    /// loading). Drawing reads it, hence the `Cell`.
    scroll_pending: Cell<bool>,
    /// Whether the last reveal followed the current folder (the "Open to the current folder"
    /// setting, then), so a change of the setting can be applied at once.
    following: bool,
}

impl SidebarTree {
    /// The state, for drawing.
    pub fn tree(&self) -> &FolderTree {
        &self.tree
    }

    /// The sidebar's scroll position.
    pub fn scroll_handle(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// Scrolls the sidebar to show its item number `index` (the current folder's row), once after
    /// each reveal, so the user can scroll away afterwards.
    pub fn scroll_into_view(&self, index: Option<usize>) {
        if let Some(index) = index
            && self.scroll_pending.replace(false)
        {
            self.scroll.scroll_to_item(index);
        }
    }

    /// Gives up scrolling to the current folder's row (the DRIVES section is collapsed).
    pub fn forget_scroll(&self) {
        self.scroll_pending.set(false);
    }

    /// Opens or closes `location` (its arrow was clicked). The rows above it may be folded or come
    /// back: the sidebar scrolls along, so its row stays under the mouse as far as it can.
    fn toggle(
        &mut self,
        location: &Location,
        visibility: &Visibility,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        // The user has taken over: don't jump to the current folder any more.
        self.scroll_pending.set(false);
        let before = self.tree.rows_before(location, visibility);
        let to_list = self.tree.toggle(location);
        let after = self.tree.rows_before(location, visibility);
        if let (Some(before), Some(after)) = (before, after)
            && before != after
        {
            let row = metrics::to_px(
                metrics::SIDEBAR_ITEM_HEIGHT + metrics::SIDEBAR_ROW_GAP,
                window,
            );
            let mut offset = self.scroll.offset();
            offset.y = (offset.y + row * (before as f32 - after as f32)).min(gpui::px(0.));
            self.scroll.set_offset(offset);
        }
        if let Some(to_list) = to_list {
            self.list(to_list, cx);
        }
        cx.notify();
    }

    /// Shows or folds the folders between the drive and where the tree starts again.
    fn toggle_fold(&mut self, root: &Location, cx: &mut Context<Self>) {
        // The folders come in right under the row clicked: no jumping to the current one.
        self.scroll_pending.set(false);
        self.tree.toggle_fold(root);
        cx.notify();
    }

    /// Opens the folders above `current`, the folder now shown (`None` on the Home page). Only
    /// drives have a tree, so elsewhere (and at Home) this just closes what an earlier reveal
    /// opened. With the setting "Open to the current folder" off, it only closes what an earlier
    /// reveal opened.
    pub fn reveal(&mut self, current: Option<&Location>, cx: &mut Context<Self>) {
        self.following = !settings::current(cx).keep_tree_closed;
        let on_a_drive = current.filter(|current| matches!(current.root(), Root::Drive(_)));
        if let Some(current) = on_a_drive.filter(|_| self.following) {
            self.scroll_pending.set(true);
            for location in self.tree.reveal(current) {
                self.list(location, cx);
            }
        } else {
            self.scroll_pending.set(false);
            self.tree.forget_reveal();
        }
        cx.notify();
    }

    /// Applies a change of the "Open to the current folder" setting at once: opens the folders
    /// above `current` (`None` on the Home page), or closes what earlier reveals opened.
    pub fn settings_changed(&mut self, current: Option<&Location>, cx: &mut Context<Self>) {
        if self.following == settings::current(cx).keep_tree_closed {
            self.reveal(current, cx);
        }
    }

    /// Refreshes the tree from a complete listing of `location` read by the folder view.
    pub fn listing_seen(&mut self, location: &Location, entries: &[Entry], cx: &mut Context<Self>) {
        if self.tree.listing_seen(location, entries) {
            cx.notify();
        }
    }

    /// Lists `location` on a helper thread and hands the result to the tree.
    fn list(&mut self, location: Location, cx: &mut Context<Self>) {
        let (sender, receiver) = futures::channel::oneshot::channel();
        let path = location.path();
        let spawned = std::thread::Builder::new()
            .name("folder-tree".to_owned())
            .spawn(move || {
                // The receiver is gone if the view closed meanwhile; nothing to do then.
                if sender.send(WindowsFs.read_dir(&path)).is_err() {}
            });
        if let Err(e) = spawned {
            log::warn!("could not list {location} for the folder tree: {e}");
            self.tree
                .loaded(&location, Err(FsError::Other(e.to_string())));
            return;
        }
        cx.spawn(async move |this, cx| {
            let result = receiver
                .await
                .unwrap_or_else(|_| Err(FsError::Other("the listing stopped".to_owned())));
            let updated = this.update(cx, |state, cx| {
                state.tree.loaded(&location, result);
                cx.notify();
            });
            if updated.is_err() {
                log::debug!("a folder tree listing arrived after its view closed");
            }
        })
        .detach();
    }
}

/// The arrow column at the left of a drive's or folder's row: an arrow that opens or closes it,
/// or nothing when it's known to have no folders inside.
pub fn arrow(
    location: &Location,
    arrow: Arrow,
    height: gpui::Rems,
    visibility: &Visibility,
    tree: &Entity<SidebarTree>,
    c: &Colors,
) -> AnyElement {
    let slot = div()
        .flex_none()
        .w(metrics::SIDEBAR_ARROW_COLUMN)
        // The row's gap is meant for icon and name; the arrow sits right up to the icon's column.
        .mr(-metrics::SIDEBAR_ITEM_GAP)
        .h(height)
        .flex()
        .items_center()
        .justify_center();
    let (icon, color) = match arrow {
        Arrow::None => return slot.into_any_element(),
        Arrow::Closed => (Icon::ChevronRight, c.muted),
        Arrow::Open => (Icon::ChevronDown, c.muted),
        Arrow::Loading => (Icon::ChevronDown, c.faint),
    };
    let tree = tree.clone();
    let target = location.clone();
    let visibility = *visibility;
    let hover = c.text;
    slot.id(ElementId::Name(SharedString::from(format!(
        "tree-arrow:{location}"
    ))))
    .cursor_pointer()
    .child(icon.render(metrics::SIDEBAR_ARROW_SIZE, color))
    .hover(move |s| s.text_color(hover))
    .on_click(move |_, window, cx| {
        // Only open or close: the row's own click (go there) mustn't happen too.
        cx.stop_propagation();
        tree.update(cx, |tree, cx| tree.toggle(&target, &visibility, window, cx));
    })
    .into_any_element()
}

/// The rows below `root` (a drive) while it's open, for the sidebar's list, and which of them is
/// `current`. A right-click on one shows Windows' menu for the folder.
pub fn rows(
    root: &Location,
    current: Option<&Location>,
    visibility: &Visibility,
    tree: &Entity<SidebarTree>,
    (on_navigate, on_menu): (&OnNavigate, &OnMenu),
    c: &Colors,
    cx: &gpui::App,
) -> (Vec<AnyElement>, Option<usize>) {
    let state = tree.read(cx).tree();
    let mut out = Vec::new();
    let mut current_row = None;
    if let Some(error) = state.error(root) {
        out.push(error_row(1, &error, c));
    }
    if let Some(fold) = state.fold(root) {
        out.push(fold_row(root, fold, tree, c));
    }
    for row in state.rows(root, visibility) {
        let here = current.is_some_and(|current| row.location.same_folder(current));
        if here {
            current_row = Some(out.len());
        }
        let id = ElementId::Name(SharedString::from(format!("tree:{}", row.location)));
        let drop_id = drop_id(tree.entity_id(), format!("tree:{}", row.location));
        let folder = item(id, here, c);
        let folder = drop_into(folder, drop_id, row.location.path(), row.name.clone(), cx)
            .h(metrics::SIDEBAR_ITEM_HEIGHT)
            .pl(metrics::SIDEBAR_TREE_INDENT * row.depth as f32)
            .child(arrow(
                &row.location,
                row.arrow.clone(),
                metrics::SIDEBAR_ITEM_HEIGHT,
                visibility,
                tree,
                c,
            ))
            .child(Icon::Folder.render(metrics::ICON_SIZE, if here { c.accent } else { c.muted }))
            .child(label(&row.name, c))
            // The whole path: a name this far in may be cut short.
            .tooltip(text_tooltip(row.location.to_string()));
        // Dragged out with Windows' own drag: onto FAVORITES, another folder, Explorer...
        let path = row.location.path();
        let folder = drag_drop::outgoing::draggable(folder, move |_, _| {
            Some(drag_drop::outgoing::Dragged::Files(vec![path.clone()]))
        });
        let folder = opens_menu(folder, MenuFor::Folder(row.location.clone()), on_menu);
        out.push(goes_to(folder, row.location.clone(), on_navigate).into_any_element());
        if let Some(error) = &row.error {
            out.push(error_row(row.depth + 1, error, c));
        }
    }
    (out, current_row)
}

/// The row standing for the folders between the drive and where the tree starts again: a click
/// shows or folds them, a hover says which they are.
fn fold_row(root: &Location, fold: &Fold, tree: &Entity<SidebarTree>, c: &Colors) -> AnyElement {
    let tree = tree.clone();
    let root = root.clone();
    let words = strings::tree_fold(fold.count, fold.open);
    let id = SharedString::from(format!("tree-fold:{root}"));
    item(ElementId::Name(id), false, c)
        .h(metrics::SIDEBAR_ITEM_HEIGHT)
        .pl(metrics::SIDEBAR_TREE_INDENT + metrics::SIDEBAR_ARROW_COLUMN)
        .child(
            label(&words, c)
                .text_size(metrics::TEXT_SMALL)
                .text_color(c.muted),
        )
        .tooltip(text_tooltip(fold.above().to_string()))
        .on_click(move |_, _, cx| tree.update(cx, |tree, cx| tree.toggle_fold(&root, cx)))
        .into_any_element()
}

/// A faint line under an open folder whose folders couldn't be read.
fn error_row(depth: usize, error: &FsError, c: &Colors) -> AnyElement {
    div()
        .flex_none()
        .w_full()
        .h(metrics::SIDEBAR_ITEM_HEIGHT)
        .flex()
        .items_center()
        .pl(metrics::SIDEBAR_TREE_INDENT * depth as f32 + metrics::SIDEBAR_ARROW_COLUMN)
        .pr(dp(8.))
        .child(
            label(&strings::tree_failed(&error.to_string()), c)
                .text_size(metrics::TEXT_SMALL)
                .text_color(c.faint),
        )
        .into_any_element()
}
