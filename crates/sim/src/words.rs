//! The words the kernel's side of a run and the plain model share: asks, answers,
//! judgements, and what a copy holds and tells, in plain types that name
//! neither side. Each side turns them into its own bytes and back.

use alloc::vec::Vec;

/// Slots per group. A slot holds several partitions.
pub const SLOTS: u32 = 2;
/// The resource, as a batch's head and a hand-in name it (SHAPES 5.3 and
/// 10.2). It is not all zero: the zero id with group 0 is group "none", a
/// root call's (SHAPES 10.2 field 1).
pub const RESOURCE: [u8; 16] = [1; 16];

// Answer codes (SHAPES 11.7). 0 is done. Written out, not taken from `wire`:
// the plain model reads them here, and it shares no code with the kernel
// (`tests/rules.rs`).
pub const DONE: u8 = 0;
/// `bad-key`, a step `__proto__` (`shape-rule.2`, V5-59).
pub const BAD_KEY: u8 = 3;
pub const BAD_SHAPE: u8 = 5;
pub const ABSENT_ROW: u8 = 15;
/// `sparse-hole`, a remove of an array's own item or its `length`
/// (`shape-rule.2`, V5-59).
pub const SPARSE_HOLE: u8 = 17;
pub const CONFLICT: u8 = 50;
pub const THREW: u8 = 56;
pub const UNKNOWN: u8 = 91;
pub const NO_LEADER: u8 = 140;
pub const MOVED: u8 = 141;
pub const RETRY: u8 = 142;
pub const GAP: u8 = 144;
/// The kernel's own code, which no client is sent (its design, 2.5, "Left
/// out").
pub const LEFT_OUT: u8 = 255;

/// A row's version. Slice 1's epoch is 0, so a version is (0, sequence).
/// (0, 0) is a key never written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub epoch: u32,
    pub seq: u64,
}

/// A row's key: its group, its partition and, at `depth: 2`, its row in
/// the partition's room.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub group: u32,
    pub partition: Vec<u8>,
    pub row: Option<Vec<u8>>,
}

/// A value, as an ask carries it: SHAPES 4's tags 1 null, 2 undefined, 3
/// false, 4 true, 5 int, 7 text, 8 object with keys in the order written.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Val {
    Null,
    Undef,
    Bool(bool),
    Int(i32),
    Text(Vec<u8>),
    Obj(Vec<(Vec<u8>, Val)>),
    /// A `Uint8Array`, SHAPES 4's tag 10.
    Bytes(Vec<u8>),
    /// An array, SHAPES 4's tag 9.
    Array(Vec<Val>),
}

/// The guard a write carries. Slice 1 judges only `version`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guard {
    None,
    Version(Version),
}

/// What a change does at its path: set a value, or remove.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Set(Val),
    Remove,
}

/// One write: a key, a field path inside the row (empty for the whole
/// row), what it does, and its guard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub key: Key,
    pub path: Vec<Vec<u8>>,
    pub kind: ChangeKind,
    pub guard: Guard,
}

/// What an ask asks for: a plain write, or a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AskBody {
    Write(Change),
    /// A call on this row. What it calls is the main thread's matter.
    Call(Key),
}

impl AskBody {
    /// The key an ask is addressed to: a write's key, a call's row.
    #[must_use]
    pub fn key(&self) -> &Key {
        match self {
            AskBody::Write(c) => &c.key,
            AskBody::Call(k) => k,
        }
    }

    /// Whether this is a call.
    #[must_use]
    pub fn is_call(&self) -> bool {
        matches!(self, AskBody::Call(_))
    }
}

/// A call's identity: the session that made it, and its link ask number.
pub type CallId = (u64, u64);

/// A call handed up to the stand-in main thread (SHAPES 10.3 kind 2): the
/// ask, and the group and term of the leadership that took it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallUp {
    pub ask: Ask,
    pub group: u32,
    pub term: u64,
}

/// How a handler's turn ended (SHAPES 10.2 field 3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandOutcome {
    /// The handler goes on.
    Goes,
    /// The handler ended, with this return value.
    Ends(Val),
    /// The handler threw. The writes it made before stay (`methods.10`).
    Threw,
}

/// What a handler hands down to its own group's kernel at the end of one
/// turn (SHAPES 10.2): its writes to that group, each with the number its
/// answer names, and how the turn ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandIn {
    pub group: u32,
    pub call: CallId,
    /// The stand-in's own session on this server: where each write's answer
    /// goes.
    pub session: u64,
    pub changes: Vec<(u64, Change)>,
    pub outcome: HandOutcome,
}

/// What a step's look reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepReads {
    None,
    Row(Key),
    /// Every row in this partition's room: those whose key has a second step.
    Partition(Vec<u8>),
}

/// One question of a step (spec/STEPS.md 1): a look, or with `ends` its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepAsk {
    pub call: CallId,
    /// The first of its try.
    pub first: bool,
    /// It goes only if the question before it stood: the end of the step
    /// before it in its line.
    pub behind: bool,
    /// All its writes so far.
    pub changes: Vec<Change>,
    pub reads: StepReads,
    pub ends: Option<HandOutcome>,
}

/// A row a look read: its key's bytes, its version, none for one the step
/// wrote, and its value's bytes.
pub type StepRow = (Vec<u8>, Option<Version>, Vec<u8>);

/// The answer to a step's question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepSaid {
    Stands(Vec<StepRow>),
    /// Its write `at`, from 0, was refused by `code`.
    Refused {
        at: u32,
        code: u8,
    },
    Clash,
    Late,
    /// The question before it did not stand.
    Skipped,
}

/// One copy of an ask on its way to a leader.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The group whose leader judges it.
    pub group: u32,
    /// The endpoint whose session made it. Its answer ends there.
    pub origin: u32,
    /// The endpoint the answer goes to first: the origin, or a relay.
    pub reply: u32,
    /// The session that made it, and its count of its asks.
    pub session: u64,
    pub link_ask: u64,
    /// 0 for a first send, then 1, 2, ... (SHAPES 7.5 field 8).
    pub copy: u32,
    /// The stream: a session, a run stream, or 0 for the slot leader's.
    pub stream: u64,
    pub number: u64,
    pub before: u64,
    pub floor: u64,
    pub body: AskBody,
}

/// One answer, on its way back to the session that asked.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Answer {
    pub origin: u32,
    pub session: u64,
    pub link_ask: u64,
    pub copy: u32,
    pub code: u8,
    /// The row's version at this write, when done.
    pub version: Option<Version>,
    /// With `conflict`: the version the leader holds.
    pub current: Option<Version>,
    pub skipped: bool,
    /// A hint: the leader a relay passed the ask to, or `moved`'s server.
    pub leader: Option<u32>,
    /// A call's return value, with `ok`.
    pub result: Option<Val>,
}

/// An answer and the endpoint it goes to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct AnswerOut {
    pub to: u32,
    pub answer: Answer,
}

/// What the judge made of one ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Taken: a record goes in the open batch, with this version.
    Taken(Version),
    /// A remove of a row not there: a record with no change, answered
    /// done with the row's version as it stands.
    Nothing(Version),
    /// Its guard failed: the version the leader holds.
    Conflict(Version),
    /// Refused by this code, once its judged log end commits.
    Refused(u8),
    Gap,
    /// A later ask of a writer behind its live call to the partition
    /// (`stream-numbers.16`): refused `retry`, at once; nothing changes.
    Retry,
    /// At or below its stream's mark: answered from the log.
    Repeat,
    NoLeader,
    /// A call taken: its number is logged (its take record) and it goes up
    /// to the main thread.
    Call,
    /// A hand-in dropped: the copy does not lead, or its call is not in this
    /// term's table of running calls (`stream-numbers.13`).
    Dropped,
}

/// A judgement, as the runs compare it: the verdict, the
/// position stamped on the record it put in the open batch (none if it put
/// none), and the stream's mark after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Judged {
    pub verdict: Verdict,
    pub stamped: Option<Version>,
    pub mark: u64,
}

impl Judged {
    /// Whether a record went in the open batch.
    #[must_use]
    pub fn logged(&self) -> bool {
        self.stamped.is_some()
    }
}

/// One fact of a copy's log end.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EndItem {
    /// A key's log-end version and presence, and whether only the overlay
    /// holds it (the key has no place).
    Row {
        key: Vec<u8>,
        version: Version,
        here: bool,
        overlay: bool,
    },
    Seq {
        slot: u32,
        seq: u64,
    },
    Mark {
        slot: u32,
        stream: u64,
        mark: u64,
    },
    /// An answer the stream table holds for a number, and the entry that
    /// holds its record: kept from the applied state, or pending in the
    /// tail.
    Kept {
        slot: u32,
        stream: u64,
        number: u64,
        code: u8,
        version: Option<Version>,
        current: Option<Version>,
        index: u64,
    },
    Time(u64),
}

/// One fact of a copy's applied tables, never a row.
pub type TableItem = EndItem;

/// What a copy counts of its own work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PathTally {
    pub repeats: u64,
    /// Repeats whose first answer waited on an entry not yet committed.
    pub repeats_tail: u64,
    pub gaps: u64,
    /// Judgements where the key's log-end version differed from its
    /// applied one.
    pub end_differs: u64,
    /// Judgements of keys found only in the overlay.
    pub overlay_only: u64,
    /// Field writes to a row not there, refused.
    pub absent: u64,
    /// Guards on a key never written.
    pub never_written: u64,
    pub conflicts: u64,
    /// Removes of nothing.
    pub nothing: u64,
    /// Applies from the judge's parts, and applies from the log's bytes on
    /// a leader (earlier terms' entries).
    pub from_parts: u64,
    pub earlier_from_bytes: u64,
    /// Calls taken, and hand-ins dropped as late.
    pub calls_taken: u64,
    pub hands_dropped: u64,
}

/// A notice: the kernel applied a record to a row (SHAPES 10.6). It names
/// the row by its place, never by its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    /// The row's place in the copy's store: its row number.
    pub row: u32,
    /// The row's version after the record.
    pub version: Version,
    /// The record was a remove, of the row or of a field.
    pub remove: bool,
    /// The record took the row out.
    pub gone: bool,
    /// The record left the row's value as it was (flag bit 3): no bytes.
    pub same: bool,
    /// The row's bytes after the record, when something listens, the record
    /// did not remove the row and changed its value.
    pub bytes: Option<Vec<u8>>,
    /// The row's bytes as the last take left them, empty when it was not
    /// there, on its first notice in a take while something listens
    /// (SHAPES 10.6 field 5).
    pub before: Option<Vec<u8>>,
}

/// A row a take gives to read again (SHAPES 10.3 kind 8): its row number,
/// and its version and bytes as the take before left it, or none.
pub type Again = (u32, Option<(Version, Vec<u8>)>);

/// What a take gives the stand-in main thread (SHAPES 10.1, call 2): the
/// window of notices since the last take, or the rows to read again in
/// their place, and the calls handed up.
#[derive(Clone, Debug, Default)]
pub struct Taken {
    pub notices: Vec<Notice>,
    /// The records the window applied that moved a version: the kernel
    /// tells one notice a row (spec/SURFACE.md 5.15), so they may outnumber
    /// its notices.
    pub records: u64,
    /// Whether these notices carry bytes: a listener was on in the window.
    pub listened: bool,
    /// The rows to read again, in place of the notices, at a take something
    /// listens to whose window had nothing listening at some moment.
    pub again: Vec<Again>,
    pub calls: Vec<CallUp>,
}

/// One log entry, owned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub index: u64,
    pub term: u64,
    pub data: Vec<u8>,
}

/// A visitor of rows: the key's bytes, its version, its value's bytes.
pub type RowVisit<'a> = dyn FnMut(&[u8], Version, &[u8]) + 'a;

/// A visitor of rows by row number: the number, the key's bytes, the
/// version, the value's bytes.
pub type NumberedVisit<'a> = dyn FnMut(u32, &[u8], Version, &[u8]) + 'a;

/// A row as read: its version and its value's bytes.
pub type RowRead = (Version, Vec<u8>);

/// The slot of a partition: the low bit of FNV-1a over its bytes. The
/// kernel computes it with code of its own (`tests/slot.rs`).
#[must_use]
pub fn slot_of(partition: &[u8]) -> u32 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in partition {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    u32::from(h.to_le_bytes()[0] & 1)
}
