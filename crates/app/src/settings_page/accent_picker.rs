//! The custom accent colour card (owner's request, 2026-12-05; DESIGN.md "Custom accent colour"):
//! the custom swatch on the settings page opens it over the dimmed window.
//!
//! It holds the colour picker (`shile_ui::components::ColourPicker`), a preview of the accent in
//! use beside the colour picked, and Cancel / Use colour. "Use colour" makes the colour the
//! accent exactly as picked (nothing adjusts it, in light or dark) and remembers it for the custom
//! swatch. Cancel, Escape or a click outside change nothing.

use gpui::{
    App, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement as _, Render,
    Styled as _, Subscription, Window, div,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{WindowExt as _, h_flex, v_flex};
use shile_core::Accent;
use shile_core::colour::Rgb;
use shile_ui::components::ColourPicker;
use shile_ui::theme::solid;
use shile_ui::{ActiveColors as _, Theme, metrics, palette};

use crate::{settings, strings};

/// Opens the card over `window`, starting at the custom colour in use, else the last one picked,
/// else the accent in use.
pub(super) fn open(window: &mut Window, cx: &mut App) {
    let s = settings::current(cx);
    let brightness = Theme::global(cx).brightness;
    let current = Rgb(palette::accent(s.accent, brightness));
    let start = match s.accent {
        Accent::Custom(rgb) => rgb,
        _ => s.custom_accent.unwrap_or(current),
    };
    let card = cx.new(|cx| AccentPickerCard::new(start, current, window, cx));
    window.open_dialog(cx, move |dialog, window, cx| {
        dialog
            // Solid: gpui-component paints dialogs in the window's base colour, which is
            // see-through while the Mica title bar is on.
            .bg(cx.colors().panel)
            .w(metrics::to_px(metrics::COLOUR_CARD_WIDTH, window))
            .p(metrics::DIALOG_PADDING)
            .close_button(false)
            .child(card.clone())
    });
}

/// The card's content.
struct AccentPickerCard {
    picker: Entity<ColourPicker>,
    /// The accent in use when the card opened, for the preview.
    current: Rgb,
    _picker_changes: Subscription,
}

impl AccentPickerCard {
    fn new(start: Rgb, current: Rgb, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let picker = cx.new(|cx| ColourPicker::new(start, window, cx));
        let picker_changes = cx.observe(&picker, |_, _, cx| cx.notify());
        Self {
            picker,
            current,
            _picker_changes: picker_changes,
        }
    }

    /// Makes the picked colour the accent, exactly, and closes the card.
    fn use_colour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rgb = self.picker.read(cx).colour();
        settings::update(cx, |s| {
            s.accent = Accent::Custom(rgb);
            s.custom_accent = Some(rgb);
        });
        window.close_dialog(cx);
    }
}

/// One half of the preview: a block of `rgb` with its name and code under it.
fn preview(label: &'static str, rgb: Rgb, cx: &App) -> impl IntoElement {
    let c = cx.colors();
    v_flex()
        .flex_1()
        .gap(metrics::dp(4.))
        .child(
            div()
                .h(metrics::COLOUR_PREVIEW_HEIGHT)
                .rounded(metrics::RADIUS)
                .border_1()
                .border_color(c.border)
                .bg(solid(rgb.0)),
        )
        .child(
            h_flex()
                .justify_between()
                .text_size(metrics::TEXT_SMALL)
                .text_color(c.muted)
                .child(label)
                .child(
                    div()
                        .font_family(shile_ui::fonts::MONO_FAMILY)
                        .child(rgb.to_hex()),
                ),
        )
}

impl Render for AccentPickerCard {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let picked = self.picker.read(cx).colour();
        let button = |id: &'static str, label: &'static str| {
            Button::new(id)
                .label(label)
                .h(metrics::DIALOG_BUTTON_HEIGHT)
        };
        v_flex()
            .gap(metrics::DIALOG_SECTION_GAP)
            .text_size(metrics::TEXT_BASE)
            .text_color(c.text)
            .child(
                div()
                    .text_size(metrics::TEXT_PREVIEW_TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(strings::ACCENT_PICKER_TITLE),
            )
            .child(self.picker.clone())
            .child(
                h_flex()
                    .gap(metrics::DIALOG_GAP)
                    .child(preview(strings::ACCENT_PICKER_CURRENT, self.current, cx))
                    .child(preview(strings::ACCENT_PICKER_NEW, picked, cx)),
            )
            .child(
                h_flex()
                    .mt(metrics::DIALOG_GAP)
                    .gap(metrics::DIALOG_GAP)
                    .child(div().flex_1())
                    .child(
                        button("accent-cancel", strings::ACCENT_PICKER_CANCEL)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        button("accent-use", strings::ACCENT_PICKER_USE)
                            .primary()
                            .on_click(cx.listener(|card, _, window, cx| {
                                card.use_colour(window, cx);
                            })),
                    ),
            )
    }
}
