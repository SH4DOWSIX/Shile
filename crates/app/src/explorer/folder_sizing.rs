//! Folder sizes in the details list's Size column (Phase 4 task 7): once a folder is listed, each
//! folder in it is measured on a helper thread of this view's own, one after another in the list's
//! order, and its size shows in its row as it arrives ("…" until then). Measuring reads folder
//! listings only ([`shile_core::measure`]): no file is opened.
//!
//! Sizes go into the app-wide memory ([`crate::folder_sizes`]), so a folder measured lately isn't
//! measured again for a while ([`shile_core::folder_sizes::FRESH_FOR`]); its old size shows while
//! a changed one is measured again. A folder counts as changed when the folder watcher reports it
//! (it's refreshed in a merge), when Shile's own file operations touch anything inside it, and on
//! F5. Sorted by size, the list is sorted again once every folder is measured (not as each one
//! arrives, so rows don't jump about meanwhile). Leaving the folder stops the measuring.
//!
//! Folders shown inside folders opened in the list ([`super::inline_folders`]) are measured too,
//! once their folder is listed; the view knows each size by the folder's path below the one shown
//! ([`size_key`]), so two folders with the same name never share one.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Instant;

use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedSender;
use gpui::{Context, Task};
use shile_core::folder_sizes::{self as sizes, FolderSize, SharedSizes};
use shile_core::format;
use shile_core::loader::Status;
use shile_core::{Entry, measure};
use shile_platform::WindowsFs;

use super::ExplorerView;
use crate::file_ops::ChangedFolders;
use crate::folder_sizes;

/// A folder to measure: `entry`, directly in `dir`.
struct Work {
    turn: u64,
    stop: Arc<AtomicBool>,
    dir: PathBuf,
    entry: Entry,
    /// What the view knows it by ([`size_key`]).
    key: String,
}

/// A folder measured: its lookup key and size, for the folder shown in `turn`.
struct News {
    turn: u64,
    key: String,
    size: FolderSize,
}

/// What the view knows a folder's size by: its path below the folder shown, in lowercase.
fn size_key(entry: &Entry) -> String {
    sizes::name_key(&entry.relative_path().to_string_lossy())
}

/// A view's folder sizes.
pub(super) struct Sizing {
    /// The folder whose folders are measured (`None`: none are, sizes off or nothing listed).
    dir: Option<PathBuf>,
    /// The sizes known in it (and in folders opened in the list), by [`size_key`].
    shown: HashMap<String, FolderSize>,
    /// The folders waiting to be measured or being measured, by [`size_key`].
    waiting: HashSet<String>,
    /// Counts the folders measured in: news from an earlier one is old.
    turn: u64,
    /// Set to stop the measuring of the folder left.
    stop: Arc<AtomicBool>,
    /// The helper thread's to-do list (started with the first folder to measure).
    work: Option<mpsc::Sender<Work>>,
    news: UnboundedSender<News>,
    memory: SharedSizes,
}

impl Drop for Sizing {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// A view's folder sizes, and the task bringing measured sizes to it.
pub(super) fn connect(cx: &mut Context<ExplorerView>) -> (Sizing, Task<()>) {
    let (news, mut arrived) = futures::channel::mpsc::unbounded::<News>();
    let delivery = cx.spawn(async move |view, cx| {
        while let Some(news) = arrived.next().await {
            if view
                .update(cx, |view, cx| view.size_measured(news, cx))
                .is_err()
            {
                break;
            }
        }
    });
    let sizing = Sizing {
        dir: None,
        shown: HashMap::new(),
        waiting: HashSet::new(),
        turn: 0,
        stop: Arc::new(AtomicBool::new(false)),
        work: None,
        news,
        memory: folder_sizes::shared(cx),
    };
    (sizing, delivery)
}

impl Sizing {
    /// The Size column's text for `entry`, if it's a measured folder: its size, "…" while it's
    /// measured for the first time. "≥" marks a size missing folders that couldn't be read.
    pub fn label(&self, entry: &Entry) -> Option<String> {
        if self.dir.is_none() || !sizes::is_measured(entry) {
            return None;
        }
        let key = size_key(entry);
        match self.shown.get(&key) {
            // A cloud folder whose list isn't here: nothing is known about its size.
            Some(size) if size.partial && size.some_online && size.bytes == 0 => {
                Some(String::new())
            }
            Some(size) if size.partial => Some(format!("≥ {}", format::size(size.bytes))),
            Some(size) => Some(format::size(size.bytes)),
            None if self.waiting.contains(&key) => Some("…".to_owned()),
            None => None,
        }
    }

    /// What measuring found in the folder `entry`, if it's been measured.
    pub fn measured(&self, entry: &Entry) -> Option<FolderSize> {
        self.shown.get(&size_key(entry)).copied()
    }

    /// Stops measuring and forgets the folder's sizes (left it, or sizes turned off).
    pub fn leave(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.stop = Arc::new(AtomicBool::new(false));
        self.turn += 1;
        self.dir = None;
        self.shown.clear();
        self.waiting.clear();
    }

    /// Hands `entry` (directly in `dir`, known as `key`) to the helper thread, starting it if
    /// needed.
    fn measure(&mut self, dir: PathBuf, entry: Entry, key: String) {
        let work = Work {
            turn: self.turn,
            stop: self.stop.clone(),
            dir,
            entry,
            key,
        };
        let work = match &self.work {
            None => work,
            Some(to_do) => match to_do.send(work) {
                Ok(()) => return,
                // The helper has gone (it panicked): start another.
                Err(mpsc::SendError(work)) => work,
            },
        };
        let (to_do, list) = mpsc::channel();
        if to_do.send(work).is_err() {
            return;
        }
        let (memory, news) = (self.memory.clone(), self.news.clone());
        let started = std::thread::Builder::new()
            .name("folder-sizes".into())
            .spawn(move || measure_each(&list, &memory, &news));
        match started {
            Ok(_) => self.work = Some(to_do),
            Err(e) => log::error!("couldn't start measuring folder sizes: {e}"),
        }
    }
}

/// The helper thread: measures each folder handed to it (unless its folder was left, or it was
/// measured lately by another view), keeps the size in `memory` and sends it back as news.
fn measure_each(list: &mpsc::Receiver<Work>, memory: &SharedSizes, news: &UnboundedSender<News>) {
    while let Ok(work) = list.recv() {
        if work.stop.load(Ordering::Relaxed) {
            continue;
        }
        let name = &work.entry.name;
        let known = {
            let memory = folder_sizes::lock(memory);
            (!memory.needs_measuring(&work.dir, name, Instant::now()))
                .then(|| memory.get(&work.dir, name))
                .flatten()
        };
        let size = match known {
            Some(size) => size,
            None => {
                let Some(measured) = measure::item(&work.dir, &work.entry, &WindowsFs, &work.stop)
                else {
                    continue; // Left the folder meanwhile.
                };
                let size = FolderSize::from(measured);
                folder_sizes::lock(memory).put(&work.dir, name, size, Instant::now());
                size
            }
        };
        let sent = news.unbounded_send(News {
            turn: work.turn,
            key: work.key,
            size,
        });
        if sent.is_err() {
            return; // The view has closed.
        }
    }
}

impl ExplorerView {
    /// Once the folder is listed (or a merge or a re-sort lands): starts measuring the folders in
    /// it that need it. Stops measuring if sizes aren't wanted here.
    pub(super) fn sizes_after_load(&mut self, cx: &mut Context<Self>) {
        let listed = matches!(self.contents.status(), Status::Ready | Status::Partial(_));
        if !listed || !self.contents.is_settled() {
            return;
        }
        if !self.shows_folder() || !folder_sizes::wanted(&self.folder, cx) {
            if self.sizing.dir.is_some() {
                self.sizing.leave();
            }
            return;
        }
        let dir = self.folder.path();
        if self.sizing.dir.as_ref() != Some(&dir) {
            self.sizing.leave();
            self.sizing.dir = Some(dir.clone());
        }
        let mut to_measure = Vec::new();
        {
            let memory = folder_sizes::lock(&self.sizing.memory);
            let now = Instant::now();
            self.sizing.shown = memory.sizes_in(&dir);
            for entry in sizes::to_measure(&dir, self.contents.entries(), &memory, now) {
                to_measure.push((dir.clone(), size_key(&entry), entry));
            }
            // And the folders inside folders opened in the list, each measured in its own folder.
            let tree = self.inline.tree();
            for open in tree.open_folders() {
                let Some(items) = tree.listing(open) else {
                    continue;
                };
                let inside = dir.join(open);
                for (name, size) in memory.sizes_in(&inside) {
                    let key = sizes::name_key(&open.join(name).to_string_lossy());
                    self.sizing.shown.insert(key, size);
                }
                for entry in sizes::to_measure(&inside, items, &memory, now) {
                    let key = size_key(&entry);
                    let entry = Entry {
                        within: None,
                        ..entry
                    };
                    to_measure.push((inside.clone(), key, entry));
                }
            }
        }
        for (dir, key, entry) in to_measure {
            if self.sizing.waiting.insert(key.clone()) {
                self.sizing.measure(dir, entry, key);
            }
        }
    }

    /// Follows the setting: starts or stops measuring.
    pub(super) fn sizes_settings_changed(&mut self, cx: &mut Context<Self>) {
        self.sizes_after_load(cx);
    }

    /// The drives' details arrived or changed: if the folder shown isn't measured yet (at
    /// start-up its drive isn't known to be local until then, so it counted as a network one),
    /// it may be now.
    pub(super) fn sizes_places_changed(&mut self, cx: &mut Context<Self>) {
        if self.sizing.dir.is_none() && self.shows_folder() {
            self.sizes_after_load(cx);
        }
    }

    /// Stops measuring the folder shown (it's being left).
    pub(super) fn sizes_leave(&mut self) {
        self.sizing.leave();
    }

    /// F5: every folder here is measured again once it's re-listed.
    pub(super) fn sizes_reread(&mut self) {
        if self.sizing.dir.is_some() {
            folder_sizes::lock(&self.sizing.memory).mark_folder_changed(&self.folder.path());
        }
    }

    /// The watcher saw these items change: any that are folders are measured again after the
    /// merge.
    pub(super) fn sizes_items_changed<'a>(&mut self, names: impl Iterator<Item = &'a String>) {
        if self.sizing.dir.is_none() {
            return;
        }
        let dir = self.folder.path();
        let mut memory = folder_sizes::lock(&self.sizing.memory);
        for name in names {
            memory.mark_changed(&dir, name);
        }
    }

    /// The watcher saw something change inside `folder` (a folder opened in the list): the
    /// folders in it, and every folder holding it, are measured again once it's re-listed.
    pub(super) fn sizes_inside_changed(&mut self, folder: &std::path::Path) {
        if self.sizing.dir.is_none() {
            return;
        }
        let mut memory = folder_sizes::lock(&self.sizing.memory);
        memory.mark_folder_changed(folder);
        memory.mark_changed_around(folder);
    }

    /// Shile changed files in `changed`: every folder holding them is measured again (those in
    /// this folder now; the rest when next shown).
    pub(super) fn sizes_files_changed(&mut self, changed: &ChangedFolders, cx: &mut Context<Self>) {
        {
            let mut memory = folder_sizes::lock(&self.sizing.memory);
            for folder in changed.folders() {
                memory.mark_changed_around(folder);
            }
        }
        self.sizes_after_load(cx);
    }

    /// A folder was measured: shows its size, and once every folder is measured, sorts the list
    /// again if it's sorted by size.
    fn size_measured(&mut self, news: News, cx: &mut Context<Self>) {
        if news.turn != self.sizing.turn {
            return;
        }
        self.sizing.waiting.remove(&news.key);
        self.sizing.shown.insert(news.key, news.size);
        if self.sizing.waiting.is_empty()
            && self.contents.order().uses_size()
            && self.contents.status() == &Status::Ready
            && self.contents.is_settled()
        {
            self.sort_in(self.contents.order(), cx);
        }
        cx.notify();
    }
}
