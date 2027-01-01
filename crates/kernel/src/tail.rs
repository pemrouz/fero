//! The tail (DESIGN 2.6): what a leader holds for the records it judged
//! until their entries apply, and the answers that wait on them.
//!
//! - **A tail row**, one a record the judge put in the open batch: its
//!   slot, sequence, stream and numbers, what kind of record it is, where
//!   its key sat when judged (a place's row number or an overlay id), the
//!   spans of its field path and value in the batch's bytes, the version
//!   its answer names, and who waits for that answer. The apply from tail
//!   rows reads these, with no hash and no parse (`row-store.2`, CP4).
//! - **A batch row**, one a sealed batch: its local number, its Raft index
//!   (0 until appended), its term, whether this copy judged it in this
//!   term, how many tail rows it holds, and its writer time.
//! - **Rests**, a small list: answers with no record of their own (a first
//!   send's refusal, a `skipped`, a repeat whose kept answer has not
//!   committed), each with what it rests on.
//!
//! **What an answer rests on** is one number: an entry's index, or a local
//! batch number tagged with [`BATCH`], the top bit, while its batch has no
//! index that has committed. A kept answer on the log-end layer of the
//! stream table names its record the same way: by its batch's number from
//! the judge until the commit reaches the batch, and by the entry's index
//! from then on, as the applied layer does. So both layers hold an entry's
//! index for every committed record, and a loss, which copies the applied
//! layer into the log end's, copies one unit.
//!
//! **The commit** walks the batch rows past those it walked before whose
//! index is at or below the commit index, in order: for each of their tail
//! rows it writes the entry's index into the kept answer on the log end and
//! sends the answer that waits; then it sends the rests now due. Answers
//! wait unless their rule is off: a resend's logged refusal under
//! `writer-judging.2`, a taken write's and a remove of nothing's under
//! `writer-judging.10`; switched off, each goes at once.
//!
//! **The apply** reads the oldest batch row's tail rows when it is the
//! entry (`apply.rs`), then pops the batch rows of entries at or below the
//! one applied, with their tail rows.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use rule::rule;
use wire::code::DONE;
use wire::num::{ix, ix64, len64, varint_into};
use wire::record::{Body, Numbers, Outcome};
use wire::Version;

use crate::effect::{Answer, Effects, Reply};
use crate::judge::{CONFLICT, FENCED};
use crate::overlay::Overlay;
use crate::streams::{Side, Streams};
#[cfg(feature = "tally")]
use crate::tally::{size, Touched};

/// The tag of a local batch number where an entry's index could stand: the
/// top bit, which no index reaches.
pub(crate) const BATCH: u64 = 1 << 63;

/// Where a record's key sat when the judge took it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    /// No place and no overlay entry: a refusal or a remove of nothing on a
    /// key not there.
    None,
    /// The place of this row number.
    Row(u32),
    /// The overlay entry of this id; the overlay keeps it while a tail row
    /// names it.
    Overlay(u32),
}

/// What a record is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A change of type update: a whole-row set or a field write; true when its value holds bytes.
    Update(bool),
    /// A whole-row set whose record has more flags: it carries the row's
    /// end, field 12, right after its value, and its length, field 15,
    /// last (`writer-time.4`: a set with a ttl, a touch, or a whole-row op
    /// with one), or ties its row to its stream (`presence-rows.4`), or
    /// both. Its flags are [`Kind::HOLDS`], [`Kind::ENDS`], [`Kind::TIES`]
    /// and [`Kind::LOCKS`]: flags, not kinds, for [`Kind::Nothing`]'s
    /// reason.
    Ending(u8),
    /// A change of type remove: a whole remove or a field remove, or an
    /// expiry (record kind 3, `writer-time.5`).
    Remove,
    /// A remove of nothing: an outcome with no change (`judged-writes.4`).
    /// True for a room write that made no record (outcome 4; spec/SURFACE.md
    /// 5.9, "The answers"), whose answer is its own version on every copy,
    /// where a remove of nothing's is its row's version before it. A flag,
    /// not a kind of its own: an eighth kind lays the apply's match of a
    /// record's kind out as a jump table, 8 instructions a record more.
    Nothing(bool),
    /// A resend's refusal, logged with its code (`client-sessions.7`), a
    /// deriver's marked write's on any copy (`srchi-marks.6`), or, with
    /// code 60, a session's end in the group, on any copy (stage L,
    /// `lapse.rs`), which raises no mark and keeps no answer.
    Refusal(u8),
    /// A call taken: the take record, an outcome with no change
    /// (`stream-numbers.5`). It names no place and no answer waits on it:
    /// a call's answer is its run's (`calls.rs`).
    Call,
    /// A deriver's bare mark: no key, no place and no change, only its
    /// slot and numbers (`srchi-marks.12`).
    Mark,
}

impl Kind {
    /// [`Kind::Ending`]'s flags: its value holds bytes, its record carries
    /// the row's end and length, it ties its row to its stream, and a lock,
    /// field 13, sits between the end and its length.
    pub(crate) const HOLDS: u8 = 1;
    pub(crate) const ENDS: u8 = 2;
    pub(crate) const TIES: u8 = 4;
    pub(crate) const LOCKS: u8 = 8;

    /// A whole-row set's kind: [`Kind::Ending`] with an end or a tie, else
    /// [`Kind::Update`]; `locks` says a lock sits after its end.
    #[inline]
    pub(crate) fn set(holds: bool, ends: bool, ties: bool, locks: bool) -> Kind {
        if ends | ties {
            let more = if ends { Kind::ENDS | if locks { Kind::LOCKS } else { 0 } } else { 0 };
            Kind::Ending(u8::from(holds) | more | if ties { Kind::TIES } else { 0 })
        } else {
            Kind::Update(holds)
        }
    }

    /// The kind of the record `body`, read from bytes, as far as its
    /// answer goes: a change is an update, whatever it does.
    #[inline]
    pub(crate) fn of(body: &Body<'_>) -> Kind {
        match *body {
            Body::Outcome { outcome: Outcome::Nothing, .. } => Kind::Nothing(false),
            Body::Outcome { outcome: Outcome::RoomNothing, .. } => Kind::Nothing(true),
            Body::Outcome { outcome: Outcome::Refusal(code), .. } => Kind::Refusal(code),
            Body::Outcome { outcome: Outcome::CallTaken, .. } => Kind::Call,
            Body::Mark { .. } => Kind::Mark,
            _ => Kind::Update(false),
        }
    }

    /// What such a record tells its ask, at once or as its kept answer: a
    /// code, a done one's version, the version a `conflict` met, and
    /// whether it is `skipped`. `v` is the record's own version, and
    /// `before` its key's just before it.
    #[inline]
    pub(crate) fn told(self, v: Version, before: Version) -> (u8, Option<Version>, Option<Version>, bool) {
        match self {
            Kind::Update(_) | Kind::Ending(_) | Kind::Remove => (DONE, Some(v), None, false),
            // A room write's that made no record keeps its own version.
            Kind::Nothing(room) => (DONE, Some(if room { v } else { before }), None, false),
            Kind::Refusal(code) => (code, None, (code == CONFLICT).then_some(before), false),
            // A call's answer is its run's, so a repeat of it is told
            // `skipped`.
            Kind::Call => (DONE, None, None, true),
            // Done, with no version: a bare mark changes no row.
            Kind::Mark => (DONE, None, None, false),
        }
    }

    /// The one version such a record names in its answer, 0 for none.
    pub(crate) fn named(self, v: Version, before: Version) -> Version {
        let (_, version, current, _) = self.told(v, before);
        version.or(current).unwrap_or(Version::ZERO)
    }
}

/// The most bytes a number takes as a value in its one legal form: a tag
/// and 8 bytes (SHAPES 4).
const NUMBER_MOST: u32 = 9;

/// The result an op made (spec/SURFACE.md 5.6, pick 8), a number in
/// its one legal form, kept with its answer until the commit sends it: a
/// sealed batch leaves the group with the caller, so the commit cannot
/// read the record's value back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Made {
    len: u8,
    bytes: [u8; ix(NUMBER_MOST)],
}

impl Made {
    /// The result `value`, a number's bytes.
    ///
    /// # Panics
    /// When `value` is longer than a number: the judge's fault.
    pub(crate) fn of(value: &[u8]) -> Made {
        let len = len64(value);
        let len = u8::try_from(len).ok().filter(|&n| u32::from(n) <= NUMBER_MOST);
        let Some(len) = len else { panic!("kernel: an op's result is a number, of at most 9 bytes") };
        let mut made = Made { len, bytes: [0; ix(NUMBER_MOST)] };
        made.bytes[..ix(u32::from(len))].copy_from_slice(value);
        made
    }

    /// The place `n` of the write a client's batch is refused for (SHAPES
    /// 7.5 `ANSWER` field 16): its varint's bytes, which a place of 9 bytes
    /// or fewer always fits, since a batch is at most a frame.
    pub(crate) fn place(n: u64) -> Made {
        let mut room = [0u8; 10];
        let len = varint_into(&mut room, n);
        Made::of(&room[..len])
    }

    /// Its bytes.
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes[..ix(u32::from(self.len))]
    }

    /// The answer of a client's batch (spec/SURFACE.md 5.8 pick 2): its
    /// items' list, too long to sit here, kept in the tail's lists under
    /// `key` until its answer goes.
    pub(crate) fn list(key: u64) -> Made {
        let mut made = Made { len: LIST, bytes: [0; ix(NUMBER_MOST)] };
        made.bytes[..8].copy_from_slice(&key.to_le_bytes());
        made
    }

    /// Whether it names a repeat's plan ([`Tail::keep_plan`]).
    fn is_plan(&self) -> bool {
        self.len == PLAN
    }

    /// The key of the list it names, if it names one.
    fn list_key(&self) -> Option<u64> {
        let mut key = [0u8; 8];
        key.copy_from_slice(&self.bytes[..8]);
        (self.len >= PLAN).then_some(u64::from_le_bytes(key))
    }
}

/// A [`Made`]'s length that names a batch's list: no number is that long.
const LIST: u8 = u8::MAX;

/// One that names a repeat's plan, kept as a batch's list is.
const PLAN: u8 = LIST - 1;

/// Where the tail stood before a batch's first item (`writer-judging.6`;
/// `whole.rs`): a refused item puts it back there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mark {
    rows: u32,
    pushed: u64,
    rests: u32,
    made: u32,
}

impl Mark {
    /// How many tail rows had ever been pushed when it was taken.
    pub(crate) fn pushed(&self) -> u64 {
        self.pushed
    }
}

/// Some bytes of a batch: where they start and how many there are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Bytes {
    pub(crate) at: u32,
    pub(crate) len: u32,
}

/// One record the judge took.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Row {
    /// The record's slot sequence: its version under epoch 0.
    pub(crate) seq: u64,
    /// Its writer's numbers (`stream-numbers.1`, `.9`).
    pub(crate) number: u64,
    pub(crate) floor: u64,
    /// Its stream's number in the stream table, found when judged.
    pub(crate) sid: u32,
    pub(crate) slot: u16,
    pub(crate) kind: Kind,
    pub(crate) spot: Spot,
    /// The field path's bytes, its count first, and the value's, in the
    /// batch; none for a record with no change.
    pub(crate) path: Bytes,
    pub(crate) value: Bytes,
    /// The version the answer names: the record's for a change, the row's
    /// as it stood for a remove of nothing, the row's at the log end for a
    /// `conflict`, the fence for a `fenced`.
    pub(crate) version: Version,
    /// The token and copy of the ask whose answer waits for the commit;
    /// none once that answer has gone, or when it went at once.
    pub(crate) reply: Option<(Reply, u64)>,
}

impl Row {
    /// The row of a record of sequence `seq` with its writer's numbers `n`,
    /// and no more: no place, no bytes, no version its answer names, and
    /// no answer that waits on it. Each maker adds what its record has.
    #[inline]
    pub(crate) fn new(seq: u64, n: &Numbers, sid: u32, slot: u16, kind: Kind) -> Row {
        Row {
            seq,
            number: n.number,
            floor: n.floor,
            sid,
            slot,
            kind,
            spot: Spot::None,
            path: Bytes::default(),
            value: Bytes::default(),
            version: Version::ZERO,
            reply: None,
        }
    }

    /// The answer this record gives the ask that made it.
    fn answer(&self, reply: Reply, copy: u64) -> Answer {
        // The row keeps the one version its answer names: for a logged
        // `fenced`, the fence the judge met, which no kept answer names
        // (`judge.rs`, `refuse`; spec/SURFACE.md 5.16 pick 4).
        let (code, version, mut current, skipped) = self.kind.told(self.version, self.version);
        if code == FENCED {
            current = Some(self.version);
        }
        Answer { reply, copy, code, version, current, skipped, server: None }
    }
}

/// One sealed batch.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Batch {
    /// Its local number: the first batch this group seals is 0.
    pub(crate) number: u64,
    /// Its entry's index, 0 until appended.
    pub(crate) index: u64,
    /// The term it was appended in, or sealed in until then.
    pub(crate) term: u64,
    /// Whether this copy judged it in the term it leads in.
    pub(crate) mine: bool,
    /// How many tail rows it holds: its records.
    pub(crate) rows: u32,
    /// Its writer time.
    pub(crate) time: u64,
    /// Whether its apply from tail rows looks for a run of field sets on
    /// one row (spec/SURFACE.md 5.14): a merge was judged into it.
    pub(crate) runs: bool,
}

/// An answer with no record of its own, what it rests on (an entry's
/// index, or a batch's number tagged with [`BATCH`]), and how many tail
/// rows were pushed before it, so it goes in the order judged. `call`: it
/// answers a copy of a call, which a dropped batch answers `unknown`, not
/// with the transfer's target (DESIGN 2.7). `made`: the result an op made, which the answer
/// carries.
#[derive(Clone, Copy, Debug)]
struct Rest {
    on: u64,
    after: u64,
    answer: Answer,
    call: bool,
    made: Option<Made>,
}

/// The tail of one group.
#[derive(Debug, Default)]
pub(crate) struct Tail {
    rows: VecDeque<Row>,
    batches: VecDeque<Batch>,
    rests: Vec<Rest>,
    /// Room a drop builds the rests again in, kept from drop to drop.
    spare: Vec<Rest>,
    /// The results ops made whose answers wait on their tail rows, each
    /// with its row's place in the order judged, in that order.
    made: VecDeque<(u64, Made)>,
    /// The lists of client batches' answers that wait, each under its key
    /// ([`Made::list`]), and the next key.
    lists: Lists,
    next_list: u64,
    /// The open batch's number: the next batch sealed takes it.
    open: u64,
    /// Whether a merge was judged into the open batch, so its apply looks
    /// for runs (spec/SURFACE.md 5.14). A merge undone leaves it set, which
    /// costs that apply a look and nothing more.
    runs: bool,
    /// How many batch rows at the front have committed, and how many tail
    /// rows those hold: their answers have gone.
    done: u32,
    done_rows: u32,
    /// How many tail rows were ever pushed, and popped: a row's place in
    /// the order judged is `popped` and its place in `rows`.
    pushed: u64,
    popped: u64,
    /// How many times rows left from the back, or all at once: the judge's
    /// index of the tail is made again after any (`shape.rs`).
    cuts: u64,
    /// The highest commit index given.
    pub(crate) commit: u64,
    /// The tables its sites touched, when the tally is built (CP9).
    #[cfg(feature = "tally")]
    pub(crate) touched: Touched,
}

impl Tail {
    /// Its rows', batch rows' and rests' room in bytes, when the tally is
    /// built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.rows)
            + cap(&self.batches)
            + cap(&self.rests)
            + cap(&self.spare)
            + cap(&self.made)
            + cap(&self.lists.bytes)
            + cap(&self.lists.at)
    }

    /// How many tail rows were ever pushed: the place in the order judged
    /// of the next row pushed.
    pub(crate) fn pushed(&self) -> u64 {
        self.pushed
    }

    /// How many tail rows were ever let go, from the front.
    pub(crate) fn popped(&self) -> u64 {
        self.popped
    }

    /// How many times rows left from the back, or all at once (`shape.rs`).
    pub(crate) fn cuts(&self) -> u64 {
        self.cuts
    }

    /// The tail row at `g` in the order judged, if the tail holds it.
    pub(crate) fn row_at(&self, g: u64) -> Option<&Row> {
        self.rows.get(ix64(g.checked_sub(self.popped)?))
    }

    /// The local number of the oldest batch row, or the open batch's when
    /// there is none: its first tail row is the one at `popped`. The
    /// judge's index of the tail finds each row's batch from here, with a
    /// cursor that passes each batch once (`shape.rs`).
    pub(crate) fn first_number(&self) -> u64 {
        self.batches.front().map_or(self.open, |b| b.number)
    }

    /// The sealed batch of local number `n`, if the tail still holds it;
    /// `None` for the open batch's number, or a batch gone.
    pub(crate) fn sealed(&self, n: u64) -> Option<&Batch> {
        self.batch(n)
    }

    /// What a record put in the open batch now rests on.
    pub(crate) fn open_mark(&self) -> u64 {
        BATCH | self.open
    }

    /// Takes the tail row of a record just put in the open batch, made by
    /// `reply`'s ask of copy `copy`, with `made` the result an op made,
    /// which its answer carries. Its answer waits for the commit, or goes
    /// at once when its rule is off.
    pub(crate) fn push(&mut self, mut row: Row, reply: Reply, copy: u64, made: Option<Made>, fx: &mut Effects) {
        let waits = match row.kind {
            // A logged refusal leaves once its record has committed.
            // Off, it goes at once.
            Kind::Refusal(_) => rule!("writer-judging.2", true, off = false),
            // A taken write's answer, a remove of nothing's, a room write's
            // that made no record and a bare mark's leave once their record
            // has committed. Off, they go at once.
            Kind::Update(_) | Kind::Ending(_) | Kind::Remove | Kind::Nothing(_) | Kind::Mark => {
                rule!("writer-judging.10", true, off = false)
            }
            // A take record comes by `push_silent`: no answer is its own.
            Kind::Call => panic!("kernel: a take record's tail row has no answer of its own to wait or go"),
        };
        if waits {
            row.reply = Some((reply, copy));
            if let Some(m) = made {
                self.made.push_back((self.pushed, m));
            }
        } else {
            row.reply = None;
            give(fx, row.answer(reply, copy), made, &mut self.lists);
        }
        self.rows.push_back(row);
        self.pushed += 1;
        touch!(self, tail, size::<Row>());
    }

    /// Takes the tail row of a record with no answer of its own: one of a
    /// client's batch (`whole.rs`), whose last row takes the batch's by
    /// [`Tail::reply_last`]; a take record, whose call's answer is its
    /// run's (`calls.rs`); an expiry's; and one folded from the log at a
    /// gain or a drop (E8, E5).
    pub(crate) fn push_silent(&mut self, row: Row) {
        self.rows.push_back(row);
        self.pushed += 1;
        touch!(self, tail, size::<Row>());
    }

    /// Keeps the answer list of a client's batch, its items' versions and
    /// results (spec/SURFACE.md 5.8 pick 2), until its answer goes.
    pub(crate) fn keep_list(&mut self, list: &[u8]) -> Made {
        let key = self.next_list;
        self.next_list += 1;
        self.lists.put(key, list);
        Made::list(key)
    }

    /// Keeps a repeat's plan (`retell.rs`) as [`Tail::keep_list`] does a
    /// list, until its write's records commit.
    pub(crate) fn keep_plan(&mut self, plan: &[u8]) -> Made {
        Made { len: PLAN, ..self.keep_list(plan) }
    }

    /// The answer of a batch, a merge, a push or a room write (`whole.rs`),
    /// `reply`'s of copy `copy`, on its last tail row, with `made`: a
    /// batch's list or a push's new length. It waits for the commit as a
    /// write's does, or goes at once when that rule is off.
    pub(crate) fn reply_last(&mut self, reply: Reply, copy: u64, made: Option<Made>, fx: &mut Effects) {
        let g = self.pushed - 1;
        let Some(row) = self.rows.back_mut() else { panic!("kernel: a write of many records taken has a tail row") };
        if rule!("writer-judging.10", true, off = false) {
            row.reply = Some((reply, copy));
            if let Some(made) = made {
                self.made.push_back((g, made));
            }
        } else {
            give(fx, row.answer(reply, copy), made, &mut self.lists);
        }
    }

    /// Where the tail stands, for [`Tail::undo`].
    pub(crate) fn mark(&self) -> Mark {
        let n = |len| u32::try_from(len).expect("kernel: a tail holds below 2^32 rows");
        Mark { rows: n(self.rows.len()), pushed: self.pushed, rests: n(self.rests.len()), made: n(self.made.len()) }
    }

    /// Puts the tail back where `m` was taken, before a batch's first item
    /// (`writer-judging.6`): the rows pushed since leave from the back,
    /// each overlay id they named let go, and the rests and results since
    /// go. The judge's index of the tail is made again (`shape.rs`).
    pub(crate) fn undo(&mut self, m: Mark, overlay: &mut Overlay) {
        self.cuts += 1;
        for r in self.rows.drain(ix(m.rows)..) {
            if let Spot::Overlay(o) = r.spot {
                overlay.release(o);
            }
        }
        self.pushed = m.pushed;
        self.rests.truncate(ix(m.rests));
        while self.made.len() > ix(m.made) {
            if let Some((_, made)) = self.made.pop_back() {
                forget(&mut self.lists, made);
            }
        }
    }

    /// Sends an answer that rests on the log end it was judged on (DESIGN
    /// 2.5): the open batch if it holds records (`open` of them), else the
    /// newest batch not yet committed, else it goes at once. `call`: it
    /// answers a copy of a call. `made` goes with it.
    pub(crate) fn rest(&mut self, answer: Answer, open: u32, call: bool, made: Option<Made>, fx: &mut Effects) {
        match self.newest(open) {
            0 => give(fx, answer, made, &mut self.lists),
            on => self.hold(answer, on, call, made),
        }
    }

    /// What an answer that rests on the log end waits for, as a rest names
    /// it: the open batch when it holds records, `open` of them, else the
    /// newest batch not yet committed, else 0.
    pub(crate) fn newest(&self, open: u32) -> u64 {
        if open > 0 {
            return self.open_mark();
        }
        self.batches.back().filter(|b| !committed(b, self.commit)).map_or(0, |b| BATCH | b.number)
    }

    /// Keeps an answer waiting until what `on` names has committed.
    /// `call`: it answers a copy of a call. `made` goes with it.
    pub(crate) fn hold(&mut self, answer: Answer, on: u64, call: bool, made: Option<Made>) {
        self.rests.push(Rest { on, after: self.pushed, answer, call, made });
        touch!(self, rests, 0);
    }

    /// Where the answers that wait stand: how many rests there are, and
    /// how many tail rows were ever pushed. [`Tail::as_call`] reads what the
    /// judge left waiting since.
    pub(crate) fn stand(&self) -> (u64, u64) {
        (len64(&self.rests), self.pushed)
    }

    /// The answer the judge left waiting since `stand`, if it left one,
    /// answers a copy of a call. A record's own answer leaves its tail row
    /// and waits as a rest on the open batch, where the record is, right
    /// after that row in the order judged, so a drop answers it `unknown`.
    pub(crate) fn as_call(&mut self, stand: (u64, u64)) {
        let (rests, pushed) = stand;
        if self.pushed > pushed {
            let on = self.open_mark();
            let Some(r) = self.rows.back_mut() else { return };
            if let Some((reply, copy)) = r.reply.take() {
                let answer = r.answer(reply, copy);
                let made = take_made(&mut self.made, self.pushed - 1);
                self.rests.push(Rest { on, after: self.pushed, answer, call: true, made });
                touch!(self, rests, 0);
            }
        } else if let Some(r) = self.rests.get_mut(ix64(rests)) {
            r.call = true;
        }
    }

    /// Whether what `on` names has committed: an entry's index, or a
    /// batch's number as a rest names it. A running call asks it of its
    /// newest record (`calls.rs`).
    pub(crate) fn due(&self, on: u64) -> bool {
        due(&self.batches, self.commit, self.open, on)
    }

    /// The batch row of local number `n`, if the tail still holds it.
    fn batch(&self, n: u64) -> Option<&Batch> {
        batch(&self.batches, n)
    }

    /// Whether the newest batch sealed waits for its place in the log.
    pub(crate) fn unplaced(&self) -> bool {
        self.batches.back().is_some_and(|b| b.index == 0)
    }

    /// A merge was judged into the open batch: its apply from tail rows
    /// looks for runs (spec/SURFACE.md 5.14).
    pub(crate) fn may_run(&mut self) {
        self.runs = true;
    }

    /// E5: the open batch, of `rows` records, sealed in `term` with writer
    /// time `time`, applied from its tail rows when `mine`. It takes the
    /// next local number.
    pub(crate) fn seal(&mut self, term: u64, rows: u32, time: u64, mine: bool) {
        let number = self.open;
        let runs = self.runs;
        self.runs = false;
        self.batches.push_back(Batch { number, index: 0, term, mine, rows, time, runs });
        self.open += 1;
        touch!(self, batches, size::<Batch>());
    }

    /// E5: the newest batch sealed is the entry at `index` of `term`: one
    /// write.
    ///
    /// # Panics
    /// When no batch sealed waits for its place in the log.
    pub(crate) fn appended(&mut self, index: u64, term: u64) {
        match self.batches.back_mut() {
            Some(b) if b.index == 0 => {
                b.index = index;
                b.term = term;
                touch!(self, batches, 16);
            }
            _ => panic!("kernel: entry {index} is appended, and no batch sealed here waits for its place in the log"),
        }
    }

    /// E6: entries up to `c` have committed. Each batch now committed gives
    /// its records' kept answers their entry's index and sends the answers
    /// that wait on its records, and each rest now due goes, all in the
    /// order judged.
    pub(crate) fn committed(&mut self, c: u64, streams: &mut Streams, fx: &mut Effects) {
        self.commit = self.commit.max(c);
        let Tail { rows, batches, rests, made, lists, open, done, done_rows, popped, commit, .. } = self;
        let (commit, open) = (*commit, *open);
        // The rests are read in order, and those still waiting written back
        // from the front. With none, as for plain writes answered at once,
        // no row reads them.
        let resting = !rests.is_empty();
        let (mut read, mut kept) = (0, 0);
        let mut pass = |upto: u64, fx: &mut Effects, lists: &mut Lists| {
            while read < rests.len() && rests[read].after <= upto {
                let r = rests[read];
                read += 1;
                if due(batches, commit, open, r.on) {
                    match r.made {
                        Some(m) if m.is_plan() => give_plan(fx, r.answer, m, entry_of(batches, r.on), lists),
                        made => give(fx, r.answer, made, lists),
                    }
                } else {
                    rests[kept] = r;
                    kept += 1;
                }
            }
        };
        while let Some(&b) = batches.get(ix(*done)) {
            if !committed(&b, commit) {
                break;
            }
            touch!(self, batches, 0);
            let from = ix(*done_rows);
            for (r, k) in rows.range_mut(from..from + ix(b.rows)).zip(*done_rows..) {
                let g = *popped + u64::from(k);
                if resting {
                    pass(g, fx, lists);
                }
                streams.settle(r.sid, Side::End, r.number, BATCH | b.number, b.index);
                touch!(self, streams, 8);
                if let Some((reply, copy)) = r.reply.take() {
                    give(fx, r.answer(reply, copy), take_made(made, g), lists);
                }
                touch!(self, tail, 0);
            }
            *done += 1;
            *done_rows += b.rows;
        }
        pass(u64::MAX, fx, lists);
        rests.truncate(kept);
    }

    /// The oldest batch row, if any.
    pub(crate) fn front(&self) -> Option<Batch> {
        self.batches.front().copied()
    }

    /// The tail rows of the oldest batch row. Inline, as the apply's walk
    /// of them is (spec/SURFACE.md 5.15).
    #[inline(always)]
    pub(crate) fn front_rows(&self) -> impl Iterator<Item = &Row> + Clone {
        let n = self.batches.front().map_or(0, |b| ix(b.rows));
        self.rows.iter().take(n)
    }

    /// E7: the entry at `index` has applied. The batch rows of entries at
    /// or below it go, with their tail rows, and each overlay entry they
    /// named is let go.
    ///
    /// # Panics
    /// When a batch row that goes has not committed: an entry applies only
    /// once its commit was given, so its answers have gone.
    pub(crate) fn applied(&mut self, index: u64, overlay: &mut Overlay) {
        while let Some(b) = self.batches.front().copied() {
            if b.index == 0 || b.index > index {
                break;
            }
            assert!(
                self.done > 0,
                "writer-judging.10: entry {} applies before a commit that reaches it was given, so its answers \
                 have not gone",
                b.index
            );
            for r in self.rows.drain(..ix(b.rows)) {
                if let Spot::Overlay(o) = r.spot {
                    overlay.release(o);
                }
                touch!(self, tail, 0);
            }
            touch!(self, batches, 0);
            self.popped += u64::from(b.rows);
            // Every answer on these rows went at the commit.
            while self.made.front().is_some_and(|m| m.0 < self.popped) {
                self.made.pop_front();
            }
            self.batches.pop_front();
            self.done -= 1;
            self.done_rows -= b.rows;
        }
    }

    /// The index a kept answer names for the views: an entry's index, or
    /// for a batch's number its entry's index, 0 while it has none.
    pub(crate) fn index_of(&self, at: u64) -> u64 {
        if at & BATCH == 0 {
            return at;
        }
        self.batch(at & !BATCH).map_or(0, |b| b.index)
    }

    /// Each answer waiting, on a record not yet committed or as a rest, in
    /// the order judged.
    pub(crate) fn waiting(&self, f: &mut dyn FnMut(Answer)) {
        let mut rests = self.rests.iter().peekable();
        for (r, k) in self.rows.range(ix(self.done_rows)..).zip(self.done_rows..) {
            let g = self.popped + u64::from(k);
            while let Some(rest) = rests.next_if(|rest| rest.after <= g) {
                f(rest.answer);
            }
            if let Some((reply, copy)) = r.reply {
                f(r.answer(reply, copy));
            }
        }
        for rest in rests {
            f(rest.answer);
        }
    }

    /// Every tail row, in the order judged or folded: what a loss or a
    /// drop puts back.
    pub(crate) fn every_row(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter()
    }

    /// E9: every tail row, batch row and rest goes. A row's place in the
    /// order judged counts on from where it was, and so does the open
    /// batch's number, so neither names what went.
    pub(crate) fn clear(&mut self) {
        self.clear_rows();
        self.rests.clear();
        self.lists.clear();
    }

    /// E5: every tail row and batch row goes, and the rests stay.
    pub(crate) fn clear_rows(&mut self) {
        self.cuts += 1;
        self.popped = self.pushed;
        self.rows.clear();
        self.runs = false;
        for (_, m) in self.made.drain(..) {
            forget(&mut self.lists, m);
        }
        self.batches.clear();
        self.done = 0;
        self.done_rows = 0;
    }

    /// E9 with `row-store.9` switched off: the rows of the batches
    /// appended stay, with no answer waiting and no overlay id, since the
    /// overlay goes; the batch not yet appended, the open batch's records
    /// and the rests go.
    pub(crate) fn keep_appended(&mut self) {
        self.cuts += 1;
        while self.batches.back().is_some_and(|b| b.index == 0) {
            self.batches.pop_back();
        }
        let kept = self.batches.iter().map(|b| b.rows).sum::<u32>();
        self.rows.truncate(ix(kept));
        self.pushed = self.popped + u64::from(kept);
        for r in &mut self.rows {
            r.reply = None;
            if let Spot::Overlay(_) = r.spot {
                r.spot = Spot::None;
            }
        }
        self.made.clear();
        self.rests.clear();
        self.lists.clear();
        self.runs = false;
    }

    /// E8, E5: the batch row of an entry folded from the log, at `index`
    /// of `term`, its `rows` records just pushed, and its writer time
    /// `time`. It takes the next local number. With `mine`, the entry is
    /// of the term this copy leads in, so the copy wrote it, and it
    /// applies from these rows; else its apply reads its bytes. An entry
    /// committed already counts as walked by the commit, since no answer
    /// waits on its rows. Its apply looks for runs, as one a merge was
    /// judged into (spec/SURFACE.md 5.14): the log does not say.
    pub(crate) fn fold_batch(&mut self, index: u64, term: u64, rows: u32, time: u64, mine: bool) {
        let number = self.open;
        self.batches.push_back(Batch { number, index, term, mine, rows, time, runs: true });
        self.open += 1;
        if index <= self.commit {
            self.done += 1;
            self.done_rows += rows;
        }
    }

    /// E5: Raft dropped the newest batch sealed, which waits for its place
    /// in the log (`writer-judging.11`). Each answer that rests on it or on
    /// the open batch, a record's or a rest's, goes to `gone`, with whether
    /// it answers a copy of a call; each other answer waiting is kept as a rest on its entry's index; both in the
    /// order judged. So no rest names a batch's number after the drop.
    /// Gives the batch dropped.
    ///
    /// # Panics
    /// When no batch sealed waits for its place in the log.
    pub(crate) fn drop_answers(&mut self, gone: &mut dyn FnMut(Answer, bool)) -> Batch {
        let dropped = match self.batches.back() {
            Some(&b) if b.index == 0 => b,
            _ => panic!("kernel: a proposal is dropped, and no batch sealed here waits for its place in the log"),
        };
        let Tail { rows, batches, rests, spare, made, lists, open, done, done_rows, popped, .. } = self;
        // The rows of the batches that stay come first; the rests made now
        // come after them in the order judged.
        let after = *popped + u64::from(batches.iter().map(|b| b.rows).sum::<u32>() - dropped.rows);
        core::mem::swap(rests, spare);
        rests.clear();
        let mut place = |answer: Answer, on: u64, call: bool, made: Option<Made>| {
            let n = on & !BATCH;
            if on & BATCH != 0 && n >= dropped.number {
                gone(answer, call);
                if let Some(m) = made {
                    forget(lists, m);
                }
            } else {
                rests.push(Rest { on: entry_of(batches, on), after, answer, call, made });
            }
        };
        let mut old = spare.iter().peekable();
        // The batch row each row not yet committed belongs to, then the
        // open batch.
        let mut at = ix(*done);
        let mut left = batches.get(at).map_or(0, |b| b.rows);
        for (r, k) in rows.range_mut(ix(*done_rows)..).zip(*done_rows..) {
            let g = *popped + u64::from(k);
            while let Some(rest) = old.next_if(|rest| rest.after <= g) {
                place(rest.answer, rest.on, rest.call, rest.made);
            }
            while left == 0 && at < batches.len() {
                at += 1;
                left = batches.get(at).map_or(0, |b| b.rows);
            }
            let on = match batches.get(at) {
                Some(b) => {
                    left -= 1;
                    BATCH | b.number
                }
                None => BATCH | *open,
            };
            // A record's own answer is a plain write's: a take record's
            // row holds none.
            if let Some((reply, copy)) = r.reply.take() {
                place(r.answer(reply, copy), on, false, take_made(made, g));
            }
        }
        for rest in old {
            place(rest.answer, rest.on, rest.call, rest.made);
        }
        spare.clear();
        dropped
    }

    /// E5 with `writer-judging.11` switched off: the batch dropped and the
    /// open batch's records leave the tail, and each overlay id they named
    /// is let go. The log end they built stays.
    pub(crate) fn pop_unplaced(&mut self, overlay: &mut Overlay) {
        self.cuts += 1;
        if self.batches.back().is_some_and(|b| b.index == 0) {
            self.batches.pop_back();
        }
        let kept = self.batches.iter().map(|b| b.rows).sum::<u32>();
        for r in self.rows.drain(ix(kept)..) {
            if let Spot::Overlay(o) = r.spot {
                overlay.release(o);
            }
        }
        self.pushed = self.popped + u64::from(kept);
        self.runs = false;
        while self.made.back().is_some_and(|m| m.0 >= self.pushed) {
            if let Some((_, m)) = self.made.pop_back() {
                forget(&mut self.lists, m);
            }
        }
    }
}

/// Gives an answer that waited, with the result an op made, if any. A
/// plain write's answer, with none, is the inline path; the rest is cold.
#[inline]
fn give(fx: &mut Effects, answer: Answer, made: Option<Made>, lists: &mut Lists) {
    match made {
        Some(m) => give_made(fx, answer, m, lists),
        None => fx.answers.push(answer),
    }
}

/// [`give`] of an answer with what its write made: an op's result, or a
/// client batch's list, which goes with its answer and leaves the tail
/// (spec/SURFACE.md 5.8 pick 2).
#[cold]
fn give_made(fx: &mut Effects, answer: Answer, m: Made, lists: &mut Lists) {
    match m.list_key() {
        Some(key) => match lists.take(key) {
            Some((start, len)) => {
                fx.end(answer, &lists.bytes[ix(start)..ix(start + len)], None);
                lists.emptied();
            }
            None => fx.answers.push(answer),
        },
        None => fx.end(answer, m.bytes(), None),
    }
}

/// [`give`] of a repeat's kept answer whose plan `m` names, its write's
/// records now committed in the entry at `at`.
#[cold]
fn give_plan(fx: &mut Effects, answer: Answer, m: Made, at: u64, lists: &mut Lists) {
    if let Some((start, len)) = m.list_key().and_then(|key| lists.take(key)) {
        fx.retell(answer, at, &lists.bytes[ix(start)..ix(start + len)]);
        lists.emptied();
    }
}

/// The index of the entry `on` names: its own, or that of the batch it
/// names; 0 for a batch gone from the tail, which has applied.
fn entry_of(batches: &VecDeque<Batch>, on: u64) -> u64 {
    if on & BATCH == 0 {
        on
    } else {
        batch(batches, on & !BATCH).map_or(0, |b| b.index)
    }
}

/// Lets go of the list `m` names, if it names one, whose answer will not
/// go.
fn forget(lists: &mut Lists, m: Made) {
    if let Some(key) = m.list_key() {
        if lists.take(key).is_some() {
            lists.emptied();
        }
    }
}

/// The lists of client batches' answers that wait (spec/SURFACE.md 5.8
/// pick 2), in one buffer, each by its key, its start and its length, in
/// the order put, so by key and by start. The buffer keeps its room and
/// holds at most twice the bytes of the lists that wait: emptied once no
/// list waits, and packed to the front once the bytes let go pass those
/// still held. So it stays bounded while the commit lags the judging and a
/// list always waits, as in a pipeline.
#[derive(Debug, Default)]
struct Lists {
    bytes: Vec<u8>,
    at: VecDeque<(u64, u32, u32)>,
    /// The bytes of the lists that wait.
    live: u32,
}

impl Lists {
    /// Keeps `list` under `key`, a key above every key put before.
    fn put(&mut self, key: u64, list: &[u8]) {
        let start = u32::try_from(self.bytes.len()).expect("kernel: the batches' lists that wait are below 4 GiB");
        let len = u32::try_from(list.len()).expect("kernel: a batch's list is below 4 GiB");
        self.bytes.extend_from_slice(list);
        self.at.push_back((key, start, len));
        self.live += len;
    }

    /// The start and the length of the list under `key`, which no longer
    /// waits. Lists go in the order put, so it is most often the first.
    fn take(&mut self, key: u64) -> Option<(u32, u32)> {
        let i = self.at.iter().position(|l| l.0 == key)?;
        let (_, start, len) = self.at.remove(i)?;
        self.live -= len;
        Some((start, len))
    }

    /// Empties the buffer once no list waits, and packs the lists that wait
    /// to its front, in order, once the bytes let go pass theirs. Each byte
    /// let go is counted once before a pack, so the bytes moved are at most
    /// those let go.
    fn emptied(&mut self) {
        if self.at.is_empty() {
            self.bytes.clear();
            self.live = 0;
            return;
        }
        if len64(&self.bytes) - u64::from(self.live) <= u64::from(self.live) {
            return;
        }
        let mut to = 0u32;
        for l in &mut self.at {
            let (start, len) = (l.1, l.2);
            if start != to {
                self.bytes.copy_within(ix(start)..ix(start + len), ix(to));
                l.1 = to;
            }
            to += len;
        }
        self.bytes.truncate(ix(to));
    }

    /// Lets go of every list.
    fn clear(&mut self) {
        self.at.clear();
        self.bytes.clear();
        self.live = 0;
    }
}

/// The result kept for the tail row at `g` in the order judged, taken out.
/// The kept results are in the order judged, so with none at `g` or
/// past it, or none at all, as for every plain write, it reads one entry
/// at most and searches nothing.
#[inline]
fn take_made(made: &mut VecDeque<(u64, Made)>, g: u64) -> Option<Made> {
    let first = made.front()?.0;
    // Rows are taken in the order judged, so it is most often the first.
    if first == g {
        return made.pop_front().map(|m| m.1);
    }
    if first > g {
        return None;
    }
    take_made_later(made, g)
}

/// [`take_made`] past its first entry: a search, met only when a result
/// before `g` still waits, as a held answer's does.
#[cold]
fn take_made_later(made: &mut VecDeque<(u64, Made)>, g: u64) -> Option<Made> {
    let i = made.binary_search_by_key(&g, |m| m.0).ok()?;
    made.remove(i).map(|m| m.1)
}

/// Whether a batch's entry has committed, at commit index `commit`.
fn committed(b: &Batch, commit: u64) -> bool {
    b.index != 0 && b.index <= commit
}

/// The batch row of local number `n` in `batches`, if it is still there.
fn batch(batches: &VecDeque<Batch>, n: u64) -> Option<&Batch> {
    let first = batches.front()?.number;
    batches.get(ix64(n.checked_sub(first)?))
}

/// Whether what `on` names has committed at commit index `commit`, with
/// `open` the open batch's number: an entry's index at or below it, or a
/// batch whose entry is. A batch gone from the tail has applied, so it has
/// committed; the open batch has not.
fn due(batches: &VecDeque<Batch>, commit: u64, open: u64, on: u64) -> bool {
    if on & BATCH == 0 {
        return on <= commit;
    }
    let n = on & !BATCH;
    match batch(batches, n) {
        Some(b) => committed(b, commit),
        None => n < open && batches.front().is_none_or(|f| n < f.number),
    }
}
