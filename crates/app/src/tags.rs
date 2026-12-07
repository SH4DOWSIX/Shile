//! Colour tags, app-wide (Phase 6 task 3): what every list draws after the names, what the sidebar
//! counts, and every way of putting tags on and taking them off.
//!
//! The rules live in [`shile_core::tags`], and the file (`tags.json`) is kept by the shared
//! [`crate::kept_file`]. Nothing here changes the files themselves. Tags stay on their items:
//!
//! - after every change Shile makes, the engine's record is followed ([`follow`]);
//! - what other programs rename or move is looked for by its number on the drive
//!   ([`shile_platform::file_ids`]): shortly after Shile starts ([`init`]), when names change in a
//!   folder on screen ([`names_changed`]) and when a tag's items are shown ([`look_for`]). Items on
//!   the network are only looked for when the user shows them (S7).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{App, Context, Global, Subscription};
use shile_core::file_ops::Change;
use shile_core::tags::{self, Checked, Found, Item, Tag, TagSet, Tags};
use shile_core::{Entry, Fs as _, Location};
use shile_platform::{WindowsFs, file_ids};

use crate::kept_file::{self, Loaded};
use crate::places::Places;

/// How long after start-up the tagged items are looked for (the drives are known by then).
const FIRST_LOOK_AFTER: Duration = Duration::from_secs(5);
/// How long changed names are gathered before their items are looked for.
const GATHER: Duration = Duration::from_millis(500);

/// Paths whose names changed, waiting to be looked for.
#[derive(Default)]
struct Waiting(BTreeSet<PathBuf>);

impl Global for Waiting {}

/// Starts reading `tags.json` on a helper thread, overlapping GPUI's own start-up.
pub fn start_loading() -> std::io::Result<std::thread::JoinHandle<Loaded<Tags>>> {
    kept_file::start_loading(tags::default_store)
}

/// Waits for [`start_loading`], makes the result the app's, and looks for the items in a moment.
pub fn init(loading: std::io::Result<std::thread::JoinHandle<Loaded<Tags>>>, cx: &mut App) {
    kept_file::init(kept_file::finish_loading(loading, tags::default_store), cx);
    cx.set_global(Waiting::default());
    cx.spawn(async |cx| {
        cx.background_executor().timer(FIRST_LOOK_AFTER).await;
        cx.update(|cx| {
            let items = current(cx).items().cloned().collect();
            check(items, cx);
        });
    })
    .detach();
}

/// Every tagged item.
pub fn current(cx: &App) -> &Tags {
    kept_file::current(cx)
}

/// Redraws (or whatever `then` does) whenever a tag may have changed.
pub fn observe<V: 'static>(
    cx: &mut Context<V>,
    then: impl FnMut(&mut V, &mut Context<V>) + 'static,
) -> Subscription {
    kept_file::observe::<Tags, V>(cx, then)
}

/// The tags on the item at `path`.
pub fn of(path: &Path, cx: &App) -> TagSet {
    current(cx).of(path)
}

/// The tags every one of `paths` has.
pub fn on_all(paths: &[PathBuf], cx: &App) -> TagSet {
    current(cx).on_all(paths.iter().map(PathBuf::as_path))
}

/// Puts `tag` on every one of `paths`; if they all have it already, takes it off.
pub fn toggle(paths: &[PathBuf], tag: Tag, cx: &mut App) {
    let on = !on_all(paths, cx).contains(tag);
    kept_file::change(cx, |tags: &mut Tags| {
        tags.set(paths.iter().map(PathBuf::as_path), tag, on);
    });
    // Learns their numbers, to find them by later.
    if on {
        let items = paths.iter().flat_map(|path| tagged_at(path, cx)).collect();
        check(items, cx);
    }
}

/// Takes every tag off `paths`.
pub fn clear(paths: &[PathBuf], cx: &mut App) {
    kept_file::change(cx, |tags: &mut Tags| {
        tags.clear(paths.iter().map(PathBuf::as_path));
    });
}

/// Keeps the tags on their items after a change Shile made.
pub fn follow(changes: &[Change], cx: &mut App) {
    if !changes.is_empty() {
        kept_file::change(cx, |tags: &mut Tags| tags.follow(changes));
    }
}

fn tagged_at(path: &Path, cx: &App) -> Option<Item> {
    current(cx)
        .at_or_inside(path)
        .into_iter()
        .find(|item| shile_core::file_ops::paths::same(Path::new(&item.path), path))
}

/// `names` in `folder` were changed, perhaps by another program: the tagged items among them (or
/// inside them) are looked for in a moment.
pub fn names_changed<'n>(folder: &Path, names: impl IntoIterator<Item = &'n String>, cx: &mut App) {
    let tags = current(cx);
    if tags.is_empty() {
        return;
    }
    let paths: Vec<PathBuf> = names
        .into_iter()
        .map(|name| folder.join(name))
        .filter(|path| !tags.at_or_inside(path).is_empty())
        .collect();
    if paths.is_empty() {
        return;
    }
    let waiting = &mut cx.global_mut::<Waiting>().0;
    let timer_set = !waiting.is_empty();
    waiting.extend(paths);
    if timer_set {
        return;
    }
    cx.spawn(async |cx| {
        cx.background_executor().timer(GATHER).await;
        cx.update(|cx| {
            let paths = std::mem::take(&mut cx.global_mut::<Waiting>().0);
            let items = paths
                .iter()
                .flat_map(|path| current(cx).at_or_inside(path))
                .collect();
            check(items, cx);
        });
    })
    .detach();
}

/// Looks for `items` in the background (those on the network are left out) and takes in what's
/// found.
fn check(items: Vec<Item>, cx: &mut App) {
    let (items, _) = split_by_network(items, cx);
    if items.is_empty() {
        return;
    }
    let looking = cx.background_executor().spawn(async move {
        items
            .iter()
            .map(|item| look_for(item).0)
            .collect::<Vec<_>>()
    });
    cx.spawn(async move |cx| {
        let looks = looking.await;
        cx.update(|cx| take_in(&looks, cx));
    })
    .detach();
}

/// Takes in what [`look_for`] found.
pub fn take_in(looks: &[Checked], cx: &mut App) {
    kept_file::change(cx, |tags: &mut Tags| tags.checked(looks));
}

/// `items` on this PC's own drives, and those that are (or might be) across the network.
pub fn split_by_network(items: Vec<Item>, cx: &App) -> (Vec<Item>, Vec<Item>) {
    let places = Places::global(cx).read(cx);
    items.into_iter().partition(|item| {
        Location::parse_with(&item.path, None, &|_| None)
            .is_ok_and(|location| !places.is_network(&location))
    })
}

/// Looks for a tagged item on the disk: where it is, and the item itself as a list shows it
/// ([`Entry::within`] is its folder's full path). Reads the disk: never on the window's thread.
pub fn look_for(item: &Item) -> (Checked, Option<Entry>) {
    let here = Path::new(&item.path);
    let (found, entry) = match entry_at(here) {
        Some(entry) => (Found::Here(file_ids::of(here)), Some(entry)),
        None => {
            let moved = item.id.as_deref().and_then(|id| file_ids::find(id, here));
            let seen = moved.and_then(|to| Some((to.to_str()?.to_owned(), entry_at(&to)?)));
            match seen {
                Some((to, entry)) => (Found::Moved(to), Some(entry)),
                None => (Found::Missing, None),
            }
        }
    };
    let checked = Checked {
        path: item.path.clone(),
        id: item.id.clone(),
        found,
    };
    (checked, entry)
}

fn entry_at(path: &Path) -> Option<Entry> {
    let mut entry = WindowsFs.metadata(path).ok()?;
    entry.within = Some(path.parent()?.into());
    Some(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_found_where_another_program_moved_it() {
        let dir = tempfile::tempdir().expect("temp folder");
        let old = dir.path().join("old.txt");
        std::fs::write(&old, b"x").expect("written");
        let mut tags = Tags::default();
        tags.set([old.as_path()], Tag::Red, true);
        let look = |tags: &Tags| {
            let item = tags.items().next().expect("the item").clone();
            look_for(&item)
        };
        let (checked, entry) = look(&tags);
        let entry = entry.expect("it's there");
        assert_eq!(entry.name, "old.txt");
        assert_eq!(entry.path_in(Path::new(r"C:\elsewhere")), old);
        tags.checked(&[checked]);
        if tags.items().all(|item| item.id.is_none()) {
            return; // Not an NTFS drive.
        }

        std::fs::rename(&old, dir.path().join("new.txt")).expect("renamed");
        let (checked, entry) = look(&tags);
        assert_eq!(entry.expect("found").name, "new.txt");
        tags.checked(&[checked]);
        let now = tags.items().next().expect("still tagged").path.clone();
        assert!(now.ends_with("new.txt"), "{now}");

        std::fs::remove_file(dir.path().join("new.txt")).expect("deleted");
        let (checked, entry) = look(&tags);
        assert_eq!((checked.found, entry), (Found::Missing, None));
    }
}
