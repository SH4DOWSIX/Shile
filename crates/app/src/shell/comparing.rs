//! Comparing the two sides' folders ([`crate::compare`]): the window starts it (the corner button,
//! Ctrl+K, B, the palette), draws its strip across both sides under their toolbars, and lets go of it
//! when it's over: stopped, another tab chosen, or no longer split side by side.

use gpui::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Pixels, Styled as _,
    Subscription, Window, div,
};
use shile_core::compare::can_compare;
use shile_core::split::{SplitLayout, SplitMode};
use shile_ui::metrics;

use super::Shell;
use crate::compare::{Comparison, Ended};
use crate::explorer::ExplorerView;
use crate::file_ops::{self, notices::Notice};
use crate::strings::compare as text;

/// The window's comparison, while there is one.
pub(super) type Running = Option<(Entity<Comparison>, Subscription)>;

impl Shell {
    /// Whether the two sides' folders are being compared.
    pub(super) fn is_comparing(&self) -> bool {
        self.comparison.is_some()
    }

    /// Starts comparing (splitting the window side by side if it isn't), or stops.
    pub(super) fn toggle_compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_comparing() {
            self.end_comparison(cx);
            return;
        }
        if self.layout.mode() != SplitMode::LeftRight {
            self.change_split(SplitLayout::side_by_side, window, cx);
        }
        if let Err(why) = self.start_comparison(window, cx) {
            file_ops::tell(&Notice::plain(why), window, cx);
        }
    }

    /// Starts comparing what the two sides show, or says why it can't.
    fn start_comparison(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let views = self.two_folder_views(cx).ok_or(text::NEEDS_FOLDERS)?;
        let folder = |view: &Entity<ExplorerView>| view.read(cx).comparable_folder();
        let left = folder(&views[0]).ok_or(text::NEEDS_FOLDERS)?;
        let right = folder(&views[1]).ok_or(text::NEEDS_FOLDERS)?;
        if !can_compare(&left, &right) {
            return Err(text::SAME_FOLDER);
        }
        let in_use = self.layout.in_use();
        let comparison = cx.new(|cx| Comparison::new(views, [left, right], in_use, window, cx));
        let on_end = cx.subscribe_in(
            &comparison,
            window,
            |shell, _, ended: &Ended, window, cx| {
                shell.end_comparison(cx);
                if let Some(why) = ended.0 {
                    file_ops::tell(&Notice::plain(why), window, cx);
                }
            },
        );
        self.comparison = Some((comparison, on_end));
        cx.notify();
        Ok(())
    }

    /// Both lists go back to what they were.
    fn end_comparison(&mut self, cx: &mut Context<Self>) {
        if let Some((comparison, _)) = self.comparison.take() {
            comparison.update(cx, |comparison, cx| comparison.release(cx));
            cx.notify();
        }
    }

    /// After the sides or their tabs changed: ends it unless both views still show side by side.
    pub(super) fn check_comparison(&mut self, cx: &mut Context<Self>) {
        let Some((comparison, _)) = &self.comparison else {
            return;
        };
        let holds = self.layout.mode() == SplitMode::LeftRight
            && self
                .two_folder_views(cx)
                .is_some_and(|[left, right]| comparison.read(cx).compares([&left, &right]));
        if !holds {
            self.end_comparison(cx);
        }
    }

    /// Both sides' folder views, if both show one.
    fn two_folder_views(&self, cx: &Context<Self>) -> Option<[Entity<ExplorerView>; 2]> {
        let view = |i: usize| self.sides.get(i)?.pane.read(cx).active_folder().cloned();
        Some([view(0)?, view(1)?])
    }

    /// The strip, over the room both views leave for it (right of the sidebar, `lead` wide).
    pub(super) fn compare_strip(
        &self,
        lead: Pixels,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let (comparison, _) = self.comparison.as_ref()?;
        comparison.read(cx).before_frame(lead, cx);
        Some(
            div()
                .absolute()
                .left(lead)
                .right_0()
                .top(metrics::TOOLBAR_HEIGHT)
                .h(metrics::COMPARE_STRIP_HEIGHT)
                .child(comparison.clone()),
        )
    }
}
