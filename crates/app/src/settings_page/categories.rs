//! The settings page's categories, and the settings of the plain ones: Appearance, Files and
//! folders (with [`super::folder_view`]) and Start-up (its folder is in [`super::start_folder`]).
//! The others have a file each: [`super::home`], [`super::sidebar`], [`super::search`],
//! [`super::workspaces`], [`super::shortcuts`] and [`super::about`].
//!
//! Each setting is written once, in its category's `groups`; the search goes through the same
//! lists. A new setting is one more [`Item`] here, usually made by [`super::controls`].

use gpui::{App, Window};
use shile_core::launch::OpenOutside;
use shile_core::row_density::RowDensity;
use shile_core::session::{NewTabShows, StartIn};
use shile_core::tab_style::TabStyle;
use shile_core::ui_scale::UiScale;
use shile_core::{Accent, ThemePreference};
use shile_ui::components::AccentSwatches;
use shile_ui::icons::Icon;

use super::controls::{Choice, switch, switch_by};
use super::item::{Group, Item, Reset};
use super::picture::Subject;
use super::{accent_picker, tab_fill_slider, tab_style_tiles, theme_tiles};
use crate::strings::background as background_text;
use crate::strings::replace_explorer as replace_text;
use crate::strings::start_with_windows as start_text;
use crate::{background, keymap, replace_explorer, settings, start_with_windows, strings};

/// A category: its name and icon, what the picture shows beside it, and its cards.
pub struct Category {
    pub title: &'static str,
    pub icon: Icon,
    pub picture: Subject,
    pub groups: fn(&Window, &App) -> Vec<Group>,
}

/// The categories, in order. The page opens on the first.
pub const ALL: [Category; 9] = [
    Category {
        title: strings::SETTINGS_APPEARANCE,
        icon: Icon::Palette,
        picture: Subject::Folder,
        groups: appearance,
    },
    Category {
        title: strings::SETTINGS_FILES,
        icon: Icon::Folder,
        picture: Subject::Folder,
        groups: files_and_folders,
    },
    Category {
        title: strings::SETTINGS_STARTUP,
        icon: Icon::Power,
        picture: Subject::Folder,
        groups: start_up,
    },
    Category {
        title: strings::SETTINGS_HOME_PAGE,
        icon: Icon::Home,
        picture: Subject::HomePage,
        groups: super::home::groups,
    },
    Category {
        title: strings::SETTINGS_SIDEBAR,
        icon: Icon::PanelLeft,
        picture: Subject::Sidebar,
        groups: super::sidebar::groups,
    },
    Category {
        title: strings::search::settings::CATEGORY,
        icon: Icon::Search,
        picture: Subject::Folder,
        groups: super::search::groups,
    },
    Category {
        title: strings::workspaces::CATEGORY,
        icon: Icon::Workspace,
        picture: Subject::Folder,
        groups: super::workspaces::groups,
    },
    Category {
        title: strings::shortcuts::CATEGORY,
        icon: Icon::Keyboard,
        picture: Subject::Folder,
        groups: super::shortcuts::groups,
    },
    Category {
        title: strings::updates::CATEGORY,
        icon: Icon::About,
        picture: Subject::Folder,
        groups: super::about::groups,
    },
];

/// Where the category `title` is in [`ALL`].
pub fn index_of(title: &str) -> Option<usize> {
    ALL.iter().position(|category| category.title == title)
}

fn appearance(_: &Window, _: &App) -> Vec<Group> {
    let theme = Choice {
        title: strings::SETTING_THEME,
        choices: Vec::<(ThemePreference, _)>::new(),
        get: |s| s.theme,
        set: |s, theme| s.theme = theme,
    };
    let theme = Item::new(strings::SETTING_THEME)
        .keywords(&strings::SETTING_THEME_KEYWORDS)
        .below(|_, cx| theme_tiles::render(cx))
        .reset(theme.reset());

    let accent = Item::new(strings::SETTING_ACCENT)
        .keywords(&strings::SETTING_ACCENT_KEYWORDS)
        .control(|_, cx| {
            let s = settings::current(cx);
            AccentSwatches::new("settings-accent", s.accent)
                .on_pick(|accent, _, cx| settings::update(cx, |s| s.accent = accent))
                .custom(
                    s.custom_accent,
                    strings::ACCENT_CUSTOM,
                    strings::ACCENT_CUSTOM_TOOLTIP,
                    accent_picker::open,
                )
        })
        .reset(Reset::new(
            |cx| settings::current(cx).accent != Accent::default(),
            |cx| settings::update(cx, |s| s.accent = Accent::default()),
        ));

    let tab_style = Choice {
        title: strings::SETTING_TAB_STYLE,
        choices: Vec::<(TabStyle, _)>::new(),
        get: |s| s.tab_style,
        set: |s, style| s.tab_style = style,
    };
    let tab_style = Item::new(strings::SETTING_TAB_STYLE)
        .keywords(&strings::SETTING_TAB_STYLE_KEYWORDS)
        .below(|_, cx| tab_style_tiles::render(cx))
        .reset(tab_style.reset());

    let scale = Choice {
        title: strings::SETTING_UI_SCALE,
        choices: UiScale::all().map(|s| (s, s.label().into())).collect(),
        get: |s| s.ui_scale,
        set: |s, scale| s.ui_scale = scale,
    };
    let density = Choice {
        title: strings::SETTING_ROW_DENSITY,
        choices: RowDensity::ALL.map(|d| (d, d.label().into())).to_vec(),
        get: |s| s.row_density,
        set: |s, density| s.row_density = density,
    };
    vec![
        Group::new(
            strings::SETTINGS_COLOURS,
            vec![
                theme,
                accent,
                switch(
                    strings::SETTING_MICA,
                    |s| s.mica,
                    |s, on| s.mica = on,
                    false,
                )
                .about(strings::SETTING_MICA_ABOUT)
                .keywords(&strings::SETTING_MICA_KEYWORDS),
            ],
        ),
        Group::new(
            strings::SETTINGS_TABS,
            vec![tab_style, tab_fill_slider::item()],
        ),
        Group::new(
            strings::SETTINGS_SIZE_AND_SPACING,
            vec![
                scale
                    .drop_down()
                    .keywords(&strings::SETTING_UI_SCALE_KEYWORDS)
                    .key(keymap::ScaleUp)
                    .key(keymap::ScaleDown),
                density
                    .side_by_side()
                    .keywords(&strings::SETTING_ROW_DENSITY_KEYWORDS)
                    .key(keymap::CycleRowDensity),
                switch(
                    strings::SHADE_ALTERNATE_ROWS,
                    |s| s.shade_alternate_rows,
                    |s, on| s.shade_alternate_rows = on,
                    false,
                )
                .keywords(&strings::SETTING_SHADING_KEYWORDS)
                .key(keymap::ToggleRowShading),
            ],
        ),
    ]
}

fn files_and_folders(_: &Window, _: &App) -> Vec<Group> {
    let show = vec![
        switch(
            strings::SHOW_HIDDEN,
            |s| s.show_hidden,
            |s, on| s.show_hidden = on,
            false,
        )
        .key(keymap::ToggleHidden),
        switch(
            strings::SHOW_PROTECTED,
            |s| s.show_protected_files,
            |s, on| s.show_protected_files = on,
            false,
        )
        .about(strings::SETTING_PROTECTED_ABOUT)
        .key(keymap::ToggleProtected),
        // Stored as "hide", shown as "show" (see `Settings::hide_extensions`).
        switch(
            strings::SHOW_EXTENSIONS,
            |s| !s.hide_extensions,
            |s, on| s.hide_extensions = !on,
            true,
        )
        .about(strings::SETTING_EXTENSIONS_ABOUT)
        .key(keymap::ToggleExtensions),
        switch(
            strings::SETTING_FOLDER_SIZES,
            |s| !s.hide_folder_sizes,
            |s, on| s.hide_folder_sizes = !on,
            true,
        )
        .about(strings::SETTING_FOLDER_SIZES_ABOUT),
        switch(
            strings::SETTING_PREVIEW_PANE,
            |s| !s.hide_preview_pane,
            |s, on| s.hide_preview_pane = !on,
            true,
        )
        .about(strings::SETTING_PREVIEW_PANE_ABOUT)
        .key(keymap::TogglePreviewPane),
    ];
    let check_copies = switch(
        strings::checking::SETTING,
        |s| s.check_copies,
        |s, on| s.check_copies = on,
        false,
    )
    .about(strings::checking::SETTING_ABOUT)
    .keywords(&strings::checking::SETTING_KEYWORDS);
    vec![
        Group::new(strings::SETTINGS_SHOW, show),
        Group::new(strings::SETTINGS_FOLDER_VIEW, super::folder_view::items()),
        Group::new(strings::checking::GROUP, vec![check_copies]),
    ]
}

fn start_up(_: &Window, _: &App) -> Vec<Group> {
    let start_in = Choice {
        title: strings::SETTING_START_IN,
        choices: StartIn::ALL.map(|s| (s, s.label().into())).to_vec(),
        get: |s| s.start_in,
        set: |s, start_in| s.start_in = start_in,
    };
    let new_tab = Choice {
        title: strings::SETTING_NEW_TAB,
        choices: NewTabShows::ALL.map(|n| (n, n.label().into())).to_vec(),
        get: |s| s.new_tab,
        set: |s, new_tab| s.new_tab = new_tab,
    };
    let open_outside = Choice {
        title: strings::SETTING_OPEN_OUTSIDE,
        choices: OpenOutside::ALL.map(|o| (o, o.label().into())).to_vec(),
        get: |s| s.open_outside,
        set: |s, open_outside| s.open_outside = open_outside,
    };
    let open_outside = open_outside
        .side_by_side()
        .about(strings::SETTING_OPEN_OUTSIDE_ABOUT)
        .keywords(&strings::SETTING_OPEN_OUTSIDE_KEYWORDS);
    let replace = switch_by(
        replace_text::SETTING,
        replace_explorer::is_on,
        replace_explorer::set,
    )
    .about(replace_text::SETTING_ABOUT)
    .keywords(&replace_text::SETTING_KEYWORDS);
    let keep_running = switch_by(background_text::SETTING, background::is_on, background::set)
        .about(background_text::SETTING_ABOUT)
        .keywords(&background_text::SETTING_KEYWORDS);
    let mut groups = vec![
        Group::new(
            strings::SETTINGS_WHEN_OPENING,
            vec![
                start_in
                    .drop_down()
                    .about(strings::SETTING_START_IN_ABOUT)
                    .keywords(&strings::SETTING_START_IN_KEYWORDS),
                super::start_folder::item(),
                new_tab.side_by_side().key(keymap::NewTab),
            ],
        ),
        Group::new(strings::SETTINGS_FROM_OUTSIDE, vec![replace, open_outside]),
        Group::new(background_text::GROUP, vec![keep_running]),
    ];
    if start_with_windows::is_offered() {
        let start = switch_by(
            start_text::SETTING,
            start_with_windows::is_on,
            start_with_windows::set,
        )
        .about(start_text::SETTING_ABOUT)
        .keywords(&start_text::SETTING_KEYWORDS);
        groups.push(Group::new(start_text::GROUP, vec![start]));
    }
    groups
}
