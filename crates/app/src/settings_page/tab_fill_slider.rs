//! The setting for how much the background of inactive tabs shows: a slider with its value after it.
//! The tabs change while it's dragged.

use gpui::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Styled as _,
    Subscription, Window, div,
};
use gpui_component::h_flex;
use gpui_component::slider::{Slider, SliderEvent, SliderState};
use shile_core::tab_style::InactiveFill;
use shile_ui::{ActiveColors as _, fonts, metrics};

use super::item::{Item, Reset};
use crate::{settings, strings};

/// The slider, kept while the setting is on screen.
struct FillSlider {
    slider: Entity<SliderState>,
    _on_change: Subscription,
}

impl FillSlider {
    fn new(cx: &mut Context<Self>) -> Self {
        let now = settings::current(cx).inactive_tab_fill;
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(f32::from(InactiveFill::MAX))
                .step(f32::from(InactiveFill::STEP))
                .default_value(f32::from(now.percent()))
        });
        let on_change = cx.subscribe(&slider, |_, _, event: &SliderEvent, cx| {
            let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
            let fill = InactiveFill::from_percent(value.start().round() as u8);
            settings::update(cx, |s| s.inactive_tab_fill = fill);
        });
        Self {
            slider,
            _on_change: on_change,
        }
    }
}

/// The setting's row.
pub fn item() -> Item {
    Item::new(strings::SETTING_TAB_FILL)
        .about(strings::SETTING_TAB_FILL_ABOUT)
        .keywords(&strings::SETTING_TAB_FILL_KEYWORDS)
        .control(control)
        .reset(Reset::new(
            |cx| settings::current(cx).inactive_tab_fill != InactiveFill::default(),
            |cx| settings::update(cx, |s| s.inactive_tab_fill = InactiveFill::default()),
        ))
}

fn control(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let state = window.use_keyed_state("inactive-tab-fill", cx, |_, cx| FillSlider::new(cx));
    let slider = state.read(cx).slider.clone();
    let now = settings::current(cx).inactive_tab_fill;
    // It may have changed elsewhere: the reset arrow, another window.
    let percent = f32::from(now.percent());
    if (slider.read(cx).value().start() - percent).abs() > 0.5 {
        slider.update(cx, |slider, cx| slider.set_value(percent, window, cx));
    }
    h_flex()
        .flex_none()
        .gap(metrics::SETTINGS_KEY_GAP)
        .child(
            div()
                .w(metrics::SETTINGS_SLIDER_WIDTH)
                .child(Slider::new(&slider).accessibility_label(strings::SETTING_TAB_FILL)),
        )
        .child(
            div()
                .w(metrics::SETTINGS_SLIDER_VALUE_WIDTH)
                .text_right()
                .font_family(fonts::MONO_FAMILY)
                .text_size(metrics::TEXT_MONO_SMALL)
                .text_color(cx.colors().muted)
                .child(now.label()),
        )
}
