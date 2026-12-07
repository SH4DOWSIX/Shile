//! The sidebar's NETWORK section: saved network locations, then computers found on the network,
//! with a refresh button on the heading to look for computers again. While Windows is looking, or
//! when it found none, a faint line says so (hover it for why there may be none).
//!
//! The places themselves come from [`NetworkPlaces`]; mapped network drives stay under DRIVES.
//! Right-click a place for Windows' menu for it, with Shile's entries on top (Hide from sidebar
//! among them), or the heading to move or hide the section ([`super::sections`]).

use gpui::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, prelude::FluentBuilder as _,
};
use gpui_component::menu::ContextMenuExt as _;
use gpui_component::{h_flex, tooltip::Tooltip};
use shile_core::Location;
use shile_core::network::NetworkPlaceKind;
use shile_core::sidebar_layout::Section;
use shile_ui::components::{IconButton, text_tooltip};
use shile_ui::metrics::dp;
use shile_ui::{Colors, icons::Icon, metrics};

use super::{MenuFor, OnMenu, OnNavigate, goes_to, headings, item, label, opens_menu, sections};
use crate::network_places::{NetworkPlaces, Search};
use crate::strings;

/// Size of the heading's refresh button (smaller than the toolbar's, to fit the heading).
const REFRESH_BUTTON_SIZE: gpui::Rems = dp(22.);

fn place_icon(kind: NetworkPlaceKind) -> Icon {
    match kind {
        NetworkPlaceKind::Saved => Icon::NetworkFolder,
        NetworkPlaceKind::Computer => Icon::Computer,
    }
}

/// The NETWORK heading and (unless it's collapsed) its items, for the sidebar's list. Collapsed,
/// it has no refresh button either: nothing would show what it found.
pub fn render(
    current: Option<&Location>,
    on_navigate: &OnNavigate,
    on_menu: &OnMenu,
    c: &Colors,
    cx: &App,
) -> Vec<gpui::AnyElement> {
    let entity = NetworkPlaces::global(cx);
    let network = entity.read(cx);
    let search = network.search_state();
    let refresh = IconButton::new("network-refresh", Icon::Refresh, strings::NETWORK_REFRESH)
        .size(REFRESH_BUTTON_SIZE)
        .disabled(search == Search::Running)
        .on_click(move |_, _, cx| entity.update(cx, |places, cx| places.refresh(cx)));
    let collapsed = headings::is_collapsed(Section::Network, cx);
    let mut out = vec![
        h_flex()
            .id("network-heading")
            .flex_none()
            .w_full()
            .child(headings::heading(Section::Network, c, cx))
            .when(!collapsed, |this| this.child(refresh))
            .context_menu(|menu, _, cx| {
                crate::arrangement::heading_menu(menu, Section::Network, cx)
            })
            .into_any_element(),
    ];
    if collapsed {
        return out;
    }
    for (index, place) in network.places().iter().enumerate() {
        if sections::is_hidden(&place.location, cx) {
            continue;
        }
        let here = current.is_some_and(|current| place.location.same_folder(current));
        let address = SharedString::from(place.location.to_string());
        let row = item(("network", index), here, c)
            .h(metrics::SIDEBAR_ITEM_HEIGHT)
            .child(
                place_icon(place.kind)
                    .render(metrics::ICON_SIZE, if here { c.accent } else { c.muted }),
            )
            .child(label(&place.name, c))
            .tooltip(text_tooltip(address));
        let row = opens_menu(row, MenuFor::Place(place.location.clone()), on_menu);
        out.push(goes_to(row, place.location.clone(), on_navigate).into_any_element());
    }
    let found_computers = network
        .places()
        .iter()
        .any(|p| p.kind == NetworkPlaceKind::Computer);
    let note = match search {
        Search::NotStarted | Search::Running => Some((strings::NETWORK_SEARCHING, None)),
        Search::Finished if !found_computers => Some((
            strings::NETWORK_NONE_FOUND,
            Some(strings::NETWORK_NONE_FOUND_WHY),
        )),
        Search::Failed if !found_computers => Some((strings::NETWORK_SEARCH_FAILED, None)),
        Search::Finished | Search::Failed => None,
    };
    if let Some((text, why)) = note {
        out.push(note_row(text, why, c).into_any_element());
    }
    out
}

/// A faint, unclickable line under the places, with an optional explanation on hover.
fn note_row(text: &'static str, why: Option<&'static str>, c: &Colors) -> impl IntoElement {
    h_flex()
        .id("network-note")
        .flex_none()
        .w_full()
        .h(metrics::SIDEBAR_ITEM_HEIGHT)
        .pl(metrics::SIDEBAR_ARROW_COLUMN)
        .pr(dp(8.))
        .child(
            label(text, c)
                .text_size(metrics::TEXT_SMALL)
                .text_color(c.faint),
        )
        .when_some(why, |this, why| {
            this.tooltip(move |window, cx| Tooltip::new(why).build(window, cx))
        })
}
