//! What one step of a group gives back (DESIGN 2.4): answers, the sealed
//! batch, notices and the calls handed up, in buffers the caller owns.
//!
//! Every answer is in [`Effects::answers`]. Two side lists say what two
//! kinds of them are, each by the answer's place there: [`Effects::hands`]
//! the answers to handed-in writes, each with its number in the run, and
//! [`Effects::ends`] the answers to calls at their handler's end, each
//! with its value's bytes in [`Effects::results`]. An answer to a plain
//! write is in neither, so [`Answer`] holds nothing for them.
//!
//! [`crate::Group::step`] clears the [`Effects`] it is given and keeps
//! their capacity, so in steady state the buffers stop growing.

use alloc::vec::Vec;

use wire::cursor::put_slots;
use wire::num::len32;
use wire::Version;

/// The token an answer carries back to where its ask came from. The kernel
/// copies it from the ask to the answer. It reads two fields of it, and
/// only of a running call's: the link and the ask number, by which a
/// hand-in names its call (`hand.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Reply {
    /// The link the answer goes out on.
    pub link: u32,
    /// The caller's own tag.
    pub tag: u32,
    /// The ask's number on its link (SHAPES 7.5 field 1).
    pub ask: u64,
    /// The session that made the ask.
    pub session: u64,
}

/// One answer to one copy of an ask (SHAPES 7.5, `ANSWER`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    pub reply: Reply,
    /// The ask's copy number (SHAPES 7.5 field 8), as the ask carries it:
    /// a `varint`, so a `u64`, and never cut short.
    pub copy: u64,
    /// 0 for done, else a refusal code (SHAPES 11.7).
    pub code: u8,
    /// The row's version at this write, when done.
    pub version: Option<Version>,
    /// With `conflict`: the version the leader holds.
    pub current: Option<Version>,
    /// A write at or below its stream's mark whose answer is no longer
    /// kept (`stream-numbers.8`).
    pub skipped: bool,
    /// With `moved`: the server to ask instead.
    pub server: Option<u32>,
}

impl Answer {
    /// The answer that says `code` and no more, to copy `copy` of
    /// `reply`'s ask. One with a version in it is made from this.
    #[inline]
    pub(crate) fn plain(reply: Reply, copy: u64, code: u8) -> Answer {
        Answer { reply, copy, code, version: None, current: None, skipped: false, server: None }
    }
}

/// Where some bytes sit in a buffer of the effects: a notice's in
/// [`Effects::arena`], a call's value in [`Effects::results`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub at: u32,
    pub len: u32,
}

/// A notice: the kernel applied a record to a row (SHAPES 10.6). It names
/// the row by its row number, never by its key. With bit 2, its row's
/// bytes before are the next span of [`Effects::before`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notice {
    /// SHAPES 10.6 field 1: bits 0 to 1 the change type, bit 2 set when
    /// the row's bytes before follow, bit 3 set when the record left the
    /// row as it was, bit 5 set when it took the row out.
    pub flags: u8,
    /// The row's place in the row store.
    pub row: u32,
    /// The row's version after the record.
    pub version: Version,
    /// The row's bytes after the record, in the arena: only while something
    /// listens, and only when flag bits 3 and 5 are clear, so the record
    /// changed the row and left it there (SHAPES 10.6 field 4).
    pub bytes: Option<Span>,
}

impl Notice {
    /// Bits 0 to 1 of the flags: the change type, as SHAPES 5.1 codes it.
    pub const TYPE: u8 = 0b11;
    /// Bit 2 of the flags: the row's bytes before follow (SHAPES 10.6
    /// field 5), on a row's first notice in a take while something listens.
    pub const BEFORE: u8 = 1 << 2;
    /// Bit 3 of the flags: the record left the row as it was.
    pub const SAME: u8 = 1 << 3;
    /// Bit 5 of the flags: the record took the row out, a whole remove of
    /// a row that was there. A field remove carries the same change type
    /// and leaves the row there, so it leaves this bit clear (SHAPES 10.6).
    pub const GONE: u8 = 1 << 5;

    /// Whether the record removed the row: a whole remove, never a field
    /// remove, though both carry the change type of a remove.
    #[must_use]
    pub fn removed(&self) -> bool {
        self.flags & Notice::GONE != 0
    }

    /// Whether the record left the row as it was.
    #[must_use]
    pub fn same(&self) -> bool {
        self.flags & Notice::SAME != 0
    }

    /// Whether the row's bytes before follow: the notice takes the next
    /// span of [`Effects::before`].
    #[must_use]
    pub fn before(&self) -> bool {
        self.flags & Notice::BEFORE != 0
    }
}

/// A row a take names again (SHAPES 10.3 kind 8): its row number, and
/// the row as the take before left it, its version and where its bytes
/// are in [`Effects::arena`], or none when it was not there then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Again {
    /// The row's place in the row store.
    pub row: u32,
    /// The row as the take before left it, or none when it was not there.
    pub before: Option<(Version, Span)>,
}

/// A call handed up at a take (SHAPES 10.3 kind 2): the reply token of the
/// ask taken, by which the caller finds its call again, and the term of
/// the leadership that took it (`calls.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallUp {
    pub reply: Reply,
    pub term: u64,
}

/// Which of a step's answers is a handed-in write's (SHAPES 10.3 kind 9):
/// its `reply` is the call's token, and this gives the write's number in
/// the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandAnswer {
    /// The answer's place in [`Effects::answers`].
    pub answer: u32,
    /// The write's number in its run (SHAPES 10.2 field 6).
    pub number: u64,
}

/// Which of a step's answers is a call's at its handler's end: its `reply`
/// and copy number are the taken ask's, and its code is 0 for an end with
/// a return value, else the refusal's code as the hand-in gave it. Also an
/// op's done answer, with the result it made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallEnd {
    /// The answer's place in [`Effects::answers`].
    pub answer: u32,
    /// Its value's bytes in [`Effects::results`] (SHAPES 4): the return
    /// value or an op's result with code 0, else the refusal's reason.
    pub value: Span,
    /// Where the call's run wrote, a slot list's bytes beside its value's;
    /// empty when the answer names no place (spec/METHODS.md pick 20).
    pub places: Span,
}

/// What the judge made of one ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Taken: a record went into the open batch, with this version.
    Taken(Version),
    /// A remove of a row not there: a record with no change, answered done
    /// with the row's version as it stands (`judged-writes.4`).
    Nothing(Version),
    /// The guard failed: the version the leader holds.
    Conflict(Version),
    /// Refused by this code, once the log end it was judged on commits.
    Refused(u8),
    /// The number before is above the stream's mark: `gap`, at once.
    Gap,
    /// A later ask of a writer behind its live call to the partition:
    /// `retry`, at once (`stream-numbers.16`).
    Retry,
    /// At or below the stream's mark: answered from what the log holds.
    Repeat,
    /// A slot the group's log does not hold open: `moved`, at once, naming
    /// no server (`slot-table.1`).
    Moved,
    /// This copy does not lead.
    NoLeader,
    /// A call taken: its number is logged and it goes up at the next take.
    Call,
    /// A hand-in dropped: this copy does not lead, or its call is not
    /// running in this term.
    Dropped,
}

/// A judgement, for the simulator's runs beside the plain model: the verdict, the
/// position stamped on the record put in the open batch (none if none was),
/// and the stream's mark after it, 0 for a slot moved, which finds no
/// stream. Only with the `tally` feature.
#[cfg(feature = "tally")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Judged {
    pub verdict: Verdict,
    pub stamped: Option<Version>,
    pub mark: u64,
}

/// What one step gave back. The caller owns the buffers and reads them
/// after each step; the next step clears them.
#[derive(Debug, Default)]
pub struct Effects {
    /// Answers that may go now.
    pub answers: Vec<Answer>,
    /// The batch a `Seal` closed: SHAPES 5.3's bytes, or empty. The caller
    /// hands it to Raft by swap, never by copy.
    pub batch: Vec<u8>,
    /// Notices a `Take` gives: the window since the last take. The take
    /// swaps this buffer and [`Effects::arena`] with the window's own, so
    /// two blocks of each go back and forth and steady takes make no heap
    /// call. A caller that keeps what a take gave swaps it out, as it does
    /// the batch, and leaves a buffer of its own in its place.
    pub notices: Vec<Notice>,
    /// The bytes the notices' spans point into, and the read-again rows'.
    pub arena: Vec<u8>,
    /// With a `Take`: the bytes before of each notice with bit 2, in the
    /// notices' order, in the arena; a span of length 0 says the row was
    /// not there (SHAPES 10.6 field 5). The take swaps it with the
    /// window's own, as it does the notices.
    pub before: Vec<Span>,
    /// With a `Take` something listens to whose window had nothing
    /// listening at some moment since the take before: each row the
    /// window's notices named, once, in row number order, in place of the
    /// notices, which are then empty (SHAPES 10.3 kind 8).
    pub again: Vec<Again>,
    /// Calls a `Take` hands up.
    pub calls: Vec<CallUp>,
    /// With a `Take`: whether something listened in the window taken, so
    /// its notices carry bytes.
    pub listened: bool,
    /// With an `Apply`: how many notices it made.
    pub made: u32,
    /// With an `Apply` from bytes: the entry's system records (kind 4),
    /// each whole as the log holds it, length first, back to back, for
    /// Node's home tables (spec/HEAL.md 2.3, "The apply").
    pub system: Vec<u8>,
    /// With an `Apply` or an `Opened` from bytes: the mark of the strict
    /// read or the open it made, so a later reader of the same bytes opens
    /// them by it (`batch-checksum.1`); none from tail rows.
    pub checked: Option<wire::batch::Checked>,
    /// With `Asks`, a `Call` or a `HandIn` (since the leader's seal at 1
    /// MiB, `links.4`): an item that did not fit what is left of the open
    /// batch, which holds records and may be sealed now. The door took
    /// nothing of it or after it: its place among the step's asks, 0 for
    /// a call, or among a hand-in's writes. The caller seals the group and
    /// steps the item and those after it again (spec/SHELL.md 2.6).
    pub full: Option<u32>,
    /// With a `Step`: what the kernel says to the question (SHAPES 10.2);
    /// nothing with [`Effects::full`].
    pub said: Vec<u8>,
    /// Which answers are handed-in writes', in rising place.
    pub hands: Vec<HandAnswer>,
    /// Which answers are calls' at their handler's end, and which are ops'
    /// done answers, in rising place: each with its value, the return
    /// value or the result the op made.
    pub ends: Vec<CallEnd>,
    /// The bytes the ends' spans point into.
    pub results: Vec<u8>,
    /// With `Asks`: one judgement an ask, in order. With a `HandIn`: one
    /// a change.
    #[cfg(feature = "tally")]
    pub judged: Vec<Judged>,
}

impl Effects {
    /// Empty buffers.
    #[must_use]
    pub fn new() -> Effects {
        Effects::default()
    }

    /// Empties every buffer and keeps its capacity.
    pub fn clear(&mut self) {
        self.answers.clear();
        self.batch.clear();
        self.notices.clear();
        self.arena.clear();
        self.before.clear();
        self.again.clear();
        self.calls.clear();
        self.listened = false;
        self.made = 0;
        self.system.clear();
        self.checked = None;
        self.full = None;
        self.said.clear();
        self.hands.clear();
        self.ends.clear();
        self.results.clear();
        #[cfg(feature = "tally")]
        self.judged.clear();
    }

    /// How many answers the step has given: the place the next one takes
    /// in [`Effects::answers`].
    pub(crate) fn count(&self) -> u32 {
        len32(&self.answers).expect("kernel: a step gives fewer than 2^32 answers")
    }

    /// Gives an answer that waited. `hand`: its number in the run when it
    /// answers a handed-in write, else 0.
    pub(crate) fn give(&mut self, a: Answer, hand: u64) {
        if hand != 0 {
            self.hands.push(HandAnswer { answer: self.count(), number: hand });
        }
        self.answers.push(a);
    }

    /// Gives an answer that waited, as [`Effects::give`] does, with the
    /// result an op made, `value`'s bytes, as an end's value: a done
    /// answer to an op carries its result (SHAPES 7.5 `ANSWER` field 10).
    pub(crate) fn give_made(&mut self, a: Answer, hand: u64, value: &[u8]) {
        if hand != 0 {
            self.hands.push(HandAnswer { answer: self.count(), number: hand });
        }
        self.end(a, value, None);
    }

    /// Names the answer at place `answer` a handed-in write's, numbered
    /// `number` in its run.
    pub(crate) fn hand(&mut self, answer: u32, number: u64) {
        self.hands.push(HandAnswer { answer, number });
    }

    /// Gives a call's answer at its handler's end, with its value's bytes
    /// and, if it names any, the places its run wrote.
    pub(crate) fn end(&mut self, a: Answer, value: &[u8], places: Option<&[(u16, Version)]>) {
        let to = |b: &[u8]| len32(b).expect("kernel: a step's values are below 4 GiB");
        let at = to(&self.results);
        self.results.extend_from_slice(value);
        let mid = to(&self.results);
        if let Some(places) = places {
            put_slots(&mut self.results, places);
        }
        let (value, places) = (Span { at, len: mid - at }, Span { at: mid, len: to(&self.results) - mid });
        self.ends.push(CallEnd { answer: self.count(), value, places });
        self.answers.push(a);
    }
}
