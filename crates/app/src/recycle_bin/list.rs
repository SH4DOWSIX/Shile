//! Draws the Recycle Bin page: the strip above the list ([`super::strip`]), a header of sortable
//! columns (click to sort, again to reverse), then one row per item (only the rows on screen are
//! built), or a line saying the Bin is being read, is empty, or has nothing matching the filter.
//! Narrower than its columns (a split window), the list scrolls sideways rather than squeezing
//! them.
//!
//! Pressing a row's blank part (not its icon or name) or the empty space and dragging draws a box
//! that selects the rows it touches ([`crate::box_select`]), as in the folder list.
//!
//! The columns are fixed (Explorer's Recycle Bin's): they can't be resized, moved or hidden, unlike
//! a folder's. Rows look like a folder's rows ([`crate::explorer`]'s list), and use its labels.

use std::ops::Range;

use gpui::{
    AnyElement, ClickEvent, Context, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, MouseUpEvent, ParentElement as _, Rems, Render,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _,
    uniform_list,
};
use gpui_component::{h_flex, scroll::ScrollableElement as _, v_flex};
use shile_core::format;
use shile_core::icon_key::IconKey;
use shile_core::recycle_bin::{BinColumn, Recycled};
use shile_ui::metrics::dp;
use shile_ui::{ActiveColors as _, Colors, components::FileIcon, icons::Icon, metrics};

use super::RecycleBinPage;
use crate::explorer::{columns, file_list};
use crate::icons::IconCache;
use crate::{settings, strings};

impl Render for RecycleBinPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let count = self.rows.len();
        let message = if count > 0 {
            None
        } else if !self.read_once {
            Some(strings::recycle_bin::READING.to_owned())
        } else if let Some(query) = self.filter_query() {
            Some(strings::recycle_bin::no_match(query))
        } else {
            Some(strings::recycle_bin::EMPTY.to_owned())
        };
        let mut list = uniform_list(
            "bin-list",
            count,
            cx.processor(|page, range: Range<usize>, _window, cx| page.view_rows(range, cx)),
        )
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();
        // A sideways scroll moves the columns (the area around the list), never the rows.
        list.style().restrict_scroll_to_axis = Some(true);
        let area = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .relative()
            .bg(c.bg)
            .horizontal_scrollbar(&self.columns_scroll)
            .child(
                div()
                    .id("bin-list-area")
                    .size_full()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.columns_scroll)
                    .child(
                        v_flex()
                            .size_full()
                            .min_w(min_width())
                            .child(self.header(&c, cx))
                            .child(
                                v_flex()
                                    .id("bin-list-body")
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    // A click below the last row clears the selection;
                                    // dragged, it draws a box.
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|page, event: &MouseDownEvent, window, cx| {
                                            page.space_pressed(event, window, cx);
                                        }),
                                    )
                                    .child(list)
                                    .when_some(message, |this, message| {
                                        this.child(
                                            div()
                                                .absolute()
                                                .top(dp(40.))
                                                .left_0()
                                                .right_0()
                                                .flex()
                                                .justify_center()
                                                .text_color(c.muted)
                                                .child(message),
                                        )
                                    })
                                    // Right button up below the last row: the Bin's
                                    // own menu (a row's stops it reaching here).
                                    .on_mouse_up(
                                        MouseButton::Right,
                                        cx.listener(|page, event: &MouseUpEvent, window, cx| {
                                            page.focus.focus(window, cx);
                                            page.space_menu(event.modifiers, window, cx);
                                        }),
                                    )
                                    // Last, so the box is drawn over the rows.
                                    .children(crate::box_select::overlay(self, cx)),
                            ),
                    ),
            );
        v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.strip(&c, cx))
            .child(area)
    }
}

impl RecycleBinPage {
    /// The header row: each column's heading, with the sort arrow on the one sorted by.
    fn header(&self, c: &Colors, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = *c;
        let order = self.order;
        let mut row = h_flex()
            .flex_none()
            .h(metrics::LIST_HEADER_HEIGHT)
            .pl(metrics::ROW_PADDING_X)
            // Lined up with the rows, which stop short of the empty strip at the right.
            .pr(metrics::ROW_PADDING_X + metrics::LIST_SPARE_RIGHT)
            .border_b_1()
            .border_color(c.border);
        for (i, column) in BinColumn::ALL.into_iter().enumerate() {
            let arrow = (order.key == column).then(|| {
                let icon = if order.descending {
                    Icon::SortDown
                } else {
                    Icon::SortUp
                };
                icon.render(dp(12.), c.muted)
            });
            let label = h_flex()
                .gap(dp(4.))
                .when(right_aligned(column), |this| this.flex_row_reverse())
                .child(crate::explorer::heading_text(heading(column), &c))
                .children(arrow);
            let cell = aligned(column, i == 0, sized(column, div().id(("bin-column", i))))
                .cursor_pointer()
                .hover(move |s| s.bg(c.hover))
                .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                    page.sort_by(column, cx);
                }))
                .child(label);
            row = row.child(cell);
        }
        row
    }

    /// Builds the rows in `range` (only the visible ones).
    fn view_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = *cx.colors();
        let now = columns::Now::take();
        let s = settings::current(cx);
        let (height, shade) = (metrics::row_height(s.row_density), s.shade_alternate_rows);
        let rows = self.rows.clone();
        range
            .filter_map(|i| {
                let item = rows.get(i)?;
                let selected = self.selection.is_selected(i);
                let icon = row_icon(item, cx);
                let look = RowLook {
                    height,
                    selected,
                    shaded: shade && i % 2 == 1,
                };
                // Rows stop short of the empty strip at the right, as a folder's do, so they line
                // up with the header.
                Some(
                    div()
                        .w_full()
                        .pr(metrics::LIST_SPARE_RIGHT)
                        .child(row(i, item, icon, look, now, &c, cx))
                        .into_any_element(),
                )
            })
            .collect()
    }
}

/// The most characters the Original location column shows (it's 260 px wide).
const LOCATION_MAX_CHARS: usize = 30;

/// How one row is drawn, apart from what's in it.
#[derive(Clone, Copy)]
struct RowLook {
    height: Rems,
    selected: bool,
    /// Whether it gets the alternate rows' shade (when not selected).
    shaded: bool,
}

fn row(
    i: usize,
    item: &Recycled,
    icon: FileIcon,
    look: RowLook,
    now: columns::Now,
    c: &Colors,
    cx: &mut Context<RecycleBinPage>,
) -> impl IntoElement + use<> {
    let c = *c;
    let selected = look.selected;
    let text = if selected { c.selected_text } else { c.text };
    let quiet = if selected { c.selected_text } else { c.muted };
    let mut row = h_flex()
        .id(("bin-row", i))
        .w_full()
        .h(look.height)
        .px(metrics::ROW_PADDING_X)
        .text_size(metrics::TEXT_BASE)
        .when(selected, |this| this.bg(c.selection))
        .when(!selected && look.shaded, |this| this.bg(c.stripe))
        .when(!selected, |this| this.hover(move |s| s.bg(c.hover)))
        .when(item.entry.attributes.hidden, |this| {
            this.opacity(metrics::HIDDEN_OPACITY)
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |page, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                page.row_pressed(i, false, event, window, cx);
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |page, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                page.focus.focus(window, cx);
                page.row_right_clicked(i, cx);
            }),
        )
        // The menu opens as the button comes up, as Explorer's does.
        .on_mouse_up(
            MouseButton::Right,
            cx.listener(move |page, event: &MouseUpEvent, window, cx| {
                cx.stop_propagation();
                page.row_menu(i, event.modifiers, window, cx);
            }),
        );
    let mut icon = Some(icon);
    for (n, column) in BinColumn::ALL.into_iter().enumerate() {
        let content: AnyElement = match column {
            BinColumn::Name => {
                name_grip(i, name_cell(icon.take(), item.entry.name.clone(), text), cx)
            }
            // Long paths lose their middle folders, so the drive and the folder itself show.
            BinColumn::OriginalLocation => file_list::quiet_text(
                format::short_path(&item.original_text(), LOCATION_MAX_CHARS),
                quiet,
            ),
            BinColumn::Deleted => file_list::quiet_text(
                item.deleted
                    .map(|at| columns::time_label(at, now))
                    .unwrap_or_default(),
                quiet,
            ),
            // A folder's size too: the record says how much is inside it.
            BinColumn::Size => file_list::mono_text(format::size(item.entry.size), quiet),
            BinColumn::Type => file_list::quiet_text(columns::type_label(&item.entry), quiet),
            BinColumn::Modified => {
                file_list::quiet_text(columns::modified_label(&item.entry, now), quiet)
            }
        };
        row = row.child(aligned(column, n == 0, sized(column, div())).child(content));
    }
    row
}

/// Row `i`'s icon and name (`cell`): pressed, they select like the rest of the row, but never
/// start a box (as in the folder list, where they drag the items).
fn name_grip(i: usize, cell: AnyElement, cx: &mut Context<RecycleBinPage>) -> AnyElement {
    div()
        .id(("bin-row-name", i))
        .flex()
        .min_w_0()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |page, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                page.row_pressed(i, true, event, window, cx);
            }),
        )
        .child(cell)
        .into_any_element()
}

/// The Name column: the icon, then the name.
fn name_cell(icon: Option<FileIcon>, name: String, color: gpui::Hsla) -> AnyElement {
    h_flex()
        .gap(dp(10.))
        .min_w_0()
        .children(icon)
        .child(
            div()
                .relative()
                .top(metrics::TEXT_BESIDE_ICON_NUDGE)
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_color(color)
                .child(name),
        )
        .into_any_element()
}

/// Folders get Shile's accent folder; files get Windows' icon for the stored item once fetched,
/// the badge until then.
fn row_icon(item: &Recycled, cx: &mut Context<RecycleBinPage>) -> FileIcon {
    let entry = &item.entry;
    if entry.opens_as_folder() {
        return FileIcon::folder();
    }
    let (Some(dir), Some(stored_name)) = (item.stored.parent(), item.stored.file_name()) else {
        return FileIcon::file(entry.extension());
    };
    let key = IconKey::for_file(dir, stored_name, entry.extension());
    match IconCache::global(cx).update(cx, |cache, _| cache.icon(&key, false)) {
        Some(image) => FileIcon::image(image),
        None => FileIcon::file(entry.extension()),
    }
}

/// A column's heading.
pub(super) fn heading(column: BinColumn) -> &'static str {
    use strings::recycle_bin as s;
    match column {
        BinColumn::Name => s::COLUMN_NAME,
        BinColumn::OriginalLocation => s::COLUMN_ORIGINAL_LOCATION,
        BinColumn::Deleted => s::COLUMN_DELETED,
        BinColumn::Size => s::COLUMN_SIZE,
        BinColumn::Type => s::COLUMN_TYPE,
        BinColumn::Modified => s::COLUMN_MODIFIED,
    }
}

/// Sizes line up on the right, as in Explorer.
fn right_aligned(column: BinColumn) -> bool {
    column == BinColumn::Size
}

/// Gives a cell (heading or row) its column's width; the Name column takes the room left.
fn sized<E: gpui::Styled>(column: BinColumn, element: E) -> E {
    let element = element.h_full().overflow_hidden();
    match column.width() {
        Some(width) => element.flex_none().w(dp(width)),
        None => element.flex_1().min_w(columns::NAME_MIN_WIDTH),
    }
}

/// Lines up a cell's content: centred vertically, a gap before every column but the first, sizes
/// to the right.
fn aligned<E: gpui::Styled>(column: BinColumn, first: bool, element: E) -> E {
    let element = element.flex().items_center();
    let element = if first { element } else { element.pl(dp(12.)) };
    if right_aligned(column) {
        element.justify_end()
    } else {
        element
    }
}

/// The narrowest the list can be with every column fully showing.
fn min_width() -> Rems {
    let fixed: f32 = BinColumn::ALL.iter().filter_map(|c| c.width()).sum();
    dp(fixed) + columns::NAME_MIN_WIDTH + columns::row_sides()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_column_has_its_own_heading() {
        let headings: std::collections::HashSet<_> = BinColumn::ALL.map(heading).into();
        assert_eq!(headings.len(), BinColumn::ALL.len());
        assert!(BinColumn::ALL.iter().filter(|c| right_aligned(**c)).count() == 1);
    }
}
