//! A kernel thread's free space, in Node (spec/HEAL.md 2.11, "Node's and
//! `io`'s half, as built"): one [`Space`] a thread, which `io`'s posts
//! feed (tape 26) as the thread's share of the disk, each row a step hands
//! `io` spends, and the snapshot room of the thread's largest group sets.
//! At each change of its level every group of the thread is set, and a
//! group made later is set as it is made. Its pings say full while short
//! or low.

use crate::full::{Level, Space};
use crate::node::{Node, NodeIn, NodeOut};
use crate::resource::Resource;

/// The snapshot room of a group whose rows hold no byte (E-29).
const ROOM_BASE: u64 = 64 << 10;

/// The step of the snapshot room `io` hears, and the fall of the largest
/// group's rows that finds the largest again at once (HEAL 2.11, "The
/// snapshot room").
const STEP: u64 = 64 << 10;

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
    /// A bound on the largest group's rows' bytes, never below them, and
    /// the resource that set it.
    most: Option<(u64, u64)>,
    /// Whether the largest must be found again by a walk of every group:
    /// its resource fell by a step or closed, or a post came while the
    /// bound may be above it.
    again: bool,
    /// Whether the bound may be above the largest: its resource fell by
    /// less than a step.
    stale: bool,
    /// The full flag the last `PING`s said.
    said: bool,
}

impl Node {
    /// Tape 26, `io`'s post: `free` bytes on the disk, `written` of the
    /// thread's rows since its last post, the reserve's size, the disk's
    /// threads that hold groups and the disk's snapshot room. A bound that
    /// may be above the largest group is walked first, so the post's
    /// level is reckoned on the room the walk finds.
    pub(crate) fn posted(&mut self, post: &NodeIn<'_>) {
        let &NodeIn::Free { free, written, reserve, threads, room } = post else { return };
        let was = self.gauge.space.level();
        if self.gauge.stale {
            self.gauge.again = true;
            if let Some(own) = self.room_again() {
                self.gauge.space.room(own);
            }
        }
        self.gauge.space.told(free, written, reserve, threads, room);
        if self.gauge.space.level() != was {
            self.set_levels();
        }
    }

    /// This thread's snapshot room, its largest group's, rounded up to a
    /// whole 64 KiB: what `io` hears with its rows (HEAL 2.11, "The
    /// snapshot room"), so it hears of a change once each 64 KiB.
    #[must_use]
    pub fn snapshot_room(&self) -> u64 {
        self.gauge.space.own_room().saturating_add(STEP - 1) / STEP * STEP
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
    /// it: the bound's, or 0 with no group. Every group is walked only
    /// when `again` is set.
    fn room_again(&mut self) -> Option<u64> {
        let rows = |r: &Resource| r.groups.iter().flatten().map(|h| h.g.big.rows()).max();
        let (before, mut most) = (self.gauge.most, self.gauge.most);
        let g = &mut self.gauge;
        for n in &self.touched {
            let Some(bytes) = self.resources.get(n).and_then(rows) else { continue };
            match most {
                Some((b, m)) if m == *n && bytes < b => {
                    g.again |= b - bytes >= STEP;
                    g.stale = true;
                }
                Some((b, m)) if m != *n && bytes <= b => {}
                _ => (most, g.stale) = (Some((bytes, *n)), false),
            }
        }
        if core::mem::take(&mut g.again) {
            most = self.resources.iter().filter_map(|(n, r)| rows(r).map(|b| (b, *n))).max();
            g.stale = false;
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

    /// Whether the full flag changed since the last `PING`s said it: then
    /// each member link gets one at once (spec/HEAL.md 2.11).
    pub(crate) fn full_flipped(&mut self) -> bool {
        let full = self.gauge.space.level() != Level::Room;
        core::mem::replace(&mut self.gauge.said, full) != full
    }

    /// This server's `PING` now, on each of `links`: its wall clock, and
    /// full while its thread is short or low (SHAPES 7.2 field 2).
    pub(crate) fn ping(&mut self, links: &[u32], out: &mut NodeOut) {
        let full = self.gauge.space.level() != Level::Room;
        let p = wire::link::Ping { full, ..wire::link::Ping::at(self.wall) };
        let mut msg = alloc::vec::Vec::new();
        wire::link::put_ping(&mut msg, p).expect("kernel: a PING's body is 8 bytes");
        for &link in links {
            self.send(link, &msg, out);
        }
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
