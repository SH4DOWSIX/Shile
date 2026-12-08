//! Thumbnails kept in memory, up to a budget of bytes; the least recently used go first.
//!
//! A file Windows has no thumbnail for is remembered too (as `None`), so it isn't asked about
//! again until it changes. [`ThumbCache::nearest`] finds another size of the same file to show
//! while the right one is being made (when the grid is zoomed).
//!
//! Nothing is kept on disk: Windows already keeps its own thumbnail cache, which the helper reads
//! first, so a thumbnail made once comes back quickly even after Shile restarts (S10: no extra
//! files).

use std::collections::HashMap;
use std::sync::Arc;

use super::{FileStamp, ThumbKey, Thumbnail};

/// The default budget: 192 MB, about 750 thumbnails of 256 × 256.
pub const DEFAULT_BUDGET: usize = 192 * 1024 * 1024;

/// What a "no thumbnail" answer counts as against the budget.
const EMPTY_COST: usize = 64;

/// One file's thumbnail at one size: the pixels, or `None` if Windows has none.
pub type Cached = Option<Arc<Thumbnail>>;

/// Thumbnails in memory.
#[derive(Debug)]
pub struct ThumbCache {
    budget: usize,
    used: usize,
    /// Each file's sizes, with when each was last used.
    files: HashMap<FileStamp, Vec<Slot>>,
    /// Counts uses, to tell which was used least recently.
    clock: u64,
}

#[derive(Debug)]
struct Slot {
    size: u32,
    thumb: Cached,
    used_at: u64,
}

impl Slot {
    fn cost(&self) -> usize {
        self.thumb.as_ref().map_or(EMPTY_COST, |t| t.bgra.len())
    }
}

impl Default for ThumbCache {
    fn default() -> Self {
        Self::new(DEFAULT_BUDGET)
    }
}

impl ThumbCache {
    /// An empty cache holding up to `budget` bytes of pixels.
    pub fn new(budget: usize) -> Self {
        Self {
            budget,
            used: 0,
            files: HashMap::new(),
            clock: 0,
        }
    }

    /// Forgets everything.
    pub fn clear(&mut self) {
        self.files = HashMap::new();
        self.used = 0;
    }

    /// The thumbnail for `key`, if it's been made: `Some(None)` means Windows has none.
    pub fn get(&mut self, key: &ThumbKey) -> Option<Cached> {
        self.clock += 1;
        let now = self.clock;
        let slot = self
            .files
            .get_mut(&key.file)?
            .iter_mut()
            .find(|slot| slot.size == key.size)?;
        slot.used_at = now;
        Some(slot.thumb.clone())
    }

    /// Another size of the same file to show meanwhile: the closest one at least as big as asked,
    /// else the biggest smaller one. Doesn't count as a use.
    pub fn nearest(&self, key: &ThumbKey) -> Option<Arc<Thumbnail>> {
        let slots = self.files.get(&key.file)?;
        let made = || {
            slots
                .iter()
                .filter_map(|s| Some((s.size, s.thumb.as_ref()?)))
        };
        made()
            .filter(|(size, _)| *size >= key.size)
            .min_by_key(|(size, _)| *size)
            .or_else(|| made().max_by_key(|(size, _)| *size))
            .map(|(_, thumb)| Arc::clone(thumb))
    }

    /// Keeps `thumb` for `key` (replacing what was there), dropping the least recently used
    /// thumbnails if the budget is passed. A thumbnail bigger than the whole budget isn't kept.
    pub fn put(&mut self, key: ThumbKey, thumb: Cached) {
        self.clock += 1;
        let slot = Slot {
            size: key.size,
            thumb,
            used_at: self.clock,
        };
        if slot.cost() > self.budget {
            return;
        }
        let slots = self.files.entry(key.file).or_default();
        if let Some(old) = slots.iter().position(|s| s.size == slot.size) {
            self.used -= slots.swap_remove(old).cost();
        }
        self.used += slot.cost();
        slots.push(slot);
        self.shrink_to(self.budget);
    }

    /// Bytes of pixels held.
    pub fn used(&self) -> usize {
        self.used
    }

    /// Drops the least recently used thumbnails until at most `limit` bytes are held. Dropping a
    /// few extra at once (down to 90 %) keeps this from running on every new thumbnail.
    fn shrink_to(&mut self, limit: usize) {
        if self.used <= limit {
            return;
        }
        let target = limit / 10 * 9;
        // The one just put or used (the clock's latest) always stays.
        let mut ages: Vec<(u64, usize)> = self
            .files
            .values()
            .flatten()
            .filter(|s| s.used_at != self.clock)
            .map(|s| (s.used_at, s.cost()))
            .collect();
        ages.sort_unstable();
        // The newest use that goes: everything used at or before it is dropped.
        let mut freed = 0;
        let mut cutoff = 0;
        for (used_at, cost) in ages {
            if self.used - freed <= target {
                break;
            }
            freed += cost;
            cutoff = used_at;
        }
        self.files.retain(|_, slots| {
            slots.retain(|s| s.used_at > cutoff);
            !slots.is_empty()
        });
        self.used = self.files.values().flatten().map(Slot::cost).sum();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn file(name: &str) -> FileStamp {
        FileStamp {
            path: PathBuf::from(name),
            modified: None,
            len: 1,
            online_only: false,
        }
    }

    fn key(name: &str, size: u32) -> ThumbKey {
        ThumbKey {
            file: file(name),
            size,
        }
    }

    /// A thumbnail of `bytes` bytes.
    fn thumb(bytes: usize) -> Cached {
        Some(Arc::new(Thumbnail {
            width: 1,
            height: 1,
            bgra: vec![0; bytes],
        }))
    }

    #[test]
    fn keeps_what_it_is_given() {
        let mut cache = ThumbCache::new(1000);
        assert_eq!(cache.get(&key("a", 32)), None);
        cache.put(key("a", 32), thumb(100));
        cache.put(key("b", 32), None);
        assert_eq!(cache.get(&key("a", 32)), Some(thumb(100)));
        assert_eq!(cache.get(&key("b", 32)), Some(None), "remembered as none");
        assert_eq!(
            cache.get(&key("a", 48)),
            None,
            "another size isn't made yet"
        );
        assert_eq!(cache.used(), 100 + EMPTY_COST);
    }

    #[test]
    fn replacing_doesnt_count_twice() {
        let mut cache = ThumbCache::new(1000);
        cache.put(key("a", 32), thumb(100));
        cache.put(key("a", 32), thumb(200));
        assert_eq!(cache.used(), 200);
    }

    #[test]
    fn the_least_recently_used_go_first() {
        let mut cache = ThumbCache::new(1000);
        cache.put(key("old", 32), thumb(400));
        cache.put(key("used", 32), thumb(400));
        cache.put(key("new", 32), thumb(100));
        // "old" was put before "used", but "used" was looked at since.
        assert!(cache.get(&key("used", 32)).is_some());
        cache.put(key("newest", 32), thumb(300));
        assert_eq!(cache.get(&key("old", 32)), None);
        assert!(cache.get(&key("used", 32)).is_some());
        assert!(cache.get(&key("newest", 32)).is_some());
        assert!(cache.used() <= 1000);
    }

    #[test]
    fn clearing_forgets_everything_and_it_fills_again() {
        let mut cache = ThumbCache::new(1000);
        cache.put(key("a", 32), thumb(400));
        cache.clear();
        assert_eq!((cache.used(), cache.get(&key("a", 32))), (0, None));
        cache.put(key("a", 32), thumb(400));
        assert_eq!(cache.used(), 400);
    }

    #[test]
    fn a_thumbnail_bigger_than_the_budget_isnt_kept() {
        let mut cache = ThumbCache::new(100);
        cache.put(key("a", 32), thumb(50));
        cache.put(key("huge", 32), thumb(500));
        assert_eq!(cache.get(&key("huge", 32)), None);
        assert!(cache.get(&key("a", 32)).is_some(), "nothing dropped for it");
    }

    #[test]
    fn the_one_just_put_always_stays() {
        let mut cache = ThumbCache::new(100);
        cache.put(key("a", 32), thumb(10));
        cache.put(key("big", 32), thumb(95));
        assert!(cache.get(&key("big", 32)).is_some());
        assert_eq!(cache.get(&key("a", 32)), None);
    }

    #[test]
    fn nearest_prefers_the_next_bigger_size() {
        let mut cache = ThumbCache::new(10_000);
        cache.put(key("a", 64), thumb(64));
        cache.put(key("a", 256), thumb(256));
        cache.put(key("a", 512), thumb(512));
        cache.put(key("a", 96), None);
        let size = |t: Option<Arc<Thumbnail>>| t.map(|t| t.bgra.len());
        assert_eq!(size(cache.nearest(&key("a", 128))), Some(256));
        assert_eq!(size(cache.nearest(&key("a", 768))), Some(512));
        assert_eq!(size(cache.nearest(&key("a", 32))), Some(64));
        assert_eq!(size(cache.nearest(&key("b", 32))), None);
    }
}
