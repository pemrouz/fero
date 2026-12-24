//! A full disk's rows (spec/HEAL.md 2.11, "As built in the kernel"). A
//! row returns `Err` naming what it found when the kernel gives something
//! else, so a planted mistake can be told by the rows it turns red
//! (`tests/full.rs`).
//!
//! - [`rows`]: a thread's [`Space`] alone, its posts, rows handed, its two
//!   lines and their band, and one group that leads, judging each kind of
//!   write and a call's take at each level and once it is freed, within
//!   one batch and across batches; the level of `#sessions`, and the wait
//!   `disk-full` names.
//! - [`follow`]: a full follower on healing's worlds (`heals`): kept out
//!   of "answers now", gone past `evict.after`, and a full leader.
//! - [`away`]: a short leader on healing's worlds, handing its group to a
//!   voter with room.
//! - [`props`]: plain property checks over drawn runs. A group given drawn
//!   levels, fed writes of every kind and calls, is held to a twin fed
//!   only what it took; and healing's step on drawn worlds whose machines
//!   say full and stop saying it, its own thread short at drawn times,
//!   never promotes a full follower nor hands the group to one.
//!
//! A group here ([`J`]) leads in term 1 and has sealed once (so a write
//! with a ttl has a writer time), every batch applied before the next ask:
//! the judge never needs a batch held.

#![allow(dead_code)]

pub mod away;
pub mod follow;
pub mod props;
pub mod rows;

pub use kernel::full::Level;
use kernel::full::Space;
use kernel::Input;
use wire::hand::Outcome;
use wire::value::Value;

use crate::common::ask::{self, enc, obj, Ask, What, G, O};
use crate::common::bench::{self, hand_in, head, Bench, Said};

pub use rule::plants::{hold, same, Table};

pub use wire::code::{CROSS_PARTITION, DISK_FULL, RETRY};

/// The partition of [`It::Elsewhere`]'s row; every other row is in the
/// bench's.
const Q: &str = "q";

/// A deriver reader's stream, whose writes are marked.
pub const MARKS: u64 = wire::record::MARK_STREAM | (0x2_5d1c_0b77_41aa << 12) | 3;

/// The stream a call runs in, apart from the plain writes' stream 1, so no
/// write meets the live call's `retry` (`stream-numbers.16`).
pub const CALLS: u64 = 2;

/// A reserve of 1 MiB and a snapshot room of 9 MiB: the threshold is
/// 10 MiB.
pub const RESERVE: u64 = 1 << 20;
pub const ROOM: u64 = 9 << 20;
pub const THRESHOLD: u64 = RESERVE + ROOM;

/// How far past its line free space comes before a level goes (HEAL
/// 2.11: one batch's cap, 1 MiB).
pub const BAND: u64 = 1 << 20;

/// The small room above the threshold (HEAL 2.11: 1 MiB): short comes
/// below the threshold plus it, low below the threshold.
pub const SMALL: u64 = 1 << 20;

/// The wait `disk-full`'s answer names (HEAL 2.11: 1,000 ms).
pub const WAIT_MS: u64 = 1_000;

/// A thread's space with the reserve and the room above, nothing posted.
#[must_use]
pub fn space() -> Space {
    let mut s = Space::new();
    s.reserve(RESERVE);
    s.room(ROOM);
    s
}

/// One write, as a row names it, on the row `["p", row]`.
#[derive(Clone, Debug, PartialEq)]
pub enum It {
    /// A whole-row set of an int.
    Set(&'static str, i32),
    /// A field set of an int.
    Field(&'static str, &'static str, i32),
    /// An insert of a whole row (change type 1, no `at`).
    Insert(&'static str, i32),
    /// A whole-row remove.
    Remove(&'static str),
    /// A field remove.
    Unset(&'static str, &'static str),
    /// A set guarded on the row being there.
    GuardedSet(&'static str, i32),
    /// A remove guarded on the row being there.
    GuardedRemove(&'static str),
    /// An add of an int to a field (an op).
    Add(&'static str, &'static str, i32),
    /// A max of an int at a field (an op).
    Max(&'static str, &'static str, i32),
    /// A merge of one key into the row (an op).
    Merge(&'static str, &'static str, i32),
    /// A touch with a ttl (an op).
    Touch(&'static str, u64),
    /// A whole-row set with a ttl.
    Ttl(&'static str, i32, u64),
    /// A deriver's marked set or remove (stream [`MARKS`]).
    MarkedSet(&'static str, i32),
    MarkedRemove(&'static str),
    /// A deriver's bare mark of an output slot.
    Bare(u16),
    /// A room's set of rows to ints, and its remove: the room is the row
    /// key's one step.
    RoomSet(&'static str, &'static [(&'static str, i32)]),
    RoomRemove(&'static str),
    /// A whole-row set of an int on the row `[Q, row]`, another partition.
    Elsewhere(&'static str, i32),
    /// A whole-row set of a text of this many bytes, to fill a batch.
    Big(&'static str, usize),
}

impl It {
    /// Whether the page counts it as data (HEAL 2.11, "Which writes count
    /// as data"): every write but a remove; a bare mark is none.
    #[must_use]
    pub fn data(&self) -> bool {
        !matches!(
            self,
            It::Remove(_)
                | It::Unset(..)
                | It::GuardedRemove(_)
                | It::MarkedRemove(_)
                | It::Bare(_)
                | It::RoomRemove(_)
        )
    }

    /// Whether it is a deriver's, in stream [`MARKS`].
    #[must_use]
    pub fn marked(&self) -> bool {
        matches!(self, It::MarkedSet(..) | It::MarkedRemove(_) | It::Bare(_))
    }

    /// It as the bench's ask, in its stream.
    fn ask(&self) -> Ask {
        let int = Value::Int;
        let a = match *self {
            It::Set(r, n) => ask::set(r, &[], int(n)),
            It::Field(r, f, n) => ask::set(r, &[f], int(n)),
            It::Insert(r, n) => ask::ask(r, &[], What::Insert(int(n))),
            It::Remove(r) => ask::remove(r, &[]),
            It::Unset(r, f) => ask::remove(r, &[f]),
            It::GuardedSet(r, n) => ask::set(r, &[], int(n)).guard(G::Present),
            It::GuardedRemove(r) => ask::remove(r, &[]).guard(G::Present),
            It::Add(r, f, n) => ask::add(r, &[f], int(n)),
            It::Max(r, f, n) => ask::op(r, &[f], O::Max, int(n)),
            It::Merge(r, k, n) => ask::op(r, &[], O::Merge, obj(&[(k, int(n))])),
            It::Touch(r, ttl) => ask::touch(r, ttl),
            It::Ttl(r, n, ttl) => ask::set(r, &[], int(n)).ttl(ttl),
            It::MarkedSet(r, n) => ask::set(r, &[], int(n)).marked(),
            It::MarkedRemove(r) => ask::remove(r, &[]).marked(),
            It::Bare(slot) => ask::ask("", &[], What::Mark(slot)),
            It::RoomSet(room, given) => {
                let given: Vec<(&str, Value)> = given.iter().map(|&(k, n)| (k, int(n))).collect();
                ask::room(Some(obj(&given))).part(room)
            }
            It::RoomRemove(room) => ask::room(None).part(room),
            It::Elsewhere(r, n) => ask::set(r, &[], int(n)).part(Q),
            It::Big(r, n) => ask::set(r, &[], Value::Text("x".repeat(n))),
        };
        a.stream(if self.marked() { MARKS } else { 1 })
    }
}

/// The codes of `answers`.
#[must_use]
pub fn codes(answers: &[Said]) -> Vec<u8> {
    answers.iter().map(|a| a.code).collect()
}

/// A call's token here: its link and its ask number.
pub type Call = (u32, u64);

/// One change of a hand-in: its number in the run and its write.
pub type Change = (u64, It);

/// One group that leads in term 1, on the door tests' bench. Its `ask`,
/// `seal` and `through` stand in the bench's place: an ask is an [`It`], a
/// seal's clock is a millisecond on from the last's, and a batch goes to
/// its apply at once.
pub struct J {
    b: Bench,
    /// The next number of [`MARKS`] and of [`CALLS`].
    pub marks: u64,
    pub calls: u64,
}

impl core::ops::Deref for J {
    type Target = Bench;
    fn deref(&self) -> &Bench {
        &self.b
    }
}

impl core::ops::DerefMut for J {
    fn deref_mut(&mut self) -> &mut Bench {
        &mut self.b
    }
}

impl J {
    /// A group that has gained term 1 and sealed once, at writer time
    /// 1,001, so a write with a ttl has a writer time.
    #[must_use]
    pub fn new() -> J {
        let mut j = J { b: Bench { clock: 1_000, ..Bench::lead(1) }, marks: 1, calls: 1 };
        j.seal();
        j
    }

    /// The group's level, as its thread's space gives it.
    pub fn level(&mut self, level: Level) {
        self.g.level(level);
    }

    /// The open batch filled with records, at room, until a bare mark,
    /// the least an item takes (SHAPES 5.2), no longer fits what is left:
    /// a call's take or a data write that comes next stops the step for
    /// the seal, or with the batch before waiting for its place is
    /// refused `retry` (`links.4`).
    pub fn fill(&mut self) {
        self.level(Level::Room);
        let mut size = 64 << 10;
        let mut k = 0usize;
        while size > 0 {
            const NAMES: [&str; 4] = ["f0", "f1", "f2", "f3"];
            let it = if size > 1 { It::Big(NAMES[k % NAMES.len()], size) } else { It::Bare(0) };
            k += 1;
            let (_, now) = self.ask(&it);
            if self.fx.full.is_some() || now.iter().any(|a| a.code == RETRY) {
                size /= 2;
            } else {
                assert!(now.is_empty(), "a filler is taken: {now:?}");
            }
            assert!(k < 10_000, "the batch fills");
        }
    }

    /// One ask of `it` with the next number of its stream, on link 1 with
    /// the number as its ask number: its number and the answers at once.
    pub fn ask(&mut self, it: &It) -> (u64, Vec<Said>) {
        let number = if it.marked() {
            self.marks += 1;
            self.marks - 1
        } else {
            self.next += 1;
            self.next - 1
        };
        (number, self.ask_as(it, number))
    }

    /// One ask of `it` numbered `number` in its stream, the number before
    /// it 0: the answers at once.
    pub fn ask_as(&mut self, it: &It, number: u64) -> Vec<Said> {
        self.ask_copy(it, number, 0)
    }

    /// One ask of `it` as [`J::ask_as`], its copy `copy` (SHAPES 7.5 field
    /// 9: 0 a first send, above 0 a later copy of the same ask).
    pub fn ask_copy(&mut self, it: &It, number: u64, copy: u64) -> Vec<Said> {
        self.judge(&Ask { number: Some(number), token: Some((1, number)), copy, ..it.ask() })
    }

    /// One ask of a batch of `its`, all or none (count 2 or more), with
    /// the next number of stream 1: its number and the answers at once.
    pub fn batch(&mut self, its: &[It]) -> (u64, Vec<Said>) {
        assert!(its.len() >= 2 && its.iter().all(|i| !i.marked()), "a row's batch is plain writes");
        let number = self.next;
        self.next += 1;
        let all: Vec<Ask> = its.iter().map(It::ask).collect();
        (number, self.judge(&Ask { number: Some(number), token: Some((1, number)), ..ask::batch(&all) }))
    }

    /// A call on the row `[call-<n>, row]`, a partition of its own, in
    /// stream [`CALLS`] on link 3: its token, and the answers at once.
    pub fn call(&mut self, row: &'static str) -> (Call, Vec<Said>) {
        let number = self.calls;
        self.calls += 1;
        ((3, number), self.call_as(row, number))
    }

    /// A call as [`J::call`], numbered `number` in its stream, the number
    /// before it 0: the answers at once.
    pub fn call_as(&mut self, row: &'static str, number: u64) -> Vec<Said> {
        let call = ask::ask(row, &[], What::Call).part(&*format!("call-{number}")).stream(CALLS);
        let call = Ask { number: Some(number), ..call };
        assert_eq!(call.name(), (3, number), "a call goes on link 3 as its number");
        self.judge(&call)
    }

    /// A call taken, its take record through, and the call handed up.
    pub fn running(&mut self, row: &'static str) -> Call {
        let (call, now) = self.call(row);
        assert!(now.is_empty(), "the call is taken, and its take answers nothing: {now:?}");
        self.through();
        assert_eq!(self.take(), [call], "the call goes up");
        call
    }

    /// A hand-in of `call`'s changes, taken whole when `whole`, with no
    /// end: the answers at once, and each one's number in the run.
    pub fn hand(&mut self, call: Call, changes: &[Change], whole: bool) -> (Vec<Said>, Vec<u64>) {
        self.hand_ending(call, changes, whole, &Outcome::Goes)
    }

    /// A hand-in as [`J::hand`], ending the call with `end`.
    pub fn hand_ending(
        &mut self,
        call: Call,
        changes: &[Change],
        whole: bool,
        end: &Outcome<'_>,
    ) -> (Vec<Said>, Vec<u64>) {
        assert!(!changes.iter().any(|(_, it)| it.marked()), "a hand-in's change is never marked");
        let changes: Vec<Ask> = changes.iter().map(|(n, it)| Ask { number: Some(*n), ..it.ask() }).collect();
        self.step(Input::HandIn(&hand_in(&head(call), *end, whole, &changes)));
        let numbers = self.fx.hands.iter().map(|h| h.number).collect();
        (self.now(), numbers)
    }

    /// The open batch sealed at the next writer time: its bytes, empty
    /// when it held no record.
    pub fn seal(&mut self) -> Vec<u8> {
        self.clock += 1;
        let clock = self.clock;
        self.seal_at(clock)
    }

    /// The open batch sealed at writer time `clock`.
    pub fn seal_at(&mut self, clock: u64) -> Vec<u8> {
        self.clock = self.clock.max(clock);
        self.b.seal()
    }

    /// The batch just sealed, if it holds a record, placed, committed and
    /// applied: the answers its commit sent.
    pub fn land(&mut self) -> Vec<Said> {
        if self.waits.is_none() {
            return Vec::new();
        }
        let index = self.place();
        let sent = self.commit(index);
        self.apply(index);
        sent
    }

    /// The open batch sealed, placed, committed and applied: its bytes and
    /// the answers its commit sent.
    pub fn through(&mut self) -> (Vec<u8>, Vec<Said>) {
        (self.seal(), self.land())
    }
}

impl Default for J {
    fn default() -> J {
        J::new()
    }
}

/// A refusal by `code` to a token's link and ask number, at once.
pub fn refusal((link, number): Call, code: u8) -> Said {
    Said { link, ..bench::refused(number, code) }
}

/// A `disk-full` refusal to a token's link and ask number.
pub fn full(call: Call) -> Said {
    refusal(call, DISK_FULL)
}

/// A row's check: `answers` are one `disk-full` refusal to ask `number`
/// on link `link`, at once.
pub fn refused(what: &str, answers: &[Said], link: u32, number: u64) -> Result<(), String> {
    same(what, answers.to_vec(), vec![full((link, number))])
}

/// A row's check: no answer in `answers` is `disk-full`.
pub fn not_refused(what: &str, answers: &[Said]) -> Result<(), String> {
    hold(answers.iter().all(|a| a.code != DISK_FULL), &format!("{what}: refused disk-full: {answers:?}"))
}

/// A call's end answered at its commit, with its value.
pub fn ended((link, number): Call, value: Vec<u8>) -> Said {
    Said { link, value: Some(value), ..bench::refused(number, 0) }
}
