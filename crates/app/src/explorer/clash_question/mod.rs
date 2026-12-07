//! The "name already exists" question (Phase 3 task 7; design C2, DESIGN.md "Dialogs"): asked
//! when items being copied or moved meet names already taken where they're going.
//!
//! Every clash is listed at once: its name, the item already there and the one coming in (size or
//! "Folder", date, a "Newer" tag), a note where it helps ("most likely the same file"), and a
//! switch per row: **Replace** (the old one goes to the Recycle Bin), **Keep both** (the new one
//! gets a free name) or **Skip**; a folder meeting a folder offers **Merge** instead of Replace.
//! "For all" sets every row at once. Rows start on a safe answer ([`choices::starting_choice`]:
//! never Replace), and the go-ahead button has the focus, so Enter loses nothing. Enter presses
//! the focused button; on a choice it does nothing (Space or a click picks it).
//!
//! The question only asks: it answers with the plan, its clashes answered ([`ask`]), or with
//! nothing when cancelled (Cancel, Escape, a click outside, the window closing). Merges are opened
//! up afterwards by `crate::file_ops`, which asks again about any clash inside them.

pub mod choices;

use std::path::PathBuf;

use futures::channel::oneshot;
use gpui::{
    AnyElement, App, AppContext as _, Context, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{WindowExt as _, h_flex, v_flex};
use shile_core::file_ops::{Choice, Plan, paths};
use shile_core::{Entry, EntryKind, format};
use shile_ui::components::{FileIcon, Segmented};
use shile_ui::{ActiveColors as _, Colors, fonts, metrics};

use super::columns::{Now, time_label};
use crate::strings::clashes as text;
use choices::{Newer, Note};

/// Where the answer goes: the plan with its clashes answered, or `None` to cancel.
pub type Answer = oneshot::Sender<Option<Plan>>;

/// Shows the question about `plan`'s clashes in `window`; `answer` hears how it ends. `wrong`: items
/// already there that are copies found not to match their originals.
pub fn ask(plan: Plan, wrong: &[PathBuf], answer: Answer, window: &mut Window, cx: &mut App) {
    let question = cx.new(|cx| ClashQuestion::new(plan, wrong, answer, cx));
    let go = question.read(cx).go_focus.clone();
    let closing = question.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        let (closing, confirming) = (closing.clone(), closing.clone());
        dialog
            // Solid: see `delete_question`.
            .bg(cx.colors().panel)
            .w(metrics::to_px(metrics::DIALOG_WIDE_WIDTH, window))
            .p(metrics::DIALOG_PADDING)
            .close_button(false)
            // Enter: the dialog's own "OK". It presses the focused button: goes ahead from the
            // go-ahead button, cancels from Cancel, and does nothing on a choice (Space or a
            // click picks those), so it never goes ahead with an answer the user was changing.
            .on_ok(move |_, window, cx| {
                confirming.update(cx, |q, _| {
                    if q.go_focus.is_focused(window) {
                        let plan = q.answered();
                        q.reply(Some(plan));
                        true
                    } else if q.cancel_focus.is_focused(window) {
                        q.reply(None);
                        true
                    } else {
                        false
                    }
                })
            })
            // Escape or a click outside: cancelled (whatever wasn't answered already).
            .on_close(move |_, _, cx| closing.update(cx, |q, _| q.reply(None)))
            .child(question.clone())
    });
    // After the dialog has taken the focus for itself: Enter goes ahead with the safe answers.
    window.defer(cx, move |window, cx| go.focus(window, cx));
}

/// The question's contents.
pub struct ClashQuestion {
    plan: Plan,
    /// The clashing steps' indexes in the plan, in its order.
    rows: Vec<usize>,
    /// Where each row's clash is, when they're in several folders.
    places: Vec<Option<String>>,
    /// Whether each row's item already there is a copy known not to match.
    wrong: Vec<bool>,
    /// Each row's answer so far.
    chosen: Vec<Choice>,
    answer: Option<Answer>,
    go_focus: FocusHandle,
    cancel_focus: FocusHandle,
    now: Now,
}

impl Drop for ClashQuestion {
    fn drop(&mut self) {
        // Closed without an answer (the window went): cancelled.
        self.reply(None);
    }
}

impl ClashQuestion {
    fn new(plan: Plan, wrong: &[PathBuf], answer: Answer, cx: &mut Context<Self>) -> Self {
        let rows: Vec<usize> = plan.clashes().map(|(i, _)| i).collect();
        let places = choices::places(&plan, &rows);
        let wrong: Vec<bool> = rows
            .iter()
            .map(|&i| {
                let target = plan.steps[i].action.target();
                target.is_some_and(|t| wrong.iter().any(|w| paths::same(w, t)))
            })
            .collect();
        let chosen = rows
            .iter()
            .zip(&wrong)
            .map(|(&i, &wrong)| choices::starting_choice(&plan.steps[i], wrong))
            .collect();
        Self {
            plan,
            rows,
            places,
            wrong,
            chosen,
            answer: Some(answer),
            go_focus: cx.focus_handle(),
            cancel_focus: cx.focus_handle(),
            now: Now::take(),
        }
    }

    /// Sends the answer, once.
    fn reply(&mut self, plan: Option<Plan>) {
        if let Some(answer) = self.answer.take() {
            // Nobody waiting any more (the operation's view closed): nothing to do.
            if answer.send(plan).is_err() {}
        }
    }

    /// The plan with the answers chosen so far.
    fn answered(&self) -> Plan {
        choices::answered(self.plan.clone(), &self.rows, &self.chosen)
    }

    /// Goes ahead with the answers chosen (`true`) or cancels, and closes the question.
    fn finish(&mut self, go: bool, window: &mut Window, cx: &mut Context<Self>) {
        let plan = go.then(|| self.answered());
        self.reply(plan);
        window.close_dialog(cx);
    }

    /// Sets every row to the choice in `column` ("For all").
    fn choose_all(&mut self, column: usize, cx: &mut Context<Self>) {
        for (n, &row) in self.rows.iter().enumerate() {
            self.chosen[n] = choices::options(&self.plan.steps[row])[column];
        }
        cx.notify();
    }

    /// The column every row is on, if they all agree ("For all" shows it).
    fn shared_column(&self) -> Option<usize> {
        let mut columns = self
            .rows
            .iter()
            .zip(&self.chosen)
            .map(|(&row, &choice)| choices::column_of(&self.plan.steps[row], choice));
        let first = columns.next()??;
        columns.all(|c| c == Some(first)).then_some(first)
    }

    fn row(&self, n: usize, c: &Colors, cx: &mut Context<Self>) -> AnyElement {
        let step = &self.plan.steps[self.rows[n]];
        let newer = choices::newer(step);
        let name = step
            .incoming
            .as_ref()
            .map(|e| e.name.clone())
            .unwrap_or_default();
        let icon = step.incoming.as_ref().map(|e| {
            if e.opens_as_folder() {
                FileIcon::folder()
            } else {
                FileIcon::file(e.extension())
            }
            .link(e.kind == EntryKind::Link)
        });
        let labels = choices::options(step).map(choice_label);
        let picked = choices::column_of(step, self.chosen[n]);
        let switch = Segmented::new(format!("clash-{n}"), labels)
            .picked(picked)
            .on_pick(cx.listener(move |q, column: &usize, _, cx| {
                let row = q.rows[n];
                q.chosen[n] = choices::options(&q.plan.steps[row])[*column];
                cx.notify();
            }));
        let note = choices::note(step, self.wrong[n]).map(|note| {
            div()
                .pl(metrics::CLASH_NOTE_INSET)
                .pb(metrics::DIALOG_LIST_PADDING_Y)
                .text_size(metrics::TEXT_SMALL)
                .text_color(c.muted)
                .child(match note {
                    Note::ExistingIsNewer => text::EXISTING_IS_NEWER,
                    Note::LooksTheSame => text::LOOKS_THE_SAME,
                    Note::KnownWrong => text::KNOWN_WRONG,
                })
        });
        v_flex()
            .border_t_1()
            .border_color(c.border)
            .child(
                h_flex()
                    .min_h(metrics::CLASH_ROW_HEIGHT)
                    .px(metrics::DIALOG_LIST_PADDING_X)
                    .gap(metrics::DIALOG_LIST_PADDING_X)
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(metrics::DIALOG_LIST_PADDING_X)
                            .children(icon)
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .child(div().text_ellipsis().child(name))
                                    .children(self.places[n].clone().map(|place| {
                                        div()
                                            .text_ellipsis()
                                            .text_size(metrics::TEXT_SMALL)
                                            .text_color(c.muted)
                                            .child(place)
                                    })),
                            ),
                    )
                    .child(self.side(step.existing.as_ref(), newer == Newer::Existing, true, c))
                    .child(self.side(step.incoming.as_ref(), newer == Newer::Incoming, false, c))
                    .child(
                        h_flex()
                            .w(metrics::CLASH_CHOICE_WIDTH)
                            .flex_none()
                            .justify_end()
                            .child(switch),
                    ),
            )
            .children(note)
            .into_any_element()
    }

    /// One item's details: its size (or "Folder") with a "Newer" tag, over its date.
    fn side(&self, entry: Option<&Entry>, newer: bool, existing: bool, c: &Colors) -> AnyElement {
        let Some(entry) = entry else {
            return div().w(metrics::CLASH_SIDE_WIDTH).into_any_element();
        };
        let size = if entry.kind == EntryKind::File {
            div()
                .font_family(fonts::MONO_FAMILY)
                .text_size(metrics::TEXT_MONO)
                .child(format::size(entry.size))
        } else {
            div().child(text::FOLDER)
        };
        let date = entry
            .modified
            .map(|m| time_label(m, self.now))
            .unwrap_or_default();
        v_flex()
            .w(metrics::CLASH_SIDE_WIDTH)
            .flex_none()
            .text_size(metrics::TEXT_SMALL)
            .text_color(if existing { c.muted } else { c.text })
            .child(
                h_flex()
                    .gap(metrics::DIALOG_GAP)
                    .child(size)
                    .when(newer, |this| this.child(newer_tag(c))),
            )
            .child(div().text_color(c.muted).child(date))
            .into_any_element()
    }
}

/// A folder's name as shown (the whole path for a drive or share root).
fn display_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// The label of a choice in the switch.
fn choice_label(choice: Choice) -> &'static str {
    match choice {
        Choice::Replace => text::REPLACE,
        Choice::Merge => text::MERGE,
        Choice::KeepBoth => text::KEEP_BOTH,
        Choice::Skip => text::SKIP,
    }
}

/// The small accent "Newer" tag.
fn newer_tag(c: &Colors) -> impl IntoElement {
    div()
        .px(metrics::TAG_PADDING_X)
        .rounded(metrics::TAG_RADIUS)
        .border_1()
        .border_color(c.accent.opacity(0.45))
        .text_color(c.accent)
        .text_size(metrics::TEXT_HEADING)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(text::NEWER)
}

/// A column heading in the list's heading row.
fn heading(label: &'static str) -> gpui::Div {
    div().child(label)
}

impl Render for ClashQuestion {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let clashes = self.rows.len();
        let total = self
            .plan
            .steps
            .iter()
            // Items skipped in an earlier round (inside merged folders) don't count, nor folders
            // a restore makes again for its items.
            .filter(|s| self.plan.is_item(s))
            .filter(|s| s.blocked.is_none() && s.choice != Some(Choice::Skip))
            .count();
        let one_name = match self.rows.as_slice() {
            [only] => self.plan.steps[*only]
                .incoming
                .as_ref()
                .map(|e| e.name.as_str()),
            _ => None,
        };
        let folder = choices::common_folder(&self.plan, &self.rows).map(display_name);
        let title = text::title(clashes, total, one_name, folder.as_deref());
        let subtitle = text::subtitle(clashes, total.saturating_sub(clashes));
        let any_merge = self.rows.iter().any(|&r| self.plan.steps[r].can_merge());
        let any_replace = self.rows.iter().any(|&r| !self.plan.steps[r].can_merge());
        let merging = self.chosen.contains(&Choice::Merge);
        let going = choices::going_ahead(&self.plan, &self.rows, &self.chosen);
        let go_label = text::go_ahead(self.plan.kind, going, merging);
        let all_column = self.shared_column();
        let for_all = (clashes > 1).then(|| {
            let first = if any_merge && any_replace {
                text::REPLACE_OR_MERGE
            } else if any_merge {
                text::MERGE
            } else {
                text::REPLACE
            };
            h_flex()
                .gap(metrics::DIALOG_LIST_PADDING_X)
                .mb(metrics::DIALOG_LIST_PADDING_X)
                .child(div().text_color(c.muted).child(text::FOR_ALL))
                .child(
                    Segmented::new("clash-all", [first, text::KEEP_BOTH, text::SKIP])
                        .picked(all_column)
                        .on_pick(cx.listener(|q, column: &usize, _, cx| q.choose_all(*column, cx))),
                )
        });
        let rows: Vec<AnyElement> = (0..clashes).map(|n| self.row(n, &c, cx)).collect();
        let kind = self.plan.kind;

        v_flex()
            .text_size(metrics::TEXT_BASE)
            .text_color(c.text)
            .child(
                div()
                    .text_size(metrics::TEXT_PREVIEW_TITLE)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(title),
            )
            .children(subtitle.map(|s| {
                div()
                    .mt(metrics::DIALOG_SUMMARY_INSET)
                    .text_size(metrics::TEXT_SMALL)
                    .text_color(c.muted)
                    .child(s)
            }))
            .child(div().h(metrics::DIALOG_SECTION_GAP))
            .children(for_all)
            .child(
                v_flex()
                    .bg(c.surface)
                    .border_1()
                    .border_color(c.border)
                    .rounded(metrics::RADIUS_LARGE)
                    .child(
                        h_flex()
                            .h(metrics::CLASH_HEADING_HEIGHT)
                            .px(metrics::DIALOG_LIST_PADDING_X)
                            .gap(metrics::DIALOG_LIST_PADDING_X)
                            .text_size(metrics::TEXT_HEADING)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(c.faint)
                            .child(heading(text::NAME_HEADING).flex_1())
                            .child(heading(text::EXISTING_HEADING).w(metrics::CLASH_SIDE_WIDTH))
                            .child(
                                heading(text::incoming_heading(kind)).w(metrics::CLASH_SIDE_WIDTH),
                            )
                            .child(
                                heading(text::CHOICE_HEADING)
                                    .w(metrics::CLASH_CHOICE_WIDTH)
                                    .text_right(),
                            ),
                    )
                    .child(
                        v_flex()
                            .id("clash-rows")
                            .max_h(metrics::CLASH_LIST_MAX_HEIGHT)
                            .overflow_y_scroll()
                            .children(rows),
                    ),
            )
            .child(
                div()
                    .mt(metrics::DIALOG_GAP)
                    .px(metrics::DIALOG_SUMMARY_INSET)
                    .text_size(metrics::TEXT_SMALL)
                    .text_color(c.muted)
                    .child(text::footnote(any_replace, any_merge)),
            )
            .child(
                h_flex()
                    .mt(metrics::DIALOG_PADDING)
                    .gap(metrics::DIALOG_GAP)
                    .justify_end()
                    .child(
                        Button::new("clash-cancel")
                            .label(text::CANCEL)
                            .h(metrics::DIALOG_BUTTON_HEIGHT)
                            .track_focus(&self.cancel_focus)
                            .on_click(cx.listener(|q, _, w, cx| q.finish(false, w, cx))),
                    )
                    .child(
                        Button::new("clash-go")
                            .label(go_label)
                            .primary()
                            .h(metrics::DIALOG_BUTTON_HEIGHT)
                            .track_focus(&self.go_focus)
                            .on_click(cx.listener(|q, _, w, cx| q.finish(true, w, cx))),
                    ),
            )
    }
}
