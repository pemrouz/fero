//! A full disk, the kernel's half (spec/HEAL.md 2.11, "As built in the
//! kernel").
//!
//! - [`Space`]: one a kernel thread. Its share of the free space `io`
//!   last posted, less the rows handed `io` since that no post holds;
//!   the reserve's size and the snapshot room; and its [`Level`]: low
//!   below the threshold, the reserve plus the snapshot room; short below
//!   the threshold plus [`SMALL`]; each until free space is past its line
//!   by [`BAND`]. None posted has room, so slice 1, which posts none, is
//!   never short.
//! - Each group's level, one byte of its open batch, set by
//!   [`Group::level`] from its thread's [`Space`]: short or low, a data
//!   write is refused [`DISK_FULL`] at once at the door (`judge.rs`), and
//!   a hand-in taken whole beside its `too-large` (`hand.rs`); [`data`]
//!   says which writes count. Once low a call's take is refused too
//!   (`calls.rs`, [`call_refused`]). A group of `#sessions` takes its
//!   level from [`Level::sessions`]: low alone, never short.
//! - A short leader: [`short_hands_away`], read by `Heal::short`, so a
//!   step that leads hands the group to a voter with room, and by
//!   [`Space::keeps_awake`], so its group never goes quiet before.
//! - A full follower: [`says`], whether a machine's pings say its disk is
//!   full, so it does not answer now, and [`gone`], whether they have said
//!   so for longer than `evict.after`, so healing treats it as gone. Each
//!   is read in `heal/`, so every marker sits here.
//! - [`retry_after`]: the wait `disk-full`'s answer names, which Node
//!   writes where an answer becomes a message (`route.rs`).
//!
//! It is pure state: free space and the time come in as numbers, so a life
//! replays from its inputs. Node holds one `Space` a thread and feeds it
//! (`space.rs`; HEAL 2.11, "Node's and `io`'s half, as built").

use rule::rule;
use wire::ask::Write;
use wire::change::Type;
use wire::hand::Writes;

use crate::effect::{Answer, Effects, Verdict};
use crate::group::Group;
use crate::input::{Ask, CallAsk};
use crate::judge::judged;
use crate::members::{Machine, FULL};

pub use wire::code::DISK_FULL;

/// How far past its line free space must come before a level goes (HEAL
/// 2.11): one batch's cap (`links.4`), the most one seal hands `io`, so
/// free space that moves by less does not flip the level.
pub const BAND: u64 = 1 << 20;

/// The small room, of a thread's share of the disk: the room between the
/// two lines (HEAL 2.11). Short comes below the threshold plus it, low
/// below the threshold. Calls' takes and `#sessions`' writes may use it,
/// shared with what any level takes; one open batch may take it all.
pub const SMALL: u64 = 1 << 20;

/// The wait `disk-full`'s answer names, in milliseconds (SHAPES 7.5 field
/// 6; HEAL 2.11): a client waits it in full before it tries again.
pub const AGAIN_MS: u64 = 1_000;

/// A thread's level of free space, one byte (HEAL 2.11): room; short, data
/// writes refused; low, calls' takes and `#sessions`' writes refused too.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Room = 0,
    Short = 1,
    Low = 2,
}

impl Level {
    /// The level Node gives a group of `#sessions` at its thread's level
    /// (HEAL 2.11): low alone, room else, so renews, registers and the
    /// lapse writer's removes go on while data is refused, until low.
    #[must_use]
    pub const fn sessions(self) -> Level {
        match self {
            Level::Low => Level::Low,
            Level::Room | Level::Short => Level::Room,
        }
    }
}

/// The retry-after Node writes in an answer of `code` (SHAPES 7.5 field 6;
/// `route.rs`): [`AGAIN_MS`] for `disk-full`; none for every other code,
/// so field 6 holds 0 where it is carried, as for `retry`.
#[must_use]
pub const fn retry_after(code: u8) -> Option<u64> {
    if code == DISK_FULL {
        Some(AGAIN_MS)
    } else {
        None
    }
}

/// A kernel thread's view of its disk's free space (HEAL 2.11).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Space {
    free: Option<u64>,
    /// The disk's threads the last post named, of whose free space this
    /// thread holds a share.
    threads: u32,
    /// The bytes of the rows handed `io` that no post holds yet.
    pending: u64,
    reserve: u64,
    /// The thread's own snapshot room, and the disk's the last post
    /// named: its threads' largest.
    room: u64,
    disk: u64,
    level: Level,
}

impl Space {
    /// Nothing posted: room.
    #[must_use]
    pub const fn new() -> Space {
        Space { free: None, threads: 1, pending: 0, reserve: 0, room: 0, disk: 0, level: Level::Room }
    }

    /// The free space `io` read, in bytes, and the bytes of this thread's
    /// rows it wrote since its last post, all before this one. Gives
    /// whether the level changed, so Node sets its groups' levels then.
    pub fn post(&mut self, free: u64, written: u64) -> bool {
        self.free = Some(free);
        self.pending = self.pending.saturating_sub(written);
        self.reckon()
    }

    /// `io`'s post (tape 26) at once: the disk's free space, of which this
    /// thread takes its share among the disk's `threads`; the bytes of its
    /// rows written since its last post; the reserve's size; the disk's
    /// snapshot room. One reckoning, so no step between them moves the
    /// level. Gives whether it changed.
    pub fn told(&mut self, free: u64, written: u64, reserve: u64, threads: u32, room: u64) -> bool {
        self.reserve = reserve;
        self.threads = threads;
        self.disk = room;
        self.post(free, written)
    }

    /// A row of `bytes` handed `io` to write: it counts against the free
    /// space at once, until a post holds it. Gives whether the level
    /// changed.
    pub fn spent(&mut self, bytes: u64) -> bool {
        self.pending = self.pending.saturating_add(bytes);
        self.reckon()
    }

    /// The reserve's size, in bytes (`journal.13`; `io`'s segment
    /// maker). Gives whether the level changed.
    pub fn reserve(&mut self, bytes: u64) -> bool {
        self.reserve = bytes;
        self.reckon()
    }

    /// The room one snapshot of this thread's takes on the disk, in bytes
    /// (Node's reckoning). Gives whether the level changed.
    pub fn room(&mut self, bytes: u64) -> bool {
        self.room = bytes;
        self.reckon()
    }

    /// This thread's own snapshot room, as [`Space::room`] gave it.
    #[must_use]
    pub const fn own_room(&self) -> u64 {
        self.room
    }

    /// Its level: room, short (data refused) or low (calls' takes refused
    /// too).
    #[must_use]
    pub const fn level(&self) -> Level {
        self.level
    }

    /// Whether each group a copy of this thread leads is kept awake, what
    /// Node gives as quiet's busy fact (`quiet::Facts::busy`, HEAL 2.9)
    /// for each copy it leads, beside its Raft's own (HEAL 2.11): while
    /// short or low. A quiet group's followers send no `APPENDED` and a
    /// target must answer now, so a group to be handed away must not go
    /// quiet. It reads `short_hands_away`, so it turns off with it.
    #[inline]
    #[must_use]
    pub fn keeps_awake(&self) -> bool {
        short_hands_away(self.level != Level::Room)
    }

    /// The free space the level is judged on: its share of the last posted,
    /// reckoned at the threshold now, less the rows handed since that it
    /// does not hold; none before the first post.
    #[must_use]
    pub fn free(&self) -> Option<u64> {
        self.free.map(|free| share(free, self.threshold(), self.threads).saturating_sub(self.pending))
    }

    /// The reserve plus the larger of the thread's snapshot room and the
    /// disk's, so no thread takes the room the disk's largest cut needs
    /// (`journal.15`): free space below it is low.
    #[must_use]
    pub const fn threshold(&self) -> u64 {
        let room = if self.room > self.disk { self.room } else { self.disk };
        self.reserve.saturating_add(room)
    }

    /// The level again from what is posted and handed (`journal.15`): low
    /// comes below the threshold, short below the threshold plus [`SMALL`],
    /// exactly at a line not under it, and each goes once free space is at
    /// its line plus [`BAND`]. So a thread is short before it is low, and
    /// low goes before short. Off, it is always room. Gives whether it
    /// changed.
    fn reckon(&mut self) -> bool {
        let past = |on: bool, line: u64| if on { line.saturating_add(BAND) } else { line };
        let low = past(self.level == Level::Low, self.threshold());
        let short = past(self.level != Level::Room, self.threshold().saturating_add(SMALL));
        let level = rule!(
            "journal.15",
            match self.free() {
                Some(free) if free < low => Level::Low,
                Some(free) if free < short => Level::Short,
                _ => Level::Room,
            },
            off = Level::Room
        );
        let changed = level != self.level;
        self.level = level;
        changed
    }
}

/// A thread's share of `free` bytes on a disk of `threads` (HEAL 2.11,
/// "Each thread's share"): `threshold`, plus a 1/`threads` part of the
/// space above it; free space at or below the threshold whole.
const fn share(free: u64, threshold: u64, threads: u32) -> u64 {
    if free <= threshold || threads <= 1 {
        free
    } else {
        threshold + (free - threshold) / threads as u64
    }
}

/// How far a thread's share may drift from its share of the free space
/// `io` reads before `io` posts again (HEAL 2.11, "What is posted"):
/// 64 KiB, a snapshot room's floor.
pub const DRIFT: u64 = 64 << 10;

/// Whether a thread whose last post read `was` bytes free, with `wrote`
/// bytes of its rows written since, may hold a share [`DRIFT`] or more
/// from its share of `free` on a disk of `threads` (HEAL 2.11, "What is
/// posted"). Its share moves by between a 1/`threads` part of the fall
/// and the whole fall, and its rows count in full, so a post goes when
/// either is that far from them.
#[must_use]
pub fn drifted(was: u64, free: u64, wrote: u64, threads: u32) -> bool {
    let t = threads.max(1) as u64;
    // Free space freed is a fall below 0: its part and the rows add.
    let part = if was >= free { ((was - free) / t).abs_diff(wrote) } else { ((free - was) / t).saturating_add(wrote) };
    was.abs_diff(free.saturating_add(wrote)) >= DRIFT || part >= DRIFT
}

impl Group {
    /// Sets its level, one byte of its open batch: its thread's
    /// [`Space`]'s, or for a group of `#sessions` the level
    /// [`Level::sessions`] gives. Node calls it at each change, for every
    /// group of the thread, and for each group it makes.
    pub fn level(&mut self, level: Level) {
        self.open.level = level;
    }
}

/// Whether write `w` is data: refused while short or low. Every change but
/// a remove is.
#[must_use]
pub fn data(w: &Write<'_>) -> bool {
    rule!("journal.15", w.change.ty() != Type::Remove, off = false)
}

/// The door, while short or low (`judge.rs`): `ask`, whose first write is `w`,
/// refused [`DISK_FULL`] at once if any of its writes is data, its answer
/// pushed. Gives whether it was refused.
#[cold]
pub(crate) fn refused(ask: &Ask<'_>, w: &Write<'_>, fx: &mut Effects) -> bool {
    // A batch's writes after its first read, since the ask's read checked
    // them; one that does not is the judge's to refuse.
    if !data(w) && !w.more().any(|m| m.is_ok_and(|m| data(&m))) {
        return false;
    }
    fx.answers.push(ask.answer(DISK_FULL));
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

/// The first of a step's writes that is data, by its place.
pub(crate) fn first(mut writes: wire::step::Walk<'_>) -> Option<u64> {
    let mut at = 0;
    while let Some(w) = writes.write() {
        if data(&w) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// A call's take once low (`calls.rs`, after the cap's check and before
/// the stream check): refused [`DISK_FULL`] at once, as a data write is at
/// the door, with no record and its stream's mark not moved. Off, a call
/// is taken at any level. Gives whether it was refused.
#[cold]
pub(crate) fn call_refused(call: &CallAsk<'_>, fx: &mut Effects) -> bool {
    if !rule!("journal.15", true, off = false) {
        return false;
    }
    fx.answers.push(Answer::plain(call.reply, call.copy, DISK_FULL));
    judged(fx, Verdict::Refused(DISK_FULL), None, 0);
    true
}

/// Whether a leader whose thread is short or low hands its groups away
/// (HEAL 2.11; `Heal::short`): `short`, as Node tells it. Off, never.
#[must_use]
pub(crate) fn short_hands_away(short: bool) -> bool {
    rule!("journal.15", short, off = false)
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
