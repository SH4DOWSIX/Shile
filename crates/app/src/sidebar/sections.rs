//! The sidebar's layout (Phase 2 task 7): which sections it shows, in which order, and the
//! right-click menus that change that.
//!
//! - A section heading's menu moves the section up or down (past the next *shown* section) or
//!   hides it, and opens the settings page, where hidden sections come back.
//! - A drive's or network place's menu (Windows' own, `explorer::context_menu::sidebar`) has
//!   Hide from sidebar ([`change`]; nothing happens to the drive or computer itself).
//! - With every section hidden, one faint line stays, whose menu shows them all again.
//!
//! The arrangement lives in the settings (`shile_core::sidebar_layout`), so it's saved like any
//! setting and the settings page's Sidebar category shows the same thing. Section menus are the
//! shared ones in [`crate::arrangement`].

use gpui::{
    Action, AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
    div,
};
use gpui_component::menu::ContextMenuExt as _;
use shile_core::section_order::SectionOrder;
use shile_core::sidebar_layout::{Section, SidebarLayout};
use shile_core::{Location, Settings};
use shile_ui::metrics::dp;
use shile_ui::{Colors, metrics};

use super::label;
use crate::arrangement::{self, Arranged};
use crate::{keymap, settings, strings};

impl Arranged for Section {
    const KEY: &'static str = "sidebar";
    const SETTINGS_ITEM: &'static str = strings::SIDEBAR_MENU_SETTINGS;

    fn order(settings: &Settings) -> &SectionOrder<Self> {
        settings.sidebar.order()
    }

    fn order_mut(settings: &mut Settings) -> &mut SectionOrder<Self> {
        settings.sidebar.order_mut()
    }

    fn name(self) -> &'static str {
        strings::sidebar_section(self)
    }

    fn about(self) -> &'static str {
        strings::setting_section_about(self)
    }

    fn number(self) -> usize {
        self as usize
    }

    fn open_settings() -> Box<dyn Action> {
        Box::new(keymap::OpenSidebarSettings)
    }
}

/// The sidebar's arrangement.
pub fn layout(cx: &App) -> &SidebarLayout {
    &settings::current(cx).sidebar
}

/// Whether the user hid `place` (a drive or network place) from the sidebar.
pub fn is_hidden(place: &Location, cx: &App) -> bool {
    layout(cx).is_place_hidden(place)
}

/// The line left when every section is hidden; its menu shows them again.
pub fn all_hidden(c: &Colors) -> AnyElement {
    div()
        .id("sidebar-all-hidden")
        .flex_none()
        .w_full()
        .h(metrics::SIDEBAR_ITEM_HEIGHT)
        .flex()
        .items_center()
        .px(dp(8.))
        .child(
            label(strings::SIDEBAR_ALL_HIDDEN, c)
                .text_size(metrics::TEXT_SMALL)
                .text_color(c.faint),
        )
        .context_menu(|menu, _, _| arrangement::all_hidden_menu::<Section>(menu))
        .into_any_element()
}

/// Changes the sidebar's arrangement (saved like any setting).
pub fn change(cx: &mut App, edit: impl FnOnce(&mut SidebarLayout)) {
    settings::update(cx, |settings| edit(&mut settings.sidebar));
}
