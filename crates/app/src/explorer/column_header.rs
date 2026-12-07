//! The details list's header row (DESIGN.md, "File list").
//!
//! - Click a heading to sort by it (again to reverse); Shift+click to sort by it second, where the
//!   first column ties (its arrow is fainter).
//! - Drag a heading onto another to move its column there.
//! - Drag the edge between two headings to resize; double-click the edge for the default width.
//! - Right-click: tick the columns to show (Name always shows; a column shown joins at the end),
//!   then "Use this view for every folder" and "Reset this folder's view".
//!
//! While search results or a tag's items show, a Folder column sits just after Name ([`ColumnLayout::with_folder`]):
//! its heading doesn't sort, and its width is kept by the view, never in the folder's layout
//! (resizes and moves made meanwhile are remembered for the folder without it).
//!
//! Columns are remembered per folder ([`crate::folder_views`]): a resize or move belongs to the
//! folder shown, and other folders keep theirs (or the default). A resize shows live while
//! dragging and is remembered when the mouse is released (so a drag changes the file once, not on
//! every mouse move). The rules for which column a drag resizes, and how far, live in
//! `shile_core::columns`.

use gpui::{
    AppContext as _, ClickEvent, Context, CursorStyle, DragMoveEvent, FontWeight,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Pixels,
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::h_flex;
use gpui_component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use shile_core::Location;
use shile_core::columns::{ColumnId, ColumnLayout};
use shile_ui::metrics::{Scaled, dp};
use shile_ui::{ActiveColors as _, Colors, icons::Icon, metrics};

use super::ExplorerView;
use super::columns::{self, Column};
use crate::{folder_views, strings};

/// The width of the grab area on a column edge.
const GRIP_WIDTH: gpui::Rems = dp(7.);
/// Names the header row for hover styles inside it.
const HEADER_GROUP: &str = "column-header";

/// A column edge being dragged.
pub(super) struct Resize {
    /// The edge: between column `boundary` and the next.
    boundary: usize,
    /// Where the mouse went down.
    start_x: Pixels,
    /// The layout when the drag started; each move is worked out from this, so nothing drifts.
    start: ColumnLayout,
    /// The layout shown while dragging.
    preview: ColumnLayout,
}

/// GPUI's drag value for a column edge (the details are in [`Resize`]).
struct ResizeDrag;

/// GPUI's drag value for a heading being moved.
struct MoveDrag {
    from: usize,
    label: SharedString,
}

impl ExplorerView {
    /// The column layout to draw: the one being dragged, or the folder's.
    pub(super) fn column_layout(&self, cx: &gpui::App) -> ColumnLayout {
        match &self.column_resize {
            Some(resize) => resize.preview.clone(),
            None => self.settled_layout(cx),
        }
    }

    /// The folder's layout, with the Folder column while the rows come from several folders.
    fn settled_layout(&self, cx: &gpui::App) -> ColumnLayout {
        let layout = match (self.shown_tag(), self.tagged_columns()) {
            (Some(_), Some(layout)) => layout.clone(),
            (Some(_), None) => ColumnLayout::default(),
            (None, _) => folder_views::columns_for(&self.folder, cx),
        };
        if self.spans_folders() {
            layout.with_folder(self.search_folder_width())
        } else {
            layout
        }
    }

    /// Remembers `layout` (as drawn) for the folder, keeping the Folder column's width apart.
    fn keep_layout(&mut self, layout: ColumnLayout, cx: &mut Context<Self>) {
        let (layout, folder_width) = layout.without_folder();
        if let Some(width) = folder_width {
            self.set_search_folder_width(width);
        }
        // A tag's list belongs to no folder: its columns stay with the view.
        if self.keep_tagged_columns(&layout) {
            return;
        }
        if layout != folder_views::columns_for(&self.folder, cx) {
            folder_views::remember_columns(&self.folder, layout, cx);
        }
    }

    fn start_resize(&mut self, boundary: usize, x: Pixels, cx: &gpui::App) {
        let start = self.settled_layout(cx);
        self.column_resize = Some(Resize {
            boundary,
            start_x: x,
            preview: start.clone(),
            start,
        });
    }

    /// Follows the mouse; `room` is the width the columns have between them. The layout keeps
    /// design pixels, so the mouse's real pixels are scaled back first.
    fn drag_resize(&mut self, x: Pixels, room: Pixels, scale: Scaled, cx: &mut Context<Self>) {
        let Some(resize) = &mut self.column_resize else {
            return;
        };
        let dx = scale.to_design(x - resize.start_x);
        let preview = resize
            .start
            .resized(resize.boundary, dx, scale.to_design(room));
        if preview != resize.preview {
            resize.preview = preview;
            cx.notify();
        }
    }

    /// Ends a resize on mouse release, saving the new widths if they changed.
    fn finish_resize(&mut self, cx: &mut Context<Self>) {
        let Some(resize) = self.column_resize.take() else {
            return;
        };
        if resize.preview != resize.start {
            self.keep_layout(resize.preview, cx);
        }
        cx.notify();
    }

    fn reset_column_width(&mut self, boundary: usize, cx: &mut Context<Self>) {
        self.column_resize = None;
        let layout = self.settled_layout(cx).reset_at(boundary);
        self.keep_layout(layout, cx);
        cx.notify();
    }

    fn move_column(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let layout = self.settled_layout(cx).moved(from, to);
        self.keep_layout(layout, cx);
        cx.notify();
    }
}

/// Draws the header row for `columns`.
pub(super) fn render(
    view: &ExplorerView,
    columns: &[Column],
    cx: &mut Context<ExplorerView>,
) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let order = view.list_order();
    let last = columns.len().saturating_sub(1);
    let folder = view.place().folder().cloned();
    let mut row = h_flex()
        .id("column-header")
        .group(HEADER_GROUP)
        .flex_none()
        .h(metrics::LIST_HEADER_HEIGHT)
        .pl(metrics::ROW_PADDING_X)
        // Lined up with the rows, which stop short of the empty strip at the right.
        .pr(metrics::ROW_PADDING_X + metrics::LIST_SPARE_RIGHT)
        .border_b_1()
        .border_color(c.border)
        .on_drag_move(
            cx.listener(|view, event: &DragMoveEvent<ResizeDrag>, window, cx| {
                let scale = Scaled::of(window);
                let room = event.bounds.size.width - scale.px(columns::row_sides());
                view.drag_resize(event.event.position.x, room, scale, cx);
            }),
        )
        // Together these see every release of the button, wherever the mouse is.
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|view, _, _, cx| view.finish_resize(cx)),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|view, _, _, cx| view.finish_resize(cx)),
        );
    for (i, column) in columns.iter().copied().enumerate() {
        let sorted = if column.id == ColumnId::Folder {
            // Not sorted by: Name's key stands in for it.
            None
        } else if order.key == column.key {
            Some(Sorted::First(order.descending))
        } else {
            order
                .then
                .filter(|then| then.key == column.key)
                .map(|then| Sorted::Second(then.descending))
        };
        let cell = columns::sized(column, div().relative())
            .child(heading(i, column, sorted, &c, cx))
            .when(i < last, |this| this.child(grip(i, view, &c, cx)));
        row = row.child(cell);
    }
    match folder {
        Some(folder) => row
            .context_menu(move |menu, _, cx| header_menu(menu, &folder, cx))
            .into_any_element(),
        // A tag's items: no folder to remember the columns for.
        None => row.into_any_element(),
    }
}

/// The header's right-click menu: which columns show, then make this folder's view everyone's,
/// or forget it.
fn header_menu(menu: PopupMenu, folder: &Location, cx: &gpui::App) -> PopupMenu {
    shile_ui::components::note_menu_opened();
    let layout = folder_views::columns_for(folder, cx);
    let mut menu = menu.label(strings::VIEW_MENU_COLUMNS);
    for id in ColumnId::ALL {
        let shown = layout.is_shown(id);
        let folder = folder.clone();
        menu = menu.item(
            PopupMenuItem::new(columns::label(id))
                .checked(shown)
                .disabled(id == ColumnId::Name)
                .on_click(move |_, _, cx| {
                    let layout = folder_views::columns_for(&folder, cx).with_shown(id, !shown);
                    folder_views::remember_columns(&folder, layout, cx);
                }),
        );
    }
    let menu = menu.separator();
    let own = folder_views::has_own(folder, cx);
    // Nothing to do when every folder already looks like this one.
    let anything_to_change = folder_views::count(cx) > 0;
    let (everywhere, reset) = (folder.clone(), folder.clone());
    menu.item(
        PopupMenuItem::new(strings::VIEW_MENU_USE_EVERYWHERE)
            .disabled(!anything_to_change)
            .on_click(move |_, _, cx| folder_views::use_everywhere(&everywhere, cx)),
    )
    .item(
        PopupMenuItem::new(strings::VIEW_MENU_RESET)
            .disabled(!own)
            .on_click(move |_, _, cx| folder_views::forget(&reset, cx)),
    )
}

/// Whether a column is sorted by, and which way (`true`: descending).
#[derive(Clone, Copy)]
enum Sorted {
    /// The column the list is sorted by.
    First(bool),
    /// The second column, used where the first ties (drawn fainter).
    Second(bool),
}

/// One heading: its label and sort arrow; click to sort (Shift+click: as the second column), drag
/// to move.
fn heading(
    i: usize,
    column: Column,
    sorted: Option<Sorted>,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> impl IntoElement + use<> {
    let c = *c;
    let label = h_flex()
        .gap(dp(4.))
        .when(column.align_right, |this| this.flex_row_reverse())
        .child(heading_text(column.label, &c))
        .when_some(sorted, |this, sorted| {
            let (descending, colour) = match sorted {
                Sorted::First(descending) => (descending, c.muted),
                Sorted::Second(descending) => (descending, c.faint),
            };
            let icon = if descending {
                Icon::SortDown
            } else {
                Icon::SortUp
            };
            this.child(icon.render(dp(12.), colour))
        });
    let drag = MoveDrag {
        from: i,
        label: column.label.into(),
    };
    columns::aligned(column, i == 0, div().id(("column", i)).size_full())
        .cursor_pointer()
        .hover(move |s| s.bg(c.hover))
        .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
            if column.id != ColumnId::Folder {
                view.sort_by(column, event.modifiers().shift, window, cx);
            }
        }))
        .on_drag(drag, |drag, _offset, _window, cx| {
            let ghost = Ghost {
                label: drag.label.clone(),
                colors: *cx.colors(),
            };
            cx.new(|_| ghost)
        })
        // Show where a dragged heading would land: on this heading's far side from where it came.
        .drag_over::<MoveDrag>(move |style, drag, _, _| {
            if drag.from < i {
                style.border_r_2().border_color(c.accent)
            } else if drag.from > i {
                style.border_l_2().border_color(c.accent)
            } else {
                style
            }
        })
        .on_drop(cx.listener(move |view, drag: &MoveDrag, _, cx| {
            view.move_column(drag.from, i, cx);
        }))
        .child(label)
}

/// A heading's text: small, uppercase, `faint` (GPUI has no letter-spacing, so DESIGN.md's
/// tracking is left out).
pub(crate) fn heading_text(label: &str, c: &Colors) -> impl IntoElement + use<> {
    div()
        .text_size(metrics::TEXT_HEADING)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c.faint)
        .child(label.to_uppercase())
}

/// The grab area on the right edge of column `boundary`. A faint line shows while the mouse is over
/// the header; it turns accent while dragged.
fn grip(
    boundary: usize,
    view: &ExplorerView,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> impl IntoElement + use<> {
    let c = *c;
    let dragging = view
        .column_resize
        .as_ref()
        .is_some_and(|r| r.boundary == boundary);
    let line = div()
        .w(px(1.))
        .h(dp(14.))
        .when(dragging, |this| this.bg(c.accent))
        .when(!dragging, |this| {
            this.group_hover(HEADER_GROUP, move |s| s.bg(c.border))
        });
    div()
        .id(("column-edge", boundary))
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(GRIP_WIDTH)
        .flex()
        .items_center()
        .justify_end()
        // Keep the heading underneath from also seeing the click (which would sort).
        .occlude()
        .cursor(CursorStyle::ResizeColumn)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                view.start_resize(boundary, event.position.x, cx);
            }),
        )
        .on_drag(ResizeDrag, |_, _, _, cx| cx.new(|_| gpui::EmptyView))
        .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
            if event.click_count() == 2 {
                view.reset_column_width(boundary, cx);
            }
        }))
        .child(line)
}

/// What follows the mouse while a heading is dragged.
struct Ghost {
    label: SharedString,
    colors: Colors,
}

impl Render for Ghost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        div()
            .h(metrics::LIST_HEADER_HEIGHT)
            .px(dp(12.))
            .flex()
            .items_center()
            .bg(c.raised)
            .border_1()
            .border_color(c.accent)
            .rounded(dp(6.))
            .opacity(0.9)
            .child(heading_text(&self.label, &c))
    }
}
