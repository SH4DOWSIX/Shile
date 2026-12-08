//! Follows the journal for real: reads each drive into an index, lets changes happen (awkward ones
//! in the sandbox, and whatever the PC does in the minutes given), brings the index up to date from
//! the journal's records alone, and compares it with a fresh read of the drive.
//!
//! This is the app's own code (`core::search::index::catch_up`, `platform::change_journal`).

use std::collections::HashMap;
use std::error::Error;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime};

use shile_core::search::index::catch_up::{self, MOST_RECORDS};
use shile_core::search::index::{
    self, BuildJob, Facts, ItemId, Journal as _, JournalMark, LiveIndex,
};
use shile_platform::change_journal::ChangeJournal;
use shile_platform::listing::WindowsFs;

/// One drive being followed.
struct Followed {
    letter: char,
    journal: ChangeJournal,
    /// Everything before this is in `live`.
    mark: JournalMark,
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
    let root = Path::new(&format!("{letter}:\\")).to_owned();
    let journal = ChangeJournal::of(&root).ok_or("no journal")?;
    let mark = journal.newest()?;
    let started = Instant::now();
    let job = BuildJob {
        root,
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
        journal,
        mark,
        live: LiveIndex::new(Arc::new(list)),
    })
}

/// Brings `drive` up to date from the journal, as the app does.
fn catch_up(drive: &mut Followed) -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    let go = AtomicBool::new(false);
    let (end, touched) = drive.journal.since(drive.mark, MOST_RECORDS, &go)?;
    let asked = started.elapsed();
    catch_up::catch_up(&mut drive.live, &touched, &WindowsFs, &go)?;
    drive.mark = end;
    println!(
        "caught up: {} records, {} folders looked at, {} made or renamed; journal and paths {:.2} s, \
         all {:.2} s; {} changes kept",
        touched.records,
        touched.folders.len(),
        touched.made.len(),
        asked.as_secs_f64(),
        started.elapsed().as_secs_f64(),
        drive.live.changes(),
    );
    Ok(())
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
