//! The settings page (Phase 2 task 2; redrawn in Phase 6 task 5 as the owner's pick N2): opens as a
//! tab (Ctrl+, or the gear button), at most one per side of the window.
//!
//! Three columns: the search box over the categories ([`nav`]), the chosen category's settings in
//! cards ([`cards`]), and a small picture of Shile that follows them ([`picture`]). A narrow page
//! (a split window) drops the picture, then the categories' names. Typing in the search box shows
//! what matches from every category ([`finding`]); Escape empties it.
//!
//! Changes apply at once and are saved like any other ([`crate::settings::update`]). What differs
//! from how it started has an arrow that puts it back, and its category a dot.
//!
//! The categories are in [`categories`], made of [`item`]s, mostly by [`controls`]. To add a
//! setting, add an item to its category: search, reset and dots come with it.

mod about;
mod accent_picker;
mod cards;
mod categories;
mod controls;
mod finding;
mod folder_view;
mod home;
mod item;
mod key_capture;
mod nav;
mod picture;
mod search;
mod section_list;
mod shortcuts;
mod sidebar;
mod start_folder;
mod tab_fill_slider;
mod tab_picture;
mod tab_style_tiles;
mod theme_tiles;
mod workspaces;

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, canvas, div, point,
    prelude::FluentBuilder as _, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{h_flex, v_flex};
use shile_ui::metrics::dp;
use shile_ui::{ActiveColors as _, icons::Icon, metrics};

use crate::keymap::{FILTER_BOX, LeaveFilter, StayInField};
use crate::pane::role::SharedRole;
use crate::{folder_views, settings, shell, strings};
use item::{Group, Reset};

/// The settings page shown in a tab.
pub struct SettingsPage {
    /// The category on display, in [`categories::ALL`].
    category: usize,
    /// The search box.
    search: Entity<InputState>,
    scroll: ScrollHandle,
    /// How wide the page was when last drawn (0 before that).
    width: Rc<Cell<Pixels>>,
    /// The part its side plays in the window's layout.
    role: SharedRole,
    _subscriptions: Vec<Subscription>,
}

impl SettingsPage {
    /// `role` is the part its side plays in the window's layout.
    pub fn new(role: SharedRole, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(strings::SETTINGS_FIND));
        let mut subscriptions = vec![
            cx.subscribe(&search, |page: &mut Self, _, event, cx| match event {
                InputEvent::Change => page.scroll_to_top(cx),
                // Its outline shows where the keyboard is.
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
                InputEvent::PressEnter { .. } => {}
            }),
            // Settings also change elsewhere (Ctrl+H, the View menu): show them.
            settings::observe(cx, |_, cx| cx.notify()),
            // A shortcut being changed.
            key_capture::observe(cx),
            // The count of folders with their own view.
            folder_views::observe(cx, |_, cx| cx.notify()),
            // Settings ▸ Search shows what the index is doing.
            cx.observe(&crate::search_index::SearchIndex::global(cx), |_, _, cx| {
                cx.notify();
            }),
        ];
        // Settings ▸ About: how far an update is, and whether Shile may close for it.
        subscriptions.push(cx.observe(&crate::updates::global(cx), |_, _, cx| cx.notify()));
        subscriptions.extend(crate::file_ops::observe_busy(cx, |_, cx| cx.notify()));
        // Whether Shile starts with Windows, which Windows' own settings change too.
        let start = crate::start_with_windows::global(cx);
        subscriptions.push(cx.observe(&start, |_, _, cx| cx.notify()));
        cx.defer(crate::start_with_windows::look_again);
        // Keys typed after the page has gone or its window isn't in use are never for it.
        cx.on_release(|_, cx| key_capture::stop(cx)).detach();
        subscriptions.push(cx.observe_window_activation(window, |_, window, cx| {
            if window.is_window_active() {
                crate::start_with_windows::look_again(cx);
            } else {
                key_capture::stop(cx);
            }
        }));
        // The Workspaces category's list.
        subscriptions.extend(crate::workspaces::observe(cx, |_, cx| cx.notify()));
        Self {
            category: 0,
            search,
            scroll: ScrollHandle::new(),
            width: Rc::default(),
            role,
            _subscriptions: subscriptions,
        }
    }

    /// Shows the category `title`, leaving any search.
    pub fn show_category(&mut self, title: &str, window: &mut Window, cx: &mut Context<Self>) {
        match categories::index_of(title) {
            Some(category) => self.choose(category, window, cx),
            None => log::warn!("no settings category called {title}"),
        }
    }

    /// Shows a category of [`categories::ALL`], leaving any search.
    fn choose(&mut self, category: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.category = category;
        self.clear_search(window, cx);
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.scroll_to_top(cx);
    }

    /// Other settings show: from their top.
    fn scroll_to_top(&mut self, cx: &mut Context<Self>) {
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    /// Puts the keyboard in the search box (when the tab is chosen), so typing searches.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.focus_handle(cx).focus(window, cx);
    }

    /// The search box. It has the folder view's filter box's keys: Escape empties it.
    fn search_box(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let focused = self.search.focus_handle(cx).is_focused(window);
        h_flex()
            .id("settings-search")
            .key_context(FILTER_BOX)
            .on_action(
                cx.listener(|page, _: &LeaveFilter, window, cx| page.clear_search(window, cx)),
            )
            .on_action(|_: &StayInField, _, _| {})
            .flex_none()
            .w_full()
            .h(metrics::SETTINGS_SEARCH_HEIGHT)
            .pl(dp(10.))
            .pr(dp(4.))
            .gap(dp(6.))
            .rounded(metrics::FIELD_RADIUS)
            .bg(c.panel)
            .border_1()
            .border_color(if focused { c.accent } else { c.panel })
            .text_size(metrics::TEXT_BASE)
            .child(Icon::Search.render(dp(14.), c.muted))
            .child(
                Input::new(&self.search)
                    .appearance(false)
                    .cleanable(true)
                    .h_full()
                    // Its own padding and text size are gpui-component's.
                    .px_0()
                    .py_0()
                    .text_size(metrics::TEXT_BASE),
            )
            .into_any_element()
    }

    /// The search box over the categories; only their icons while `narrow`.
    fn left_column(
        &self,
        changed: &[bool],
        searching: bool,
        narrow: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let shown = (!searching).then_some(self.category);
        v_flex()
            .id("settings-nav")
            .flex_none()
            .h_full()
            .w(if narrow {
                metrics::SETTINGS_NAV_NARROW_WIDTH
            } else {
                metrics::SETTINGS_NAV_WIDTH
            })
            .overflow_y_scroll()
            .px(metrics::SETTINGS_NAV_PADDING)
            .py(dp(12.))
            .gap(dp(12.))
            .border_r_1()
            .border_color(cx.colors().border)
            .when(!narrow, |this| this.child(self.search_box(window, cx)))
            .child(nav::render(shown, changed, narrow, cx))
            .into_any_element()
    }
}

/// The title line: what shows, and "Reset this page" while something in it is `changed`.
fn title_line(title: &'static str, changed: Vec<Reset>, cx: &App) -> impl IntoElement + use<> {
    h_flex()
        .w_full()
        .flex_none()
        .h(metrics::SETTINGS_TITLE_HEIGHT)
        .justify_between()
        .child(
            div()
                .text_size(metrics::SETTINGS_TITLE_TEXT)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.colors().text)
                .child(title),
        )
        .when(!changed.is_empty(), |this| {
            this.child(controls::button(
                "reset-page",
                strings::SETTINGS_RESET_PAGE,
                move |_, cx| {
                    for reset in &changed {
                        (reset.put_back)(cx);
                    }
                },
            ))
        })
}

/// An invisible element that measures the page; when the width changes, it's drawn again with
/// the columns that fit.
fn measure(width: Rc<Cell<Pixels>>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            if (width.get() - bounds.size.width).abs() > px(0.5) {
                width.set(bounds.size.width);
                window.refresh();
            }
        },
    )
    .absolute()
    .size_full()
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let role = self.role.get();
        let typed = self.search.read(cx).value().trim().to_owned();
        let searching = !typed.is_empty();

        let mut every: Vec<Vec<Group>> = categories::ALL
            .iter()
            .map(|category| (category.groups)(window, cx))
            .collect();
        let changed: Vec<bool> = every
            .iter()
            .map(|groups| groups.iter().any(|g| g.changed(cx).next().is_some()))
            .collect();
        let category = &categories::ALL[self.category];
        let (title, resets, groups): (_, Vec<Reset>, Vec<Group>) = if searching {
            let found = categories::ALL
                .iter()
                .zip(every)
                .filter_map(|(category, groups)| {
                    finding::in_category(&typed, category.title, groups, cx)
                })
                .collect();
            (strings::SETTINGS_RESULTS, Vec::new(), found)
        } else {
            let groups = std::mem::take(&mut every[self.category]);
            let resets = groups
                .iter()
                .flat_map(|group| group.changed(cx).cloned())
                .collect();
            (category.title, resets, groups)
        };
        let nothing = groups.is_empty();
        let cards: Vec<AnyElement> = groups
            .into_iter()
            .map(|group| cards::group(group, window, cx))
            .collect();

        // Before the first measurement, as if there's room for everything.
        let width = self.width.get();
        let under = |limit| width > px(0.) && width < metrics::to_px(limit, window);
        let narrow = under(metrics::SETTINGS_NARROW);
        let with_picture = !under(metrics::SETTINGS_PICTURE_FROM);

        let column = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                div()
                    .id("settings-cards")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        v_flex()
                            .w_full()
                            .max_w(metrics::SETTINGS_COLUMN_MAX_WIDTH)
                            .mx_auto()
                            .p(metrics::SETTINGS_PAGE_PADDING)
                            .gap(metrics::SETTINGS_GROUP_GAP)
                            .when(narrow, |this| this.child(self.search_box(window, cx)))
                            .child(title_line(title, resets, cx))
                            .when(nothing, |this| {
                                this.child(
                                    div().text_color(c.muted).child(strings::SETTINGS_NO_MATCH),
                                )
                            })
                            .children(cards),
                    ),
            )
            .vertical_scrollbar(&self.scroll);

        v_flex()
            .id("settings-page")
            .size_full()
            // In the first side of a split window, the sidebar sits at the left (DESIGN.md).
            .pl(role.sidebar_room(false, window, cx))
            .bg(c.bg)
            // The same top edge as a folder view's toolbar, so the active tab joins it.
            .border_t_1()
            .border_color(c.border)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .child(measure(self.width.clone()))
                    .child(self.left_column(&changed, searching, narrow, window, cx))
                    .child(column)
                    .when(with_picture, |this| {
                        this.child(picture::render(category.picture, cx))
                    }),
            )
            .child(
                h_flex()
                    .flex_none()
                    .h(metrics::STATUS_BAR_HEIGHT)
                    .px(dp(12.))
                    .bg(c.surface)
                    .border_t_1()
                    .border_color(c.border)
                    .text_size(metrics::TEXT_SMALL)
                    .text_color(c.muted)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(strings::SETTINGS_SAVED_AS_YOU_GO),
                    )
                    .when(role.corner, |this| {
                        this.child(shell::corner::render(role.mode, cx))
                    }),
            )
    }
}
