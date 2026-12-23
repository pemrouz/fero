//! A full disk, the kernel's half (spec/HEAL.md 2.11, "As built in the
//! kernel"; step G3's kernel half and G13's full follower).
//!
//! - [`Space`]: one a kernel thread. The free space `io` last posted with
//!   a durable mark, the reserve's size and the snapshot room, and whether
//!   space is short: free space below the reserve plus the snapshot room.
//!   None posted is never short, so slice 1, which posts none, never is.
//! - Each group's flag, set by [`Group::short`] from its thread's
//!   [`Space`]: while it is set, a data write is refused [`DISK_FULL`] at
//!   once at the door (`judge.rs`), and a hand-in taken whole beside its
//!   `too-large` (`hand.rs`). [`data`] says which writes count.
//! - A full follower: [`says`], whether a machine's pings say its disk is
//!   full, so it does not answer now, and [`gone`], whether they have said
//!   so for longer than `evict.after`, so healing treats it as gone. Each
//!   is read in `heal.rs`, so every marker sits here.
//!
//! It is pure state: free space and the time come in as numbers, so a life
//! replays from its inputs. Node does not call it yet: step HT owns Node's
//! files until it ends, so the wiring waits for it (HEAL 6).

use rule::rule;
use wire::ask::Write;
use wire::change::Type;
use wire::hand::Writes;

use crate::effect::{Answer, Effects, Verdict};
use crate::group::Group;
use crate::input::Ask;
use crate::judge::judged;
use crate::members::{Machine, FULL};

/// SHAPES 11.7's `disk-full`: a "not now" code (70 to 89), given at once
/// with no record.
pub const DISK_FULL: u8 = 71;

/// A kernel thread's view of its disk's free space (HEAL 2.11).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Space {
    free: Option<u64>,
    reserve: u64,
    room: u64,
    short: bool,
}

impl Space {
    /// Nothing posted: not short.
    #[must_use]
    pub const fn new() -> Space {
        Space { free: None, reserve: 0, room: 0, short: false }
    }

    /// The free space `io` read for a durable mark, in bytes. Gives
    /// whether short changed, so Node sets its groups' flags then.
    pub fn post(&mut self, free: u64) -> bool {
        self.free = Some(free);
        self.reckon()
    }

    /// The reserve's size, in bytes (`journal.13`; `io`'s segment
    /// maker). Gives whether short changed.
    pub fn reserve(&mut self, bytes: u64) -> bool {
        self.reserve = bytes;
        self.reckon()
    }

    /// The room one snapshot takes on the disk, in bytes (Node's reckoning).
    /// Gives whether short changed.
    pub fn room(&mut self, bytes: u64) -> bool {
        self.room = bytes;
        self.reckon()
    }

    /// Whether space is short: data writes are refused.
    #[must_use]
    pub const fn short(&self) -> bool {
        self.short
    }

    /// The free space last posted; none before the first post.
    #[must_use]
    pub const fn free(&self) -> Option<u64> {
        self.free
    }

    /// The reserve plus the snapshot room: free space below it is short.
    #[must_use]
    pub const fn threshold(&self) -> u64 {
        self.reserve.saturating_add(self.room)
    }

    /// Short again from what is posted: free space below the threshold,
    /// and exactly at it not short (`journal.15`). Gives whether it
    /// changed.
    fn reckon(&mut self) -> bool {
        let threshold = self.threshold();
        let short = rule!("journal.15", self.free.is_some_and(|free| free < threshold), off = false);
        let changed = short != self.short;
        self.short = short;
        changed
    }
}

impl Group {
    /// Its thread's [`Space`] says space is short, or not: Node calls it
    /// at each change, for every group of the thread.
    pub fn short(&mut self, short: bool) {
        self.open.short = short;
    }
}

/// Whether write `w` is data: refused while short. Every change but a
/// remove is.
#[must_use]
pub fn data(w: &Write<'_>) -> bool {
    rule!("journal.15", w.change.ty() != Type::Remove, off = false)
}

/// The door, while short (`judge.rs`): `ask`, whose first write is `w`,
/// refused [`DISK_FULL`] at once if any of its writes is data, its answer
/// pushed. Gives whether it was refused.
#[cold]
pub(crate) fn refused(ask: &Ask<'_>, w: &Write<'_>, fx: &mut Effects) -> bool {
    // A batch's writes after its first read, since the ask's read checked
    // them; one that does not is the judge's to refuse.
    if !data(w) && !w.more().any(|m| m.is_ok_and(|m| data(&m))) {
        return false;
    }
    fx.answers.push(Answer {
        reply: ask.reply,
        copy: ask.parts.copy,
        code: DISK_FULL,
        version: None,
        current: None,
        skipped: false,
        server: None,
    });
    // Nothing of the stream is read, so the judgement's mark is 0, as at
    // the cap's `retry`.
    judged(fx, Verdict::Refused(DISK_FULL), None, 0);
    true
}

/// Whether a hand-in taken whole, its changes `writes`, is data: any of
/// its changes is.
pub(crate) fn whole(mut writes: Writes<'_>) -> bool {
    writes.any(|w| data(&w.write))
}

/// Whether machine `m`'s pings say its disk is full, so it does not answer
/// now (HEAL 2.11, F-20).
#[must_use]
pub fn says(m: &Machine) -> bool {
    rule!("journal.15", m.says & FULL != 0, off = false)
}

/// Whether machine `m`'s pings have said its disk is full for longer than
/// `evict` milliseconds at `now`, so healing treats it as gone.
#[must_use]
pub fn gone(m: &Machine, now: u64, evict: u64) -> bool {
    rule!("journal.15", m.full.is_some_and(|at| now > at.saturating_add(evict)), off = false)
}
