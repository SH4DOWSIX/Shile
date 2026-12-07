//! The shelf under the list (DESIGN.md "Collection tray"): how many items are gathered, what can be
//! done with them, and the items themselves, each with a small X that takes it out. Only there
//! while something is gathered. Files dropped on it are gathered, never moved.

use std::path::Path;

use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, h_flex, v_flex};
use shile_core::icon_key::IconKey;
use shile_core::tray::Item;
use shile_core::{Entry, Location};
use shile_ui::ActiveColors as _;
use shile_ui::components::{FileIcon, IconButton, text_tooltip};
use shile_ui::icons::Icon;
use shile_ui::metrics::{self, dp};

use super::ExplorerView;
use crate::drag_drop::zones::{self, Depth, Target, Zone};
use crate::icons::IconCache;
use crate::places::Places;
use crate::strings::tray as text;
use crate::tray;

/// The most items drawn (all of them are still copied, moved or recycled).
const MOST_DRAWN: usize = 200;

/// The shelf for `view` (`None` while nothing is gathered).
pub fn render(view: &ExplorerView, cx: &mut Context<ExplorerView>) -> Option<AnyElement> {
    let items = tray::current(cx).items();
    let count = items.len();
    if count == 0 {
        return None;
    }
    let drawn: Vec<Item> = items.iter().take(MOST_DRAWN).cloned().collect();
    let c = *cx.colors();
    let mut chips = Vec::with_capacity(drawn.len());
    for (i, item) in drawn.iter().enumerate() {
        chips.push(chip(i, item, view, cx));
    }
    let zone = Zone {
        id: ElementId::NamedInteger("drop-tray".into(), cx.entity_id().as_u64()),
        target: Target::Tray,
        depth: Depth::Area,
        view: None,
        on_rest: None,
    };
    let hovered = zones::is_hovered(&zone.id, cx);
    let shelf = v_flex()
        .id("tray-shelf")
        .flex_none()
        .px(metrics::TRAY_PADDING_X)
        .py(metrics::TRAY_PADDING_Y)
        .gap(metrics::TRAY_PADDING_Y)
        .bg(c.surface)
        .border_t_1()
        .border_color(c.border)
        .child(heading(count, view, cx))
        .child(
            h_flex()
                .id("tray-items")
                .flex_wrap()
                .gap(metrics::TRAY_CHIP_GAP)
                .max_h(metrics::TRAY_ITEMS_MAX_HEIGHT)
                .overflow_y_scroll()
                .children(chips)
                .when(count > MOST_DRAWN, |this| {
                    this.child(
                        div()
                            .px(dp(6.))
                            .text_size(metrics::TEXT_SMALL)
                            .text_color(c.muted)
                            .child(text::more(count - MOST_DRAWN)),
                    )
                }),
        )
        .when(hovered, |this| this.child(zones::area_outline(cx)));
    Some(zones::zone(shelf, move |_, _| Some(zone.clone())).into_any_element())
}

/// "Tray · 3 items" and the buttons, which go on a line of their own where it's narrow.
fn heading(
    count: usize,
    view: &ExplorerView,
    cx: &mut Context<ExplorerView>,
) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let busy = tray::is_leaving(cx);
    let here = view.takes_tray();
    // Why a button is off, or else what it does.
    let why = |needs_folder: bool, does: &'static str| match (busy, needs_folder && !here) {
        (true, _) => text::BUSY,
        (_, true) => text::NOT_A_FOLDER,
        _ => does,
    };
    let button = |id: &'static str, label: &'static str, tip: &'static str, off: bool| {
        Button::new(id)
            .label(label)
            .tooltip(tip)
            .disabled(off)
            .h(metrics::TRAY_BUTTON_HEIGHT)
    };
    let (copy_tip, move_tip) = (
        why(true, text::COPY_HERE_TIP),
        why(true, text::MOVE_HERE_TIP),
    );
    let recycle_tip = why(false, text::RECYCLE_TIP);
    let off = busy || !here;
    let copy = button("tray-copy", text::COPY_HERE, copy_tip, off)
        .primary()
        .on_click(click(cx, |v, window, cx| v.bring_tray(false, window, cx)));
    let moving = button("tray-move", text::MOVE_HERE, move_tip, off)
        .on_click(click(cx, |v, window, cx| v.bring_tray(true, window, cx)));
    let recycle = button("tray-recycle", text::RECYCLE, recycle_tip, busy)
        .on_click(click(cx, |_, window, cx| tray::recycle(window, cx)));
    let empty = button("tray-empty", text::EMPTY, text::EMPTY_TIP, false)
        .ghost()
        .on_click(click(cx, |_, _, cx| tray::clear(cx)));
    h_flex()
        .flex_wrap()
        .gap(dp(8.))
        .child(
            h_flex()
                .flex_1()
                .min_w(metrics::TRAY_HEADING_MIN_WIDTH)
                .gap(dp(8.))
                .child(Icon::Tray.render(metrics::ICON_SIZE, c.accent))
                .child(
                    div()
                        .text_size(metrics::TEXT_BASE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .whitespace_nowrap()
                        .child(text::heading(count)),
                ),
        )
        .child(
            h_flex()
                .flex_wrap()
                .gap(dp(8.))
                .children([copy, moving, recycle, empty]),
        )
}

/// A click that gives the list the keyboard back, then does `run`.
fn click(
    cx: &Context<ExplorerView>,
    run: fn(&mut ExplorerView, &mut Window, &mut Context<ExplorerView>),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static + use<> {
    let view = cx.entity().downgrade();
    move |_, window, cx| {
        let done = view.update(cx, |v, cx| {
            v.focus.focus(window, cx);
            run(v, window, cx);
        });
        if done.is_err() {
            log::debug!("a tray button was clicked after its view closed");
        }
    }
}

/// One gathered item: its icon, its name (hovered: where it is) and the X.
fn chip(i: usize, item: &Item, view: &ExplorerView, cx: &mut Context<ExplorerView>) -> AnyElement {
    let c = *cx.colors();
    let path = item.path().to_path_buf();
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| item.path.clone());
    let entry = Entry::file(name, 0);
    let (icon, shown) = if item.folder {
        (FileIcon::folder(), entry.name.clone())
    } else {
        (
            file_icon(&path, &entry, cx),
            view.visibility().display_name(&entry).to_owned(),
        )
    };
    h_flex()
        .id(("tray-item", i))
        .flex_none()
        .h(metrics::TRAY_CHIP_HEIGHT)
        .max_w(metrics::TRAY_CHIP_MAX_WIDTH)
        .pl(dp(9.))
        .pr(dp(3.))
        .gap(dp(8.))
        .bg(c.raised)
        .border_1()
        .border_color(c.border)
        .rounded(dp(6.))
        .text_size(metrics::TEXT_BASE)
        .tooltip(text_tooltip(item.path.clone()))
        .child(icon)
        .child(
            div()
                .relative()
                .top(metrics::TEXT_BESIDE_ICON_NUDGE)
                .min_w_0()
                .truncate()
                .child(shown),
        )
        .child(
            IconButton::new(("tray-take-out", i), Icon::Close, text::TAKE_ONE_OUT)
                .size(metrics::TRAY_TAKE_OUT_SIZE)
                .on_click(move |_, _, cx| tray::take_out([path.as_path()], cx)),
        )
        .into_any_element()
}

/// Windows' icon for the file at `path`, or a badge until it's fetched.
fn file_icon(path: &Path, entry: &Entry, cx: &mut Context<ExplorerView>) -> FileIcon {
    let folder = path.parent().unwrap_or(path);
    let network = folder
        .to_str()
        .and_then(|folder| Location::parse_with(folder, None, &|_| None).ok())
        .is_none_or(|folder| Places::global(cx).read(cx).is_network(&folder));
    let key = IconKey::for_file(folder, &entry.name, entry.extension());
    match IconCache::global(cx).update(cx, |cache, _| cache.icon(&key, network)) {
        Some(image) => FileIcon::image(image),
        None => FileIcon::file(entry.extension()),
    }
}
