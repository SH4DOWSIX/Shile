//! The path field in the toolbar (DESIGN.md, "Toolbar"): normally a breadcrumb of clickable folder
//! names separated by `›` (each `›` opens a list of the folders at that level: [`crumb_menu`]);
//! click its empty space (or press Ctrl+L, Alt+D or F4) to type or paste a
//! path instead. Enter goes there, Escape or clicking away cancels. On the Home page (and in the
//! Recycle Bin) it shows just "Home" ("Recycle Bin"), and typing starts from an empty field.
//!
//! It only *asks* to go somewhere ([`AddressBarEvent::Navigate`]); the explorer view decides.

use gpui::{
    AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    div, prelude::FluentBuilder as _,
};
use gpui_component::{
    WindowExt as _, h_flex,
    input::{Input, InputEvent, InputState},
    notification::Notification,
};
use shile_core::{Location, Place};
use shile_ui::metrics::dp;
use shile_ui::{ActiveColors as _, metrics};

use super::crumb_menu::{self, FolderLists};
use crate::keymap::{self, ADDRESS_BAR, CancelEditPath, StayInField};
use crate::{shortcut_list, strings};

/// How many folder names show before the start of a long path is shortened to "…".
const MAX_SEGMENTS: usize = 6;

/// What the path field asks for.
pub enum AddressBarEvent {
    /// Go to this folder.
    Navigate(Location),
    /// Editing ended without going anywhere: give the keyboard back to the list.
    Done,
}

/// The path field.
pub struct AddressBar {
    place: Place,
    editing: bool,
    input: Entity<InputState>,
    /// The `›` separators' folder lists.
    lists: Entity<FolderLists>,
    _subscription: Subscription,
}

impl EventEmitter<AddressBarEvent> for AddressBar {}

impl AddressBar {
    /// A path field showing `place`.
    pub fn new(place: Place, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Blur => this.stop_editing(cx),
                InputEvent::Change | InputEvent::Focus => {}
            });
        Self {
            place,
            editing: false,
            input,
            lists: cx.new(|_| FolderLists::default()),
            _subscription: subscription,
        }
    }

    /// Shows a new current place (and leaves typing mode).
    pub fn set_place(&mut self, place: Place, cx: &mut Context<Self>) {
        self.place = place;
        self.editing = false;
        self.lists.update(cx, |lists, _| lists.clear());
        cx.notify();
    }

    /// Switches to typing mode with the current path selected, ready to overwrite.
    pub fn start_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = true;
        let text = self
            .place
            .folder()
            .map(ToString::to_string)
            .unwrap_or_default();
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.select_all(window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value();
        match Location::parse(&typed, self.place.folder()) {
            Ok(location) => {
                self.editing = false;
                cx.emit(AddressBarEvent::Navigate(location));
                cx.notify();
            }
            Err(e) => window.push_notification(
                Notification::warning(e.to_string()).title(strings::PATH_PROBLEM_TITLE),
                cx,
            ),
        }
    }

    fn stop_editing(&mut self, cx: &mut Context<Self>) {
        if self.editing {
            self.editing = false;
            cx.notify();
        }
    }

    fn cancel(&mut self, _: &CancelEditPath, _: &mut Window, cx: &mut Context<Self>) {
        self.stop_editing(cx);
        cx.emit(AddressBarEvent::Done);
    }

    fn render_breadcrumb(&self, cx: &mut Context<Self>) -> gpui::Div {
        let c = *cx.colors();
        let Some(location) = self.place.folder() else {
            // The Home page or the Bin: its icon and name, drawn like a current folder.
            return h_flex()
                .gap(dp(6.))
                .px(dp(6.))
                .child(crate::pane::place_icon(&self.place).render(dp(14.), c.muted))
                .child(
                    div()
                        .text_color(c.text)
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(strings::place_name(&self.place)),
                );
        };
        let segments = location.segments();
        let last = segments.len().saturating_sub(1);
        let bar = cx.entity().downgrade();
        // Long paths: keep the root and the last folders, shorten the middle to "…".
        let hidden = segments.len().saturating_sub(MAX_SEGMENTS);
        // Each `›` lists the folders inside the one to its left.
        let separator = |i: usize| {
            crumb_menu::separator(
                i,
                segments[i - 1].location.clone(),
                Some(segments[i].label.clone()),
                bar.clone(),
                self.lists.clone(),
            )
        };
        let mut row = h_flex().min_w_0().overflow_hidden().gap(dp(2.));
        for (i, segment) in segments.iter().enumerate() {
            if i > 0 && i <= hidden {
                if i == 1 {
                    row = row
                        .child(separator(i))
                        .child(div().px(dp(4.)).text_color(c.muted).child("…"));
                }
                continue;
            }
            if i > 0 {
                row = row.child(separator(i));
            }
            let current = i == last;
            let target = segment.location.clone();
            row = row.child(
                div()
                    .id(("crumb", i))
                    // When room is short, the folders above give way (ending in "…", then
                    // vanishing) so the current one stays readable.
                    .when(current, |this| this.flex_none())
                    .when(!current, |this| {
                        this.flex_shrink(1.).min_w_0().text_ellipsis()
                    })
                    .overflow_hidden()
                    .px(dp(6.))
                    .py(dp(2.))
                    .rounded(dp(4.))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .text_color(if current { c.text } else { c.muted })
                    .when(current, |this| this.font_weight(gpui::FontWeight::MEDIUM))
                    .hover(move |s| s.bg(c.hover))
                    // Clicking a name goes there: "Click to type a path" doesn't apply.
                    .tooltip(shile_ui::components::no_tooltip())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(AddressBarEvent::Navigate(target.clone()));
                    }))
                    .child(segment.label.clone()),
            );
        }
        row
    }
}

impl Render for AddressBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let field = h_flex()
            .id("address-bar")
            .key_context(ADDRESS_BAR)
            .on_action(cx.listener(Self::cancel))
            // Backspace in an empty path field stays here instead of going Back.
            .on_action(cx.listener(|_, _: &StayInField, _, _| {}))
            .flex_1()
            .min_w_0()
            .h(metrics::NAV_BUTTON_SIZE)
            .px(dp(6.))
            .rounded(metrics::FIELD_RADIUS)
            .bg(c.panel)
            .text_size(metrics::TEXT_BASE);
        if self.editing {
            field
                .border_1()
                .border_color(c.accent)
                .child(Input::new(&self.input).appearance(false).h_full())
        } else {
            field
                .cursor_text()
                .tooltip(shile_ui::components::text_tooltip(shortcut_list::tip(
                    strings::TOOLTIP_EDIT_PATH,
                    &keymap::EditPath,
                    cx,
                )))
                .on_click(cx.listener(|this, _, window, cx| this.start_editing(window, cx)))
                .child(self.render_breadcrumb(cx))
        }
    }
}
