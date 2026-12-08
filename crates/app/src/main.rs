//! Shile's entry point: sets up logging and GPUI, then opens the windows (one per workspace that
//! was in a window when Shile last closed; see `windows`).

// Release builds are a windowed app with no console; debug builds keep the console for logs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod archives;
mod arrangement;
mod background;
mod box_select;
mod clipboard;
mod command_palette;
mod compare;
mod custom_keys;
mod drag_drop;
mod eject;
mod explorer;
mod favorites;
mod file_ops;
mod folder_sizes;
mod folder_views;
mod icons;
mod inside_files;
mod jump_list;
mod kept_file;
mod keymap;
mod launch;
mod live_preview;
mod logging;
mod name_field;
mod network_places;
mod opened;
mod opener;
mod operations;
mod pane;
mod pane_widths;
mod places;
mod previews;
mod recent_files;
mod recent_folders;
mod recycle_bin;
mod replace_explorer;
mod search_index;
mod session;
mod settings;
mod settings_page;
mod shell;
mod shortcut_list;
mod sidebar;
mod start_with_windows;
mod strings;
mod tab_moving;
mod tags;
mod thumbnails;
mod tray;
mod ui_scale;
mod uninstall;
mod updates;
mod watching;
mod windows;
mod windows_menu;
mod workspaces;

use std::time::{Duration, Instant};

use gpui::App;

/// How long after start-up the right-click menu's first helper starts: soon, so even the first
/// right-click finds it ready (it takes most of a second to get ready), but after the window is up.
const MENU_HELPER_AFTER: Duration = Duration::from_millis(500);

fn main() {
    let started = Instant::now();
    // Started by Shile as a helper process (PLAN.md §5.5): no window of its own.
    let argument = std::env::args_os().nth(1);
    if argument.as_deref() == Some(shile_platform::shell_menu::HOST_ARGUMENT.as_ref()) {
        logging::start(Some("Shile's menu helper"));
        let code = shile_platform::shell_menu::host::run(&shile_ui::fonts::FILES);
        logging::finish();
        std::process::exit(code);
    }
    if argument.as_deref() == Some(shile_platform::thumbnails::HOST_ARGUMENT.as_ref()) {
        logging::start(Some("Shile's thumbnail helper"));
        let code = shile_platform::thumbnails::host::run();
        logging::finish();
        std::process::exit(code);
    }
    if argument.as_deref() == Some(shile_platform::preview_handlers::HOST_ARGUMENT.as_ref()) {
        logging::start(Some("Shile's preview helper"));
        let code = shile_platform::preview_handlers::host::run();
        logging::finish();
        std::process::exit(code);
    }
    if argument.as_deref() == Some(shile_platform::pdf_helper::HOST_ARGUMENT.as_ref()) {
        logging::start(Some("Shile's PDF helper"));
        let code = shile_platform::pdf_helper::host::run(&inside_files::look_in_pdf);
        logging::finish();
        std::process::exit(code);
    }
    logging::start(None);
    if argument.as_deref() == Some(shile_core::launch::BEFORE_UNINSTALL.as_ref()) {
        let code = uninstall::prepare();
        logging::finish();
        std::process::exit(code);
    }
    launch::show_running();
    // Before anything is read: one that's closing may still be saving its files.
    let Some((launch, instance)) = launch::start() else {
        logging::finish();
        return;
    };

    // Read on a helper thread while GPUI starts up, so the UI thread never touches the disk.
    let loading = settings::start_loading();
    let loading_session = session::start_loading();
    let loading_folder_views = folder_views::start_loading();
    let loading_recent_folders = recent_folders::start_loading();
    let loading_opened = opened::start_loading();
    let loading_tags = tags::start_loading();
    let loading_tray = tray::start_loading();

    gpui_platform::application()
        .with_assets(shile_ui::icons::Assets)
        .run(move |cx: &mut App| {
            log::info!(
                "GPUI running {} ms after launch",
                started.elapsed().as_millis()
            );
            let loaded = settings::finish_loading(loading);
            let (theme, accent) = (loaded.settings().theme, loaded.settings().accent);
            let (mica, scale) = (loaded.settings().mica, loaded.settings().ui_scale);
            shile_ui::init(theme, accent, cx);
            shile_ui::theme::want_backdrop(mica, cx);
            shile_ui::theme::set_scale(scale, cx);
            settings::init(loaded, cx);
            session::init(session::finish_loading(loading_session), cx);
            workspaces::init(cx);
            windows::init(cx);
            folder_views::init(loading_folder_views, cx);
            recent_folders::init(loading_recent_folders, cx);
            opened::init(loading_opened, cx);
            tags::init(loading_tags, cx);
            tray::init(loading_tray, cx);
            custom_keys::init(cx);
            places::Places::init(cx);
            network_places::NetworkPlaces::init(cx);
            icons::IconCache::init(cx);
            thumbnails::Thumbnails::init(cx);
            folder_sizes::init(cx);
            // Before the previews, which forget what a change touched.
            file_ops::init(cx);
            previews::Previews::init(cx);
            live_preview::LivePreviews::init(cx);
            recent_files::RecentFiles::init(cx);
            search_index::SearchIndex::init(launch.in_background(), cx);
            watching::init(cx);
            recycle_bin::BinWatch::init(cx);
            operations::init(cx);
            updates::init(cx);
            start_with_windows::init(cx);
            background::init(cx);
            clipboard::init(cx);
            log::info!(
                "theme and components ready {} ms after launch",
                started.elapsed().as_millis()
            );

            let in_background = launch.in_background();
            if in_background {
                background::start_without_window(cx);
            } else {
                windows::open_at_start(cx);
            }
            launch.begin(cx);
            replace_explorer::begin(cx);
            jump_list::init(cx);
            if !in_background {
                cx.activate(true);
            }
            // The right-click menu's helper, made ready once start-up is over (PLAN.md §5.5).
            cx.spawn(async |cx| {
                cx.background_executor().timer(MENU_HELPER_AFTER).await;
                // With no window it's made ready when one opens.
                if !cx.update(|cx| background::is_windowless(cx)) {
                    shile_platform::shell_menu::warm_up();
                }
                archives::take_out::clear_leftovers();
            })
            .detach();
        });
    logging::finish();
    // Everything is saved: the next Shile may start.
    drop(instance);
}
