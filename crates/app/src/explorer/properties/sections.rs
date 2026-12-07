//! The parts of the Properties card (DESIGN.md "Properties"): the item's name beside its icon,
//! the "downloaded from the internet" box with Unblock, the rows of facts, the Read-only / Hidden
//! ticks, and the right-hand column (where a folder's space goes, or a file's fingerprint).
//! Drawing only: what's in them comes from [`super::gather`]; what the buttons and ticks do, from
//! [`super::changes`].

use std::time::SystemTime;

use gpui::{
    AnyElement, App, Context, Div, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, div,
    prelude::FluentBuilder as _, relative,
};
use gpui_component::button::Button;
use gpui_component::checkbox::Checkbox;
use gpui_component::{Disableable as _, h_flex, v_flex};
use shile_core::cloud;
use shile_core::file_ops::Mark;
use shile_core::properties::space::{self, RowKind};
use shile_core::{Attributes, Entry, EntryKind, format};
use shile_ui::components::{BigIcon, BigIconKind, IconButton, section_heading};
use shile_ui::{ActiveColors as _, Colors, fonts, icons::Icon, metrics};

use super::PropertiesCard;
use super::gather::{Fingerprint, Gathered, Space};
use crate::explorer::columns;
use crate::strings::properties as text;

/// The longest location shown in full; longer ones lose folders from the middle (one line).
const LOCATION_LENGTH: usize = 40;

/// One fact: its label and value (`mono`: a number, set in the monospaced font).
pub(super) struct Fact {
    label: &'static str,
    value: String,
    mono: bool,
}

impl Fact {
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

/// The item's icon, name and type.
pub(super) fn item_header(gathered: &Gathered, c: &Colors) -> impl IntoElement + use<> {
    let entry = gathered.entry();
    let name = entry.map_or_else(|| shown_name(&gathered.path), |entry| entry.name.clone());
    let kind_line = match &gathered.entry {
        Some(Ok(entry)) => columns::type_label(entry),
        Some(Err(why)) => text::couldnt_read(why),
        None => text::READING.to_owned(),
    };
    let icon = match entry {
        Some(entry) if !entry.opens_as_folder() => {
            BigIconKind::File(entry.extension().to_uppercase())
        }
        _ => BigIconKind::Folder,
    };
    let link = entry.is_some_and(|e| e.kind == EntryKind::Link);
    h_flex()
        .gap(metrics::DIALOG_ICON_GAP)
        .child(BigIcon::new(icon, metrics::PROPERTIES_ICON_SIZE).link(link))
        .child(
            v_flex()
                .min_w_0()
                .child(
                    div()
                        .text_ellipsis()
                        .text_size(metrics::TEXT_PREVIEW_TITLE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name),
                )
                .child(
                    div()
                        .text_size(metrics::TEXT_SMALL)
                        .text_color(c.muted)
                        .child(kind_line),
                ),
        )
}

/// The name of the item at `path` before its entry is read (a drive shows its path).
fn shown_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The facts about where the item is and how big it is.
pub(super) fn general_facts(gathered: &Gathered) -> Vec<Fact> {
    let mut facts = Vec::new();
    if let Some(parent) = gathered.path.parent() {
        let shown = format::short_path(&parent.display().to_string(), LOCATION_LENGTH);
        facts.push(Fact::text(text::LOCATION, shown));
    }
    let Some(entry) = gathered.entry() else {
        return facts;
    };
    if entry.kind == EntryKind::Dir {
        let (size, contains) = match &gathered.space {
            Space::NotAsked => (text::READING.to_owned(), text::COUNTING.to_owned()),
            Space::Counting(tally) => (
                text::size_so_far(tally.total.bytes),
                text::COUNTING.to_owned(),
            ),
            Space::Done(tally) => (
                text::folder_size(tally.total.bytes, tally.total.unreadable > 0),
                text::contains(tally.total.files, tally.total.folders),
            ),
            Space::Failed(why) => (text::couldnt_read(why), String::new()),
        };
        facts.push(Fact::mono(text::SIZE, size));
        if !contains.is_empty() {
            facts.push(Fact::text(text::CONTAINS, contains));
        }
    } else {
        facts.push(Fact::mono(text::SIZE, format::size_exact(entry.size)));
        if entry.kind == EntryKind::File {
            let on_disk = gathered
                .facts
                .map(|facts| facts.on_disk.map_or_else(String::new, format::size_exact))
                .unwrap_or_else(|| text::READING.to_owned());
            if !on_disk.is_empty() {
                facts.push(Fact::mono(text::SIZE_ON_DISK, on_disk));
            }
        }
    }
    let folder = entry.kind == EntryKind::Dir;
    let measured = match &gathered.space {
        Space::Done(tally) => Some(tally.total.into()),
        _ => None,
    };
    if let Some(status) = cloud::shown(entry.attributes.cloud, folder, measured) {
        let said = crate::strings::cloud::status(status, folder);
        facts.push(Fact::text(crate::strings::cloud::DETAIL, said.to_owned()));
    }
    facts
}

/// The item's dates (those Windows keeps for it).
pub(super) fn date_facts(gathered: &Gathered) -> Vec<Fact> {
    let Some(entry) = gathered.entry() else {
        return Vec::new();
    };
    let accessed = gathered.facts.and_then(|facts| facts.accessed);
    [
        (text::CREATED, entry.created),
        (text::MODIFIED, entry.modified),
        (text::OPENED, accessed),
    ]
    .into_iter()
    .filter_map(|(label, when)| Some(Fact::text(label, full_date(when)?)))
    .collect()
}

/// The box under a downloaded file's name, with Unblock (DESIGN.md "Properties", task 6b); once
/// this card has unblocked it, the line saying Ctrl+Z blocks it again. `None` otherwise.
pub(super) fn download_note(
    gathered: &Gathered,
    unblocked_here: bool,
    changing: bool,
    cx: &mut Context<PropertiesCard>,
) -> Option<AnyElement> {
    let c = *cx.colors();
    let downloaded = gathered.facts.is_some_and(|facts| facts.downloaded);
    if downloaded {
        let unblock = Button::new("unblock")
            .label(text::UNBLOCK)
            .outline()
            .h(metrics::PROPERTIES_SMALL_BUTTON_HEIGHT)
            .tooltip(text::UNBLOCK_TIP)
            .disabled(changing)
            .on_click(cx.listener(|card, _, window, cx| card.unblock(window, cx)));
        let note = h_flex()
            .items_start()
            .mt(metrics::PROPERTIES_NOTE_MARGIN_TOP)
            .px(metrics::PROPERTIES_NOTE_PADDING_X)
            .py(metrics::PROPERTIES_NOTE_PADDING_Y)
            .gap(metrics::PROPERTIES_NOTE_GAP)
            .bg(c.surface)
            .border_1()
            .border_color(c.border)
            .rounded(metrics::PREVIEW_BOX_RADIUS)
            .child(Icon::Downloaded.render(metrics::ICON_SIZE, c.muted))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(metrics::PROPERTIES_NOTE_INNER_GAP)
                    .child(div().text_size(metrics::TEXT_SMALL).child(text::DOWNLOADED))
                    .child(h_flex().child(unblock)),
            );
        return Some(note.into_any_element());
    }
    unblocked_here.then(|| {
        h_flex()
            .mt(metrics::PROPERTIES_NOTE_MARGIN_TOP)
            .gap(metrics::DIALOG_GAP)
            .text_size(metrics::TEXT_SMALL)
            .text_color(c.muted)
            .child(Icon::Check.render(metrics::PROPERTIES_TICK_ICON_SIZE, c.accent))
            .child(text::UNBLOCKED)
            .into_any_element()
    })
}

/// The Attributes row: Read-only (files only) and Hidden as ticks the user can change, then the
/// other attributes named ("Archive"). A drive's own marks are only named, never ticks.
pub(super) fn attribute_row(
    entry: &Entry,
    gathered: &Gathered,
    changing: bool,
    cx: &mut Context<PropertiesCard>,
) -> AnyElement {
    let c = *cx.colors();
    let a = entry.attributes;
    let a_drive = gathered.path.parent().is_none();
    let read_only_tick = entry.kind == EntryKind::File && !a_drive;
    let tick =
        |id: &'static str, label: &'static str, mark: Mark, on: bool, cx: &mut Context<_>| {
            Checkbox::new(id)
                .label(label)
                .checked(on)
                .disabled(changing)
                .on_click(
                    cx.listener(move |card: &mut PropertiesCard, now: &bool, window, cx| {
                        card.set_mark(mark, *now, window, cx);
                    }),
                )
        };
    let others = attribute_names(Attributes {
        readonly: a.readonly && !read_only_tick,
        hidden: a.hidden && a_drive,
        ..a
    });
    let others = (!others.is_empty() || a_drive).then(|| {
        if others.is_empty() {
            text::NO_ATTRIBUTES.to_owned()
        } else {
            others
        }
    });
    h_flex()
        .min_h(metrics::PROPERTIES_TICK_ROW_HEIGHT)
        .gap(metrics::DIALOG_GAP)
        .child(
            div()
                .flex_none()
                .w(metrics::PROPERTIES_LABEL_WIDTH)
                .text_size(metrics::TEXT_SMALL)
                .text_color(c.muted)
                .child(text::ATTRIBUTES),
        )
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .flex_wrap()
                .gap(metrics::PROPERTIES_TICK_GAP)
                .when(read_only_tick, |this| {
                    this.child(tick(
                        "read-only",
                        text::READ_ONLY,
                        Mark::ReadOnly,
                        a.readonly,
                        cx,
                    ))
                })
                .when(!a_drive, |this| {
                    this.child(tick("hidden", text::HIDDEN, Mark::Hidden, a.hidden, cx))
                })
                .when_some(others, |this, others| {
                    this.child(
                        div()
                            .text_size(metrics::TEXT_SMALL)
                            .text_color(if a_drive { c.text } else { c.faint })
                            .child(others),
                    )
                }),
        )
        .into_any_element()
}

/// The attributes set in `a`, named in Explorer's order ("" when none).
fn attribute_names(a: Attributes) -> String {
    let names: Vec<&str> = [
        (a.readonly, text::READ_ONLY),
        (a.hidden, text::HIDDEN),
        (a.system, text::SYSTEM),
        (a.archive, text::ARCHIVE),
        (a.compressed, text::COMPRESSED),
        (a.encrypted, text::ENCRYPTED),
    ]
    .into_iter()
    .filter_map(|(set, name)| set.then_some(name))
    .collect();
    names.join(", ")
}

/// A date in full, in local time.
fn full_date(when: Option<SystemTime>) -> Option<String> {
    shile_platform::time::local_time(when?).map(format::full_date)
}

/// A group of facts, one row each.
pub(super) fn fact_rows(facts: Vec<Fact>, c: &Colors) -> impl IntoElement + use<> {
    v_flex().children(facts.into_iter().map(|fact| {
        h_flex()
            .items_start()
            .py(metrics::PROPERTIES_ROW_PADDING_Y)
            .gap(metrics::DIALOG_GAP)
            .child(
                div()
                    .flex_none()
                    .w(metrics::PROPERTIES_LABEL_WIDTH)
                    .text_size(metrics::TEXT_SMALL)
                    .text_color(c.muted)
                    .child(fact.label),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(c.text)
                    .when(fact.mono, |this| {
                        this.font_family(fonts::MONO_FAMILY)
                            .text_size(metrics::TEXT_MONO)
                    })
                    .child(fact.value),
            )
    }))
}

/// The line between groups of facts.
pub(super) fn divider(c: &Colors) -> impl IntoElement + use<> {
    div()
        .my(metrics::PROPERTIES_DIVIDER_GAP)
        .h(gpui::px(1.))
        .bg(c.border)
}

/// The right-hand column's heading.
fn column_heading(title: &str, c: &Colors) -> Div {
    section_heading(title, c).mb(metrics::DIALOG_GAP)
}

/// A small note in the right-hand column.
fn note(words: impl Into<SharedString>, c: &Colors) -> Div {
    div()
        .mt(metrics::DIALOG_GAP)
        .text_size(metrics::TEXT_SMALL)
        .text_color(c.faint)
        .child(words.into())
}

/// Where a folder's space goes: the biggest folders inside (a click opens one), the rest grouped.
pub(super) fn space_column(
    space: &Space,
    cx: &mut Context<PropertiesCard>,
) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let (tally, done) = match space {
        Space::Counting(tally) => (Some(tally), false),
        Space::Done(tally) => (Some(tally), true),
        Space::NotAsked | Space::Failed(_) => (None, false),
    };
    let rows = tally.map_or_else(Vec::new, |t| space::rows(t, metrics::PROPERTIES_SPACE_ROWS));
    let empty = done && rows.is_empty();
    let unreadable = tally.is_some_and(|t| t.total.unreadable > 0);
    let status = match (space, tally) {
        (Space::Failed(why), _) => Some(text::couldnt_read(why)),
        (_, Some(t)) if !done && t.waiting > 0 => Some(text::space_waiting(t.waiting)),
        (_, None) if !done => Some(text::COUNTING.to_owned()),
        _ => None,
    };
    let has_folders = rows
        .iter()
        .any(|row| matches!(row.kind, RowKind::Folder { .. }));
    v_flex()
        .child(column_heading(text::SPACE_HEADING, &c))
        .children(rows.into_iter().enumerate().map(|(i, row)| {
            let label = match &row.kind {
                RowKind::Folder { name, .. } => name.clone(),
                RowKind::OtherFolders(n) => text::other_folders(*n),
                RowKind::Loose(n) => text::loose_files(*n),
            };
            let opens = match row.kind {
                RowKind::Folder { name, .. } => Some(name),
                _ => None,
            };
            let line = v_flex()
                .id(("space-row", i))
                .w_full()
                .py(metrics::PROPERTIES_SPACE_ROW_GAP / 2.)
                .gap(metrics::DIALOG_LIST_PADDING_Y)
                .rounded(metrics::RADIUS)
                .child(
                    h_flex()
                        .gap(metrics::DIALOG_GAP)
                        .child(div().flex_1().min_w_0().text_ellipsis().child(label))
                        .child(
                            div()
                                .flex_none()
                                .font_family(fonts::MONO_FAMILY)
                                .text_size(metrics::TEXT_MONO)
                                .text_color(c.muted)
                                .child(format::size(row.bytes)),
                        ),
                )
                .child(share_bar(row.share, &c));
            match opens {
                Some(name) => line
                    .cursor_pointer()
                    .hover(|this| this.bg(c.hover))
                    .on_click(cx.listener(move |card, _, window, cx| {
                        card.open_inside(&name, window, cx);
                    }))
                    .into_any_element(),
                None => line.into_any_element(),
            }
        }))
        .when(empty, |this| this.child(note(text::SPACE_EMPTY, &c)))
        .when_some(status, |this, status| this.child(note(status, &c)))
        .when(unreadable, |this| {
            this.child(note(text::SPACE_UNREADABLE, &c))
        })
        .when(done && has_folders, |this| {
            this.child(note(text::SPACE_HINT, &c))
        })
}

/// A row's share of the folder, as a thin bar.
fn share_bar(share: f32, c: &Colors) -> impl IntoElement + use<> {
    div()
        .h(metrics::USAGE_BAR_HEIGHT)
        .w_full()
        .rounded(metrics::USAGE_BAR_HEIGHT / 2.)
        .bg(c.track)
        .child(
            div()
                .h_full()
                .w(relative(share.clamp(0.02, 1.)))
                .rounded(metrics::USAGE_BAR_HEIGHT / 2.)
                .bg(c.accent),
        )
}

/// A file's fingerprint: the button that works it out, how far it's got, or the result.
pub(super) fn fingerprint_column(
    fingerprint: &Fingerprint,
    cx: &mut Context<PropertiesCard>,
) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let work_it_out = |cx: &mut Context<PropertiesCard>| {
        h_flex().child(
            Button::new("work-out-fingerprint")
                .label(text::WORK_IT_OUT)
                .outline()
                .h(metrics::PROPERTIES_SMALL_BUTTON_HEIGHT)
                .on_click(cx.listener(|card, _, _, cx| card.work_out_fingerprint(cx))),
        )
    };
    let body = match fingerprint {
        Fingerprint::NotAsked => work_it_out(cx).into_any_element(),
        Fingerprint::Working { done, total } => div()
            .text_color(c.muted)
            .child(text::working(*done, *total))
            .into_any_element(),
        Fingerprint::Done(digest) => {
            let copied = digest.clone();
            h_flex()
                .items_start()
                .gap(metrics::DIALOG_GAP)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(fonts::MONO_FAMILY)
                        .text_size(metrics::TEXT_MONO_SMALL)
                        .text_color(c.text)
                        .child(digest.clone()),
                )
                .child(
                    IconButton::new("copy-fingerprint", Icon::Copy, text::COPY_FINGERPRINT)
                        .on_click(move |_, window, cx| copy(copied.clone(), window, cx)),
                )
                .into_any_element()
        }
        Fingerprint::NotHere => v_flex()
            .child(div().text_color(c.muted).child(text::FINGERPRINT_NOT_HERE))
            .child(div().mt(metrics::DIALOG_GAP).child(work_it_out(cx)))
            .into_any_element(),
        Fingerprint::Failed(why) => v_flex()
            .child(
                div()
                    .text_color(c.muted)
                    .child(text::fingerprint_failed(why)),
            )
            .child(div().mt(metrics::DIALOG_GAP).child(work_it_out(cx)))
            .into_any_element(),
    };
    v_flex()
        .child(column_heading(text::FINGERPRINT_HEADING, &c))
        .child(
            div()
                .mb(metrics::DIALOG_SECTION_GAP)
                .text_size(metrics::TEXT_SMALL)
                .text_color(c.muted)
                .child(text::FINGERPRINT_EXPLAINED),
        )
        .child(
            div()
                .mb(metrics::DIALOG_LIST_PADDING_Y)
                .text_size(metrics::TEXT_SMALL)
                .text_color(c.muted)
                .child(text::FINGERPRINT_LABEL),
        )
        .child(body)
}

/// Puts the fingerprint on the clipboard.
fn copy(digest: String, window: &mut gpui::Window, cx: &mut App) {
    let done = crate::file_ops::notices::Notice::info(text::FINGERPRINT_COPIED.to_owned());
    crate::clipboard::put_text(digest, done, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_are_named_in_explorers_order() {
        assert_eq!(attribute_names(Attributes::default()), "");
        let a = Attributes {
            readonly: true,
            archive: true,
            hidden: true,
            ..Attributes::default()
        };
        assert_eq!(attribute_names(a), "Read-only, Hidden, Archive");
    }
}
