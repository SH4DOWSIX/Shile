//! A name typed in place: the name becomes a text field holding it, selected and ready to type
//! over. Enter or clicking elsewhere keeps the new name; Escape keeps the old one.
//!
//! Shared by everything renamed where it's shown: favorites in the sidebar (Phase 2 task 6),
//! workspaces in the title bar and on the settings page (task 14), and files and folders in the
//! list (Phase 3 task 3, which selects only the part before the extension: [`NameField::select`]). Whoever opens the field says
//! what keeping a name does; what a blank or repeated name means is that owner's rule. Whoever
//! holds the field drops it on [`NameEvent`].

use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Rems, Render, Styled as _, Subscription, Window, div,
};
use gpui_component::input::{Input, InputEvent, InputState};
use shile_ui::{ActiveColors as _, metrics};

use crate::keymap::{CancelNaming, NAME_FIELD, StayInField};

/// What keeping a typed name does.
type Keep = Box<dyn FnOnce(String, &mut App)>;

/// The field.
pub struct NameField {
    input: Entity<InputState>,
    /// Taken when the field finishes, so a name is kept at most once.
    keep: Option<Keep>,
    height: Rems,
    _subscription: Subscription,
}

/// The field has finished; `refocus` says whether the keyboard should go back where it was
/// (after Enter or Escape; not when the user clicked somewhere else).
pub struct NameEvent {
    pub refocus: bool,
}

impl EventEmitter<NameEvent> for NameField {}

impl NameField {
    /// A field `height` tall holding `text`, selected. `keep` gets the text typed when it's kept
    /// (not after Escape).
    pub fn new(
        text: &str,
        height: Rems,
        keep: impl FnOnce(String, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = text.to_owned();
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_value(text, window, cx);
            input.select_all(window, cx);
            input
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let subscription = cx.subscribe_in(&input, window, |field, _, event, _, cx| match event {
            InputEvent::PressEnter { .. } => field.finish(true, true, cx),
            InputEvent::Blur => field.finish(true, false, cx),
            InputEvent::Change | InputEvent::Focus => {}
        });
        Self {
            input,
            keep: Some(Box::new(keep)),
            height,
            _subscription: subscription,
        }
    }

    /// Selects the first `end` bytes of the text instead of all of it (a file's name without its
    /// extension, as Explorer does).
    pub fn select(&mut self, end: usize, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_selected_range(0..end, cx));
    }

    fn finish(&mut self, keep: bool, refocus: bool, cx: &mut Context<Self>) {
        // Enter is followed by the field losing the keyboard: only the first counts.
        let Some(keeper) = self.keep.take() else {
            return;
        };
        if keep {
            let text = self.input.read(cx).value().to_string();
            keeper(text, cx);
        }
        cx.emit(NameEvent { refocus });
    }
}

impl Render for NameField {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        div()
            .key_context(NAME_FIELD)
            .on_action(cx.listener(|field, _: &CancelNaming, _, cx| {
                field.finish(false, true, cx);
            }))
            // Backspace in an empty field must not reach the list behind it (which goes Back).
            .on_action(cx.listener(|_, _: &StayInField, _, _| {}))
            .flex_1()
            .min_w_0()
            .h(self.height)
            .flex()
            .items_center()
            .px(metrics::NAME_FIELD_INSET)
            .rounded(metrics::RADIUS)
            .bg(c.panel)
            .border_1()
            .border_color(c.accent)
            .text_size(metrics::TEXT_BASE)
            // gpui-component's input brings its own padding, height and text size in fixed
            // pixels; Shile's own sizes replace them, so the text matches the names around it
            // at every interface size. The nudge is the one names beside icons get.
            .child(
                Input::new(&self.input)
                    .appearance(false)
                    .h_full()
                    .px_0()
                    .py_0()
                    .text_size(metrics::TEXT_BASE)
                    .relative()
                    .top(metrics::TEXT_BESIDE_ICON_NUDGE),
            )
    }
}
