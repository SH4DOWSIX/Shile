//! The settings page's Home page category: the Home page's sections in their order, each with arrows
//! to move it and a switch to show it ([`super::section_list`]). Hiding Recent files also stops
//! Shile reading Windows' Recent list.
//!
//! The same arrangement is changed from the Home page's own heading menus
//! (`crate::explorer::home_page`); both go through the settings, so they always agree.

use gpui::{App, Window};
use shile_core::home_layout::HomeSection;

use super::item::Group;
use super::section_list::section_list;
use crate::strings;

/// The category's cards.
pub fn groups(_: &Window, cx: &App) -> Vec<Group> {
    vec![section_list::<HomeSection>(
        &strings::SETTING_HOME_SECTIONS_KEYWORDS,
        cx,
    )]
}
