//! A row of the six accent colours to pick from (DESIGN.md, "Theme and accent"), on the settings
//! page. A ring in the text colour marks the current one; hovering a swatch names it.
//!
//! With [`AccentSwatches::custom`], a labelled button follows after a thin divider: the user's own
//! colour. It always has its palette icon and its name, so it never passes for one more preset, and
//! shows the colour picked last beside them. A click asks for the colour picker, which the screen
//! opens.

use crate::metrics::dp;
use std::rc::Rc;

use gpui::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_component::{h_flex, tooltip::Tooltip};
use shile_core::Accent;
use shile_core::colour::Rgb;

use crate::icons::Icon;
use crate::theme::solid;
use crate::{ActiveColors as _, Colors, Theme, metrics};

/// Size of the coloured dot of a swatch (its ring adds 3 px each side).
const SWATCH: f32 = 20.;

type PickHandler = Rc<dyn Fn(Accent, &mut Window, &mut App) + 'static>;
type CustomHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// The custom button: its colour (if one was picked), name, tooltip, and what a click does.
struct Custom {
    colour: Option<Rgb>,
    label: &'static str,
    tooltip: &'static str,
    on_click: CustomHandler,
}

/// The accent swatches, with `current` marked.
#[derive(IntoElement)]
pub struct AccentSwatches {
    id: ElementId,
    current: Accent,
    on_pick: Option<PickHandler>,
    custom: Option<Custom>,
}

impl AccentSwatches {
    /// Swatches with `current` marked as chosen.
    pub fn new(id: impl Into<ElementId>, current: Accent) -> Self {
        Self {
            id: id.into(),
            current,
            on_pick: None,
            custom: None,
        }
    }

    /// Ends the row with the custom button, named `label` and explained by `tooltip`, showing
    /// `colour` (the last custom colour, if any); `on_click` opens the colour picker.
    pub fn custom(
        mut self,
        colour: Option<Rgb>,
        label: &'static str,
        tooltip: &'static str,
        on_click: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.custom = Some(Custom {
            colour,
            label,
            tooltip,
            on_click: Rc::new(on_click),
        });
        self
    }

    /// What happens when a swatch is clicked.
    pub fn on_pick(mut self, handler: impl Fn(Accent, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }
}

/// A swatch's ring: in the text colour when `chosen`; otherwise invisible, of the same width, so
/// nothing shifts.
fn ring(id: impl Into<ElementId>, chosen: bool, c: &Colors) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(dp(SWATCH + 6.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_2()
        .border_color(if chosen { c.text } else { c.text.opacity(0.) })
        .cursor_pointer()
}

impl RenderOnce for AccentSwatches {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let brightness = Theme::global(cx).brightness;
        let presets = Accent::ALL.into_iter().map(|accent| {
            let on_pick = self.on_pick.clone();
            let label = accent.label();
            ring(label, accent == self.current, &c)
                .child(
                    div()
                        .size(dp(SWATCH - 2.))
                        .rounded_full()
                        .bg(Colors::resolve(brightness, accent).accent),
                )
                .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
                .on_click(move |_, window, cx| {
                    if let Some(pick) = &on_pick {
                        pick(accent, window, cx);
                    }
                })
        });
        let chosen_custom = matches!(self.current, Accent::Custom(_));
        let custom = self.custom.map(|custom| {
            // The colour in use, else the last one picked, else none yet.
            let shown = match self.current {
                Accent::Custom(rgb) => Some(rgb),
                _ => custom.colour,
            };
            let tooltip = custom.tooltip;
            let on_click = custom.on_click;
            let button = h_flex()
                .id("custom")
                .flex_none()
                .h(dp(SWATCH + 6.))
                .px(dp(9.))
                .gap(dp(6.))
                .rounded_full()
                .border_2()
                .border_color(if chosen_custom { c.text } else { c.chip })
                .cursor_pointer()
                .hover(move |s| s.bg(c.hover))
                .child(Icon::Palette.render(dp(14.), c.muted))
                .child(
                    div()
                        .text_size(metrics::TEXT_SMALL)
                        .text_color(c.text)
                        .child(custom.label),
                )
                .children(shown.map(|rgb| div().size(dp(14.)).rounded_full().bg(solid(rgb.0))))
                .tooltip(move |window, cx| Tooltip::new(tooltip).build(window, cx))
                .on_click(move |_, window, cx| on_click(window, cx));
            h_flex()
                .gap(dp(10.))
                .child(div().w(px(1.)).h(dp(SWATCH)).bg(c.chip))
                .child(button)
        });
        h_flex()
            .id(self.id)
            .gap(dp(8.))
            .children(presets)
            .children(custom)
    }
}
