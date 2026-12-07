//! Makes a pretend cloud drive in a scratch folder, to try Shile in by hand:
//!
//! `cargo run -p shile-platform --example cloud_folder -- <empty scratch folder>`
//!
//! Prints every download Windows asks for and the program that caused it, until a file called
//! `stop` appears beside the folder; then the drive is taken away again.

#[path = "../tests/support/pretend_cloud.rs"]
mod pretend;

use std::path::{Path, PathBuf};
use std::time::Duration;

use pretend::PretendCloud;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("say which scratch folder to use")?;
    std::fs::create_dir_all(&root)?;
    if std::fs::read_dir(&root)?.next().is_some() {
        return Err("that folder isn't empty".into());
    }
    let cloud = PretendCloud::new(&root)?;
    fill(&cloud, &root)?;
    println!("ready: {}", root.display());
    let stop = root.with_file_name("stop");
    let mut said = 0;
    while !stop.exists() {
        std::thread::sleep(Duration::from_millis(300));
        let asked = cloud.asked();
        for a in asked.iter().skip(said) {
            let what = if a.list { "LIST" } else { "DOWNLOAD" };
            println!("{what} {} by {}", a.path, a.by);
        }
        said = asked.len();
    }
    Ok(())
}

fn fill(cloud: &PretendCloud, root: &Path) -> Result<(), Box<dyn std::error::Error>> {
    for (name, size) in [
        ("budget.xlsx", 22_000),
        ("holiday.mp4", 94_000_000),
        ("letter.pdf", 80_000),
        ("notes online.txt", 3_000),
        ("old things.zip", 500_000),
        ("photo.jpg", 2_400_000),
        ("Setup.exe", 1_200_000),
        ("drawing.svg", 9_000),
        ("shortcut.lnk", 1_500),
        ("picture.ico", 4_000),
    ] {
        cloud.add_online_file("", name, size)?;
    }
    cloud.add_folder("", "Photos", true)?;
    for n in 1..=6 {
        cloud.add_online_file("Photos", &format!("beach {n}.jpg"), 3_100_000)?;
    }
    cloud.add_folder("", "Never opened", false)?;
    for (name, in_sync, kept) in [
        ("on this pc.txt", true, false),
        ("always kept.txt", true, true),
        ("waiting to sync.txt", false, false),
    ] {
        std::fs::write(root.join(name), "hello from this PC")?;
        cloud.adopt(&root.join(name), in_sync, kept)?;
    }
    std::fs::write(root.join("brand new.txt"), "not known to the cloud yet")?;
    Ok(())
}
