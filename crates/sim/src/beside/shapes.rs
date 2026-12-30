//! The plain model's own codec for SHAPES's bytes: a test oracle in the
//! simulator, never shipped (the kernel's design, 3.4).
//!
//! It is written from the tables of `spec/SHAPES.md` (sections 1, 2, 3.1,
//! 4, 5.1 to 5.3, 7.5's write and 10.2's hand-in), and shares no code with
//! the `wire` crate (`tests/rules.rs` checks). The point is two readers by
//! different roads: a mistake `wire` makes should not be made here too. So
//! it is built another way on purpose. Values, changes and records are trees
//! that own their bytes. A record's body is written into a buffer of its own
//! and its length put in front; a batch is written whole and then its length
//! and checksum are added. The CRC goes one bit at a time with no table. An
//! object's keys are checked for a repeat with a sorted set. An ask's write
//! and a hand-in are each read whole into a tree first, and the tree is
//! judged against the page's laws after. The refusal codes are a list of names with their numbers,
//! typed from SHAPES 11.7's table ([`CODES`]), and `threw` is found in it
//! by its name.
//!
//! Every read is strict: SHAPES allows one form for each meaning, and a
//! read refuses any other with a [`Refused`] that names why. The names are
//! the golden files' (`crates/wire/golden`, read by `tests/plain_shapes.rs`
//! with a parser of that test's own).

use crate::num::{ix64, len32, len64};
use alloc::collections::BTreeSet;
use alloc::vec::Vec;

/// Why bytes were refused: what SHAPES makes illegal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The bytes end before the form does.
    PastEnd,
    /// A `varint` longer than its shortest form.
    LongVarint,
    /// A `varint` past the largest `u64`.
    BigVarint,
    /// A text that is not UTF-8.
    NotUtf8,
    /// Value tag 0, which is never a value (SHAPES 11.2).
    BadTag,
    /// A float (tag 6) that holds a whole number of `i32` other than -0,
    /// whose one form is tag 5 (SHAPES 4).
    IntAsFloat,
    /// A float (tag 6) that is a NaN in other bits than its one form
    /// (SHAPES 4).
    OtherNan,
    /// An int past the 32 bits SHAPES 4 gives it.
    IntTooBig,
    /// An object that names a key twice.
    DuplicateKey,
    /// A value that nests past 60 (SHAPES 1).
    TooDeep,
    /// A step whose tag is not 1 (text) or 2 (number).
    BadStep,
    /// A number step at or past 2^53 (SHAPES 5.1).
    StepTooBig,
    /// A row key with no step.
    EmptyKey,
    /// Kind bits that do not fit together, or that the form never has.
    BadKind,
    /// A kind or type a reader must understand and this one does not, or a
    /// value tag past the base set, 11 and up, whose body fits (SHAPES
    /// 11.2, 11.11).
    MustUnderstand,
    /// An outcome that is not 1 to 4, a refusal code of 0, an outcome's
    /// key with a field-path step, or an outcome 4 whose key is more than
    /// its room's one step. In an expiry, a field-path step too, or a
    /// reason that is not 1 to 4.
    BadOutcome,
    /// A last more-flags byte of 0.
    EmptyFlags,
    /// A bare mark's output slot past 4,095.
    BadSlot,
    /// A list of places past 16, or whose slots do not rise.
    BadCursor,
    /// A kind byte's bit 6 that does not match the stream's bit 63. In a
    /// hand-in, a change with bit 6 set, and in an ask, a room write with
    /// it: neither holds a mark.
    BadMark,
    /// A batch whose length is not the bytes it came in.
    BadLength,
    /// A batch whose checksum is not the CRC of what it covers.
    BadCrc,
    /// A batch whose entry kind is not 0 (records).
    BadEntryKind,
    /// Bytes left after a batch's last record, or after a hand-in's last
    /// change.
    Trailing,
    /// A guard kind that no guard has.
    BadGuard,
    /// A write's ttl of 0 or past 2^53 - 1, or on a change that is not an
    /// update with no `at` (SHAPES 7.5 field 20).
    BadTtl,
    /// An op kind that no op has, a bounds byte that names no bound or one
    /// past `max`, an op on a change that is not an update with no `at`, or
    /// a touch not in its form (SHAPES 7.5 field 16). In a hand-in, a touch:
    /// a hand-in holds none.
    BadOp,
    /// A room write not in its form (spec/SURFACE.md 5.9). In a hand-in, a
    /// room write: a hand-in holds none.
    BadRoom,
    /// A position's epoch past the version's split (SHAPES 3.1, 3.2).
    EpochTooBig,
    /// A position's sequence past the version's split (SHAPES 3.1, 3.2).
    SeqTooBig,
    /// A hand-in whose own fields do not fit (SHAPES 10.2): an outcome that
    /// is not 0 to 2, a refusal code of 0 or one SHAPES 11.7 does not name,
    /// a change after a refusal code other than `threw`, a change's number
    /// of 0 or not above the one before it, or group "none" with outcome 0
    /// or with a change.
    BadHand,
}

/// One step of a key (SHAPES 5.1 field 2): a text or a number below 2^53.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Text(Vec<u8>),
    Number(u64),
}

/// A value (SHAPES 4), as a tree. An object keeps its keys in the order
/// written. A text holds its UTF-8.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Null,
    Undefined,
    Bool(bool),
    Int(i32),
    /// A float's bits, as `f64::to_bits` gives them.
    Float(u64),
    Text(Vec<u8>),
    Object(Vec<(Vec<u8>, Value)>),
    Array(Vec<Value>),
    Bytes(Vec<u8>),
}

/// A change's type (SHAPES 5.1 field 1): 0 update, 1 insert, 2 remove.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    Update,
    Insert,
    Remove,
}

/// A change (SHAPES 5.1): its type, the row key's steps, the field path's
/// steps, `at`, and the value (none on a remove).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub ty: Type,
    pub rows: Vec<Step>,
    pub path: Vec<Step>,
    pub at: Option<Step>,
    pub value: Option<Value>,
}

/// What a record with no change says (SHAPES 5.2 field 11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 1: a resent attempt's refusal, with its code (never 0).
    Refusal(u8),
    /// 2: a remove of nothing.
    Nothing,
    /// 3: a call taken.
    CallTaken,
    /// 4: a room write that made no record (since slice 4's room writes).
    RoomNothing,
}

/// Why fero removed a row (SHAPES 5.2 field 11 of record kind 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Ttl,
    Max,
    Where,
    Session,
}

/// The reasons in the page's order: the first is 1, the last 4.
const REASONS: [Reason; 4] = [Reason::Ttl, Reason::Max, Reason::Where, Reason::Session];

/// A record's stream, number and floor (SHAPES 5.2 fields 5 to 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numbers {
    pub stream: u64,
    pub number: u64,
    pub floor: u64,
}

/// What a record holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    /// Record kind 0.
    Change(Change),
    /// Record kind 1: the row key, and the outcome.
    Outcome(Vec<Step>, Outcome),
    /// Record kind 2: a bare mark, and its output slot.
    Mark(u16),
    /// Record kind 3: an expiry, the row it removes whole, and why.
    Expiry(Vec<Step>, Reason),
    /// Record kind 5 or 6, which a reader may skip: its bytes after the
    /// slot sequence are the tail.
    Skipped(u8),
}

/// A record in the log (SHAPES 5.2). `numbers` is none only for a kind a
/// reader skips. `more` holds the more-flags bytes; `tail` the bytes after
/// the fields this reader knows, up to the record's length. `mark` is bit 6
/// of the kind byte: the stream and number are a deriver reader's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub seq: u64,
    pub more: Vec<u8>,
    pub numbers: Option<Numbers>,
    pub mark: bool,
    pub body: Body,
    pub tail: Vec<u8>,
}

/// A batch's head (SHAPES 5.3 fields 2, 3, 5 and 6; field 7, the entry
/// kind, is always 0 here, and fields 1 and 8 are worked out).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    pub resource: [u8; 16],
    pub group: u16,
    pub term: u64,
    pub base: u64,
    pub time: u64,
}

/// A position (SHAPES 3.1): an epoch and a sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub epoch: u64,
    pub seq: u64,
}

/// A write's guard (SHAPES 7.5 field 15).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Guard {
    None,
    Version(Position),
    Equals(Value),
    Absent,
    Present,
    Lock(Vec<u8>, Position),
    Expired,
}

/// A write's op (SHAPES 7.5 field 16): what the leader does with the
/// change's value and the value there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Max,
    Min,
    /// An add held between a lowest and a highest value, either left out,
    /// never both.
    Bounded(Option<Value>, Option<Value>),
    Merge,
    /// No operand: the row stays as it is and gets a new end.
    Touch,
}

/// One write of an ask (SHAPES 7.5 fields 14 to 16 and 20): its change, its
/// guard, bit 6 of its kind byte, a deriver's mark, and what its more flags
/// say: its ttl in milliseconds, its op, and whether it is a room write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskWrite {
    pub change: Change,
    pub guard: Guard,
    pub mark: bool,
    pub ttl: Option<u64>,
    pub op: Option<Op>,
    pub room: bool,
}

impl AskWrite {
    /// A write with no more flags: no ttl, no op, no room, no mark.
    #[must_use]
    pub fn plain(change: Change, guard: Guard) -> AskWrite {
        AskWrite { change, guard, mark: false, ttl: None, op: None, room: false }
    }
}

/// How one turn of an ask's app code ended (SHAPES 10.2 fields 3 to 5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Turn {
    /// Outcome 0: the handler goes on. Neither field 4 nor field 5.
    Goes,
    /// Outcome 1: the handler or the rule ended, with its return value.
    Ended(Value),
    /// Outcome 2: the app code refused, with its code and its reason.
    Refused(u8, Value),
}

/// A hand-in (SHAPES 10.2): what one turn of one ask's app code hands
/// down. `group` is field 1 as its 18 bytes, the resource id and then the
/// group number; all zero is group "none". `link` and `ask` name the ask it
/// answers. `whole` is field 3's bit 7 (since slice 4's batches): the
/// hand-in is taken whole or not at all, and field 7, its count of checks,
/// follows field 5. `places` is field 8 (bit 6, spec/METHODS.md pick 20):
/// where the ask's own asks to other groups wrote, on an end alone; an
/// empty list says that they wrote more than it names. Each change is its
/// number in the run, then one write as an ask holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandIn {
    pub group: [u8; 18],
    pub link: u32,
    pub ask: u64,
    pub whole: bool,
    pub turn: Turn,
    pub places: Option<Vec<(u16, Position)>>,
    pub changes: Vec<(u64, AskWrite)>,
}

/// SHAPES 11.7's refusal codes: each number with its name, row by row of
/// the page's table, 77 in all. 0 is not among them: it means done.
/// `tests/plain_shapes.rs` reads the page's table and holds this list to
/// it.
pub const CODES: [(u8, &str); 77] = [
    // 1 to 49: fix the call.
    (1, "invalid-key"),
    (2, "unencodable"),
    (3, "bad-key"),
    (4, "bad-path"),
    (5, "bad-shape"),
    (6, "bad-name"),
    (7, "bad-arg"),
    (8, "field-ttl"),
    (9, "bad-target"),
    (10, "bad-position"),
    (11, "too-large"),
    (12, "room-too-large"),
    (13, "cross-partition"),
    (14, "no-rows"),
    (15, "absent-row"),
    (16, "absent-path"),
    (17, "sparse-hole"),
    (18, "schema"),
    (19, "invalid"),
    (20, "methods-only"),
    (21, "forbidden"),
    (22, "no-such-method"),
    (23, "derived"),
    (24, "too-many-outputs"),
    (25, "stale-client"),
    (26, "no-undo"),
    // 50 to 69: an expected answer.
    (50, "conflict"),
    (51, "fenced"),
    (52, "rule"),
    (53, "rule-threw"),
    (54, "rule-timeout"),
    (55, "call-diverged"),
    (56, "threw"),
    (57, "locked"),
    (58, "limited"),
    (59, "no-answerer"),
    (60, "lapsed"),
    // 70 to 89: not now.
    (70, "read-only"),
    (71, "disk-full"),
    (72, "backpressure"),
    (73, "too-many-views"),
    (74, "too-many-keys"),
    (75, "busy"),
    // 90 to 99: it may have committed.
    (90, "timeout"),
    (91, "unknown"),
    (92, "closed"),
    (93, "restored"),
    // 100 to 119: a read threw, or a link ended.
    (100, "not-held"),
    (101, "not-ready"),
    (102, "ended"),
    (103, "aborted"),
    (104, "expired"),
    (105, "bad-cursor"),
    (106, "redeployed"),
    (107, "view-too-big"),
    (108, "scan-lost"),
    (109, "schema-changed"),
    // 120 to 139: at open, to an admin, or in health.
    (120, "config"),
    (121, "config-differs"),
    (122, "dir-held"),
    (123, "wrong-project"),
    (124, "wrong-cluster"),
    (125, "bucket-collision"),
    (126, "no-server-here"),
    (127, "unbound"),
    (128, "admin-only"),
    (129, "dir-condemned"),
    (130, "group-tainted"),
    (131, "dir-version"),
    (132, "journal-unreadable"),
    // 140 to 159: inside fero only.
    (140, "no-leader"),
    (141, "moved"),
    (142, "retry"),
    (143, "end"),
    (144, "gap"),
    (145, "stale-attempt"),
    (146, "empty"),
];

/// The name SHAPES 11.7 gives a refusal code, if it names it.
#[must_use]
pub fn code_name(code: u8) -> Option<&'static str> {
    CODES.iter().find(|(number, _)| *number == code).map(|(_, name)| *name)
}

/// SHAPES 1: a value nests at most this deep.
const DEEPEST: u32 = 60;
/// SHAPES 5.1: a number step is below this.
const STEP_LIMIT: u64 = 1 << 53;
/// SHAPES 2: there are 4,096 slots.
const SLOTS: u64 = 4096;
/// SHAPES 5.3: fields 1 to 8 are this many bytes.
const HEAD_BYTES: u64 = 51;
/// SHAPES 3.2's draft split (question 7): a version holds an epoch below
/// this and a sequence below the next, so a position does too (3.1).
const EPOCHS: u64 = 1 << 16;
const SEQS: u64 = 1 << 47;
/// SHAPES 10.2 field 3's bit 7: a hand-in taken whole.
const WHOLE: u8 = 0x80;

/// Its bit 6: field 8, the places, follows field 5.
const PLACED: u8 = 0x40;

// The kind byte (SHAPES 5.2 field 2).
const HAS_AT: u8 = 0x20;
const HAS_MARK: u8 = 0x40;
const HAS_MORE: u8 = 0x80;

// An ask's write's more-flags byte (SHAPES 5.2 field 3, 7.5 field 14).
const MORE_TTL: u8 = 0x01;
const MORE_OP: u8 = 0x20;
const MORE_ROOM: u8 = 0x40;
/// The more-flags bytes a write may have: a ttl, an op, both, or a room
/// write alone.
const MORE_OF_A_WRITE: [u8; 4] = [MORE_TTL, MORE_OP, MORE_TTL | MORE_OP, MORE_ROOM];
/// SHAPES 7.5 field 20: a ttl is 1 to this, in milliseconds.
const LONGEST_TTL: u64 = (1 << 53) - 1;

/// The kind byte's parts.
#[derive(Clone, Copy, Debug)]
struct Kind {
    ty: u8,
    record: u8,
    at: bool,
    mark: bool,
    more: bool,
}

fn kind_of(b: u8) -> Kind {
    Kind { ty: b & 3, record: (b >> 2) & 7, at: b & HAS_AT != 0, mark: b & HAS_MARK != 0, more: b & HAS_MORE != 0 }
}

fn type_of(code: u8) -> Result<Type, Refused> {
    match code {
        0 => Ok(Type::Update),
        1 => Ok(Type::Insert),
        2 => Ok(Type::Remove),
        _ => Err(Refused::MustUnderstand),
    }
}

fn type_code(t: Type) -> u8 {
    match t {
        Type::Update => 0,
        Type::Insert => 1,
        Type::Remove => 2,
    }
}

/// A strict reader over bytes. Each read moves past what it took.
#[derive(Clone, Debug)]
pub struct Reader<'a> {
    bytes: &'a [u8],
    at: u64,
}

impl<'a> Reader<'a> {
    #[must_use]
    pub fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader { bytes, at: 0 }
    }

    /// How many bytes are left.
    #[must_use]
    pub fn left(&self) -> u64 {
        len64(self.bytes) - self.at
    }

    /// The next `n` bytes.
    fn take(&mut self, n: u64) -> Result<&'a [u8], Refused> {
        if n > self.left() {
            return Err(Refused::PastEnd);
        }
        let from = self.at;
        self.at += n;
        Ok(&self.bytes[ix64(from)..ix64(self.at)])
    }

    fn byte(&mut self) -> Result<u8, Refused> {
        Ok(self.take(1)?[0])
    }

    /// A whole number of `n` bytes, least significant first.
    fn fixed(&mut self, n: u64) -> Result<u64, Refused> {
        let b = self.take(n)?;
        Ok(b.iter().rev().fold(0u64, |v, x| (v << 8) | u64::from(*x)))
    }

    /// SHAPES 1 `u16`.
    pub fn u16(&mut self) -> Result<u16, Refused> {
        let lo = self.byte()?;
        let hi = self.byte()?;
        Ok(u16::from_le_bytes([lo, hi]))
    }

    /// SHAPES 1 `u32`.
    pub fn u32(&mut self) -> Result<u32, Refused> {
        let v = self.fixed(4)?;
        Ok(u32::try_from(v).expect("four bytes fit 32 bits"))
    }

    /// SHAPES 1 `u64`.
    pub fn u64(&mut self) -> Result<u64, Refused> {
        self.fixed(8)
    }

    /// SHAPES 1 `varint`: seven bits a byte, low first, the shortest form
    /// only, below 2^64.
    pub fn varint(&mut self) -> Result<u64, Refused> {
        let mut v = 0u64;
        let mut shift = 0u32;
        loop {
            let b = self.byte()?;
            let bits = u64::from(b & 0x7f);
            if shift == 63 && bits > 1 {
                return Err(Refused::BigVarint);
            }
            v |= bits << shift;
            if b & 0x80 == 0 {
                // A last byte of 0 after another adds nothing: a longer form.
                if b == 0 && shift > 0 {
                    return Err(Refused::LongVarint);
                }
                return Ok(v);
            }
            shift += 7;
            if shift > 63 {
                return Err(Refused::BigVarint);
            }
        }
    }

    /// A whole number through zigzag: 0, -1, 1, -2, ... as 0, 1, 2, 3, ...
    pub fn int(&mut self) -> Result<i64, Refused> {
        let z = self.varint()?;
        let half = i64::try_from(z / 2).expect("half of a u64 fits an i64");
        Ok(if z % 2 == 0 { half } else { -half - 1 })
    }

    /// SHAPES 1 `bytes`: a `varint` length, then the bytes.
    pub fn bytes(&mut self) -> Result<Vec<u8>, Refused> {
        let n = self.varint()?;
        Ok(self.take(n)?.to_vec())
    }

    /// SHAPES 1 `text`: as `bytes`, and UTF-8.
    pub fn text(&mut self) -> Result<Vec<u8>, Refused> {
        let b = self.bytes()?;
        if core::str::from_utf8(&b).is_err() {
            return Err(Refused::NotUtf8);
        }
        Ok(b)
    }

    /// SHAPES 3.1: a position, its epoch then its sequence.
    pub fn position(&mut self) -> Result<Position, Refused> {
        let epoch = self.varint()?;
        let seq = self.varint()?;
        if epoch >= EPOCHS {
            return Err(Refused::EpochTooBig);
        }
        if seq >= SEQS {
            return Err(Refused::SeqTooBig);
        }
        Ok(Position { epoch, seq })
    }

    /// SHAPES 4: one value.
    pub fn value(&mut self) -> Result<Value, Refused> {
        self.value_in(0)
    }

    /// A value inside `around` objects and arrays.
    fn value_in(&mut self, around: u32) -> Result<Value, Refused> {
        let tag = self.byte()?;
        if (tag == 8 || tag == 9) && around >= DEEPEST {
            return Err(Refused::TooDeep);
        }
        match tag {
            1 => Ok(Value::Null),
            2 => Ok(Value::Undefined),
            3 => Ok(Value::Bool(false)),
            4 => Ok(Value::Bool(true)),
            5 => {
                let n = self.int()?;
                Ok(Value::Int(i32::try_from(n).map_err(|_| Refused::IntTooBig)?))
            }
            6 => {
                let bits = self.u64()?;
                float_form(bits)?;
                Ok(Value::Float(bits))
            }
            7 => Ok(Value::Text(self.text()?)),
            8 => {
                let n = self.varint()?;
                let mut seen = BTreeSet::new();
                let mut fields = Vec::new();
                for _ in 0..n {
                    let k = self.text()?;
                    if !seen.insert(k.clone()) {
                        return Err(Refused::DuplicateKey);
                    }
                    fields.push((k, self.value_in(around + 1)?));
                }
                Ok(Value::Object(fields))
            }
            9 => {
                let n = self.varint()?;
                let mut items = Vec::new();
                for _ in 0..n {
                    items.push(self.value_in(around + 1)?);
                }
                Ok(Value::Array(items))
            }
            10 => Ok(Value::Bytes(self.bytes()?)),
            0 => Err(Refused::BadTag),
            _ => {
                // Past the base set (SHAPES 11.2): a length, then a body
                // that no layout reads yet. Every value tag must be
                // understood, so once the body is there it is refused.
                let n = self.varint()?;
                self.take(n)?;
                Err(Refused::MustUnderstand)
            }
        }
    }

    /// One step: a tag, then a text or a number below 2^53.
    fn step(&mut self) -> Result<Step, Refused> {
        match self.byte()? {
            1 => Ok(Step::Text(self.text()?)),
            2 => {
                let n = self.varint()?;
                if n >= STEP_LIMIT {
                    return Err(Refused::StepTooBig);
                }
                Ok(Step::Number(n))
            }
            _ => Err(Refused::BadStep),
        }
    }

    /// A list of steps: a `varint` count, then the steps.
    fn steps(&mut self) -> Result<Vec<Step>, Refused> {
        let n = self.varint()?;
        let mut out = Vec::new();
        for _ in 0..n {
            out.push(self.step()?);
        }
        Ok(out)
    }

    /// A key's first list, the row key: at least one step.
    fn row_key(&mut self) -> Result<Vec<Step>, Refused> {
        let rows = self.steps()?;
        if rows.is_empty() {
            return Err(Refused::EmptyKey);
        }
        Ok(rows)
    }

    /// The change after its kind byte (SHAPES 5.1 fields 2 to 4).
    fn change_after(&mut self, k: Kind) -> Result<Change, Refused> {
        let ty = type_of(k.ty)?;
        let rows = self.row_key()?;
        let path = self.steps()?;
        let at = if k.at { Some(self.step()?) } else { None };
        let value = if ty == Type::Remove { None } else { Some(self.value()?) };
        Ok(Change { ty, rows, path, at, value })
    }

    /// A change on its own: its kind byte, then the change. The kind byte
    /// holds only the type and `at`: a change alone is record kind 0 with
    /// no mark and no more flags.
    pub fn change(&mut self) -> Result<Change, Refused> {
        let k = kind_of(self.byte()?);
        type_of(k.ty)?;
        if k.record != 0 || k.mark || k.more {
            return Err(Refused::BadKind);
        }
        self.change_after(k)
    }

    /// The outcome of a record with no change (SHAPES 5.2 field 11): its
    /// key, with no field-path step, then the outcome. Outcome 4's key is a
    /// room, one step.
    pub fn outcome(&mut self) -> Result<(Vec<Step>, Outcome), Refused> {
        let rows = self.row_key()?;
        if self.varint()? != 0 {
            return Err(Refused::BadOutcome);
        }
        let o = match self.byte()? {
            1 => match self.byte()? {
                0 => return Err(Refused::BadOutcome),
                code => Outcome::Refusal(code),
            },
            2 => Outcome::Nothing,
            3 => Outcome::CallTaken,
            4 => Outcome::RoomNothing,
            _ => return Err(Refused::BadOutcome),
        };
        if o == Outcome::RoomNothing && rows.len() > 1 {
            return Err(Refused::BadOutcome);
        }
        Ok((rows, o))
    }

    /// An expiry's field 11 (SHAPES 5.2, record kind 3): the key of the row
    /// it removes, with no field-path step, then its reason.
    fn expiry(&mut self) -> Result<(Vec<Step>, Reason), Refused> {
        let rows = self.row_key()?;
        let path = self.steps()?;
        let nth = u64::from(self.byte()?);
        let reason = REASONS.iter().zip(1u64..).find(|(_, code)| *code == nth).map(|(why, _)| *why);
        match reason {
            Some(why) if path.is_empty() => Ok((rows, why)),
            _ => Err(Refused::BadOutcome),
        }
    }

    /// A bare mark's output slot (SHAPES 5.2 field 11, 7.5 field 14).
    fn output_slot(&mut self) -> Result<u16, Refused> {
        let slot = self.u16()?;
        if u64::from(slot) >= SLOTS {
            return Err(Refused::BadSlot);
        }
        Ok(slot)
    }

    /// One record (SHAPES 5.2): its length, then every field read inside
    /// that length.
    pub fn record(&mut self) -> Result<Record, Refused> {
        let n = self.varint()?;
        let mut r = Reader::new(self.take(n)?);
        let k = kind_of(r.byte()?);
        // Change type 3 must be understood in a record of any kind, a kind
        // a reader may skip included (SHAPES 11.11 rule 3).
        type_of(k.ty)?;
        // An expiry has one kind byte: a remove, with no other bit set.
        if k.record == 3 && (k.ty != 2 || k.at || k.mark || k.more) {
            return Err(Refused::BadKind);
        }
        let mut more = Vec::new();
        while k.more && more.last().is_none_or(|b| b & HAS_MORE != 0) {
            more.push(r.byte()?);
        }
        if more.last() == Some(&0) {
            return Err(Refused::EmptyFlags);
        }
        let seq = r.varint()?;
        if k.record == 5 || k.record == 6 {
            let tail = r.take(r.left())?.to_vec();
            return Ok(Record { seq, more, numbers: None, mark: k.mark, body: Body::Skipped(k.record), tail });
        }
        if k.record > 3 {
            return Err(Refused::MustUnderstand);
        }
        let plain = k.ty == 0 && !k.at;
        if (k.record == 1 && !plain) || (k.record == 2 && (!plain || !k.mark)) {
            return Err(Refused::BadKind);
        }
        let numbers = Numbers { stream: r.u64()?, number: r.varint()?, floor: r.varint()? };
        // Bit 6 says the stream is a deriver reader's: bit 63 set.
        if k.mark != (numbers.stream >> 63 == 1) {
            return Err(Refused::BadMark);
        }
        let body = match k.record {
            0 => Body::Change(r.change_after(k)?),
            1 => r.outcome().map(|(rows, o)| Body::Outcome(rows, o))?,
            2 => Body::Mark(r.output_slot()?),
            _ => r.expiry().map(|(rows, why)| Body::Expiry(rows, why))?,
        };
        let tail = r.take(r.left())?.to_vec();
        Reader::new(&tail).more_fields(more.first().copied().unwrap_or(0))?;
        Ok(Record { seq, more, numbers: Some(numbers), mark: k.mark, body, tail })
    }

    /// A record's tail by its more flags (SHAPES 5.2), read as `wire` reads
    /// it: bit 0's end, never 0 (field 12), bit 2's lock (field 13), then
    /// bit 0's length, 1 to [`LONGEST_TTL`] (field 15); else `BadTtl`.
    fn more_fields(mut self, flags: u8) -> Result<(), Refused> {
        if flags & 0x01 != 0 && self.varint()? == 0 {
            return Err(Refused::BadTtl);
        }
        let _lock = if flags & 0x04 != 0 { Some((self.text()?, self.position()?)) } else { None };
        let past = |why| if why == Refused::PastEnd { Refused::BadTtl } else { why };
        let length = if flags & 0x01 != 0 { self.varint().map_err(past)? } else { 1 };
        (1..=LONGEST_TTL).contains(&length).then_some(()).ok_or(Refused::BadTtl)
    }

    /// One write of an ask (SHAPES 7.5 fields 14 to 16 and 20): the kind
    /// byte, with bit 6 for a deriver's write; one more-flags byte when bit
    /// 7 is set; the change; the guard; the ttl, then the op, each when its
    /// flag is set. As a hand-in is, it is read whole first and judged
    /// after ([`ask_write_fault`]).
    pub fn ask_write(&mut self) -> Result<AskWrite, Refused> {
        let k = kind_of(self.byte()?);
        type_of(k.ty)?;
        // An ask's write is a data change.
        if k.record != 0 {
            return Err(Refused::BadKind);
        }
        let more = if k.more { Some(self.byte()?) } else { None };
        if more.is_some_and(|m| !MORE_OF_A_WRITE.contains(&m)) {
            return Err(Refused::BadKind);
        }
        let has = |flag: u8| more.is_some_and(|m| m & flag != 0);
        let change = self.change_after(k)?;
        let guard = match self.byte()? {
            0 => Guard::None,
            1 => Guard::Version(self.position()?),
            2 => Guard::Equals(self.value()?),
            3 => Guard::Absent,
            4 => Guard::Present,
            5 => {
                let name = self.text()?;
                Guard::Lock(name, self.position()?)
            }
            6 => Guard::Expired,
            _ => return Err(Refused::BadGuard),
        };
        let ttl = if has(MORE_TTL) { Some(self.varint()?) } else { None };
        let op = if has(MORE_OP) { Some(self.op()?) } else { None };
        let write = AskWrite { change, guard, mark: k.mark, ttl, op, room: has(MORE_ROOM) };
        match ask_write_fault(&write) {
            Some(why) => Err(why),
            None => Ok(write),
        }
    }

    /// A write's op (SHAPES 7.5 field 16): its kind, and for an add with
    /// bounds a byte that says which follow, then each as a value, the
    /// lowest first.
    fn op(&mut self) -> Result<Op, Refused> {
        match self.byte()? {
            1 => Ok(Op::Add),
            2 => Ok(Op::Max),
            3 => Ok(Op::Min),
            4 => match self.byte()? {
                1 => Ok(Op::Bounded(Some(self.value()?), None)),
                2 => Ok(Op::Bounded(None, Some(self.value()?))),
                3 => {
                    let lowest = self.value()?;
                    Ok(Op::Bounded(Some(lowest), Some(self.value()?)))
                }
                _ => Err(Refused::BadOp),
            },
            5 => Ok(Op::Merge),
            6 => Ok(Op::Touch),
            _ => Err(Refused::BadOp),
        }
    }

    /// A bare mark as an ask's item (SHAPES 7.5 field 14): its kind byte,
    /// record kind 2 with bit 6 and nothing else, then its output slot.
    /// Change type 3 must be understood here too (SHAPES 11.11 rule 3).
    pub fn ask_mark(&mut self) -> Result<u16, Refused> {
        let b = self.byte()?;
        type_of(kind_of(b).ty)?;
        if b != (2 << 2) | HAS_MARK {
            return Err(Refused::BadKind);
        }
        self.output_slot()
    }
}

/// CRC-32/IEEE (SHAPES 1 `crc`), one bit at a time: the reflected
/// polynomial 0xedb88320, starting from all ones and inverted at the end.
#[must_use]
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut c = u32::MAX;
    for b in bytes {
        c ^= u32::from(*b);
        for _ in 0..8 {
            c = if c & 1 == 1 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 };
        }
    }
    !c
}

/// SHAPES 2: a partition step's payload hashed by FNV-1a 64; its low 12
/// bits are its slot.
#[must_use]
pub fn slot(payload: &[u8]) -> u16 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in payload {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    u16::try_from(h % SLOTS).expect("below 4,096")
}

/// One batch (SHAPES 5.3), from one Raft entry's bytes. In order: the
/// length against the bytes and against an empty batch's, the checksum,
/// the head, then each record.
pub fn read_batch(entry: &[u8]) -> Result<(Head, Vec<Record>), Refused> {
    let mut r = Reader::new(entry);
    let length = r.u32()?;
    if u64::from(length) != len64(entry) || len64(entry) < HEAD_BYTES + 4 {
        return Err(Refused::BadLength);
    }
    let covered = len64(entry) - 4;
    let mut sum = Reader::new(&entry[ix64(covered)..]);
    if sum.u32()? != crc32(&entry[..ix64(covered)]) {
        return Err(Refused::BadCrc);
    }
    let mut r = Reader::new(&entry[4..ix64(covered)]);
    let mut resource = [0u8; 16];
    resource.copy_from_slice(r.take(16)?);
    let group = r.u16()?;
    let term = r.u64()?;
    let base = r.u64()?;
    let time = r.u64()?;
    if r.byte()? != 0 {
        return Err(Refused::BadEntryKind);
    }
    let count = r.u32()?;
    let mut records = Vec::new();
    for _ in 0..count {
        records.push(r.record()?);
    }
    if r.left() != 0 {
        return Err(Refused::Trailing);
    }
    Ok((Head { resource, group, term, base, time }, records))
}

/// What the page's laws find wrong in a write read whole, if anything. A
/// room write (spec/SURFACE.md 5.9) takes no mark; it is an update or a
/// remove of the room's one step, with no field path, no `at` and no guard,
/// and an update's value is an object of the rows. A ttl (SHAPES 7.5 field
/// 20) is on an update with no `at`, and is 1 to 2^53 - 1. An op (field 16)
/// is on an update with no `at`, and a touch's change is the whole row and
/// the value `undefined`.
#[must_use]
pub fn ask_write_fault(w: &AskWrite) -> Option<Refused> {
    let c = &w.change;
    if w.room {
        if w.mark {
            return Some(Refused::BadMark);
        }
        let rows_or_none = match c.ty {
            Type::Update => matches!(c.value, Some(Value::Object(_))),
            Type::Insert => false,
            Type::Remove => true,
        };
        let whole = matches!(c.rows[..], [_]) && c.path.is_empty() && c.at.is_none();
        return (!(rows_or_none && whole && w.guard == Guard::None)).then_some(Refused::BadRoom);
    }
    let sets = c.ty == Type::Update && c.at.is_none();
    if w.ttl.is_some_and(|ms| !sets || !(1..=LONGEST_TTL).contains(&ms)) {
        return Some(Refused::BadTtl);
    }
    let fits = match &w.op {
        None => true,
        Some(Op::Touch) => sets && c.path.is_empty() && c.value == Some(Value::Undefined),
        Some(_) => sets,
    };
    (!fits).then_some(Refused::BadOp)
}

/// One hand-in (SHAPES 10.2), from bytes that hold one and nothing else.
/// It goes in two steps. First the bytes are read whole into a tree, field
/// by field in the table's order; only what stops that read is refused
/// there: an outcome that says no field layout, a part that does not read,
/// or bytes left over. Then the tree is judged against the page's laws
/// ([`hand_in_fault`]). So bytes that hold two faults may be refused by
/// the name of the later one; a golden file holds one.
pub fn read_hand_in(bytes: &[u8]) -> Result<HandIn, Refused> {
    let mut r = Reader::new(bytes);
    let mut group = [0u8; 18];
    group.copy_from_slice(r.take(18)?);
    let link = r.u32()?;
    let ask = r.varint()?;
    // The outcome's low bits say which of fields 4 and 5 follow it; bit 7
    // says the hand-in is taken whole, bit 6 that places follow.
    let byte = r.byte()?;
    let whole = byte & WHOLE != 0;
    let turn = match byte & !(WHOLE | PLACED) {
        0 => Turn::Goes,
        1 => Turn::Ended(r.value()?),
        2 => {
            let code = r.byte()?;
            Turn::Refused(code, r.value()?)
        }
        _ => return Err(Refused::BadHand),
    };
    // Field 8: a count, then each slot and its position. A count past the
    // bytes ends in a refusal, as the changes' does.
    let mut places = None;
    if byte & PLACED != 0 {
        if !matches!(turn, Turn::Ended(_)) {
            return Err(Refused::BadHand);
        }
        let mut list = Vec::new();
        for _ in 0..r.varint()? {
            list.push((r.u16()?, r.position()?));
        }
        places = Some(list);
    }
    // Field 7, a whole hand-in's count of checks, after fields 4, 5 and 8.
    // Slice 4's A9 draws a check's kinds; until then no check reads, so a
    // count above 0 is refused.
    if whole && r.varint()? != 0 {
        return Err(Refused::BadHand);
    }
    // The count is always there. A change takes a byte at least, so a
    // count past the bytes ends in a refusal.
    let count = r.varint()?;
    let mut changes = Vec::new();
    for _ in 0..count {
        let number = r.varint()?;
        changes.push((number, r.ask_write()?));
    }
    if r.left() != 0 {
        return Err(Refused::Trailing);
    }
    let hand = HandIn { group, link, ask, whole, turn, places, changes };
    match hand_in_fault(&hand) {
        Some(why) => Err(why),
        None => Ok(hand),
    }
}

/// What SHAPES 10.2's laws find wrong in a hand-in read whole, if
/// anything. The laws: a refusal's code is one SHAPES 11.7 names, so never
/// 0, which means done; only `threw` comes with changes, so after any other
/// code there is none; the numbers in the run start at 1 and rise; a
/// hand-in holds no mark, no room write (spec/SURFACE.md 5.9) and no touch
/// (spec/SURFACE.md 5.13 pick 7); group "none", all 18 bytes zero, hands
/// down only an end, with no change, and is never taken whole; and only an
/// end names places, at most 16, their slots below 4,096 and rising.
#[must_use]
pub fn hand_in_fault(h: &HandIn) -> Option<Refused> {
    if let Some(places) = &h.places {
        if !matches!(h.turn, Turn::Ended(_)) {
            return Some(Refused::BadHand);
        }
        if places.iter().any(|(slot, _)| *slot >= 4096) {
            return Some(Refused::BadSlot);
        }
        if places.len() > 16 || places.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
            return Some(Refused::BadCursor);
        }
    }
    if let Turn::Refused(code, _) = &h.turn {
        match code_name(*code) {
            // A code the page does not name, 0 among them.
            None => return Some(Refused::BadHand),
            Some("threw") => {}
            // Any other name: no changes follow it.
            Some(_) if !h.changes.is_empty() => return Some(Refused::BadHand),
            Some(_) => {}
        }
    }
    // The first number is 1 or more, and each later one is above the one
    // before it, so none is 0.
    let numbers: Vec<u64> = h.changes.iter().map(|(number, _)| *number).collect();
    if numbers.first() == Some(&0) || numbers.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Some(Refused::BadHand);
    }
    if h.changes.iter().any(|(_, write)| write.mark) {
        return Some(Refused::BadMark);
    }
    if h.changes.iter().any(|(_, write)| write.room) {
        return Some(Refused::BadRoom);
    }
    if h.changes.iter().any(|(_, write)| write.op == Some(Op::Touch)) {
        return Some(Refused::BadOp);
    }
    let none = h.group.iter().all(|b| *b == 0);
    if none && (h.turn == Turn::Goes || !h.changes.is_empty() || h.whole) {
        return Some(Refused::BadHand);
    }
    None
}

/// SHAPES 1 `u16`, least significant byte first.
pub fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// SHAPES 1 `u32`.
pub fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// SHAPES 1 `u64`.
pub fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// SHAPES 1 `varint`, in its shortest form.
pub fn put_varint(out: &mut Vec<u8>, v: u64) {
    let mut rest = v;
    while rest >= 0x80 {
        out.push(u8::try_from(rest % 0x80).expect("below 128") | 0x80);
        rest /= 0x80;
    }
    out.push(u8::try_from(rest).expect("below 128"));
}

/// A whole number through zigzag.
pub fn put_int(out: &mut Vec<u8>, n: i64) {
    let z = if n >= 0 { n.unsigned_abs() * 2 } else { (n.unsigned_abs() - 1) * 2 + 1 };
    put_varint(out, z);
}

/// SHAPES 1 `bytes`.
pub fn put_bytes(out: &mut Vec<u8>, b: &[u8]) {
    put_varint(out, len64(b));
    out.extend_from_slice(b);
}

/// SHAPES 3.1: a position.
pub fn put_position(out: &mut Vec<u8>, p: Position) {
    put_varint(out, p.epoch);
    put_varint(out, p.seq);
}

/// The NaN's one form (SHAPES 4).
const NAN_BITS: u64 = 0x7ff8_0000_0000_0000;

/// Whether a float's bits are its one form (SHAPES 4): a NaN only in its
/// one form, and a whole number of `i32` only as -0. Read here by another
/// road than `wire`'s masks, and with no float, which the simulator never
/// holds: the number is its significand times a power of two, whole when
/// the significand divides by the power below the point.
fn float_form(bits: u64) -> Result<(), Refused> {
    let minus = bits >> 63 == 1;
    let exp = (bits >> 52) & 0x7ff;
    let frac = bits & ((1 << 52) - 1);
    if exp == 0x7ff {
        // An infinity, or a NaN.
        return if frac == 0 || bits == NAN_BITS { Ok(()) } else { Err(Refused::OtherNan) };
    }
    if exp == 0 {
        // A zero or a number below the normal ones: only 0 is whole.
        return if frac == 0 && !minus { Err(Refused::IntAsFloat) } else { Ok(()) };
    }
    // 1.frac times 2^(exp - 1023): below 1, or 2^32 and past, is no i32.
    let Some(e) = exp.checked_sub(1023).filter(|e| *e <= 31) else { return Ok(()) };
    let significand = frac | (1 << 52);
    let below = 1u64 << (52 - e);
    if !significand.is_multiple_of(below) {
        return Ok(());
    }
    let whole = significand / below;
    let fits = if minus { whole <= 1 << 31 } else { whole < 1 << 31 };
    if fits {
        Err(Refused::IntAsFloat)
    } else {
        Ok(())
    }
}

/// SHAPES 4: one value.
pub fn put_value(out: &mut Vec<u8>, v: &Value) {
    match v {
        Value::Null => out.push(1),
        Value::Undefined => out.push(2),
        Value::Bool(false) => out.push(3),
        Value::Bool(true) => out.push(4),
        Value::Int(n) => {
            out.push(5);
            put_int(out, i64::from(*n));
        }
        Value::Float(bits) => {
            out.push(6);
            for k in 0..8u32 {
                out.push(u8::try_from((bits >> (8 * k)) & 0xff).expect("one byte"));
            }
        }
        Value::Text(t) => {
            out.push(7);
            put_bytes(out, t);
        }
        Value::Object(fields) => {
            out.push(8);
            put_varint(out, len64(fields));
            for (k, f) in fields {
                put_bytes(out, k);
                put_value(out, f);
            }
        }
        Value::Array(items) => {
            out.push(9);
            put_varint(out, len64(items));
            for i in items {
                put_value(out, i);
            }
        }
        Value::Bytes(b) => {
            out.push(10);
            put_bytes(out, b);
        }
    }
}

fn put_step(out: &mut Vec<u8>, s: &Step) {
    match s {
        Step::Text(t) => {
            out.push(1);
            put_bytes(out, t);
        }
        Step::Number(n) => {
            out.push(2);
            put_varint(out, *n);
        }
    }
}

/// A list of steps: its count, then the steps. A row key's bytes, as the
/// plain model shows a row's key, are this list.
pub fn put_steps(out: &mut Vec<u8>, steps: &[Step]) {
    put_varint(out, len64(steps));
    for s in steps {
        put_step(out, s);
    }
}

/// The change after its kind byte.
fn put_change_after(out: &mut Vec<u8>, c: &Change) {
    put_steps(out, &c.rows);
    put_steps(out, &c.path);
    if let Some(s) = &c.at {
        put_step(out, s);
    }
    if let Some(v) = &c.value {
        put_value(out, v);
    }
}

/// The kind byte's bits a change gives: its type and the flag for `at`.
fn change_kind(c: &Change) -> u8 {
    type_code(c.ty) | if c.at.is_some() { HAS_AT } else { 0 }
}

/// A change on its own: its kind byte, then the change.
pub fn put_change(out: &mut Vec<u8>, c: &Change) {
    out.push(change_kind(c));
    put_change_after(out, c);
}

/// An outcome: its key, a field path of no step, then the outcome.
pub fn put_outcome(out: &mut Vec<u8>, rows: &[Step], o: Outcome) {
    put_steps(out, rows);
    put_varint(out, 0);
    match o {
        Outcome::Refusal(code) => out.extend_from_slice(&[1, code]),
        Outcome::Nothing => out.push(2),
        Outcome::CallTaken => out.push(3),
        Outcome::RoomNothing => out.push(4),
    }
}

/// An expiry's field 11: the row it removes, a field path of no step, then
/// its reason.
fn put_expiry(out: &mut Vec<u8>, rows: &[Step], why: Reason) {
    put_steps(out, rows);
    put_varint(out, 0);
    let code = REASONS.iter().zip(1u8..).find(|(r, _)| **r == why).map(|(_, code)| code);
    out.push(code.expect("every reason is in the table"));
}

/// One record: its body in a buffer of its own, then its length and the
/// body.
pub fn put_record(out: &mut Vec<u8>, r: &Record) {
    let (bits, record) = match &r.body {
        Body::Change(c) => (change_kind(c), 0),
        Body::Outcome(..) => (0, 1),
        Body::Mark(_) => (0, 2),
        Body::Expiry(..) => (type_code(Type::Remove), 3),
        Body::Skipped(k) => (0, *k),
    };
    let mut kind = bits | (record << 2);
    if r.mark {
        kind |= HAS_MARK;
    }
    if !r.more.is_empty() {
        kind |= HAS_MORE;
    }
    let mut body = Vec::new();
    body.push(kind);
    body.extend_from_slice(&r.more);
    put_varint(&mut body, r.seq);
    if let Some(n) = r.numbers {
        put_u64(&mut body, n.stream);
        put_varint(&mut body, n.number);
        put_varint(&mut body, n.floor);
    }
    match &r.body {
        Body::Change(c) => put_change_after(&mut body, c),
        Body::Outcome(rows, o) => put_outcome(&mut body, rows, *o),
        Body::Mark(slot) => put_u16(&mut body, *slot),
        Body::Expiry(rows, why) => put_expiry(&mut body, rows, *why),
        Body::Skipped(_) => {}
    }
    body.extend_from_slice(&r.tail);
    put_bytes(out, &body);
}

/// One write of an ask: the kind byte, the more-flags byte when there is a
/// flag to set, the change, the guard, the ttl, the op. It writes what it
/// is given, legal or not.
pub fn put_ask_write(out: &mut Vec<u8>, w: &AskWrite) {
    let flags = [(w.ttl.is_some(), MORE_TTL), (w.op.is_some(), MORE_OP), (w.room, MORE_ROOM)];
    let more = flags.iter().filter(|(set, _)| *set).fold(0, |byte, (_, flag)| byte | flag);
    let kind = change_kind(&w.change) | if w.mark { HAS_MARK } else { 0 };
    if more == 0 {
        out.push(kind);
    } else {
        out.push(kind | HAS_MORE);
        out.push(more);
    }
    put_change_after(out, &w.change);
    match &w.guard {
        Guard::None => out.push(0),
        Guard::Version(p) => {
            out.push(1);
            put_position(out, *p);
        }
        Guard::Equals(v) => {
            out.push(2);
            put_value(out, v);
        }
        Guard::Absent => out.push(3),
        Guard::Present => out.push(4),
        Guard::Lock(name, p) => {
            out.push(5);
            put_bytes(out, name);
            put_position(out, *p);
        }
        Guard::Expired => out.push(6),
    }
    if let Some(ms) = w.ttl {
        put_varint(out, ms);
    }
    match &w.op {
        None => {}
        Some(Op::Add) => out.push(1),
        Some(Op::Max) => out.push(2),
        Some(Op::Min) => out.push(3),
        Some(Op::Bounded(lowest, highest)) => {
            out.push(4);
            out.push(if lowest.is_some() { 1 } else { 0 } | if highest.is_some() { 2 } else { 0 });
            for bound in [lowest, highest].into_iter().flatten() {
                put_value(out, bound);
            }
        }
        Some(Op::Merge) => out.push(5),
        Some(Op::Touch) => out.push(6),
    }
}

/// A bare mark as an ask's item: the kind byte, record kind 2 with bit 6,
/// then the output slot.
pub fn put_ask_mark(out: &mut Vec<u8>, slot: u16) {
    out.push((2 << 2) | HAS_MARK);
    put_u16(out, slot);
}

/// One hand-in, whole (SHAPES 10.2): the group's 18 bytes, the ask, how
/// the turn ended (bit 7 set when it is taken whole, and then a count of 0
/// checks), the count, then each change's number and write. It writes what
/// it is given, legal or not.
pub fn put_hand_in(out: &mut Vec<u8>, h: &HandIn) {
    out.extend_from_slice(&h.group);
    put_u32(out, h.link);
    put_varint(out, h.ask);
    let bit = if h.whole { WHOLE } else { 0 } | if h.places.is_some() { PLACED } else { 0 };
    match &h.turn {
        Turn::Goes => out.push(bit),
        Turn::Ended(result) => {
            out.push(1 | bit);
            put_value(out, result);
        }
        Turn::Refused(code, reason) => {
            out.push(2 | bit);
            out.push(*code);
            put_value(out, reason);
        }
    }
    if let Some(places) = &h.places {
        put_varint(out, len64(places));
        for (slot, at) in places {
            put_u16(out, *slot);
            put_position(out, *at);
        }
    }
    if h.whole {
        put_varint(out, 0);
    }
    put_varint(out, len64(&h.changes));
    for (number, write) in &h.changes {
        put_varint(out, *number);
        put_ask_write(out, write);
    }
}

/// One batch, whole: the head and the records, then the length in front
/// and the checksum behind.
#[must_use]
pub fn put_batch(h: &Head, records: &[Record]) -> Vec<u8> {
    let mut inner = Vec::new();
    inner.extend_from_slice(&h.resource);
    put_u16(&mut inner, h.group);
    put_u64(&mut inner, h.term);
    put_u64(&mut inner, h.base);
    put_u64(&mut inner, h.time);
    inner.push(0);
    put_u32(&mut inner, len32(records));
    for r in records {
        put_record(&mut inner, r);
    }
    let length = u32::try_from(len64(&inner) + 8).expect("a batch fits 32 bits");
    let mut out = Vec::new();
    put_u32(&mut out, length);
    out.extend_from_slice(&inner);
    let sum = crc32(&out);
    put_u32(&mut out, sum);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn the_crc_check_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn varints_round_trip_and_refuse_long_forms() {
        for v in [0, 1, 127, 128, 300, 1 << 53, u64::MAX] {
            let mut b = Vec::new();
            put_varint(&mut b, v);
            let mut r = Reader::new(&b);
            assert_eq!(r.varint(), Ok(v));
            assert_eq!(r.left(), 0);
        }
        assert_eq!(Reader::new(&[0x80, 0x00]).varint(), Err(Refused::LongVarint));
        assert_eq!(Reader::new(&[0xff, 0x80, 0x00]).varint(), Err(Refused::LongVarint));
        let mut big = vec![0x80; 9];
        big.push(0x02);
        assert_eq!(Reader::new(&big).varint(), Err(Refused::BigVarint));
        let mut eleven = vec![0x80; 10];
        eleven.push(0x01);
        assert_eq!(Reader::new(&eleven).varint(), Err(Refused::BigVarint));
        assert_eq!(Reader::new(&[0xff]).varint(), Err(Refused::PastEnd));
    }

    #[test]
    fn ints_round_trip_within_32_bits() {
        for n in [0, 1, -1, 300, i32::MAX, i32::MIN] {
            let mut b = Vec::new();
            put_value(&mut b, &Value::Int(n));
            assert_eq!(Reader::new(&b).value(), Ok(Value::Int(n)));
        }
        let mut b = vec![5];
        put_int(&mut b, i64::from(i32::MAX) + 1);
        assert_eq!(Reader::new(&b).value(), Err(Refused::IntTooBig));
    }

    #[test]
    fn a_float_reads_only_in_its_one_form() {
        let read = |x: f64| {
            let mut b = Vec::new();
            put_value(&mut b, &Value::Float(x.to_bits()));
            Reader::new(&b).value()
        };
        for x in [-0.0, 0.5, 1.5, 2_147_483_648.0, -2_147_483_649.0, f64::INFINITY, f64::NEG_INFINITY, f64::MAX] {
            assert_eq!(read(x), Ok(Value::Float(x.to_bits())), "{x}");
        }
        assert_eq!(read(f64::from_bits(1)), Ok(Value::Float(1)));
        assert_eq!(read(f64::NAN), Ok(Value::Float(NAN_BITS)));
        for x in [0.0, 1.0, -1.0, 2_147_483_647.0, -2_147_483_648.0] {
            assert_eq!(read(x), Err(Refused::IntAsFloat), "{x}");
        }
        for bits in [NAN_BITS | 1, NAN_BITS | (1 << 63), 0x7ff0_0000_0000_0001] {
            assert_eq!(read(f64::from_bits(bits)), Err(Refused::OtherNan), "{bits:016x}");
        }
    }

    #[test]
    fn a_position_fits_the_version_split() {
        let top = Position { epoch: EPOCHS - 1, seq: SEQS - 1 };
        let mut b = Vec::new();
        put_position(&mut b, top);
        assert_eq!(Reader::new(&b).position(), Ok(top));
        for (epoch, seq, refused) in [
            (EPOCHS, 0, Refused::EpochTooBig),
            (1 << 32, 0, Refused::EpochTooBig),
            (EPOCHS, SEQS, Refused::EpochTooBig),
            (0, SEQS, Refused::SeqTooBig),
            (0, u64::MAX, Refused::SeqTooBig),
        ] {
            let mut b = Vec::new();
            put_position(&mut b, Position { epoch, seq });
            assert_eq!(Reader::new(&b).position(), Err(refused), "epoch {epoch}, seq {seq}");
        }
        // An ask's version guard holds a position, and is read the same way.
        let change = Change { ty: Type::Remove, rows: vec![Step::Number(1)], path: Vec::new(), at: None, value: None };
        let past = Position { epoch: 0, seq: SEQS };
        let mut b = Vec::new();
        put_ask_write(&mut b, &AskWrite::plain(change, Guard::Version(past)));
        assert_eq!(Reader::new(&b).ask_write(), Err(Refused::SeqTooBig));
    }

    #[test]
    fn a_value_tag_past_the_base_set_must_be_understood() {
        assert_eq!(Reader::new(&[0x00]).value(), Err(Refused::BadTag));
        assert_eq!(Reader::new(&[0x0b, 0x00]).value(), Err(Refused::MustUnderstand));
        assert_eq!(Reader::new(&[0xff, 0x02, 0xaa, 0xbb]).value(), Err(Refused::MustUnderstand));
        assert_eq!(Reader::new(&[0x09, 0x01, 0x0d, 0x00]).value(), Err(Refused::MustUnderstand));
        assert_eq!(Reader::new(&[0x0b]).value(), Err(Refused::PastEnd));
        assert_eq!(Reader::new(&[0x0c, 0x03, 0xaa]).value(), Err(Refused::PastEnd));
    }

    #[test]
    fn change_type_3_is_refused_in_a_kind_that_may_be_skipped() {
        // Kind 6 with type 3, `at` and six more-flags bytes: the type is
        // read first, so neither the kind nor the flags let it be skipped.
        let bytes = [0x0b, 0xbb, 0xc1, 0xaa, 0x83, 0xba, 0xa4, 0x7f, 0xe9, 0x84, 0xdd, 0x01];
        assert_eq!(Reader::new(&bytes).record(), Err(Refused::MustUnderstand));
        // The same record with type 0 is skipped, its flags kept.
        let mut skip = bytes;
        skip[1] = 0xb8;
        let r = Reader::new(&skip).record().unwrap();
        assert_eq!((r.seq, r.body, r.more), (3_621_481, Body::Skipped(6), vec![0xc1, 0xaa, 0x83, 0xba, 0xa4, 0x7f]));
    }

    #[test]
    fn a_batch_round_trips_and_its_checksum_is_checked() {
        let change = Change {
            ty: Type::Update,
            rows: vec![Step::Text(b"eu".to_vec()), Step::Number(7)],
            path: vec![Step::Text(b"f".to_vec())],
            at: None,
            value: Some(Value::Object(vec![(b"a".to_vec(), Value::Int(-3))])),
        };
        let numbers = Some(Numbers { stream: 1 << 40, number: 2, floor: 1 });
        let records = vec![
            Record { seq: 300, more: Vec::new(), numbers, mark: false, body: Body::Change(change), tail: Vec::new() },
            Record {
                seq: 301,
                more: Vec::new(),
                numbers,
                mark: false,
                body: Body::Outcome(vec![Step::Text(b"u".to_vec())], Outcome::Refusal(50)),
                tail: Vec::new(),
            },
        ];
        let head = Head { resource: [0; 16], group: 1, term: 3, base: 9, time: 7 };
        let mut b = put_batch(&head, &records);
        assert_eq!(read_batch(&b), Ok((head, records)));
        let last = b.len() - 1;
        b[last] ^= 1;
        assert_eq!(read_batch(&b), Err(Refused::BadCrc));
    }
}
