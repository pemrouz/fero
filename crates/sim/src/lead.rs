//! The leader-path world: the model study `models/leader-path`.
//!
//! Three servers and two Raft groups, each copy the ported `raft::RawNode`
//! on a memory disk, as in the P2 world. Raft's own proposal forwarding is
//! off: every write goes through a leader's path first. Three clients sit on
//! endpoints of the fake network after the servers. Chaos never crashes or
//! cuts a client.
//!
//! Words, as on the model's page:
//! - a **copy** is one server's replica of one group;
//! - an **ask** is a plain write or a call; a **writer** owns a stream of
//!   asks, numbered per slot;
//! - a **path** is what a copy runs to judge, append, apply and answer. It
//!   plugs in through the [`Path`] trait, so the kernel's own store can take
//!   the model's place later;
//! - a **relay** is a server that does not lead and passes an ask on, once,
//!   to the leader it knows.
//!
//! The world runs the plain model beside the paths, in lockstep: each
//! judgement, append, gain, answer and apply is compared at once (see
//! `lead_monitor`). A **planted mistake** ([`Plant`]) is one value of a
//! runtime switch, named by the page's id; the path tests it at the one
//! point the page names.
//!
//! The model's lines that hold a rule carry `@rule <id>` comments, never
//! the rule marker, so the rule scan does not list a model as where a rule
//! lives.

use crate::exec::{Chaos, Exec, Out, Outcome, World};
use crate::lead_client::{fixed_keys, Client, Final, Made, ServerSession, Session, Status};
use crate::lead_monitor::{CurrentCheck, Digest, Finish, Order, RaftMonitor, RowBytes, Seen, Watch};
use crate::lead_plain::Plain;
use crate::lead_script::{handler_step, Act, HandlerRun, StandIn, Transit, Wait};
use crate::num::{ix, ix64, len32, len64};
use crate::rng::{mix, Rng};
use crate::trace::Trace;
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::rc::Rc;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::sync::atomic::{AtomicU64, Ordering};
use raft::raftpb as pb;
use raft::{is_empty_hard_state, is_empty_snap, Error, MemoryStorage, Rand, RawNode, ReadOnlyOption};
use raft::{StateType, Storage};

pub const SERVERS: u32 = 3;
pub const GROUPS: u32 = 2;
pub const CLIENTS: u32 = 3;
/// Slots per group. A slot holds several partitions.
pub const SLOTS: u32 = 2;
/// The resource the world runs, as a batch's head and a hand-in name it
/// (SHAPES 5.3 and 10.2), for a path that writes SHAPES's bytes. It is not
/// all zero: the zero id with group 0 is group "none", a root call's
/// (SHAPES 10.2 field 1), and the world's first group is 0. The plain
/// model writes the same id on its own, and the `append` monitor compares
/// the bytes.
pub const RESOURCE: [u8; 16] = [1; 16];

const ELECTION_TICK: i64 = 10;
const HEARTBEAT_TICK: i64 = 1;
const MAX_SIZE_PER_MSG: u64 = 1 << 20;
const MAX_INFLIGHT_MSGS: i64 = 256;

// Answer codes (SHAPES 11.7). 0 is done.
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
pub const TIMEOUT: u8 = 90;
pub const UNKNOWN: u8 = 91;
pub const NO_LEADER: u8 = 140;
pub const MOVED: u8 = 141;
pub const RETRY: u8 = 142;
pub const GAP: u8 = 144;

// Trace tags of this world. The executive's own are below 0x20; P2's are
// 0x20 to 0x30.
const T_STEP: u8 = 0x40;
const T_PROPOSE: u8 = 0x41;
const T_DROPPED: u8 = 0x42;
const T_SOFT: u8 = 0x43;
const T_HARD: u8 = 0x44;
const T_ENTRIES: u8 = 0x45;
const T_COMMIT: u8 = 0x46;
const T_REPLICA: u8 = 0x47;
const T_ASK: u8 = 0x48;
const T_VERDICT: u8 = 0x49;
const T_ANSWER: u8 = 0x4a;
const T_RELAY: u8 = 0x4b;
const T_RELAY_LATE: u8 = 0x4c;
const T_GAIN: u8 = 0x4d;
const T_LOST: u8 = 0x4e;
const T_CUT: u8 = 0x4f;
const T_APPLY: u8 = 0x50;
const T_SEND: u8 = 0x51;
const T_HEAL: u8 = 0x52;
const T_HAND: u8 = 0x53;
const T_TAKE: u8 = 0x54;
const T_RUN: u8 = 0x55;
const T_DUMP: u8 = 0x5f;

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
    /// A `Uint8Array`, SHAPES 4's tag 10: drawn only in the `bytes`
    /// configuration (V5-51).
    Bytes(Vec<u8>),
    /// An array, SHAPES 4's tag 9: drawn only in the `shapes`
    /// configuration (V5-59).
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

/// Who owns a stream: a session (a client's, or a server life's own), or
/// one run of a handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Writer {
    Session(u64),
    Run(u64, u64),
}

/// The methods a call runs (the model's page, "The world", handlers).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Method {
    /// Read a row as of the last take, write it with that version as its
    /// guard, return a field.
    Sell,
    /// Write a row, await its commit, write another row of the same slot.
    Two,
    /// Write a row, then a row of the other group through the server session.
    Other,
    /// Call `sell` on the same partition through the server session, await
    /// it, then write.
    Nest,
    /// The same, on another partition of the same slot.
    Nest2,
    /// Call `back` on a row of the other group, await it, then write its own
    /// row.
    Chain,
    /// By the pick, call `sell` on, or write, the row `chain` was called on.
    Back,
    /// Return at once.
    Empty,
    /// Write a row, then throw.
    Throw,
}

/// A call: its method, the row it is called on (none for a root call), a
/// second row its handler uses, and a pick its handler reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub method: Method,
    pub path: Option<Key>,
    pub other: Option<Key>,
    pub pick: u32,
}

/// What an ask asks for: a plain write, or a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AskBody {
    Write(Change),
    Call(Call),
}

impl AskBody {
    /// The key an ask is addressed to: a write's key, a call's row. None for
    /// a root call.
    #[must_use]
    pub fn key(&self) -> Option<&Key> {
        match self {
            AskBody::Write(c) => Some(&c.key),
            AskBody::Call(c) => c.path.as_ref(),
        }
    }

    /// Whether this is a call (a root call too).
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

/// One copy of an ask on its way to a leader.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The group whose leader judges it.
    pub group: u32,
    /// The endpoint whose session made it. Its answer ends there.
    pub origin: u32,
    /// The endpoint the answer goes to first: the origin, or a relay.
    pub reply: u32,
    /// True once a relay has passed it on. A relayed ask is never passed on
    /// again (`client-sessions.14`).
    pub relayed: bool,
    /// The session that made it, and its count of its asks.
    pub session: u64,
    pub link_ask: u64,
    /// 0 for a first send, then 1, 2, ... (SHAPES 7.5 field 8).
    pub copy: u32,
    pub writer: Writer,
    /// The call whose handler made it, if one did. Only the first form's
    /// exemption reads it (planted mistake s09; decision E10).
    pub inside: Option<CallId>,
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
    /// A remove of a row not there (G2): a record with no change, answered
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
    Held,
    NoLeader,
    /// A call taken: its number is logged (K-a's take record) and it goes up
    /// to the main thread.
    Call,
    /// A hand-in dropped: the copy does not lead, or its call is not in this
    /// term's table of running calls (`stream-numbers.13`).
    Dropped,
    /// K-b: a run's end put its call's end record in the open batch.
    Ended,
    /// A copy of a call whose run is live in this term: it waits for that
    /// run's answer (the model's `new:call.table`, read under
    /// `stream-numbers.8`).
    Waits,
}

/// A judgement as the `judge` monitor compares it: the verdict, the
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

/// One fact of a copy's log end, as the `gain` monitor compares it.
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
    /// tail (E8: "marks with pending answers").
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

/// One fact of a copy's applied tables, as the `rows` monitor compares it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TableItem {
    Seq {
        slot: u32,
        seq: u64,
    },
    Mark {
        slot: u32,
        stream: u64,
        mark: u64,
    },
    /// An answer kept for a stream's number, and the entry that holds it.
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

/// One record of a committed entry, as the plain fold read it: for the
/// monitors `guard`, `positions` and `streams`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecFact {
    pub slot: u32,
    pub seq: u64,
    pub stream: u64,
    pub number: u64,
    /// The key's committed version just before this record.
    pub before: Version,
    /// A data change, not a number with no change.
    pub change: bool,
}

/// A committed entry, as the plain fold read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntryFacts {
    pub time: u64,
    pub recs: Vec<RecFact>,
}

/// What a path counts, for the page's coverage minima.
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
    /// The free list: places given to another key, and removed places held
    /// back because a judged record named them (each once).
    pub places_given: u64,
    pub places_held: u64,
    /// Calls taken, and hand-ins dropped as late.
    pub calls_taken: u64,
    pub hands_dropped: u64,
}

impl PathTally {
    /// Adds another tally to this one.
    pub fn add(&mut self, o: &PathTally) {
        self.repeats += o.repeats;
        self.repeats_tail += o.repeats_tail;
        self.gaps += o.gaps;
        self.end_differs += o.end_differs;
        self.overlay_only += o.overlay_only;
        self.absent += o.absent;
        self.never_written += o.never_written;
        self.conflicts += o.conflicts;
        self.nothing += o.nothing;
        self.from_parts += o.from_parts;
        self.earlier_from_bytes += o.earlier_from_bytes;
        self.places_given += o.places_given;
        self.places_held += o.places_held;
        self.calls_taken += o.calls_taken;
        self.hands_dropped += o.hands_dropped;
    }
}

/// A notice: the kernel applied a record to a row (SHAPES 10.6). It names
/// the row by its place, never by its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    /// The row's place in the copy's store: its row number.
    pub row: u32,
    /// The row's version after the record.
    pub version: Version,
    /// The record removed the row.
    pub remove: bool,
    /// The record left the row's value as it was (flag bit 3): no bytes.
    pub same: bool,
    /// The row's bytes after the record, when something listens, the record
    /// did not remove the row and changed its value.
    pub bytes: Option<Vec<u8>>,
    /// The row's bytes as the last take left them, empty when it was not
    /// there, on its first notice in a take while something listens
    /// (SHAPES 10.6 field 5). The kernel's path alone gives them.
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
    /// The records the window applied that moved a version. The model's
    /// path tells a notice a record, so they are its notices; the kernel's
    /// tells one a row (spec/SURFACE.md 5.15), so they are what its applies
    /// made.
    pub records: u64,
    /// Whether these notices carry bytes: a listener was on in the window.
    pub listened: bool,
    /// The rows to read again, in place of the notices, at a take something
    /// listens to whose window had nothing listening at some moment. The
    /// kernel's path alone gives them.
    pub again: Vec<Again>,
    pub calls: Vec<CallUp>,
}

/// One log entry, owned, as the world reads it from a disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub index: u64,
    pub term: u64,
    pub data: Vec<u8>,
}

/// The kernel side of a call-stream candidate (models/call-stream, "The
/// candidates").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kernel {
    Ka,
    Kag,
    Kah,
    Kbg,
    Kbh,
}

/// The client side of a call-stream candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientRule {
    C0,
    C1,
}

/// A stream option: one candidate of models/call-stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamOption {
    pub kernel: Kernel,
    pub client: ClientRule,
}

impl StreamOption {
    /// The control: K-a with C0.
    pub const CONTROL: StreamOption = StreamOption { kernel: Kernel::Ka, client: ClientRule::C0 };

    /// Whether this option's forms are built for every run: K-a with C0 or
    /// C1, K-a-gap with C0, and K-b-gap with C0 (the pick's runner-up). The
    /// other kernel sides plug in at the path's call take (`take_call`).
    #[must_use]
    pub fn built(self) -> bool {
        matches!(self.kernel, Kernel::Ka | Kernel::Kag) || (self.kernel == Kernel::Kbg && self.client == ClientRule::C0)
    }

    /// Reads a name such as `ka-c0` or `kbh-c1`. Only the eight candidates
    /// of models/call-stream are names.
    #[must_use]
    pub fn parse(name: &str) -> Option<StreamOption> {
        let (k, c) = name.split_once('-')?;
        let kernel = match k {
            "ka" => Kernel::Ka,
            "kag" => Kernel::Kag,
            "kah" => Kernel::Kah,
            "kbg" => Kernel::Kbg,
            "kbh" => Kernel::Kbh,
            _ => return None,
        };
        let client = match c {
            "c0" => ClientRule::C0,
            "c1" => ClientRule::C1,
            _ => return None,
        };
        let o = StreamOption { kernel, client };
        let run = ["ka-c0", "ka-c1", "kag-c0", "kah-c0", "kbg-c0", "kbh-c0", "kbg-c1", "kbh-c1"];
        run.contains(&name).then_some(o)
    }
}

/// The bytes a path writes in the log: the model's own form, or SHAPES's.
/// The plain model writes and reads the same form, so the `append` monitor
/// compares a batch byte for byte either way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Bytes {
    /// The model's form (the header of `lead_path.rs`), which the model's
    /// path writes.
    #[default]
    Model,
    /// SHAPES 5.1 to 5.3, which the kernel's path writes. The plain model
    /// writes it with its own codec, `lead_plain_shapes`: a batch's whole
    /// head, its CRC, and each row's key as SHAPES's row-key list.
    Shapes,
}

/// What a copy runs: the leader's path, and a follower's apply. One per
/// copy. The model's own path is [`crate::lead_path::ModelPath`]; the
/// kernel's store takes its place in slice 1a.
pub trait Path {
    /// The bytes this path writes in the log; the world builds its plain
    /// model with the same.
    const BYTES: Bytes = Bytes::Model;
    /// Whether this path builds the table of running calls, in which a copy
    /// of a live call is looked up. The world reads its table dial
    /// ([`Config::call_table`]) with this, so a world on a path that
    /// builds none runs with the dial off whatever its configuration says.
    const CALL_TABLE: bool = true;
    /// A new copy with nothing applied: a first start or a restart.
    fn new_copy(server: u32, group: u32, opt: StreamOption) -> Self;
    /// E1, E2, E4: judge one ask at the log end. Only a copy that leads is
    /// asked. An answer that may go at once goes in `out`.
    fn judge(&mut self, ask: &Ask, out: &mut Vec<AnswerOut>) -> Judged;
    /// E5: the open batch, stamped with writer time, or nothing if it is
    /// empty. `clock` is this copy's clock.
    fn batch(&mut self, clock: u64) -> Option<Vec<u8>>;
    /// E5: the last batch has this index and term in the log.
    fn appended(&mut self, index: u64, term: u64);
    /// E5: Raft dropped the last batch. `target` is the server a leader
    /// transfer goes to, if Raft names one; `tail` is the log past the
    /// applied index. Each answer that rests on the batch goes in `out`
    /// (`writer-judging.11`).
    fn dropped(&mut self, target: Option<u32>, tail: &[LogEntry], out: &mut Vec<AnswerOut>);
    /// E6: the commit index is now `c`.
    fn committed(&mut self, c: u64, out: &mut Vec<AnswerOut>);
    /// E7, E11: apply the next committed entry. Returns a count the trace
    /// hashes: the model's path gives the records the entry holds, and the
    /// kernel's the notices it made, which leaves out a record that changed
    /// nothing. Each path's trace is its own, as its rows' order is.
    fn apply(&mut self, e: &LogEntry) -> u32;
    /// E8: this copy leads in `term`. `tail` is the log past the applied
    /// index.
    fn gained(&mut self, term: u64, tail: &[LogEntry]);
    /// E9: this copy no longer leads.
    fn lost(&mut self, out: &mut Vec<AnswerOut>);
    /// E10: the log from index `from` on is cut.
    fn cut(&mut self, from: u64);
    /// The applied index.
    fn applied(&self) -> u64;
    /// Each row there, applied: the key's bytes, its version, its value's
    /// bytes.
    fn rows(&self, f: &mut RowVisit<'_>);
    /// The applied slot sequences, stream table and writer time.
    fn table(&self, f: &mut dyn FnMut(TableItem));
    /// The log-end view a judge reads: each key's version and presence, the
    /// sequences, the marks and the time.
    fn log_end(&self, f: &mut dyn FnMut(EndItem));
    /// What this copy counted.
    fn tally(&self) -> PathTally;
    /// E3: a handler's writes and its turn's end, handed in. One judgement
    /// a write, in order. Answers that may go at once go in `out`.
    fn hand_in(&mut self, h: &HandIn, out: &mut Vec<AnswerOut>) -> Vec<Judged>;
    /// Call 2, take: closes the window of notices and gives it, with the
    /// calls handed up since the last take. Reads are then as of this take.
    fn take(&mut self) -> Taken;
    /// The applied index at the last take.
    fn taken(&self) -> u64;
    /// Call 6 by key: the row as of the last take, its version and bytes;
    /// none if it was not there.
    fn read(&self, key: &Key) -> Option<(Version, Vec<u8>)>;
    /// Call 6 by row number, a full pass: each row there as of the last
    /// take, with its row number, key, version and bytes.
    fn read_pass(&self, f: &mut NumberedVisit<'_>);
    /// Call 6 by row number: one row's key as of the last take.
    fn key_at(&self, row: u32) -> Option<Vec<u8>>;
    /// Call 7, listen: whether something listens to the rows. The notices
    /// switch at the next take.
    fn listen(&mut self, on: bool);
}

/// A planted mistake can be switched on in a path. The model's path holds
/// each of the page's at one point; the kernel's path takes only
/// `Plant::RuleOff`, since the kernel switches its own with rule markers
/// (step B9). Each path refuses the other's plants by name.
pub trait Plantable {
    fn set_plant(&mut self, _p: Plant) {}
    /// A restart replaced `old` with this copy. A plant's own count may run
    /// on across the copy's lives; nothing the path decides with does.
    fn carry_from(&mut self, _old: &Self) {}
    /// The free list, which exists in the model only: slice 1 gives no
    /// place to another key, so the kernel's switch for M4 comes with slice
    /// 3 (`row-store.7`).
    fn set_free_list(&mut self, _on: bool) {}
    /// The table dial ([`Config::call_table`]). The model's path keeps it;
    /// a path that builds no table has nothing to switch.
    fn set_call_table(&mut self, _on: bool) {}
}

/// A visitor of rows: the key's bytes, its version, its value's bytes.
pub type RowVisit<'a> = dyn FnMut(&[u8], Version, &[u8]) + 'a;

/// A visitor of rows by row number: the number, the key's bytes, the
/// version, the value's bytes.
pub type NumberedVisit<'a> = dyn FnMut(u32, &[u8], Version, &[u8]) + 'a;

/// A row as read: its version and its value's bytes.
pub type RowRead = (Version, Vec<u8>);

/// The slot of a partition: the low bit of FNV-1a over its bytes. The
/// path and the plain model each compute it with code of their own.
#[must_use]
pub fn slot_of(partition: &[u8]) -> u32 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in partition {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    u32::from(h.to_le_bytes()[0] & 1)
}

/// The stream key of a slot across groups: `group * SLOTS + slot`.
#[must_use]
pub fn stream_slot(key: &Key) -> u32 {
    key.group * SLOTS + slot_of(&key.partition)
}

/// A planted mistake (the model's page, "The planted mistakes"): one value
/// of a runtime switch, named by the page's id. One build runs them all.
/// `RuleOff` is the kernel's: one rule id of the kernel's design's 4.1,
/// switched off by the kernel's path at each call it arms (`KERNEL_PLANTS`).
/// The world, the clients and the plain model read it as no plant, and the
/// model's path refuses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Plant {
    None,
    RuleOff(&'static str),
    M1,
    M1o,
    M1p,
    M1s,
    M1m,
    M2,
    M2c,
    M2t,
    M2r,
    M3,
    M4,
    M5,
    M6,
    M7,
    X1,
    X2,
    X3,
    X4,
    X5,
    X6,
    X7,
    G1,
    G2,
    G3,
    D1,
    S01,
    S02,
    S03,
    S04,
    S08,
    S09,
    S10,
    S11,
    S12,
    S13,
    S14,
    S15,
    S17,
    S19,
    S20,
}

/// One row of the page's plant tables: the id, the rule it breaks, its
/// configuration (empty for a scripted schedule only), its scripted
/// scenarios, and the monitors that must catch it.
#[derive(Clone, Copy, Debug)]
pub struct PlantRow {
    pub plant: Plant,
    pub id: &'static str,
    pub breaks: &'static str,
    pub config: &'static str,
    pub scenarios: &'static [&'static str],
    pub monitors: &'static [&'static str],
}

const fn row(
    plant: Plant,
    id: &'static str,
    breaks: &'static str,
    config: &'static str,
    scenarios: &'static [&'static str],
    monitors: &'static [&'static str],
) -> PlantRow {
    PlantRow { plant, id, breaks, config, scenarios, monitors }
}

/// The page's plant tables, as fixed before any run. A row is never widened
/// after a run. Each row names the ledger id its plant breaks, or the
/// model's own `new:` name where the ledger holds no rule of that form.
/// Since 2026-12-02 the rows of G3, D1, X4, s03, s04, s14 and s19, and
/// since 2026-12-03 those of s01, s02, s09, s13 and s17, name ledger ids,
/// where they named the model's own name or a ledger id that has since
/// split; models/leader-path/README.md maps the old names to the new.
/// tests/plant_ids.rs checks each row against the ledger.
pub const PLANTS: [PlantRow; 40] = [
    row(Plant::M1, "M1", "writer-judging.1", "base", &["lag-two-writes"], &["judge", "guard", "current"]),
    row(Plant::M1o, "M1o", "fold-all.2", "base", &["new-key-tail"], &["judge", "guard"]),
    row(Plant::M1p, "M1p", "judged-writes.4", "base", &["remove-tail"], &["judge", "answers"]),
    row(Plant::M1s, "M1s", "slot-sequence.1", "base", &[], &["judge", "positions"]),
    row(Plant::M1m, "M1m", "stream-numbers.4", "links", &[], &["judge", "streams"]),
    row(Plant::M2, "M2", "writer-judging.5", "tail", &["gain-fold"], &["judge", "gain", "guard"]),
    row(Plant::M2c, "M2c", "writer-judging.5", "tail", &["gain-fold"], &["judge", "gain"]),
    row(
        Plant::M2t,
        "M2t",
        "writer-judging.5",
        "tail",
        &["gain-fold"],
        &["gain", "judge", "positions", "streams", "time"],
    ),
    row(Plant::M2r, "M2r", "writer-judging.5", "cut", &["cut-and-replace"], &["judge", "gain"]),
    row(Plant::M3, "M3", "row-store.9", "cut", &["cut-and-replace"], &["rows"]),
    row(Plant::M4, "M4", "row-store.7", "free", &["remove-add-write"], &["judge", "rows"]),
    row(Plant::M5, "M5", "writer-judging.9", "calls", &["sell-race"], &["judge", "guard"]),
    row(Plant::M6, "M6", "row-store.3", "listen", &["read-between"], &["reads"]),
    row(Plant::M7, "M7", "row-store.4", "listen", &["listen-window"], &["mirror"]),
    row(Plant::X1, "X1", "row-store.1", "base", &["new-key-tail"], &["judge", "guard"]),
    row(Plant::X2, "X2", "row-store.1", "base", &["new-key-tail"], &["rows", "judge"]),
    row(Plant::X3, "X3", "writer-judging.5", "cut", &["cut-and-replace"], &["judge", "gain"]),
    row(Plant::X4, "X4", "stream-numbers.13", "calls", &["late-hand-in"], &["judge", "calls", "streams", "answers"]),
    row(Plant::X5, "X5", "writer-judging.2", "base", &["answer-timing"], &["answers"]),
    row(Plant::X6, "X6", "writer-judging.3", "tail", &["answer-timing"], &["answers"]),
    row(Plant::X7, "X7", "fold-all.1", "base", &["field-97"], &["rows"]),
    row(Plant::G1, "G1", "writer-judging.1", "base", &["remove-tail"], &["judge"]),
    row(Plant::G2, "G2", "judged-writes.4", "base", &["remove-tail"], &["judge", "append", "streams", "finish"]),
    row(Plant::G3, "G3", "judged-writes.6", "base", &["remove-tail"], &["judge"]),
    row(Plant::D1, "D1", "writer-judging.11", "", &["transfer-drop"], &["judge", "gain"]),
    row(Plant::S01, "s01", "stream-numbers.14", "links", &["call-unknown"], &["finish"]),
    row(Plant::S02, "s02", "stream-numbers.14", "links", &["call-unknown"], &["calls", "streams"]),
    row(
        Plant::S03,
        "s03",
        "stream-numbers.5",
        "tail",
        &["late-hand-in"],
        &["judge", "append", "calls", "streams", "finish"],
    ),
    row(Plant::S04, "s04", "stream-numbers.12", "calls", &[], &["judge", "calls", "streams"]),
    row(Plant::S08, "s08", "new:client.wait", "calls", &["call-behind"], &["order"]),
    row(Plant::S09, "s09", "stream-numbers.15", "calls", &["chain", "nest-pipe", "nest-cross"], &["finish"]),
    // s10 stands for `stream-numbers.8`. The model's `new:call.table` (a copy
    // of a call whose run is live waits for that run's answer) is read under
    // the same id: under K-a the take record put the call's number at or
    // below the mark, so the copy is a repeat whose first answer is not made
    // yet. s10 plants only the repeat's kept answer, not the table.
    row(Plant::S10, "s10", "stream-numbers.8", "tail", &["call-unknown"], &["answers", "calls"]),
    row(Plant::S11, "s11", "new:call.cancel", "links", &[], &["streams", "finish"]),
    row(Plant::S12, "s12", "new:hold.drop", "tail", &[], &["finish"]),
    row(Plant::S13, "s13", "stream-numbers.15", "calls", &["nested"], &["finish"]),
    row(Plant::S14, "s14", "stream-numbers.12", "tail", &["leader-stream"], &["judge", "gain", "streams"]),
    row(Plant::S15, "s15", "writer-judging.10", "calls", &[], &["calls", "answers"]),
    // s17 runs on `tail`, not the page's `links` (a schedule fix, its row
    // unchanged): under the table of running calls a copy sent again after
    // a relay's `retry` makes a second run only at a new leader, and in
    // `links` the 6 to 10 tick call timeouts end the call before a leader
    // change can come between (200 seeds of `links`: not caught).
    row(Plant::S17, "s17", "route-forward.3", "tail", &[], &["calls"]),
    // s19 and s20 are read with `judge` too (decision E8): the page's own
    // rule, fixed before the run, puts `judge` in every row whose rule the
    // plain model holds, and it holds `stream-numbers.16` (the page's
    // `call.busy`) and `call.hold`. The rows as the page writes them slipped
    // on that rule; this is no widening.
    row(Plant::S19, "s19", "stream-numbers.16", "calls", &["call-behind"], &["order", "judge"]),
    row(Plant::S20, "s20", "new:call.hold", "calls", &["call-behind"], &["order", "judge"]),
];

/// One row of the kernel's plants (the kernel's design, 4.1, 4.5 and step
/// B9): a rule id the kernel's switch turns off, the page's plants it
/// carries, where it runs writes-only and what must catch it there. Its
/// configurations and scripts are the union of its page plants' (or, with
/// none, the configuration models/leader-path fixes for it), each a part of
/// its own; its monitors are 4.1's column.
#[derive(Clone, Copy, Debug)]
pub struct KernelPlantRow {
    /// The ledger id, as its `rule!` markers name it.
    pub id: &'static str,
    /// The page's plants it carries, by their ids on the page.
    pub plants: &'static [&'static str],
    /// The configurations whose seeds it runs on, writes-only.
    pub configs: &'static [&'static str],
    /// The scripts it runs, each once.
    pub scripts: &'static [&'static str],
    /// The monitors that catch it.
    pub monitors: &'static [&'static str],
    /// The ids a kernel fault may name to catch it: a panic of the kernel
    /// that starts with the id and `: `.
    pub faults: &'static [&'static str],
    /// The coverage minimum that catches it (`MINIMA`'s id), read on the
    /// seeds tried: under its floor with the id off, met with every rule on.
    pub minimum: Option<&'static str>,
    /// Counted only if reached: with no part reached, unproven, not missed.
    pub if_reached: bool,
}

const fn kernel_row(
    id: &'static str,
    plants: &'static [&'static str],
    configs: &'static [&'static str],
    scripts: &'static [&'static str],
    monitors: &'static [&'static str],
) -> KernelPlantRow {
    KernelPlantRow { id, plants, configs, scripts, monitors, faults: &[], minimum: None, if_reached: false }
}

/// The kernel's plants: the switchable ids of the kernel's design's 4.1,
/// in its order, with the configurations and scripts the leader-path page's
/// two tables of the kernel's ids give them ("Stage B: writes-only"), fixed
/// before their first run. Four rows' monitors were widened after that run,
/// each by the one monitor that caught it first, by the owner's answer on
/// T4 (`stream-numbers.6`, `stream-numbers.9`, `record-key.1` and
/// `writer-time.3`; the design's 4.1). Since B11c's fixes a 29th row,
/// `shape-rule.3` (V5-50), counted only if reached; since V5-51 it runs on
/// `bytes`, whose seeds write bytes and then a field write below them.
/// Since SR2b a 30th, `shape-rule.2` (V5-59), on `shapes`, counted.
/// `tests/kernel_plants_page.rs`
/// reads both pages and wants this table the same.
pub const KERNEL_PLANTS: [KernelPlantRow; 30] = [
    kernel_row(
        "writer-judging.1",
        &["M1", "G1"],
        &["base"],
        &["lag-two-writes", "remove-tail"],
        &["judge", "guard", "current"],
    ),
    kernel_row(
        "judged-writes.4",
        &["M1p", "G2"],
        &["base"],
        &["remove-tail"],
        &["judge", "append", "streams", "finish", "answers"],
    ),
    kernel_row("fold-all.2", &["M1o"], &["base"], &["new-key-tail"], &["judge", "guard"]),
    kernel_row("slot-sequence.1", &["M1s"], &["base"], &[], &["judge", "positions"]),
    kernel_row("stream-numbers.4", &["M1m"], &["links"], &[], &["judge", "streams"]),
    kernel_row("stream-numbers.5", &[], &["base"], &[], &["append", "streams"]),
    kernel_row("stream-numbers.6", &[], &["links"], &[], &["streams", "order", "judge"]),
    kernel_row("stream-numbers.7", &[], &["links"], &[], &["judge", "streams"]),
    KernelPlantRow {
        if_reached: true,
        ..kernel_row("stream-numbers.8", &["s10"], &["tail"], &[], &["answers", "calls"])
    },
    kernel_row("stream-numbers.9", &[], &["links"], &[], &["answers", "rows"]),
    kernel_row("client-sessions.7", &[], &["base"], &[], &["judge", "append"]),
    kernel_row("judged-writes.1", &[], &["base"], &[], &["guard", "judge"]),
    kernel_row("judged-writes.6", &["G3"], &["base"], &["remove-tail"], &["judge"]),
    kernel_row("record-key.1", &[], &["base"], &[], &["positions", "append", "judge"]),
    kernel_row("writer-time.3", &[], &["base"], &[], &["time", "append"]),
    KernelPlantRow {
        faults: &["batch-checksum.1"],
        ..kernel_row("batch-checksum.1", &[], &["base"], &[], &["append"])
    },
    kernel_row("writer-judging.2", &["X5"], &["base"], &["answer-timing"], &["answers"]),
    kernel_row("writer-judging.10", &["X5"], &["base"], &["answer-timing"], &["answers"]),
    kernel_row("writer-judging.3", &["X6"], &["tail"], &["answer-timing"], &["answers"]),
    kernel_row(
        "writer-judging.5",
        &["M2", "M2r", "X3"],
        &["tail", "cut"],
        &["gain-fold", "cut-and-replace"],
        &["judge", "gain", "guard"],
    ),
    kernel_row("writer-judging.11", &["D1"], &[], &["transfer-drop"], &["judge", "gain"]),
    kernel_row("row-store.1", &["X1", "X2"], &["base"], &["new-key-tail"], &["judge", "guard", "rows"]),
    KernelPlantRow { minimum: Some("from-parts"), ..kernel_row("row-store.2", &[], &["base"], &[], &[]) },
    KernelPlantRow {
        faults: &["row-store.2"],
        ..kernel_row("row-store.9", &["M3"], &["cut"], &["cut-and-replace"], &["rows"])
    },
    kernel_row("fold-all.1", &["X7"], &["base"], &["field-97"], &["rows"]),
    kernel_row("row-version.1", &[], &["base"], &[], &["rows"]),
    kernel_row("row-store.3", &["M6"], &["listen"], &["read-between"], &["reads"]),
    kernel_row("row-store.4", &["M7"], &["listen"], &["listen-window"], &["mirror"]),
    KernelPlantRow { if_reached: true, ..kernel_row("shape-rule.3", &[], &["bytes"], &[], &["judge"]) },
    kernel_row("shape-rule.2", &[], &["shapes"], &[], &["judge"]),
];

/// A stage-B row as it runs with calls: itself, but for the three rows
/// that gain a page plant's row or script there (the kernel's design, 4.2,
/// "At D4"). `stream-numbers.5` is joined with s03's row, `tail` and its
/// script; `stream-numbers.8` gains s10's own script, which makes calls,
/// and is counted whether reached or not; `writer-judging.10` is joined
/// with s15's row, `calls` and the `calls` monitor.
const fn with_calls(r: KernelPlantRow) -> KernelPlantRow {
    match r.id.as_bytes() {
        b"stream-numbers.5" => KernelPlantRow {
            plants: &["s03"],
            configs: &["base", "tail"],
            scripts: &["late-hand-in"],
            monitors: &["judge", "append", "calls", "streams", "finish"],
            ..r
        },
        b"stream-numbers.8" => KernelPlantRow { scripts: &["call-unknown"], if_reached: false, ..r },
        b"writer-judging.10" => {
            KernelPlantRow { plants: &["X5", "s15"], configs: &["base", "calls"], monitors: &["answers", "calls"], ..r }
        }
        _ => r,
    }
}

/// The kernel's plants with calls: the 34 rows of the leader-path page's
/// record on the kernel's path (the kernel's design, 4.2, "At D4"; the
/// page, "The frame of the kernel's record with calls"), fixed on both
/// pages before their first run. Stage B's 30 rows in their order, each as
/// `with_calls` gives it, then stage D's four ids in 4.2's order, each the
/// row of its page plant. Every part of every row runs with calls and
/// server code. A row is the union of the rows of the page's plants it
/// carries. `tests/kernel_plants_page.rs` reads both pages and wants this
/// table the same.
pub const KERNEL_PLANTS_CALLS: [KernelPlantRow; 34] = {
    let mut rows = [KERNEL_PLANTS[0]; 34];
    let mut i = 0;
    while i < KERNEL_PLANTS.len() {
        rows[i] = with_calls(KERNEL_PLANTS[i]);
        i += 1;
    }
    rows[30] = kernel_row("stream-numbers.12", &["s04"], &["calls"], &[], &["judge", "calls", "streams"]);
    rows[31] = kernel_row(
        "stream-numbers.13",
        &["X4"],
        &["calls"],
        &["late-hand-in"],
        &["judge", "calls", "streams", "answers"],
    );
    rows[32] = kernel_row("writer-judging.9", &["M5"], &["calls"], &["sell-race"], &["judge", "guard"]);
    rows[33] = kernel_row("stream-numbers.16", &["s19"], &["calls"], &["call-behind"], &["order", "judge"]);
    rows
};

/// The page's plants that switch nothing in the kernel and still run on
/// its path with calls: the client's (s01, s02) and the world's (s13).
/// Each runs with every rule on, by its own row of `PLANTS` (the kernel's
/// design, 4.2 and 4.4). The kernel's path takes these as no switch.
pub const KERNEL_WORLD_PLANTS: [Plant; 3] = [Plant::S01, Plant::S02, Plant::S13];

impl KernelPlantRow {
    /// A stage-B row by its rule id: the writes-only reading's.
    #[must_use]
    pub fn named(id: &str) -> Option<&'static KernelPlantRow> {
        KERNEL_PLANTS.iter().find(|r| r.id == id)
    }

    /// The table a run reads: stage B's rows writes-only, else the rows
    /// with calls.
    #[must_use]
    pub fn table(writes_only: bool) -> &'static [KernelPlantRow] {
        if writes_only {
            &KERNEL_PLANTS
        } else {
            &KERNEL_PLANTS_CALLS
        }
    }

    /// A row of the table a run reads, by its rule id.
    #[must_use]
    pub fn named_in(writes_only: bool, id: &str) -> Option<&'static KernelPlantRow> {
        KernelPlantRow::table(writes_only).iter().find(|r| r.id == id)
    }

    /// The plant the world carries for this row.
    #[must_use]
    pub fn plant(&self) -> Plant {
        Plant::RuleOff(self.id)
    }
}

impl Plant {
    /// The plants built: the page's, but for those of stream forms not
    /// built for sweeps (s12, s20: the forms that hold) and s11, which
    /// applies to no option (see `applies`).
    pub const BUILT: [Plant; 37] = [
        Plant::M1,
        Plant::M1o,
        Plant::M1p,
        Plant::M1s,
        Plant::M1m,
        Plant::M2,
        Plant::M2c,
        Plant::M2t,
        Plant::M2r,
        Plant::M3,
        Plant::M4,
        Plant::M5,
        Plant::M6,
        Plant::M7,
        Plant::X1,
        Plant::X2,
        Plant::X3,
        Plant::X4,
        Plant::X5,
        Plant::X6,
        Plant::X7,
        Plant::G1,
        Plant::G2,
        Plant::G3,
        Plant::D1,
        Plant::S01,
        Plant::S02,
        Plant::S03,
        Plant::S04,
        Plant::S08,
        Plant::S09,
        Plant::S10,
        Plant::S13,
        Plant::S14,
        Plant::S15,
        Plant::S17,
        Plant::S19,
    ];

    /// The stage-B plants of the writes-only reading (models/leader-path,
    /// "Stage B: writes-only"): 21 of the page's, on 17 ledger ids, each
    /// run by its row on this page, writes-only.
    pub const STAGE_B: [Plant; 21] = [
        Plant::M1,
        Plant::G1,
        Plant::M1p,
        Plant::G2,
        Plant::M1o,
        Plant::M1s,
        Plant::M1m,
        Plant::S10,
        Plant::G3,
        Plant::X5,
        Plant::X6,
        Plant::M2,
        Plant::M2r,
        Plant::X3,
        Plant::D1,
        Plant::X1,
        Plant::X2,
        Plant::M3,
        Plant::X7,
        Plant::M6,
        Plant::M7,
    ];

    /// Of the stage-B plants, those counted only if a seed reaches them
    /// (the kernel's design, 4.1): s10, whose own script makes calls, runs
    /// on `tail`'s writes-only seeds, where writes are sent again and
    /// answered as repeats too. Reached and not caught is a miss; reached
    /// on no seed, it counts neither way. Each has a `reached` counter.
    pub const IF_REACHED: [Plant; 1] = [Plant::S10];

    /// For a plant counted only if reached, how often a seed reached it on
    /// the model's path, from that seed's tally: the places where its
    /// planted form acts otherwise than the clean one. s10: repeats whose
    /// kept answer waits on an entry not yet committed (a kept answer whose
    /// entry has committed goes at once either way). None for the rest.
    #[must_use]
    pub fn reached(self, t: &PathTally) -> Option<u64> {
        match self {
            Plant::S10 => Some(t.repeats_tail),
            _ => None,
        }
    }

    /// Whether the plant applies to a stream option (the page's "Applies
    /// to" column; every plant on the path applies to every option).
    /// s11 applies "only if models/call-stream shows cancel needed", and it
    /// did not: its need probe was caught on no world for any K-b form
    /// (models/call-stream/results/counts.md, `call.cancel`: not written).
    #[must_use]
    pub fn applies(self, opt: StreamOption) -> bool {
        let (k, c) = (opt.kernel, opt.client);
        let holds = matches!(k, Kernel::Kah | Kernel::Kbh);
        let kb = matches!(k, Kernel::Kbg | Kernel::Kbh);
        match self {
            Plant::S08 => c == ClientRule::C1,
            Plant::S09 => c == ClientRule::C1 || matches!(k, Kernel::Kag | Kernel::Kah),
            Plant::S11 => false,
            Plant::S17 => kb,
            Plant::S12 => holds,
            Plant::S13 => opt != StreamOption::CONTROL,
            Plant::S19 => k == Kernel::Kag,
            Plant::S20 => k == Kernel::Kah,
            _ => true,
        }
    }

    /// The page's row for this plant.
    #[must_use]
    pub fn row(self) -> Option<&'static PlantRow> {
        PLANTS.iter().find(|r| r.plant == self)
    }

    /// The page's id, such as `M1o` or `s03`; a kernel plant's rule id.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Plant::RuleOff(id) => id,
            _ => self.row().map_or("none", |r| r.id),
        }
    }

    /// A plant by its id on the page.
    #[must_use]
    pub fn parse(id: &str) -> Option<Plant> {
        if id == "none" {
            return Some(Plant::None);
        }
        PLANTS.iter().find(|r| r.id == id).map(|r| r.plant)
    }
}

/// A client's ask mix, in parts per 1,000 of asks made. Calls take what
/// is left; `calls` splits them by method.
#[derive(Clone, Copy, Debug)]
pub struct Mix {
    pub set: u32,
    pub field: u32,
    pub remove: u32,
    pub new_key: u32,
    pub calls: CallMix,
}

/// How calls split by method, in parts per 1,000 of calls (the page's
/// `calls` configuration). `root` is calls with no row.
#[derive(Clone, Copy, Debug)]
pub struct CallMix {
    pub sell: u32,
    pub two: u32,
    pub nest: u32,
    pub nest2: u32,
    pub chain: u32,
    pub other: u32,
    pub empty: u32,
    pub throw: u32,
    pub root: u32,
}

impl CallMix {
    /// The page's split: 20 % `sell`, 15 % `two`, 10 % each of `nest`,
    /// `nest2`, `chain`, `other` and `empty`, 5 % `throw`, 10 % root calls.
    pub const PAGE: CallMix = CallMix {
        sell: 200,
        two: 150,
        nest: 100,
        nest2: 100,
        chain: 100,
        other: 100,
        empty: 100,
        throw: 50,
        root: 100,
    };
}

/// A fault a configuration aims at a leader, beside its chaos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim {
    None,
    /// `tail`: when a leader's uncommitted tail holds 3 entries or more and
    /// some follower has applied less than its own last index, crash the
    /// leader or cut its links for 25 to 40 ticks, at most once in 50 ticks.
    Tail,
    /// `cut`: once a seed, the leader's links to other servers alone cut
    /// for 25 to 40 ticks, while clients still reach it.
    Cut,
}

/// One configuration of the model's page ("Schedules and chaos").
#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub name: &'static str,
    /// Ticks, faults, losses and delays. Its `write_per_1000` is 0: the
    /// clients make the asks.
    pub chaos: Chaos,
    /// A client's chance of a burst in a tick, and a burst's largest size.
    pub burst_per_1000: u32,
    pub burst_max: u32,
    pub mix: Mix,
    /// Writes that carry the version guard from the client's last answer.
    pub guard_per_1000: u32,
    /// Of those, the ones that carry a stale guard on purpose. The page's
    /// "one write in 50" is 40 a 1,000 of the half that carry a guard.
    pub stale_per_1000: u32,
    /// A write's resend timer, drawn for each copy: `timeout_min` to
    /// `timeout_min + timeout_span - 1` ticks.
    pub timeout_min: u32,
    pub timeout_span: u32,
    /// How long a relay waits for its forward's answer before it answers
    /// `unknown`.
    pub relay_ticks: u32,
    /// A copy holds each batch of committed entries `apply_lag_min` to
    /// `apply_lag_max` steps before it applies them. A lag is drawn only
    /// when `apply_lag_max` is above 0.
    pub apply_lag_min: u32,
    pub apply_lag_max: u32,
    /// Server code makes a burst of asks every this many ticks; 0 for never.
    pub server_code_every: u32,
    pub server_burst_max: u32,
    /// The end-of-seed heal: at most this many calm ticks.
    pub heal_ticks: u32,
    /// The fault aimed at a leader, if any.
    pub aim: Aim,
    /// Each server's clock runs 0 to this many ticks ahead of the tick, by
    /// the seed, so a leader's clock can be behind its group's last writer
    /// time (`writer-time.3`).
    pub skew_max: u32,
    /// The stand-in main thread takes every `take_min` to `take_min +
    /// take_span - 1` ticks.
    pub take_min: u32,
    pub take_span: u32,
    /// A handler's writes are handed in `hand_min` to `hand_min + hand_span
    /// - 1` ticks after its turn.
    pub hand_min: u32,
    pub hand_span: u32,
    /// A listener on every server's stand-in, and reads by key a take.
    pub listen: bool,
    pub reads_per_take: u32,
    /// The free list, in the model only (`row-store.7` is slice 3).
    pub free_list: bool,
    /// An ask's one timeout, counted from when it was made (decision E15).
    pub call_timeout_min: u32,
    pub call_timeout_span: u32,
    /// Of server code's bursts, those that also make two calls to one
    /// partition.
    pub server_pair_per_1000: u32,
    /// Writes-only (models/leader-path, "Stage B: writes-only"): each call
    /// a client draws is made a whole-row set on the key it was aimed at,
    /// and server code makes no asks. A client still makes every draw, and
    /// server code draws its burst as it does in the heal (it skips the
    /// draws of the asks it no longer makes, which feed nothing else), so a
    /// seed changes only where it drew a call, and in `calls` where server
    /// code ran. The trace does not hold it.
    pub writes_only: bool,
    /// The table dial: the model's table of running calls (its
    /// `new:call.table`, read under `stream-numbers.8`). On, a copy of a
    /// call whose run is live waits for that run's answer, in the path and
    /// in the plain model alike. Off, that one check is skipped in both and
    /// nothing else changes, so such a copy falls to the repeat check: what
    /// the kernel builds in slice 1 (its design, 2.5 and 5.3). On in every
    /// named configuration. A world on a path that builds no table runs
    /// with it off ([`Path::CALL_TABLE`], [`LeadWorld::call_table`]). The
    /// trace does not hold it.
    pub call_table: bool,
    /// A field write of one step draws a bytes value one time in two, from
    /// bits its value draw already holds (V5-51; the `bytes`
    /// configuration).
    pub bytes: bool,
    /// A field write of one step draws an array one time in two, and a
    /// path of two steps draws its second from `u`, `v`, three indices,
    /// `length` and `__proto__` (V5-59; the `shapes` configuration).
    pub shapes: bool,
}

impl Config {
    /// `base`: P2's faults, the clients' mix: 60 % whole-row sets, 10 %
    /// field writes, 10 % removes, 10 % new keys, 10 % calls.
    pub const BASE: Config = Config {
        name: "base",
        chaos: Chaos {
            ticks: 400,
            crash_per_1000: 20,
            crash_min: 3,
            crash_span: 10,
            cut_per_1000: 20,
            cut_min: 5,
            cut_span: 10,
            loss_per_1000: 50,
            client_loss_per_1000: 20,
            delay_min: 1,
            delay_span: 3,
            write_per_1000: 0,
        },
        burst_per_1000: 600,
        burst_max: 4,
        mix: Mix { set: 600, field: 100, remove: 100, new_key: 100, calls: CallMix::PAGE },
        guard_per_1000: 500,
        stale_per_1000: 40,
        timeout_min: 12,
        timeout_span: 9,
        relay_ticks: 10,
        apply_lag_min: 0,
        apply_lag_max: 0,
        server_code_every: 0,
        server_burst_max: 3,
        heal_ticks: 200,
        aim: Aim::None,
        skew_max: 30,
        take_min: 2,
        take_span: 3,
        hand_min: 1,
        hand_span: 3,
        listen: false,
        reads_per_take: 0,
        free_list: false,
        call_timeout_min: 60,
        call_timeout_span: 21,
        server_pair_per_1000: 0,
        writes_only: false,
        call_table: true,
        bytes: false,
        shapes: false,
    };

    /// `lag`: `base`, with 1 to 6 ticks of delay and each copy holding
    /// committed entries 0 to 3 steps before it applies them.
    pub const LAG: Config = Config {
        name: "lag",
        chaos: Chaos { delay_min: 1, delay_span: 6, ..Config::BASE.chaos },
        apply_lag_max: 3,
        ..Config::BASE
    };

    /// `tail`: `base`, with the fault aimed at a leader inside a judged tail.
    pub const TAIL: Config = Config { name: "tail", aim: Aim::Tail, ..Config::BASE };

    /// `cut`: `base`, with cuts at 4 % a tick for 8 to 27 ticks, and once a
    /// seed the leader's links to other servers alone cut.
    pub const CUT: Config = Config {
        name: "cut",
        chaos: Chaos { cut_per_1000: 40, cut_min: 8, cut_span: 20, ..Config::BASE.chaos },
        aim: Aim::Cut,
        ..Config::BASE
    };

    /// `links`: `base`, with 10 % loss on client links and client timeouts
    /// of 6 to 10 ticks, for writes and calls alike.
    pub const LINKS: Config = Config {
        name: "links",
        chaos: Chaos { client_loss_per_1000: 100, ..Config::BASE.chaos },
        timeout_min: 6,
        timeout_span: 5,
        call_timeout_min: 6,
        call_timeout_span: 5,
        ..Config::BASE
    };

    /// `calls`: `base`, with 30 % calls and server code sending a burst of 1
    /// to 3 asks every 10 ticks, with two calls to one partition in a third
    /// of the bursts. The writes keep their shares of `base`, scaled from 90 %
    /// to the 70 % left.
    pub const CALLS: Config = Config {
        name: "calls",
        mix: Mix { set: 466, field: 78, remove: 78, new_key: 78, calls: CallMix::PAGE },
        server_code_every: 10,
        server_burst_max: 3,
        server_pair_per_1000: 333,
        ..Config::BASE
    };

    /// `free`: `base`, with the free list on, 20 % removes and 20 % new keys.
    pub const FREE: Config = Config {
        name: "free",
        mix: Mix { set: 400, field: 100, remove: 200, new_key: 200, calls: CallMix::PAGE },
        free_list: true,
        ..Config::BASE
    };

    /// `listen`: `base`, with a listener on every server's stand-in and 8
    /// reads by key a take.
    pub const LISTEN: Config = Config { name: "listen", listen: true, reads_per_take: 8, ..Config::BASE };

    /// `bytes`: `base`, with a field write of one step drawing a bytes value
    /// one time in two, so a later field write of two steps can step below
    /// bytes by a name (V5-51). Not one of the page's eight: the kernel's
    /// plant of `shape-rule.3` runs it.
    pub const BYTES: Config = Config { name: "bytes", bytes: true, ..Config::BASE };

    /// `shapes`: `base`, with a field write of one step drawing an array of
    /// 0 to 2 items one time in two, and a path of two steps drawing its
    /// second step from `u`, `v`, `0`, `1`, `2`, `length` and `__proto__`,
    /// so writes and removes meet each kind `shape-rule.2` reads (V5-59).
    /// Not one of the page's eight: the kernel's plant of `shape-rule.2`
    /// runs it.
    pub const SHAPES: Config = Config { name: "shapes", shapes: true, ..Config::BASE };

    /// The page's eight configurations, in its order.
    pub const ALL: [&'static str; 8] = ["base", "lag", "tail", "cut", "links", "calls", "free", "listen"];

    /// A configuration by its name on the page.
    #[must_use]
    pub fn named(name: &str) -> Option<Config> {
        match name {
            "base" => Some(Config::BASE),
            "lag" => Some(Config::LAG),
            "tail" => Some(Config::TAIL),
            "cut" => Some(Config::CUT),
            "links" => Some(Config::LINKS),
            "calls" => Some(Config::CALLS),
            "free" => Some(Config::FREE),
            "listen" => Some(Config::LISTEN),
            "bytes" => Some(Config::BYTES),
            "shapes" => Some(Config::SHAPES),
            _ => None,
        }
    }
}

/// What a copy has persisted. The node and the world share it, so it
/// outlives a crash. As the P2 world's, kept apart from it.
#[derive(Clone, Debug)]
pub struct Disk(Rc<RefCell<MemoryStorage>>);

impl Disk {
    fn new() -> Disk {
        let mut ms = MemoryStorage::new();
        let conf_state = pb::ConfState { voters: vec![1, 2, 3], ..Default::default() };
        let metadata = pb::SnapshotMetadata { conf_state: Some(conf_state), index: None, term: None };
        ms.apply_snapshot(pb::Snapshot { data: None, metadata: Some(metadata) }).expect("the first snapshot applies");
        Disk(Rc::new(RefCell::new(ms)))
    }

    fn last(&self) -> u64 {
        self.0.borrow().last_index().expect("the disk reads")
    }

    /// The entries from `from` to the last, owned.
    fn entries_from(&self, from: u64) -> Vec<LogEntry> {
        let last = self.last();
        if from > last {
            return Vec::new();
        }
        let es = self.0.borrow().entries(from, last + 1, u64::MAX).expect("the disk reads");
        es.iter().map(owned).collect()
    }
}

impl Storage for Disk {
    fn initial_state(&self) -> Result<(Option<pb::HardState>, pb::ConfState), Error> {
        self.0.borrow().initial_state()
    }
    fn entries(&self, lo: u64, hi: u64, max_size: u64) -> Result<Vec<pb::Entry>, Error> {
        self.0.borrow().entries(lo, hi, max_size)
    }
    fn term(&self, i: u64) -> Result<u64, Error> {
        self.0.borrow().term(i)
    }
    fn last_index(&self) -> Result<u64, Error> {
        self.0.borrow().last_index()
    }
    fn first_index(&self) -> Result<u64, Error> {
        self.0.borrow().first_index()
    }
    fn snapshot(&self) -> Result<pb::Snapshot, Error> {
        self.0.borrow().snapshot()
    }
}

fn owned(e: &pb::Entry) -> LogEntry {
    LogEntry { index: e.get_index(), term: e.get_term(), data: e.get_data().to_vec() }
}

/// The election jitter of one copy: its own seeded stream.
#[derive(Debug)]
struct Jitter(AtomicU64);

impl Rand for Jitter {
    fn intn(&self, n: i64) -> i64 {
        let x = self.0.load(Ordering::Relaxed).wrapping_add(0x9e37_79b9_7f4a_7c15);
        self.0.store(x, Ordering::Relaxed);
        let n = u64::try_from(n).expect("intn needs n > 0");
        i64::try_from(mix(x) % n).expect("smaller than n")
    }
}

/// A message on the fake network.
#[derive(Debug)]
pub enum Msg {
    /// Raft, between two copies of one group.
    Raft {
        group: u32,
        m: Box<pb::Message>,
    },
    /// Asks in one frame: what a writer sends to one server in one turn,
    /// in the order made (`write-surface.13`). A relay's forward is a frame
    /// of one.
    Asks(Vec<Ask>),
    Answer(Answer),
}

/// What a copy's step takes in, in the order it came: an ask, or a
/// handler's hand-in.
#[derive(Debug)]
enum Item {
    Ask(Ask),
    Hand(Transit),
}

/// Whose record a logged record is, for the `order` and `calls` monitors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owned {
    Write,
    /// A call's take record (K-a forms) or end record (K-b forms), and its
    /// run: the server and term that took it.
    Take(u32, u64),
    /// One write of a run's hand-in.
    Hand(u32, u64),
}

/// A logged record's owner: the ask (session, link ask), what the record
/// is, and whether a change in it falls in the ask's own partition; and,
/// for a write, its writer and a digest of its partition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Owner {
    ask: (u64, u64),
    what: Owned,
    counts: bool,
    writer: Writer,
    part: u64,
}

/// A digest of a partition: its group and bytes.
fn part_digest(k: &Key) -> u64 {
    let mut t = Trace::new();
    t.varint(u64::from(k.group));
    t.bytes(&k.partition);
    t.value()
}

/// What the `calls` monitor knows of one run: the writes its handler handed
/// in and those judged, its records logged and not yet in the log, the
/// entries that hold the others, its writes to the other group that have no
/// last answer yet, and whether its handler ended.
#[derive(Clone, Debug, Default)]
struct RunFacts {
    made: u32,
    judged: u32,
    pending: u32,
    logged: Vec<u64>,
    others: u32,
    ended: bool,
}

/// One copy: a server's replica of one group.
#[derive(Debug)]
struct Replica<P> {
    /// `None` while the server is down.
    node: Option<RawNode<Disk>>,
    disk: Disk,
    jitter: Arc<Jitter>,
    path: P,
    /// The term this copy leads in, as its path was told (LT).
    lt: Option<u64>,
    /// The last term this copy led in, kept across a loss.
    led: u64,
    /// This copy cut a tail it wrote as leader, and has not led since.
    cut_own: bool,
    /// Asks and hand-ins that came, taken at the next step in the order
    /// they came.
    inbox: Vec<Item>,
    /// The batch proposed and not yet seen in a `Ready`.
    proposed: Option<Vec<u8>>,
    /// Committed entries not yet applied, each with the steps it still
    /// waits.
    held: VecDeque<(LogEntry, u32)>,
    /// A scripted scenario may hold this copy's applies past an index.
    limit: u64,
    /// The commit index this copy last saw.
    seen_commit: u64,
    /// This step's open batch as the monitors follow it: the records the
    /// judge logged, the guard of each taken guarded write by record, and
    /// the scripts' notes of its judgements.
    step_recs: u32,
    step_guards: Vec<(u32, Version)>,
    step_notes: Vec<u32>,
    step_owners: Vec<(u32, Owner)>,
}

/// An ask a relay passed on, waiting for its answer. `call`: it is a copy
/// of a call.
#[derive(Clone, Debug)]
struct Relay {
    origin: u32,
    session: u64,
    link_ask: u64,
    copy: u32,
    leader: u32,
    deadline: u32,
    call: bool,
}

/// Where a conflict's `current` was read, kept until its answer leaves:
/// after every entry below `index` and the first `records` records of entry
/// `index`. The index is none until the open batch is in the log.
#[derive(Clone, Debug)]
struct CurrentAt {
    server: u32,
    group: u32,
    key: Key,
    index: Option<u64>,
    records: u32,
}

/// A judgement, as a scripted scenario reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub server: u32,
    pub group: u32,
    pub session: u64,
    pub link_ask: u64,
    pub copy: u32,
    pub verdict: Verdict,
    /// The entry its record went in, once appended.
    pub index: Option<u64>,
}

/// Counts of what happened in a seed, for the page's minima and the tests.
#[derive(Clone, Copy, Debug, Default)]
pub struct Counters {
    /// Copies of asks that reached a copy's step.
    pub arrived: u64,
    pub judged: u64,
    pub relayed: u64,
    pub relay_unknown: u64,
    /// Asks a server's own session sent straight to its own kernel.
    pub direct: u64,
    /// Calm ticks the end-of-seed heal took.
    pub heal: u64,
    pub no_leader: u64,
    pub moved: u64,
    pub dropped: u64,
    pub gains: u64,
    /// Gains whose fold was not empty.
    pub gains_folded: u64,
    pub losses: u64,
    pub cuts: u64,
    /// Tails cut by the former leader that wrote them.
    pub cuts_own: u64,
    /// Leaderships won again by a copy that cut its own tail.
    pub regains: u64,
    /// Faults the configuration aimed at a leader.
    pub aimed: u64,
    pub applied: u64,
    /// Hand-in writes judged.
    pub hands: u64,
    /// Runs started: of calls taken by a kernel, and of root calls.
    pub runs: u64,
    pub root_runs: u64,
    /// Calls told `unknown` while a run of them was live.
    pub calls_unknown_running: u64,
    /// Call copies answered `no-leader`, then taken by another server.
    pub no_leader_then_taken: u64,
    /// Nested calls (made by a handler) answered ok, and `chain` runs that
    /// went on after their `back` answered.
    pub nested_ok: u64,
    pub chains_done: u64,
    /// Handler writes to the other group.
    pub other_writes: u64,
    /// Reads by the stand-in, and those made while the copy had applied
    /// past its last take.
    pub reads: u64,
    pub reads_between: u64,
    /// The records behind the notices a listener took (a notice a record
    /// on the model's path; on the kernel's a notice folds a row's records,
    /// spec/SURFACE.md 5.15), and windows with two records on one row: more
    /// records than rows noticed.
    pub notices_listened: u64,
    pub windows_two: u64,
    /// Calls answered ok, then a later ask of the same writer to their
    /// partition committed after a leader change in that group.
    pub ok_then_change: u64,
    /// Calls answered ok whose writes to the other group committed from two
    /// runs or more (models/call-stream's `OtherOnce`; recorded only).
    pub other_twice: u64,
    /// Recorded (decision E9): a call's `ok` a relay passed back; calls
    /// with a row that took their last answer, and of them those told
    /// `unknown`, of every session and of the clients alone.
    pub relayed_calls_ok: u64,
    pub calls_ended: u64,
    pub calls_unknown: u64,
    pub client_calls_ended: u64,
    pub client_calls_unknown: u64,
    /// What the sessions counted of the asks they made.
    pub made: Made,
    /// Asks made that met each judging event at least once, by event
    /// (`A_END_DIFFERS` to `A_RELAY_UNKNOWN`).
    pub per_ask: [u64; 9],
}

impl Counters {
    /// Adds another seed's counts; the heal keeps the longest.
    pub fn add(&mut self, c: &Counters) {
        self.arrived += c.arrived;
        self.judged += c.judged;
        self.relayed += c.relayed;
        self.relay_unknown += c.relay_unknown;
        self.direct += c.direct;
        self.heal = self.heal.max(c.heal);
        self.no_leader += c.no_leader;
        self.moved += c.moved;
        self.dropped += c.dropped;
        self.gains += c.gains;
        self.gains_folded += c.gains_folded;
        self.losses += c.losses;
        self.cuts += c.cuts;
        self.cuts_own += c.cuts_own;
        self.regains += c.regains;
        self.aimed += c.aimed;
        self.applied += c.applied;
        self.hands += c.hands;
        self.runs += c.runs;
        self.root_runs += c.root_runs;
        self.calls_unknown_running += c.calls_unknown_running;
        self.no_leader_then_taken += c.no_leader_then_taken;
        self.nested_ok += c.nested_ok;
        self.chains_done += c.chains_done;
        self.other_writes += c.other_writes;
        self.reads += c.reads;
        self.reads_between += c.reads_between;
        self.notices_listened += c.notices_listened;
        self.windows_two += c.windows_two;
        self.ok_then_change += c.ok_then_change;
        self.other_twice += c.other_twice;
        self.relayed_calls_ok += c.relayed_calls_ok;
        self.calls_ended += c.calls_ended;
        self.calls_unknown += c.calls_unknown;
        self.client_calls_ended += c.client_calls_ended;
        self.client_calls_unknown += c.client_calls_unknown;
        self.made.add(&c.made);
        for (a, b) in self.per_ask.iter_mut().zip(c.per_ask.iter()) {
            *a += b;
        }
    }
}

/// The judging events counted per ask made: each an index into
/// `Counters.per_ask`.
const A_END_DIFFERS: u8 = 0;
const A_OVERLAY: u8 = 1;
const A_NOTHING: u8 = 2;
const A_ABSENT: u8 = 3;
const A_NEVER: u8 = 4;
const A_REPEAT_TAIL: u8 = 5;
const A_GAP: u8 = 6;
const A_REPEAT: u8 = 7;
const A_RELAY_UNKNOWN: u8 = 8;

/// Marks ask `id` with each judging event its judgement added to the path's
/// tally (`t0` before, `t1` after).
fn mark_ask(marks: &mut BTreeSet<(u64, u64, u8)>, id: (u64, u64), t0: &PathTally, t1: &PathTally) {
    let pairs = [
        (t1.end_differs > t0.end_differs, A_END_DIFFERS),
        (t1.overlay_only > t0.overlay_only, A_OVERLAY),
        (t1.nothing > t0.nothing, A_NOTHING),
        (t1.absent > t0.absent, A_ABSENT),
        (t1.never_written > t0.never_written, A_NEVER),
        (t1.repeats_tail > t0.repeats_tail, A_REPEAT_TAIL),
        (t1.gaps > t0.gaps, A_GAP),
        (t1.repeats > t0.repeats, A_REPEAT),
    ];
    for (hit, e) in pairs {
        if hit {
            marks.insert((id.0, id.1, e));
        }
    }
}

/// One row of the page's coverage minima: its id, the configuration whose
/// 1,000 seeds it is read on (or a scripted scenario), the minimum, whether
/// it binds only the options under test, and the page's words.
#[derive(Clone, Copy, Debug)]
pub struct Minimum {
    pub id: &'static str,
    pub config: &'static str,
    pub min: u64,
    pub under_test: bool,
    pub words: &'static str,
}

const fn min_row(id: &'static str, config: &'static str, min: u64, under_test: bool, words: &'static str) -> Minimum {
    Minimum { id, config, min, under_test, words }
}

/// The page's coverage minima ("Coverage minima"), fixed before any run.
/// Counters of asks count asks made, not copies sent.
pub const MINIMA: [Minimum; 33] = [
    min_row("gains-folded", "tail", 300, false, "gains whose fold was not empty"),
    min_row("tails-cut", "cut", 100, false, "tails cut by a former leader"),
    min_row("regains", "cut", 30, false, "leaderships won again by a copy that cut its tail"),
    min_row("earlier-from-bytes", "tail", 300, false, "earlier-term entries applied from bytes on a leader"),
    min_row("end-differs", "base", 1000, false, "judgements where a key's log-end version differs from its applied one"),
    min_row("overlay-only", "base", 200, false, "judgements of keys found only in the overlay"),
    min_row("removes-of-nothing", "base", 100, false, "removes of nothing"),
    min_row("absent-row", "base", 50, false, "field writes to a row not there, refused"),
    min_row("never-written", "base", 50, false, "guards on a key never written"),
    min_row("stale-conflicts", "base", 100, false, "stale-guard conflicts"),
    min_row("repeats-tail", "links", 50, false, "repeats waiting on tail entries"),
    min_row("gaps", "links", 50, false, "gap refusals"),
    min_row("from-parts", "base", 10_000, false, "applies from parts on a leader"),
    min_row("late-repeats", "links", 100, false, "late copies answered as repeats"),
    min_row("relay-unknown", "links", 10, false, "relayed asks whose forward got no answer, answered unknown"),
    min_row("unknown-running", "links", 20, false, "calls answered unknown while their handler still ran"),
    min_row("no-leader-then-taken", "links", 10, false, "call copies answered no-leader, then taken by another server"),
    min_row("rechains", "links", 50, false, "rechains"),
    min_row("calls", "calls", 5_000, false, "calls"),
    min_row("late-hands-dropped", "calls", 20, false, "late hand-ins dropped"),
    min_row("nested-done", "calls", 100, false, "nested calls finished"),
    min_row("chains-done", "calls", 50, false, "nested chains through the other group finished"),
    min_row("root-calls", "calls", 200, false, "root calls"),
    min_row("other-writes", "calls", 200, false, "handler writes to the other group"),
    min_row("behind-same", "calls", 200, false, "asks made behind an unanswered call of the same writer to the same partition"),
    min_row("behind-slot", "calls", 200, false, "asks made behind an unanswered call of the same writer to another partition of the same slot"),
    min_row(
        "ok-then-change",
        "calls",
        10,
        true,
        "calls answered ok, then a later ask of the same writer to their partition committed after a leader change in that group",
    ),
    min_row("places-given", "free", 100, false, "places given to another key"),
    min_row("places-held", "free", 10, false, "places held back because a judged record named them"),
    min_row("reads-between", "listen", 10_000, false, "reads between takes"),
    min_row("notices-listened", "listen", 10_000, false, "notices taken with a listener"),
    min_row("windows-two", "listen", 100, false, "windows with two records on one row"),
    min_row("proposals-dropped", "transfer-drop", 1, false, "proposals Raft dropped"),
];

/// The minima the writes-only reading reads (models/leader-path, "Stage B:
/// writes-only"), fixed before its run: the 19 of `MINIMA` whose counters
/// rise with no call in the world. The 14 left out count calls or what a
/// handler did, the free list, or what only a call drives in `links`.
pub const MINIMA_WRITES_ONLY: [&str; 19] = [
    "gains-folded",
    "earlier-from-bytes",
    "tails-cut",
    "regains",
    "end-differs",
    "overlay-only",
    "removes-of-nothing",
    "absent-row",
    "never-written",
    "stale-conflicts",
    "from-parts",
    "repeats-tail",
    "gaps",
    "late-repeats",
    "relay-unknown",
    "reads-between",
    "notices-listened",
    "windows-two",
    "proposals-dropped",
];

/// The free list's two minima, which the kernel's path does not read
/// until slice 3 builds the free list (models/leader-path, "Stage D: the
/// page's record with the kernel", condition 5: 31 of the 33).
pub const MINIMA_FREE_LIST: [&str; 2] = ["places-given", "places-held"];

/// The value of each minimum's counter in a run's counts and tally, by the
/// minimum's id; `proposals-dropped` is the scripted scenario's own count.
#[must_use]
pub fn cover_value(id: &str, c: &Counters, t: &PathTally) -> Option<u64> {
    let a = |e: u8| c.per_ask[ix(u32::from(e))];
    Some(match id {
        "gains-folded" => c.gains_folded,
        "tails-cut" => c.cuts_own,
        "regains" => c.regains,
        "earlier-from-bytes" => t.earlier_from_bytes,
        "end-differs" => a(A_END_DIFFERS),
        "overlay-only" => a(A_OVERLAY),
        "removes-of-nothing" => a(A_NOTHING),
        "absent-row" => a(A_ABSENT),
        "never-written" => a(A_NEVER),
        "stale-conflicts" => c.made.stale_conflicts,
        "repeats-tail" => a(A_REPEAT_TAIL),
        "gaps" => a(A_GAP),
        "from-parts" => t.from_parts,
        "late-repeats" => a(A_REPEAT),
        "relay-unknown" => a(A_RELAY_UNKNOWN),
        "unknown-running" => c.calls_unknown_running,
        "no-leader-then-taken" => c.no_leader_then_taken,
        "rechains" => c.made.rechains,
        "calls" => c.made.calls,
        "late-hands-dropped" => t.hands_dropped,
        "nested-done" => c.nested_ok,
        "chains-done" => c.chains_done,
        "root-calls" => c.made.roots,
        "other-writes" => c.other_writes,
        "behind-same" => c.made.behind_same,
        "behind-slot" => c.made.behind_slot,
        "ok-then-change" => c.ok_then_change,
        "places-given" => t.places_given,
        "places-held" => t.places_held,
        "reads-between" => c.reads_between,
        "notices-listened" => c.notices_listened,
        "windows-two" => c.windows_two,
        "proposals-dropped" => c.dropped,
        _ => return None,
    })
}

/// The world of the leader-path model.
#[derive(Debug)]
pub struct LeadWorld<P: Path + Plantable> {
    cfg: Config,
    opt: StreamOption,
    plant: Plant,
    seed: u64,
    /// Server by server, then group by group.
    copies: Vec<Replica<P>>,
    clients: Vec<Client>,
    /// Each server's session of this life, and the sessions of lives gone.
    sessions: Vec<ServerSession>,
    retired: Vec<Session>,
    lives: Vec<u64>,
    relays: Vec<Vec<Relay>>,
    plain: Plain,
    raft: Vec<RaftMonitor>,
    watch: Watch,
    /// Conflicts whose answers have not left, by (origin, session, link
    /// ask, copy).
    currents: BTreeMap<(u32, u64, u64, u32), CurrentAt>,
    /// Each server's clock, ahead of the tick by this much.
    skew: Vec<u32>,
    rng: Rng,
    healing: bool,
    /// The aimed faults: the next tick one may come (`tail`); the tick,
    /// group and length of the leader's peers cut (`cut`).
    next_aim: u32,
    cut_at: u32,
    cut_group: u32,
    cut_len: u32,
    cut_done: bool,
    /// Scripts ask for notes of each judgement, and of each answer a
    /// dropped proposal gave.
    record: bool,
    notes: Vec<Note>,
    drop_answers: Vec<AnswerOut>,
    /// The tallies of paths a restart replaced.
    gone_tally: PathTally,
    pub counters: Counters,
    /// The call asks a leader's copy judged at or below their stream's
    /// mark in this seed: the verdict `Repeat`, or `Waits` on a path that
    /// builds the table of running calls. The kernel's record must read 0
    /// in every seed (models/leader-path, the stage-D reading, point 3).
    /// Kept apart from `counters`, whose print is one of the model's lines.
    pub call_repeats: u64,
    /// The call of each of those asks, one entry an ask, in the order
    /// judged: what the second count is read from at the seed's end
    /// ([`LeadWorld::call_repeats_taken`]).
    repeat_calls: Vec<CallId>,
    /// Answers a step made, waiting to be sent.
    answers: Vec<AnswerOut>,
    /// Each server's stand-in main thread, of this life.
    stand_ins: Vec<StandIn>,
    /// The run streams' sessions, of every life, by id.
    run_sessions: BTreeMap<u64, Session>,
    next_run: u64,
    /// The owner of each record logged, by (group, index, term, record),
    /// until the plain fold reads it.
    owners: BTreeMap<(u32, u64, u64, u32), Owner>,
    /// `calls`: what is known of each run, by (call, server, term); the
    /// runs of each root call; the servers that answered a call's copy
    /// `no-leader`.
    run_facts: BTreeMap<(CallId, u32, u64), RunFacts>,
    root_runs: BTreeMap<CallId, u32>,
    no_leader_calls: BTreeMap<CallId, u32>,
    /// The writes runs made to the other group, by (session, link ask),
    /// with the run's key in `run_facts`, until each has its last answer.
    other_asks: BTreeMap<(u64, u64), (CallId, u32, u64)>,
    /// The term whose leader logged each call's take record; and the calls
    /// answered ok, by writer and partition, with that term, not yet
    /// counted.
    took: BTreeMap<CallId, u64>,
    ok_calls: BTreeMap<(Writer, u64), Vec<(CallId, u64)>>,
    pub order: Order,
    /// Scripts: per server, hand-ins held on their way down, and the
    /// stand-in's own takes held.
    hands_held: Vec<bool>,
    takes_held: Vec<bool>,
    /// Per group, the ticks at which its leader saw the commit index rise.
    commit_ticks: Vec<Vec<u32>>,
    /// Asks made (by session and link ask; a hand-in by its handler's
    /// session and first link) that met each judging event at least once,
    /// so the page's minima count asks made, not copies sent.
    ask_marks: BTreeSet<(u64, u64, u8)>,
}

/// The position of a copy: server by server, then group by group.
fn at(server: u32, group: u32) -> u32 {
    server * GROUPS + group
}

fn state_code(s: StateType) -> u8 {
    match s {
        StateType::StateFollower => 0,
        StateType::StateCandidate => 1,
        StateType::StateLeader => 2,
        StateType::StatePreCandidate => 3,
    }
}

fn code_of(n: i32) -> u64 {
    u64::from(n.unsigned_abs())
}

fn hash_entry(t: &mut Trace, e: &pb::Entry) {
    t.varint(e.get_term());
    t.varint(e.get_index());
    t.varint(code_of(e.get_type().0));
    t.bytes(e.data.as_deref().unwrap_or(&[]));
}

/// The hash of a Raft message's fields, in the order of `raft.proto`.
fn digest_raft(group: u32, m: &pb::Message) -> u64 {
    let mut t = Trace::new();
    t.u8(0);
    t.varint(u64::from(group));
    t.varint(code_of(m.get_type().0));
    t.varint(m.get_to());
    t.varint(m.get_from());
    t.varint(m.get_term());
    t.varint(m.get_log_term());
    t.varint(m.get_index());
    t.varint(len64(&m.entries));
    for e in &m.entries {
        hash_entry(&mut t, e);
    }
    t.varint(m.get_commit());
    t.u8(u8::from(m.get_reject()));
    t.varint(m.get_reject_hint());
    t.value()
}

fn hash_key(t: &mut Trace, k: &Key) {
    t.varint(u64::from(k.group));
    t.bytes(&k.partition);
    match &k.row {
        Some(r) => {
            t.u8(1);
            t.bytes(r);
        }
        None => t.u8(0),
    }
}

fn hash_val(t: &mut Trace, v: &Val) {
    match v {
        Val::Null => t.u8(1),
        Val::Undef => t.u8(2),
        Val::Bool(b) => t.u8(if *b { 4 } else { 3 }),
        Val::Int(i) => {
            t.u8(5);
            t.u64(u64::from_le_bytes(i64::from(*i).to_le_bytes()));
        }
        Val::Text(s) => {
            t.u8(7);
            t.bytes(s);
        }
        Val::Bytes(b) => {
            t.u8(10);
            t.bytes(b);
        }
        Val::Array(items) => {
            t.u8(9);
            t.varint(len64(items));
            for v in items {
                hash_val(t, v);
            }
        }
        Val::Obj(fs) => {
            t.u8(8);
            t.varint(len64(fs));
            for (k, v) in fs {
                t.bytes(k);
                hash_val(t, v);
            }
        }
    }
}

fn hash_version(t: &mut Trace, v: Option<Version>) {
    match v {
        Some(v) => {
            t.u8(1);
            t.varint(u64::from(v.epoch));
            t.varint(v.seq);
        }
        None => t.u8(0),
    }
}

/// The hash of an ask's fields.
#[must_use]
pub fn digest_ask(a: &Ask) -> u64 {
    let mut t = Trace::new();
    t.u8(1);
    for n in [u64::from(a.group), u64::from(a.origin), u64::from(a.reply), u64::from(a.relayed), a.session] {
        t.varint(n);
    }
    for n in [a.link_ask, u64::from(a.copy), a.stream, a.number, a.before, a.floor] {
        t.varint(n);
    }
    match a.writer {
        Writer::Session(s) => {
            t.u8(0);
            t.varint(s);
        }
        Writer::Run(s, r) => {
            t.u8(1);
            t.varint(s);
            t.varint(r);
        }
    }
    match a.inside {
        Some((s, l)) => {
            t.u8(1);
            t.varint(s);
            t.varint(l);
        }
        None => t.u8(0),
    }
    match &a.body {
        AskBody::Write(c) => hash_change(&mut t, c),
        AskBody::Call(c) => {
            t.u8(9);
            t.u8(c.method as u8);
            for k in [&c.path, &c.other] {
                match k {
                    Some(k) => {
                        t.u8(1);
                        hash_key(&mut t, k);
                    }
                    None => t.u8(0),
                }
            }
            t.varint(u64::from(c.pick));
        }
    }
    t.value()
}

fn hash_change(t: &mut Trace, c: &Change) {
    hash_key(t, &c.key);
    t.varint(len64(&c.path));
    for p in &c.path {
        t.bytes(p);
    }
    match &c.kind {
        ChangeKind::Set(v) => {
            t.u8(0);
            hash_val(t, v);
        }
        ChangeKind::Remove => t.u8(2),
    }
    match c.guard {
        Guard::None => t.u8(0),
        Guard::Version(v) => hash_version(t, Some(v)),
    }
}

/// The hash of an answer's fields.
#[must_use]
pub fn digest_answer(a: &Answer) -> u64 {
    let mut t = Trace::new();
    t.u8(2);
    for n in [u64::from(a.origin), a.session, a.link_ask, u64::from(a.copy), u64::from(a.code)] {
        t.varint(n);
    }
    hash_version(&mut t, a.version);
    hash_version(&mut t, a.current);
    t.u8(u8::from(a.skipped));
    t.varint(a.leader.map_or(0, |l| u64::from(l) + 1));
    match &a.result {
        Some(v) => {
            t.u8(1);
            hash_val(&mut t, v);
        }
        None => t.u8(0),
    }
    t.value()
}

fn new_node(server: u32, disk: &Disk, jitter: &Arc<Jitter>) -> RawNode<Disk> {
    let config = raft::Config {
        id: u64::from(server) + 1,
        election_tick: ELECTION_TICK,
        heartbeat_tick: HEARTBEAT_TICK,
        storage: disk.clone(),
        applied: 0,
        async_storage_writes: false,
        max_size_per_msg: MAX_SIZE_PER_MSG,
        max_committed_size_per_ready: 0,
        max_uncommitted_entries_size: 0,
        max_inflight_msgs: MAX_INFLIGHT_MSGS,
        max_inflight_bytes: 0,
        check_quorum: true,
        pre_vote: true,
        read_only_option: ReadOnlyOption::ReadOnlySafe,
        logger: None,
        rand: jitter.clone(),
        // Off, or a write a follower forwards would be appended without the
        // judge seeing it (the model's page, "The world").
        disable_proposal_forwarding: true,
        disable_conf_change_validation: false,
        step_down_on_removal: false,
    };
    RawNode::new(config).expect("the config is valid")
}

/// The session id of a client.
fn client_session(c: u32) -> u64 {
    (1 << 40) | u64::from(c)
}

/// The session id of one life of a server.
fn server_session(server: u32, life: u64) -> u64 {
    (2 << 40) | (u64::from(server) << 24) | life
}

/// The session id of a run stream.
fn run_stream(run: u64) -> u64 {
    (3 << 40) | run
}

/// Tests: whether a stream's id is a run's (`run_stream`).
#[must_use]
pub fn is_run_stream(id: u64) -> bool {
    id >> 40 == 3
}

/// The session a stand-in's handed-in writes are answered to, for one life
/// of a server.
fn hand_session(server: u32, life: u64) -> u64 {
    (4 << 40) | (u64::from(server) << 24) | life
}

/// Whether a last answer is definite: `ok`, `threw`, or a final refusal.
/// `unknown` and `skipped` are not, nor is an answer that asks the writer
/// to send again (`gap`, `retry`, `no-leader`, `moved`), nor `timeout`.
#[must_use]
pub fn definite(code: u8, skipped: bool) -> bool {
    !skipped && !matches!(code, TIMEOUT | UNKNOWN | GAP | RETRY | NO_LEADER | MOVED)
}

/// Whether number `n` of `stream` is a hole of its writer in a slot across
/// groups: a number that will never be in the log.
fn is_hole(
    clients: &[Client],
    sessions: &[ServerSession],
    retired: &[Session],
    runs: &BTreeMap<u64, Session>,
    stream: u64,
    sslot: u32,
    n: u64,
) -> bool {
    if let Some(s) = runs.get(&stream) {
        return s.is_hole(sslot, n);
    }
    let mut all = clients.iter().map(|c| &c.session).chain(sessions.iter().map(|s| &s.session)).chain(retired.iter());
    all.find(|s| s.id == stream).is_some_and(|s| s.is_hole(sslot, n))
}

/// Whether an answer is a call's: to a copy of a call, or to a write its
/// handler handed in, which goes to the stand-in's own session and so to
/// no writer's ask. Else it answers a plain write.
fn answers_call(
    clients: &[Client],
    sessions: &[ServerSession],
    retired: &[Session],
    runs: &BTreeMap<u64, Session>,
    a: &Answer,
) -> bool {
    let mut all = clients.iter().map(|c| &c.session).chain(sessions.iter().map(|s| &s.session)).chain(retired.iter());
    let s = runs.get(&a.session).or_else(|| all.find(|s| s.id == a.session));
    s.and_then(|s| s.asks.get(ix64(a.link_ask))).is_none_or(|x| x.body.is_call())
}

/// The newest entry of a copy's log past its applied index that holds a
/// record; the applied index if none does.
fn last_record(disk: &Disk, applied: u64) -> u64 {
    let ms = disk.0.borrow();
    let mut i = ms.last_index().expect("the disk reads");
    while i > applied {
        let e = ms.entries(i, i + 1, u64::MAX).expect("the disk reads");
        if e[0].data.as_deref().is_some_and(|d| !d.is_empty()) {
            return i;
        }
        i -= 1;
    }
    applied
}

/// The `gain` monitor: a copy's log-end view against the plain fold of its
/// applied state and its log past it.
#[allow(clippy::too_many_arguments)]
fn gain_check<P: Path>(
    watch: &mut Watch,
    plain: &Plain,
    path: &P,
    server: u32,
    group: u32,
    applied: u64,
    tail: &[LogEntry],
    event: &str,
) {
    let mut got = Vec::new();
    path.log_end(&mut |i| got.push(i));
    let mut want = Vec::new();
    plain.end_view(group, applied, tail, &mut |i| want.push(i));
    watch.gain(server, group, event, &got, &want);
}

impl<P: Path + Plantable> LeadWorld<P> {
    /// An empty world. `reset` fills it.
    #[must_use]
    pub fn new(cfg: Config, opt: StreamOption) -> LeadWorld<P> {
        let mut raft = Vec::new();
        for _ in 0..GROUPS {
            raft.push(RaftMonitor::default());
        }
        LeadWorld {
            cfg,
            opt,
            plant: Plant::None,
            seed: 0,
            copies: Vec::new(),
            clients: Vec::new(),
            sessions: Vec::new(),
            retired: Vec::new(),
            lives: Vec::new(),
            relays: Vec::new(),
            plain: Plain::new(GROUPS, P::BYTES),
            raft,
            watch: Watch::new(GROUPS),
            currents: BTreeMap::new(),
            skew: Vec::new(),
            rng: Rng::new(0),
            healing: false,
            next_aim: 0,
            cut_at: 0,
            cut_group: 0,
            cut_len: 0,
            cut_done: false,
            record: false,
            notes: Vec::new(),
            drop_answers: Vec::new(),
            gone_tally: PathTally::default(),
            counters: Counters::default(),
            call_repeats: 0,
            repeat_calls: Vec::new(),
            answers: Vec::new(),
            stand_ins: Vec::new(),
            run_sessions: BTreeMap::new(),
            next_run: 0,
            owners: BTreeMap::new(),
            run_facts: BTreeMap::new(),
            root_runs: BTreeMap::new(),
            no_leader_calls: BTreeMap::new(),
            other_asks: BTreeMap::new(),
            took: BTreeMap::new(),
            ok_calls: BTreeMap::new(),
            order: Order::new(opt != StreamOption::CONTROL),
            hands_held: Vec::new(),
            takes_held: Vec::new(),
            commit_ticks: Vec::new(),
            ask_marks: BTreeSet::new(),
        }
    }

    /// Switches a planted mistake on, from the next seed on.
    pub fn set_plant(&mut self, p: Plant) {
        self.plant = p;
    }

    /// The planted mistake switched on.
    #[must_use]
    pub fn plant(&self) -> Plant {
        self.plant
    }

    /// The second count of the kernel's record (models/leader-path, the
    /// frame's (m)): of the call asks judged a repeat in this seed
    /// (`call_repeats`), those whose call a leader took. "Took" is read at
    /// its widest: some leading copy's judge, on any server, in any term,
    /// before the repeat or after it, gave a copy of the call the verdict
    /// `Call` and logged its take record, or logged its end record, whether
    /// or not that record committed. So it is read at the seed's end, when
    /// every take of the seed is known: `took` holds each until the reset.
    #[must_use]
    pub fn call_repeats_taken(&self) -> u64 {
        self.repeat_calls.iter().map(|id| u64::from(self.took.contains_key(id))).sum()
    }

    /// The configuration the world runs.
    #[must_use]
    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// The table dial as this world runs it: on only if the configuration
    /// says so and the path builds the table. The plain model and each
    /// copy's path are given this, at every start and restart.
    #[must_use]
    pub fn call_table(&self) -> bool {
        self.cfg.call_table && P::CALL_TABLE
    }

    /// The server that leads a group now, by its copy's own word.
    #[must_use]
    pub fn leader_of(&self, group: u32) -> Option<u32> {
        (0..SERVERS).find(|s| self.copies[ix(at(*s, group))].lt.is_some())
    }

    /// Whether a server's copy of a group leads, by its own word. Two can,
    /// for a while: a deposed leader that has not yet stepped down.
    #[must_use]
    pub fn leads(&self, server: u32, group: u32) -> bool {
        self.copies[ix(at(server, group))].lt.is_some()
    }

    /// The clients, for the tests and the monitors.
    #[must_use]
    pub fn clients(&self) -> &[Client] {
        &self.clients
    }

    /// A client's session, for scripts.
    pub fn client_session(&mut self, c: u32) -> &mut Session {
        &mut self.clients[ix(c)].session
    }

    /// A server's own session of this life, for scripts: server code's
    /// writes.
    pub fn server_session(&mut self, s: u32) -> &mut Session {
        &mut self.sessions[ix(s)].session
    }

    /// What each monitor compared in this seed.
    #[must_use]
    pub fn seen(&self) -> Seen {
        Seen { order: self.order.seen, ..self.watch.seen }
    }

    /// What every path counted in this seed, those a restart replaced too.
    #[must_use]
    pub fn tally(&self) -> PathTally {
        let mut t = self.gone_tally;
        for c in &self.copies {
            t.add(&c.path.tally());
        }
        t
    }

    /// Scripts: note each judgement from now on.
    pub fn record(&mut self, on: bool) {
        self.record = on;
    }

    /// Scripts: the judgements noted.
    #[must_use]
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// Scripts: the answers dropped proposals gave, as noted.
    #[must_use]
    pub fn drop_answers(&self) -> &[AnswerOut] {
        &self.drop_answers
    }

    /// Scripts: hold a copy's applies past index `limit` (`u64::MAX` for
    /// no hold).
    pub fn hold_applies(&mut self, server: u32, group: u32, limit: u64) {
        self.copies[ix(at(server, group))].limit = limit;
    }

    /// Scripts: a copy's applied index, and its log's last index.
    #[must_use]
    pub fn applied_of(&self, server: u32, group: u32) -> u64 {
        self.copies[ix(at(server, group))].path.applied()
    }

    #[must_use]
    pub fn last_of(&self, server: u32, group: u32) -> u64 {
        self.copies[ix(at(server, group))].disk.last()
    }

    /// Tests: a copy's log as its disk holds it, every entry from the
    /// first.
    #[must_use]
    pub fn log_of(&self, server: u32, group: u32) -> Vec<LogEntry> {
        self.copies[ix(at(server, group))].disk.entries_from(1)
    }

    /// Scripts: a copy's log-end view, as its path gives it.
    #[must_use]
    pub fn log_end_of(&self, server: u32, group: u32) -> Vec<EndItem> {
        let mut v = Vec::new();
        self.copies[ix(at(server, group))].path.log_end(&mut |i| v.push(i));
        v
    }

    /// Scripts: a copy's commit index, if it is up.
    #[must_use]
    pub fn commit_of(&self, server: u32, group: u32) -> Option<u64> {
        let c = &self.copies[ix(at(server, group))];
        c.node.as_ref().map(|n| n.basic_status().hard_state.get_commit())
    }

    /// Scripts: start a leader transfer of a group to `to`, at the copy that
    /// leads it.
    pub fn transfer(&mut self, group: u32, to: u32) {
        let l = self.leader_of(group).expect("a leader to transfer from");
        let node = self.copies[ix(at(l, group))].node.as_mut().expect("the leader is up");
        node.transfer_leader(u64::from(to) + 1);
    }

    /// Scripts: read a row at a server's copy as of its last take; the
    /// `reads` monitor checks it.
    pub fn read_now(&mut self, server: u32, key: &Key) -> Option<(Version, Vec<u8>)> {
        self.read_checked(server, key)
    }

    /// Scripts: hold a server's hand-ins on their way down, or let them go.
    pub fn hold_hands(&mut self, server: u32, on: bool) {
        self.hands_held[ix(server)] = on;
    }

    /// Scripts: hold the stand-in's own takes; a script takes with
    /// `take_now`.
    pub fn hold_takes(&mut self, server: u32, on: bool) {
        self.takes_held[ix(server)] = on;
    }

    /// Scripts: the hand-ins on their way down at a server, and the runs
    /// live there.
    #[must_use]
    pub fn in_transit(&self, server: u32) -> u32 {
        len32(&self.stand_ins[ix(server)].transit)
    }

    #[must_use]
    pub fn runs_at(&self, server: u32) -> u32 {
        len32(&self.stand_ins[ix(server)].runs)
    }

    /// The ticks at which a group's leader saw its commit index rise.
    #[must_use]
    pub fn commit_ticks(&self, group: u32) -> &[u32] {
        &self.commit_ticks[ix(group)]
    }

    /// Scripts: the applied index at a copy's last take.
    #[must_use]
    pub fn taken_of(&self, server: u32, group: u32) -> u64 {
        self.copies[ix(at(server, group))].path.taken()
    }

    /// Scripts: the session a server's handed-in writes are answered to.
    #[must_use]
    pub fn hand_session_of(&self, server: u32) -> u64 {
        self.stand_ins[ix(server)].hand_session
    }

    /// A session by its id, for scripts.
    #[must_use]
    pub fn session(&self, id: u64) -> Option<&Session> {
        self.session_by(id)
    }

    /// The end-of-seed heal starts: clients and server code make no new
    /// asks; they only send again what they have.
    pub fn start_heal(&mut self, out_trace: &mut Trace) {
        self.healing = true;
        out_trace.u8(T_HEAL);
    }

    fn session_mut(&mut self, server: u32) -> &mut ServerSession {
        &mut self.sessions[ix(server)]
    }

    /// Handles what a copy has ready, as etcd's own loop does: save, then
    /// send, then apply, until nothing is left. A change of leadership is
    /// handled before the answers of the entries the same `Ready` commits
    /// (E6).
    fn drain(&mut self, server: u32, group: u32, out: &mut Out<'_, Msg>) {
        let LeadWorld {
            copies,
            raft,
            plain,
            rng,
            cfg,
            counters,
            answers,
            watch,
            clients,
            sessions,
            retired,
            currents,
            notes,
            run_sessions,
            owners,
            run_facts,
            order,
            commit_ticks,
            ok_calls,
            ..
        } = self;
        let c = &mut copies[ix(at(server, group))];
        let monitor = &mut raft[ix(group)];
        let hole = |stream: u64, slot: u32, n: u64| {
            is_hole(clients, sessions, retired, run_sessions, stream, group * SLOTS + slot, n)
        };
        let Some(node) = c.node.as_mut() else { return };
        while node.has_ready() {
            let mut rd = node.ready();
            let st = node.basic_status();
            let term = st.hard_state.get_term();
            let leads = st.soft_state.raft_state == StateType::StateLeader;
            if let Some(ss) = rd.soft_state {
                out.trace.u8(T_SOFT);
                out.trace.varint(ss.lead);
                out.trace.u8(state_code(ss.raft_state));
                if ss.raft_state == StateType::StateLeader {
                    monitor.leads(group, term, u64::from(server) + 1);
                }
            }
            // E9: the role or the term moved away from LT.
            if c.lt.is_some() && (!leads || c.lt != Some(term)) {
                out.trace.u8(T_LOST);
                c.lt = None;
                c.proposed = None;
                counters.losses += 1;
                let mut got = Vec::new();
                c.path.lost(&mut got);
                let want = plain.lost(group, server);
                watch.all_unknown(server, group, "a loss", &got);
                watch.answers(server, group, "a loss", &got, &want);
                check_call_answers(watch, run_facts, server, None, 0, &got);
                answers.extend(got);
                c.step_recs = 0;
                c.step_guards.clear();
                c.step_notes.clear();
                for (_, o) in c.step_owners.drain(..) {
                    if let Owned::Take(sv, t) | Owned::Hand(sv, t) = o.what {
                        if let Some(f) = run_facts.get_mut(&(o.ask, sv, t)) {
                            f.pending -= 1;
                        }
                    }
                }
                currents.retain(|_, p| !(p.server == server && p.group == group));
            }
            // E8: before any judgement, the path folds the tail it holds.
            if leads && c.lt.is_none() {
                let a = c.path.applied();
                let tail = c.disk.entries_from(a + 1);
                out.trace.u8(T_GAIN);
                out.trace.varint(term);
                out.trace.varint(len64(&tail));
                counters.gains += 1;
                if tail.iter().any(|e| !e.data.is_empty()) {
                    counters.gains_folded += 1;
                }
                if c.cut_own {
                    counters.regains += 1;
                    c.cut_own = false;
                }
                c.path.gained(term, &tail);
                gain_check(watch, plain, &c.path, server, group, a, &tail, "a gain");
                c.lt = Some(term);
                c.led = term;
            }
            if !is_empty_hard_state(rd.hard_state.as_ref()) {
                let hs = rd.hard_state.clone().unwrap_or_default();
                out.trace.u8(T_HARD);
                out.trace.varint(hs.get_term());
                out.trace.varint(hs.get_vote());
                out.trace.varint(hs.get_commit());
                c.disk.0.borrow_mut().set_hard_state(Some(hs)).expect("the hard state is saved");
            }
            assert!(is_empty_snap(rd.snapshot.as_ref()), "this world takes no snapshot");
            if !rd.entries.is_empty() {
                out.trace.u8(T_ENTRIES);
                out.trace.varint(len64(&rd.entries));
                for e in &rd.entries {
                    hash_entry(out.trace, e);
                }
                // E10: an append at or below the last index cuts the tail.
                let first = rd.entries[0].get_index();
                if first <= c.disk.last() {
                    out.trace.u8(T_CUT);
                    out.trace.varint(first);
                    counters.cuts += 1;
                    let t = c.disk.0.borrow().term(first).unwrap_or(0);
                    if c.led != 0 && t == c.led {
                        counters.cuts_own += 1;
                        c.cut_own = true;
                    }
                    c.path.cut(first);
                }
                c.disk.0.borrow_mut().append(&rd.entries).expect("the entries are saved");
                // E5: the step's own batch, now in the log.
                if let Some(b) = c.proposed.as_ref() {
                    if let Some(e) = rd.entries.iter().find(|e| e.data.as_deref() == Some(b.as_slice())) {
                        let (i, t) = (e.get_index(), e.get_term());
                        c.path.appended(i, t);
                        plain.appended(group, server, i);
                        for (rec, g) in c.step_guards.drain(..) {
                            watch.note_guard(group, i, t, rec, g);
                        }
                        for (rec, o) in c.step_owners.drain(..) {
                            owners.insert((group, i, t, rec), o);
                            if let Owned::Take(sv, term) | Owned::Hand(sv, term) = o.what {
                                let f = run_facts.entry((o.ask, sv, term)).or_default();
                                f.pending -= 1;
                                f.logged.push(i);
                            }
                        }
                        for p in currents.values_mut() {
                            if p.server == server && p.group == group && p.index.is_none() {
                                p.index = Some(i);
                            }
                        }
                        for n in c.step_notes.drain(..) {
                            notes[ix(n)].index = Some(i);
                        }
                        c.proposed = None;
                    }
                }
            }
            for m in core::mem::take(&mut rd.messages) {
                let to = m.get_to();
                assert!((1..=u64::from(SERVERS)).contains(&to), "a message to {to}, which is no server");
                let to = u32::try_from(to - 1).expect("a server number");
                let digest = digest_raft(group, &m);
                out.send(server, to, digest, Msg::Raft { group, m: Box::new(m) });
            }
            if !rd.committed_entries.is_empty() {
                let first = rd.committed_entries[0].get_index();
                out.trace.u8(T_COMMIT);
                out.trace.varint(first);
                out.trace.varint(len64(&rd.committed_entries));
                for e in &rd.committed_entries {
                    assert!(e.get_type() == pb::EntryNormal, "this world proposes no membership change");
                }
                let steps = if cfg.apply_lag_max > 0 {
                    cfg.apply_lag_min + rng.below(cfg.apply_lag_max - cfg.apply_lag_min + 1)
                } else {
                    0
                };
                for e in &rd.committed_entries {
                    c.held.push_back((owned(e), steps));
                }
            }
            // E6: answers waiting on entries at or below the commit index.
            let commit = st.hard_state.get_commit();
            if c.lt.is_some() && commit > c.seen_commit {
                commit_ticks[ix(group)].push(out.now);
            }
            c.seen_commit = commit;
            let mut got = Vec::new();
            c.path.committed(commit, &mut got);
            let want = plain.committed(group, server, commit);
            watch.answers(server, group, "a commit", &got, &want);
            check_call_answers(watch, run_facts, server, c.lt, commit, &got);
            answers.extend(got);
            let now = out.now;
            let mut ctx = Applying { monitor, plain, watch, counters, hole: &hole, owners, order, ok_calls, now };
            apply_held(&mut c.held, &mut c.path, c.limit, server, group, &mut ctx, out.trace);
            node.advance(rd);
        }
        self.flush_answers(server, out);
    }

    /// Sends the answers a step made. A conflict's `current` is noted for
    /// the `current` monitor as it leaves.
    fn flush_answers(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let answers = core::mem::take(&mut self.answers);
        for a in &answers {
            out.trace.u8(T_ANSWER);
            out.trace.varint(u64::from(a.to));
            out.trace.u64(digest_answer(&a.answer));
            let x = &a.answer;
            if let Some(p) = self.currents.remove(&(x.origin, x.session, x.link_ask, x.copy)) {
                if let (CONFLICT, Some(index), Some(got)) = (x.code, p.index, x.current) {
                    let c = CurrentCheck { group: p.group, key: p.key, index, records: p.records, got };
                    self.watch.note_current(c);
                    self.run_currents(p.group);
                }
            }
        }
        for a in answers {
            if a.to == server {
                // Only this server's own session asks its own kernel.
                self.pass_to_origin(server, a.answer, out);
            } else {
                let d = digest_answer(&a.answer);
                out.send(server, a.to, d, Msg::Answer(a.answer));
            }
        }
    }

    /// The `current` checks the plain fold can make now.
    fn run_currents(&mut self, group: u32) {
        for chk in self.watch.currents_due(group, self.plain.applied(group)) {
            let v = self.plain.version_at(chk.group, &chk.key, chk.index, chk.records);
            self.watch.current(&chk, v);
        }
    }

    /// An answer goes on to the session that asked: this server's own, or
    /// over the network.
    fn pass_to_origin(&mut self, server: u32, a: Answer, out: &mut Out<'_, Msg>) {
        if a.origin == server {
            let now = out.now;
            let si = &mut self.stand_ins[ix(server)];
            if a.session == si.hand_session {
                // A handed-in write's answer: the stand-in sees it at its
                // next take.
                si.inbox.push((a.link_ask, a.code));
            } else if let Some(r) = self.run_sessions.get_mut(&a.session) {
                r.on_answer(&a, now);
            } else {
                self.session_mut(server).session.on_answer(&a, now);
            }
        } else {
            let d = digest_answer(&a);
            out.send(server, a.origin, d, Msg::Answer(a));
        }
    }

    /// An answer came over the network to a server: for an ask it relayed,
    /// or for its own session's ask to another server.
    fn answer_at(&mut self, server: u32, mut a: Answer, out: &mut Out<'_, Msg>) {
        let relays = &mut self.relays[ix(server)];
        let Some(i) = relays.iter().position(|r| {
            r.origin == a.origin && r.session == a.session && r.link_ask == a.link_ask && r.copy == a.copy
        }) else {
            if a.origin == server {
                self.pass_to_origin(server, a, out);
            } else {
                // Its relay entry ended: the origin was told `unknown`.
                out.trace.u8(T_RELAY_LATE);
            }
            return;
        };
        let r = relays.remove(i);
        if a.leader.is_none() && a.code != MOVED && a.code != NO_LEADER {
            a.leader = Some(r.leader);
        }
        // Counted (decision E9, recorded): a call's `ok` passed back by a
        // relay.
        if r.call && a.code == DONE && !a.skipped {
            self.counters.relayed_calls_ok += 1;
        }
        self.pass_to_origin(server, a, out);
    }

    /// E4 at a copy that leads: the path judges one ask, and the plain model
    /// judges it from the copy's own log, in lockstep.
    fn judge_one(&mut self, server: u32, group: u32, ask: &Ask, out: &mut Out<'_, Msg>) {
        let LeadWorld {
            copies,
            plain,
            watch,
            counters,
            call_repeats,
            repeat_calls,
            answers,
            currents,
            notes,
            record,
            run_facts,
            no_leader_calls,
            took,
            ask_marks,
            ..
        } = self;
        let c = &mut copies[ix(at(server, group))];
        let commit = c.node.as_ref().expect("the copy is up").basic_status().hard_state.get_commit();
        let k = plain.base(group, commit);
        let tail = c.disk.entries_from(k + 1);
        let mut got = Vec::new();
        let t0 = c.path.tally();
        let j = c.path.judge(ask, &mut got);
        mark_ask(ask_marks, (ask.session, ask.link_ask), &t0, &c.path.tally());
        let (want_j, want) = plain.judge(group, server, ask, &tail, commit);
        counters.judged += 1;
        if ask.body.is_call() && matches!(j.verdict, Verdict::Repeat | Verdict::Waits) {
            *call_repeats += 1;
            repeat_calls.push((ask.session, ask.link_ask));
        }
        hash_verdict(out.trace, j.verdict);
        watch.judge(server, group, (ask.origin, ask.link_ask, ask.copy, ask.number), j, want_j);
        // The log end this ask was judged on has committed when this step
        // has logged no record yet and the copy's newest entry with a record
        // is at or below its commit index.
        let rec = c.step_recs;
        let needs = !j.logged() && got.iter().any(|a| a.answer.code != GAP && a.answer.code != RETRY);
        let settled = needs && rec == 0 && last_record(&c.disk, c.path.applied()) <= commit;
        watch.at_once(server, group, j, &got, settled);
        watch.answers(server, group, "a judgement", &got, &want);
        check_call_answers(watch, run_facts, server, c.lt, commit, &got);
        let id = (ask.session, ask.link_ask);
        if j.logged() {
            c.step_recs += 1;
            let what = if j.verdict == Verdict::Call {
                let term = c.lt.expect("a copy that judges leads");
                run_facts.entry((id, server, term)).or_default().pending += 1;
                took.insert(id, term);
                Owned::Take(server, term)
            } else {
                Owned::Write
            };
            let part = ask.body.key().map_or(0, part_digest);
            let o = Owner { ask: id, what, counts: what == Owned::Write, writer: ask.writer, part };
            c.step_owners.push((rec, o));
        }
        if j.verdict == Verdict::Call {
            // Counted: a call copy answered `no-leader`, then taken by another
            // server.
            if no_leader_calls.remove(&id).is_some_and(|s| s != server) {
                counters.no_leader_then_taken += 1;
            }
        }
        if let AskBody::Write(ch) = &ask.body {
            // I1 reads every guarded write that passed its guard: taken, or
            // a remove of nothing.
            if let (true, Verdict::Taken(_) | Verdict::Nothing(_), Guard::Version(g)) =
                (j.logged(), j.verdict, ch.guard)
            {
                c.step_guards.push((rec, g));
            }
            if let Verdict::Conflict(_) = j.verdict {
                let (index, records) = if j.logged() || rec > 0 {
                    (None, rec)
                } else {
                    (Some(last_record(&c.disk, c.path.applied()) + 1), 0)
                };
                let at = CurrentAt { server, group, key: ch.key.clone(), index, records };
                currents.insert((ask.origin, ask.session, ask.link_ask, ask.copy), at);
            }
        }
        if *record {
            if j.logged() {
                c.step_notes.push(len32(notes));
            }
            notes.push(Note {
                server,
                group,
                session: ask.session,
                link_ask: ask.link_ask,
                copy: ask.copy,
                verdict: j.verdict,
                index: None,
            });
        }
        answers.extend(got);
    }

    /// E3 at a copy: a handler's hand-in comes down. The path judges each
    /// write (or drops them all), and the plain model does too, in lockstep.
    fn hand_one(&mut self, server: u32, group: u32, t: &Transit, out: &mut Out<'_, Msg>) {
        let LeadWorld { copies, plain, watch, counters, answers, run_facts, notes, record, took, ask_marks, .. } = self;
        let c = &mut copies[ix(at(server, group))];
        let h = &t.hand;
        let commit = c.node.as_ref().expect("the copy is up").basic_status().hard_state.get_commit();
        let k = plain.base(group, commit);
        let tail = c.disk.entries_from(k + 1);
        let leads = c.lt.is_some();
        let mut got = Vec::new();
        let t0 = c.path.tally();
        let js = c.path.hand_in(h, &mut got);
        if let Some((link, _)) = h.changes.first() {
            mark_ask(ask_marks, (h.session, *link), &t0, &c.path.tally());
        }
        let (want_js, want) = plain.hand_in(group, server, leads, h, &tail, commit);
        out.trace.u8(T_HAND);
        let facts = run_facts.entry((h.call, server, t.term)).or_default();
        facts.judged += len32(&h.changes);
        for (n, ((link, ch), (j, w))) in h.changes.iter().zip(js.iter().zip(want_js.iter())).enumerate() {
            counters.hands += 1;
            hash_verdict(out.trace, j.verdict);
            watch.judge(server, group, (server, *link, 0, 0), *j, *w);
            let mine: Vec<AnswerOut> =
                got.iter().filter(|a| a.answer.session == h.session && a.answer.link_ask == *link).cloned().collect();
            let rec = c.step_recs;
            let settled = !j.logged() && rec == 0 && last_record(&c.disk, c.path.applied()) <= commit;
            if j.verdict != Verdict::Dropped {
                watch.at_once(server, group, *j, &mine, settled);
            }
            if j.logged() {
                c.step_recs += 1;
                facts.pending += 1;
                let counts = ch.key.group == group && ch.key.partition == t.part;
                let what = Owned::Hand(server, t.term);
                // The call's writer and partition, for the count of calls
                // answered ok and then passed by a later ask.
                let part = part_digest(&Key { group, partition: t.part.clone(), row: None });
                let o = Owner { ask: h.call, what, counts, writer: t.writer, part };
                c.step_owners.push((rec, o));
                if let (Verdict::Taken(_) | Verdict::Nothing(_), Guard::Version(g)) = (j.verdict, ch.guard) {
                    c.step_guards.push((rec, g));
                }
            }
            if *record {
                if j.logged() {
                    c.step_notes.push(len32(notes));
                }
                let _ = n;
                notes.push(Note {
                    server,
                    group,
                    session: h.session,
                    link_ask: *link,
                    copy: 0,
                    verdict: j.verdict,
                    index: None,
                });
            }
        }
        // K-b: the run's end put its call's end record in the open batch,
        // after its writes.
        let n = h.changes.len();
        let (end, want_end) = (js.get(n).copied(), want_js.get(n).copied());
        watch.judge_end(server, group, h.call, end, want_end);
        if let Some(j) = end.filter(Judged::logged) {
            hash_verdict(out.trace, j.verdict);
            let rec = c.step_recs;
            c.step_recs += 1;
            facts.pending += 1;
            took.insert(h.call, t.term);
            let part = part_digest(&Key { group, partition: t.part.clone(), row: None });
            let o = Owner { ask: h.call, what: Owned::Take(server, t.term), counts: false, writer: t.writer, part };
            c.step_owners.push((rec, o));
        }
        assert_eq!(js.len(), want_js.len(), "the path and the plain model judged a hand-in's writes alike in number");
        watch.answers(server, group, "a hand-in", &got, &want);
        check_call_answers(watch, run_facts, server, c.lt, commit, &got);
        answers.extend(got);
    }

    /// Clears what the monitors follow of a copy's open batch.
    fn clear_step(&mut self, server: u32, group: u32) {
        let c = &mut self.copies[ix(at(server, group))];
        c.step_recs = 0;
        c.step_guards.clear();
        c.step_notes.clear();
        for (_, o) in c.step_owners.drain(..) {
            if let Owned::Take(sv, t) | Owned::Hand(sv, t) = o.what {
                if let Some(f) = self.run_facts.get_mut(&(o.ask, sv, t)) {
                    f.pending -= 1;
                }
            }
        }
    }

    /// One step of a copy's kernel: apply what is due, judge the asks that
    /// came, append one batch.
    fn step(&mut self, server: u32, group: u32, out: &mut Out<'_, Msg>) {
        let now = out.now;
        {
            let LeadWorld {
                copies,
                raft,
                plain,
                counters,
                watch,
                clients,
                sessions,
                retired,
                run_sessions,
                owners,
                order,
                ok_calls,
                ..
            } = self;
            let c = &mut copies[ix(at(server, group))];
            if c.node.is_none() {
                return;
            }
            for h in &mut c.held {
                h.1 = h.1.saturating_sub(1);
            }
            let hole = |stream: u64, slot: u32, n: u64| {
                is_hole(clients, sessions, retired, run_sessions, stream, group * SLOTS + slot, n)
            };
            let mut ctx = Applying {
                monitor: &mut raft[ix(group)],
                plain,
                watch,
                counters,
                hole: &hole,
                owners,
                order,
                ok_calls,
                now: out.now,
            };
            apply_held(&mut c.held, &mut c.path, c.limit, server, group, &mut ctx, out.trace);
        }
        let inbox = core::mem::take(&mut self.copies[ix(at(server, group))].inbox);
        for item in inbox {
            out.event();
            let ask = match item {
                Item::Hand(t) => {
                    self.hand_one(server, group, &t, out);
                    continue;
                }
                Item::Ask(a) => a,
            };
            out.trace.u8(T_ASK);
            out.trace.u64(digest_ask(&ask));
            self.counters.arrived += 1;
            let c = &mut self.copies[ix(at(server, group))];
            if c.lt.is_some() {
                self.judge_one(server, group, &ask, out);
                continue;
            }
            let node = c.node.as_ref().expect("the copy is up");
            let lead = node.basic_status().soft_state.lead;
            let known =
                (lead != 0 && lead != u64::from(server) + 1).then(|| u32::try_from(lead - 1).expect("a server"));
            match known {
                // @rule client-sessions.14: a relay passes each copy on once.
                Some(l) if !ask.relayed => {
                    out.trace.u8(T_RELAY);
                    out.trace.varint(u64::from(l));
                    self.counters.relayed += 1;
                    // Decision E9: a relay waits `relay_ticks` for a write's
                    // answer, and for a call's the configuration's call
                    // timeout (60 to 80 ticks; 6 to 10 in `links`), drawn
                    // from the same range as a client's, by the seed and the
                    // copy, with no draw from the world's stream. The relay
                    // knows only the copy it holds, so it counts from that
                    // copy; the client counts a call's deadline from when it
                    // was made (decision E15). Read as the longest
                    // (80), the relay's answer never reached a caller still
                    // waiting, so its clause did nothing for calls and s17
                    // could not be seen.
                    let call = ask.body.is_call();
                    let wait = if call {
                        let (min, span) = (self.cfg.call_timeout_min, self.cfg.call_timeout_span);
                        let d = mix(self.seed
                            ^ 0x7e1a_9000
                            ^ (ask.session << 8)
                            ^ (ask.link_ask << 32)
                            ^ u64::from(ask.copy));
                        min + u32::try_from(d % u64::from(span.max(1))).expect("below the span")
                    } else {
                        self.cfg.relay_ticks
                    };
                    self.relays[ix(server)].push(Relay {
                        origin: ask.origin,
                        session: ask.session,
                        link_ask: ask.link_ask,
                        copy: ask.copy,
                        leader: l,
                        deadline: now.saturating_add(wait),
                        call,
                    });
                    let fwd = Ask { reply: server, relayed: true, ..ask };
                    out.send(server, l, digest_ask(&fwd), Msg::Asks(vec![fwd]));
                }
                // @rule route-forward.1: a relayed copy is never passed on
                // again; it is refused at once with a redirect, `moved`, to
                // the leader this copy knows.
                Some(l) => {
                    self.counters.moved += 1;
                    let a = refusal(&ask, MOVED, Some(l));
                    self.answers.push(AnswerOut { to: ask.reply, answer: a });
                }
                // @rule route-forward.1: no leader known: refused at once.
                None => {
                    self.counters.no_leader += 1;
                    if ask.body.is_call() {
                        self.no_leader_calls.insert((ask.session, ask.link_ask), server);
                    }
                    let a = refusal(&ask, NO_LEADER, None);
                    self.answers.push(AnswerOut { to: ask.reply, answer: a });
                }
            }
        }
        self.flush_answers(server, out);
        let c = &mut self.copies[ix(at(server, group))];
        let Some(term) = c.lt else {
            self.clear_step(server, group);
            return;
        };
        // writer-time.2 stands in as one clock per server, ahead of the tick.
        let clock = u64::from(now + self.skew[ix(server)]);
        let b = c.path.batch(clock);
        let want = self.plain.batch(group, server, term, clock);
        self.watch.append(server, group, b.as_deref(), want.as_deref());
        let Some(batch) = b else {
            self.clear_step(server, group);
            return;
        };
        let node = c.node.as_mut().expect("the copy is up");
        out.trace.u8(T_PROPOSE);
        out.trace.varint(u64::from(server));
        out.trace.varint(u64::from(group));
        out.trace.bytes(&batch);
        out.event();
        c.proposed = Some(batch.clone());
        match node.propose(Some(batch)) {
            Ok(()) => {}
            Err(Error::ProposalDropped) => {
                // E5: Raft dropped it (a leader transfer, say).
                // @rule writer-judging.11: the batch's plain writes are refused
                // with the transfer's target, which Raft names by its id
                // (the server plus one; 0 for none); its calls answer
                // `unknown`; the log end is built again.
                let t = node.basic_status().lead_transferee;
                let target = (t != 0).then(|| u32::try_from(t - 1).expect("a server"));
                out.trace.u8(T_DROPPED);
                c.proposed = None;
                self.counters.dropped += 1;
                let a = c.path.applied();
                let tail = c.disk.entries_from(a + 1);
                let mut got = Vec::new();
                c.path.dropped(target, &tail, &mut got);
                let want = self.plain.dropped(group, server, target);
                let (cl, ss, re, rs) = (&self.clients, &self.sessions, &self.retired, &self.run_sessions);
                let call = |o: &AnswerOut| answers_call(cl, ss, re, rs, &o.answer);
                self.watch.dropped_answers(server, group, target, &got, &call);
                self.watch.answers(server, group, "a dropped proposal", &got, &want);
                if self.record {
                    self.drop_answers.extend(got.iter().cloned());
                }
                gain_check(&mut self.watch, &self.plain, &c.path, server, group, a, &tail, "a dropped proposal");
                self.answers.extend(got);
                self.currents.retain(|_, p| !(p.server == server && p.group == group && p.index.is_none()));
            }
            Err(e) => panic!("a proposal failed: {e:?}"),
        }
        self.drain(server, group, out);
        // Raft took the batch, so it is in the log now (and its parts tied
        // to its entry), or this copy just lost its leadership.
        assert!(
            self.copies[ix(at(server, group))].proposed.is_none(),
            "server {server} group {group}: a batch Raft took did not show in the log"
        );
        self.clear_step(server, group);
    }

    /// Relay entries whose forward got no answer in time.
    fn expire_relays(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let now = out.now;
        let all = core::mem::take(&mut self.relays[ix(server)]);
        let (gone, kept): (Vec<Relay>, Vec<Relay>) = all.into_iter().partition(|r| r.deadline <= now);
        self.relays[ix(server)] = kept;
        for r in gone {
            // @rule route-forward.3 (written as a new clause of
            // `route-forward.1` before the ledger held it): a relay whose
            // forward gets no answer in time answers `unknown`, since it
            // cannot know whether the leader took the copy. (Planted mistake
            // s17: it answers `retry`, so a call a leader took is sent again.)
            self.counters.relay_unknown += 1;
            self.ask_marks.insert((r.session, r.link_ask, A_RELAY_UNKNOWN));
            let a = Answer {
                origin: r.origin,
                session: r.session,
                link_ask: r.link_ask,
                copy: r.copy,
                code: if self.plant == Plant::S17 { RETRY } else { UNKNOWN },
                version: None,
                current: None,
                skipped: false,
                leader: Some(r.leader),
                result: None,
            };
            out.trace.u8(T_ANSWER);
            out.trace.varint(u64::from(r.origin));
            out.trace.u64(digest_answer(&a));
            self.pass_to_origin(server, a, out);
        }
    }

    /// Sends what a session wants sent: to its own server's kernel at once,
    /// to any other server over the network, one frame per server.
    fn send_asks(&mut self, from: u32, sends: Vec<(u32, Ask)>, out: &mut Out<'_, Msg>) {
        let mut frames: BTreeMap<u32, (Trace, Vec<Ask>)> = BTreeMap::new();
        for (to, ask) in sends {
            let d = digest_ask(&ask);
            out.trace.u8(T_SEND);
            out.trace.varint(u64::from(to));
            out.trace.u64(d);
            if to == from {
                self.counters.direct += 1;
                if matches!(&ask.body, AskBody::Call(c) if c.path.is_none()) {
                    self.stand_ins[ix(to)].roots.push(ask);
                } else {
                    self.copies[ix(at(to, ask.group))].inbox.push(Item::Ask(ask));
                }
            } else {
                // @rule write-surface.13: asks made in one turn leave in one
                // frame per server.
                let f = frames.entry(to).or_insert_with(|| (Trace::new(), Vec::new()));
                f.0.u64(d);
                f.1.push(ask);
            }
        }
        for (to, (d, asks)) in frames {
            out.send(from, to, d.value(), Msg::Asks(asks));
        }
    }

    /// The session with id `id`: a client's, a server life's (this one or
    /// a retired one), or a run stream's.
    fn session_by(&self, id: u64) -> Option<&Session> {
        if let Some(s) = self.run_sessions.get(&id) {
            return Some(s);
        }
        let mut all = self
            .clients
            .iter()
            .map(|c| &c.session)
            .chain(self.sessions.iter().map(|s| &s.session))
            .chain(&self.retired);
        all.find(|s| s.id == id)
    }

    /// The asks of a session made after `link` by the same writer to the
    /// same partition, in the order made.
    fn later(s: &Session, link: u32) -> Vec<(u64, u64)> {
        let a = &s.asks[ix(link)];
        let Some(part) = a.partition() else { return Vec::new() };
        let mut out = Vec::new();
        for (j, b) in s.asks.iter().enumerate().skip(ix(link) + 1) {
            if b.writer == a.writer && b.partition() == Some(part) {
                out.push((s.id, u64::from(len32(&s.asks[..j]))));
            }
        }
        out
    }

    /// Reads what the sessions' asks took as their last answers since the
    /// last look: the `order` monitor checks each definite one, and the
    /// counts go up.
    fn take_finals(&mut self) {
        let mut got: Vec<(u64, Final)> = Vec::new();
        let sessions = self
            .clients
            .iter_mut()
            .map(|c| &mut c.session)
            .chain(self.sessions.iter_mut().map(|s| &mut s.session))
            .chain(self.run_sessions.values_mut());
        for s in sessions {
            for f in s.finals.drain(..) {
                got.push((s.id, f));
            }
        }
        for (sid, f) in got {
            // A run's write to the other group took its last answer.
            if let Some(k) = self.other_asks.remove(&(sid, u64::from(f.link))) {
                if let Some(rf) = self.run_facts.get_mut(&k) {
                    rf.others -= 1;
                }
            }
            let s = self.session_by(sid).expect("a session that answered");
            let a = &s.asks[ix(f.link)];
            let id = (sid, u64::from(f.link));
            let check = definite(f.code, f.skipped) && a.partition().is_some();
            let later = if check { LeadWorld::<P>::later(s, f.link) } else { Vec::new() };
            let what = alloc::format!("{:?} to {:?}", a.writer, a.partition());
            let (call, run) = (a.body.is_call(), matches!(a.writer, Writer::Run(..)));
            let writer = a.writer;
            let part = a.body.key().map(part_digest);
            if check {
                self.order.definite(id, &later, &what);
            }
            if let (true, DONE, false, Some(part), Some(t)) = (call, f.code, f.skipped, part, self.took.get(&id)) {
                self.ok_calls.entry((writer, part)).or_default().push((id, *t));
            }
            if call {
                if f.code == UNKNOWN && self.stand_ins.iter().any(|si| si.running(id)) {
                    self.counters.calls_unknown_running += 1;
                }
                if f.code == DONE && !f.skipped && run {
                    self.counters.nested_ok += 1;
                }
            }
        }
    }

    /// The end of a seed, once every copy has applied every entry: `order`
    /// checks every definite last answer again (`O1Def`; an answer may have
    /// left before any copy applied what it rests on) and counts the pairs
    /// broken after answers that were not definite (`O1All`); the sessions'
    /// own counts.
    pub fn close_seed(&mut self) {
        self.take_finals();
        let mut made = Made::default();
        let mut pairs = Vec::new();
        let mut ended = [0u64; 4];
        {
            let all = self
                .clients
                .iter()
                .map(|c| &c.session)
                .chain(self.sessions.iter().map(|s| &s.session))
                .chain(&self.retired)
                .chain(self.run_sessions.values());
            for s in all {
                made.add(&s.made);
                let client = s.endpoint >= SERVERS;
                for a in s.asks.iter().filter(|a| a.body.is_call() && a.partition().is_some()) {
                    if let Status::Done { code, .. } = a.status {
                        let unknown = u64::from(code == UNKNOWN);
                        ended[0] += 1;
                        ended[1] += unknown;
                        ended[2] += u64::from(client);
                        ended[3] += unknown * u64::from(client);
                    }
                }
                for (i, a) in s.asks.iter().enumerate() {
                    if let (Status::Done { code, skipped, .. }, true) = (a.status, a.partition().is_some()) {
                        let link = len32(&s.asks[..i]);
                        let what = alloc::format!("{:?} to {:?}", a.writer, a.partition());
                        let later = LeadWorld::<P>::later(s, link);
                        pairs.push(((s.id, u64::from(link)), later, definite(code, skipped), what));
                    }
                }
            }
        }
        for (a1, later, def, what) in pairs {
            if def {
                self.order.definite_end(a1, &later, &what);
            } else {
                self.order.other(a1, &later);
            }
        }
        self.counters.made = made;
        self.counters.other_twice = self.other_twice();
        for (_, _, e) in &self.ask_marks {
            self.counters.per_ask[ix(u32::from(*e))] += 1;
        }
        [
            self.counters.calls_ended,
            self.counters.calls_unknown,
            self.counters.client_calls_ended,
            self.counters.client_calls_unknown,
        ] = ended;
    }

    /// The `calls` monitor's count (models/call-stream's `OtherOnce`,
    /// recorded, not required): calls answered ok whose writes to the other
    /// group committed from two runs or more.
    fn other_twice(&self) -> u64 {
        let mut runs: BTreeMap<CallId, Vec<u64>> = BTreeMap::new();
        let all = self
            .clients
            .iter()
            .map(|c| &c.session)
            .chain(self.sessions.iter().map(|s| &s.session))
            .chain(&self.retired)
            .chain(self.run_sessions.values());
        for s in all {
            for (i, a) in s.asks.iter().enumerate() {
                let (Some(call), Writer::Run(_, run), AskBody::Write(_)) = (a.inside, a.writer, &a.body) else {
                    continue;
                };
                if self.order.changed((s.id, u64::from(len32(&s.asks[..i])))) {
                    let v = runs.entry(call).or_default();
                    if !v.contains(&run) {
                        v.push(run);
                    }
                }
            }
        }
        let ok = |c: &CallId| {
            self.session_by(c.0)
                .is_some_and(|s| matches!(s.asks[ix64(c.1)].status, Status::Done { code: DONE, skipped: false, .. }))
        };
        len64(&runs.iter().filter(|(c, v)| v.len() >= 2 && ok(c)).collect::<Vec<_>>())
    }

    /// Reads a row by key at a server's copy, as of its last take: the
    /// `reads` monitor checks it against the plain fold there.
    fn read_checked(&mut self, server: u32, key: &Key) -> Option<(Version, Vec<u8>)> {
        let c = &self.copies[ix(at(server, key.group))];
        let got = c.path.read(key);
        let taken = c.path.taken();
        if c.path.applied() > taken {
            self.counters.reads_between += 1;
        }
        self.counters.reads += 1;
        let want = self.plain.row_at(key.group, key, taken);
        self.watch.read(server, key.group, key, taken, got.as_ref(), want.as_ref());
        got
    }

    /// The session a run's asks go through: its run stream, made on its
    /// first ask, or the server's own session.
    fn run_ask(&mut self, server: u32, r: &mut HandlerRun, body: AskBody, now: u32) -> (u64, u32) {
        let writer = Writer::Run(self.sessions[ix(server)].session.id, r.id);
        if r.session == self.sessions[ix(server)].session.id {
            let s = &mut self.sessions[ix(server)].session;
            return (s.id, s.make_as(body, now, writer, Some(r.call)));
        }
        let (cfg, seed, opt, plant) = (self.cfg, self.seed, self.opt, self.plant);
        let s = self.run_sessions.entry(r.session).or_insert_with(|| {
            let mut s = Session::new(r.session, server, &cfg, seed);
            s.rules(opt.client, plant);
            s
        });
        (s.id, s.make_as(body, now, writer, Some(r.call)))
    }

    /// Whether a run's wait is over, as the stand-in saw at its last take.
    fn resolved(&self, server: u32, w: Wait, inbox: &[(u64, u8)]) -> bool {
        match w {
            Wait::None => true,
            Wait::Hand(link) => inbox.iter().any(|(l, _)| *l == link),
            Wait::Ask(sid, link) => {
                let s = if sid == self.sessions[ix(server)].session.id {
                    Some(&self.sessions[ix(server)].session)
                } else {
                    self.run_sessions.get(&sid)
                };
                s.is_some_and(|s| matches!(s.asks[ix(link)].status, Status::Done { .. }))
            }
        }
    }

    /// A new run of a call handed up (or of a root call).
    fn start_run(&mut self, server: u32, ask: Ask, group: Option<u32>, term: u64) -> HandlerRun {
        self.next_run += 1;
        let id = self.next_run;
        let call = (ask.session, ask.link_ask);
        // @rule stream-numbers.15: under every option but K-a with C0, a
        // run's asks go in a run stream of their own. (Planted mistakes s09
        // and s13: in the server's own session's stream.)
        let streams = self.opt != StreamOption::CONTROL && !matches!(self.plant, Plant::S09 | Plant::S13);
        let session = if streams { run_stream(id) } else { self.sessions[ix(server)].session.id };
        if let Some(g) = group {
            self.run_facts.entry((call, server, term)).or_default();
            self.counters.runs += 1;
            let _ = g;
        } else {
            self.counters.root_runs += 1;
            let n = self.root_runs.entry(call).or_insert(0);
            *n += 1;
            let runs = *n;
            let copies = self.session_by(ask.session).map_or(0, |s| s.asks[ix64(ask.link_ask)].copies);
            self.watch
                .calls(runs <= copies, &|| alloc::format!("root call {call:?} ran {runs} times for {copies} copies"));
        }
        HandlerRun {
            id,
            call,
            ask,
            group,
            term,
            pc: 0,
            wait: Wait::None,
            stepped: false,
            end: None,
            session,
            asks: Vec::new(),
        }
    }

    /// The stand-in main thread's turn on `server` (E13): one step of each
    /// run that may step; a listener's reads between takes; then the take,
    /// when one is due.
    fn stand_in_turn(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let now = out.now;
        let cfg = self.cfg;
        let delay = cfg.hand_min + self.stand_ins[ix(server)].rng.below(cfg.hand_span);
        let mut runs = core::mem::take(&mut self.stand_ins[ix(server)].runs);
        let mut kept = Vec::new();
        for mut r in runs.drain(..) {
            let root = r.group.is_none();
            if let Some((code, result)) = r.end.clone() {
                // A root call answers once its handler ended and each of its
                // asks has its last answer.
                let all = r.asks.iter().all(|(sid, l)| {
                    self.session_by(*sid).is_some_and(|s| matches!(s.asks[ix(*l)].status, Status::Done { .. }))
                });
                if all {
                    let a = &r.ask;
                    let ans = Answer {
                        origin: a.origin,
                        session: a.session,
                        link_ask: a.link_ask,
                        copy: a.copy,
                        code,
                        version: None,
                        current: None,
                        skipped: false,
                        leader: None,
                        result,
                    };
                    out.trace.u8(T_ANSWER);
                    out.trace.u64(digest_answer(&ans));
                    out.send(server, a.reply, digest_answer(&ans), Msg::Answer(ans));
                } else {
                    kept.push(r);
                }
                continue;
            }
            // A run steps once a take, when what it awaits has come (as its
            // last take saw).
            if r.stepped || r.wait != Wait::None {
                kept.push(r);
                continue;
            }
            r.stepped = true;
            let AskBody::Call(call) = r.ask.body.clone() else { unreachable!("a run is of a call") };
            let row = call.path.clone().or_else(|| call.other.clone()).expect("a call has a row");
            let mut reads = Vec::new();
            let step = handler_step(&call, &row, r.pc, &mut |k: &Key| {
                reads.push(k.clone());
                None
            });
            // The handler's reads are made through the store, as of the
            // last take; the program is run again with their answers.
            let step = if reads.is_empty() {
                step
            } else {
                let got: Vec<Option<(Version, Vec<u8>)>> = reads.iter().map(|k| self.read_checked(server, k)).collect();
                let mut it = got.into_iter();
                handler_step(&call, &row, r.pc, &mut |_| it.next().flatten())
            };
            out.trace.u8(T_RUN);
            out.trace.varint(r.id);
            out.trace.u8(r.pc);
            r.pc += 1;
            let mut changes = Vec::new();
            let mut outcome = HandOutcome::Goes;
            let mut last = Wait::None;
            for act in step.acts {
                match act {
                    Act::Write(c) if !root && Some(c.key.group) == r.group => {
                        let si = &mut self.stand_ins[ix(server)];
                        let link = si.next_hand;
                        si.next_hand += 1;
                        out.trace.u64({
                            let mut t = Trace::new();
                            hash_change(&mut t, &c);
                            t.value()
                        });
                        changes.push((link, c));
                        last = Wait::Hand(link);
                    }
                    Act::Write(c) => {
                        let (sid, l) = self.run_ask(server, &mut r, AskBody::Write(c), now);
                        if !root {
                            // The call's answer rests on this write too
                            // (`writer-judging.10`): the `calls` monitor
                            // follows it until its last answer.
                            self.counters.other_writes += 1;
                            self.run_facts.entry((r.call, server, r.term)).or_default().others += 1;
                            self.other_asks.insert((sid, u64::from(l)), (r.call, server, r.term));
                        }
                        r.asks.push((sid, l));
                        last = Wait::Ask(sid, l);
                    }
                    Act::Call(c) => {
                        let (sid, l) = self.run_ask(server, &mut r, AskBody::Call(c), now);
                        r.asks.push((sid, l));
                        last = Wait::Ask(sid, l);
                    }
                    Act::End(v) => outcome = HandOutcome::Ends(v),
                    Act::Throw => outcome = HandOutcome::Threw,
                }
            }
            if call.method == Method::Chain && r.pc == 2 {
                self.counters.chains_done += 1;
            }
            if step.awaits {
                r.wait = last;
            }
            let ends = outcome != HandOutcome::Goes;
            if root {
                if ends {
                    r.end = Some(match outcome {
                        HandOutcome::Ends(v) => (DONE, Some(v)),
                        _ => (THREW, None),
                    });
                }
                kept.push(r);
                continue;
            }
            let group = r.group.expect("a run of a call taken by a group");
            if !changes.is_empty() || ends {
                let facts = self.run_facts.entry((r.call, server, r.term)).or_default();
                facts.made += len32(&changes);
                facts.ended |= ends;
                let si = &mut self.stand_ins[ix(server)];
                // One crossing at a time, in order: a turn's hand-in never
                // overtakes an earlier one.
                let due = si.transit.last().map_or(0, |t| t.due).max(now + delay);
                let part = r.ask.body.key().map(|k| k.partition.clone()).unwrap_or_default();
                let hand = HandIn { group, call: r.call, session: si.hand_session, changes, outcome };
                si.transit.push(Transit { due, hand, term: r.term, part, writer: r.ask.writer });
            }
            if !ends {
                kept.push(r);
            }
        }
        self.stand_ins[ix(server)].runs = kept;
        // A listener's reads by key, between takes: on the tick before the
        // next take. Every draw is made whether or not the reads are.
        if cfg.reads_per_take > 0 {
            let si = &self.stand_ins[ix(server)];
            let due = si.took && now + 1 == si.next_take;
            for _ in 0..cfg.reads_per_take {
                let si = &mut self.stand_ins[ix(server)];
                let g = si.rng.below(GROUPS);
                let k = si.rng.below(12);
                if due {
                    let key = fixed_keys(g)[ix(k)].clone();
                    let _ = self.read_checked(server, &key);
                }
            }
        }
        if now >= self.stand_ins[ix(server)].next_take && !self.takes_held[ix(server)] {
            self.take_now(server, out);
        }
    }

    /// The stand-in takes from each copy of its server (call 2): a
    /// listener's mirror follows the notices, the calls handed up start to
    /// run, root calls that came start too, and the runs see the answers
    /// that came.
    pub fn take_now(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        let now = out.now;
        let cfg = self.cfg;
        out.trace.u8(T_TAKE);
        let mut started = Vec::new();
        for g in 0..GROUPS {
            let t = self.copies[ix(at(server, g))].path.take();
            for up in t.calls {
                started.push((up.ask, Some(up.group), up.term));
            }
            if !cfg.listen {
                continue;
            }
            let taken = self.copies[ix(at(server, g))].path.taken();
            let mirror = self.stand_ins[ix(server)].mirrors[ix(g)].take();
            // Rows to read again ask for the full pass, as a first take does.
            let m = match (mirror, t.listened && t.again.is_empty()) {
                (Some(mut m), true) => {
                    self.counters.notices_listened += t.records;
                    let mut rows = BTreeMap::new();
                    for n in &t.notices {
                        // A row's bytes before are the mirror's row.
                        if let Some(b) = &n.before {
                            let had = m.get(&n.row).map(|e| &e.1[..]).unwrap_or_default();
                            self.watch.mirror_before(server, g, taken, n.row, had == &b[..]);
                        }
                        *rows.entry(n.row).or_insert(0u32) += 1;
                        if n.remove {
                            m.remove(&n.row);
                        } else if let Some(b) = &n.bytes {
                            m.insert(n.row, (n.version, b.clone()));
                        } else if let Some(e) = m.get_mut(&n.row) {
                            e.0 = n.version;
                        }
                    }
                    // A row made and taken out has records and, told one a
                    // row, no notice.
                    if t.records > u64::try_from(rows.len()).expect("a count of rows fits 64 bits") {
                        self.counters.windows_two += 1;
                    }
                    m
                }
                // The listener's first state: a full pass as of this take.
                _ => {
                    let mut m = BTreeMap::new();
                    self.copies[ix(at(server, g))].path.read_pass(&mut |row, _, v, b| {
                        m.insert(row, (v, b.to_vec()));
                    });
                    m
                }
            };
            let path = &self.copies[ix(at(server, g))].path;
            let mut got: Vec<RowBytes> = Vec::new();
            for (row, (v, b)) in &m {
                got.push((path.key_at(*row).unwrap_or_default(), *v, b.clone()));
            }
            let mut want: Vec<RowBytes> = Vec::new();
            self.plain.rows_upto(g, taken, &mut |k, v, b| want.push((k.to_vec(), v, b.to_vec())));
            self.watch.mirror(server, g, taken, &got, &want);
            self.stand_ins[ix(server)].mirrors[ix(g)] = Some(m);
        }
        for ask in core::mem::take(&mut self.stand_ins[ix(server)].roots) {
            started.push((ask, None, 0));
        }
        for (ask, group, term) in started {
            let r = self.start_run(server, ask, group, term);
            self.stand_ins[ix(server)].runs.push(r);
        }
        // The runs see what came since the last take.
        let inbox = core::mem::take(&mut self.stand_ins[ix(server)].inbox);
        let mut runs = core::mem::take(&mut self.stand_ins[ix(server)].runs);
        for r in &mut runs {
            if self.resolved(server, r.wait, &inbox) {
                r.wait = Wait::None;
            }
            r.stepped = false;
        }
        let si = &mut self.stand_ins[ix(server)];
        si.runs = runs;
        si.next_take = now + cfg.take_min + si.rng.below(cfg.take_span);
        si.took = true;
    }

    /// True once every ask has its last answer, every copy is up and has
    /// applied its group's last index, and nothing waits anywhere.
    #[must_use]
    pub fn settled(&self) -> bool {
        self.unsettled().is_none()
    }

    /// What is not settled yet, in words.
    #[must_use]
    pub fn unsettled(&self) -> Option<String> {
        use alloc::format;
        for c in &self.clients {
            if let Some(a) = c.session.open_ask() {
                return Some(format!("client {} ask {} has no last answer", c.session.endpoint, a));
            }
        }
        for s in &self.sessions {
            if let Some(a) = s.session.open_ask() {
                return Some(format!("server {}'s session ask {} has no last answer", s.server, a));
            }
        }
        for s in self.run_sessions.values() {
            if let Some(a) = s.open_ask() {
                return Some(format!("run stream {:#x} ask {} has no last answer", s.id, a));
            }
        }
        for si in &self.stand_ins {
            if !si.idle() {
                return Some(format!("server {}'s stand-in still runs a handler", si.server));
            }
        }
        for (s, r) in self.relays.iter().enumerate() {
            if !r.is_empty() {
                return Some(format!("server {s} still waits on {} relayed asks", r.len()));
            }
        }
        for g in 0..GROUPS {
            let Some(l) = self.leader_of(g) else { return Some(format!("group {g} has no leader")) };
            let last = self.copies[ix(at(l, g))].disk.last();
            for s in 0..SERVERS {
                let c = &self.copies[ix(at(s, g))];
                let Some(node) = c.node.as_ref() else { return Some(format!("server {s} is down")) };
                if !c.inbox.is_empty() || !c.held.is_empty() {
                    return Some(format!("server {s} group {g} has asks or entries waiting"));
                }
                if node.basic_status().hard_state.get_commit() != last || c.path.applied() != last {
                    return Some(format!("server {s} group {g} applied {} of {last}", c.path.applied()));
                }
            }
        }
        None
    }

    /// The `finish` monitor's last part, once settled: every copy applied
    /// the same last index, and the plain rows equal every copy's.
    pub fn finish_check(&self) {
        let mut f = Finish::default();
        for g in 0..GROUPS {
            let mut want = Vec::new();
            self.plain.rows(g, &mut |k, v, b| want.push((k.to_vec(), v, b.to_vec())));
            // Each side lists its rows in its own order: compare by key bytes.
            want.sort();
            for s in 0..SERVERS {
                let c = &self.copies[ix(at(s, g))];
                let mut got: Vec<RowBytes> = Vec::new();
                c.path.rows(&mut |k, v, b| got.push((k.to_vec(), v, b.to_vec())));
                got.sort();
                f.copy(g, s, c.path.applied(), self.plain.applied(g), &want, &got);
            }
        }
    }
}

/// The `calls` monitor on the answers a copy gave: a call answered `ok` or
/// `threw` has a run whose handler ended, whose every handed-in write was
/// judged, whose every record is in the log at or below the commit index,
/// and whose every write to the other group has its last answer
/// (`writer-judging.10`).
fn check_call_answers(
    watch: &mut Watch,
    facts: &BTreeMap<(CallId, u32, u64), RunFacts>,
    server: u32,
    lt: Option<u64>,
    commit: u64,
    got: &[AnswerOut],
) {
    for a in got.iter().map(|a| &a.answer) {
        if a.skipped || !(a.result.is_some() || a.code == THREW) {
            continue;
        }
        let call = (a.session, a.link_ask);
        let f = lt.and_then(|t| facts.get(&(call, server, t)));
        let ok = f.is_some_and(|f| {
            f.ended && f.made == f.judged && f.pending == 0 && f.others == 0 && f.logged.iter().all(|i| *i <= commit)
        });
        watch.calls(ok, &|| {
            alloc::format!(
                "server {server}: call {call:?} answered code {} before every record of its run committed: {f:?}, commit {commit}",
                a.code
            )
        });
    }
}

/// What an apply reaches besides the copy: the `raft` monitor, the plain
/// fold, the other monitors, the counts, the writers' holes, and the owners
/// of the records logged.
struct Applying<'a> {
    monitor: &'a mut RaftMonitor,
    plain: &'a mut Plain,
    watch: &'a mut Watch,
    counters: &'a mut Counters,
    hole: &'a dyn Fn(u64, u32, u64) -> bool,
    owners: &'a mut BTreeMap<(u32, u64, u64, u32), Owner>,
    order: &'a mut Order,
    ok_calls: &'a mut BTreeMap<(Writer, u64), Vec<(CallId, u64)>>,
    /// The tick, for the `order` monitor's earliest break.
    now: u32,
}

/// Applies each held entry whose steps are done, in order, up to a
/// script's hold. The plain model folds each index once, from the first
/// copy that applies it; the monitors run on both.
fn apply_held<P: Path>(
    held: &mut VecDeque<(LogEntry, u32)>,
    path: &mut P,
    limit: u64,
    server: u32,
    group: u32,
    x: &mut Applying<'_>,
    trace: &mut Trace,
) {
    while held.front().is_some_and(|(e, s)| *s == 0 && e.index <= limit) {
        let (e, _) = held.pop_front().expect("one is there");
        let mut d = Trace::new();
        d.varint(e.term);
        d.bytes(&e.data);
        trace.u8(T_APPLY);
        trace.u64(d.value());
        // The `raft` monitor: every copy applies the same entry at each
        // index.
        if x.monitor.applies(group, server, e.index, d.value()) {
            if let Some(f) = x.plain.apply(group, e.index, &e.data) {
                x.watch.entry(group, e.index, e.term, &f, x.hole);
                for (j, r) in f.recs.iter().enumerate() {
                    let rec = len32(&f.recs[..j]);
                    let Some(o) = x.owners.remove(&(group, e.index, e.term, rec)) else { continue };
                    if o.counts && r.change {
                        x.order.change_at(o.ask, (e.index, rec), x.now);
                        // Counted: a call answered ok, then a later ask of
                        // its writer to its partition committed in a later
                        // term than the one that took the call.
                        if let Some(v) = x.ok_calls.get_mut(&(o.writer, o.part)) {
                            let before = v.len();
                            v.retain(|(call, t)| !(call.0 == o.ask.0 && call.1 < o.ask.1 && *t < e.term));
                            x.counters.ok_then_change += len64(v).abs_diff(u64::try_from(before).unwrap_or(0));
                        }
                    }
                    if let Owned::Take(sv, t) | Owned::Hand(sv, t) = o.what {
                        x.watch.call_record(group, e.index, o.ask, (sv, t));
                    }
                }
            }
            let mut rows = Digest::default();
            x.plain.rows(group, &mut |k, v, b| rows.row(k, v, b));
            let mut tables = Digest::default();
            x.plain.table(group, &mut |t| tables.item(t));
            x.watch.plain_at(group, e.index, rows, tables);
            for chk in x.watch.currents_due(group, x.plain.applied(group)) {
                let v = x.plain.version_at(chk.group, &chk.key, chk.index, chk.records);
                x.watch.current(&chk, v);
            }
        }
        let notices = path.apply(&e);
        trace.varint(u64::from(notices));
        let mut rows = Digest::default();
        path.rows(&mut |k, v, b| rows.row(k, v, b));
        let mut tables = Digest::default();
        path.table(&mut |t| tables.item(t));
        x.watch.rows(server, group, e.index, rows, tables);
        if e.index % 32 == 0 {
            let mut want = Vec::new();
            x.plain.rows_at(group, e.index, &mut |k, v, b| want.push((k.to_vec(), v, b.to_vec())));
            let mut got = Vec::new();
            path.rows(&mut |k, v, b| got.push((k.to_vec(), v, b.to_vec())));
            x.watch.rows_full(server, group, e.index, &want, &got);
        }
        x.counters.applied += 1;
    }
}

fn hash_verdict(t: &mut Trace, v: Verdict) {
    t.u8(T_VERDICT);
    match v {
        Verdict::Taken(v) => {
            t.u8(0);
            hash_version(t, Some(v));
        }
        Verdict::Conflict(v) => {
            t.u8(1);
            hash_version(t, Some(v));
        }
        Verdict::Refused(c) => {
            t.u8(2);
            t.u8(c);
        }
        Verdict::Gap => t.u8(3),
        Verdict::Retry => t.u8(4),
        Verdict::Repeat => t.u8(5),
        Verdict::Held => t.u8(6),
        Verdict::NoLeader => t.u8(7),
        Verdict::Nothing(v) => {
            t.u8(8);
            hash_version(t, Some(v));
        }
        Verdict::Call => t.u8(9),
        Verdict::Dropped => t.u8(10),
        Verdict::Ended => t.u8(11),
        Verdict::Waits => t.u8(12),
    }
}

/// A refusal answered at once, before any judging.
fn refusal(ask: &Ask, code: u8, leader: Option<u32>) -> Answer {
    Answer {
        origin: ask.origin,
        session: ask.session,
        link_ask: ask.link_ask,
        copy: ask.copy,
        code,
        version: None,
        current: None,
        skipped: false,
        leader,
        result: None,
    }
}

impl<P: Path + Plantable> World for LeadWorld<P> {
    type Msg = Msg;

    fn servers(&self) -> u32 {
        SERVERS
    }

    fn clients(&self) -> u32 {
        CLIENTS
    }

    fn reset(&mut self, seed: u64) {
        self.seed = seed;
        self.copies.clear();
        self.clients.clear();
        self.sessions.clear();
        self.retired.clear();
        self.relays.clear();
        self.lives.clear();
        self.plain = Plain::new(GROUPS, P::BYTES);
        self.plain.retry_behind_calls(self.opt.kernel == Kernel::Kag);
        self.plain.count_at_end(self.opt.kernel == Kernel::Kbg);
        self.plain.first_form(self.plant == Plant::S09);
        self.plain.call_table(self.call_table());
        for m in &mut self.raft {
            *m = RaftMonitor::default();
        }
        self.watch = Watch::new(GROUPS);
        self.currents.clear();
        self.skew.clear();
        self.healing = false;
        self.next_aim = 0;
        self.cut_done = false;
        self.notes.clear();
        self.drop_answers.clear();
        self.gone_tally = PathTally::default();
        self.counters = Counters::default();
        self.call_repeats = 0;
        self.repeat_calls.clear();
        self.answers.clear();
        self.stand_ins.clear();
        self.run_sessions.clear();
        self.next_run = 0;
        self.owners.clear();
        self.run_facts.clear();
        self.root_runs.clear();
        self.no_leader_calls.clear();
        self.other_asks.clear();
        self.took.clear();
        self.ok_calls.clear();
        self.order = Order::new(self.opt != StreamOption::CONTROL);
        self.hands_held = vec![false; ix(SERVERS)];
        self.takes_held = vec![false; ix(SERVERS)];
        self.commit_ticks = vec![Vec::new(); ix(GROUPS)];
        self.ask_marks.clear();
        let mut rng = Rng::new(mix(seed ^ 0x1ead_9a7d_5eed_0001));
        for server in 0..SERVERS {
            for group in 0..GROUPS {
                let disk = Disk::new();
                let jitter = Arc::new(Jitter(AtomicU64::new(rng.next_u64())));
                let node = new_node(server, &disk, &jitter);
                let mut path = P::new_copy(server, group, self.opt);
                path.set_plant(self.plant);
                path.set_free_list(self.cfg.free_list);
                path.set_call_table(self.cfg.call_table && P::CALL_TABLE);
                if self.cfg.listen {
                    path.listen(true);
                }
                self.copies.push(Replica {
                    node: Some(node),
                    disk,
                    jitter,
                    path,
                    lt: None,
                    led: 0,
                    cut_own: false,
                    inbox: Vec::new(),
                    proposed: None,
                    held: VecDeque::new(),
                    limit: u64::MAX,
                    seen_commit: 0,
                    step_recs: 0,
                    step_guards: Vec::new(),
                    step_notes: Vec::new(),
                    step_owners: Vec::new(),
                });
            }
            self.lives.push(1);
            self.relays.push(Vec::new());
            let mut s = Session::new(server_session(server, 1), server, &self.cfg, seed);
            s.rules(self.opt.client, self.plant);
            self.sessions.push(ServerSession::new(server, s, rng.next_u64()));
            self.stand_ins.push(StandIn::new(server, hand_session(server, 1), rng.next_u64(), 0));
        }
        for c in 0..CLIENTS {
            let endpoint = SERVERS + c;
            let mut s = Session::new(client_session(c), endpoint, &self.cfg, seed);
            s.rules(self.opt.client, self.plant);
            self.clients.push(Client::new(c, s, rng.next_u64()));
        }
        for _ in 0..SERVERS {
            self.skew.push(rng.below(self.cfg.skew_max + 1));
        }
        if self.cfg.aim == Aim::Cut {
            self.cut_at = 40 + rng.below(260);
            self.cut_group = rng.below(GROUPS);
            self.cut_len = rng.below(16);
        }
        self.rng = Rng::new(rng.next_u64());
    }

    fn tick(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        for group in 0..GROUPS {
            if let Some(node) = self.copies[ix(at(server, group))].node.as_mut() {
                node.tick();
                out.event();
                out.trace.u8(T_REPLICA);
                self.drain(server, group, out);
            }
        }
        self.expire_relays(server, out);
        // Hand-ins whose crossing is due come down to their copies.
        let now = out.now;
        let si = &mut self.stand_ins[ix(server)];
        let held = self.hands_held[ix(server)];
        while !held && si.transit.first().is_some_and(|t| t.due <= now) {
            let t = si.transit.remove(0);
            self.copies[ix(at(server, t.hand.group))].inbox.push(Item::Hand(t));
        }
        let making = !self.healing;
        let cfg = self.cfg;
        self.sessions[ix(server)].code(now, &cfg, making);
        // Decision E5: an ask of this server's own session, or of a run
        // stream here, to a group this server leads goes straight to its own
        // kernel, with no deadline.
        let led: Vec<bool> = (0..GROUPS).map(|g| self.leads(server, g)).collect();
        let mut sends = self.sessions[ix(server)].session.due_led(now, Some(&led));
        for r in self.run_sessions.values_mut() {
            if r.endpoint == server && r.open_ask().is_some() {
                sends.extend(r.due_led(now, Some(&led)));
            }
        }
        self.send_asks(server, sends, out);
        for group in 0..GROUPS {
            self.step(server, group, out);
        }
        self.stand_in_turn(server, out);
        self.take_finals();
    }

    fn tick_client(&mut self, client: u32, out: &mut Out<'_, Msg>) {
        let making = !self.healing;
        let cfg = self.cfg;
        let sends = self.clients[ix(client - SERVERS)].tick(out.now, &cfg, making);
        self.send_asks(client, sends, out);
        self.take_finals();
    }

    fn deliver(&mut self, _from: u32, to: u32, msg: Msg, out: &mut Out<'_, Msg>) {
        match msg {
            Msg::Raft { group, m } => {
                if let Some(node) = self.copies[ix(at(to, group))].node.as_mut() {
                    // A step may refuse a message; etcd's loop drops it.
                    let taken = node.step(*m).is_ok();
                    out.event();
                    out.trace.u8(T_STEP);
                    out.trace.u8(u8::from(taken));
                    self.drain(to, group, out);
                }
            }
            Msg::Asks(asks) => {
                for ask in asks {
                    // A root call goes up at the server the client reached,
                    // with no stream check (`methods.1`).
                    if matches!(&ask.body, AskBody::Call(c) if c.path.is_none()) {
                        self.stand_ins[ix(to)].roots.push(ask);
                        continue;
                    }
                    let c = &mut self.copies[ix(at(to, ask.group))];
                    if c.node.is_some() {
                        c.inbox.push(Item::Ask(ask));
                    }
                }
            }
            Msg::Answer(a) => {
                if to >= SERVERS {
                    let now = out.now;
                    self.clients[ix(to - SERVERS)].session.on_answer(&a, now);
                } else {
                    self.answer_at(to, a, out);
                }
                self.take_finals();
            }
        }
    }

    fn client(&mut self, _rng: &mut Rng, _out: &mut Out<'_, Msg>) {
        // The clients are endpoints of their own: see `tick_client`.
    }

    fn crash(&mut self, server: u32) {
        for group in 0..GROUPS {
            let c = &mut self.copies[ix(at(server, group))];
            c.node = None;
            c.inbox.clear();
            c.held.clear();
            c.proposed = None;
            c.lt = None;
            self.clear_step(server, group);
        }
        self.plain.crash(server);
        self.currents.retain(|_, p| p.server != server);
        self.relays[ix(server)].clear();
        self.sessions[ix(server)].session.die();
        // The stand-in dies with the server: its handlers, its hand-ins on
        // their way down, and its run streams.
        let si = &mut self.stand_ins[ix(server)];
        si.runs.clear();
        si.transit.clear();
        si.roots.clear();
        si.inbox.clear();
        for r in self.run_sessions.values_mut() {
            if r.endpoint == server {
                r.die();
            }
        }
    }

    fn restart(&mut self, server: u32, out: &mut Out<'_, Msg>) {
        // E12: memory goes; the store is built again from the log's bytes,
        // and the server takes a new session (`client-sessions.2`).
        self.lives[ix(server)] += 1;
        let life = self.lives[ix(server)];
        let mut s = Session::new(server_session(server, life), server, &self.cfg, self.seed);
        s.rules(self.opt.client, self.plant);
        let r = self.rng.next_u64();
        let old = core::mem::replace(&mut self.sessions[ix(server)], ServerSession::new(server, s, r));
        self.retired.push(old.session);
        let r = self.rng.next_u64();
        self.stand_ins[ix(server)] = StandIn::new(server, hand_session(server, life), r, out.now);
        for group in 0..GROUPS {
            let c = &mut self.copies[ix(at(server, group))];
            let old = core::mem::replace(&mut c.path, P::new_copy(server, group, self.opt));
            self.gone_tally.add(&old.tally());
            c.path.set_plant(self.plant);
            c.path.carry_from(&old);
            c.path.set_free_list(self.cfg.free_list);
            c.path.set_call_table(self.cfg.call_table && P::CALL_TABLE);
            if self.cfg.listen {
                c.path.listen(true);
            }
            c.led = 0;
            c.cut_own = false;
            c.node = Some(new_node(server, &c.disk, &c.jitter));
            out.event();
            out.trace.u8(T_REPLICA);
            self.drain(server, group, out);
        }
    }

    fn dump(&self, trace: &mut Trace) {
        for server in 0..SERVERS {
            for group in 0..GROUPS {
                let c = &self.copies[ix(at(server, group))];
                trace.u8(T_DUMP);
                trace.varint(u64::from(server));
                trace.varint(u64::from(group));
                let (hs, _) = c.disk.initial_state().expect("the disk reads");
                let hs = hs.unwrap_or_default();
                trace.varint(hs.get_term());
                trace.varint(hs.get_vote());
                trace.varint(hs.get_commit());
                trace.varint(c.disk.last());
                trace.varint(c.path.applied());
                let mut rows = Trace::new();
                c.path.rows(&mut |k, v, b| {
                    rows.bytes(k);
                    hash_version(&mut rows, Some(v));
                    rows.bytes(b);
                });
                trace.u64(rows.value());
            }
        }
        for c in &self.clients {
            c.session.hash_into(trace);
        }
    }
}

/// A trigger a world asks for after a tick: a fault aimed at a leader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Crash(u32, u32),
    Cut(u32, u32),
    CutPeers(u32, u32),
}

impl<P: Path + Plantable> LeadWorld<P> {
    /// A fault the configuration aims at a leader, if one is due now.
    pub fn trigger(&mut self, now: u32) -> Option<Trigger> {
        match self.cfg.aim {
            Aim::None => None,
            Aim::Tail => {
                if now < self.next_aim {
                    return None;
                }
                for g in 0..GROUPS {
                    let Some(l) = self.leader_of(g) else { continue };
                    let c = &self.copies[ix(at(l, g))];
                    let Some(node) = c.node.as_ref() else { continue };
                    let last = c.disk.last();
                    if last < node.basic_status().hard_state.get_commit() + 3 {
                        continue;
                    }
                    // Some follower holds entries of its own log it has not
                    // applied, so the next leader may have a tail to fold.
                    // (Against the leader's last index this would always
                    // hold, with three entries uncommitted.)
                    let holds = |s: u32| {
                        let f = &self.copies[ix(at(s, g))];
                        s != l && f.node.is_some() && f.path.applied() < f.disk.last()
                    };
                    if !(0..SERVERS).any(holds) {
                        continue;
                    }
                    self.next_aim = now + 50;
                    self.counters.aimed += 1;
                    let crash = self.rng.chance(500);
                    let until = now + 25 + self.rng.below(16);
                    return Some(if crash { Trigger::Crash(l, until) } else { Trigger::Cut(l, until) });
                }
                None
            }
            Aim::Cut => {
                if self.cut_done || now < self.cut_at {
                    return None;
                }
                let l = self.leader_of(self.cut_group)?;
                self.cut_done = true;
                self.counters.aimed += 1;
                Some(Trigger::CutPeers(l, now + 25 + self.cut_len))
            }
        }
    }
}

/// Runs one seed whole: the configuration's ticks with its chaos and
/// triggers, then the heal: every link healed, every server restarted, and
/// at most `heal_ticks` calm ticks until every ask has its last answer.
/// Then the `finish` monitor.
pub fn run_lead_seed<P: Path + Plantable>(exec: &mut Exec<LeadWorld<P>>, seed: u64) -> Outcome {
    let cfg = *exec.world().config();
    exec.begin(seed, cfg.chaos);
    for _ in 0..cfg.chaos.ticks {
        exec.tick();
        let now = exec.now();
        match exec.world_mut().trigger(now) {
            Some(Trigger::Crash(s, until)) => {
                let _ = exec.crash_now(s, until);
            }
            Some(Trigger::Cut(s, until)) => exec.cut_now(s, until),
            Some(Trigger::CutPeers(s, until)) => exec.cut_peers_now(s, until),
            None => {}
        }
    }
    exec.act(|w, out| w.start_heal(out.trace));
    exec.set_chaos(Chaos { ticks: cfg.heal_ticks, ..Chaos::CALM });
    exec.heal();
    let mut left = cfg.heal_ticks;
    while !exec.world().settled() {
        if left == 0 {
            let why = exec.world().unsettled().unwrap_or_default();
            panic!("monitor: finish: not settled after {} calm ticks: {why}", cfg.heal_ticks);
        }
        exec.tick();
        left -= 1;
    }
    exec.world_mut().counters.heal = u64::from(cfg.heal_ticks - left);
    exec.world_mut().close_seed();
    exec.world().finish_check();
    exec.end()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lead_path::ModelPath;

    fn exec() -> Exec<LeadWorld<ModelPath>> {
        Exec::new(LeadWorld::new(Config::BASE, StreamOption::CONTROL))
    }

    #[test]
    fn a_seed_gives_the_same_run_twice() {
        let mut a = exec();
        let mut b = exec();
        for seed in 1..=10 {
            let first = run_lead_seed(&mut a, seed);
            // `b` runs each seed on a world that has just run another one:
            // a reset in place must leave nothing behind.
            let _ = run_lead_seed(&mut b, seed + 1000);
            assert_eq!(first, run_lead_seed(&mut b, seed), "seed {seed}");
        }
    }

    #[test]
    fn the_second_count_reads_every_take_of_the_seed_and_both_counts_start_again_with_each_seed() {
        // The frame's (m), on facts made by hand: the world's own seeds
        // send no copy of a call a leader took. Four call asks were judged
        // a repeat: one of a call no leader took, two copies of one call,
        // and one of another call.
        let mut e = exec();
        let _ = run_lead_seed(&mut e, 1);
        let w = e.world_mut();
        w.call_repeats = 4;
        w.repeat_calls = vec![(7, 1), (7, 2), (7, 2), (9, 4)];
        w.took.clear();
        assert_eq!(w.call_repeats_taken(), 0, "no leader took any of them");
        // A take is read whenever it came, before the repeat or after it:
        // the count is read at the seed's end, and each copy judged a
        // repeat counts.
        w.took.insert((7, 2), 3);
        assert_eq!(w.call_repeats_taken(), 2);
        w.took.insert((9, 4), 1);
        assert_eq!(w.call_repeats_taken(), 3);
        // A take of a call with no copy judged a repeat adds nothing.
        w.took.insert((8, 8), 1);
        assert_eq!(w.call_repeats_taken(), 3);
        // The next seed starts both counts again: it reads as it does in a
        // world that ran nothing before it.
        let mut fresh = exec();
        let _ = run_lead_seed(&mut fresh, 2);
        let _ = run_lead_seed(&mut e, 2);
        let counts = |w: &LeadWorld<ModelPath>| (w.call_repeats, w.repeat_calls.clone(), w.call_repeats_taken());
        assert_eq!(counts(e.world()), counts(fresh.world()));
        assert_eq!(len64(&e.world().repeat_calls), e.world().call_repeats, "one entry an ask judged a repeat");
    }

    #[test]
    fn seeds_differ_and_do_real_work() {
        let mut e = exec();
        let mut hashes = Vec::new();
        let mut n = Counters::default();
        for seed in 1..=20 {
            hashes.push(run_lead_seed(&mut e, seed).hash);
            let c = e.world().counters;
            n.arrived += c.arrived;
            n.judged += c.judged;
            n.relayed += c.relayed;
            n.relay_unknown += c.relay_unknown;
            n.gains += c.gains;
            n.losses += c.losses;
            n.cuts += c.cuts;
            n.applied += c.applied;
        }
        hashes.sort_unstable();
        hashes.dedup();
        assert_eq!(hashes.len(), 20, "two seeds gave one hash");
        assert!(n.judged > 20 * 500, "only {} asks judged in 20 seeds", n.judged);
        assert!(n.relayed > 0 && n.gains > 40 && n.losses > 0 && n.cuts > 0, "{n:?}");
    }

    /// A calm world, ticked until both groups lead and every copy knows
    /// its leader.
    fn calm(cfg: Config) -> Exec<LeadWorld<ModelPath>> {
        let mut e = Exec::new(LeadWorld::new(cfg, StreamOption::CONTROL));
        e.begin(1, Chaos::CALM);
        for _ in 0..60 {
            e.tick();
        }
        assert!(e.world().leader_of(0).is_some() && e.world().leader_of(1).is_some());
        e
    }

    fn one_write(group: u32) -> AskBody {
        let key = Key { group, partition: b"a".to_vec(), row: None };
        AskBody::Write(Change { key, path: Vec::new(), kind: ChangeKind::Set(Val::Int(1)), guard: Guard::None })
    }

    #[test]
    fn a_relay_answers_unknown_when_its_forward_goes_silent() {
        let cfg = Config { burst_per_1000: 0, ..Config::BASE };
        let mut e = calm(cfg);
        let l = e.world().leader_of(0).expect("a leader");
        let f = (l + 1) % SERVERS;
        // The leader hears no other server; clients still reach it.
        e.cut_peers_now(l, 1000);
        let now = e.now();
        let s = &mut e.world_mut().clients[0].session;
        s.aim(0, f);
        s.make(one_write(0), now);
        for _ in 0..cfg.relay_ticks + 2 {
            e.tick();
        }
        let c = e.world().counters;
        assert_eq!((c.relayed, c.relay_unknown), (1, 1), "{c:?}");
        // The write is sent again and lands once a new leader is chosen.
        e.cut_peers_now(l, e.now());
        for _ in 0..60 {
            e.tick();
        }
        assert_eq!(e.world().clients[0].session.open_ask(), None);
    }

    fn sell_on(group: u32, p: &str) -> AskBody {
        let key = Key { group, partition: p.as_bytes().to_vec(), row: None };
        AskBody::Call(Call { method: Method::Sell, path: Some(key), other: None, pick: 1 })
    }

    fn status_of(w: &LeadWorld<ModelPath>, server: u32, link: u32) -> Status {
        w.sessions[ix(server)].session.asks[ix(link)].status
    }

    #[test]
    fn a_server_sessions_ask_to_a_partition_its_server_leads_goes_straight_in_with_no_deadline() {
        // Decision E5: such an ask goes to its own kernel directly, whatever
        // leader the session last heard of, and has no deadline. The
        // handler's hand-ins are held, so the call cannot end here.
        let cfg = Config { burst_per_1000: 0, ..Config::BASE };
        let mut e = calm(cfg);
        let l = e.world().leader_of(0).expect("a leader");
        let f = (l + 1) % SERVERS;
        e.world_mut().hold_hands(l, true);
        let direct = e.world().counters.direct;
        let now = e.now();
        let s = e.world_mut().server_session(l);
        s.aim(0, f);
        let mine = s.make(sell_on(0, "a"), now);
        // A call of another server's session must go over the network: its
        // deadline runs as a client's does.
        let s = e.world_mut().server_session(f);
        s.aim(0, l);
        let theirs = s.make(sell_on(0, "c"), now);
        let late = cfg.call_timeout_min + cfg.call_timeout_span + 5;
        for _ in 0..late {
            e.tick();
        }
        assert_eq!(e.world().counters.direct, direct + 1, "the ask went straight to its own kernel");
        assert!(
            matches!(status_of(e.world(), l, mine), Status::Sent { .. }),
            "past every call timeout it still waits: {:?}",
            status_of(e.world(), l, mine)
        );
        assert!(
            matches!(status_of(e.world(), f, theirs), Status::Done { code: UNKNOWN, .. }),
            "over the network the call timeout holds: {:?}",
            status_of(e.world(), f, theirs)
        );
        // Let the hand-ins go: the call answers ok.
        e.world_mut().hold_hands(l, false);
        for _ in 0..20 {
            e.tick();
        }
        assert!(matches!(status_of(e.world(), l, mine), Status::Done { code: DONE, .. }));
    }

    #[test]
    fn under_c1_a_server_sessions_ask_behind_its_own_call_waits_with_no_deadline() {
        // Decision E5: no client-wait deadline for a server session's ask.
        let cfg = Config { burst_per_1000: 0, ..Config::BASE };
        let opt = StreamOption::parse("ka-c1").expect("a candidate");
        let mut e = Exec::new(LeadWorld::<ModelPath>::new(cfg, opt));
        e.begin(1, Chaos::CALM);
        for _ in 0..60 {
            e.tick();
        }
        let l = e.world().leader_of(0).expect("a leader");
        e.world_mut().hold_hands(l, true);
        let now = e.now();
        let s = e.world_mut().server_session(l);
        let call = s.make(sell_on(0, "a"), now);
        let write = s.make(one_write(0), now);
        let late = cfg.call_timeout_min + cfg.call_timeout_span + 5;
        for _ in 0..late {
            e.tick();
        }
        assert!(matches!(status_of(e.world(), l, call), Status::Sent { .. }), "the call still runs");
        assert!(
            matches!(status_of(e.world(), l, write), Status::New),
            "the write still waits behind it: {:?}",
            status_of(e.world(), l, write)
        );
        e.world_mut().hold_hands(l, false);
        for _ in 0..30 {
            e.tick();
        }
        assert!(matches!(status_of(e.world(), l, call), Status::Done { code: DONE, .. }));
        assert!(matches!(status_of(e.world(), l, write), Status::Done { code: DONE, .. }));
    }

    #[test]
    fn a_relayed_call_waits_as_long_as_a_call_may_and_can_end_ok() {
        // Decision E9: a relay waits for a call copy's answer as long as a
        // client waits for a call, not a write's 10 ticks.
        let cfg = Config { burst_per_1000: 0, ..Config::BASE };
        let mut e = calm(cfg);
        let l = e.world().leader_of(0).expect("a leader");
        let f = (l + 1) % SERVERS;
        e.world_mut().hold_hands(l, true);
        let now = e.now();
        let s = &mut e.world_mut().clients[0].session;
        s.aim(0, f);
        let link = s.make(sell_on(0, "a"), now);
        for _ in 0..cfg.relay_ticks + 10 {
            e.tick();
        }
        e.world_mut().hold_hands(l, false);
        for _ in 0..30 {
            e.tick();
        }
        let c = e.world().counters;
        let st = e.world().clients[0].session.asks[ix(link)].status;
        assert!(matches!(st, Status::Done { code: DONE, .. }), "the relayed call ends ok: {st:?}, {c:?}");
        assert_eq!((c.relayed, c.relay_unknown, c.relayed_calls_ok), (1, 0, 1), "{c:?}");
    }

    #[test]
    fn under_kag_c0_a_call_refused_retry_ends_at_the_deadline_it_had_when_made() {
        // Decision E15 (`error-shape.3`): a call with no definite answer
        // within its timeout ends, counted from when it was made. Under
        // K-a-gap a client's second call to a partition is refused `retry`
        // while its first call there runs (`stream-numbers.16`); the
        // hand-ins are held, so that run never ends. With a deadline started
        // again at each copy, the second call is sent again for ever.
        let cfg = Config { burst_per_1000: 0, ..Config::BASE };
        let opt = StreamOption::parse("kag-c0").expect("a candidate");
        let mut e = Exec::new(LeadWorld::<ModelPath>::new(cfg, opt));
        e.begin(1, Chaos::CALM);
        for _ in 0..60 {
            e.tick();
        }
        let l = e.world().leader_of(0).expect("a leader");
        e.world_mut().hold_hands(l, true);
        let made = e.now();
        let s = &mut e.world_mut().clients[0].session;
        s.aim(0, l);
        let first = s.make(sell_on(0, "a"), made);
        let second = s.make(sell_on(0, "a"), made);
        let last = cfg.call_timeout_min + cfg.call_timeout_span;
        for _ in 0..2 * last {
            e.tick();
        }
        let s = &e.world().clients[0].session;
        for link in [first, second] {
            let a = &s.asks[ix(link)];
            assert!(matches!(a.status, Status::Done { code: UNKNOWN, .. }), "call {link}: {a:?}");
            assert!(a.done_at < made + last, "call {link} ended at tick {}, made at {made}", a.done_at);
        }
        assert!(s.asks[ix(second)].copies > 10, "refused retry and sent again: {:?}", s.asks[ix(second)]);
    }

    #[test]
    fn no_answer_that_asks_the_writer_to_send_again_is_definite() {
        // `retry` while the writer's call runs (`stream-numbers.16`) asks the
        // writer to send the same ask again (`route-smart.2`), as `gap`,
        // `no-leader` and `moved` do: never a final answer
        // (`writer-judging.2`). The `order` monitor checks only final ones.
        for code in [RETRY, GAP, NO_LEADER, MOVED, UNKNOWN, TIMEOUT] {
            assert!(!definite(code, false), "code {code} is not final");
        }
        for code in [DONE, ABSENT_ROW, CONFLICT, THREW] {
            assert!(definite(code, false), "code {code} is final");
            assert!(!definite(code, true), "code {code} with skipped is not final");
        }
    }

    #[test]
    fn server_code_writes_through_its_own_session() {
        let cfg = Config { server_code_every: 10, ..Config::BASE };
        let mut e = Exec::new(LeadWorld::<ModelPath>::new(cfg, StreamOption::CONTROL));
        let mut direct = 0;
        for seed in 1..=5 {
            let _ = run_lead_seed(&mut e, seed);
            direct += e.world().counters.direct;
        }
        assert!(direct > 20, "only {direct} asks went straight to a server's own kernel");
    }

    #[test]
    fn calls_run_and_answer_under_both_built_options() {
        for opt in [StreamOption::CONTROL, StreamOption::parse("ka-c1").expect("a candidate")] {
            let mut e = Exec::new(LeadWorld::<ModelPath>::new(Config::CALLS, opt));
            let mut c = Counters::default();
            for seed in 1..=3 {
                let _ = run_lead_seed(&mut e, seed);
                c.add(&e.world().counters);
            }
            assert!(c.runs > 100 && c.hands > 100 && c.root_runs > 5 && c.nested_ok > 5, "{opt:?}: {c:?}");
        }
    }

    #[test]
    #[should_panic(expected = "monitor: calls: server 0: call (9, 1) answered code 0 before every record")]
    fn the_calls_monitor_sees_an_ok_before_a_write_to_the_other_group_lands() {
        let mut w = Watch::new(GROUPS);
        let answer = Answer {
            origin: 3,
            session: 9,
            link_ask: 1,
            copy: 0,
            code: DONE,
            version: None,
            current: None,
            skipped: false,
            leader: None,
            result: Some(Val::Null),
        };
        let out = [AnswerOut { to: 3, answer }];
        let mut facts = BTreeMap::new();
        facts.insert(((9, 1), 0, 2), RunFacts { logged: vec![4], ended: true, ..RunFacts::default() });
        check_call_answers(&mut w, &facts, 0, Some(2), 5, &out);
        // The run's write to the other group has no last answer yet.
        facts.insert(((9, 1), 0, 2), RunFacts { logged: vec![4], others: 1, ended: true, ..RunFacts::default() });
        check_call_answers(&mut w, &facts, 0, Some(2), 5, &out);
    }

    #[test]
    fn option_names_are_the_eight_candidates() {
        assert_eq!(StreamOption::parse("ka-c0"), Some(StreamOption::CONTROL));
        assert!(StreamOption::parse("kbh-c1").is_some());
        assert!(StreamOption::parse("kag-c1").is_none(), "not a candidate");
        assert!(StreamOption::parse("ka").is_none());
    }

    fn pick() -> StreamOption {
        StreamOption::parse("kag-c0").expect("the pick")
    }

    /// Writes-only (models/leader-path, "Stage B: writes-only"): a seed
    /// that draws no call runs the same with the flag, trace hash and all;
    /// a seed that draws one makes a whole-row set on the call's key in
    /// its place.
    #[test]
    fn the_table_dial_is_on_in_every_configuration() {
        for name in Config::ALL {
            let cfg = Config::named(name).expect("a configuration");
            assert!(cfg.call_table, "{name}");
            let w = LeadWorld::<ModelPath>::new(cfg, pick());
            assert!(w.call_table(), "{name}: the model's path builds the table");
            let off = LeadWorld::<ModelPath>::new(Config { call_table: false, ..cfg }, pick());
            assert!(!off.call_table(), "{name}");
        }
    }

    #[test]
    fn the_table_dial_moves_no_seed_of_a_short_block() {
        // The dial's check in small (the kernel's design, 5.3; `sim-run
        // lead-dial` runs the page's block): this world sends no copy of a
        // call a leader took, so the dial off gives each seed the events
        // and the trace hash it has with the dial on. `calls` draws the
        // most calls, and `links` resends the most.
        for opt in [pick(), StreamOption::CONTROL] {
            for name in ["calls", "links"] {
                let on = Config::named(name).expect("a configuration");
                let line = |cfg: Config, seed: u64| {
                    let mut e = Exec::new(LeadWorld::<ModelPath>::new(cfg, opt));
                    let o = run_lead_seed(&mut e, seed);
                    (o.events, o.hash)
                };
                for seed in 1..=2 {
                    let off = Config { call_table: false, ..on };
                    assert_eq!(line(on, seed), line(off, seed), "{name} {opt:?} seed {seed}");
                }
            }
        }
    }

    #[test]
    fn writes_only_changes_a_seed_only_where_it_drew_a_call() {
        let short = Config { chaos: Chaos { ticks: 2, ..Config::BASE.chaos }, ..Config::BASE };
        let wo = Config { writes_only: true, ..short };
        let mut a = Exec::new(LeadWorld::<ModelPath>::new(short, pick()));
        let mut b = Exec::new(LeadWorld::<ModelPath>::new(wo, pick()));
        let (mut quiet, mut drew) = (0, 0);
        for seed in 1..=40 {
            let (x, y) = (run_lead_seed(&mut a, seed), run_lead_seed(&mut b, seed));
            assert_eq!(b.world().counters.made.calls, 0, "seed {seed}");
            if a.world().counters.made.calls == 0 {
                quiet += 1;
                assert_eq!(x, y, "seed {seed} drew no call");
                continue;
            }
            drew += 1;
            assert_ne!(x.hash, y.hash, "seed {seed}");
            for (ca, cb) in a.world().clients().iter().zip(b.world().clients()) {
                let (pa, pb) = (&ca.session.asks, &cb.session.asks);
                assert_eq!(pa.len(), pb.len(), "seed {seed}: one ask for each drawn");
                // Up to a client's first call its asks are the same; its
                // first call is a whole-row set on the key it was aimed at.
                // (Later guards read answers, which the call changed.)
                for (qa, qb) in pa.iter().zip(pb) {
                    let AskBody::Call(c) = &qa.body else {
                        assert_eq!(qa.body, qb.body, "seed {seed}");
                        continue;
                    };
                    let AskBody::Write(w) = &qb.body else { panic!("seed {seed}: {:?}", qb.body) };
                    assert_eq!(Some(&w.key), c.path.as_ref().or(c.other.as_ref()), "seed {seed}");
                    assert!(w.path.is_empty() && matches!(w.kind, ChangeKind::Set(_)), "seed {seed}: {w:?}");
                    break;
                }
            }
        }
        assert!(quiet >= 3 && drew >= 3, "seeds with no call {quiet}, with one {drew}");
    }

    /// s10, counted only if reached in the writes-only reading, is reached
    /// on `tail`'s writes-only seeds on the model's path: its counter
    /// rises with no plant on, and with the plant on the seed is caught by
    /// `answers`, a monitor of its row. No other plant has a counter.
    #[test]
    fn s10_is_reached_on_tail_writes_only_seeds() {
        for p in Plant::BUILT {
            let has = p.reached(&PathTally { repeats_tail: 1, ..PathTally::default() }).is_some();
            assert_eq!(has, Plant::IF_REACHED.contains(&p), "{}", p.id());
        }
        let cfg = Config { writes_only: true, ..Config::TAIL };
        let mut e = Exec::new(LeadWorld::<ModelPath>::new(cfg, pick()));
        let _ = run_lead_seed(&mut e, 1);
        assert!(Plant::S10.reached(&e.world().tally()).is_some_and(|n| n > 0), "{:?}", e.world().tally());
    }

    #[test]
    #[should_panic(expected = "monitor: answers")]
    fn s10_reached_on_tail_writes_only_is_caught_by_answers() {
        let cfg = Config { writes_only: true, ..Config::TAIL };
        let mut w = LeadWorld::<ModelPath>::new(cfg, pick());
        w.set_plant(Plant::S10);
        let _ = run_lead_seed(&mut Exec::new(w), 1);
    }

    /// Writes-only, on whole seeds of every configuration: the trace is the
    /// same, tick by tick, up to the first tick where the world with calls
    /// makes a call, or server code makes an ask. (Every whole seed draws a
    /// call within its first ticks, so the test above, on 2-tick seeds,
    /// holds the seeds that draw none.)
    #[test]
    fn writes_only_moves_a_seed_first_where_it_draws_a_call() {
        let ticks = |cfg: Config, seed: u64| -> Vec<(u64, bool)> {
            let mut e = Exec::new(LeadWorld::<ModelPath>::new(cfg, pick()));
            e.begin(seed, cfg.chaos);
            let mut out = Vec::new();
            for _ in 0..cfg.chaos.ticks {
                e.tick();
                let now = e.now();
                match e.world_mut().trigger(now) {
                    Some(Trigger::Crash(s, until)) => {
                        let _ = e.crash_now(s, until);
                    }
                    Some(Trigger::Cut(s, until)) => e.cut_now(s, until),
                    Some(Trigger::CutPeers(s, until)) => e.cut_peers_now(s, until),
                    None => {}
                }
                let w = e.world();
                let made = w.clients().iter().any(|c| c.session.made.calls > 0)
                    || w.sessions.iter().any(|s| !s.session.asks.is_empty());
                out.push((e.trace_value(), made));
            }
            out
        };
        for name in Config::ALL {
            let cfg = Config::named(name).expect("a configuration");
            for seed in 1..=2 {
                let (a, b) = (ticks(cfg, seed), ticks(Config { writes_only: true, ..cfg }, seed));
                assert!(b.iter().all(|t| !t.1), "{name} seed {seed}: writes-only made a call");
                let first = a.iter().position(|t| t.1).expect("a whole seed draws a call");
                let differ = a.iter().zip(&b).position(|(x, y)| x.0 != y.0);
                assert!(differ.is_some_and(|d| d >= first), "{name} seed {seed}: first call {first}, moved {differ:?}");
            }
        }
    }

    /// Writes-only makes no call, run or hand-in in any configuration: the
    /// counters the writes-only reading leaves out stay 0, but the free
    /// list's, which do not count calls.
    #[test]
    fn writes_only_makes_no_call_run_or_hand_in() {
        for name in Config::ALL {
            let cfg = Config { writes_only: true, ..Config::named(name).expect("a configuration") };
            let mut e = Exec::new(LeadWorld::<ModelPath>::new(cfg, pick()));
            for seed in 1..=2 {
                let _ = run_lead_seed(&mut e, seed);
                let (c, t) = (e.world().counters, e.world().tally());
                let none = [c.runs, c.root_runs, c.hands, c.direct, c.calls_ended, t.calls_taken, t.hands_dropped];
                assert_eq!(none, [0; 7], "{name} seed {seed}");
                for m in MINIMA.iter().filter(|m| !MINIMA_WRITES_ONLY.contains(&m.id) && m.config != "free") {
                    assert_eq!(cover_value(m.id, &c, &t), Some(0), "{name} seed {seed}: {}", m.id);
                }
                assert!(c.judged > 0, "{name} seed {seed}");
            }
        }
    }

    /// The writes-only reading's lists hold together: 19 distinct minima,
    /// 21 built plants on rows whose configurations and scripts the
    /// reading runs, and 10 scenarios. `tests/writes_only_page.rs` checks
    /// that they are the page's.
    #[test]
    fn the_writes_only_lists_hold_together() {
        use crate::lead_script::{SCENARIOS, SCRIPTS_WRITES_ONLY};
        let mut ids: Vec<&str> = MINIMA_WRITES_ONLY.to_vec();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 19);
        assert!(ids.iter().all(|i| MINIMA.iter().any(|m| m.id == *i && m.config != "calls" && m.config != "free")));
        assert!(SCRIPTS_WRITES_ONLY.iter().all(|s| SCENARIOS.contains(s)));
        let mut ps: Vec<&str> = Plant::STAGE_B.iter().map(|p| p.id()).collect();
        ps.sort_unstable();
        ps.dedup();
        assert_eq!(ps.len(), 21);
        for p in Plant::STAGE_B {
            let r = p.row().expect("a row on the page");
            assert!(Plant::BUILT.contains(&p) && p.applies(pick()), "{}", r.id);
            assert!(
                r.config.is_empty() || (Config::ALL.contains(&r.config) && r.config != "calls" && r.config != "free")
            );
            let runs = r.scenarios.iter().filter(|s| SCRIPTS_WRITES_ONLY.contains(s)).count();
            // Each runs somewhere: on its configuration, or in a script.
            assert!(!r.config.is_empty() || runs > 0, "{}", r.id);
            assert!(Plant::IF_REACHED.contains(&p) || runs == r.scenarios.len(), "{}", r.id);
        }
        assert!(Plant::IF_REACHED.iter().all(|p| Plant::STAGE_B.contains(p)));
    }

    #[test]
    fn slots_hold_several_partitions() {
        let mut n = [0u32; 2];
        for p in ["a", "b", "c", "d", "e", "f", "g", "h", "r", "s"] {
            n[ix(slot_of(p.as_bytes()))] += 1;
        }
        assert_eq!(n, [5, 5]);
    }
}
