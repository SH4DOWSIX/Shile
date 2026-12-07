//! Opening a place by resting a drag on it: files held still over a tab for a moment switch to
//! that tab, so they can be dropped anywhere in its folder (as a browser does with its tabs).
//!
//! A zone that can be opened this way carries [`super::zones::Zone::on_rest`]. Windows asks
//! about the drag again and again while it's over a window, even while the mouse is still
//! (`super::incoming`); [`Resting`] times how long it has stayed on one zone and says when to
//! open it: once, after [`REST_DELAY`]. Moving to another zone starts the count again; staying
//! on the same zone never opens it twice.

use std::time::{Duration, Instant};

use gpui::ElementId;

/// How long a drag rests on a zone before it opens.
pub const REST_DELAY: Duration = Duration::from_millis(600);

/// The zone the drag is resting on, since when, and whether it has opened.
#[derive(Debug, Default)]
pub struct Resting {
    on: Option<(ElementId, Instant, bool)>,
}

impl Resting {
    /// The drag is over the zone `id` (`None`: over no zone) at `now`. Whether to open it now.
    pub fn at(&mut self, id: Option<&ElementId>, now: Instant) -> bool {
        let Some(id) = id else {
            self.on = None;
            return false;
        };
        match &mut self.on {
            Some((on, since, opened)) if on == id => {
                if !*opened && now.duration_since(*since) >= REST_DELAY {
                    *opened = true;
                    return true;
                }
                false
            }
            _ => {
                self.on = Some((id.clone(), now, false));
                false
            }
        }
    }

    /// The drag left or was dropped.
    pub fn clear(&mut self) {
        self.on = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zone_opens_once_after_the_drag_rests_on_it() {
        let (a, b): (ElementId, ElementId) = ("a".into(), "b".into());
        let start = Instant::now();
        let later = |ms| start + Duration::from_millis(ms);
        let mut resting = Resting::default();
        assert!(!resting.at(Some(&a), start));
        assert!(!resting.at(Some(&a), later(300)));
        assert!(resting.at(Some(&a), later(600)), "rested long enough");
        assert!(!resting.at(Some(&a), later(2000)), "only once");
        // Another zone starts the count again.
        assert!(!resting.at(Some(&b), later(2100)));
        assert!(!resting.at(Some(&b), later(2400)));
        assert!(resting.at(Some(&b), later(2700)));
        // Passing over nothing, then back: counted afresh.
        assert!(!resting.at(None, later(2800)));
        assert!(!resting.at(Some(&a), later(2900)));
        assert!(resting.at(Some(&a), later(3500)));
        resting.clear();
        assert!(!resting.at(Some(&a), later(3600)));
    }
}
