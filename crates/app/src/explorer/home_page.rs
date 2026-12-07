//! The Home page (Phase 2 task 8; DESIGN.md, "Home page"): the first thing a new tab shows, and
//! where Shile starts by default.
//!
//! Three sections, each under the sidebar's style of heading, in the order the user chose and
//! without the ones they hid (`shile_core::home_layout`; a heading's right-click menu moves or
//! hides its section, through the shared [`crate::arrangement`]):
//!
//! - **Favorites**: a tile per favorite (icon, name, path). Click goes there; middle-click opens a
//!   new tab.
//! - **Drives**: a tile per drive the sidebar shows, with its free space and usage bar.
//! - **Recent files**: the files opened lately, from Windows' own Recent list
//!   ([`crate::recent_files`]; not read at all while the section is hidden). Click opens the file
//!   with its program; the folder button beside it shows the file in its folder.
//!
//! Everything comes from lists already in memory (favorites, [`Places`], the recent files), so
//! drawing never touches the disk. The page is part of the explorer view so Back / Forward pass
//! through it like any folder.

use gpui::{
    Action, AnyElement, App, Context, Div, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Stateful, StatefulInteractiveElement as _, Styled as _, div,
    prelude::FluentBuilder as _,
};
use gpui_component::menu::ContextMenuExt as _;
use gpui_component::{h_flex, v_flex};
use shile_core::home_layout::HomeSection;
use shile_core::icon_key::IconKey;
use shile_core::recent::RecentFile;
use shile_core::section_order::SectionOrder;
use shile_core::{Location, Place, Settings};
use shile_ui::components::{FileIcon, IconButton, section_heading, text_tooltip, usage_bar};
use shile_ui::metrics::dp;
use shile_ui::{ActiveColors as _, Colors, fonts, icons::Icon, metrics};

use super::columns::{self, Now};
use super::{ExplorerEvent, ExplorerView};
use crate::arrangement::{self, Arranged};
use crate::icons::IconCache;
use crate::places::Places;
use crate::recent_files::RecentFiles;
use crate::{favorites, keymap, shortcut_list, sidebar, strings};

impl Arranged for HomeSection {
    const KEY: &'static str = "home";
    const SETTINGS_ITEM: &'static str = strings::HOME_MENU_SETTINGS;

    fn order(settings: &Settings) -> &SectionOrder<Self> {
        &settings.home
    }

    fn order_mut(settings: &mut Settings) -> &mut SectionOrder<Self> {
        &mut settings.home
    }

    fn name(self) -> &'static str {
        strings::home_section(self)
    }

    fn about(self) -> &'static str {
        strings::home_section_about(self)
    }

    fn number(self) -> usize {
        self as usize
    }

    fn open_settings() -> Box<dyn Action> {
        Box::new(keymap::OpenHomeSettings)
    }
}

/// Draws the Home page (between the view's toolbar and status bar).
pub fn render(cx: &mut Context<ExplorerView>) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let shown = arrangement::order::<HomeSection>(cx).shown();
    let mut page = v_flex()
        .id("home-page")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(metrics::HOME_PADDING_X)
        .py(metrics::HOME_PADDING_Y)
        .gap(metrics::HOME_SECTION_GAP);
    if shown.is_empty() {
        return page.child(all_hidden(&c));
    }
    for section in shown {
        let body = match section {
            HomeSection::Favorites => favorite_tiles(&c, cx),
            HomeSection::Drives => drive_tiles(&c, cx),
            HomeSection::Recent => recent_files(&c, cx),
        };
        page = page.child(self::section(section, body, &c));
    }
    page
}

/// A section: its heading (whose right-click menu moves or hides the section), then `body`.
fn section(section: HomeSection, body: AnyElement, c: &Colors) -> Div {
    v_flex()
        .flex_none()
        .gap(metrics::HOME_HEADING_GAP)
        .child(
            div()
                .id(("home-heading", section.number()))
                .flex_none()
                .child(section_heading(section.name(), c))
                .context_menu(move |menu, _, cx| arrangement::heading_menu(menu, section, cx)),
        )
        .child(body)
}

/// The line left when every section is hidden; its menu shows them again.
fn all_hidden(c: &Colors) -> AnyElement {
    div()
        .id("home-all-hidden")
        .flex_none()
        .text_size(metrics::TEXT_SMALL)
        .text_color(c.faint)
        .child(strings::HOME_ALL_HIDDEN)
        .context_menu(|menu, _, _| arrangement::all_hidden_menu::<HomeSection>(menu))
        .into_any_element()
}

/// A 12 px `faint` line standing in for an empty section.
fn note(text: impl Into<gpui::SharedString>, c: &Colors) -> AnyElement {
    div()
        .text_size(metrics::TEXT_SMALL)
        .text_color(c.faint)
        .child(text.into())
        .into_any_element()
}

/// Tiles in rows that wrap to the page's width.
fn tile_rows(tiles: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .gap(metrics::HOME_TILE_GAP)
        .children(tiles)
        .into_any_element()
}

/// A tile's frame: clickable, going to `target` (a middle-click opens it in a new tab).
fn tile(
    id: (&'static str, usize),
    width: gpui::Rems,
    target: Location,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> Stateful<Div> {
    let c = *c;
    let new_tab = target.clone();
    h_flex()
        .id(id)
        .flex_none()
        .w(width)
        .h(metrics::HOME_TILE_HEIGHT)
        .px(dp(12.))
        .gap(dp(12.))
        .rounded(metrics::RADIUS_LARGE)
        .border_1()
        .border_color(c.border)
        .bg(c.surface)
        .cursor_pointer()
        .hover(move |s| s.bg(c.panel))
        .on_click(cx.listener(move |view, _, window, cx| {
            view.navigate(target.clone(), window, cx);
        }))
        .on_aux_click(cx.listener(move |_, event: &gpui::ClickEvent, _, cx| {
            if event.is_middle_click() {
                cx.emit(ExplorerEvent::OpenInNewTab(Place::Folder(new_tab.clone())));
            }
        }))
}

/// One line of text, cut short with "…" if it doesn't fit.
fn line(text: String, colour: gpui::Hsla) -> Div {
    div()
        .min_w_0()
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .text_color(colour)
        .child(text)
}

// ─── Favorites

fn favorite_tiles(c: &Colors, cx: &mut Context<ExplorerView>) -> AnyElement {
    let shown = favorites::shown(cx);
    if shown.is_empty() {
        let key = shortcut_list::hint(&keymap::ToggleFavorite, cx);
        return note(strings::home_favorites_none(key.as_deref()), c);
    }
    let tiles = shown
        .into_iter()
        .map(|favorite| {
            let path = favorite.location.to_string();
            let icon = favorite.known.map_or(Icon::Folder, sidebar::folder_icon);
            tile(
                ("home-favorite", favorite.index),
                metrics::HOME_TILE_WIDTH,
                favorite.location,
                c,
                cx,
            )
            .tooltip(text_tooltip(path.clone()))
            .child(icon.render(metrics::HOME_TILE_ICON, c.accent))
            .child(
                v_flex()
                    .min_w_0()
                    .gap(dp(1.))
                    .child(line(favorite.label, c.text).font_weight(FontWeight::MEDIUM))
                    .child(line(path, c.muted).text_size(metrics::TEXT_SMALL)),
            )
            .into_any_element()
        })
        .collect();
    tile_rows(tiles)
}

// ─── Drives

fn drive_tiles(c: &Colors, cx: &mut Context<ExplorerView>) -> AnyElement {
    let drives: Vec<_> = Places::global(cx)
        .read(cx)
        .drives()
        .iter()
        .filter(|drive| !sidebar::is_place_hidden(&drive.location(), cx))
        .cloned()
        .collect();
    let tiles = drives
        .into_iter()
        .map(|drive| {
            let tooltip = drive
                .free_text()
                .zip(drive.total_text())
                .map(|(free, total)| strings::free_of_total(&free, &total));
            let tooltip = sidebar::drive_tooltip(&drive, tooltip);
            let (icon_colour, name_colour) = if drive.connected {
                (c.accent, c.text)
            } else {
                (c.faint, c.muted)
            };
            let beside = if drive.connected {
                drive.free_text().map(|free| strings::free_space(&free))
            } else {
                Some(strings::network::NOT_CONNECTED.to_owned())
            };
            let name = drive.label(strings::drive_kind);
            tile(
                ("home-drive", drive.letter as usize),
                metrics::HOME_DRIVE_TILE_WIDTH,
                drive.location(),
                c,
                cx,
            )
            .when_some(tooltip, |this, tooltip| this.tooltip(text_tooltip(tooltip)))
            .child(sidebar::drive_icon(drive.kind).render(metrics::HOME_TILE_ICON, icon_colour))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(dp(6.))
                    .child(
                        h_flex()
                            .gap(dp(8.))
                            .child(
                                line(name, name_colour)
                                    .flex_1()
                                    .font_weight(FontWeight::MEDIUM),
                            )
                            .when_some(beside, |this, beside| {
                                this.child(
                                    div()
                                        .flex_none()
                                        .font_family(fonts::MONO_FAMILY)
                                        .text_size(metrics::TEXT_MONO_SMALL)
                                        .text_color(c.muted)
                                        .child(beside),
                                )
                            }),
                    )
                    .when_some(drive.used_fraction(), |this, used| {
                        this.child(usage_bar(used, c))
                    }),
            )
            .into_any_element()
        })
        .collect();
    tile_rows(tiles)
}

// ─── Recent files

fn recent_files(c: &Colors, cx: &mut Context<ExplorerView>) -> AnyElement {
    let recent = RecentFiles::global(cx);
    let (files, read, windows_off) = {
        let recent = recent.read(cx);
        (
            recent.files().clone(),
            recent.is_read(),
            recent.windows_off(),
        )
    };
    if files.is_empty() {
        let text = match (read, windows_off) {
            (false, _) => strings::HOME_RECENT_LOOKING,
            (true, true) => strings::HOME_RECENT_WINDOWS_OFF,
            (true, false) => strings::HOME_RECENT_NONE,
        };
        return note(text, c);
    }
    let now = Now::take();
    v_flex()
        .max_w(metrics::HOME_RECENT_MAX_WIDTH)
        .children(
            files
                .iter()
                .enumerate()
                .map(|(i, file)| recent_row(i, file, now, c, cx)),
        )
        .into_any_element()
}

/// One recent file: icon, name, folder, when it was opened, and a button to show it in its folder.
fn recent_row(
    i: usize,
    file: &RecentFile,
    now: Now,
    c: &Colors,
    cx: &mut Context<ExplorerView>,
) -> AnyElement {
    let c = *c;
    let name = file.name();
    let folder = file
        .folder()
        .and_then(|dir| Location::parse_with(&dir.to_string_lossy(), None, &|_| None).ok());
    let icon = recent_icon(file, folder.as_ref(), cx);
    let (path, open_name) = (file.path.clone(), name.clone());
    let show_in_folder = folder.clone().map(|folder| {
        let name = name.clone();
        IconButton::new(
            ("show-in-folder", i),
            Icon::FolderOpen,
            strings::TOOLTIP_SHOW_IN_FOLDER,
        )
        .on_click(cx.listener(move |view, _, window, cx| {
            cx.stop_propagation();
            view.navigate_and_select(folder.clone(), name.clone(), window, cx);
        }))
    });
    h_flex()
        .id(("recent", i))
        .group("recent-row")
        .w_full()
        .h(metrics::ROW_HEIGHT)
        .px(dp(8.))
        .gap(dp(10.))
        .rounded(metrics::RADIUS)
        .text_size(metrics::TEXT_BASE)
        .cursor_pointer()
        .hover(move |s| s.bg(c.hover))
        .tooltip(text_tooltip(file.path.to_string_lossy().into_owned()))
        .on_click(cx.listener(move |view, _, window, cx| {
            view.open_file(path.clone(), open_name.clone(), window, cx);
        }))
        .child(icon)
        .child(
            line(name, c.text)
                .flex_none()
                .w(metrics::HOME_RECENT_NAME_WIDTH)
                .relative()
                .top(metrics::TEXT_BESIDE_ICON_NUDGE),
        )
        .child(
            line(
                folder.map(|folder| folder.to_string()).unwrap_or_default(),
                c.muted,
            )
            .flex_1(),
        )
        .child(
            line(columns::time_label(file.opened, now), c.muted)
                .flex_none()
                .w(metrics::HOME_RECENT_TIME_WIDTH),
        )
        .child(
            div()
                .flex_none()
                .size(metrics::NAV_BUTTON_SIZE)
                .opacity(0.)
                .group_hover("recent-row", |s| s.opacity(1.))
                .children(show_in_folder),
        )
        .into_any_element()
}

/// Windows' icon for the file once fetched, its extension badge until then.
fn recent_icon(file: &RecentFile, folder: Option<&Location>, cx: &mut App) -> FileIcon {
    let extension = file.extension();
    let Some(folder) = folder else {
        return FileIcon::file(&extension);
    };
    let network = Places::global(cx).read(cx).is_network(folder);
    let key = IconKey::for_file(&folder.path(), file.name(), &extension);
    match IconCache::global(cx).update(cx, |cache, _| cache.icon(&key, network)) {
        Some(image) => FileIcon::image(image),
        None => FileIcon::file(&extension),
    }
}
