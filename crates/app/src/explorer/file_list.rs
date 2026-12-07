//! The details list (DESIGN.md, "File list"): a header row of sortable columns, then one row per
//! item (32 px, or shorter / taller with the row density setting; every other row shaded if the
//! user asked). Only the rows on screen are built (a virtual list), so 100,000 items scroll
//! smoothly.
//!
//! The header row (sorting, resizing and moving columns) is drawn by [`column_header`].
//!
//! Mouse: click selects, Ctrl+click toggles, Shift+click selects a range, double-click opens, a
//! click on empty space clears the selection (a strip right of the columns and a few rows after
//! the last item are always empty space, for the folder's own menu). The item being renamed
//! shows its name field instead of its name ([`super::renaming`]); a new item being named gets a
//! row of its own above the others ([`super::creating`]). Dragging a row's icon or name drags the
//! selection out with Windows' own drag ([`crate::drag_drop::outgoing`]): to Explorer, other
//! programs, or anywhere in Shile (onto FAVORITES, a folder row, the tree); pressing a selected
//! row keeps the selection until the button comes up, so several can be dragged. Dragging from
//! anywhere else (empty space, a row's other columns) draws a box that selects the rows it
//! touches ([`super::box_selecting`]), as in Explorer's details view. Files dragged over the list
//! ([`crate::drag_drop`]) land in the folder row under the mouse, or anywhere else in the folder
//! shown; that row (or the whole list) is outlined. Keyboard handling lives in the view.
//!
//! Grouped ([`super::grouping`]), a heading line goes before each group: the list draws *lines*,
//! each a heading or a row ([`shile_core::grouping::Arrangement`]). A heading's click folds its
//! group away or opens it again.
//!
//! With "Expand folders in the list" on ([`super::inline_folders`]), every row's name starts with
//! an arrow column (a folder's arrow opens or closes it in place), indented a step per level
//! inside opened folders.

use shile_ui::metrics::dp;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use gpui::{
    AnyElement, Context, Entity, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, StyledText, div,
    prelude::FluentBuilder as _, uniform_list,
};
use gpui_component::{h_flex, scroll::ScrollableElement as _, v_flex};
use shile_core::columns::ColumnId;
use shile_core::grouping::{Group, Line};
use shile_core::inline_tree::Arrow;
use shile_core::search::inside::Snippet;
use shile_core::{Entry, EntryKind};
use shile_ui::icons::Icon;
use shile_ui::{ActiveColors as _, Colors, components::FileIcon, fonts, metrics};

use super::ExplorerView;
use super::cloud_sign;
use super::column_header;
use super::columns::{self, Column, Now};
use super::comparing;
use super::creating::{NewName, NewRow};
use super::name_marks::NameMarks;
use super::renaming::RowName;
use super::search_highlights;
use super::searching_inside;
use crate::drag_drop::{
    self,
    zones::{self, Depth, Zone},
};
use crate::icons::IconCache;
use crate::name_field::NameField;
use crate::settings;
use shile_core::icon_key::IconKey;

/// Draws the header and the rows.
pub fn render(view: &ExplorerView, cx: &mut Context<ExplorerView>) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let shown = columns::laid_out(&view.column_layout(cx));
    let count = view.arrangement().line_count();
    let new_row = view.new_row();
    let message = super::list_message::render(view, cx);
    let nesting = view.nests_folders();
    let new_row = new_row.map(|new| {
        let look = RowLook::of(view, cx);
        beside_spare_strip(new_item_row(new, &shown, look, nesting, &c, cx)).flex_none()
    });
    // A few places past the last item draw nothing (`view_rows` skips them): empty space to
    // right-click, seen once scrolled to the end.
    let list = uniform_list(
        "file-list",
        count + metrics::LIST_SPARE_ROWS,
        cx.processor(|view, range: Range<usize>, _window, cx| view_rows(view, range, cx)),
    )
    .track_scroll(view.scroll_handle())
    .flex_1()
    .min_h_0();
    // A sideways scroll moves the columns (the area around the list), never the rows.
    let mut list = list;
    list.style().restrict_scroll_to_axis = Some(true);

    // Narrower than its columns (a split window), the list scrolls sideways rather than
    // squeezing them.
    let min_width = columns::min_list_width(&view.column_layout(cx));
    let columns_scroll = view.columns_scroll().clone();
    let list_zone = list_zone(view, cx);
    let list_hovered = list_zone
        .as_ref()
        .is_some_and(|zone| zones::is_hovered(&zone.id, cx));
    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .relative()
        .bg(c.bg)
        // A thin scrollbar along the bottom when there's more to the right.
        .horizontal_scrollbar(&columns_scroll)
        .child(
            div()
                .id("file-list-area")
                .size_full()
                .overflow_x_scroll()
                // The wheel scrolls the rows; only a sideways scroll (Shift+wheel, a touchpad,
                // the scrollbar) moves the columns.
                .restrict_scroll_to_axis()
                .track_scroll(&columns_scroll)
                .child(
                    v_flex()
                        .size_full()
                        .min_w(min_width)
                        .child(column_header::render(view, &shown, cx))
                        .child(
                            v_flex()
                                .id("file-list-body")
                                .relative()
                                .flex_1()
                                .min_h_0()
                                // A click below the last row (or right of the rows) clears the
                                // selection; dragged, it draws a box.
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|view, event: &MouseDownEvent, window, cx| {
                                        view.space_pressed(event, window, cx)
                                    }),
                                )
                                // A right-click there: the folder's own menu (on the button's
                                // release, as in Explorer).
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
                                .children(super::whole_pc::card(view, cx))
                                // Last, so the box is drawn over the rows.
                                .children(crate::box_select::overlay(view, cx)),
                        ),
                ),
        )
}

/// The list's own drop zone: files dropped on its empty space (or on a file) land in the folder
/// shown. None on the Home page or in a computer's list of shared folders.
pub(super) fn list_zone(view: &ExplorerView, cx: &Context<ExplorerView>) -> Option<Zone> {
    let folder = view.place().folder()?;
    if folder.is_server() || view.in_archive() {
        return None;
    }
    let id = gpui::ElementId::NamedInteger("drop-list".into(), cx.entity_id().as_u64());
    let mut zone = Zone::into(id, folder.path(), folder.name(), Depth::Area);
    zone.view = Some(cx.entity().downgrade());
    Some(zone)
}

/// The drop zone of a folder row (or card): files dropped on it land inside.
pub(super) fn row_zone(
    entry: &Entry,
    folder: &Path,
    name: &str,
    view: gpui::EntityId,
) -> Option<Zone> {
    let path = entry.path_in(folder);
    if !entry.opens_as_folder() || crate::archives::is_packed(&path) {
        return None;
    }
    let id = gpui::ElementId::Name(
        format!(
            "drop-row:{}:{}",
            view.as_u64(),
            entry.relative_path().display()
        )
        .into(),
    );
    Some(Zone::into(id, path, name.to_owned(), Depth::Item))
}

/// Builds the lines in `range` (only the visible ones): group headings and rows.
fn view_rows(
    view: &mut ExplorerView,
    range: Range<usize>,
    cx: &mut Context<ExplorerView>,
) -> Vec<AnyElement> {
    let c = *cx.colors();
    let now = Now::take();
    let entries = view.rows().clone();
    let dir = view.contents().dir().to_path_buf();
    let visibility = *view.visibility();
    let shown = columns::laid_out(&view.column_layout(cx));
    let here = view.folder().clone();
    let look = RowLook::of(view, cx);
    let cut = crate::clipboard::cut_items(cx).read(cx).marked();
    let folder = here.path();
    let view_id = cx.entity_id();
    let arrangement = view.arrangement().clone();
    let grouped = arrangement.is_grouped();
    range
        .filter_map(|line| {
            let i = match arrangement.line(line) {
                Line::Item(i) => i,
                Line::Heading(g) => {
                    let group = arrangement.groups().get(g)?;
                    let heading = group_heading(g, group, look.height, &c, cx);
                    return Some(beside_spare_strip(heading).into_any_element());
                }
                Line::Gap => {
                    let gap = comparing::gap(look.height, &c);
                    return Some(beside_spare_strip(gap).into_any_element());
                }
                Line::Past => return None,
            };
            let entry = entries.get(i)?;
            let selected = view.selection().is_selected(i);
            let network = view.is_across_network(entry, cx);
            let icon = row_icon(entry, &dir, network, cx);
            let renaming = view.row_name(entry);
            let (name, field) = match renaming {
                Some(RowName::Field(field)) => (String::new(), Some(field)),
                Some(RowName::Shown(name)) => (name, None),
                None => (visibility.display_name(entry).to_owned(), None),
            };
            // Not while its name is being typed.
            let draggable = field.is_none();
            let zone = row_zone(entry, &folder, &name, view_id).filter(|_| field.is_none());
            let look = RowLook {
                selected,
                drop_target: zone.as_ref().is_some_and(|z| zones::is_hovered(&z.id, cx)),
                // By line where there are gaps, so both sides of a comparison are shaded alike.
                shaded: look.shaded && (if grouped { i } else { line }) % 2 == 1,
                cut: cut
                    .as_ref()
                    .is_some_and(|cut| crate::clipboard::is_cut(cut, &entry.path_in(&folder))),
                ..look
            };
            let name = match field {
                Some(field) => RowText::Field(field),
                None => {
                    let typed = view.typed_letters(&name);
                    if typed.is_empty() {
                        RowText::Name(name)
                    } else {
                        RowText::Found(name, typed)
                    }
                }
            };
            let size = view
                .sizing
                .label(entry)
                .unwrap_or_else(|| columns::size_label(entry));
            let arrow = view.inline_arrow(entry);
            let marks = NameMarks::of(&entry.path_in(&folder), cx);
            let folder = if view.spans_folders() {
                view.result_folder(entry)
            } else {
                String::new()
            };
            let cells = Cells {
                name,
                icon,
                size,
                arrow,
                folder,
                marks,
                snippet: view.snippet(entry),
                label: view.compared_label(i, cx),
                cloud: view.cloud_status(entry).map(|status| {
                    let folder = entry.kind == EntryKind::Dir;
                    cloud_sign::sign(("row-cloud", i), status, folder, selected, cx)
                }),
            };
            let row = row(i, entry, &shown, cells, look, draggable, now, &c, cx);
            // Near-misses under "Similar results" are drawn a little faded.
            let row = if view.is_similar_row(i) {
                row.opacity(metrics::SIMILAR_OPACITY)
            } else {
                row
            };
            let row = match zone {
                Some(zone) => zones::zone(row, move |_, _| Some(zone.clone())),
                None => row,
            };
            Some(beside_spare_strip(row).into_any_element())
        })
        .collect()
}

/// A group's heading line (DESIGN.md "File list"): an arrow (down while open), the heading and how
/// many items it holds, then a thin line across. A press folds the group away or opens it. Also
/// the icons view's headings ([`super::icon_grid`]).
pub(super) fn group_heading(
    g: usize,
    group: &Group,
    height: gpui::Rems,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> impl IntoElement + use<> {
    let arrow = if group.collapsed {
        Icon::ChevronRight
    } else {
        Icon::ChevronDown
    };
    let label = group.label.clone();
    h_flex()
        .id(("group-heading", g))
        .w_full()
        .h(height)
        .px(metrics::ROW_PADDING_X)
        .gap(dp(10.))
        .cursor_pointer()
        .hover(|s| s.bg(c.hover))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                view.focus_list(window, cx);
                view.toggle_group(&label, cx);
            }),
        )
        .child(
            div()
                .flex_none()
                .w(dp(16.))
                .flex()
                .justify_center()
                .child(arrow.render(dp(14.), c.muted)),
        )
        .child(
            div()
                .flex_none()
                .text_size(metrics::TEXT_BASE)
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(c.text)
                .whitespace_nowrap()
                .child(group.label.clone()),
        )
        .child(
            div()
                .flex_none()
                .text_size(metrics::TEXT_SMALL)
                .text_color(c.muted)
                .child(shile_core::format::count(group.total)),
        )
        .child(div().flex_1().min_w(dp(12.)).h(dp(1.)).bg(c.border))
}

/// Holds a row, leaving the empty strip at the list's right ([`metrics::LIST_SPARE_RIGHT`]) to
/// the list itself: a click or right-click there is on empty space.
fn beside_spare_strip(row: impl IntoElement) -> gpui::Div {
    div().w_full().pr(metrics::LIST_SPARE_RIGHT).child(row)
}

/// Folders get Shile's accent folder; files get Windows' icon once fetched, the badge until then.
/// `network` says whether `dir` is across the network.
pub(super) fn row_icon(
    entry: &Entry,
    dir: &Path,
    network: bool,
    cx: &mut Context<ExplorerView>,
) -> FileIcon {
    let icon = if entry.opens_as_folder() {
        FileIcon::folder()
    } else {
        let key = IconKey::for_entry(dir, entry);
        match IconCache::global(cx).update(cx, |cache, _| cache.icon(&key, network)) {
            Some(image) => FileIcon::image(image),
            None => FileIcon::file(entry.extension()),
        }
    };
    icon.link(entry.kind == EntryKind::Link)
}

/// What the Name column holds: the name, or the field it's being renamed in.
pub(super) enum RowText {
    Name(String),
    /// A search result's name, with the characters holding the typed words (highlighted).
    Found(String, Vec<usize>),
    Field(Entity<NameField>),
}

/// What a row's cells hold that isn't read straight from its entry.
struct Cells {
    name: RowText,
    icon: FileIcon,
    /// The Size column's text (a folder's measured size, see [`super::folder_sizing`]).
    size: String,
    /// The arrow column before the icon: `None` without one (folders can't be opened in the
    /// list), `Some(None)` empty (a file).
    arrow: Option<Option<Arrow>>,
    /// The Folder column's text (search results: where the item is).
    folder: String,
    /// What's marked after its name.
    marks: NameMarks,
    /// The line found inside the file, under its name ([`super::searching_inside`]).
    snippet: Option<Arc<Snippet>>,
    /// How it compares with the other folder's ([`super::comparing`]), at the Name column's end.
    label: Option<AnyElement>,
    /// Where it stands with its cloud service ([`cloud_sign`]), at the Name column's end.
    cloud: Option<AnyElement>,
}

/// How one row is drawn, apart from what's in it.
#[derive(Clone, Copy)]
struct RowLook {
    /// Its height (the row density).
    height: gpui::Rems,
    /// Whether it's selected.
    selected: bool,
    /// Whether it gets the alternate rows' shade (when not selected).
    shaded: bool,
    /// Whether the item is cut to the clipboard (drawn faded until pasted).
    cut: bool,
    /// Whether files dragged over the list would be dropped into this folder (outlined).
    drop_target: bool,
}

impl RowLook {
    /// The look the settings give every row (not selected; `shaded` means "shade odd rows").
    fn of(view: &ExplorerView, cx: &gpui::App) -> Self {
        let s = settings::current(cx);
        Self {
            height: view.list_row_height(cx),
            selected: false,
            shaded: s.shade_alternate_rows,
            cut: false,
            drop_target: false,
        }
    }
}

#[allow(clippy::too_many_arguments)] // one row's pieces; grouping them would only add noise
fn row(
    i: usize,
    entry: &Entry,
    shown: &[Column],
    cells: Cells,
    look: RowLook,
    draggable: bool,
    now: Now,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> gpui::Stateful<gpui::Div> {
    let c = *c;
    let selected = look.selected;
    let text = if selected { c.selected_text } else { c.text };
    let quiet = if selected { c.selected_text } else { c.muted };
    // Taken by the Name column (built once per row).
    let Cells {
        name,
        icon,
        size,
        arrow,
        folder,
        marks,
        snippet,
        mut label,
        mut cloud,
    } = cells;
    let mut folder = Some(folder);
    let mut icon = Some(icon);
    let mut name = Some(name);
    let mut size = Some(size);
    let mut row = h_flex()
        .id(("row", i))
        .w_full()
        .h(look.height)
        .px(metrics::ROW_PADDING_X)
        .text_size(metrics::TEXT_BASE)
        .when(selected, |this| this.bg(c.selection))
        .when(!selected && look.shaded, |this| this.bg(c.stripe))
        .when(!selected, |this| this.hover(move |s| s.bg(c.hover)))
        // Hidden items and cut ones are drawn faded, as in Explorer.
        .when(look.cut, |this| this.opacity(metrics::CUT_OPACITY))
        // Drawn first, so the row's text stays on top of it.
        .when(look.drop_target, |this| {
            this.relative().child(zones::outline(dp(0.), cx))
        })
        .when(!look.cut && entry.attributes.hidden, |this| {
            this.opacity(metrics::HIDDEN_OPACITY)
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                view.row_blank_pressed(i, event, window, cx);
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|view, _: &gpui::MouseUpEvent, _, cx| view.row_mouse_up(cx)),
        )
        // The menu opens as the button comes up (Explorer's way), so a wobble while releasing it
        // can't pick an entry.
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
    for (n, &column) in shown.iter().enumerate() {
        let content: AnyElement = match column.id {
            ColumnId::Name => match (icon.take(), name.take()) {
                (Some(icon), Some(name)) => {
                    let cell = name_cell(icon, name, marks, text, cx);
                    let cell = match &snippet {
                        Some(found) => searching_inside::with_snippet(cell, found, quiet, &c),
                        None => cell,
                    };
                    let grip = name_grip(i, cell, draggable, cx);
                    let name = match (arrow, label.take()) {
                        (Some(arrow), _) => {
                            indented(entry.depth(), arrow_slot(i, arrow, &c, cx), grip)
                        }
                        (None, Some(label)) => comparing::with_label(grip, label),
                        (None, None) => grip,
                    };
                    match cloud.take() {
                        Some(sign) => cloud_sign::at_end(name, sign),
                        None => name,
                    }
                }
                _ => div().into_any_element(),
            },
            ColumnId::Modified => quiet_text(columns::modified_label(entry, now), quiet),
            ColumnId::Type => quiet_text(columns::type_label(entry), quiet),
            ColumnId::Size => mono_text(size.take().unwrap_or_default(), quiet),
            ColumnId::Created => quiet_text(columns::created_label(entry, now), quiet),
            ColumnId::Extension => quiet_text(columns::extension_label(entry), quiet),
            ColumnId::Attributes => mono_text(columns::attributes_label(entry), quiet),
            ColumnId::Folder => quiet_text(folder.take().unwrap_or_default(), quiet),
        };
        row = row
            .child(columns::aligned(column, n == 0, columns::sized(column, div())).child(content));
    }
    row
}

/// Row `i`'s icon and name (`cell`): pressed, they select like the rest of the row; dragged (if
/// `draggable`: not while the name is typed), they carry the selection out, or just this row if
/// it wasn't selected. The rest of the row draws a box instead ([`super::box_selecting`]).
fn name_grip(
    i: usize,
    cell: AnyElement,
    draggable: bool,
    cx: &mut Context<ExplorerView>,
) -> AnyElement {
    let grip = div()
        .id(("row-name", i))
        .flex()
        .min_w_0()
        // The name field takes the whole column.
        .when(!draggable, |this| this.w_full())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                view.row_mouse_down(i, event, window, cx);
            }),
        )
        .child(cell);
    if !draggable {
        return grip.into_any_element();
    }
    let this = cx.entity().downgrade();
    drag_drop::outgoing::draggable(grip, move |window, cx| {
        this.update(cx, |view, cx| view.items_to_drag(i, window, cx))
            .ok()
            .flatten()
    })
    .into_any_element()
}

/// The Name column's start inside an opened folder's tree: indented a step per `depth`, then
/// the arrow column, then the icon and name (`rest`).
fn indented(depth: usize, arrow: AnyElement, rest: AnyElement) -> AnyElement {
    let depth = u16::try_from(depth).unwrap_or(u16::MAX);
    h_flex()
        .min_w_0()
        .w_full()
        .pl(metrics::LIST_TREE_INDENT * f32::from(depth))
        .child(arrow)
        .child(rest)
        .into_any_element()
}

/// The arrow column of row `i`: a folder's arrow (pressed, it opens or closes the folder in
/// place), or nothing (`None`: a file; an empty folder).
fn arrow_slot(
    i: usize,
    arrow: Option<Arrow>,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> AnyElement {
    let slot = div()
        .flex_none()
        .w(metrics::LIST_ARROW_COLUMN)
        .h_full()
        .flex()
        .items_center()
        .justify_center();
    let (icon, color) = match arrow {
        None | Some(Arrow::Empty) => return slot.into_any_element(),
        Some(Arrow::Closed) => (Icon::ChevronRight, c.muted),
        Some(Arrow::Open) => (Icon::ChevronDown, c.muted),
        Some(Arrow::Loading) => (Icon::ChevronDown, c.faint),
    };
    slot.id(("row-arrow", i))
        .cursor_pointer()
        .child(icon.render(metrics::LIST_ARROW_SIZE, color))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, _: &MouseDownEvent, window, cx| {
                // Only open or close: the row isn't selected or dragged by it.
                cx.stop_propagation();
                view.inline_toggle(i, window, cx);
            }),
        )
        .into_any_element()
}

/// The Name column: the icon, then the name and its marks, or the field it's being
/// typed in (which takes the whole column). Also the column view's rows ([`super::column_view`]).
pub(super) fn name_cell(
    icon: FileIcon,
    name: RowText,
    marks: NameMarks,
    color: gpui::Hsla,
    cx: &mut Context<ExplorerView>,
) -> AnyElement {
    let (name, field) = match name {
        RowText::Name(name) => (Some(StyledText::new(name)), None),
        RowText::Found(name, typed) => (
            Some(search_highlights::typed_highlights(name, &typed, cx)),
            None,
        ),
        RowText::Field(field) => (None, Some(field)),
    };
    h_flex()
        .gap(dp(10.))
        .min_w_0()
        .when(field.is_some(), |this| this.w_full())
        .child(icon)
        .when_some(field, |this, field| {
            // Pulled left by its inset and border, so the text stays where the name was.
            let inset = metrics::Scaled::current(cx).px(metrics::NAME_FIELD_INSET) + gpui::px(1.);
            // Clicks in the field place the caret; they mustn't reach the row.
            this.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .ml(-inset)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(field),
            )
        })
        .when_some(name, |this, name| {
            this.child(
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
            .children(marks.render(cx))
        })
        .into_any_element()
}

/// The row of a new item being named or made ([`super::creating`]), above the others: drawn as a
/// selected row, with only its Name column filled in.
fn new_item_row(
    new: NewRow,
    shown: &[Column],
    look: RowLook,
    nesting: bool,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> impl IntoElement + use<> {
    let name = match new.name {
        NewName::Field(field) => RowText::Field(field),
        NewName::Saving(name) => RowText::Name(name),
    };
    let mut icon = Some(if new.folder {
        FileIcon::folder()
    } else {
        FileIcon::file(&new.extension)
    });
    let mut name = Some(name);
    let mut row = h_flex()
        .id("new-item-row")
        .w_full()
        .h(look.height)
        .flex_none()
        .px(metrics::ROW_PADDING_X)
        .text_size(metrics::TEXT_BASE)
        .bg(c.selection)
        // A click on the row (not in the field) mustn't clear the list's selection behind it,
        // nor a right-click open the folder's menu.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_up(MouseButton::Right, |_, _, cx| cx.stop_propagation());
    for (n, &column) in shown.iter().enumerate() {
        // Only the Name column has anything in it (wherever it was moved to).
        let cell = (column.id == ColumnId::Name)
            .then(|| icon.take().zip(name.take()))
            .flatten();
        let content = match cell {
            // Lined up with the rows' icons when they have an arrow column.
            Some((icon, name)) if nesting => indented(
                0,
                arrow_slot(usize::MAX, None, c, cx),
                name_cell(icon, name, NameMarks::default(), c.selected_text, cx),
            ),
            Some((icon, name)) => name_cell(icon, name, NameMarks::default(), c.selected_text, cx),
            None => div().into_any_element(),
        };
        row = row
            .child(columns::aligned(column, n == 0, columns::sized(column, div())).child(content));
    }
    row
}

/// Text in a secondary colour, cut short with "…" if it doesn't fit.
pub(crate) fn quiet_text(text: String, color: gpui::Hsla) -> AnyElement {
    div()
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .text_color(color)
        .child(text)
        .into_any_element()
}

/// Short code-like text (sizes, attribute letters) in the mono font.
pub(crate) fn mono_text(text: String, color: gpui::Hsla) -> AnyElement {
    div()
        .font_family(fonts::MONO_FAMILY)
        .text_size(metrics::TEXT_MONO)
        .text_color(color)
        .child(text)
        .into_any_element()
}
