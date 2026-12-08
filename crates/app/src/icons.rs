//! The app-wide cache of Windows file icons.
//!
//! Rows ask for their icon while drawing; the first ask queues it on a background icon thread
//! (`shile_platform::file_icons`) and the row shows the extension badge meanwhile. When icons
//! arrive (in batches), every view redraws with them. Each icon is fetched once: per file type, or
//! per file for programs and shortcuts.
//!
//! Per-file icons from network folders have their own thread: reading them can wait a long time on
//! a slow or vanished server, and that must never hold up icons for local folders.
//!
//! Icons are fetched at the size they're drawn in real pixels (16 × UI scale × the screen's
//! scaling; the shell keeps it up to date with [`IconCache::follow_window`]) and shrunk to exactly
//! that on the icon thread, so they stay sharp at any size. Each size is kept apart; while an icon
//! is on its way at a new size, the one at the old size is shown. The icons view asks for big
//! ones at its own sizes ([`IconCache::icon_at`]).

use std::collections::HashMap;
use std::sync::Arc;

use futures::StreamExt as _;
use gpui::{App, AppContext as _, Context, Entity, Global, RenderImage, Window};
use shile_core::icon_key::IconKey;
use shile_core::shrink::shrink_square;
use shile_platform::file_icons::{IconBitmap, IconWorker};
use shile_ui::metrics;

/// Per-file icons kept before the oldest are forgotten (each is a few KB).
const PER_FILE_LIMIT: usize = 4000;

enum Slot {
    /// Asked for, not here yet.
    Pending,
    /// Ready to draw.
    Ready(Arc<RenderImage>),
    /// Windows had none: keep showing the badge.
    Missing,
}

/// What arrives from an icon thread: the key, the size it was asked for, and the icon.
type Arrival = (IconKey, u32, Option<IconBitmap>);

/// The icon cache.
pub struct IconCache {
    /// Each key's icons, by size in real pixels.
    icons: HashMap<IconKey, Vec<(u32, Slot)>>,
    /// The size icons are drawn at now, in real pixels.
    size: u32,
    /// Icons by type, and per-file icons of local files.
    local: Option<IconWorker>,
    /// Per-file icons of files across the network.
    network: Option<IconWorker>,
    per_file: usize,
}

struct GlobalIcons(Entity<IconCache>);

impl Global for GlobalIcons {}

impl IconCache {
    /// Creates the cache and its background icon threads.
    pub fn init(cx: &mut App) {
        let cache = cx.new(|cx| {
            let (sender, mut receiver) = futures::channel::mpsc::unbounded();
            let local = start_worker("file-icons", sender.clone());
            let network = start_worker("file-icons-network", sender);
            cx.spawn(async move |this, cx| {
                while let Some(first) = receiver.next().await {
                    // Take everything that has arrived, so one redraw covers the whole batch.
                    let mut batch = vec![first];
                    while let Ok(more) = receiver.try_recv() {
                        batch.push(more);
                    }
                    if this
                        .update(cx, |cache: &mut IconCache, cx| cache.store(batch, cx))
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
            IconCache {
                icons: HashMap::new(),
                size: 16,
                local,
                network,
                per_file: 0,
            }
        });
        cx.set_global(GlobalIcons(cache));
    }

    /// The app-wide cache.
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalIcons>().0.clone()
    }

    /// Lets every icon go: there's no window to draw them in.
    pub fn let_go(cx: &mut App) {
        Self::global(cx).update(cx, |cache, _| {
            cache.icons = HashMap::new();
            cache.per_file = 0;
        });
    }

    /// Keeps the icon size in step with how `window` is drawn (UI scale and screen scaling).
    /// Called as the window draws; views redraw (and ask again) when the size changes.
    pub fn follow_window(&mut self, window: &Window, cx: &mut Context<Self>) {
        let real = metrics::to_px(metrics::ICON_SIZE, window) * window.scale_factor();
        let size = (f32::from(real).round() as u32).clamp(8, 256);
        if size != self.size {
            self.size = size;
            cx.notify();
        }
    }

    /// The icon for `key` if it's ready; otherwise asks for it (once) and returns `None`, or the
    /// same icon at another size while this one is on its way. `network` says whether the file is
    /// across the network (see the module notes).
    pub fn icon(&mut self, key: &IconKey, network: bool) -> Option<Arc<RenderImage>> {
        self.icon_at(key, network, self.size)
    }

    /// The same as [`Self::icon`], at `size` real pixels instead of the rows' size (the icons
    /// view's big icons; pass one of a few sizes, such as
    /// [`shile_core::thumbnails::size_for`]'s, so the cache doesn't fill with near repeats).
    pub fn icon_at(&mut self, key: &IconKey, network: bool, size: u32) -> Option<Arc<RenderImage>> {
        if let Some(sizes) = self.icons.get(key) {
            match sizes.iter().find(|(s, _)| *s == size) {
                Some((_, Slot::Ready(image))) => return Some(image.clone()),
                Some((_, Slot::Missing)) => return None,
                Some((_, Slot::Pending)) => return any_ready(sizes),
                None => {}
            }
        }
        let worker = match key {
            IconKey::File(_) if network => self.network.as_ref(),
            _ => self.local.as_ref(),
        }?;
        if matches!(key, IconKey::File(_)) {
            self.per_file += 1;
            if self.per_file > PER_FILE_LIMIT {
                self.icons.retain(|k, _| matches!(k, IconKey::Extension(_)));
                self.per_file = 1;
            }
        }
        worker.request(key.clone(), size);
        let sizes = self.icons.entry(key.clone()).or_default();
        sizes.push((size, Slot::Pending));
        any_ready(sizes)
    }

    fn store(&mut self, batch: Vec<Arrival>, cx: &mut Context<Self>) {
        for (key, size, bitmap) in batch {
            let slot = bitmap.and_then(to_image).map_or(Slot::Missing, Slot::Ready);
            let sizes = self.icons.entry(key).or_default();
            match sizes.iter_mut().find(|(s, _)| *s == size) {
                Some(entry) => entry.1 = slot,
                None => sizes.push((size, slot)),
            }
        }
        cx.notify();
    }
}

/// The icon at any size that's ready, if one is.
fn any_ready(sizes: &[(u32, Slot)]) -> Option<Arc<RenderImage>> {
    sizes.iter().find_map(|(_, slot)| match slot {
        Slot::Ready(image) => Some(image.clone()),
        _ => None,
    })
}

/// Starts an icon thread called `name` that sends what it finds to `sender`, shrunk to the size
/// asked for (on that thread). `None` (icons show as badges) if the thread can't start.
fn start_worker(
    name: &str,
    sender: futures::channel::mpsc::UnboundedSender<Arrival>,
) -> Option<IconWorker> {
    let started = IconWorker::start(
        name,
        Box::new(move |key, size, icon| {
            let icon = icon.map(|bitmap| {
                let (bgra, width, height) =
                    shrink_square(&bitmap.bgra, bitmap.width, bitmap.height, size);
                IconBitmap {
                    width,
                    height,
                    bgra,
                }
            });
            if sender.unbounded_send((key, size, icon)).is_err() {
                log::debug!("icon arrived after the cache closed");
            }
        }),
    );
    started
        .inspect_err(|e| log::error!("icon thread {name} didn't start: {e}"))
        .ok()
}

/// Wraps icon pixels as an image GPUI can draw (both use blue-green-red-alpha byte order).
fn to_image(bitmap: IconBitmap) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(bitmap.width, bitmap.height, bitmap.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}
