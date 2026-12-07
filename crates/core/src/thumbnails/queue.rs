//! Which thumbnail to ask the helper for next, and what to do when a helper is lost.
//!
//! - **Newest first**: the files on screen now were asked for last, so they go first; ones
//!   scrolled past wait (or are forgotten with [`ThumbQueue::forget_waiting`]).
//! - **A few at a time**: at most `parallel` requests are with the helper at once, so the order
//!   stays Shile's.
//! - **Asked once**: a thumbnail already waiting or with the helper isn't asked for again (asking
//!   again only moves it to the front).
//! - **A helper lost** (it crashed, or hung and was stopped): every file it was working on gets
//!   a strike and is tried again **on its own**, so an innocent file isn't blamed for its
//!   neighbour. A file with [`STRIKES_OUT`] strikes is given up on (no thumbnail).

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use super::ThumbKey;

/// Strikes after which a file is given up on.
pub const STRIKES_OUT: u8 = 2;

/// A thumbnail waiting or with the helper.
#[derive(Debug)]
struct Job {
    key: ThumbKey,
    strikes: u8,
}

/// The helper's work, in order.
#[derive(Debug)]
pub struct ThumbQueue {
    parallel: usize,
    /// Waiting, the newest at the back.
    waiting: VecDeque<Job>,
    /// With the helper, by request number, with when it was sent.
    sent: HashMap<u64, (Job, Instant)>,
    next_id: u64,
}

impl ThumbQueue {
    /// A queue that keeps up to `parallel` requests with the helper (at least one).
    pub fn new(parallel: usize) -> Self {
        Self {
            parallel: parallel.max(1),
            waiting: VecDeque::new(),
            sent: HashMap::new(),
            next_id: 1,
        }
    }

    /// Asks for `key`, ahead of everything waiting. Nothing new if it's already with the helper.
    pub fn ask(&mut self, key: ThumbKey) {
        if self.sent.values().any(|(job, _)| job.key == key) {
            return;
        }
        let job = match self.waiting.iter().position(|job| job.key == key) {
            Some(at) => self.waiting.remove(at).unwrap_or(Job { key, strikes: 0 }),
            None => Job { key, strikes: 0 },
        };
        self.waiting.push_back(job);
    }

    /// Drops every waiting request (the folder changed, say). Those with the helper finish.
    pub fn forget_waiting(&mut self) {
        self.waiting.clear();
    }

    /// The next request to send now, with its number, if one may go: the newest waiting, if
    /// fewer than `parallel` are out. A file being tried again after a lost helper goes alone:
    /// only when nothing else is out, and nothing goes with it.
    pub fn next(&mut self, now: Instant) -> Option<(u64, ThumbKey)> {
        if self.sent.len() >= self.parallel || self.sent.values().any(|(job, _)| job.strikes > 0) {
            return None;
        }
        let newest = self.waiting.back()?;
        if newest.strikes > 0 && !self.sent.is_empty() {
            return None;
        }
        let job = self.waiting.pop_back()?;
        let id = self.next_id;
        self.next_id += 1;
        let key = job.key.clone();
        self.sent.insert(id, (job, now));
        Some((id, key))
    }

    /// Request `id` was answered: its key, if it was out (a stray number gives `None`).
    pub fn answered(&mut self, id: u64) -> Option<ThumbKey> {
        self.sent.remove(&id).map(|(job, _)| job.key)
    }

    /// The helper was lost with requests out: each gets a strike and waits again (to go alone),
    /// except those now struck out, which are returned (they get no thumbnail).
    pub fn helper_lost(&mut self) -> Vec<ThumbKey> {
        let mut given_up = Vec::new();
        let mut lost: Vec<(u64, Job)> = self
            .sent
            .drain()
            .map(|(id, (job, _sent_at))| (id, job))
            .collect();
        // Oldest request first, so the newest ends up at the front again.
        lost.sort_unstable_by_key(|(id, _)| *id);
        for (_, mut job) in lost {
            job.strikes += 1;
            if job.strikes >= STRIKES_OUT {
                given_up.push(job.key);
            } else {
                self.waiting.push_back(job);
            }
        }
        given_up
    }

    /// Whether a request has been out longer than `limit` (the helper is stuck).
    pub fn overdue(&self, now: Instant, limit: Duration) -> bool {
        self.sent
            .values()
            .any(|(_, sent_at)| now.saturating_duration_since(*sent_at) > limit)
    }

    /// Whether nothing is waiting or out.
    pub fn is_idle(&self) -> bool {
        self.waiting.is_empty() && self.sent.is_empty()
    }

    /// Whether anything is with the helper.
    pub fn any_out(&self) -> bool {
        !self.sent.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::thumbnails::FileStamp;
    use std::path::PathBuf;

    fn key(name: &str) -> ThumbKey {
        ThumbKey {
            file: FileStamp {
                path: PathBuf::from(name),
                modified: None,
                len: 0,
                online_only: false,
            },
            size: 64,
        }
    }

    fn name(key: &ThumbKey) -> String {
        key.file.path.to_string_lossy().into_owned()
    }

    fn take(queue: &mut ThumbQueue) -> Option<(u64, String)> {
        queue.next(Instant::now()).map(|(id, key)| (id, name(&key)))
    }

    #[test]
    fn the_newest_goes_first_a_few_at_a_time() {
        let mut queue = ThumbQueue::new(2);
        for n in ["a", "b", "c"] {
            queue.ask(key(n));
        }
        assert_eq!(take(&mut queue).map(|t| t.1).as_deref(), Some("c"));
        assert_eq!(take(&mut queue).map(|t| t.1).as_deref(), Some("b"));
        assert_eq!(take(&mut queue), None, "two out already");
        assert_eq!(queue.answered(1).map(|k| name(&k)).as_deref(), Some("c"));
        assert_eq!(take(&mut queue).map(|t| t.1).as_deref(), Some("a"));
    }

    #[test]
    fn asking_again_moves_to_the_front_without_a_second_request() {
        let mut queue = ThumbQueue::new(4);
        queue.ask(key("a"));
        queue.ask(key("b"));
        queue.ask(key("a"));
        assert_eq!(take(&mut queue).map(|t| t.1).as_deref(), Some("a"));
        queue.ask(key("a"));
        assert_eq!(take(&mut queue).map(|t| t.1).as_deref(), Some("b"));
        assert_eq!(take(&mut queue), None, "a is already out");
    }

    #[test]
    fn stray_answers_are_ignored() {
        let mut queue = ThumbQueue::new(1);
        assert_eq!(queue.answered(42), None);
    }

    #[test]
    fn forgetting_keeps_whats_out() {
        let mut queue = ThumbQueue::new(1);
        queue.ask(key("a"));
        queue.ask(key("b"));
        let (id, _) = take(&mut queue).expect("one out");
        queue.forget_waiting();
        assert!(!queue.is_idle());
        assert!(queue.answered(id).is_some());
        assert!(queue.is_idle());
    }

    #[test]
    fn after_a_lost_helper_each_file_is_tried_alone_then_given_up() {
        let mut queue = ThumbQueue::new(3);
        for n in ["bad", "fine1", "fine2"] {
            queue.ask(key(n));
        }
        while take(&mut queue).is_some() {}
        assert!(queue.helper_lost().is_empty(), "first strike: tried again");
        queue.ask(key("new"));

        // A fresh request still goes first (newest); a struck file waits until nothing is out.
        let (new_id, fresh) = take(&mut queue).expect("fresh request");
        assert_eq!(fresh, "new");
        assert_eq!(
            take(&mut queue),
            None,
            "struck files wait until nothing is out"
        );
        assert!(queue.answered(new_id).is_some());

        // The struck files, newest first ("bad" was sent first, so it's back at the front).
        assert_eq!(take(&mut queue).map(|t| t.1).as_deref(), Some("bad"));
        assert_eq!(take(&mut queue), None, "alone");
        queue.ask(key("another"));
        assert_eq!(take(&mut queue), None, "nothing goes beside a struck file");
        // It crashes the helper again: given up.
        let given_up: Vec<String> = queue.helper_lost().iter().map(name).collect();
        assert_eq!(given_up, vec!["bad".to_owned()]);
    }

    #[test]
    fn overdue_requests_are_noticed() {
        let mut queue = ThumbQueue::new(1);
        let start = Instant::now();
        queue.ask(key("a"));
        assert!(queue.next(start).is_some());
        assert!(!queue.overdue(start + Duration::from_secs(5), Duration::from_secs(10)));
        assert!(queue.overdue(start + Duration::from_secs(11), Duration::from_secs(10)));
    }
}
