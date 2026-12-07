//! The operations' cards in a window's bottom-right corner (design O2, DESIGN.md "Operations"),
//! and the status bar's button that shows or hides them ([`summary_button`]).
//!
//! One card per drive queue (its running operation, then the ones waiting behind it), then one
//! card per finished operation that didn't do everything, then a "Hide" button. Every window
//! shows them; [`CornerCards`] remembers whether this window hid them, until another operation
//! gets a card.

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    div, prelude::FluentBuilder as _, px, relative,
};
use gpui_component::{
    Sizable as _, StyledExt as _, ThemeStyled as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    tooltip::Tooltip,
    v_flex,
};
use shile_core::file_ops::Kind;
use shile_core::file_ops::queue::Waits;
use shile_core::format;
use shile_ui::metrics::dp;
use shile_ui::{ActiveColors as _, Colors, components::IconButton, icons::Icon, metrics};

use super::{Board, Op, State, board};
use crate::places::Places;
use crate::strings::operations as text;
use crate::{keymap, strings};

/// A window's corner cards.
pub struct CornerCards {
    /// The board's generation when this window hid the cards: hidden until it goes up.
    hidden_at: Option<u64>,
    _board: Subscription,
}

impl CornerCards {
    /// The cards for one window, redrawn whenever the board changes.
    pub fn new(cx: &mut Context<Self>) -> Self {
        let observed = cx.observe(&board(cx), |_, _, cx| cx.notify());
        Self {
            hidden_at: None,
            _board: observed,
        }
    }

    /// The status bar's button: hides the cards, or shows them again.
    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        let generation = board(cx).read(cx).generation();
        self.hidden_at = match self.hidden_at {
            Some(at) if at == generation => None,
            _ => Some(generation),
        };
        cx.notify();
    }
}

impl Render for CornerCards {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = board(cx);
        let board = entity.read(cx);
        let hidden = self.hidden_at == Some(board.generation());
        let c = *cx.colors();
        let mut cards: Vec<AnyElement> = Vec::new();
        if !hidden {
            // A card per queue, in the order the queues were first used.
            let mut queues: Vec<&str> = Vec::new();
            for op in board.shown() {
                if !matches!(op.state, State::Finished(_)) && !queues.contains(&op.drive.as_str()) {
                    queues.push(&op.drive);
                }
            }
            for queue in queues {
                cards.push(queue_card(board, queue, &c, cx));
            }
            for op in board.shown() {
                if let State::Finished(end) = &op.state {
                    cards.push(finished_card(op.id, end, &c, cx));
                }
            }
        }
        let any = !cards.is_empty();
        // Above the tray's shelf while there is one, so its buttons can be reached.
        let shelf = if crate::tray::current(cx).is_empty() {
            gpui::Rems::ZERO
        } else {
            metrics::TRAY_MAX_HEIGHT
        };
        div()
            .absolute()
            .right(metrics::OPS_MARGIN)
            .bottom(metrics::STATUS_BAR_HEIGHT + shelf + metrics::OPS_MARGIN)
            .w(metrics::OPS_CARD_WIDTH)
            .when(any, |this| {
                this.child(
                    v_flex()
                        .id("ops-cards")
                        .gap(metrics::OPS_CARD_GAP)
                        .text_size(metrics::TEXT_BASE)
                        // Clicks on the cards stay on them.
                        .occlude()
                        .children(cards)
                        .child(
                            h_flex().justify_end().child(
                                Button::new("ops-hide")
                                    .label(text::HIDE)
                                    .xsmall()
                                    .on_click(cx.listener(|cards, _, _, cx| cards.toggle(cx))),
                            ),
                        ),
                )
            })
    }
}

/// A card's box.
fn card(c: &Colors, cx: &App) -> gpui::Div {
    v_flex()
        .popover_style(cx)
        .bg(c.panel)
        .rounded(metrics::OPS_CARD_RADIUS)
        .px(metrics::OPS_CARD_PADDING_X)
        .py(metrics::OPS_CARD_PADDING_Y)
        .gap(metrics::OPS_CARD_GAP_INSIDE)
}

/// The card of one drive's queue: its heading, then its operations, running first.
fn queue_card(board: &Board, queue: &str, c: &Colors, cx: &App) -> AnyElement {
    let ops: Vec<&Op> = board
        .shown()
        .filter(|op| op.drive == queue && !matches!(op.state, State::Finished(_)))
        .collect();
    let waiting = ops
        .iter()
        .filter(|op| matches!(op.state, State::Waiting))
        .count();
    let mut body = card(c, cx).child(drive_heading(queue, waiting, c, cx));
    let (running, waiting): (Vec<&Op>, Vec<&Op>) = ops
        .into_iter()
        .partition(|op| matches!(op.state, State::Running | State::Preparing));
    for (n, op) in running.iter().chain(&waiting).enumerate() {
        if n > 0 {
            body = body.child(div().h(px(1.)).bg(c.border));
        }
        body = body.child(match op.state {
            State::Running => running_op(op, c),
            State::Preparing => preparing_op(op, c),
            _ => waiting_op(board, op, c),
        });
    }
    body.into_any_element()
}

/// "USB STICK (E:)", and how many wait, at the right.
fn drive_heading(queue: &str, waiting: usize, c: &Colors, cx: &App) -> impl IntoElement {
    let places = Places::global(cx);
    let drive = queue
        .strip_suffix(':')
        .and_then(|letter| letter.chars().next())
        .and_then(|letter| places.read(cx).drives().iter().find(|d| d.letter == letter));
    let (icon, label) = match drive {
        Some(drive) => (
            crate::sidebar::drive_icon(drive.kind),
            drive.label(strings::drive_kind),
        ),
        None => (Icon::NetworkDrive, queue.to_owned()),
    };
    h_flex()
        .gap(dp(6.))
        .text_size(metrics::TEXT_HEADING)
        .font_semibold()
        .text_color(c.faint)
        .child(icon.render(dp(13.), c.faint))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(label.to_uppercase()),
        )
        .when(waiting > 0, |this| {
            this.child(div().font_normal().child(text::waiting(waiting)))
        })
}

/// The icon beside an operation's title.
fn kind_icon(kind: Kind) -> Icon {
    match kind {
        Kind::Copy => Icon::Copy,
        Kind::Move => Icon::ArrowRight,
        Kind::Recycle | Kind::Delete => Icon::Delete,
        Kind::Rename => Icon::Rename,
        Kind::Restore => Icon::Restore,
        Kind::Extract | Kind::Compress => Icon::Archive,
        _ => Icon::File,
    }
}

/// A title row: icon, title (ellipsis), then the buttons.
fn title_row(icon: Icon, title: String, color: gpui::Hsla, c: &Colors) -> gpui::Div {
    h_flex()
        .gap(metrics::OPS_ICON_GAP)
        .child(icon.render(metrics::OPS_ICON_SIZE, c.muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_medium()
                .text_color(color)
                .child(title),
        )
}

/// A quieter line under a title, lined up with its text.
fn under(text: String, color: gpui::Hsla) -> impl IntoElement {
    div()
        .ml(metrics::OPS_TEXT_INSET)
        .text_size(metrics::TEXT_SMALL)
        .text_color(color)
        .child(text)
}

/// [`under`], on one line (ellipsis if it's still too long).
fn one_line(text: String, color: gpui::Hsla) -> impl IntoElement {
    div()
        .ml(metrics::OPS_TEXT_INSET)
        .min_w_0()
        .truncate()
        .text_size(metrics::TEXT_SMALL)
        .text_color(color)
        .child(text)
}

/// The most characters of a folder's path a card shows (folders in the middle are left out).
const PATH_CHARS: usize = 46;

fn running_op(op: &Op, c: &Colors) -> AnyElement {
    let id = op.id;
    let paused = op.is_paused();
    let stopping = op.is_stopping();
    let counts = op.counts();
    let fraction = if op.in_bytes() {
        counts.fraction
    } else {
        counts.run_fraction
    };
    let left = match (op.in_bytes(), counts.total) {
        (true, Some(total)) => {
            text::bytes_and_files(counts.bytes, total.bytes, counts.files, total.files)
        }
        (true, None) => text::COUNTING.to_owned(),
        (false, _) => fraction.map(text::percent).unwrap_or_default(),
    };
    let right = if stopping {
        text::STOPPING.to_owned()
    } else if paused {
        text::PAUSED.to_owned()
    } else {
        match (op.per_second(), op.time_left()) {
            (Some(speed), Some(left)) => {
                text::speed_and_left(&text::speed(&format::size(speed)), &text::time_left(left))
            }
            (Some(speed), None) => text::speed(&format::size(speed)),
            _ => String::new(),
        }
    };
    let pause = if paused {
        IconButton::new(("ops-resume", id), Icon::Play, text::RESUME)
    } else {
        IconButton::new(("ops-pause", id), Icon::Pause, text::PAUSE)
    }
    .size(metrics::STATUS_BUTTON_HEIGHT)
    .disabled(stopping)
    .on_click(move |_, _, cx| super::set_paused(id, !paused, cx));
    let cancel = IconButton::new(("ops-cancel", id), Icon::Close, text::CANCEL)
        .size(metrics::STATUS_BUTTON_HEIGHT)
        .disabled(stopping)
        .on_click(move |_, _, cx| super::cancel(id, cx));
    let fill = if paused || stopping {
        c.faint
    } else {
        c.accent
    };
    let (icon, title) = if op.is_checking() {
        (Icon::Check, strings::checking::doing(&op.name))
    } else {
        (kind_icon(op.kind), text::doing(op.kind, &op.name))
    };
    v_flex()
        .gap(dp(5.))
        .child(title_row(icon, title, c.text, c).child(pause).child(cancel))
        .children(op.folder.as_ref().map(|f| {
            one_line(
                text::place(op.kind, &format::short_path(f, PATH_CHARS)),
                c.muted,
            )
        }))
        .child(
            div()
                .ml(metrics::OPS_TEXT_INSET)
                .h(metrics::USAGE_BAR_HEIGHT)
                .rounded(dp(2.))
                .bg(c.track)
                .overflow_hidden()
                .children(fraction.map(|f| {
                    #[expect(clippy::cast_possible_truncation, reason = "0 to 1")]
                    let f = f.clamp(0.0, 1.0) as f32;
                    div().h_full().w(relative(f)).rounded(dp(2.)).bg(fill)
                })),
        )
        .child(
            h_flex()
                .ml(metrics::OPS_TEXT_INSET)
                .justify_between()
                .gap(dp(8.))
                .font_family(shile_ui::fonts::MONO_FAMILY)
                .text_size(metrics::TEXT_MONO_SMALL)
                .text_color(c.muted)
                .child(div().min_w_0().truncate().child(left))
                .child(div().flex_none().child(right)),
        )
        .into_any_element()
}

/// An operation whose turn has come, being planned (or asking about names already taken).
fn preparing_op(op: &Op, c: &Colors) -> AnyElement {
    v_flex()
        .gap(dp(3.))
        .child(title_row(
            kind_icon(op.kind),
            text::doing(op.kind, &op.name),
            c.text,
            c,
        ))
        .children(op.folder.as_ref().map(|f| {
            one_line(
                text::place(op.kind, &format::short_path(f, PATH_CHARS)),
                c.muted,
            )
        }))
        .child(under(text::GETTING_READY.to_owned(), c.muted))
        .into_any_element()
}

fn waiting_op(board: &Board, op: &Op, c: &Colors) -> AnyElement {
    let id = op.id;
    let why = match board.waits_for(id) {
        Some(Waits::SameItems(other)) => {
            text::waits_same_items(&board.op(other).map_or_else(String::new, |o| o.name.clone()))
        }
        _ => text::WAITS_SAME_DRIVE.to_owned(),
    };
    let cancel = IconButton::new(("ops-cancel", id), Icon::Close, text::CANCEL)
        .size(metrics::STATUS_BUTTON_HEIGHT)
        .on_click(move |_, _, cx| super::cancel(id, cx));
    v_flex()
        .gap(dp(3.))
        .child(
            title_row(
                kind_icon(op.kind),
                text::doing(op.kind, &op.name),
                c.muted,
                c,
            )
            .child(cancel),
        )
        .child(under(why, c.faint))
        .into_any_element()
}

fn finished_card(id: super::OpId, end: &super::Ending, c: &Colors, cx: &App) -> AnyElement {
    let (icon, icon_color) = if end.stopped {
        (Icon::Stop, c.muted)
    } else {
        (Icon::Warning, c.danger_icon)
    };
    let dismiss = IconButton::new(("ops-dismiss", id), Icon::Close, text::DISMISS)
        .size(metrics::STATUS_BUTTON_HEIGHT)
        .on_click(move |_, _, cx| super::dismiss(id, cx));
    let lines = end.lines.iter().map(|line| {
        let (icon, color) = if line.done {
            (Icon::Check, c.accent)
        } else {
            (Icon::Close, c.danger_icon)
        };
        v_flex()
            .child(
                h_flex()
                    .gap(metrics::OPS_ICON_GAP)
                    .text_size(metrics::TEXT_SMALL)
                    .child(icon.render(metrics::OPS_ICON_SIZE, color))
                    .child(div().min_w_0().child(line.text.clone())),
            )
            .children(line.detail.clone().map(|d| under(d, c.muted)))
    });
    let retry = end.retry.as_ref().map(|retry| {
        h_flex().ml(metrics::OPS_TEXT_INSET).child(
            Button::new(("ops-retry", id))
                .label(retry.label.clone())
                .primary()
                .small()
                .on_click(move |_, window, cx| super::retry(id, window, cx)),
        )
    });
    card(c, cx)
        .child(
            h_flex()
                .gap(metrics::OPS_ICON_GAP)
                .child(icon.render(metrics::OPS_ICON_SIZE, icon_color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_medium()
                        .child(end.title.clone()),
                )
                .child(dismiss),
        )
        .child(v_flex().gap(dp(6.)).children(lines))
        .children(retry)
        .into_any_element()
}

/// The status bar's button while any card shows: "2 running · 1 waiting" and a small bar of how
/// far the running ones have got. A click shows or hides the cards in this window.
pub fn summary_button(cx: &App) -> Option<AnyElement> {
    let (running, waiting, finished, fraction) = board(cx).read(cx).summary()?;
    let c = *cx.colors();
    Some(
        h_flex()
            .flex_none()
            .gap(dp(4.))
            .child(
                h_flex()
                    .id("ops-summary")
                    .h(metrics::STATUS_BUTTON_HEIGHT)
                    .px(dp(8.))
                    .gap(dp(8.))
                    .rounded(dp(5.))
                    .text_color(c.text)
                    .hover(move |s| s.bg(c.hover))
                    .tooltip(|window, cx| Tooltip::new(text::SUMMARY_TOOLTIP).build(window, cx))
                    .on_click(|_, window, cx| {
                        window.dispatch_action(Box::new(keymap::ToggleOperations), cx);
                    })
                    .child(Icon::Copy.render(dp(12.), c.accent))
                    .child(text::summary(running, waiting, finished))
                    .when(running > 0, |this| {
                        this.child(
                            div()
                                .w(metrics::OPS_SUMMARY_BAR_WIDTH)
                                .h(metrics::USAGE_BAR_HEIGHT)
                                .rounded(dp(2.))
                                .bg(c.track)
                                .overflow_hidden()
                                .children(fraction.map(|f| {
                                    #[expect(clippy::cast_possible_truncation, reason = "0 to 1")]
                                    let f = f.clamp(0.0, 1.0) as f32;
                                    div().h_full().w(relative(f)).bg(c.accent)
                                })),
                        )
                    }),
            )
            .child(div().w(px(1.)).h(dp(14.)).mx(dp(2.)).bg(c.border))
            .into_any_element(),
    )
}

/// A window's corner cards, made once per window.
pub fn new(cx: &mut App) -> Entity<CornerCards> {
    cx.new(CornerCards::new)
}
