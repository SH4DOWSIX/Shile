//! Text about drives: ejecting them (see `crate::eject`).

/// The eject button's tooltip: "Eject USB Drive (H:)".
pub fn eject_tooltip(drive: &str) -> String {
    format!("Eject {drive}")
}

/// The eject button's tooltip while Windows is ejecting the drive.
pub const EJECTING: &str = "Ejecting…";

/// The notice once a drive may be unplugged (or a card taken out).
pub const SAFE_TITLE: &str = "Safe to remove";
pub fn safe_to_remove(drive: &str) -> String {
    format!("{drive} can be unplugged now.")
}

/// The title of every notice saying a drive wasn't ejected.
pub const NOT_EJECTED_TITLE: &str = "Not ejected";

/// A program (or Explorer, or a terminal) still has something on the drive open.
pub fn in_use(drive: &str) -> String {
    format!("Something on {drive} is still open in another program. Close it, then try again.")
}

/// Shile itself is still copying or moving items from or to the drive.
pub fn busy(drive: &str) -> String {
    format!("Shile is still copying or moving items on {drive}. Eject it once that has finished.")
}

/// Windows refused for another reason (`why`: its own words).
pub fn failed(drive: &str, why: &str) -> String {
    format!("Windows couldn't eject {drive}: {why}.")
}
