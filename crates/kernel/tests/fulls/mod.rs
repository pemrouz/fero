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
use kernel::{Answer, CallAsk, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
use wire::ask::{
    put_ask_mark, put_ask_marked_write, put_ask_more_write, put_ask_op_write, put_ask_room_write, put_ask_touch,
    put_ask_write, AskParts, Guard, Item,
};
use wire::change::{put_steps, Step, Type};
use wire::hand::{put_hand_in, put_number, put_whole_hand_in, Head, Outcome};
use wire::op::Op;
use wire::value::{put_value, Value};
use wire::{Keys, Reader};

pub use crate::heals::{hold, same, Row};

pub const OPTS: GroupOpts =
    GroupOpts { resource: [5; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// SHAPES 11.7's `disk-full`, written out here so a row does not read the
/// kernel's own constant, and `cross-partition`.
pub const DISK_FULL: u8 = 71;
pub const CROSS_PARTITION: u8 = 13;
/// SHAPES 11.7's `retry`, the cap's answer while the batch before waits.
pub const RETRY: u8 = 142;

/// The partition every row is in, but [`It::Elsewhere`]'s, in [`Q`].
pub const P: &str = "p";
pub const Q: &str = "q";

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
/// 2.11: one batch's cap, 1 MiB), written out as [`DISK_FULL`] is.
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

/// One write, as a row names it, on the row `[P, row]`.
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

    /// Its bytes as an ask's item (SHAPES 7.5 fields 14 to 16, 20); none
    /// for a bare mark, which is not a write.
    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let int = |n: i32| enc(&Value::Int(n));
        match *self {
            It::Set(r, n) => put_ask_write(&mut out, Type::Update, &rows(r), &[], None, Some(&int(n)), Guard::None),
            It::Field(r, f, n) => {
                put_ask_write(&mut out, Type::Update, &rows(r), &[Step::Text(f)], None, Some(&int(n)), Guard::None);
            }
            It::Insert(r, n) => put_ask_write(&mut out, Type::Insert, &rows(r), &[], None, Some(&int(n)), Guard::None),
            It::Remove(r) => put_ask_write(&mut out, Type::Remove, &rows(r), &[], None, None, Guard::None),
            It::Unset(r, f) => {
                put_ask_write(&mut out, Type::Remove, &rows(r), &[Step::Text(f)], None, None, Guard::None)
            }
            It::GuardedSet(r, n) => {
                put_ask_write(&mut out, Type::Update, &rows(r), &[], None, Some(&int(n)), Guard::Present);
            }
            It::GuardedRemove(r) => put_ask_write(&mut out, Type::Remove, &rows(r), &[], None, None, Guard::Present),
            It::Add(r, f, n) => {
                put_ask_op_write(&mut out, false, &rows(r), &[Step::Text(f)], &int(n), Guard::None, Op::Add)
            }
            It::Max(r, f, n) => {
                put_ask_op_write(&mut out, false, &rows(r), &[Step::Text(f)], &int(n), Guard::None, Op::Max)
            }
            It::Merge(r, k, n) => {
                let v = enc(&Value::Object(vec![(k.to_string(), Value::Int(n))]));
                put_ask_op_write(&mut out, false, &rows(r), &[], &v, Guard::None, Op::Merge);
            }
            It::Touch(r, ttl) => put_ask_touch(&mut out, &rows(r), Guard::None, ttl),
            It::Ttl(r, n, ttl) => {
                put_ask_more_write(
                    &mut out,
                    false,
                    Type::Update,
                    &rows(r),
                    &[],
                    None,
                    Some(&int(n)),
                    Guard::None,
                    ttl,
                    None,
                );
            }
            It::MarkedSet(r, n) => {
                put_ask_marked_write(&mut out, Type::Update, &rows(r), &[], None, Some(&int(n)), Guard::None);
            }
            It::MarkedRemove(r) => put_ask_marked_write(&mut out, Type::Remove, &rows(r), &[], None, None, Guard::None),
            It::Bare(slot) => put_ask_mark(&mut out, slot),
            It::RoomSet(room, given) => {
                let v = enc(&Value::Object(given.iter().map(|(k, n)| (k.to_string(), Value::Int(*n))).collect()));
                put_ask_room_write(&mut out, Type::Update, &[Step::Text(room)], &[], None, Some(&v), Guard::None);
            }
            It::RoomRemove(room) => {
                put_ask_room_write(&mut out, Type::Remove, &[Step::Text(room)], &[], None, None, Guard::None);
            }
            It::Elsewhere(r, n) => {
                let key = [Step::Text(Q), Step::Text(r)];
                put_ask_write(&mut out, Type::Update, &key, &[], None, Some(&int(n)), Guard::None);
            }
            It::Big(r, n) => {
                let v = enc(&Value::Text("x".repeat(n)));
                put_ask_write(&mut out, Type::Update, &rows(r), &[], None, Some(&v), Guard::None);
            }
        }
        out
    }
}

/// The row key `[P, row]`.
#[must_use]
pub fn rows(row: &'static str) -> [Step<'static>; 2] {
    [Step::Text(P), Step::Text(row)]
}

#[must_use]
pub fn enc(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, value);
    out
}

/// An answer, as a row reads it: its reply's link and ask number, its
/// copy, its code, the sequences of its version and current.
pub type Said = (u32, u64, u64, u8, Option<u64>, Option<u64>);

#[must_use]
pub fn said(a: &Answer) -> Said {
    (a.reply.link, a.reply.ask, a.copy, a.code, a.version.map(|v| v.seq()), a.current.map(|v| v.seq()))
}

/// The codes of `answers`.
#[must_use]
pub fn codes(answers: &[Said]) -> Vec<u8> {
    answers.iter().map(|a| a.3).collect()
}

/// A call's token here: its link and its ask number.
pub type Call = (u32, u64);

/// One change of a hand-in: its number in the run and its write.
pub type Change = (u64, It);

/// A group of [`OPTS`], made through `common`.
fn group() -> Group {
    crate::common::group(&OPTS)
}

/// One group that leads in term 1, with its log.
pub struct J {
    pub g: Group,
    pub c: Chunks,
    pub fx: Effects,
    /// Each entry appended: its index and its bytes.
    pub log: Vec<(u64, Vec<u8>)>,
    /// The next number of stream 1, of [`MARKS`] and of [`CALLS`].
    pub next: u64,
    pub marks: u64,
    pub calls: u64,
    /// The writer time the next seal stamps.
    pub clock: u64,
    /// The calls' ends the last commit answered (`Effects::ends`): each
    /// one's answer and its value's bytes.
    pub ended: Vec<(Said, Vec<u8>)>,
}

impl J {
    /// A group that has gained term 1 and sealed once, at writer time
    /// 1,000, so a write with a ttl has a writer time.
    #[must_use]
    pub fn new() -> J {
        let mut j = J {
            g: group(),
            c: Chunks::new(),
            fx: Effects::new(),
            log: Vec::new(),
            next: 1,
            marks: 1,
            calls: 1,
            clock: 1_000,
            ended: Vec::new(),
        };
        j.step(Input::Gained { term: 1, tail: &[] });
        j.seal();
        j
    }

    pub fn step(&mut self, i: Input<'_>) {
        self.g.step(&mut self.c, i, &mut self.fx);
    }

    /// The group's level, as its thread's space gives it.
    pub fn level(&mut self, level: Level) {
        self.g.level(level);
    }

    /// The answers the last step gave.
    #[must_use]
    pub fn now(&self) -> Vec<Said> {
        self.fx.answers.iter().map(said).collect()
    }

    /// The calls' ends the last step answered: each one's answer and its
    /// value's bytes.
    #[must_use]
    pub fn ends(&self) -> Vec<(Said, Vec<u8>)> {
        let fx = &self.fx;
        let value = |e: &kernel::CallEnd| {
            let at = usize::try_from(e.value.at).unwrap();
            fx.results[at..at + usize::try_from(e.value.len).unwrap()].to_vec()
        };
        fx.ends.iter().map(|e| (said(&fx.answers[usize::try_from(e.answer).unwrap()]), value(e))).collect()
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
            if self.fx.full.is_some() || now.iter().any(|a| a.3 == RETRY) {
                size /= 2;
            } else {
                assert!(now.is_empty(), "a filler is taken: {now:?}");
            }
            assert!(k < 10_000, "the batch fills");
        }
    }

    /// Every answer waiting on a record.
    #[must_use]
    pub fn waiting(&self) -> Vec<Said> {
        let mut out = Vec::new();
        self.g.waiting(&mut |a| out.push(said(&a)));
        out
    }

    /// The open batch's records.
    #[must_use]
    pub fn records(&self) -> u32 {
        self.g.open().1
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
        let stream = if it.marked() { MARKS } else { 1 };
        let bytes = it.bytes();
        let mut keys = Keys::new();
        let item = match it {
            It::Bare(slot) => Item::Mark(*slot),
            _ => Item::Write(Reader::new(&bytes).ask_write(&mut keys).expect("a row's write reads strictly")),
        };
        let parts = AskParts { stream, number, floor: 0, copy, before: 0, count: 1, item };
        let ask = kernel::Ask { reply: Reply { link: 1, tag: 4, ask: number, session: 9 }, parts };
        self.step(Input::Asks(&[ask]));
        self.now()
    }

    /// One ask of a batch of `its`, all or none (count 2 or more), with
    /// the next number of stream 1: its number and the answers at once.
    pub fn batch(&mut self, its: &[It]) -> (u64, Vec<Said>) {
        assert!(its.len() >= 2 && its.iter().all(|i| !i.marked()), "a row's batch is plain writes");
        let number = self.next;
        self.next += 1;
        let first = its[0].bytes();
        let rest: Vec<u8> = its[1..].iter().flat_map(It::bytes).collect();
        let mut keys = Keys::new();
        let w = Reader::new(&first).ask_write(&mut keys).expect("a row's write reads strictly");
        let w = wire::ask::Write { next: &rest, ..w };
        let count = u64::try_from(its.len()).unwrap();
        let parts = AskParts { stream: 1, number, floor: 0, copy: 0, before: 0, count, item: Item::Write(w) };
        let ask = kernel::Ask { reply: Reply { link: 1, tag: 4, ask: number, session: 9 }, parts };
        self.step(Input::Asks(&[ask]));
        (number, self.now())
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
        let part = format!("call-{number}");
        let mut key = Vec::new();
        put_steps(&mut key, &[Step::Text(&part), Step::Text(row)]);
        let rows = Reader::new(&key).steps().expect("a row key reads strictly");
        let reply = Reply { link: 3, tag: 4, ask: number, session: 9 };
        let ask = CallAsk { reply, stream: CALLS, number, floor: 0, copy: 0, before: 0, rows };
        self.step(Input::Call(ask));
        self.now()
    }

    /// A call taken, its take record through, and the call handed up.
    pub fn running(&mut self, row: &'static str) -> Call {
        let (call, now) = self.call(row);
        assert!(now.is_empty(), "the call is taken, and its take answers nothing: {now:?}");
        self.through();
        self.step(Input::Take);
        let up: Vec<Call> = self.fx.calls.iter().map(|c| (c.reply.link, c.reply.ask)).collect();
        assert_eq!(up, [call], "the call goes up");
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
        let head = Head { resource: OPTS.resource, group: OPTS.group, link: call.0, ask: call.1 };
        let mut out = Vec::new();
        let count = u64::try_from(changes.len()).unwrap();
        if whole {
            put_whole_hand_in(&mut out, &head, *end, count);
        } else {
            put_hand_in(&mut out, &head, *end, count);
        }
        for (number, it) in changes {
            assert!(!it.marked(), "a hand-in's change is never marked");
            put_number(&mut out, *number);
            out.extend(it.bytes());
        }
        self.step(Input::HandIn(&out));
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
        self.step(Input::Seal { clock });
        core::mem::take(&mut self.fx.batch)
    }

    /// `data`, a batch just sealed, appended, committed and applied: the
    /// answers its commit sent.
    pub fn land(&mut self, data: Vec<u8>) -> Vec<Said> {
        if data.is_empty() {
            return Vec::new();
        }
        let index = self.log.last().map_or(1, |e| e.0 + 1);
        self.step(Input::Appended { index, term: 1 });
        self.step(Input::Committed { index });
        let sent = self.now();
        self.ended = self.ends();
        self.step(Input::Apply(Entry { index, term: 1, data: &data }));
        self.log.push((index, data));
        sent
    }

    /// The open batch sealed, appended, committed and applied: its bytes
    /// and the answers its commit sent.
    pub fn through(&mut self) -> (Vec<u8>, Vec<Said>) {
        let data = self.seal();
        let sent = self.land(data.clone());
        (data, sent)
    }

    /// The applied rows, each key and value.
    #[must_use]
    pub fn rows(&self) -> Vec<(Vec<u8>, Vec<u8>)> {
        let mut out = Vec::new();
        self.g.rows(&self.c, &mut |k, _, b| out.push((k.to_vec(), b.to_vec())));
        out
    }

    /// The whole log end, each fact as its debug text, sorted.
    #[must_use]
    pub fn end(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.g.log_end(&self.c, &mut |e| out.push(format!("{e:?}")));
        out.sort_unstable();
        out
    }
}

impl Default for J {
    fn default() -> J {
        J::new()
    }
}

/// A row's check: `answers` are one `disk-full` refusal to ask `number`
/// on link `link`, at once.
pub fn refused(what: &str, answers: &[Said], link: u32, number: u64) -> Result<(), String> {
    same(what, answers.to_vec(), vec![(link, number, 0, DISK_FULL, None, None)])
}

/// A row's check: no answer in `answers` is `disk-full`.
pub fn not_refused(what: &str, answers: &[Said]) -> Result<(), String> {
    hold(answers.iter().all(|a| a.3 != DISK_FULL), &format!("{what}: refused disk-full: {answers:?}"))
}
