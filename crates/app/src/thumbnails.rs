//! The app-wide thumbnails (Phase 4 task 2): the pictures on the icons view's cards.
//!
//! Windows makes them in a helper process ([`shile_platform::thumbnails`], S8), which keeps them
//! in memory as plain pixels; this cache turns the ones being drawn into images GPUI can draw,
//! and redraws every view when new ones arrive. Files across the network have a helper of their
//! own, so a slow server's file can't hold up local ones.
//!
//! Images not drawn for a while are let go once they take more than [`IMAGE_BUDGET`], and their
//! copies on the graphics card are freed too (that happens between frames, never while one is
//! drawn, as GPUI asks).

use std::collections::HashMap;
use std::sync::Arc;

use futures::StreamExt as _;
use gpui::{App, AppContext as _, Context, Entity, Global, RenderImage};
use shile_core::thumbnails::{FileStamp, ThumbKey, Thumbnail};
use shile_platform::thumbnails::ThumbnailWorker;

/// How many bytes of images ready to draw are kept (the helper's own memory cache holds the
/// pixels as well, so this is kept smaller).
const IMAGE_BUDGET: usize = 96 * 1024 * 1024;

/// The thumbnails cache.
pub struct Thumbnails {
    /// The helpers for local files and for files across the network.
    local: Option<ThumbnailWorker>,
    network: Option<ThumbnailWorker>,
    /// Images ready to draw, by key.
    images: HashMap<ThumbKey, Shown>,
    /// How many bytes `images` hold.
    used: usize,
    /// Counts lookups, so the least recently drawn images can be found.
    clock: u64,
    /// Images let go, whose copies on the graphics card are freed after the frame.
    let_go: Vec<Arc<RenderImage>>,
}

struct Shown {
    image: Arc<RenderImage>,
    bytes: usize,
    last_drawn: u64,
}

struct GlobalThumbnails(Entity<Thumbnails>);

impl Global for GlobalThumbnails {}

impl Thumbnails {
    /// Creates the cache. Its helpers start only when the first thumbnail is asked for.
    pub fn init(cx: &mut App) {
        let cache = cx.new(|cx| {
            let (sender, mut receiver) = futures::channel::mpsc::unbounded::<()>();
            let start = |name: &str| {
                let sender = sender.clone();
                ThumbnailWorker::start(
                    name,
                    Arc::new(move |_, _| {
                        if sender.unbounded_send(()).is_err() {
                            log::debug!("a thumbnail arrived after the cache closed");
                        }
                    }),
                )
                .inspect_err(|e| log::error!("thumbnail worker {name} didn't start: {e}"))
                .ok()
            };
            let (local, network) = (start("thumbnails"), start("thumbnails-network"));
            cx.spawn(async move |this, cx| {
                while receiver.next().await.is_some() {
                    // Everything that has arrived meanwhile: one redraw covers the batch.
                    while receiver.try_recv().is_ok() {}
                    let updated = this.update(cx, |cache: &mut Thumbnails, cx| {
                        cache.free_let_go(cx);
                        cx.notify();
                    });
                    if updated.is_err() {
                        break;
                    }
                }
            })
            .detach();
            Thumbnails {
                local,
                network,
                images: HashMap::new(),
                used: 0,
                clock: 0,
                let_go: Vec::new(),
            }
        });
        cx.set_global(GlobalThumbnails(cache));
    }

    /// The app-wide cache.
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalThumbnails>().0.clone()
    }

    /// Lets every picture go: there's no window to draw them in.
    pub fn let_go(cx: &mut App) {
        Self::global(cx).update(cx, |cache, cx| {
            for worker in [&cache.local, &cache.network].into_iter().flatten() {
                worker.forget_all();
            }
            let images = std::mem::take(&mut cache.images);
            cache.let_go.extend(images.into_values().map(|s| s.image));
            cache.used = 0;
            cache.free_let_go(cx);
        });
    }

    /// A view left its folder: thumbnails still waiting are dropped, so the helpers don't go on
    /// making pictures nobody will see. Every view is then told, so what's still on screen (in
    /// another tab or window) asks again, ahead of the rest.
    pub fn forget_waiting(cx: &mut App) {
        let Some(GlobalThumbnails(cache)) = cx.try_global::<GlobalThumbnails>() else {
            return;
        };
        cache.clone().update(cx, |cache, cx| {
            for worker in [&cache.local, &cache.network].into_iter().flatten() {
                worker.forget_waiting();
            }
            cx.notify();
        });
    }

    /// The thumbnail of `file` for drawing it `wanted` real pixels big (its longer side), if
    /// Windows has made one. Otherwise it's asked for (once) and, while it's made, the same file
    /// at another size is given if one is ready; `None` means "draw the file's icon" (for now, or
    /// for good if the file has no thumbnail). `network` says whether the file is across the
    /// network.
    pub fn picture(
        &mut self,
        file: FileStamp,
        wanted: u32,
        network: bool,
    ) -> Option<Arc<RenderImage>> {
        self.picture_sized(file, wanted, network)
            .map(|picture| picture.image)
    }

    /// As [`Self::picture`], also saying whether the thumbnail is the size asked for or another
    /// one standing in while it's made (Quick Look shows a final one at its own size, without
    /// blowing it up, but stretches a stand-in so the picture doesn't jump).
    pub fn picture_sized(
        &mut self,
        file: FileStamp,
        wanted: u32,
        network: bool,
    ) -> Option<Picture> {
        let key = ThumbKey::new(file, wanted);
        self.clock += 1;
        if let Some(shown) = self.images.get_mut(&key) {
            shown.last_drawn = self.clock;
            return Some(Picture::exact(shown.image.clone()));
        }
        let worker = if network {
            self.network.as_ref()
        } else {
            self.local.as_ref()
        }?;
        match worker.cached(&key) {
            Some(Some(thumb)) => self.keep(key, &thumb).map(Picture::exact),
            // The file has no thumbnail.
            Some(None) => None,
            None => {
                worker.request(key.clone());
                self.other_size(&key).map(|image| Picture {
                    image,
                    exact: false,
                })
            }
        }
    }

    /// Makes `thumb` ready to draw and keeps it, letting the least recently drawn go if that
    /// takes more than the budget.
    fn keep(&mut self, key: ThumbKey, thumb: &Thumbnail) -> Option<Arc<RenderImage>> {
        let image = to_image(thumb)?;
        let bytes = thumb.bgra.len();
        self.used += bytes;
        self.images.insert(
            key,
            Shown {
                image: image.clone(),
                bytes,
                last_drawn: self.clock,
            },
        );
        if self.used > IMAGE_BUDGET {
            self.trim();
        }
        Some(image)
    }

    /// Lets go of the least recently drawn images until they fit in three quarters of the budget
    /// (so trimming doesn't happen on every new image).
    fn trim(&mut self) {
        let mut by_age: Vec<(u64, ThumbKey)> = self
            .images
            .iter()
            .map(|(key, shown)| (shown.last_drawn, key.clone()))
            .collect();
        by_age.sort_unstable_by_key(|(last, _)| *last);
        for (_, key) in by_age {
            if self.used <= IMAGE_BUDGET / 4 * 3 {
                break;
            }
            if let Some(shown) = self.images.remove(&key) {
                self.used -= shown.bytes;
                self.let_go.push(shown.image);
            }
        }
    }

    /// Frees the graphics card's copies of the images let go (between frames).
    fn free_let_go(&mut self, cx: &mut App) {
        for image in self.let_go.drain(..) {
            cx.drop_image(image, None);
        }
    }

    /// The same file's thumbnail at another size, if one is ready (shown while `key`'s is made):
    /// the biggest there is, which looks best whichever way it's resized.
    fn other_size(&self, key: &ThumbKey) -> Option<Arc<RenderImage>> {
        shile_core::thumbnails::SIZES
            .iter()
            .rev()
            .find_map(|&size| {
                let other = ThumbKey {
                    file: key.file.clone(),
                    size,
                };
                self.images.get(&other).map(|shown| shown.image.clone())
            })
    }
}

/// A thumbnail ready to draw.
pub struct Picture {
    pub image: Arc<RenderImage>,
    /// Made at the size asked for (not another size standing in while that's made).
    pub exact: bool,
}

impl Picture {
    fn exact(image: Arc<RenderImage>) -> Self {
        Self { image, exact: true }
    }
}

/// Wraps a thumbnail's pixels as an image GPUI can draw (both use blue-green-red-alpha order).
fn to_image(thumb: &Thumbnail) -> Option<Arc<RenderImage>> {
    if !thumb.is_whole() {
        return None;
    }
    let buffer = image::RgbaImage::from_raw(thumb.width, thumb.height, thumb.bgra.clone())?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// Calls `on_change` on a view whenever new thumbnails may have arrived.
pub fn observe<V: 'static>(
    cx: &mut Context<V>,
    mut on_change: impl FnMut(&mut V, &mut Context<V>) + 'static,
) -> gpui::Subscription {
    cx.observe(&Thumbnails::global(cx), move |view, _, cx| {
        on_change(view, cx)
    })
}
