//! Dragging files out of Shile (Phase 3 task 9b): file list rows (the selection) and tree
//! folders start **Windows' own drag**, as Explorer's do ([`shile_platform::drag_source`]), so
//! they can be dropped on Explorer, the desktop, other programs, other Shile windows, or another
//! place in the same window (which takes them through [`super::incoming`], like any drop).
//!
//! GPUI notices the drag (the mouse moved a couple of pixels with the button down, about what
//! Windows itself requires); [`draggable`] then hands it over **from a task of its own**,
//! outside any use of the app's state: Windows runs the drag in a loop of its own until the
//! button comes up, and Shile's windows must be free to answer it meanwhile (draw, highlight a
//! folder, take the drop). On the way:
//!
//! 1. GPUI's own drag is stopped, and the items are read (a list's selection at that moment);
//! 2. a helper thread looks them up (that reads the disk, or the network);
//! 3. if the button is still down, Windows' drag starts. If it came up meanwhile, nothing
//!    happens.
//!
//! A **right-button** drag starts the same way (GPUI only notices left-button drags, so
//! [`draggable`] watches for the right button pressed and the mouse moved a few pixels itself);
//! wherever it's let go asks what to do (Explorer's menu; Shile's own is
//! [`super::drop_menu`]).
//!
//! Items **packed in an archive** are unpacked before step 2 ([`Dragged::Packed`]), and can only be
//! copied. If that took a while and the button came up, a notice says they can be dragged now.
//!
//! Shile never deletes anything after a drag (S1): wherever the items are moved to, that place
//! moves them.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use futures::channel::oneshot;
use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Div, InteractiveElement as _, IntoElement,
    MouseButton, MouseMoveEvent, Pixels, Point, Render, Stateful, StatefulInteractiveElement as _,
    Window, px,
};
use shile_core::drop_effect::{self, Effects};
use shile_platform::drag_source::{self, Button, DragError};

use crate::file_ops::{self, notices::Notice};
use crate::strings::archives::READY_TO_DRAG;
use crate::strings::drag_drop as text;

/// What a drag carries.
pub enum Dragged {
    /// These items.
    Files(Vec<PathBuf>),
    /// Items being unpacked from an archive: where they are, once they are (nothing: it was
    /// stopped or failed, and has said so).
    Packed(oneshot::Receiver<Vec<PathBuf>>),
}

/// What a drag from an element carries, read as Windows' drag is about to start (`None`: no drag).
type Take = Rc<dyn Fn(&mut Window, &mut App) -> Option<Dragged>>;

/// Unpacking for a drag that went on longer than this says when it's done, if the button came up.
const A_WHILE: Duration = Duration::from_secs(1);

/// GPUI's value for a drag that becomes Windows' one.
struct DragOut {
    take: Take,
}

/// Lets the user drag `element` out (to anywhere, Shile included): `take` gives the items, read
/// as the drag starts (so a list's selection is the one at that moment).
pub fn draggable(
    element: Stateful<Div>,
    take: impl Fn(&mut Window, &mut App) -> Option<Dragged> + 'static,
) -> Stateful<Div> {
    let take: Take = Rc::new(take);
    let drag = DragOut { take: take.clone() };
    element
        .on_drag(drag, |drag, _, window, cx| {
            let take = drag.take.clone();
            let handle = window.window_handle();
            cx.spawn(async move |cx| hand_over(handle, take, Button::Left, cx).await)
                .detach();
            // GPUI draws this under the mouse until its drag is stopped: nothing (Windows draws
            // the picture).
            cx.new(|_| Nothing)
        })
        .on_mouse_down(MouseButton::Right, move |event, _, _| {
            RIGHT_PRESS.with_borrow_mut(|press| *press = Some((event.position, take.clone())));
        })
        // Let go anywhere (on this element or off it), the press is over.
        .on_mouse_up(MouseButton::Right, |_, _, _| forget_right_press())
        .on_mouse_up_out(MouseButton::Right, |_, _, _| forget_right_press())
        .on_mouse_move(|event: &MouseMoveEvent, window, cx| {
            let take = RIGHT_PRESS.with_borrow_mut(|press| {
                let (start, _) = press.as_ref()?;
                if event.pressed_button != Some(MouseButton::Right) {
                    *press = None;
                    return None;
                }
                let moved = event.position - *start;
                if moved.x.abs().max(moved.y.abs()) < RIGHT_DRAG_DISTANCE {
                    return None;
                }
                press.take().map(|(_, take)| take)
            });
            if let Some(take) = take {
                let handle = window.window_handle();
                cx.spawn(async move |cx| hand_over(handle, take, Button::Right, cx).await)
                    .detach();
            }
        })
}

fn forget_right_press() {
    RIGHT_PRESS.with_borrow_mut(|press| *press = None);
}

thread_local! {
    /// Where the right button went down on a draggable element, and what that element would
    /// drag, while it's down. Kept outside the element, which may be drawn again meanwhile.
    static RIGHT_PRESS: RefCell<Option<(Point<Pixels>, Take)>> = const { RefCell::new(None) };
}

/// How far the mouse moves with the right button down before it's a drag (about Windows' own
/// distance, as GPUI uses for the left button).
const RIGHT_DRAG_DISTANCE: Pixels = px(3.);

/// Stops GPUI's drag in `handle`'s window (a left-button one) and runs Windows' with what `take`
/// gives, made with `button`.
async fn hand_over(handle: AnyWindowHandle, take: Take, button: Button, cx: &mut AsyncApp) {
    let started = cx.update_window(handle, |_, window, cx| {
        // If GPUI's drag already ended, the button came up: no drag.
        let gpui_drag = button == Button::Left && !cx.stop_active_drag(window);
        if gpui_drag || !drag_source::button_down(button) {
            return None;
        }
        let native = crate::shell::native_window(window)?;
        Some((native, take(window, cx)?))
    });
    let Ok(Some((native, dragged))) = started else {
        return;
    };
    let (paths, allowed) = match dragged {
        Dragged::Files(paths) => {
            let allowed = drop_effect::offered(&paths);
            (paths, allowed)
        }
        Dragged::Packed(unpacking) => {
            let started = Instant::now();
            let Ok(paths) = unpacking.await else { return };
            if !drag_source::button_down(button) {
                if started.elapsed() > A_WHILE {
                    tell(handle, &Notice::info(READY_TO_DRAG.to_owned()), cx);
                }
                return;
            }
            (paths, Effects::COPY_ONLY)
        }
    };
    let looking = cx.background_spawn(async move { drag_source::find_items(&paths) });
    let problem = match looking.await {
        // Not inside any update of the app: Shile's windows answer the drag meanwhile.
        Ok(items) if drag_source::button_down(button) => {
            match drag_source::drag_files(native, &items, allowed) {
                Ok(effect) => {
                    log::debug!("files dragged out: {effect:?}");
                    None
                }
                // The drag ran; the program it was dropped on may have failed: nothing of
                // Shile's to report.
                Err(e) => {
                    log::warn!("a drag out of Shile ended in an error: {e:?}");
                    None
                }
            }
        }
        // Let go while the items were looked up.
        Ok(_) => None,
        Err(DragError::TooLong) => Some(text::TOO_LONG_TO_DRAG),
        Err(e) => {
            log::warn!("couldn't drag: {e:?}");
            Some(text::CANT_DRAG)
        }
    };
    if let Some(problem) = problem {
        tell(handle, &Notice::plain(problem), cx);
    }
}

fn tell(handle: AnyWindowHandle, notice: &Notice, cx: &mut AsyncApp) {
    let told = cx.update_window(handle, |_, window, cx| file_ops::tell(notice, window, cx));
    if told.is_err() {
        log::debug!("a drag ended after its window closed");
    }
}

/// The empty picture GPUI holds for the moment before Windows' drag takes over.
struct Nothing;

impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}
