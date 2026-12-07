//! Draws the column view ([`super`]; DESIGN.md "Column view"): a strip of columns, 260 px each,
//! that scrolls sideways when they don't fit (the wheel scrolls a column's rows; Shift+wheel or a
//! touchpad the strip). Each column is a virtual list of rows: icon, name, and an arrow at the
//! right for a folder.
//!
//! The folder shown's column takes the list's mouse handling ([`super::super::file_list`]'s
//! rows: click, Ctrl / Shift, double-click, middle-click, right-click, dragging a row out,
//! dropping onto a folder row or the column, a box drawn from the empty space below the rows),
//! the name field while renaming, and a new item's row at its top. The side columns' rows mark
//! the folder on the way down and move the view when pressed (right-clicked: then the item's
//! menu opens).

use std::ops::Range;
use std::sync::Arc;

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, div,
    prelude::FluentBuilder as _, uniform_list,
};
use gpui_component::{h_flex, scroll::ScrollableElement as _, v_flex};
use shile_core::cloud;
use shile_core::column_view::Shown;
use shile_core::{Entry, EntryKind, Location};
use shile_ui::components::FileIcon;
use shile_ui::icons::Icon;
use shile_ui::metrics::{self, dp};
use shile_ui::{ActiveColors as _, Colors};

use super::super::ExplorerView;
use super::super::cloud_sign;
use super::super::creating::NewName;
use super::super::file_list::{RowText, list_zone, name_cell, row_icon, row_zone};
use super::super::name_marks::NameMarks;
use super::super::renaming::RowName;
use super::{Columns, SideColumn};
use crate::drag_drop::{self, zones};
use crate::places::Places;
use crate::{settings, strings};

/// Draws the strip of columns (in place of the details list).
pub fn render(view: &mut ExplorerView, cx: &mut Context<ExplorerView>) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let Columns { before, after } = view.sync_columns(cx);
    let height = metrics::row_height(settings::current(cx).row_density);
    let strip_scroll = view.columns_scroll().clone();
    let before: Vec<AnyElement> = before
        .into_iter()
        .enumerate()
        .map(|(k, column)| side_column(("column-before", k), column, height, &c, cx))
        .collect();
    let after = after.map(|column| side_column(("column-after", 0), column, height, &c, cx));
    let shown = shown_column(view, height, &c, cx);
    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .relative()
        .bg(c.bg)
        // A thin scrollbar along the bottom when there are more columns than fit.
        .horizontal_scrollbar(&strip_scroll)
        .child(
            h_flex()
                .id("column-strip")
                .size_full()
                .items_stretch()
                .overflow_x_scroll()
                // The wheel scrolls a column's rows; only a sideways scroll moves the strip.
                .restrict_scroll_to_axis()
                .track_scroll(&strip_scroll)
                .children(before)
                .child(shown)
                .children(after),
        )
}

/// A column's frame: 260 px wide, the full height, a line at its right.
fn frame(c: &Colors) -> gpui::Div {
    v_flex()
        .flex_none()
        .w(metrics::COLUMN_WIDTH)
        .h_full()
        .min_h_0()
        .border_r_1()
        .border_color(c.border)
}

/// How a row in a column looks, apart from what's in it.
#[derive(Clone, Copy)]
struct RowLook {
    height: gpui::Rems,
    /// Selected (the folder shown's column).
    selected: bool,
    /// The folder on the way down (a column at the left).
    marked: bool,
    /// Cut to the clipboard (faded until pasted).
    cut: bool,
    /// Files dragged over it would land inside (outlined).
    drop_target: bool,
}

/// One row's frame: the look, the name cell, and a folder's arrow at the right.
fn row_frame(
    id: impl Into<gpui::ElementId>,
    entry: Option<&Entry>,
    cell: AnyElement,
    look: RowLook,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> gpui::Stateful<gpui::Div> {
    let c = *c;
    let selected = look.selected;
    let folder = entry.is_some_and(Entry::opens_as_folder);
    let hidden = entry.is_some_and(|e| e.attributes.hidden);
    let arrow = if selected { c.selected_text } else { c.muted };
    h_flex()
        .id(id)
        .relative()
        .w_full()
        .h(look.height)
        .flex_none()
        .px(metrics::COLUMN_ROW_PADDING_X)
        .gap(metrics::COLUMN_ROW_GAP)
        .text_size(metrics::TEXT_BASE)
        .when(selected, |this| this.bg(c.selection))
        .when(!selected && look.marked, |this| this.bg(c.raised))
        .when(!selected && !look.marked, |this| {
            this.hover(move |s| s.bg(c.hover))
        })
        .when(look.cut, |this| this.opacity(metrics::CUT_OPACITY))
        .when(!look.cut && hidden, |this| {
            this.opacity(metrics::HIDDEN_OPACITY)
        })
        .when(look.drop_target, |this| {
            this.child(zones::outline(dp(0.), cx))
        })
        .child(div().flex_1().min_w_0().flex().child(cell))
        .when(folder, |this| {
            this.child(
                div()
                    .flex_none()
                    .child(Icon::ChevronRight.render(metrics::COLUMN_ARROW_SIZE, arrow)),
            )
        })
}

/// A short note in a column with nothing to list.
fn note(text: impl Into<gpui::SharedString>, c: &Colors) -> AnyElement {
    div()
        .pt(dp(16.))
        .px(metrics::COLUMN_ROW_PADDING_X)
        .text_size(metrics::TEXT_SMALL)
        .text_color(c.muted)
        .child(text.into())
        .into_any_element()
}

// ─── The side columns

/// A column beside the folder shown: the folders above it, or what's in the folder under the
/// cursor.
fn side_column(
    id: (&'static str, usize),
    column: SideColumn,
    height: gpui::Rems,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> AnyElement {
    let SideColumn {
        folder,
        shown,
        marked,
        scroll,
    } = column;
    let body = match shown {
        Shown::Loading => note(strings::COLUMN_READING, c),
        Shown::Failed(_) => note(strings::COLUMN_FAILED, c),
        Shown::Ready(entries) if entries.is_empty() => note(strings::COLUMN_EMPTY, c),
        Shown::Ready(entries) => {
            let count = entries.len();
            let network = Places::global(cx).read(cx).is_network(&folder);
            let mut list = uniform_list(
                id,
                count,
                cx.processor(move |view, range: Range<usize>, _window, cx| {
                    side_rows(view, &folder, &entries, marked, network, height, range, cx)
                }),
            )
            .track_scroll(&scroll)
            .flex_1()
            .min_h_0();
            list.style().restrict_scroll_to_axis = Some(true);
            list.into_any_element()
        }
    };
    frame(c).child(body).into_any_element()
}

/// The rows in `range` of a side column showing `folder`.
#[allow(clippy::too_many_arguments)] // one column's pieces, taken by the list's closure
fn side_rows(
    view: &mut ExplorerView,
    folder: &Location,
    entries: &Arc<[Entry]>,
    marked: Option<usize>,
    network: bool,
    height: gpui::Rems,
    range: Range<usize>,
    cx: &mut Context<ExplorerView>,
) -> Vec<AnyElement> {
    let c = *cx.colors();
    let dir = folder.path();
    let visibility = *view.visibility();
    range
        .filter_map(|i| {
            let entry = entries.get(i)?.clone();
            let icon = row_icon(&entry, &dir, network, cx);
            let name = RowText::Name(visibility.display_name(&entry).to_owned());
            let marks = NameMarks::of(&entry.path_in(&dir), cx);
            let cell = name_cell(icon, name, marks, c.text, cx);
            // Folders at the sides aren't measured, so what's in them isn't known.
            let folder_row = entry.kind == EntryKind::Dir;
            let cell = match cloud::shown(entry.attributes.cloud, folder_row, None) {
                Some(status) => {
                    let id = gpui::ElementId::Name(format!("side-cloud:{dir:?}:{i}").into());
                    let sign = cloud_sign::sign(id, status, folder_row, false, cx);
                    cloud_sign::at_end(cell, sign)
                }
                None => cell,
            };
            let look = RowLook {
                height,
                selected: false,
                marked: marked == Some(i),
                cut: false,
                drop_target: false,
            };
            let row_id = gpui::ElementId::Name(format!("side-row:{dir:?}:{i}").into());
            let folder = folder.clone();
            let (pressed_in, pressed) = (folder.clone(), entry.clone());
            let row = row_frame(row_id, Some(&entry), cell, look, &c, cx)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        let (folder, clicks) = (pressed_in.clone(), event.click_count);
                        view.column_item_pressed(folder, &pressed, clicks, window, cx);
                    }),
                )
                .on_mouse_up(
                    MouseButton::Right,
                    cx.listener(move |view, event: &gpui::MouseUpEvent, window, cx| {
                        cx.stop_propagation();
                        let held = event.modifiers;
                        view.column_item_right_clicked(folder.clone(), &entry, held, window, cx);
                    }),
                );
            Some(row.into_any_element())
        })
        .collect()
}

// ─── The folder shown

/// The folder shown's column: the real list.
fn shown_column(
    view: &ExplorerView,
    height: gpui::Rems,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> AnyElement {
    let c = *c;
    let message = super::super::list_message::render(view, cx);
    let new_row = view.new_row().map(|new| {
        let icon = if new.folder {
            FileIcon::folder()
        } else {
            FileIcon::file(&new.extension)
        };
        let name = match new.name {
            NewName::Field(field) => RowText::Field(field),
            NewName::Saving(name) => RowText::Name(name),
        };
        let cell = name_cell(icon, name, Default::default(), c.selected_text, cx);
        let look = RowLook {
            height,
            selected: true,
            marked: false,
            cut: false,
            drop_target: false,
        };
        row_frame("column-new-item", None, cell, look, &c, cx)
            // A click on the row (not in the field) mustn't clear the selection behind it, nor
            // a right-click open the folder's menu.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_up(MouseButton::Right, |_, _, cx| cx.stop_propagation())
    });
    // A few places past the last item draw nothing: empty space to right-click.
    let mut list = uniform_list(
        "column-shown",
        view.rows().len() + metrics::LIST_SPARE_ROWS,
        cx.processor(move |view, range: Range<usize>, _window, cx| {
            shown_rows(view, height, range, cx)
        }),
    )
    .track_scroll(view.scroll_handle())
    .flex_1()
    .min_h_0();
    list.style().restrict_scroll_to_axis = Some(true);
    let list_zone = list_zone(view, cx);
    let list_hovered = list_zone
        .as_ref()
        .is_some_and(|zone| zones::is_hovered(&zone.id, cx));
    frame(&c)
        .child(
            v_flex()
                .id("column-shown-body")
                .relative()
                .flex_1()
                .min_h_0()
                // A press below the rows clears the selection; dragged, it draws a box.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, event: &MouseDownEvent, window, cx| {
                        view.space_pressed(event, window, cx);
                    }),
                )
                .on_mouse_up(
                    MouseButton::Right,
                    cx.listener(|view, event: &gpui::MouseUpEvent, window, cx| {
                        view.space_right_click(event.modifiers, window, cx);
                    }),
                )
                .children(new_row)
                .child(list)
                .when(list_hovered, |this| this.child(zones::area_outline(cx)))
                .when_some(list_zone, |this, zone| {
                    zones::zone(this, move |_, _| Some(zone.clone()))
                })
                .children(message)
                .children(super::super::whole_pc::card(view, cx))
                // Last, so the box is drawn over the rows.
                .children(crate::box_select::overlay(view, cx)),
        )
        .into_any_element()
}

/// The rows in `range` of the folder shown's column (places past the last item draw nothing).
fn shown_rows(
    view: &mut ExplorerView,
    height: gpui::Rems,
    range: Range<usize>,
    cx: &mut Context<ExplorerView>,
) -> Vec<AnyElement> {
    let c = *cx.colors();
    let entries = view.rows().clone();
    let here = view.folder().clone();
    let folder = here.path();
    let network = Places::global(cx).read(cx).is_network(&here);
    let visibility = *view.visibility();
    let cut = crate::clipboard::cut_items(cx).read(cx).marked();
    let view_id = cx.entity_id();
    range
        .filter_map(|i| {
            let entry = entries.get(i)?;
            let selected = view.selection().is_selected(i);
            let (name, field) = match view.row_name(entry) {
                Some(RowName::Field(field)) => (String::new(), Some(field)),
                Some(RowName::Shown(name)) => (name, None),
                None => (visibility.display_name(entry).to_owned(), None),
            };
            let zone = row_zone(entry, &folder, &name, view_id).filter(|_| field.is_none());
            let look = RowLook {
                height,
                selected,
                marked: false,
                cut: cut
                    .as_ref()
                    .is_some_and(|cut| crate::clipboard::is_cut(cut, &entry.path_in(&folder))),
                drop_target: zone.as_ref().is_some_and(|z| zones::is_hovered(&z.id, cx)),
            };
            let draggable = field.is_none();
            let text = match field {
                Some(field) => RowText::Field(field),
                None => RowText::Name(name),
            };
            let color = if selected { c.selected_text } else { c.text };
            let icon = row_icon(entry, &folder, network, cx);
            let marks = NameMarks::of(&entry.path_in(&folder), cx);
            let cell = name_cell(icon, text, marks, color, cx);
            let cell = match view.cloud_status(entry) {
                Some(status) => {
                    let folder = entry.kind == EntryKind::Dir;
                    let sign = cloud_sign::sign(("column-cloud", i), status, folder, selected, cx);
                    cloud_sign::at_end(cell, sign)
                }
                None => cell,
            };
            let row = shown_row(i, entry, cell, look, draggable, &c, cx);
            let row = match zone {
                Some(zone) => zones::zone(row, move |_, _| Some(zone.clone())),
                None => row,
            };
            Some(row.into_any_element())
        })
        .collect()
}

/// Row `i` of the folder shown: pressed, it selects (as a details row's name does); dragged
/// (not while its name is typed), it carries the selection out.
fn shown_row(
    i: usize,
    entry: &Entry,
    cell: AnyElement,
    look: RowLook,
    draggable: bool,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> gpui::Stateful<gpui::Div> {
    let row = row_frame(("column-row", i), Some(entry), cell, look, c, cx)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                view.row_mouse_down(i, event, window, cx);
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|view, _: &gpui::MouseUpEvent, _, cx| view.row_mouse_up(cx)),
        )
        .on_mouse_up(
            MouseButton::Right,
            cx.listener(move |view, event: &gpui::MouseUpEvent, window, cx| {
                cx.stop_propagation();
                view.row_right_click(i, event.modifiers, window, cx);
            }),
        )
        .on_aux_click(cx.listener(move |view, event: &gpui::ClickEvent, _, cx| {
            if event.is_middle_click() {
                view.open_row_in_new_tab(i, cx);
            }
        }));
    if !draggable {
        return row;
    }
    let this = cx.entity().downgrade();
    drag_drop::outgoing::draggable(row, move |window, cx| {
        this.update(cx, |view, cx| view.items_to_drag(i, window, cx))
            .ok()
            .flatten()
    })
}
