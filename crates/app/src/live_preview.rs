//! Live previews by Windows' own previewers (Phase 4 task 4): PDF, Word, Excel, Outlook mail and
//! the like, shown in the preview pane by the preview helper (`platform::preview_handlers`),
//! whose window sits inside Shile's over the pane's box.
//!
//! A window drawn by the helper can't be drawn over, so each frame works out where every live box
//! is and whether anything of Shile's (a menu, a dialog) is drawn over it:
//!
//! 1. The box ([`crate::explorer::preview_content::render_live`]) reports itself while painting
//!    ([`drawn`]), with a hit-test area.
//! 2. Every window's frame ([`frame_started`], from the shell) makes sure a check follows it.
//! 3. Once the frame is on screen, the check asks GPUI whether the box's area is covered at a
//!    grid of points ([`shile_core::preview_host::cover_samples`]): covered anywhere, the
//!    helper's window is hidden until it's clear. Boxes not drawn this frame (another file
//!    selected, the pane hidden, another tab) are closed. [`SlotTracker`] turns all that into the
//!    few messages that change something.
//!
//! The helper's answers come back here; a lost helper (crashed, or stopped for being stuck) is
//! started again by the next frame, and a file that takes it down twice isn't tried again.

use std::collections::HashMap;

use futures::StreamExt as _;
use gpui::{
    App, AppContext as _, Bounds, Entity, Global, Hitbox, Hsla, Pixels, Rgba, Window, point, px,
};
use shile_core::preview_host::cover_samples;
use shile_core::preview_host::protocol::{Colours, PixelRect, Placement};
use shile_core::preview_host::slots::{LiveFile, SlotTracker, Status, Want};
use shile_platform::preview_handlers::{HostEvent, PreviewHost};

/// The grid of points checked over a box for anything drawn on top.
const SAMPLES_ACROSS: u32 = 6;
const SAMPLES_DOWN: u32 = 8;

/// The live previews of every window.
pub struct LivePreviews {
    host: Option<PreviewHost>,
    tracker: SlotTracker,
    /// What each window drew in its last frame, by window.
    frames: HashMap<u64, Drawn>,
    _closed: gpui::Subscription,
}

#[derive(Default)]
struct Drawn {
    boxes: Vec<DrawnBox>,
    check_due: bool,
}

/// A live box as painted.
struct DrawnBox {
    slot: u64,
    file: LiveFile,
    bounds: Bounds<Pixels>,
    /// The part of `bounds` not scrolled out of view.
    visible: Bounds<Pixels>,
    hitbox: Hitbox,
    colours: Colours,
}

struct GlobalLivePreviews(Entity<LivePreviews>);

impl Global for GlobalLivePreviews {}

impl LivePreviews {
    /// Sets up the keeper (the helper starts with the first live preview).
    pub fn init(cx: &mut App) {
        let keeper = cx.new(|cx| {
            let (sender, mut receiver) = futures::channel::mpsc::unbounded();
            let host = PreviewHost::start(std::sync::Arc::new(move |event| {
                if sender.unbounded_send(event).is_err() {
                    log::debug!("the preview helper spoke after Shile closed");
                }
            }))
            .inspect_err(|e| log::error!("the preview helper's thread didn't start: {e}"))
            .ok();
            cx.spawn(async move |this, cx| {
                while let Some(event) = receiver.next().await {
                    let updated = this.update(cx, |keeper: &mut LivePreviews, cx| {
                        let changed = match &event {
                            HostEvent::Reply(reply) => keeper.tracker.reply(reply),
                            HostEvent::Lost => {
                                log::warn!("the preview helper ended; previews start again");
                                keeper.tracker.helper_lost();
                                true
                            }
                        };
                        if changed {
                            cx.refresh_windows();
                        }
                    });
                    if updated.is_err() {
                        break;
                    }
                }
            })
            .detach();
            let closed = cx.on_window_closed(|cx, window| {
                LivePreviews::global(cx).update(cx, |keeper, _| {
                    keeper.frames.remove(&window.as_u64());
                    let commands = keeper.tracker.forget_group(window.as_u64());
                    keeper.send(commands);
                });
            });
            LivePreviews {
                host,
                tracker: SlotTracker::new(),
                frames: HashMap::new(),
                _closed: closed,
            }
        });
        cx.set_global(GlobalLivePreviews(keeper));
    }

    /// The keeper.
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalLivePreviews>().0.clone()
    }

    /// How `slot`'s live preview of `file` is doing (`None`: not asked for yet).
    pub fn status(&self, slot: u64, file: &LiveFile) -> Option<Status> {
        self.tracker.status(slot, file)
    }

    fn send(&self, commands: Vec<shile_core::preview_host::protocol::Command>) {
        if let Some(host) = &self.host {
            host.send(commands);
        }
    }
}

/// Called as a window's frame starts: if it has live previews, they're checked after it.
pub fn frame_started(window: &Window, cx: &mut App) {
    let id = window_key(window);
    let keeper = LivePreviews::global(cx);
    let due = keeper.update(cx, |keeper, _| {
        if !keeper.tracker.has_open(id) {
            return false;
        }
        let drawn = keeper.frames.entry(id).or_default();
        !std::mem::replace(&mut drawn.check_due, true)
    });
    if due {
        window.on_next_frame(check);
    }
}

/// A live box: which preview place it is, what it shows, and the colours around it.
pub struct LiveBox {
    pub slot: u64,
    pub file: LiveFile,
    pub background: Hsla,
    pub text: Hsla,
}

/// Called by a live box as it paints: `bounds` is where the previewer goes, `hitbox` its
/// hit-test area.
pub fn drawn(
    live: LiveBox,
    bounds: Bounds<Pixels>,
    hitbox: Hitbox,
    window: &mut Window,
    cx: &mut App,
) {
    let id = window_key(window);
    let visible = window.content_mask().bounds.intersect(&bounds);
    let colours = Colours {
        background: colour_ref(live.background),
        text: colour_ref(live.text),
    };
    let LiveBox { slot, file, .. } = live;
    let due = LivePreviews::global(cx).update(cx, |keeper, _| {
        let drawn = keeper.frames.entry(id).or_default();
        drawn.boxes.push(DrawnBox {
            slot,
            file,
            bounds,
            visible,
            hitbox,
            colours,
        });
        !std::mem::replace(&mut drawn.check_due, true)
    });
    if due {
        window.on_next_frame(check);
    }
}

/// After a frame is on screen: places, hides, opens and closes the window's live previews.
fn check(window: &mut Window, cx: &mut App) {
    let id = window_key(window);
    let keeper = LivePreviews::global(cx);
    let boxes = keeper.update(cx, |keeper, _| {
        let drawn = keeper.frames.entry(id).or_default();
        drawn.check_due = false;
        std::mem::take(&mut drawn.boxes)
    });
    let Some(parent) = crate::shell::native_window(window) else {
        return;
    };
    let scale = window.scale_factor();
    let wants: Vec<Want> = boxes
        .into_iter()
        .map(|b| {
            let visible = (
                f32::from(b.visible.origin.x),
                f32::from(b.visible.origin.y),
                f32::from(b.visible.size.width),
                f32::from(b.visible.size.height),
            );
            let seen = visible.2 >= 1.0 && visible.3 >= 1.0;
            let covered = seen
                && cover_samples(visible, SAMPLES_ACROSS, SAMPLES_DOWN)
                    .into_iter()
                    .any(|(x, y)| !b.hitbox.is_hovered_at(point(px(x), px(y)), window));
            Want {
                slot: b.slot,
                file: b.file,
                parent: parent.0 as i64,
                colours: b.colours,
                placement: Placement {
                    rect: real_pixels(b.bounds, scale),
                    clip: real_pixels(b.visible, scale),
                    shown: seen && !covered,
                },
            }
        })
        .collect();
    keeper.update(cx, |keeper, _| {
        let commands = keeper.tracker.frame(id, wants);
        keeper.send(commands);
    });
}

fn window_key(window: &Window) -> u64 {
    window.window_handle().window_id().as_u64()
}

/// A rectangle of the window in real pixels (GPUI's are scaled for the screen).
fn real_pixels(bounds: Bounds<Pixels>, scale: f32) -> PixelRect {
    let left = (f32::from(bounds.origin.x) * scale).round() as i32;
    let top = (f32::from(bounds.origin.y) * scale).round() as i32;
    let right = (f32::from(bounds.origin.x + bounds.size.width) * scale).round() as i32;
    let bottom = (f32::from(bounds.origin.y + bounds.size.height) * scale).round() as i32;
    PixelRect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}

/// A colour as Windows writes it (`0x00BBGGRR`).
fn colour_ref(colour: Hsla) -> u32 {
    let rgba = Rgba::from(colour);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    byte(rgba.r) | (byte(rgba.g) << 8) | (byte(rgba.b) << 16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    #[test]
    fn rectangles_become_real_pixels_without_gaps() {
        let bounds = Bounds::new(point(px(10.5), px(20.)), size(px(100.), px(50.25)));
        assert_eq!(
            real_pixels(bounds, 1.5),
            PixelRect {
                x: 16,
                y: 30,
                width: 150,
                height: 75
            }
        );
    }

    #[test]
    fn colours_are_written_blue_green_red() {
        let red = Hsla::from(Rgba {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        });
        assert_eq!(colour_ref(red), 0x0000_00ff);
    }
}
