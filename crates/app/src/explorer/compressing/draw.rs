//! How the card for making an archive looks (DESIGN.md "Making an archive"): the choices at the left,
//! what goes in at the right, where things stand and the buttons at the bottom.

use std::ops::Range;

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
    uniform_list,
};
use gpui_component::button::Button;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::{h_flex, v_flex};
use shile_core::archive::packing;
use shile_core::{EntryKind, format};
use shile_ui::components::{section_heading, text_tooltip};
use shile_ui::{ActiveColors as _, metrics};

use super::super::card_parts::{self, drop_down, field, list_row, password_field, section};
use super::super::file_list::mono_text;
use super::{CompressCard, Standing, card_size};
use crate::strings::compress as text;

impl Render for CompressCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let card = card_size(window);
        let title = text::title(self.items.len());
        v_flex()
            // The dialog's inner area: its borders aside, the card's whole size.
            .w(card.width - px(2.))
            .h(card.height - px(2.))
            .text_size(metrics::TEXT_BASE)
            .text_color(c.text)
            .child(card_parts::header(title, "compress-close", text::CLOSE, &c))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(self.choices(window, cx))
                    .child(self.goes_in(cx)),
            )
            .child(self.footer(cx))
    }
}

impl CompressCard {
    /// The left column: the archive's name, kind, size or speed, and password.
    fn choices(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let side = metrics::COMPRESS_SIDE_WIDTH;
        let wrong = matches!(self.standing(cx), Standing::Wrong(_));
        let name = section(text::NAME, &c).child(
            h_flex()
                .gap(metrics::CARD_FIELD_GAP)
                .child(field(&self.name, wrong, window, cx).flex_1())
                .child(
                    div()
                        .flex_none()
                        .text_color(c.muted)
                        .child(self.kind.ending()),
                ),
        );
        let card = cx.entity().downgrade();
        let pick_kind = {
            let card = card.clone();
            move |kind, window: &mut Window, cx: &mut gpui::App| {
                let heard = card.update(cx, |card, cx| card.pick_kind(kind, window, cx));
                if heard.is_err() {
                    log::debug!("a kind was picked after the compress card closed");
                }
            }
        };
        let kind = section(text::KIND, &c).child(drop_down(
            "compress-kind",
            text::KIND_CHOICES,
            self.kind,
            side,
            pick_kind,
        ));
        let effort = section(text::EFFORT, &c).child(drop_down(
            "compress-effort",
            text::EFFORT_CHOICES,
            self.effort,
            side,
            move |effort, _, cx| {
                let heard = card.update(cx, |card, cx| {
                    card.effort = effort;
                    cx.notify();
                });
                if heard.is_err() {
                    log::debug!("an effort was picked after the compress card closed");
                }
            },
        ));
        let locked = !self.password.read(cx).value().is_empty();
        let password = section(text::PASSWORD, &c)
            .child(password_field(&self.password, window, cx))
            .when(locked, |section| {
                section.child(
                    div()
                        .text_size(metrics::TEXT_SMALL)
                        .text_color(c.muted)
                        .child(text::lock_note(self.kind)),
                )
            });
        v_flex()
            .id("compress-choices")
            .flex_none()
            .w(side)
            .px(metrics::PROPERTIES_PADDING)
            .py(metrics::CARD_SIDE_PADDING_Y)
            .gap(metrics::CARD_SECTION_GAP)
            .border_r_1()
            .border_color(c.border)
            .overflow_y_scroll()
            .children([name, kind, effort].map(|s| s.flex_none()))
            .when(self.kind.can_lock(), |side| {
                side.child(password.flex_none())
            })
    }

    /// The right side: the items, with their sizes.
    fn goes_in(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let list = uniform_list(
            "compress-items",
            self.items.len(),
            cx.processor(|card, range: Range<usize>, _, cx| {
                range.filter_map(|i| card.row(i, cx)).collect::<Vec<_>>()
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
                    .child(section_heading(text::GOES_IN, &c).flex_1().min_w_0())
                    .child(section_heading(text::SIZE, &c)),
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

    fn row(&self, index: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let c = cx.colors();
        let (path, entry) = self.items.get(index)?;
        let size = match (entry.kind, self.sizes.get(index)?) {
            (EntryKind::Link, _) => text::LEFT_OUT.to_owned(),
            (_, Some(size)) => format::size(size.bytes),
            (_, None) => "\u{2026}".to_owned(),
        };
        let name = div().flex_1().min_w_0().truncate();
        let row = list_row()
            .id(("compress-item", index))
            .tooltip(text_tooltip(path.display().to_string()))
            .border_color(c.bg)
            .child(card_parts::icon(entry))
            .child(name.child(entry.name.clone()))
            .child(div().flex_none().child(mono_text(size, c.muted)));
        Some(row.into_any_element())
    }

    /// Where things stand, Cancel and Create archive.
    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let standing = self.standing(cx);
        let says = match &standing {
            Standing::Checking => text::CHECKING.to_owned(),
            Standing::Wrong(why) => {
                let name = packing::full_name(&self.name.read(cx).value(), self.kind);
                text::problem(why, &name)
            }
            Standing::Ready => text::ORIGINALS_STAY.to_owned(),
        };
        let go = Button::new("compress-go")
            .label(text::CREATE)
            .on_click(cx.listener(|card, _, window, cx| card.create(window, cx)));
        card_parts::footer(
            says,
            matches!(standing, Standing::Wrong(_)),
            ("compress-cancel", text::CANCEL),
            go,
            standing == Standing::Ready,
            &c,
        )
    }
}
