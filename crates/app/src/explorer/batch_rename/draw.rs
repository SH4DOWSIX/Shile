//! How the batch rename card looks (DESIGN.md "Batch rename"): the choices at the left, the names
//! before and after at the right, where things stand and the buttons at the bottom.

use std::ops::Range;

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _,
    px, relative, uniform_list,
};
use gpui_component::button::Button;
use gpui_component::checkbox::Checkbox;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{h_flex, v_flex};
use shile_core::batch_rename::Rules;
use shile_ui::components::{section_heading, text_tooltip};
use shile_ui::{ActiveColors as _, Colors, icons::Icon, metrics};

use super::super::card_parts::{self, field, list_row, section};
use super::{BatchRenameCard, Standing, card_size};
use crate::strings::batch_rename as text;

/// The most of the After column that what's wrong with a name takes up.
const PROBLEM_SHARE: f32 = 0.65;

impl Render for BatchRenameCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let card = card_size(window);
        v_flex()
            // The dialog's inner area: its borders aside, the card's whole size.
            .w(card.width - px(2.))
            .h(card.height - px(2.))
            .text_size(metrics::TEXT_BASE)
            .text_color(c.text)
            .child(card_parts::header(
                text::rename(self.entries.len()),
                "batch-rename-close",
                text::CLOSE,
                &c,
            ))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(self.choices(window, cx))
                    .child(self.names(cx)),
            )
            .child(self.footer(cx))
    }
}

impl BatchRenameCard {
    /// The left column: what to do to the names.
    fn choices(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let rules = &self.rules;
        let find_wrong = self.preview.bad_pattern;
        let label = |words: &'static str| {
            div()
                .flex_none()
                .text_size(metrics::TEXT_SMALL)
                .text_color(c.muted)
                .child(words)
        };
        let row = || h_flex().gap(metrics::CARD_FIELD_GAP);
        let wide_label = |words| label(words).w(metrics::BATCH_RENAME_LABEL_WIDTH);

        let ticks = row()
            .gap(metrics::PROPERTIES_TICK_GAP)
            .text_color(c.muted)
            .child(
                Checkbox::new("batch-rename-case")
                    .label(text::MATCH_CASE)
                    .checked(rules.match_case)
                    .on_click(cx.listener(|card, on: &bool, _, cx| {
                        card.change(cx, |rules| rules.match_case = *on);
                    })),
            )
            .child(
                Checkbox::new("batch-rename-pattern")
                    .label(text::PATTERN)
                    .checked(rules.pattern)
                    .on_click(cx.listener(|card, on: &bool, _, cx| {
                        card.change(cx, |rules| rules.pattern = *on);
                    })),
            );
        let replace = section(text::REPLACE, &c)
            .child(
                row()
                    .child(wide_label(text::FIND))
                    .child(field(&self.find, find_wrong, window, cx).flex_1()),
            )
            .child(
                row()
                    .child(wide_label(text::WITH))
                    .child(field(&self.replace, false, window, cx).flex_1()),
            )
            .child(ticks);
        let letters = section(text::LETTERS, &c).child(drop_down(
            "batch-rename-letters",
            text::LETTERS_CHOICES,
            rules.letters,
            |rules, letters| rules.letters = letters,
            cx,
        ));
        let start = field(&self.start, false, window, cx).w(metrics::BATCH_RENAME_START_WIDTH);
        let digits = field(&self.digits, false, window, cx).w(metrics::BATCH_RENAME_DIGITS_WIDTH);
        let number = section(text::NUMBER, &c)
            .child(drop_down(
                "batch-rename-number",
                text::PLACING_CHOICES,
                rules.number,
                |rules, number| rules.number = number,
                cx,
            ))
            .child(
                row()
                    .child(label(text::START_AT))
                    .child(start)
                    .child(label(text::DIGITS).ml(metrics::CARD_FIELD_GAP))
                    .child(digits),
            );
        let date = section(text::DATE, &c).child(drop_down(
            "batch-rename-date",
            text::PLACING_CHOICES,
            rules.date,
            |rules, date| rules.date = date,
            cx,
        ));
        let ending = section(text::ENDING, &c).child(drop_down(
            "batch-rename-ending",
            text::ENDING_CHOICES,
            rules.ending,
            |rules, ending| rules.ending = ending,
            cx,
        ));

        v_flex()
            .id("batch-rename-choices")
            .flex_none()
            .w(metrics::BATCH_RENAME_SIDE_WIDTH)
            .px(metrics::PROPERTIES_PADDING)
            .py(metrics::CARD_SIDE_PADDING_Y)
            .gap(metrics::CARD_SECTION_GAP)
            .border_r_1()
            .border_color(c.border)
            .overflow_y_scroll()
            .children([replace, letters, number, date, ending].map(|s| s.flex_none()))
    }

    /// The right side: every name before and after.
    fn names(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let heading = |words: &str| section_heading(words, &c).flex_1().min_w_0();
        let list = uniform_list(
            "batch-rename-names",
            self.entries.len(),
            cx.processor(|card, range: Range<usize>, _, cx| {
                let c = *cx.colors();
                range.filter_map(|i| card.row(i, &c)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        v_flex()
            .flex_1()
            .min_w_0()
            .bg(c.bg)
            .child(
                list_row()
                    .flex_none()
                    .border_color(c.border)
                    .child(div().flex_none().w(metrics::ICON_SIZE))
                    .child(heading(text::NOW))
                    .child(div().flex_none().w(metrics::BATCH_RENAME_ARROW_SIZE))
                    .child(heading(text::AFTER)),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .vertical_scrollbar(&self.scroll),
            )
    }

    /// One item: its icon, its name now, and the name it gets (with what's wrong with it).
    fn row(&self, index: usize, c: &Colors) -> Option<AnyElement> {
        let entry = self.entries.get(index)?;
        let new = self.preview.names.get(index)?.as_ref();
        let problem = self.preview.problems.get(index)?.as_ref();
        let colour = match (new, problem) {
            (_, Some(_)) => c.danger_icon,
            (Some(_), None) => c.text,
            (None, None) => c.faint,
        };
        let after = new.map_or_else(|| entry.name.to_string(), Clone::clone);
        // Names too long for their column, whole.
        let whole = match (new, problem) {
            (_, Some(problem)) => text::with_problem(&entry.name, &after, problem),
            (Some(_), None) => text::before_and_after(&entry.name, &after),
            (None, None) => entry.name.to_string(),
        };
        let name = || div().flex_1().min_w_0().truncate();
        let row = list_row()
            .id(("batch-rename-row", index))
            .tooltip(text_tooltip(whole))
            .border_color(c.panel)
            .child(card_parts::icon(entry))
            .child(name().text_color(c.muted).child(entry.name.clone()))
            .child(Icon::ArrowRight.render(metrics::BATCH_RENAME_ARROW_SIZE, c.faint))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(metrics::CARD_FIELD_GAP)
                    .text_color(colour)
                    .child(
                        name()
                            .when(new.is_some(), |name| name.font_weight(FontWeight::MEDIUM))
                            .child(after),
                    )
                    .when_some(problem, |cell, problem| {
                        cell.child(
                            div()
                                .flex_none()
                                .max_w(relative(PROBLEM_SHARE))
                                .truncate()
                                .text_size(metrics::TEXT_HEADING)
                                .child(text::problem(problem)),
                        )
                    }),
            );
        Some(row.into_any_element())
    }

    /// Where things stand, Cancel and Rename.
    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let standing = self.standing();
        let (words, wrong) = match standing {
            Standing::BadPattern => (text::BAD_PATTERN.to_owned(), true),
            Standing::NeedFixing(n) => (text::need_fixing(n), true),
            Standing::Nothing => (text::NOTHING_YET.to_owned(), false),
            Standing::Checking => (text::CHECKING.to_owned(), false),
            Standing::Ready(n) => (text::will_change(n, self.entries.len()), false),
        };
        let (label, ready) = match standing {
            Standing::Ready(n) => (text::rename(n), true),
            _ => (text::RENAME.to_owned(), false),
        };
        let go = Button::new("batch-rename-go")
            .label(label)
            .on_click(cx.listener(|card, _, window, cx| card.rename(window, cx)));
        let cancel = ("batch-rename-cancel", text::CANCEL);
        card_parts::footer(words, wrong, cancel, go, ready, &c)
    }
}

/// A drop-down showing which of `choices` is in use (`now`); picking another one changes the
/// rules by `set`.
fn drop_down<T: Copy + PartialEq + 'static>(
    id: &'static str,
    choices: &'static [(T, &'static str)],
    now: T,
    set: fn(&mut Rules, T),
    cx: &Context<BatchRenameCard>,
) -> AnyElement {
    let card = cx.entity().downgrade();
    let side = metrics::BATCH_RENAME_SIDE_WIDTH;
    card_parts::drop_down(id, choices, now, side, move |choice, _, cx| {
        let change = |rules: &mut Rules| set(rules, choice);
        if card.update(cx, |card, cx| card.change(cx, change)).is_err() {
            log::debug!("a choice was made after the batch rename card closed");
        }
    })
}
