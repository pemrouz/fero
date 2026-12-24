//! A kernel thread's free space, in Node (spec/HEAL.md 2.11, "Node's and
//! `io`'s half, as built"): one [`Space`] a thread, which `io`'s posts
//! feed (tape 26) as the thread's share of the disk, each row a step hands
//! `io` spends, and the snapshot room of the thread's largest group sets.
//! At each change of its level every group of the thread is set, and a
//! group made later is set as it is made. Its pings say full while short
//! or low.

use crate::full::{Level, Space};
use crate::node::{Node, NodeIn, NodeOut, Resource};

/// The snapshot room of a group whose rows hold no byte (E-29).
const ROOM_BASE: u64 = 64 << 10;

/// The snapshot room of a group whose keys and values hold `bytes` (HEAL
/// 2.11): 21/20 of them, plus 64 KiB.
#[must_use]
pub const fn snapshot_room(bytes: u64) -> u64 {
    (bytes.saturating_mul(21) / 20).saturating_add(ROOM_BASE)
}

/// A thread's free space, as Node holds it.
#[derive(Debug, Default)]
pub(crate) struct Gauge {
    space: Space,
    /// The largest group's rows' bytes and its resource's number, and
    /// whether it must be found again by a walk of every group: its
    /// resource shrank or closed.
    most: Option<(u64, u64)>,
    again: bool,
}

impl Node {
    /// Tape 26, `io`'s post: `free` bytes on the disk, `written` of the
    /// thread's rows since its last post, the reserve's size, the disk's
    /// threads that hold groups and the disk's snapshot room.
    pub(crate) fn posted(&mut self, post: &NodeIn<'_>) {
        let &NodeIn::Free { free, written, reserve, threads, room } = post else { return };
        if self.gauge.space.told(free, written, reserve, threads, room) {
            self.set_levels();
        }
    }

    /// This thread's snapshot room, its largest group's, rounded up to a
    /// whole 64 KiB: what `io` hears with its rows (HEAL 2.11, "The
    /// snapshot room"), so it hears of a change once each 64 KiB.
    #[must_use]
    pub fn snapshot_room(&self) -> u64 {
        self.gauge.space.own_room().saturating_add(ROOM_BASE - 1) / ROOM_BASE * ROOM_BASE
    }

    /// At a step's end: the rows it hands `io` spent, and the snapshot
    /// room reckoned again from the groups it touched.
    pub(crate) fn spend(&mut self, out: &NodeOut) {
        let bytes: u64 = out.rows.iter().map(crate::Row::bytes).sum();
        let mut changed = bytes != 0 && self.gauge.space.spent(bytes);
        if let Some(room) = self.room_again() {
            changed |= self.gauge.space.room(room);
        }
        if changed {
            self.set_levels();
        }
    }

    /// Resource `number` closed.
    pub(crate) fn space_closed(&mut self, number: u64) {
        self.gauge.again |= self.gauge.most.is_some_and(|m| m.1 == number);
    }

    /// The snapshot room, when the groups the step touched may have moved
    /// it: the largest group's, or 0 with no group.
    fn room_again(&mut self) -> Option<u64> {
        let rows = |r: &Resource| r.groups.iter().flatten().map(|h| h.g.big.rows()).max();
        let (before, mut most) = (self.gauge.most, self.gauge.most);
        for n in &self.touched {
            let Some(bytes) = self.resources.get(n).and_then(rows) else { continue };
            match most {
                Some((b, m)) if m == *n && bytes < b => self.gauge.again = true,
                Some((b, m)) if m != *n && bytes <= b => {}
                _ => most = Some((bytes, *n)),
            }
        }
        if core::mem::take(&mut self.gauge.again) {
            most = self.resources.iter().filter_map(|(n, r)| rows(r).map(|b| (b, *n))).max();
        }
        self.gauge.most = most;
        (most != before).then(|| most.map_or(0, |m| snapshot_room(m.0)))
    }

    /// Every group of the thread set to its level.
    fn set_levels(&mut self) {
        let (level, sessions) = (self.gauge.space.level(), self.sessions.resource);
        for (n, r) in &mut self.resources {
            set(r, level, sessions == Some(*n));
        }
    }

    /// The groups of resource `number`, just made, set to the thread's
    /// level.
    pub(crate) fn set_level(&mut self, number: u64) {
        let (level, sessions) = (self.gauge.space.level(), self.sessions.resource == Some(number));
        if let Some(r) = self.resources.get_mut(&number) {
            set(r, level, sessions);
        }
    }

    /// This server's `PING` now, its body into `msg`: its wall clock, and
    /// full while its thread is short or low (SHAPES 7.2 field 2).
    pub(crate) fn ping(&self, msg: &mut alloc::vec::Vec<u8>) {
        let full = self.gauge.space.level() != Level::Room;
        let p = wire::link::Ping { full, ..wire::link::Ping::at(self.wall) };
        wire::link::put_ping(msg, p).expect("kernel: a PING's body is 8 bytes");
    }
}

/// The groups of `r` set to `level`, or to [`Level::sessions`]'s for
/// `#sessions`.
fn set(r: &mut Resource, level: Level, sessions: bool) {
    let level = if sessions { level.sessions() } else { level };
    for h in r.groups.iter_mut().flatten() {
        h.g.level(level);
    }
}
