//! The panel under the search box (Phase 5 task 3b; DESIGN.md "Search", the owner's mockup R1).
//!
//! While the box has the keyboard, a 400 px panel hangs under it, its right edge lined up with
//! the box's: SEARCH IN lists the reaches ("This folder", "<folder> and its subfolders", "Whole
//! PC"), each with its key, the one in use tinted; a click chooses one, as its key does.
//! FILTERS (task 4) has a row of buttons each for Type, Date and Size: a click writes the
//! button's word into the box (`type:image`…), replacing the row's other choice, and a second
//! click takes it out; a button shows as chosen whenever its word is in the box, typed or
//! clicked, so the two always agree (`core::search::words`). TRY offers a few example searches
//! that a click writes into the box. Both switch to the subfolders first, since the this-folder
//! filter doesn't read words like `ext:`. A click on the list, or the keyboard leaving the box
//! any other way, closes it. "Whole PC"'s line says what the whole-PC index is doing (task 5c).
//!
//! The panel never takes the keyboard: it's drawn over the list as a floating layer, and clicks
//! in it don't reach the list underneath.

use gpui::{
    Anchor, AnyElement, ClickEvent, Context, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    anchored, deferred, div, point, prelude::FluentBuilder as _, relative,
};
use gpui_component::{ThemeStyled as _, h_flex, v_flex};
use shile_core::search::{self, FilterGroup, Reach};
use shile_ui::components::{key_chip, menu_heading};
use shile_ui::icons::Icon;
use shile_ui::metrics::{self, dp};
use shile_ui::{ActiveColors as _, Colors, fonts};

use super::ExplorerView;
use crate::search_index::SearchIndex;
use crate::strings::search::{self as text, FilterRow};
use crate::{keymap, shortcut_list};

/// The panel for `view`'s search box, to put inside the box's slot (which must be `relative`):
/// a point at the slot's bottom-right corner that the panel hangs from. `None` while the box
/// doesn't have the keyboard, or only filters (the Recycle Bin, a tag's items).
pub fn layer(view: &ExplorerView, cx: &mut Context<ExplorerView>) -> Option<AnyElement> {
    let open =
        view.filter_box().read(cx).is_focused() && view.can_search() && view.bin_page().is_none();
    if !open {
        return None;
    }
    let panel = panel(view, cx);
    let scaled = metrics::Scaled::current(cx);
    let margin = scaled.px(metrics::MENU_EDGE_MARGIN);
    Some(
        div()
            .absolute()
            .top(relative(1.))
            .right_0()
            .size_0()
            .child(
                deferred(
                    anchored()
                        .anchor(Anchor::TopRight)
                        .offset(point(gpui::px(0.), scaled.px(metrics::SEARCH_PANEL_GAP)))
                        .snap_to_window_with_margin(margin)
                        .child(panel),
                )
                .with_priority(1),
            )
            .into_any_element(),
    )
}

/// The panel itself.
fn panel(view: &ExplorerView, cx: &mut Context<ExplorerView>) -> AnyElement {
    let c = *cx.colors();
    let reach = view.search_reach();
    let folder = view.folder().name();
    let rows = [
        reach_row(
            Reach::ThisFolder,
            reach,
            Icon::Folder,
            text::REACH_THIS_FOLDER.into(),
            text::REACH_THIS_FOLDER_LINE.into(),
            shortcut_list::hint(&keymap::FocusFilter, cx),
            &c,
            cx,
        ),
        reach_row(
            Reach::Subfolders,
            reach,
            Icon::FolderTree,
            text::reach_subfolders(&folder).into(),
            text::REACH_SUBFOLDERS_LINE.into(),
            shortcut_list::hint(&keymap::SearchSubfolders, cx),
            &c,
            cx,
        ),
        reach_row(
            Reach::WholePc,
            reach,
            Icon::Computer,
            text::REACH_WHOLE_PC.into(),
            text::index_line(&SearchIndex::global(cx).read(cx).summary()).into(),
            shortcut_list::hint(&keymap::SearchWholePc, cx),
            &c,
            cx,
        ),
    ];
    let typed = view.filter_box().read(cx).text(cx);
    let filters: Vec<AnyElement> = text::FILTER_ROWS
        .iter()
        .map(|row| filter_row(row, &typed, &c, cx))
        .collect();
    let examples = text::EXAMPLES.iter().map(|&example| {
        div()
            .id(SharedString::from(format!("search-example-{example}")))
            .px(dp(4.))
            .py(dp(1.))
            .rounded(dp(4.))
            .cursor_pointer()
            .hover(|this| this.bg(c.hover))
            .font_family(fonts::MONO_FAMILY)
            .text_size(metrics::SEARCH_PANEL_LINE_TEXT)
            .text_color(c.accent)
            .whitespace_nowrap()
            .child(example)
            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                view.try_search_example(example, window, cx);
            }))
    });
    v_flex()
        .popover_style(cx)
        .id("search-panel")
        .occlude()
        .w(metrics::SEARCH_PANEL_WIDTH)
        .p(dp(8.))
        .gap(dp(2.))
        .bg(c.panel)
        .border_1()
        .border_color(c.raised)
        .rounded(dp(10.))
        .text_size(metrics::TEXT_BASE)
        .text_color(c.text)
        // Clicks here stay here: the list underneath would take the keyboard from the box.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .child(menu_heading(text::PANEL_SEARCH_IN, cx))
        // From the Home page there's no folder to search, only the whole PC.
        .children(rows.into_iter().skip(if view.at_home() { 2 } else { 0 }))
        .child(div().my(dp(6.)).h_px().bg(c.border))
        .child(menu_heading(text::PANEL_FILTERS, cx))
        .children(filters)
        .child(div().my(dp(6.)).h_px().bg(c.border))
        .child(
            h_flex()
                .px(dp(8.))
                .gap(dp(6.))
                .flex_wrap()
                .child(
                    div()
                        .text_size(metrics::TEXT_SMALL)
                        .text_color(c.muted)
                        .child(text::PANEL_TRY),
                )
                .children(examples),
        )
        .child(
            div()
                .px(dp(8.))
                .pt(dp(6.))
                .pb(dp(2.))
                .text_size(metrics::SEARCH_PANEL_LINE_TEXT)
                .text_color(c.faint)
                .child(text::PANEL_REMINDER),
        )
        .into_any_element()
}

/// One FILTERS row: its name in a narrow column, then its buttons (pills); the one whose word
/// is in `typed` is tinted.
fn filter_row(
    row: &FilterRow,
    typed: &str,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> AnyElement {
    let chosen = search::chosen(typed, row.group);
    let group = row.group;
    let pills = row.buttons.iter().map(|&(name, word)| {
        let on = chosen
            .as_deref()
            .is_some_and(|chosen| chosen.eq_ignore_ascii_case(word));
        div()
            .id(SharedString::from(format!("search-filter-{word}")))
            .flex()
            .items_center()
            .h(metrics::SEARCH_PILL_HEIGHT)
            .px(metrics::SEARCH_PILL_PADDING_X)
            .rounded(dp(12.))
            .border_1()
            .text_size(metrics::SEARCH_PILL_TEXT)
            .whitespace_nowrap()
            .cursor_pointer()
            .when(on, |pill| {
                pill.border_color(c.accent.opacity(0.55))
                    .bg(c.accent.opacity(0.14))
                    .text_color(c.text)
            })
            .when(!on, |pill| {
                pill.border_color(c.raised)
                    .text_color(c.muted)
                    .hover(|pill| pill.bg(c.hover))
            })
            .child(name)
            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                view.click_search_filter(group, word, window, cx);
            }))
    });
    h_flex()
        .px(dp(8.))
        .py(dp(3.))
        .gap(dp(6.))
        .child(
            div()
                .w(metrics::SEARCH_FILTER_LABEL_WIDTH)
                .flex_none()
                .text_size(metrics::TEXT_SMALL)
                .text_color(c.muted)
                .child(row.name),
        )
        .child(h_flex().flex_1().gap(dp(6.)).flex_wrap().children(pills))
        .into_any_element()
}

/// One SEARCH IN row: icon, name over a line, the key at the right; tinted when it's the reach
/// in use.
#[allow(clippy::too_many_arguments)] // one row's pieces; a struct would only rename them
fn reach_row(
    this: Reach,
    chosen: Reach,
    icon: Icon,
    name: SharedString,
    line: SharedString,
    key: Option<String>,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> AnyElement {
    let selected = this == chosen;
    let id = match this {
        Reach::ThisFolder => "search-reach-this-folder",
        Reach::Subfolders => "search-reach-subfolders",
        Reach::WholePc => "search-reach-whole-pc",
    };
    h_flex()
        .id(id)
        .px(dp(8.))
        .py(dp(6.))
        .gap(dp(10.))
        .rounded(dp(6.))
        .when(selected, |row| row.bg(c.accent.opacity(0.14)))
        .when(!selected, |row| row.hover(|row| row.bg(c.hover)))
        .cursor_pointer()
        .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
            view.choose_reach(this, window, cx);
        }))
        .child(icon.render(dp(16.), if selected { c.accent } else { c.muted }))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(name),
                )
                .child(
                    div()
                        .text_size(metrics::SEARCH_PANEL_LINE_TEXT)
                        .text_color(c.muted)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(line),
                ),
        )
        .children(key.map(|key| key_chip(key.into(), cx)))
        .into_any_element()
}

impl ExplorerView {
    /// A TRY example was clicked: search the subfolders for it (the this-folder filter doesn't
    /// read words like `ext:`).
    fn try_search_example(&mut self, example: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.write_search(example, window, cx);
    }

    /// A filter button was clicked: its word goes into the box in place of the row's other
    /// choice, or comes out if it was already there; everything else typed stays.
    fn click_search_filter(
        &mut self,
        group: FilterGroup,
        word: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let typed = self.filter_box().read(cx).text(cx);
        let text = search::toggle(&typed, group, word);
        self.write_search(&text, window, cx);
    }

    /// Puts `text` in the box as a subfolder search (the this-folder filter doesn't read words
    /// like `ext:`). Ctrl+Z in the box takes it back.
    fn write_search(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.search_reach().reaches_other_folders() {
            self.choose_reach(Reach::Subfolders, window, cx);
        }
        self.filter_box()
            .clone()
            .update(cx, |b, cx| b.write(text, window, cx));
    }
}
