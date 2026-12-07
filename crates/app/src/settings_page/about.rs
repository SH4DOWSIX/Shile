//! The settings page's About category (Phase 7 task 7): Shile's version, and looking for, downloading
//! and installing a newer one, over the list of what changed. What happens is [`crate::updates`]'s; this shows where it is, with the
//! buttons for the next step.

use gpui::{App, FontWeight, IntoElement, ParentElement as _, Styled as _, Window, div};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, h_flex, v_flex};
use shile_core::update::Version;
use shile_core::whats_new::Line;
use shile_ui::{ActiveColors as _, metrics};

use super::controls::button;
use super::item::{Group, Item};
use crate::strings::updates as text;
use crate::updates::{self, State};

/// The category's cards.
pub fn groups(_: &Window, cx: &App) -> Vec<Group> {
    let version = Item::new(text::title())
        .about(line(&updates::state(cx), updates::must_wait(cx)))
        .keywords(&text::KEYWORDS)
        .control(|_, cx| {
            h_flex()
                .gap_2()
                .children(buttons(&updates::state(cx), updates::must_wait(cx)))
        });
    let mut groups = vec![Group::new(text::GROUP, vec![version])];
    if let Some((version, lines)) = updates::changes(cx).filter(|(_, lines)| !lines.is_empty()) {
        let changes = Item::new(text::WHATS_CHANGED)
            .keywords(&text::CHANGES_KEYWORDS)
            .name(move |_, cx| changes(&lines, cx));
        groups.push(Group::new(text::whats_new_in(version), vec![changes]));
    }
    groups
}

/// A version's list of changes.
fn changes(lines: &[Line], cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let lines: Vec<_> = lines
        .iter()
        .map(|line| match line {
            Line::Heading(words) => div()
                .pt(metrics::SETTINGS_ROW_INNER_GAP)
                .font_weight(FontWeight::MEDIUM)
                .text_color(c.text)
                .child(words.clone()),
            Line::Text(words) => div().text_color(c.text).child(words.clone()),
            Line::Point(words) => h_flex()
                .items_start()
                .gap_2()
                .text_color(c.muted)
                .child(div().flex_none().child("•"))
                .child(div().flex_1().min_w_0().child(words.clone())),
        })
        .collect();
    v_flex()
        .w_full()
        .min_w_0()
        .gap(metrics::SETTINGS_KEY_GAP)
        .children(lines)
}

/// What the row says.
fn line(state: &State, must_wait: bool) -> String {
    match state {
        State::Idle => text::IDLE.to_owned(),
        State::Checking => text::CHECKING.to_owned(),
        State::Newest => text::NEWEST.to_owned(),
        State::OnPage(version) => text::on_page(*version),
        State::Found(update) => text::found(update.version, update.size()),
        State::Downloading(_, progress) if progress.is_stopping() => text::STOPPING.to_owned(),
        State::Downloading(update, progress) => {
            text::downloading(update.version, progress.done(), update.size())
        }
        State::Ready(_) if must_wait => text::MUST_WAIT.to_owned(),
        State::Ready(update) => text::ready(update.version),
        State::Installing => text::INSTALLING.to_owned(),
        State::Failed(why) => why.clone(),
    }
}

/// The next steps.
fn buttons(state: &State, must_wait: bool) -> Vec<Button> {
    let check = |label| button("update-check", label, |_, cx| updates::check(cx));
    match state {
        State::Idle | State::Newest => vec![check(text::CHECK)],
        State::Checking => vec![check(text::CHECK).disabled(true)],
        State::Failed(_) => vec![check(text::TRY_AGAIN)],
        State::OnPage(version) => vec![page(text::OPEN_PAGE, *version).primary()],
        State::Found(update) => vec![
            page(text::ON_GITHUB, update.version),
            button("update-download", text::DOWNLOAD, |_, cx| {
                updates::download(cx);
            })
            .primary(),
        ],
        State::Downloading(_, progress) => vec![
            button("update-cancel", text::CANCEL, |_, cx| {
                updates::stop_download(cx);
            })
            .disabled(progress.is_stopping()),
        ],
        State::Ready(_) => vec![
            button("update-install", text::INSTALL, |_, cx| {
                updates::install(cx)
            })
            .primary()
            .disabled(must_wait),
        ],
        State::Installing => Vec::new(),
    }
}

fn page(label: &'static str, version: Version) -> Button {
    button("update-page", label, move |_, cx| {
        updates::open_page(version, cx);
    })
}
