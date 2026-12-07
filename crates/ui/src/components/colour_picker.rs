//! The colour picker (the custom accent's card holds it; DESIGN.md "Custom accent colour"): a
//! square for saturation (left to right) and brightness (bottom to top), a rainbow bar for the
//! hue, and a hex field. Dragging in the square or the bar, or typing a hex code, changes the
//! colour; the field and the markers follow each other.
//!
//! The colour is kept as an exact [`Rgb`] (the owner's rule: the colour picked is the colour
//! used). A typed code is taken exactly as typed; dragging gives the colour under the marker.
//! The hue / saturation / brightness numbers only place the markers.
//!
//! Screens read [`ColourPicker::colour`] and observe the entity to hear of changes.

use gpui::{
    AppContext as _, Bounds, Context, DispatchPhase, Entity, Hsla, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
    Pixels, Render, Styled as _, Subscription, Window, canvas, div, linear_color_stop,
    linear_gradient, relative,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex};
use shile_core::colour::{Hsv, Rgb};

use crate::{ActiveColors as _, fonts, metrics, theme::solid};

/// The part of the picker being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Area {
    /// The saturation / brightness square.
    Square,
    /// The hue bar.
    Hue,
}

/// A colour picker. Make it with [`ColourPicker::new`] inside `cx.new`.
pub struct ColourPicker {
    /// The colour, exactly.
    rgb: Rgb,
    /// Where the markers sit.
    hsv: Hsv,
    /// The hex field.
    hex: Entity<InputState>,
    /// What's being dragged, if anything.
    dragging: Option<Area>,
    _hex_changes: Subscription,
}

impl ColourPicker {
    /// A picker showing `start`.
    pub fn new(start: Rgb, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hex = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_value(start.to_hex(), window, cx);
            input
        });
        // `set_value` (used when dragging) doesn't send `Change`: only typing does.
        let hex_changes = cx.subscribe(&hex, |picker, hex, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                let typed = hex.read(cx).value().to_string();
                picker.typed(&typed, cx);
            }
        });
        Self {
            rgb: start,
            hsv: Hsv::from_rgb(
                start,
                Hsv {
                    h: 0.0,
                    s: 0.0,
                    v: 0.0,
                },
            ),
            hex,
            dragging: None,
            _hex_changes: hex_changes,
        }
    }

    /// The colour picked.
    pub fn colour(&self) -> Rgb {
        self.rgb
    }

    /// A hex code was typed: taken exactly once it's a whole colour; half-typed codes wait.
    fn typed(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(rgb) = Rgb::parse_hex(text) else {
            return;
        };
        if rgb != self.rgb {
            self.rgb = rgb;
            self.hsv = Hsv::from_rgb(rgb, self.hsv);
            cx.notify();
        }
    }

    /// The pointer is at `position` while `area` is dragged: the colour under it.
    fn dragged_to(
        &mut self,
        area: Area,
        position: gpui::Point<Pixels>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let across = fraction(position.x - bounds.left(), bounds.size.width);
        let down = fraction(position.y - bounds.top(), bounds.size.height);
        match area {
            Area::Square => {
                self.hsv.s = across;
                self.hsv.v = 1.0 - down;
            }
            // Stops just short of 360°, which is red again, so the marker stays at the right.
            Area::Hue => self.hsv.h = (across * 360.0).min(359.9),
        }
        let rgb = self.hsv.to_rgb();
        if rgb != self.rgb {
            self.rgb = rgb;
            self.hex
                .update(cx, |hex, cx| hex.set_value(rgb.to_hex(), window, cx));
        }
        cx.notify();
    }

    /// A drag sensor over `area`, `bounds` being where it is drawn: a press inside starts a drag,
    /// and the drag follows the pointer anywhere in the window until the button is let go.
    fn sensor(&self, area: Area, cx: &mut Context<Self>) -> impl IntoElement {
        let picker = cx.entity();
        canvas(
            |bounds, _, _| bounds,
            move |_, bounds, window, _| {
                let pressed = picker.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && bounds.contains(&event.position)
                    {
                        pressed.update(cx, |picker, cx| {
                            picker.dragging = Some(area);
                            picker.dragged_to(area, event.position, bounds, window, cx);
                        });
                    }
                });
                let moved = picker.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture
                        && moved.read(cx).dragging == Some(area)
                        && event.pressed_button == Some(MouseButton::Left)
                    {
                        moved.update(cx, |picker, cx| {
                            picker.dragged_to(area, event.position, bounds, window, cx);
                        });
                    }
                });
                let released = picker.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture
                        && event.button == MouseButton::Left
                        && released.read(cx).dragging == Some(area)
                    {
                        released.update(cx, |picker, _| picker.dragging = None);
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

/// `part` of `whole`, kept between 0 and 1.
fn fraction(part: Pixels, whole: Pixels) -> f32 {
    if whole <= Pixels::ZERO {
        return 0.0;
    }
    (part / whole).clamp(0.0, 1.0)
}

/// The colour at hue `h`, full saturation and brightness.
fn pure_hue(h: f32) -> Hsla {
    solid(Hsv { h, s: 1.0, v: 1.0 }.to_rgb().0)
}

/// A round marker: a white ring with a thin dark edge, so it shows on any colour.
fn marker(fill: Hsla) -> gpui::Div {
    div()
        .size(metrics::COLOUR_MARKER)
        .rounded_full()
        .border_2()
        .border_color(gpui::white())
        .shadow_sm()
        .bg(fill)
}

impl Render for ColourPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let colour = solid(self.rgb.0);
        let half = metrics::COLOUR_MARKER / 2.;

        // The square: the hue, washed to white at the left and darkened to black at the bottom.
        let square = div()
            .relative()
            .w_full()
            .h(metrics::COLOUR_SQUARE_HEIGHT)
            .rounded(metrics::RADIUS)
            .bg(pure_hue(self.hsv.h))
            .cursor_crosshair()
            .child(
                div()
                    .absolute()
                    .size_full()
                    .rounded(metrics::RADIUS)
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(gpui::white(), 0.),
                        linear_color_stop(gpui::white().opacity(0.), 1.),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .size_full()
                    .rounded(metrics::RADIUS)
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(gpui::black().opacity(0.), 0.),
                        linear_color_stop(gpui::black(), 1.),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .left(relative(self.hsv.s))
                    .top(relative(1.0 - self.hsv.v))
                    .ml(-half)
                    .mt(-half)
                    .child(marker(colour)),
            )
            .child(self.sensor(Area::Square, cx));

        // The hue bar: six stretches of the rainbow, red to red.
        let stretches = (0..6).map(|i| {
            let from = i as f32 * 60.;
            div().flex_1().h_full().bg(linear_gradient(
                90.,
                linear_color_stop(pure_hue(from), 0.),
                linear_color_stop(pure_hue(from + 60.), 1.),
            ))
        });
        let hue = div()
            .relative()
            .w_full()
            .h(metrics::COLOUR_HUE_HEIGHT)
            .cursor_pointer()
            .child(
                h_flex()
                    .size_full()
                    .rounded(metrics::RADIUS)
                    .overflow_hidden()
                    .children(stretches),
            )
            .child(
                div()
                    .absolute()
                    .left(relative(self.hsv.h / 360.))
                    .top_0()
                    .h_full()
                    .ml(-half)
                    .flex()
                    .items_center()
                    .child(marker(pure_hue(self.hsv.h))),
            )
            .child(self.sensor(Area::Hue, cx));

        let hex = h_flex()
            .h(metrics::NAV_BUTTON_SIZE)
            .w(metrics::COLOUR_HEX_WIDTH)
            .px(metrics::dp(6.))
            .rounded(metrics::FIELD_RADIUS)
            .bg(c.surface)
            .border_1()
            .border_color(c.border)
            .font_family(fonts::MONO_FAMILY)
            .text_size(metrics::TEXT_MONO)
            .child(Input::new(&self.hex).appearance(false).h_full());

        v_flex()
            .id("colour-picker")
            .gap(metrics::DIALOG_SECTION_GAP)
            .child(square)
            .child(hue)
            .child(hex)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    #[test]
    fn positions_become_fractions_inside_the_area() {
        assert_eq!(fraction(px(50.), px(200.)), 0.25);
        assert_eq!(fraction(px(-10.), px(200.)), 0.0);
        assert_eq!(fraction(px(250.), px(200.)), 1.0);
        assert_eq!(fraction(px(5.), px(0.)), 0.0);
    }
}
