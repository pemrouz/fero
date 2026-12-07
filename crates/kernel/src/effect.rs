//! What one step of a group gives back (DESIGN 2.4): answers, the sealed
//! batch, notices and the calls handed up, in buffers the caller owns.
//!
//! [`crate::Group::step`] clears the [`Effects`] it is given and keeps
//! their capacity, so in steady state the buffers stop growing.

use alloc::vec::Vec;

use wire::Version;

/// The token an answer carries back to where its ask came from. The kernel
/// copies it from the ask to the answer and never reads it.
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

/// Where some bytes sit in [`Effects::arena`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub at: u32,
    pub len: u32,
}

/// A notice: the kernel applied a record to a row (SHAPES 10.6). It names
/// the row by its row number, never by its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notice {
    /// SHAPES 10.6 field 1: bits 0 to 1 the change type, bit 3 set when
    /// the record left the row as it was, bit 5 set when it took the row
    /// out.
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
}

/// A call handed up at a take (SHAPES 10.3 kind 2), with the term of the
/// leadership that took it. Stage D fills it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallUp {
    pub reply: Reply,
    pub term: u64,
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
    /// A copy of a call whose run is live in this term: it waits for that
    /// run's answer.
    Waits,
}

/// A judgement, for the simulator's `judge` monitor: the verdict, the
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
    /// The bytes the notices' spans point into.
    pub arena: Vec<u8>,
    /// Calls a `Take` hands up.
    pub calls: Vec<CallUp>,
    /// With a `Take`: whether the notices carry bytes, since something
    /// listened in the window.
    pub listened: bool,
    /// With an `Apply`: how many notices it made.
    pub made: u32,
    /// With `Asks`: one judgement an ask, in order.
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
        self.calls.clear();
        self.listened = false;
        self.made = 0;
        #[cfg(feature = "tally")]
        self.judged.clear();
    }
}
