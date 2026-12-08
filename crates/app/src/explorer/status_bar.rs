//! The status bar along the bottom (DESIGN.md, "Status bar"): item and selection counts on the
//! left, or how loading is going; in the icons view the picture-size slider (Phase 4 task 2);
//! the current drive's free space on the right. On the Home page:
//! how many recent files are listed; in the Recycle Bin, its items and their size. The side holding
//! the window's bottom-right corner adds the split-view button and the gear after it
//! ([`crate::shell::corner`]).

use gpui::{App, IntoElement, ParentElement as _, Styled as _, div, prelude::FluentBuilder as _};
use gpui_component::h_flex;
use gpui_component::slider::Slider;
use shile_core::format;
use shile_core::home_layout::HomeSection;
use shile_core::loader::Status;
use shile_ui::icons::Icon;
use shile_ui::metrics::dp;
use shile_ui::{ActiveColors as _, Colors, metrics};

use super::ExplorerView;
use crate::places::Places;
use crate::recent_files::RecentFiles;
use crate::{settings, shell, strings};

/// Draws the status bar for `view`.
pub fn render(view: &ExplorerView, cx: &App) -> impl IntoElement + use<> {
    let (left, free) = if let Some(bin) = view.bin_status(cx) {
        (bin, None)
    } else if view.shows_home_page() {
        (home_text(cx), None)
    } else {
        folder_text(view, cx)
    };
    let c = *cx.colors();
    let role = view.role();
    let slider = (view.shows_folder() && view.shows_icons(cx)).then(|| size_slider(view, &c, cx));
    h_flex()
        .flex_none()
        .h(metrics::STATUS_BAR_HEIGHT)
        .px(dp(12.))
        .bg(c.surface)
        .border_t_1()
        .border_color(c.border)
        .text_size(dp(12.))
        .text_color(c.muted)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(left),
        )
        .children(slider)
        .children(free.map(|free| {
            div()
                .flex_none()
                .pl(dp(12.))
                .font_family(shile_ui::fonts::MONO_FAMILY)
                .text_size(metrics::TEXT_MONO_SMALL)
                .child(free)
        }))
        .when(role.corner, |this| {
            this.child(shell::corner::render(role.mode, cx))
        })
}

/// The icons view's picture size: a slider between a small and a big grid mark, and the size's
/// name ("Medium").
fn size_slider(view: &ExplorerView, c: &Colors, cx: &App) -> impl IntoElement + use<> {
    h_flex()
        .flex_none()
        .pl(dp(12.))
        .gap(dp(6.))
        .child(Icon::ViewIcons.render(dp(12.), c.faint))
        .child(
            div().w(metrics::SIZE_SLIDER_WIDTH).child(
                Slider::new(view.grid_slider())
                    .horizontal()
                    .accessibility_label(strings::VIEW_MENU_PICTURE_SIZE),
            ),
        )
        .child(Icon::ViewIcons.render(dp(16.), c.faint))
        .child(
            div()
                .w(metrics::SIZE_NAME_WIDTH)
                .pl(dp(2.))
                .font_family(shile_ui::fonts::MONO_FAMILY)
                .text_size(metrics::TEXT_MONO_SMALL)
                .text_color(c.faint)
                .child(view.icon_size(cx).name()),
        )
}

/// The Home page's left-hand text: how many recent files it lists (nothing while they're off or
/// not read yet).
fn home_text(cx: &App) -> String {
    let recent = RecentFiles::global(cx);
    let recent = recent.read(cx);
    let shown = settings::current(cx).home.is_shown(HomeSection::Recent);
    if !shown || !recent.is_read() {
        return String::new();
    }
    let n = recent.files().len();
    strings::recent_count(&format::count(n), n)
}

/// A folder's left-hand text (counts, loading, selection) and its drive's free space.
fn folder_text(view: &ExplorerView, cx: &App) -> (String, Option<String>) {
    let free = || {
        Places::global(cx)
            .read(cx)
            .drive_of(view.folder())
            .and_then(|drive| drive.free_text())
            .map(|free| strings::free_space(&free))
    };
    if let Some(left) = view.tagged_status() {
        return (with_selected(left, view), None);
    }
    // Searching subfolders: what was found where (see [`super::searching`]).
    if let Some(left) = view.search_status() {
        // Searched from the Home page, no drive is the current one.
        let free = view.shows_folder().then(free).flatten();
        return (with_selected(left, view), free);
    }
    let contents = view.contents();
    // Counts are of the items that show; hidden ones are mentioned on their own.
    let total = contents.entries().len() - view.hidden_count().min(contents.entries().len());
    let mut items = match view.filter_query() {
        Some(_) => {
            // The folder's own items (not those inside folders opened in the list).
            let matching = view.rows().iter().filter(|e| e.is_top_level()).count();
            strings::filtered_count(&format::count(matching), &format::count(total))
        }
        None => strings::item_count(&format::count(total), total),
    };
    if view.hidden_count() > 0 {
        items = format!(
            "{items} · {}",
            strings::hidden_count(&format::count(view.hidden_count()))
        );
    }
    if view.compared_tally().is_some() {
        items = format!("{items} · {}", strings::compare::HOW);
    }
    let left = match view.waiting_message(false, cx) {
        // A slow folder (or a slow merge of live changes): say what's being waited for.
        Some(waiting) if contents.status() == &Status::Loading && total == 0 => waiting,
        Some(waiting) => format!("{items} · {waiting}"),
        None => match contents.status() {
            Status::Loading if total == 0 => strings::LOADING.to_owned(),
            Status::Loading => strings::loading_count(&format::count(total)),
            Status::Ready | Status::Failed(_) => items,
            Status::Partial(e) => format!("{items} · {}", strings::folder_partial(&e.to_string())),
        },
    };
    (with_selected(left, view), free())
}

/// `left`, with how many items are selected (if any are).
fn with_selected(left: String, view: &ExplorerView) -> String {
    match view.selection().count() {
        0 => left,
        n => format!("{left} · {}", strings::selected_count(&format::count(n))),
    }
}
