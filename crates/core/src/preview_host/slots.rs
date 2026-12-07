//! Shile's record of the live previews it has asked the helper for: one per *slot* (a preview
//! pane), grouped by window. Each frame, a window says what its slots should show
//! ([`SlotTracker::frame`]) and gets back only the [`Command`]s that change something: a new
//! file is shown, a moved one placed, one no longer drawn closed.
//!
//! It also remembers the files that can't be previewed: those the previewer refused, and those
//! being opened when the helper was lost twice ([`STRIKES`]), so a file that crashes the
//! previewer isn't tried over and over.

use std::collections::{HashMap, HashSet};

use super::protocol::{Colours, Command, Placement, Reply};
use crate::exact_path::ExactPath;
use crate::thumbnails::FileStamp;

/// A file being opened when the helper is lost this many times isn't tried again.
pub const STRIKES: u8 = 2;

/// A file and the previewer it's shown with.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LiveFile {
    pub stamp: FileStamp,
    /// The previewer's class id (`{…}`).
    pub handler: String,
}

/// What one slot should show this frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Want {
    pub slot: u64,
    pub file: LiveFile,
    /// Shile's window (its Windows handle).
    pub parent: i64,
    pub colours: Colours,
    pub placement: Placement,
}

/// How a slot's preview is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Asked for; the previewer is opening it.
    Loading,
    /// Showing.
    Shown,
    /// It can't be previewed.
    Failed,
}

struct Slot {
    group: u64,
    id: u64,
    file: LiveFile,
    parent: i64,
    colours: Colours,
    placement: Placement,
    status: Status,
}

/// The live previews asked for, and the files that can't be previewed.
#[derive(Default)]
pub struct SlotTracker {
    slots: HashMap<u64, Slot>,
    last_id: u64,
    strikes: HashMap<FileStamp, u8>,
    given_up: HashSet<FileStamp>,
}

impl SlotTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// What window `group` drew this frame: its slots and what each should show. Slots of the
    /// group not drawn are closed. Returns the commands to send, in order.
    pub fn frame(&mut self, group: u64, wants: Vec<Want>) -> Vec<Command> {
        let mut commands = Vec::new();
        let drawn: HashSet<u64> = wants.iter().map(|w| w.slot).collect();
        let gone: Vec<u64> = self
            .slots
            .iter()
            .filter(|(slot, s)| s.group == group && !drawn.contains(slot))
            .map(|(slot, _)| *slot)
            .collect();
        for slot in gone {
            self.slots.remove(&slot);
            commands.push(Command::Close { slot });
        }
        for want in wants {
            if self.given_up.contains(&want.file.stamp) {
                if self.slots.remove(&want.slot).is_some() {
                    commands.push(Command::Close { slot: want.slot });
                }
                continue;
            }
            match self.slots.get_mut(&want.slot) {
                Some(s)
                    if s.file == want.file
                        && s.parent == want.parent
                        && s.colours == want.colours =>
                {
                    if s.placement != want.placement {
                        s.placement = want.placement;
                        commands.push(Command::Place {
                            slot: want.slot,
                            placement: want.placement,
                        });
                    }
                }
                _ => {
                    self.last_id += 1;
                    let id = self.last_id;
                    commands.push(Command::Show {
                        slot: want.slot,
                        id,
                        path: ExactPath::new(&want.file.stamp.path),
                        handler: want.file.handler.clone(),
                        parent: want.parent,
                        placement: want.placement,
                        colours: want.colours,
                    });
                    self.slots.insert(
                        want.slot,
                        Slot {
                            group,
                            id,
                            file: want.file,
                            parent: want.parent,
                            colours: want.colours,
                            placement: want.placement,
                            status: Status::Loading,
                        },
                    );
                }
            }
        }
        commands
    }

    /// Takes in the helper's answer; `true` if a slot's status changed (worth a redraw).
    pub fn reply(&mut self, reply: &Reply) -> bool {
        let (id, status) = match reply {
            Reply::Shown { id } => (*id, Status::Shown),
            Reply::Failed { id, .. } => (*id, Status::Failed),
            Reply::Ready | Reply::Pong { .. } => return false,
        };
        let Some(slot) = self.slots.values_mut().find(|s| s.id == id) else {
            return false;
        };
        slot.status = status;
        if status == Status::Failed {
            self.given_up.insert(slot.file.stamp.clone());
        }
        true
    }

    /// The helper is gone (crashed or stopped): every slot is forgotten (shown again in a new
    /// helper on the next frame), and the files being opened get a strike.
    pub fn helper_lost(&mut self) {
        for slot in self.slots.values() {
            if slot.status != Status::Loading {
                continue;
            }
            let strikes = self.strikes.entry(slot.file.stamp.clone()).or_default();
            *strikes += 1;
            if *strikes >= STRIKES {
                self.given_up.insert(slot.file.stamp.clone());
            }
        }
        self.slots.clear();
    }

    /// Window `group` closed: its slots are closed.
    pub fn forget_group(&mut self, group: u64) -> Vec<Command> {
        let gone: Vec<u64> = self
            .slots
            .iter()
            .filter(|(_, s)| s.group == group)
            .map(|(slot, _)| *slot)
            .collect();
        gone.into_iter()
            .map(|slot| {
                self.slots.remove(&slot);
                Command::Close { slot }
            })
            .collect()
    }

    /// How `slot`'s preview of `file` is doing (`None`: not asked for yet).
    pub fn status(&self, slot: u64, file: &LiveFile) -> Option<Status> {
        if self.given_up.contains(&file.stamp) {
            return Some(Status::Failed);
        }
        self.slots
            .get(&slot)
            .filter(|s| s.file == *file)
            .map(|s| s.status)
    }

    /// Whether window `group` has any live preview.
    pub fn has_open(&self, group: u64) -> bool {
        self.slots.values().any(|s| s.group == group)
    }

    /// Whether any live preview is open at all.
    pub fn any_open(&self) -> bool {
        !self.slots.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::super::protocol::PixelRect;
    use super::*;
    use std::path::PathBuf;

    fn file(name: &str) -> LiveFile {
        LiveFile {
            stamp: FileStamp {
                path: PathBuf::from(format!("C:\\docs\\{name}")),
                modified: None,
                len: 10,
                online_only: false,
            },
            handler: "{pdf}".to_owned(),
        }
    }

    fn at(y: i32) -> Placement {
        let rect = PixelRect {
            x: 10,
            y,
            width: 200,
            height: 300,
        };
        Placement {
            rect,
            clip: rect,
            shown: true,
        }
    }

    fn want(slot: u64, name: &str, y: i32) -> Want {
        Want {
            slot,
            file: file(name),
            parent: 99,
            colours: Colours::default(),
            placement: at(y),
        }
    }

    fn shown_id(commands: &[Command]) -> u64 {
        match commands {
            [Command::Show { id, .. }] => *id,
            other => panic!("expected one Show, got {other:?}"),
        }
    }

    #[test]
    fn a_new_file_is_shown_then_only_moved() {
        let mut t = SlotTracker::new();
        let id = shown_id(&t.frame(1, vec![want(5, "a.pdf", 0)]));
        assert_eq!(t.status(5, &file("a.pdf")), Some(Status::Loading));
        assert!(t.frame(1, vec![want(5, "a.pdf", 0)]).is_empty());
        assert_eq!(
            t.frame(1, vec![want(5, "a.pdf", 40)]),
            vec![Command::Place {
                slot: 5,
                placement: at(40)
            }]
        );
        assert!(t.reply(&Reply::Shown { id }));
        assert_eq!(t.status(5, &file("a.pdf")), Some(Status::Shown));
    }

    #[test]
    fn another_file_or_theme_shows_afresh() {
        let mut t = SlotTracker::new();
        let first = shown_id(&t.frame(1, vec![want(5, "a.pdf", 0)]));
        let second = shown_id(&t.frame(1, vec![want(5, "b.pdf", 0)]));
        assert_ne!(first, second);
        // A late answer about the first file changes nothing.
        assert!(!t.reply(&Reply::Shown { id: first }));
        let mut dark = want(5, "b.pdf", 0);
        dark.colours.background = 0x0010_1010;
        shown_id(&t.frame(1, vec![dark]));
    }

    #[test]
    fn slots_not_drawn_are_closed_but_only_in_their_own_window() {
        let mut t = SlotTracker::new();
        t.frame(1, vec![want(5, "a.pdf", 0)]);
        t.frame(2, vec![want(6, "b.pdf", 0)]);
        assert_eq!(t.frame(1, Vec::new()), vec![Command::Close { slot: 5 }]);
        assert!(!t.has_open(1));
        assert!(t.has_open(2));
        assert_eq!(t.forget_group(2), vec![Command::Close { slot: 6 }]);
        assert!(!t.any_open());
    }

    #[test]
    fn a_refused_file_is_not_asked_for_again() {
        let mut t = SlotTracker::new();
        let id = shown_id(&t.frame(1, vec![want(5, "bad.pdf", 0)]));
        assert!(t.reply(&Reply::Failed {
            id,
            reason: "no".to_owned()
        }));
        assert_eq!(
            t.frame(1, vec![want(5, "bad.pdf", 0)]),
            vec![Command::Close { slot: 5 }]
        );
        assert!(t.frame(1, vec![want(5, "bad.pdf", 0)]).is_empty());
        assert_eq!(t.status(5, &file("bad.pdf")), Some(Status::Failed));
    }

    #[test]
    fn a_file_that_takes_the_helper_down_twice_is_given_up() {
        let mut t = SlotTracker::new();
        shown_id(&t.frame(1, vec![want(5, "crash.pdf", 0)]));
        t.helper_lost();
        // Tried once more in a new helper.
        shown_id(&t.frame(1, vec![want(5, "crash.pdf", 0)]));
        t.helper_lost();
        assert!(t.frame(1, vec![want(5, "crash.pdf", 0)]).is_empty());
        assert_eq!(t.status(5, &file("crash.pdf")), Some(Status::Failed));
    }

    #[test]
    fn a_shown_file_gets_no_strike_when_the_helper_is_lost() {
        let mut t = SlotTracker::new();
        let id = shown_id(&t.frame(1, vec![want(5, "ok.pdf", 0)]));
        t.reply(&Reply::Shown { id });
        t.helper_lost();
        t.helper_lost();
        shown_id(&t.frame(1, vec![want(5, "ok.pdf", 0)]));
    }
}
