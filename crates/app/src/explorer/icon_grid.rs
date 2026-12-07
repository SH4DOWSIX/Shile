//! The icons view (Phase 4 task 2, owner's mockup G3; DESIGN.md "Icons view"): the folder's items
//! as a grid of cards, each with a big picture (Windows' thumbnail, else the file type's big
//! icon, or the accent folder), the name, and a line of details (size and date). Only the lines
//! of cards on screen are built, as in the details list.
//!
//! Mouse and keys work as in the details list ([`super::file_list`]): click selects, Ctrl+click
//! toggles, Shift+click selects a range, double-click opens, middle-click opens a folder in a new
//! tab, right-click opens the menu; a card dragged carries the selection out, and a box drawn
//! from the empty space (between and around the cards) selects the cards it touches. The arrow
//! keys move in two directions ([`shile_core::card_grid`]). A folder card takes dropped files;
//! the item being renamed shows its name field, and a new item being named gets a card of its
//! own above the others. The grid's arithmetic, zooming and layout switching live in
//! [`super::layout`].
//!
//! Grouped ([`super::grouping`], Phase 4 task 8b), each group starts on a fresh line under a
//! heading like the details list's; a heading's click folds its group away or opens it again.
//! Headings are shorter than lines of cards, so the grid is a list whose lines differ in height
//! ([`shile_ui::components::varied_list`], laid out by [`shile_core::card_lines`]).

use std::ops::Range;
use std::path::Path;
use std::rc::Rc;

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    ObjectFit, ParentElement as _, Pixels, Rems, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Window, div, img, prelude::FluentBuilder as _, px,
};
use gpui_component::{h_flex, v_flex};
use shile_core::card_lines::GridLine;
use shile_core::grouping::Group;
use shile_core::thumbnails::{FileStamp, size_for};
use shile_core::view_layout::IconSize;
use shile_core::{Entry, EntryKind};
use shile_ui::components::{BigIcon, BigIconKind, varied_list};
use shile_ui::metrics::{self, dp};
use shile_ui::{ActiveColors as _, Colors, fonts};

use super::ExplorerView;
use super::cloud_sign;
use super::columns::{self, Now};
use super::creating::{NewName, NewRow};
use super::file_list;
use super::layout::grid_watcher;
use super::name_marks::NameMarks;
use super::renaming::RowName;
use crate::drag_drop::{self, zones};
use crate::icons::IconCache;
use crate::name_field::NameField;
use crate::places::Places;
use crate::thumbnails::Thumbnails;
use shile_core::icon_key::IconKey;

/// A card's sizes for a picture size, in pixels at 100 % UI scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CardSizes {
    /// The picture area.
    pub picture_w: f32,
    pub picture_h: f32,
    /// The whole card, border included.
    pub card_w: f32,
    pub card_h: f32,
}

impl CardSizes {
    pub fn of(size: IconSize) -> Self {
        let picture_w = f32::from(size.px());
        let picture_h = (picture_w * metrics::CARD_PICTURE_RATIO).round();
        let border = 2.;
        let padding = metrics::CARD_PADDING;
        Self {
            picture_w,
            picture_h,
            card_w: picture_w + 2. * padding + border,
            card_h: border
                + padding
                + picture_h
                + metrics::CARD_NAME_TOP
                + metrics::CARD_NAME_LINE
                + metrics::CARD_DETAIL_TOP
                + metrics::CARD_DETAIL_LINE
                + padding
                + 1.,
        }
    }

    /// How big a big icon (folder, file type) is drawn in the picture area.
    fn icon_side(self) -> f32 {
        (self.picture_h * metrics::CARD_ICON_SHARE).round()
    }
}

/// Draws the grid (in place of the details list).
pub fn render(view: &ExplorerView, cx: &mut Context<ExplorerView>) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let lines = view.card_lines(cx);
    let card = CardSizes::of(view.icon_size(cx));
    let message = super::list_message::render(view, cx);
    let new_card = view.new_row().map(|new| new_item_line(new, card, &c));
    let tops: Rc<[Pixels]> = lines.tops().iter().map(|&top| px(top)).collect();
    // A few lines' worth of empty space after the last card, to right-click.
    let spare = px(lines.grid().pitch_y * metrics::LIST_SPARE_ROWS as f32);
    let list = varied_list(
        "file-grid",
        tops,
        cx.processor(move |view, range: Range<usize>, window, cx| {
            view_lines(view, range, card, window, cx)
        }),
    )
    .track_scroll(view.scroll_handle())
    .bottom_space(spare)
    .flex_1()
    .min_h_0();
    let list_zone = file_list::list_zone(view, cx);
    let list_hovered = list_zone
        .as_ref()
        .is_some_and(|zone| zones::is_hovered(&zone.id, cx));
    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .relative()
        .bg(c.bg)
        .child(
            v_flex()
                .id("file-grid-body")
                .relative()
                .size_full()
                // A press on the empty space (around and between the cards) clears the selection;
                // dragged, it draws a box.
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
                .child(grid_watcher(view, cx))
                .children(new_card)
                .child(list)
                .when(list_hovered, |this| this.child(zones::area_outline(cx)))
                .when_some(list_zone, |this, zone| {
                    zones::zone(this, move |_, _| Some(zone.clone()))
                })
                .children(message)
                .children(super::whole_pc::card(view, cx))
                // Last, so the box is drawn over the cards.
                .children(crate::box_select::overlay(view, cx)),
        )
}

/// Builds the lines in `range` (only the visible ones): group headings and lines of cards.
fn view_lines(
    view: &mut ExplorerView,
    range: Range<usize>,
    card: CardSizes,
    window: &mut Window,
    cx: &mut Context<ExplorerView>,
) -> Vec<AnyElement> {
    let c = *cx.colors();
    let lines = view.card_lines(cx);
    let groups = view.arrangement().groups().to_vec();
    let entries = view.rows().clone();
    let here = view.folder().clone();
    let folder = here.path();
    let network = Places::global(cx).read(cx).is_network(&here);
    let visibility = *view.visibility();
    let cut = crate::clipboard::cut_items(cx).read(cx).marked();
    let view_id = cx.entity_id();
    let now = Now::take();
    // Real pixels per design pixel (UI scale and the screen's scaling), for asking pictures at
    // the size they're drawn.
    let real = f32::from(metrics::to_px(dp(1.), window)) * window.scale_factor();
    let thumb_px = (card.picture_w * real).round() as u32;
    let icon_px = size_for((card.icon_side() * real).round() as u32);
    range
        .map(|line| {
            let (first, len) = match lines.line(line) {
                Some(GridLine::Cards { first, len }) => (first, len),
                Some(GridLine::Heading(g)) => {
                    return match groups.get(g) {
                        Some(group) => heading_line(g, group, &c, cx).into_any_element(),
                        None => div().into_any_element(),
                    };
                }
                None => return div().into_any_element(),
            };
            let last = (first + len).min(entries.len());
            let cards: Vec<AnyElement> = (first..last)
                .filter_map(|i| {
                    let entry = entries.get(i)?;
                    let (name, field) = match view.row_name(entry) {
                        Some(RowName::Field(field)) => (String::new(), Some(field)),
                        Some(RowName::Shown(name)) => (name, None),
                        None => (visibility.display_name(entry).to_owned(), None),
                    };
                    let zone = file_list::row_zone(entry, &folder, &name, view_id)
                        .filter(|_| field.is_none());
                    let look = CardLook {
                        selected: view.selection().is_selected(i),
                        drop_target: zone.as_ref().is_some_and(|z| zones::is_hovered(&z.id, cx)),
                        cut: cut.as_ref().is_some_and(|cut| {
                            crate::clipboard::is_cut(cut, &entry.path_in(&folder))
                        }),
                        hidden: entry.attributes.hidden,
                    };
                    let picture = picture(entry, &folder, network, thumb_px, icon_px, card, cx);
                    let text = match field {
                        Some(field) => CardText::Field(field),
                        None => CardText::Name {
                            name,
                            marks: NameMarks::of(&entry.path_in(&folder), cx).render(cx),
                            cloud: view.cloud_status(entry).map(|status| {
                                let folder = entry.kind == EntryKind::Dir;
                                cloud_sign::sign(
                                    ("card-cloud", i),
                                    status,
                                    folder,
                                    look.selected,
                                    cx,
                                )
                            }),
                            details: details(entry, now),
                        },
                    };
                    let element = item_card(i, picture, text, look, card, &c, cx);
                    let element = match zone {
                        Some(zone) => zones::zone(element, move |_, _| Some(zone.clone())),
                        None => element,
                    };
                    Some(element.into_any_element())
                })
                .collect();
            line_of_cards(cards).into_any_element()
        })
        .collect()
}

/// A group's heading on a line of its own: the gap above (as above a line of cards), then the
/// details list's heading.
fn heading_line(
    g: usize,
    group: &Group,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> impl IntoElement + use<> {
    div()
        .w_full()
        .pt(dp(metrics::CARD_GAP))
        .child(file_list::group_heading(
            g,
            group,
            dp(metrics::GRID_HEADING_ROW),
            c,
            cx,
        ))
}

/// One line of the grid: the gap above it, the inset at its left, then its cards.
fn line_of_cards(cards: Vec<AnyElement>) -> gpui::Div {
    h_flex()
        .w_full()
        .items_start()
        .pt(dp(metrics::CARD_GAP))
        .pl(dp(metrics::GRID_INSET))
        .gap(dp(metrics::CARD_GAP))
        .children(cards)
}

/// A card's picture: the thumbnail if Windows has one, else the file type's big icon (the
/// outline with the extension until that's fetched), or the folder.
fn picture(
    entry: &Entry,
    folder: &Path,
    network: bool,
    thumb_px: u32,
    icon_px: u32,
    card: CardSizes,
    cx: &mut Context<ExplorerView>,
) -> AnyElement {
    let icon_side = dp(card.icon_side());
    let link = entry.kind == EntryKind::Link;
    if entry.opens_as_folder() {
        return BigIcon::new(BigIconKind::Folder, icon_side)
            .link(link)
            .into_any_element();
    }
    let stamp = FileStamp::of(folder, entry);
    // Windows can't look at a file packed in an archive.
    let thumb = if crate::archives::is_packed(&stamp.path) {
        None
    } else {
        Thumbnails::global(cx).update(cx, |t, _| t.picture(stamp, thumb_px, network))
    };
    if let Some(thumb) = thumb {
        return img(thumb)
            .w(dp(card.picture_w))
            .h(dp(card.picture_h))
            .object_fit(ObjectFit::Contain)
            .into_any_element();
    }
    let key = IconKey::for_entry(folder, entry);
    let kind =
        match IconCache::global(cx).update(cx, |icons, _| icons.icon_at(&key, network, icon_px)) {
            Some(image) => BigIconKind::Image(image),
            None => BigIconKind::File(entry.extension().to_uppercase()),
        };
    BigIcon::new(kind, icon_side).link(link).into_any_element()
}

/// The line under the name: a file's size and date, a folder's date.
fn details(entry: &Entry, now: Now) -> String {
    let size = columns::size_label(entry);
    let date = columns::modified_label(entry, now);
    match (size.is_empty(), date.is_empty()) {
        (false, false) => format!("{size} · {date}"),
        (false, true) => size,
        _ => date,
    }
}

/// What a card holds under its picture.
enum CardText {
    Name {
        name: String,
        /// What's marked after the name.
        marks: Option<AnyElement>,
        /// Where it stands with its cloud service ([`cloud_sign`]), at the line's end.
        cloud: Option<AnyElement>,
        details: String,
    },
    /// The name field, being typed in (it takes the details line's place too).
    Field(gpui::Entity<NameField>),
}

/// How a card is drawn, apart from what's in it.
#[derive(Clone, Copy)]
struct CardLook {
    selected: bool,
    /// Files dragged over the grid would be dropped into this folder (outlined).
    drop_target: bool,
    /// Cut to the clipboard (faded until pasted).
    cut: bool,
    /// A hidden item (faded, as in Explorer).
    hidden: bool,
}

/// Item `i`'s card: pressed, it selects; dragged (not while its name is typed), it carries the
/// selection out.
fn item_card(
    i: usize,
    picture: AnyElement,
    text: CardText,
    look: CardLook,
    card: CardSizes,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> gpui::Stateful<gpui::Div> {
    let draggable = matches!(text, CardText::Name { .. });
    let element = card_frame(("card", i), picture, text, look.selected, card, c)
        .when(look.cut, |this| this.opacity(metrics::CUT_OPACITY))
        .when(!look.cut && look.hidden, |this| {
            this.opacity(metrics::HIDDEN_OPACITY)
        })
        .when(look.drop_target, |this| {
            this.child(zones::outline(metrics::CARD_RADIUS, cx))
        })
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
        return element;
    }
    let this = cx.entity().downgrade();
    drag_drop::outgoing::draggable(element, move |window, cx| {
        this.update(cx, |view, cx| view.items_to_drag(i, window, cx))
            .ok()
            .flatten()
    })
}

/// A card's frame and contents: the picture area, then the name and details (or the name field).
fn card_frame(
    id: impl Into<gpui::ElementId>,
    picture: AnyElement,
    text: CardText,
    selected: bool,
    card: CardSizes,
    c: &Colors,
) -> gpui::Stateful<gpui::Div> {
    let c = *c;
    let padding = dp(metrics::CARD_PADDING);
    let below: AnyElement = match text {
        CardText::Name {
            name,
            marks,
            cloud,
            details,
        } => v_flex()
            .child(
                div()
                    .mt(dp(metrics::CARD_NAME_TOP))
                    .h(dp(metrics::CARD_NAME_LINE))
                    .line_height(dp(metrics::CARD_NAME_LINE))
                    .text_size(metrics::CARD_NAME_TEXT)
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(if selected { c.selected_text } else { c.text })
                    .flex()
                    .items_center()
                    .gap(metrics::TAG_DOT_GAP)
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(name),
                    )
                    .children(marks)
                    .children(cloud.map(|sign| div().flex_none().ml_auto().child(sign))),
            )
            .child(
                div()
                    .mt(dp(metrics::CARD_DETAIL_TOP))
                    .h(dp(metrics::CARD_DETAIL_LINE))
                    .line_height(dp(metrics::CARD_DETAIL_LINE))
                    .font_family(fonts::MONO_FAMILY)
                    .text_size(metrics::TEXT_MONO_SMALL)
                    .text_color(if selected { c.selected_text } else { c.muted })
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(details),
            )
            .into_any_element(),
        CardText::Field(field) => div()
            .mt(dp(metrics::CARD_NAME_TOP - 3.))
            .w_full()
            .flex()
            // Clicks in the field place the caret; they mustn't reach the card.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(field)
            .into_any_element(),
    };
    v_flex()
        .id(id)
        .relative()
        .flex_none()
        .w(dp(card.card_w))
        .h(dp(card.card_h))
        .p(padding)
        .pb(padding + dp(1.))
        .rounded(metrics::CARD_RADIUS)
        .border_1()
        .when(selected, |this| this.bg(c.selection).border_color(c.accent))
        .when(!selected, |this| {
            this.bg(c.surface)
                .border_color(c.border)
                .hover(move |s| s.bg(c.panel))
        })
        .child(
            div()
                .flex_none()
                .w(dp(card.picture_w))
                .h(dp(card.picture_h))
                .rounded(metrics::CARD_PICTURE_RADIUS)
                .bg(c.bg)
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(picture),
        )
        .child(below)
}

/// The card of a new item being named or made ([`super::creating`]), on a line of its own above
/// the others, drawn selected.
fn new_item_line(new: NewRow, card: CardSizes, c: &Colors) -> impl IntoElement + use<> {
    let side: Rems = dp(card.icon_side());
    let picture = if new.folder {
        BigIcon::new(BigIconKind::Folder, side)
    } else {
        BigIcon::new(BigIconKind::File(new.extension.to_uppercase()), side)
    }
    .into_any_element();
    let text = match new.name {
        NewName::Field(field) => CardText::Field(field),
        NewName::Saving(name) => CardText::Name {
            name,
            marks: None,
            cloud: None,
            details: String::new(),
        },
    };
    line_of_cards(vec![
        card_frame("new-item-card", picture, text, true, card, c)
            // A click on the card (not in the field) mustn't clear the selection behind it,
            // nor a right-click open the folder's menu.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_up(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .into_any_element(),
    ])
    .flex_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_follow_the_mockup() {
        // Medium pictures: 112 × 84 inside 8 px padding and a 1 px border.
        let card = CardSizes::of(IconSize::DEFAULT);
        assert_eq!((card.picture_w, card.picture_h), (112., 84.));
        assert_eq!(card.card_w, 130.);
        assert_eq!(card.card_h, 84. + 57.);
        // Bigger pictures make bigger cards, in step.
        let big = CardSizes::of(IconSize::new(256));
        assert_eq!(big.card_w - card.card_w, 144.);
        assert_eq!(big.picture_h, 192.);
    }
}
