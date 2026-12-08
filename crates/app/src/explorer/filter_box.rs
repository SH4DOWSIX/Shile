//! The filter box in the toolbar (DESIGN.md, "Toolbar": the 240 px search field). Typing in it thins
//! the list down to the matching items of the current folder as you type (see
//! [`shile_core::filter`] for the matching rules). Ctrl+F or Ctrl+E puts the keyboard here; Enter
//! goes back to the list with the first match selected; Escape clears the text, and a second
//! Escape goes back to the list.
//!
//! It also searches the folder's subfolders (Ctrl+Shift+F, Phase 5 task 3): a small tag after
//! the search icon names where it reaches (DESIGN.md "Search"), shown while the box is in use or
//! reaches beyond this folder.
//!
//! Like the path field, it only reports what happened ([`FilterBoxEvent`]); the explorer view
//! decides what to do ([`super::filtering`], [`super::searching`]).

use gpui::{
    AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Subscription, Window,
};
use gpui_component::{
    h_flex,
    input::{Input, InputEvent, InputState},
};
use shile_core::search::Reach;
use shile_ui::metrics::dp;
use shile_ui::{ActiveColors as _, icons::Icon, metrics};

use crate::keymap::{self, FILTER_BOX, LeaveFilter, StayInField};
use crate::{custom_keys, shortcut_list, strings};

/// What the filter box reports.
pub enum FilterBoxEvent {
    /// The text changed (it may now be empty).
    Changed(String),
    /// Enter: go to the list, selecting the first match if nothing is selected.
    Submit,
    /// Escape on an empty box: give the keyboard back to the list.
    Done,
    /// The box got or lost the keyboard (the compact box opens and closes with it).
    FocusChanged,
}

/// The grey hint in the empty box: where it reaches, and the key for that.
fn hint(reach: Reach, cx: &gpui::App) -> String {
    match reach {
        Reach::ThisFolder => {
            shortcut_list::tip(strings::FILTER_PLACEHOLDER, &keymap::FocusFilter, cx)
        }
        Reach::Subfolders => shortcut_list::tip(
            strings::search::PLACEHOLDER_SUBFOLDERS,
            &keymap::SearchSubfolders,
            cx,
        ),
        Reach::WholePc => shortcut_list::tip(
            strings::search::PLACEHOLDER_WHOLE_PC,
            &keymap::SearchWholePc,
            cx,
        ),
    }
}

/// The filter box.
pub struct FilterBox {
    input: Entity<InputState>,
    focused: bool,
    /// Where it reaches (the view chooses: Ctrl+F, Ctrl+Shift+F).
    reach: Reach,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<FilterBoxEvent> for FilterBox {}

impl FilterBox {
    /// An empty filter box.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hint = hint(Reach::ThisFolder, cx);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let subscription =
            cx.subscribe_in(&input, window, |this, input, event, _, cx| match event {
                InputEvent::Change => {
                    let text = input.read(cx).value().to_string();
                    cx.emit(FilterBoxEvent::Changed(text));
                }
                InputEvent::PressEnter { .. } => cx.emit(FilterBoxEvent::Submit),
                InputEvent::Focus => this.set_focused(true, cx),
                InputEvent::Blur => this.set_focused(false, cx),
            });
        Self {
            input,
            focused: false,
            reach: Reach::ThisFolder,
            _subscriptions: [
                subscription,
                // The grey hint names a key.
                custom_keys::observe_in(window, cx, Self::write_hint),
            ],
        }
    }

    /// Puts the keyboard here, with any text selected so typing replaces it.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.select_all(window, cx);
            input.focus(window, cx);
        });
    }

    /// Reaches `reach`: the tag and the grey hint follow.
    pub fn set_reach(&mut self, reach: Reach, window: &mut Window, cx: &mut Context<Self>) {
        if self.reach == reach {
            return;
        }
        self.reach = reach;
        self.write_hint(window, cx);
        cx.notify();
    }

    fn write_hint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hint = hint(self.reach, cx);
        self.input
            .update(cx, |input, cx| input.set_placeholder(hint, window, cx));
    }

    /// Whether the keyboard is in the box.
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// The text typed (empty when not filtering).
    pub fn text(&self, cx: &gpui::App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// Puts `text` in the box in place of what's there (the search panel's examples), keeping the
    /// keyboard here with the caret at the end. Reports the change; Ctrl+Z takes it back.
    pub fn write(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.replace_all(text.to_owned(), window, cx);
            input.focus(window, cx);
        });
    }

    /// Puts `text` back in the box as the view comes back to a search: reports nothing, and leaves
    /// the keyboard where it is.
    pub fn put_back(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
        cx.notify();
    }

    /// Empties the box (another folder was opened, or Escape in the list). Reports the change.
    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).value().is_empty() {
            return;
        }
        // `clean` (unlike `set_value`) reports the change, so the view sees it like typing.
        self.input.update(cx, |input, cx| input.clean(window, cx));
    }

    fn set_focused(&mut self, focused: bool, cx: &mut Context<Self>) {
        if self.focused != focused {
            self.focused = focused;
            cx.emit(FilterBoxEvent::FocusChanged);
            cx.notify();
        }
    }

    /// Escape: clear the text first; on an already-empty box, hand the keyboard back.
    fn leave(&mut self, _: &LeaveFilter, window: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).value().is_empty() {
            cx.emit(FilterBoxEvent::Done);
        } else {
            self.clear(window, cx);
        }
    }
}

impl Render for FilterBox {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let active = self.focused || !self.input.read(cx).value().is_empty();
        let tag = (active || self.reach != Reach::ThisFolder).then(|| reach_tag(self.reach, &c));
        h_flex()
            .id("filter-box")
            .key_context(FILTER_BOX)
            .on_action(cx.listener(Self::leave))
            // Backspace in an empty box stays here instead of going Back.
            .on_action(cx.listener(|_, _: &StayInField, _, _| {}))
            .flex_none()
            // As wide as the toolbar makes room for (narrower in a split window).
            .w_full()
            .h(metrics::NAV_BUTTON_SIZE)
            .pl(dp(8.))
            .pr(dp(4.))
            .gap(dp(6.))
            .rounded(metrics::FIELD_RADIUS)
            .bg(c.panel)
            .border_1()
            .border_color(if self.focused { c.accent } else { c.panel })
            .text_size(metrics::TEXT_BASE)
            .child(Icon::Search.render(dp(14.), if active { c.text } else { c.faint }))
            .children(tag)
            .child(
                Input::new(&self.input)
                    .appearance(false)
                    .cleanable(true)
                    .h_full(),
            )
    }
}

/// The small tag naming where the box reaches: accent text on a faint accent wash.
fn reach_tag(reach: Reach, c: &shile_ui::Colors) -> impl IntoElement + use<> {
    let label = match reach {
        Reach::ThisFolder => strings::search::TAG_THIS_FOLDER,
        Reach::Subfolders => strings::search::TAG_SUBFOLDERS,
        Reach::WholePc => strings::search::TAG_WHOLE_PC,
    };
    gpui::div()
        .flex_none()
        .px(metrics::REACH_TAG_PADDING_X)
        .py(metrics::REACH_TAG_PADDING_Y)
        .rounded(metrics::REACH_TAG_RADIUS)
        .bg(c.accent.opacity(0.12))
        .text_color(c.accent)
        .text_size(metrics::REACH_TAG_TEXT)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .child(label)
}
