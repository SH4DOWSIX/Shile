//! Follows the journal for real: reads each drive into an index, lets changes happen (awkward ones
//! in the sandbox, and whatever the PC does in the minutes given), brings the index up to date from
//! the journal's records alone, and compares it with a fresh read of the drive.
//!
//! Records carry no names for an ordinary user, so the rule tried is: every folder named by a
//! record that still exists is listed again and compared with the index, and every item made or
//! renamed that still exists is looked at afresh, with everything inside it. (The second half
//! matters: a folder that took over another's name looks the same in its folder's listing.)

use std::collections::{BTreeMap, HashMap, HashSet};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime};

use shile_core::changes::RawChange;
use shile_core::fs::Fs as _;
use shile_core::search::index::{self, BuildJob, ChangeBatch, Facts, ItemId, LiveIndex};
use shile_platform::listing::WindowsFs;

use crate::journal::{Handle, path_of, query, read_all, root_handle};

/// Made, renamed (either name) or given another name: look at the item afresh.
const MADE_OR_RENAMED: u32 = 0x0000_0100 | 0x0000_1000 | 0x0000_2000 | 0x0001_0000;
/// The most paths put in one batch (under the batch's own limit).
const PER_BATCH: usize = 50_000;

/// One drive being followed.
struct Followed {
    letter: char,
    root: Handle,
    journal: u64,
    /// Everything before this position is in `live`.
    position: i64,
    live: LiveIndex,
}

pub fn run(sandbox: &Path, minutes: u64, letters: &[char]) -> Result<(), Box<dyn Error>> {
    let base = sandbox.join(format!("journal catch-up {}", std::process::id()));
    std::fs::create_dir_all(sandbox)?;
    // Fails if it's there already, so only a folder made here is ever removed.
    std::fs::create_dir(&base)?;
    let done = follow(&base, minutes, letters);
    std::fs::remove_dir_all(&base)?;
    done
}

fn follow(base: &Path, minutes: u64, letters: &[char]) -> Result<(), Box<dyn Error>> {
    before(base)?;
    let mut drives = Vec::new();
    for &letter in letters {
        drives.push(start(letter)?);
    }
    awkward_changes(base)?;
    println!("changes made; waiting {minutes} minutes");
    std::thread::sleep(Duration::from_secs(minutes * 60));
    for old in &mut drives {
        println!("\n===== {}: =====", old.letter);
        catch_up(old)?;
        let mut fresh = start(old.letter)?;
        // Both up to the same moment (the drive changes while it's read).
        catch_up(old)?;
        catch_up(&mut fresh)?;
        compare(old, &fresh, base);
    }
    Ok(())
}

/// Reads drive `letter`; its position is taken first, so nothing is missed.
fn start(letter: char) -> Result<Followed, Box<dyn Error>> {
    let root = root_handle(letter)?;
    let state = query(&root)?;
    let started = Instant::now();
    let job = BuildJob {
        root: format!("{letter}:\\").into(),
        volume: 0,
        threads: 8,
        prepare_thread: &|| {},
        now: SystemTime::now(),
    };
    let list = index::build(&job, &WindowsFs, &AtomicBool::new(false), &mut |_| {})?;
    println!(
        "{letter}: {} items read in {:.1} s",
        list.len(),
        started.elapsed().as_secs_f64()
    );
    Ok(Followed {
        letter,
        root,
        journal: state.UsnJournalID,
        position: state.NextUsn,
        live: LiveIndex::new(Arc::new(list)),
    })
}

/// `path` (as Windows gives it, `\\?\C:\Docs`) below the drive's root.
fn below(path: &Path, letter: char) -> Option<String> {
    path.to_str()?
        .strip_prefix(&format!(r"\\?\{letter}:\"))
        .map(str::to_owned)
}

/// Brings `drive` up to date from the journal's records alone.
fn catch_up(drive: &mut Followed) -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    let (next, records) = read_all(&drive.root, drive.journal, drive.position)?;
    let folder_ids: HashSet<u64> = records.iter().map(|r| r.folder).collect();
    let item_ids: HashSet<u64> = records
        .iter()
        .filter(|r| r.reason & MADE_OR_RENAMED != 0)
        .map(|r| r.id)
        .collect();
    let mut errors: BTreeMap<String, usize> = BTreeMap::new();
    let mut paths = |ids: &HashSet<u64>| -> Vec<String> {
        ids.iter()
            .filter_map(|&id| match path_of(&drive.root, id) {
                Ok(path) => below(&path, drive.letter),
                Err(e) => {
                    *errors.entry(format!("{:08x}", e.code().0)).or_default() += 1;
                    None
                }
            })
            .collect()
    };
    let folders = paths(&folder_ids);
    let items = paths(&item_ids);
    let resolved = started.elapsed();
    let mut changes: Vec<RawChange> = items.iter().cloned().map(RawChange::Added).collect();
    let known = children(&drive.live, &folders);
    let mut unlisted = 0;
    for folder in &folders {
        let full = drive.live.root().join(folder);
        let Ok(listed) = WindowsFs.read_dir(&full) else {
            unlisted += 1;
            continue;
        };
        let at = |name: &str| {
            if folder.is_empty() {
                name.to_owned()
            } else {
                format!("{folder}\\{name}")
            }
        };
        let names: HashSet<String> = listed.iter().map(|e| e.name.to_lowercase()).collect();
        // Its own date changed with its contents.
        changes.push(RawChange::Modified(folder.clone()));
        changes.extend(listed.iter().map(|e| RawChange::Modified(at(&e.name))));
        for name in known.get(&folder.to_lowercase()).into_iter().flatten() {
            if !names.contains(&name.to_lowercase()) {
                changes.push(RawChange::Removed(at(name)));
            }
        }
    }
    let looked_at = changes.len();
    while !changes.is_empty() {
        let rest = changes.split_off(changes.len().min(PER_BATCH));
        let mut batch = ChangeBatch::default();
        batch.add(changes);
        drive
            .live
            .apply(&batch, &WindowsFs, &AtomicBool::new(false));
        changes = rest;
    }
    drive.position = next;
    println!(
        "caught up: {} records, {} folders ({} there, {unlisted} not listed), {} items made or \
         renamed ({} there), {looked_at} paths looked at; IDs {:.2} s, all {:.2} s; errors {errors:?}; \
         {} changes kept",
        records.len(),
        folder_ids.len(),
        folders.len(),
        item_ids.len(),
        items.len(),
        resolved.as_secs_f64(),
        started.elapsed().as_secs_f64(),
        drive.live.changes(),
    );
    Ok(())
}

/// What the index has in each of `folders`, by lowercase path.
fn children(live: &LiveIndex, folders: &[String]) -> HashMap<String, Vec<String>> {
    let mut known: HashMap<String, Vec<String>> = folders
        .iter()
        .map(|f| (f.to_lowercase(), Vec::new()))
        .collect();
    let list = live.list();
    let key_of = |path: PathBuf| {
        path.strip_prefix(live.root())
            .map(|p| p.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    // The folders asked for, by item number, so only folders' paths are put together.
    let wanted: HashMap<ItemId, String> = (0..list.len() as ItemId)
        .filter(|&id| list.facts(id).is_dir())
        .map(|id| (id, key_of(list.path_of(id))))
        .filter(|(_, key)| known.contains_key(key))
        .collect();
    for id in 0..list.len() as ItemId {
        let key = match list.parent(id) {
            Some(parent) => wanted.get(&parent).map(String::as_str),
            None => Some(""),
        };
        if let Some(names) = key.and_then(|key| known.get_mut(key))
            && !live.is_gone(id)
        {
            names.push(list.name(id).to_owned());
        }
    }
    for item in live.added() {
        let folder = item.below().rsplit_once('\\').map_or("", |(f, _)| f);
        if let Some(names) = known.get_mut(&folder.to_lowercase()) {
            names.push(item.name().to_owned());
        }
    }
    known
}

fn contents(live: &LiveIndex) -> HashMap<String, Facts> {
    let list = live.list();
    (0..list.len() as ItemId)
        .filter(|&id| !live.is_gone(id))
        .map(|id| (list.path_of(id).display().to_string(), live.facts(id)))
        .chain(live.added().map(|item| {
            (
                item.path_in(live.root()).display().to_string(),
                item.facts(),
            )
        }))
        .collect()
}

/// Prints what differs between the index brought up to date and the fresh one. Each path that
/// differs is looked at on the disk, to tell a wrong index from a change just now.
fn compare(old: &Followed, fresh: &Followed, base: &Path) {
    let (caught_up, read) = (contents(&old.live), contents(&fresh.live));
    let missing: Vec<&String> = read
        .keys()
        .filter(|p| !caught_up.contains_key(*p))
        .collect();
    let extra: Vec<&String> = caught_up
        .keys()
        .filter(|p| !read.contains_key(*p))
        .collect();
    let facts: Vec<&String> = read
        .iter()
        .filter(|(p, f)| caught_up.get(*p).is_some_and(|old| old != *f))
        .map(|(p, _)| p)
        .collect();
    let sandboxed = caught_up
        .keys()
        .filter(|p| Path::new(p).starts_with(base))
        .count();
    println!(
        "COMPARED: {} items; missing {}, extra {}, other size/date/flags {}; {sandboxed} in the sandbox",
        read.len(),
        missing.len(),
        extra.len(),
        facts.len()
    );
    for (what, paths) in [("missing", &missing), ("extra", &extra), ("facts", &facts)] {
        for path in paths.iter().take(15) {
            println!(
                "  {what}: {path} (on the disk now: {}) {:?} / {:?}",
                std::fs::symlink_metadata(path).is_ok(),
                caught_up.get(*path),
                read.get(*path)
            );
        }
    }
}

/// What's in the sandbox before the drive is read.
fn before(base: &Path) -> std::io::Result<()> {
    for folder in [
        r"swap\A\inner",
        r"swap\B",
        r"again",
        r"twice\first\deep",
        r"gone\deep\deeper",
        r"move\from\tree\deep",
        r"move\to",
        r"parent\child",
        r"Case",
    ] {
        std::fs::create_dir_all(base.join(folder))?;
    }
    for file in [
        r"swap\A\only in A.txt",
        r"swap\A\inner\a.txt",
        r"swap\B\only in B.txt",
        r"again\old contents.txt",
        r"twice\first\deep\x.txt",
        r"gone\deep\deeper\y.txt",
        r"move\from\tree\deep\z.txt",
        r"parent\child\before.txt",
        r"Case\same.txt",
        r"written.txt",
        r"replaced.txt",
    ] {
        std::fs::write(base.join(file), "before")?;
    }
    Ok(())
}

/// Changes that are easy to get wrong.
fn awkward_changes(base: &Path) -> std::io::Result<()> {
    let p = |name: &str| base.join(name);
    let rename = |from: &str, to: &str| std::fs::rename(p(from), p(to));
    // Two folders swap names: their folder's listing looks the same.
    rename(r"swap\A", r"swap\tmp")?;
    rename(r"swap\B", r"swap\A")?;
    rename(r"swap\tmp", r"swap\B")?;
    // Deleted, and made again under the same name with other contents.
    std::fs::remove_dir_all(p("again"))?;
    std::fs::create_dir(p("again"))?;
    std::fs::write(p(r"again\new contents.txt"), "new")?;
    // Renamed twice, with a change inside in between.
    rename(r"twice\first", r"twice\second")?;
    std::fs::write(p(r"twice\second\deep\between.txt"), "b")?;
    rename(r"twice\second", r"twice\third")?;
    std::fs::remove_dir_all(p("gone"))?;
    rename(r"move\from\tree", r"move\to\tree")?;
    // Changed inside, then the folder above renamed.
    std::fs::write(p(r"parent\child\after.txt"), "after")?;
    std::fs::remove_file(p(r"parent\child\before.txt"))?;
    rename("parent", "parent renamed")?;
    rename(r"Case\same.txt", r"Case\SAME.txt")?;
    std::fs::write(p("written.txt"), "written to since, and longer")?;
    std::fs::write(p("replacement.tmp"), "replaced by another file")?;
    rename("replacement.tmp", "replaced.txt")?;
    std::fs::hard_link(p("written.txt"), p(r"move\second name.txt"))?;
    // Made and gone again.
    std::fs::create_dir(p("brief"))?;
    std::fs::write(p(r"brief\x.txt"), "x")?;
    std::fs::remove_dir_all(p("brief"))
}
