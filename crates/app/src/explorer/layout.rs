//! The folder view's layout (Phase 4 task 2): the details list, the icons view's grid of cards
//! ([`super::icon_grid`]) or the column view ([`super::column_view`], task 10), and the grid's
//! picture size. Both are remembered per folder
//! ([`crate::folder_views`]) and changed from the View menu ([`super::view_options`]), the keys
//! (Ctrl+Shift+1 to 4 for icons, Ctrl+Shift+6 for details, as in Explorer), Ctrl+mouse wheel over
//! the list (in the details list it switches to icons; at the smallest icons it goes back) and the
//! status bar's slider.
//!
//! The rest of the view counts items as "rows" either way; in the grid each line of cards (and
//! each group heading, [`shile_core::card_lines`]) is one line of the scrolling list, so
//! scrolling to an item goes through [`ExplorerView::reveal_row`].

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, DispatchPhase, Entity, IntoElement, ScrollDelta, ScrollEvent,
    ScrollStrategy, Styled as _, Subscription, Window, canvas,
};
use gpui_component::slider::{SliderEvent, SliderState};
use shile_core::card_grid::{self, CardGrid, Step};
use shile_core::card_lines::{CardLines, GridLine};
use shile_core::grouping::Line;
use shile_core::view_layout::{IconSize, Layout};
use shile_ui::metrics::{self, dp};

use super::ExplorerView;
use super::icon_grid::CardSizes;
use crate::folder_views;

/// A touchpad's smooth scrolling: this many pixels make one step of the picture size.
const PIXELS_PER_STEP: f32 = 40.;

/// The grid's moving parts the view keeps: the list's width (measured as it's drawn, for how
/// many cards fit on a line), the status bar's slider, and part of a touchpad's scroll.
pub(super) struct GridState {
    width: Rc<Cell<f32>>,
    slider: Entity<SliderState>,
    zoom_rest: f32,
    _on_slider: Subscription,
}

impl GridState {
    pub(super) fn new(cx: &mut Context<ExplorerView>) -> Self {
        let slider = cx.new(|_| {
            SliderState::new()
                .min(f32::from(IconSize::MIN))
                .max(f32::from(IconSize::MAX))
                .step(f32::from(IconSize::STEP))
                .default_value(f32::from(IconSize::DEFAULT.px()))
        });
        let on_slider = cx.subscribe(&slider, |view, _, event: &SliderEvent, cx| {
            let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
            view.set_icon_size(icon_size_of(value.start()), cx);
        });
        Self {
            width: Rc::new(Cell::new(0.)),
            slider,
            zoom_rest: 0.,
            _on_slider: on_slider,
        }
    }
}

/// The slider's value as a picture size.
fn icon_size_of(value: f32) -> IconSize {
    IconSize::new(value.round().clamp(0., f32::from(u16::MAX)) as u16)
}

impl ExplorerView {
    /// How the folder shown is laid out (the details list anywhere but a folder; the column view
    /// wherever the tab is in it, see [`super::column_view`]).
    pub(crate) fn layout(&self, cx: &App) -> Layout {
        if !self.shows_folder() || self.comparing() {
            Layout::Details
        } else if self.columns_held() {
            Layout::Columns
        } else {
            folder_views::layout_for(&self.folder, cx)
        }
    }

    /// The status bar's picture-size slider.
    pub(super) fn grid_slider(&self) -> &Entity<SliderState> {
        &self.grid.slider
    }

    /// Whether the folder shows as the icons view's grid.
    pub(crate) fn shows_icons(&self, cx: &App) -> bool {
        self.layout(cx) == Layout::Icons
    }

    /// The icons view's picture size for the folder shown.
    pub(crate) fn icon_size(&self, cx: &App) -> IconSize {
        folder_views::icon_size_for(&self.folder, cx)
    }

    /// Shows the folder as `layout` (remembered for it), keeping the cursor's item in view.
    pub(crate) fn set_layout(&mut self, layout: Layout, cx: &mut Context<Self>) {
        // Folders being compared show as details already, whatever is remembered for them.
        if !self.shows_folder() || (self.comparing() && layout == Layout::Details) {
            return;
        }
        self.leave_comparison(cx);
        let folder = self.folder.clone();
        self.columns_chosen(layout, cx);
        folder_views::remember_layout(&folder, layout, cx);
        self.reveal_cursor(cx);
        cx.notify();
    }

    /// Shows the folder as icons `size` big (both remembered for it).
    pub(crate) fn use_icons(&mut self, size: IconSize, cx: &mut Context<Self>) {
        if !self.shows_folder() {
            return;
        }
        let folder = self.folder.clone();
        folder_views::remember_icon_size(&folder, size, cx);
        self.set_layout(Layout::Icons, cx);
    }

    /// Makes the icons view's pictures `size` big (remembered for the folder).
    pub(super) fn set_icon_size(&mut self, size: IconSize, cx: &mut Context<Self>) {
        if !self.shows_folder() || size == self.icon_size(cx) {
            return;
        }
        let folder = self.folder.clone();
        folder_views::remember_icon_size(&folder, size, cx);
        self.reveal_cursor(cx);
        cx.notify();
    }

    /// Ctrl+mouse wheel over the list: `notches` steps bigger (or smaller). The details list
    /// becomes the icons view going bigger; the smallest icons become the details list going
    /// smaller.
    fn zoom(&mut self, notches: i32, cx: &mut Context<Self>) {
        if notches == 0 || self.comparing() {
            return;
        }
        match self.layout(cx) {
            Layout::Details if notches > 0 => self.set_layout(Layout::Icons, cx),
            // The column view doesn't zoom (Ctrl+wheel isn't caught there).
            Layout::Details | Layout::Columns => {}
            Layout::Icons => {
                let size = self.icon_size(cx);
                if notches < 0 && size.px() == IconSize::MIN {
                    self.set_layout(Layout::Details, cx);
                } else {
                    self.set_icon_size(size.stepped(notches), cx);
                }
            }
        }
    }

    /// Scrolls so item `row` is in view, in either layout, with its group's heading too when it's
    /// on the group's first line (so Home doesn't hide the first heading). While comparing, the
    /// other folder's list scrolls along.
    pub(super) fn reveal_row(&self, row: usize, strategy: ScrollStrategy, cx: &App) {
        let line = self.list_row_of(row, cx);
        let under_heading = line > 0
            && if self.shows_icons(cx) {
                matches!(
                    self.card_lines(cx).line(line - 1),
                    Some(GridLine::Heading(_))
                )
            } else {
                matches!(self.arrangement().line(line - 1), Line::Heading(_))
            };
        for list in [Some(&self.scroll), self.list_opposite()]
            .into_iter()
            .flatten()
        {
            list.scroll_to_item_with_offset(line, strategy, usize::from(under_heading));
        }
    }

    /// The scrolling list's line holding item `row`: its line of cards, or its line in the details
    /// list (after the group headings above it, see [`super::grouping`]).
    pub(super) fn list_row_of(&self, row: usize, cx: &App) -> usize {
        if self.shows_icons(cx) {
            self.card_lines(cx).line_of(row)
        } else {
            self.arrangement().line_of_item(row)
        }
    }

    fn reveal_cursor(&self, cx: &App) {
        if let Some(row) = self.selection.cursor() {
            self.reveal_row(row, ScrollStrategy::Center, cx);
        }
    }

    /// The icons view's grid as it's drawn now: card sizes in real pixels (UI scale included),
    /// how many fit on a line of the list's last measured width, and how many items there are.
    pub(super) fn card_grid(&self, cx: &App) -> CardGrid {
        let scaled = metrics::Scaled::current(cx);
        let real = |design: f32| f32::from(scaled.px(dp(design)));
        let card = CardSizes::of(self.icon_size(cx));
        let (card_w, card_h) = (real(card.card_w), real(card.card_h));
        let (gap, inset) = (real(metrics::CARD_GAP), real(metrics::GRID_INSET));
        CardGrid {
            card_w,
            card_h,
            pitch_x: card_w + gap,
            pitch_y: card_h + gap,
            inset_x: inset,
            inset_y: gap,
            per_line: card_grid::per_line(self.grid.width.get(), card_w, gap, inset),
            count: self.rows.len(),
        }
    }

    /// The icons view's grid laid out in lines: its group headings (when grouped) and lines of
    /// cards, in real pixels.
    pub(super) fn card_lines(&self, cx: &App) -> CardLines {
        let heading = f32::from(metrics::Scaled::current(cx).px(dp(metrics::GRID_HEADING_HEIGHT)));
        CardLines::new(self.card_grid(cx), heading, self.arrangement().groups())
    }

    /// The arrow keys in the icons view: where `step` takes the cursor (`None`: nowhere).
    pub(super) fn grid_target(&self, step: Step, cx: &App) -> Option<usize> {
        self.card_lines(cx).target(self.selection.cursor(), step)
    }

    /// How many lines of cards fit on screen (for Page Up / Page Down in the icons view).
    pub(super) fn grid_page(&self, cx: &App) -> usize {
        let height = f32::from(self.scroll.0.borrow().base_handle.bounds().size.height);
        let pitch = self.card_grid(cx).pitch_y;
        if pitch <= 0. {
            return 1;
        }
        ((height / pitch).floor() as usize).max(1)
    }

    /// Keeps the status bar's slider on the folder's picture size (it changes with the folder,
    /// the wheel and the menu too).
    pub(super) fn sync_size_slider(&self, window: &mut Window, cx: &mut Context<Self>) {
        let size = f32::from(self.icon_size(cx).px());
        let slider = self.grid.slider.clone();
        if (slider.read(cx).value().start() - size).abs() > 0.5 {
            slider.update(cx, |slider, cx| slider.set_value(size, window, cx));
        }
    }
}

/// An invisible element filling the list's body that measures its width (when it changes, the
/// view is drawn again with the right number of cards per line) and turns Ctrl+mouse wheel over
/// it into zooming (before the list can scroll with it). The first measurement also scrolls to
/// the cursor's card again: until then the grid counted one card per line, so scrolling to it
/// went far past the end.
pub(super) fn grid_watcher(
    view: &ExplorerView,
    cx: &mut Context<ExplorerView>,
) -> impl IntoElement {
    let width = view.grid.width.clone();
    let entity = cx.entity();
    canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            let measured = f32::from(bounds.size.width);
            if (width.get() - measured).abs() > 0.5 {
                let first = width.get() <= 0.;
                width.set(measured);
                window.refresh();
                if first {
                    let entity = entity.clone();
                    cx.defer(move |cx| entity.update(cx, |view, cx| view.reveal_cursor(cx)));
                }
            }
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture
                    || !event.modifiers.control
                    || !bounds.contains(&event.position)
                {
                    return;
                }
                cx.stop_propagation();
                entity.update(cx, |view, cx| {
                    let notches = view.wheel_notches(event.delta, window);
                    view.zoom(notches, cx);
                });
            });
        },
    )
    .absolute()
    .size_full()
}

impl ExplorerView {
    /// How many steps of zoom a wheel event makes: one per notch of a mouse wheel, one per
    /// [`PIXELS_PER_STEP`] of a touchpad's smooth scroll (the rest is kept for the next event).
    fn wheel_notches(&mut self, delta: ScrollDelta, window: &Window) -> i32 {
        match delta {
            ScrollDelta::Lines(lines) => {
                self.grid.zoom_rest = 0.;
                if lines.y > 0. {
                    1
                } else if lines.y < 0. {
                    -1
                } else {
                    0
                }
            }
            ScrollDelta::Pixels(pixels) => {
                let step = f32::from(metrics::to_px(dp(PIXELS_PER_STEP), window));
                self.grid.zoom_rest += f32::from(pixels.y);
                let notches = (self.grid.zoom_rest / step).trunc();
                self.grid.zoom_rest -= notches * step;
                notches as i32
            }
        }
    }
}
