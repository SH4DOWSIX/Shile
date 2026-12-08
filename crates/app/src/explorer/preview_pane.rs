//! The preview pane at the right of the file list (Phase 1 task 15; DESIGN.md, "Preview pane"):
//! a box with a big icon, the name and type, then details as label / value rows.
//!
//! It describes whatever [`shile_core::details::subject`] picks: the one selected item (size,
//! dates, attributes, where it is), several selected items (how many, and their files' total
//! size), or with nothing selected the folder itself. The details come from the listing already
//! in memory; the box shows the item's contents when there's a preview of them (Phase 4 task 3,
//! [`super::preview_content`]: pictures, text and code, Markdown, a selected folder's counts),
//! made on other threads, so drawing the pane never touches the disk.
//!
//! The pane shows unless the user hid it (toolbar button or Alt+P, remembered in settings), and
//! steps aside on its own while the window is too narrow for it and the list's columns.

use shile_ui::metrics::dp;
use std::time::SystemTime;

use gpui::{
    AnyElement, App, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Rems, StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _,
};
use gpui_component::{h_flex, v_flex};
use shile_core::cloud::CloudStatus;
use shile_core::details::{self, Subject, Totals};
use shile_core::loader::Status;
use shile_core::pane_widths::SidePane;
use shile_core::{Attributes, Entry, EntryKind, format};
use shile_ui::components::{BigIcon, BigIconKind};
use shile_ui::{ActiveColors as _, Colors, fonts, metrics};

use super::preview_content::{self, FolderState, Found, Shown};
use super::{ExplorerView, archive_contents, columns};
use crate::{pane_widths, settings, strings};

/// Flips "show the preview pane" (toolbar button, Alt+P).
pub fn toggle(cx: &mut App) {
    settings::update(cx, |s| s.hide_preview_pane = !s.hide_preview_pane);
}

/// How wide the pane is drawn beside `view`'s list ([`pane_widths`]). `None` if the user doesn't
/// want it, or the window has no room for it beside the sidebar and the list's columns (the
/// folder's own, if it has them).
pub fn width(view: &ExplorerView, window: &Window, cx: &App) -> Option<Rems> {
    if settings::current(cx).hide_preview_pane {
        return None;
    }
    let list = columns::min_list_width(&view.column_layout(cx));
    pane_widths::preview(list, window, cx)
}

/// One detail row: a label and its value, which may be written in the mono font.
struct Detail {
    label: &'static str,
    value: String,
    mono: bool,
}

impl Detail {
    fn text(label: &'static str, value: String) -> Self {
        Self {
            label,
            value,
            mono: false,
        }
    }

    fn mono(label: &'static str, value: String) -> Self {
        Self {
            label,
            value,
            mono: true,
        }
    }
}

/// What the box shows.
enum Picture {
    Folder { link: bool },
    File { extension: String, link: bool },
    Count(String),
}

/// Everything the pane says about its subject.
struct Description {
    picture: Picture,
    title: String,
    kind: String,
    details: Vec<Detail>,
}

/// Draws the pane for `view`, `width` wide, with the strip that drags its edge.
pub fn render(
    view: &ExplorerView,
    width: Rems,
    window: &Window,
    cx: &mut Context<ExplorerView>,
) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let mut description = describe(view);
    let found = preview_content::find(view, window, cx);
    add_found_details(&mut description.details, &found);
    let Found { shown, key, .. } = found;
    let top: AnyElement = match shown {
        None => picture_box(description.picture, None, &c).into_any_element(),
        Some(Shown::Note(note)) => {
            picture_box(description.picture, Some(note), &c).into_any_element()
        }
        Some(Shown::Picture { image, .. }) => preview_content::render_picture(image, &c),
        Some(Shown::Text(text)) => preview_content::render_text(&text, key, &c),
        Some(Shown::Contents(outline)) => archive_contents::render(&outline, key, &c),
        Some(Shown::Markdown { source, cut }) => {
            preview_content::render_markdown(source, cut, key, &c, cx)
        }
        // Quick Look shows this file's previewer meanwhile: one previewer per file.
        Some(Shown::Live { .. }) if view.quick_look_open() => {
            picture_box(description.picture, None, &c).into_any_element()
        }
        Some(Shown::Live { slot, file, status }) => {
            preview_content::render_live(slot, file, status, &c)
        }
    };
    let pane = v_flex()
        .id("preview-pane")
        .size_full()
        .overflow_y_scroll()
        .p(metrics::PREVIEW_PADDING)
        .gap(dp(14.))
        .bg(c.bg)
        .border_l_1()
        .border_color(c.border)
        .child(top)
        .child(
            v_flex()
                .flex_none()
                .gap(dp(3.))
                .child(
                    div()
                        .text_size(metrics::TEXT_PREVIEW_TITLE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.text)
                        // Long names wrap rather than being cut: this is where to read them whole.
                        .child(description.title),
                )
                .child(
                    div()
                        .text_size(metrics::TEXT_BASE)
                        .text_color(c.muted)
                        .child(description.kind),
                ),
        )
        .child(
            v_flex()
                .flex_none()
                .gap(dp(8.))
                .children(description.details.into_iter().map(|d| detail_row(d, &c))),
        );
    div()
        .relative()
        .flex_none()
        .w(width)
        .h_full()
        .child(pane)
        .child(pane_widths::edge(SidePane::Preview))
}

/// Works out what to say about the view's selection (or its folder, or the tag shown).
fn describe(view: &ExplorerView) -> Description {
    let location = view.folder();
    // A tag's items, or a search's from the Home page: from different folders.
    let no_folder = !view.shows_folder();
    let name = if view.at_home() {
        strings::search::REACH_WHOLE_PC.to_owned()
    } else {
        strings::place_name(view.place())
    };
    let place = if no_folder {
        Detail::text(strings::DETAIL_LOCATION, name.clone())
    } else {
        Detail::mono(strings::DETAIL_LOCATION, location.to_string())
    };
    match details::subject(view.rows(), view.selection().rows()) {
        Subject::Item(entry) => {
            // A search result, or an item inside a folder opened in place, is somewhere else.
            let place = match entry.folder_in(location) {
                Some(folder) if !entry.is_top_level() => {
                    Detail::mono(strings::DETAIL_LOCATION, folder.to_string())
                }
                _ => place,
            };
            describe_item(entry, view.cloud_status(entry), place)
        }
        Subject::Many(totals) => Description {
            picture: Picture::Count(format::count(totals.folders + totals.files)),
            title: strings::items_selected(&format::count(totals.folders + totals.files)),
            kind: strings::folders_and_files(totals.folders, totals.files),
            details: files_size(totals).into_iter().chain([place]).collect(),
        },
        Subject::Folder(totals) if no_folder => Description {
            picture: Picture::Count(format::count(totals.folders + totals.files)),
            title: name,
            kind: strings::folders_and_files(totals.folders, totals.files),
            details: files_size(totals).into_iter().collect(),
        },
        Subject::Folder(totals) => {
            let label = if view.filter_query().is_some() {
                strings::DETAIL_MATCHING
            } else {
                strings::DETAIL_CONTAINS
            };
            let contains = match view.contents().status() {
                Status::Loading => strings::LOADING.to_owned(),
                Status::Failed(e) => strings::preview::couldnt_list(e),
                _ => strings::folders_and_files(totals.folders, totals.files),
            };
            Description {
                picture: Picture::Folder { link: false },
                title: location.name(),
                kind: if location.is_server() {
                    strings::TYPE_COMPUTER
                } else {
                    strings::TYPE_FOLDER
                }
                .to_owned(),
                details: [Detail::text(label, contains)]
                    .into_iter()
                    .chain(files_size(totals))
                    .chain([place])
                    .collect(),
            }
        }
    }
}

/// One item: its own name in full (with its extension, whatever the list shows, so a file's real
/// type can always be checked here), type, size, dates, attributes and folder.
fn describe_item(entry: &Entry, cloud: Option<CloudStatus>, place: Detail) -> Description {
    let link = entry.kind == EntryKind::Link;
    let picture = if entry.opens_as_folder() {
        Picture::Folder { link }
    } else {
        Picture::File {
            extension: entry.extension().to_uppercase(),
            link,
        }
    };
    let mut details = Vec::new();
    if entry.kind == EntryKind::File {
        details.push(Detail::mono(
            strings::DETAIL_SIZE,
            format::size_exact(entry.size),
        ));
    }
    if let Some(when) = full_date(entry.modified) {
        details.push(Detail::text(strings::DETAIL_MODIFIED, when));
    }
    if let Some(when) = full_date(entry.created) {
        details.push(Detail::text(strings::DETAIL_CREATED, when));
    }
    if let Some(names) = attribute_names(entry.attributes) {
        details.push(Detail::text(strings::DETAIL_ATTRIBUTES, names));
    }
    if let Some(status) = cloud {
        let said = strings::cloud::status(status, entry.kind == EntryKind::Dir).to_owned();
        details.push(Detail::text(strings::cloud::DETAIL, said));
    }
    details.push(place);
    Description {
        picture,
        title: entry.name.clone(),
        kind: columns::type_label(entry),
        details,
    }
}

/// Adds what the preview found to the details, before the last one (the location): a coloured
/// file's language, or what's in a selected folder.
fn add_found_details(details: &mut Vec<Detail>, found: &Found) {
    let at = details.len().saturating_sub(1);
    let mut extra = Vec::new();
    if let Some(language) = found.language {
        extra.push(Detail::text(
            strings::preview::DETAIL_LANGUAGE,
            language.to_owned(),
        ));
    }
    match &found.folder {
        None => {}
        Some(FolderState::Counting) => extra.push(Detail::text(
            strings::DETAIL_CONTAINS,
            strings::preview::COUNTING.to_owned(),
        )),
        Some(FolderState::Failed(why)) => {
            extra.push(Detail::text(strings::DETAIL_CONTAINS, why.clone()));
        }
        Some(FolderState::Counted(summary)) => {
            let contains = if summary.more {
                strings::preview::at_least_items(summary.folders + summary.files)
            } else {
                strings::folders_and_files(summary.folders as usize, summary.files as usize)
            };
            extra.push(Detail::text(strings::DETAIL_CONTAINS, contains));
            if summary.files > 0 {
                extra.push(Detail::mono(
                    strings::DETAIL_FILES_SIZE,
                    format::size_exact(summary.file_bytes),
                ));
            }
        }
    }
    details.splice(at..at, extra);
}

/// "Size of files", when there are files to add up.
fn files_size(totals: Totals) -> Option<Detail> {
    (totals.files > 0).then(|| {
        Detail::mono(
            strings::DETAIL_FILES_SIZE,
            format::size_exact(totals.file_bytes),
        )
    })
}

/// A date in full, in local time ("12 Mar 2026, 14:32").
pub(super) fn full_date(when: Option<SystemTime>) -> Option<String> {
    shile_platform::time::local_time(when?).map(format::full_date)
}

/// The attributes worth mentioning, as in Explorer's Properties ("Read-only, Hidden").
fn attribute_names(a: Attributes) -> Option<String> {
    let names: Vec<&str> = [
        (a.readonly, strings::ATTRIBUTE_READ_ONLY),
        (a.hidden, strings::ATTRIBUTE_HIDDEN),
        (a.system, strings::ATTRIBUTE_SYSTEM),
    ]
    .into_iter()
    .filter_map(|(set, name)| set.then_some(name))
    .collect();
    (!names.is_empty()).then(|| names.join(", "))
}

/// The box at the top with the big icon (or a count), and a note under it if there is one.
fn picture_box(picture: Picture, note: Option<String>, c: &Colors) -> impl IntoElement + use<> {
    let size = metrics::PREVIEW_ICON_SIZE;
    let content: AnyElement = match picture {
        Picture::Folder { link } => BigIcon::new(BigIconKind::Folder, size)
            .link(link)
            .into_any_element(),
        Picture::File { extension, link } => BigIcon::new(BigIconKind::File(extension), size)
            .link(link)
            .into_any_element(),
        Picture::Count(count) => div()
            .font_family(fonts::MONO_FAMILY)
            .text_size(dp(28.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c.muted)
            .child(count)
            .into_any_element(),
    };
    v_flex()
        .flex_none()
        .w_full()
        .h(metrics::PREVIEW_BOX_HEIGHT)
        .justify_center()
        .items_center()
        .gap(dp(10.))
        .px(dp(14.))
        .rounded(metrics::PREVIEW_BOX_RADIUS)
        .bg(c.panel)
        .child(content)
        .when_some(note, |this, note| {
            this.child(
                div()
                    .text_size(dp(12.))
                    .text_color(c.muted)
                    .text_center()
                    .child(note),
            )
        })
}

/// One "label   value" line.
fn detail_row(detail: Detail, c: &Colors) -> impl IntoElement + use<> {
    let value_size: gpui::Rems = if detail.mono {
        metrics::TEXT_MONO
    } else {
        metrics::TEXT_BASE
    };
    h_flex()
        .items_start()
        .gap(dp(10.))
        .child(
            div()
                .flex_none()
                .w(metrics::PREVIEW_LABEL_WIDTH)
                .text_size(dp(12.))
                .text_color(c.muted)
                .child(detail.label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(value_size)
                .text_color(c.text)
                .when(detail.mono, |this| this.font_family(fonts::MONO_FAMILY))
                .child(detail.value),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_are_named_in_order() {
        assert_eq!(attribute_names(Attributes::default()), None);
        let all = Attributes {
            hidden: true,
            system: true,
            readonly: true,
            ..Attributes::default()
        };
        assert_eq!(
            attribute_names(all).as_deref(),
            Some("Read-only, Hidden, System")
        );
    }

    #[test]
    fn folder_and_file_counts_read_naturally() {
        assert_eq!(strings::folders_and_files(0, 0), "Nothing");
        assert_eq!(strings::folders_and_files(1, 0), "1 folder");
        assert_eq!(strings::folders_and_files(0, 1), "1 file");
        assert_eq!(
            strings::folders_and_files(3, 1200),
            "3 folders, 1,200 files"
        );
    }

    #[test]
    fn one_item_lists_its_details() {
        let entry = Entry::file("report.pdf", 4_300);
        let place = Detail::mono(strings::DETAIL_LOCATION, "C:\\Docs".to_owned());
        let d = describe_item(&entry, None, place);
        assert_eq!(d.title, "report.pdf");
        assert_eq!(d.kind, "PDF file");
        let labels: Vec<_> = d.details.iter().map(|d| d.label).collect();
        assert_eq!(labels, [strings::DETAIL_SIZE, strings::DETAIL_LOCATION]);
        assert_eq!(d.details[0].value, "4.2 KB (4,300 bytes)");
    }

    #[test]
    fn folders_have_no_size_row() {
        let place = Detail::mono(strings::DETAIL_LOCATION, "C:\\".to_owned());
        let d = describe_item(&Entry::dir("Photos"), None, place);
        assert!(matches!(d.picture, Picture::Folder { link: false }));
        assert!(d.details.iter().all(|d| d.label != strings::DETAIL_SIZE));
    }
}
