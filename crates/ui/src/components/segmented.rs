//! A segmented switch: a few choices side by side in one rounded box, the picked one `raised`
//! (DESIGN.md, "Dialogs": the "name already exists" question's Replace / Keep both / Skip, and
//! its "For all" row, where none may be picked yet). Each choice is a real button, so Tab
//! reaches it and Space or a click picks it.

use std::rc::Rc;

use gpui::{
    App, ElementId, FontWeight, IntoElement, ParentElement as _, RenderOnce, SharedString,
    Styled as _, Window, prelude::FluentBuilder as _,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Selectable as _, Sizable as _, h_flex};

use crate::{ActiveColors as _, metrics};

type PickHandler = Rc<dyn Fn(&usize, &mut Window, &mut App) + 'static>;

/// One choice of several, side by side.
#[derive(IntoElement)]
pub struct Segmented {
    id: SharedString,
    labels: Vec<SharedString>,
    picked: Option<usize>,
    tinted: bool,
    on_pick: Option<PickHandler>,
}

impl Segmented {
    /// The choices `labels`, none picked. `id` must be unique among its siblings.
    pub fn new(
        id: impl Into<SharedString>,
        labels: impl IntoIterator<Item = impl Into<SharedString>>,
    ) -> Self {
        Self {
            id: id.into(),
            labels: labels.into_iter().map(Into::into).collect(),
            picked: None,
            tinted: false,
            on_pick: None,
        }
    }

    /// Which choice shows as picked (`None`: none of them).
    pub fn picked(mut self, picked: Option<usize>) -> Self {
        self.picked = picked;
        self
    }

    /// The picked choice in the accent instead of `raised` (the settings page).
    pub fn tinted(mut self) -> Self {
        self.tinted = true;
        self
    }

    /// Called with a choice's index when it's clicked (fits `cx.listener`).
    pub fn on_pick(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let radius = metrics::to_px(metrics::SEGMENT_RADIUS, window);
        let tinted = self.tinted;
        let (picked_bg, picked_text) = if tinted {
            (c.selection, c.accent)
        } else {
            (c.raised, c.text)
        };
        let segments = self.labels.into_iter().enumerate().map(|(i, label)| {
            let picked = self.picked == Some(i);
            let on_pick = self.on_pick.clone();
            Button::new(ElementId::NamedInteger(self.id.clone(), i as u64))
                .label(label)
                .ghost()
                .xsmall()
                .selected(picked)
                .h(metrics::SEGMENT_HEIGHT)
                .px(metrics::SEGMENT_PADDING_X)
                .rounded(radius)
                .text_size(metrics::TEXT_SMALL)
                .text_color(if picked { picked_text } else { c.muted })
                .when(picked, |b| b.bg(picked_bg))
                .when(picked && tinted, |b| b.font_weight(FontWeight::SEMIBOLD))
                .on_click(move |_, window, cx| {
                    if let Some(on_pick) = &on_pick {
                        on_pick(&i, window, cx);
                    }
                })
        });
        h_flex()
            .flex_none()
            .gap(metrics::SEGMENT_GAP)
            .p(metrics::SEGMENT_GAP)
            .bg(if tinted { c.panel } else { c.surface })
            .border_1()
            .border_color(c.border)
            .rounded(metrics::SEGMENTED_RADIUS)
            .children(segments)
    }
}
