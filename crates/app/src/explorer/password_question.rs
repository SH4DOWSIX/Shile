//! The password question for a locked archive (Phase 6 task 2b; DESIGN.md "Dialogs"): its name, a
//! field that hides what's typed (an eye shows it), Cancel and Unlock. Enter unlocks, Escape and a
//! click outside cancel.

use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Subscription, Window, div,
    prelude::FluentBuilder as _,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{Disableable as _, WindowExt as _, h_flex, v_flex};
use shile_ui::{ActiveColors as _, metrics};

use crate::strings::archives as text;

/// Called with the password typed, after the question has closed.
type OnPassword = Rc<dyn Fn(String, &mut Window, &mut App)>;

struct PasswordQuestion {
    title: String,
    /// The one tried before isn't right.
    wrong: bool,
    input: Entity<InputState>,
    then: OnPassword,
    _typed: Subscription,
}

/// Asks for the password of the archive called `name` in `window`; `then` gets it (not when
/// cancelled). `wrong`: the one tried before isn't right.
pub(super) fn ask(
    name: &str,
    wrong: bool,
    then: impl Fn(String, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let input = cx.new(|cx| InputState::new(window, cx).masked(true));
    let question = cx.new(|cx| PasswordQuestion {
        title: text::password_title(name),
        wrong,
        _typed: cx.subscribe_in(
            &input,
            window,
            |q: &mut PasswordQuestion, _, event, w, cx| match event {
                InputEvent::PressEnter { .. } => q.unlock(w, cx),
                InputEvent::Change => cx.notify(),
                InputEvent::Blur | InputEvent::Focus => {}
            },
        ),
        input: input.clone(),
        then: Rc::new(then),
    });
    window.open_dialog(cx, move |dialog, window, cx| {
        dialog
            .bg(cx.colors().panel)
            .w(metrics::to_px(metrics::DIALOG_WIDTH, window))
            .p(metrics::DIALOG_PADDING)
            .close_button(false)
            .child(question.clone())
    });
    // After the dialog has taken the focus for itself.
    window.defer(cx, move |window, cx| {
        input.update(cx, |input, cx| input.focus(window, cx));
    });
}

impl PasswordQuestion {
    fn unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value().to_string();
        if typed.is_empty() {
            return;
        }
        window.close_dialog(cx);
        let then = self.then.clone();
        // Once this question isn't being changed any more (another may open).
        window.defer(cx, move |window, cx| then(typed, window, cx));
    }
}

impl Render for PasswordQuestion {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let empty = self.input.read(cx).value().is_empty();
        v_flex()
            .key_context("PasswordQuestion")
            .gap(metrics::DIALOG_SECTION_GAP)
            .text_size(metrics::TEXT_BASE)
            .text_color(c.text)
            .child(
                div()
                    .text_size(metrics::TEXT_PREVIEW_TITLE)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(self.title.clone()),
            )
            .child(Input::new(&self.input).mask_toggle())
            .when(self.wrong, |this| {
                this.child(div().text_color(c.danger_icon).child(text::WRONG_PASSWORD))
            })
            .child(
                div()
                    .text_size(metrics::TEXT_SMALL)
                    .text_color(c.muted)
                    .child(text::PASSWORD_KEPT),
            )
            .child(
                h_flex()
                    .gap(metrics::DIALOG_GAP)
                    .justify_end()
                    .child(
                        Button::new("password-cancel")
                            .label(text::CANCEL)
                            .h(metrics::DIALOG_BUTTON_HEIGHT)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("password-unlock")
                            .label(text::UNLOCK)
                            .primary()
                            .disabled(empty)
                            .h(metrics::DIALOG_BUTTON_HEIGHT)
                            .on_click(cx.listener(|q, _, w, cx| q.unlock(w, cx))),
                    ),
            )
    }
}
