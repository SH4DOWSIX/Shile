//! Tagging the selected items (Phase 6 task 3, mockup L1): the toolbar's Tag button and its menu,
//! the same rows in the "⋯" menu of a side-by-side split, Alt+1 to Alt+6 and Alt+0, and what the
//! right-click menu's Tag entries do.
//!
//! Choosing a tag puts it on every selected item, or takes it off if they all have it. Items packed
//! in an archive and a network computer's shares can't be tagged.

use std::path::PathBuf;

use gpui::{
    Anchor, AnyElement, App, Context, Div, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Stateful, Styled as _, Window, div,
};
use gpui_component::popover::Popover;
use gpui_component::v_flex;
use shile_core::tags::Tag;
use shile_ui::components::{IconButton, MenuItem, menu_heading};
use shile_ui::icons::Icon;
use shile_ui::metrics::dp;

use super::ExplorerView;
use crate::strings::tags as text;
use crate::{keymap, shortcut_list, tags};

/// Adds the tag keys to the folder view's element.
pub(super) fn listen(view: Stateful<Div>, cx: &mut Context<ExplorerView>) -> Stateful<Div> {
    view.on_action(cx.listener(|v, action: &keymap::ToggleTag, _, cx| v.toggle_tag(action.0, cx)))
        .on_action(cx.listener(|v, _: &keymap::ClearTags, _, cx| v.clear_tags(cx)))
}

impl ExplorerView {
    /// The selected items' paths, if they can be tagged (empty otherwise).
    pub(super) fn items_to_tag(&self) -> Vec<PathBuf> {
        let usable = self.shows_list()
            && !self.folder.is_server()
            && !self.items_in_archive()
            && !self.renaming_typing()
            && !self.creating_typing();
        if usable {
            self.paths_of(&self.selected_entries())
        } else {
            Vec::new()
        }
    }

    /// Puts `tag` on the selected items, or takes it off if they all have it.
    pub(super) fn toggle_tag(&mut self, tag: Tag, cx: &mut Context<Self>) {
        tags::toggle(&self.items_to_tag(), tag, cx);
    }

    /// Takes every tag off the selected items.
    pub(super) fn clear_tags(&mut self, cx: &mut Context<Self>) {
        tags::clear(&self.items_to_tag(), cx);
    }
}

/// The toolbar's Tag button and its menu, which stays open so several can be put on.
pub(super) fn button(view: Entity<ExplorerView>) -> impl IntoElement {
    Popover::new("tag-menu")
        .anchor(Anchor::TopRight)
        .trigger(IconButton::new("tb-tag", Icon::Tag, text::TAG))
        .content(move |_, _, cx| v_flex().w(dp(230.)).gap(dp(2.)).children(rows(&view, cx)))
}

/// The menu's rows: a heading, each tag (ticked if every selected item has it), and taking them
/// all off.
pub(super) fn rows(view: &Entity<ExplorerView>, cx: &App) -> Vec<AnyElement> {
    let items = view.read(cx).items_to_tag();
    let on = tags::on_all(&items, cx);
    let any = items.iter().any(|item| !tags::of(item, cx).is_empty());
    let mut rows = vec![menu_heading(&text::menu_heading(items.len()), cx).into_any_element()];
    rows.extend(Tag::ALL.map(|tag| {
        let item = MenuItem::new(("tag-choice", tag as usize), text::name(tag))
            .dot(tag)
            .checked(on.contains(tag));
        with_key(item, &keymap::ToggleTag(tag), cx)
            .on_click(act(view, move |v, cx| v.toggle_tag(tag, cx)))
            .into_any_element()
    }));
    rows.push(div().h(dp(4.)).into_any_element());
    rows.push(
        with_key(
            MenuItem::new("tag-clear", text::CLEAR).disabled(!any),
            &keymap::ClearTags,
            cx,
        )
        .on_click(act(view, ExplorerView::clear_tags))
        .into_any_element(),
    );
    rows
}

fn with_key(item: MenuItem, action: &dyn gpui::Action, cx: &App) -> MenuItem {
    match shortcut_list::hint(action, cx) {
        Some(key) => item.hint(key),
        None => item,
    }
}

/// A click that does `run` on the view; the menu redraws with its new ticks.
fn act(
    view: &Entity<ExplorerView>,
    run: impl Fn(&mut ExplorerView, &mut Context<ExplorerView>) + 'static,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    let view = view.downgrade();
    move |_, window, cx| {
        if view.update(cx, |v, cx| run(v, cx)).is_err() {
            log::debug!("a tag was chosen after its view closed");
        }
        window.refresh();
    }
}
