//! The picture at the right of the settings page: a small Shile that shows what the settings do as
//! they're changed. Usually a folder; the Sidebar and Home page categories show their sections in
//! the order they're in. Everything in it is made up ([`strings`]): it never reads a file.

use gpui::{
    AnyElement, App, Div, IntoElement, ParentElement as _, Styled as _, div,
    prelude::FluentBuilder as _,
};
use gpui_component::{h_flex, v_flex};
use shile_core::Settings;
use shile_core::home_layout::HomeSection;
use shile_core::sidebar_layout::Section;
use shile_core::tags::Tag;
use shile_ui::components::{FileIcon, section_heading, tag_dot, usage_bar};
use shile_ui::{ActiveColors as _, Colors, fonts, icons::Icon, metrics};

use crate::{settings, strings};

/// What the picture shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    Folder,
    HomePage,
    Sidebar,
}

/// An example item: its name, its ending, its size, and what hides it.
struct Example {
    name: &'static str,
    extension: &'static str,
    size: &'static str,
    hidden: bool,
    protected: bool,
}

const fn folder(name: &'static str, size: &'static str) -> Example {
    file(name, "", size)
}

const fn file(name: &'static str, extension: &'static str, size: &'static str) -> Example {
    Example {
        name,
        extension,
        size,
        hidden: false,
        protected: false,
    }
}

const EXAMPLES: [Example; 8] = [
    folder("Car", "1.2 GB"),
    folder("House", "86 MB"),
    Example {
        hidden: true,
        ..folder("AppData", "4.1 GB")
    },
    Example {
        protected: true,
        ..file("desktop", "ini", "1 KB")
    },
    file("holiday", "jpg", "3.2 MB"),
    file("insurance", "pdf", "310 KB"),
    file("notes", "txt", "4 KB"),
    file("quote for roof", "pdf", "540 KB"),
];
/// The one drawn selected.
const SELECTED: &str = "holiday";

impl Example {
    fn is_folder(&self) -> bool {
        self.extension.is_empty()
    }

    /// Whether these settings show it.
    fn shows(&self, s: &Settings) -> bool {
        (!self.hidden || s.show_hidden) && (!self.protected || s.show_protected_files)
    }

    /// Its name as these settings write it.
    fn written(&self, s: &Settings) -> String {
        if self.is_folder() || s.hide_extensions {
            self.name.to_owned()
        } else {
            format!("{}.{}", self.name, self.extension)
        }
    }

    /// Its size as these settings write it.
    fn size(&self, s: &Settings) -> &'static str {
        if self.is_folder() && s.hide_folder_sizes {
            ""
        } else {
            self.size
        }
    }
}

/// The panel with the picture.
pub fn render(subject: Subject, cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let s = settings::current(cx);
    let inside = match subject {
        Subject::Folder => folder_rows(s, &c),
        Subject::HomePage => sections(s.home.shown().into_iter().map(|s| home(s, &c)), &c),
        Subject::Sidebar => sections(s.sidebar.shown().into_iter().map(|s| side(s, cx)), &c),
    };
    let tab = match subject {
        Subject::HomePage => strings::SETTINGS_HOME_PAGE,
        Subject::Folder | Subject::Sidebar => strings::PICTURE_FOLDER,
    };
    v_flex()
        .flex_none()
        .w(metrics::SETTINGS_PICTURE_WIDTH)
        .h_full()
        .overflow_hidden()
        .px(metrics::SETTINGS_PICTURE_PADDING_X)
        .py(metrics::SETTINGS_PAGE_PADDING)
        .gap(metrics::SETTINGS_HEADING_GAP)
        .bg(c.surface)
        .border_l_1()
        .border_color(c.border)
        .child(section_heading(strings::PICTURE_TITLE, &c))
        .child(
            v_flex()
                .w_full()
                .rounded(metrics::SETTINGS_PICTURE_RADIUS)
                .border_1()
                .border_color(c.chip)
                .overflow_hidden()
                .bg(c.bg)
                .when(subject != Subject::Sidebar, |this| {
                    this.child(tabs(tab, &c))
                })
                .child(inside),
        )
        .child(
            div()
                .text_size(metrics::TEXT_SMALL)
                .line_height(metrics::SETTINGS_ABOUT_LINE)
                .text_color(c.muted)
                .child(strings::PICTURE_ABOUT),
        )
}

/// The title bar with its one tab.
fn tabs(title: &'static str, c: &Colors) -> Div {
    h_flex()
        .items_end()
        .h(metrics::SETTINGS_PICTURE_BAR_HEIGHT)
        .px(metrics::SETTINGS_KEY_GAP)
        .bg(c.chrome)
        .child(
            h_flex()
                .h(metrics::SETTINGS_PICTURE_TAB_HEIGHT)
                .w(metrics::SETTINGS_PICTURE_TAB_WIDTH)
                .px(metrics::SETTINGS_KEY_GAP)
                .bg(c.surface)
                .border_t_2()
                .border_color(c.accent)
                .text_size(metrics::TEXT_HEADING)
                .child(title),
        )
}

/// The example folder, as the settings show it, and the preview pane's line.
fn folder_rows(s: &Settings, c: &Colors) -> AnyElement {
    let height = metrics::row_height(s.row_density);
    let shown: Vec<&Example> = EXAMPLES.iter().filter(|e| e.shows(s)).collect();
    let previewed = EXAMPLES.iter().find(|e| e.name == SELECTED);
    v_flex()
        .children(shown.into_iter().enumerate().map(|(n, example)| {
            let selected = example.name == SELECTED;
            let icon = if example.is_folder() {
                FileIcon::folder()
            } else {
                FileIcon::file(example.extension)
            };
            h_flex()
                .h(height)
                .px(metrics::SETTINGS_PICTURE_ROW_PADDING_X)
                .gap(metrics::SETTINGS_KEY_GAP)
                .when(s.shade_alternate_rows && n % 2 == 1, |this| {
                    this.bg(c.stripe)
                })
                .when(selected, |this| {
                    this.bg(c.selection).text_color(c.selected_text)
                })
                .when(example.hidden || example.protected, |this| {
                    this.opacity(metrics::HIDDEN_OPACITY)
                })
                .when(s.expand_folders_in_list, |this| {
                    let arrow = example
                        .is_folder()
                        .then(|| Icon::ChevronRight.render(metrics::LIST_ARROW_SIZE, c.muted));
                    this.child(
                        div()
                            .flex_none()
                            .w(metrics::LIST_ARROW_SIZE)
                            .children(arrow),
                    )
                })
                .child(icon)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(example.written(s)),
                )
                .child(
                    div()
                        .flex_none()
                        .font_family(fonts::MONO_FAMILY)
                        .text_size(metrics::TEXT_MONO_SMALL)
                        .text_color(c.muted)
                        .child(example.size(s)),
                )
        }))
        .when(!s.hide_preview_pane, |this| {
            this.child(
                h_flex()
                    .gap(metrics::SETTINGS_ABOUT_GAP)
                    .px(metrics::SETTINGS_PICTURE_ROW_PADDING_X)
                    .py(metrics::SETTINGS_KEY_GAP)
                    .bg(c.surface)
                    .border_t_1()
                    .border_color(c.border)
                    .text_size(metrics::TEXT_HEADING)
                    .text_color(c.muted)
                    .child(strings::PICTURE_PREVIEW)
                    .children(previewed.map(|e| div().text_color(c.text).child(e.written(s)))),
            )
        })
        .into_any_element()
}

/// Sections one under the other, or a line saying there are none.
fn sections(shown: impl Iterator<Item = Div>, c: &Colors) -> AnyElement {
    let shown: Vec<Div> = shown.collect();
    v_flex()
        .p(metrics::SETTINGS_PICTURE_ROW_PADDING_X)
        .gap(metrics::SETTINGS_PICTURE_ROW_PADDING_X)
        .when(shown.is_empty(), |this| {
            this.child(
                div()
                    .text_size(metrics::TEXT_SMALL)
                    .text_color(c.faint)
                    .child(strings::PICTURE_NOTHING),
            )
        })
        .children(shown)
        .into_any_element()
}

/// A section: its heading and rows.
fn section(title: &str, rows: Vec<AnyElement>, c: &Colors) -> Div {
    v_flex()
        .gap(metrics::SETTINGS_PICTURE_SECTION_GAP)
        .child(section_heading(title, c))
        .children(rows)
}

/// A row of a section: an icon or dot, then the name.
fn place(lead: impl IntoElement, name: &'static str) -> AnyElement {
    h_flex()
        .h(metrics::SETTINGS_PICTURE_PLACE_HEIGHT)
        .gap(metrics::SETTINGS_KEY_GAP)
        .child(lead)
        .child(div().flex_1().min_w_0().truncate().child(name))
        .into_any_element()
}

fn places(icon: Icon, names: &[&'static str], c: &Colors) -> Vec<AnyElement> {
    names
        .iter()
        .map(|name| place(icon.render(metrics::ICON_SIZE, c.muted), name))
        .collect()
}

fn drives(c: &Colors) -> Vec<AnyElement> {
    let used = [0.7, 0.35];
    strings::PICTURE_DRIVES
        .iter()
        .zip(used)
        .map(|(name, used)| {
            v_flex()
                .child(place(Icon::Drive.render(metrics::ICON_SIZE, c.muted), name))
                .child(usage_bar(used, c))
                .into_any_element()
        })
        .collect()
}

/// A section of the sidebar.
fn side(section_shown: Section, cx: &App) -> Div {
    let c = cx.colors();
    let rows = match section_shown {
        Section::Favorites => places(Icon::Folder, &strings::PICTURE_FAVORITES, c),
        Section::Tags => Tag::ALL
            .into_iter()
            .take(2)
            .map(|tag| {
                place(
                    tag_dot(tag, metrics::TAG_LIST_DOT_SIZE, cx),
                    strings::tags::name(tag),
                )
            })
            .collect(),
        Section::Drives => drives(c),
        Section::Network => places(Icon::Computer, &strings::PICTURE_NETWORK, c),
    };
    section(strings::sidebar_section(section_shown), rows, c)
}

/// A section of the Home page.
fn home(section_shown: HomeSection, c: &Colors) -> Div {
    let rows = match section_shown {
        HomeSection::Favorites => places(Icon::Folder, &strings::PICTURE_FAVORITES, c),
        HomeSection::Drives => drives(c),
        HomeSection::Recent => places(Icon::File, &strings::PICTURE_RECENT, c),
    };
    section(strings::home_section(section_shown), rows, c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(s: &Settings) -> Vec<String> {
        EXAMPLES
            .iter()
            .filter(|e| e.shows(s))
            .map(|e| e.written(s))
            .collect()
    }

    #[test]
    fn the_examples_follow_the_settings() {
        let mut s = Settings::default();
        let usual = names(&s);
        assert!(usual.contains(&"holiday.jpg".to_owned()));
        assert!(!usual.contains(&"AppData".to_owned()));
        s.show_hidden = true;
        assert!(names(&s).contains(&"AppData".to_owned()));
        assert!(!names(&s).contains(&"desktop.ini".to_owned()));
        s.show_protected_files = true;
        s.hide_extensions = true;
        assert!(names(&s).contains(&"desktop".to_owned()));
        assert!(names(&s).contains(&"holiday".to_owned()));
        assert_eq!(EXAMPLES[0].size(&s), "1.2 GB");
        s.hide_folder_sizes = true;
        assert_eq!(EXAMPLES[0].size(&s), "");
        assert!(EXAMPLES.iter().any(|e| e.name == SELECTED));
    }
}
