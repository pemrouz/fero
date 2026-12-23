//! The golden files, in `golden/`: one case a file. The first line is `= `
//! and the case's meaning as one line of JSON (the `json` module below says
//! its form). Each line after is hex bytes, then `#` and the SHAPES field
//! they hold. They are made by hand from the
//! page's tables, never by an encoder (the kernel's design, 3.5), so a
//! mistake shared by this crate's writer and its reader still shows here.
//!
//! For each case this test encodes the meaning and compares the bytes, and
//! decodes the bytes and compares the meaning. A case whose bytes the page
//! makes illegal has no meaning to encode: its bytes must be refused, by
//! name, and leave the reader where it was. Every file has a case here, and
//! every case has a file.

mod golden_common;

use std::fs;

use golden_common::{bytes_of, golden_dir, is_link, meaning_of};

use wire::ask::{
    put_ask_mark, put_ask_marked_write, put_ask_more_write, put_ask_room_write, put_ask_write, Guard, Item, Write,
    TTL_MOST,
};
use wire::batch::{self, Head};
use wire::change::{put_change, put_steps, Change, Step, Steps, Type};
use wire::crc::crc32;
use wire::hand::{self, put_hand_in, put_number, put_whole_hand_in, HandWrite};
use wire::num::{len64, put_int, put_u16, put_u32, put_u64, put_varint};
use wire::op::Op;
use wire::record::{
    put_change_record, put_expiry_record, put_mark_record, put_outcome, put_outcome_record, record_kind, Body, Numbers,
    Outcome, Reason, Record, HAS_AT, HAS_MARK, HAS_MORE, KIND_CHANGE, MARK_STREAM,
};
use wire::slot::{slot_of, SLOT_MASK};
use wire::text::{put_bytes, put_text};
use wire::value::{put_value, Value};
use wire::version::put_position;
use wire::{Keys, Reader, Refused, Version};

/// A value as a golden case says it, borrowed, so a case can be a
/// constant. It becomes a [`Value`] to write and to compare.
#[derive(Clone, Debug, PartialEq)]
enum V<'a> {
    Null,
    Undefined,
    Bool(bool),
    Int(i32),
    Float(u64),
    Text(&'a str),
    Object(&'a [(&'a str, V<'a>)]),
    Array(&'a [V<'a>]),
    Bytes(&'a [u8]),
}

impl V<'_> {
    fn value(&self) -> Value {
        match *self {
            V::Null => Value::Null,
            V::Undefined => Value::Undefined,
            V::Bool(b) => Value::Bool(b),
            V::Int(n) => Value::Int(n),
            V::Float(bits) => Value::Float(bits),
            V::Text(s) => Value::Text(s.to_string()),
            V::Object(fields) => Value::Object(fields.iter().map(|(k, v)| (k.to_string(), v.value())).collect()),
            V::Array(items) => Value::Array(items.iter().map(V::value).collect()),
            V::Bytes(b) => Value::Bytes(b.to_vec()),
        }
    }
}

/// A change as a golden case says it (SHAPES 5.1): its type, which rides in
/// the kind byte before it, its key's two lists, `at` and the value.
#[derive(Clone, Debug, PartialEq)]
struct C<'a> {
    ty: Type,
    rows: &'a [Step<'a>],
    path: &'a [Step<'a>],
    at: Option<Step<'a>>,
    value: Option<V<'a>>,
}

/// A change as the reader gives it back.
#[derive(Clone, Debug, PartialEq)]
struct CBack<'a> {
    ty: Type,
    rows: Vec<Step<'a>>,
    path: Vec<Step<'a>>,
    at: Option<Step<'a>>,
    value: Option<Value>,
}

impl<'a> C<'a> {
    /// The kind byte's bits for this change: its type, and the flag for
    /// `at`.
    fn kind(&self) -> u8 {
        self.ty.code() | if self.at.is_some() { HAS_AT } else { 0 }
    }

    fn write(&self, out: &mut Vec<u8>) {
        let value = self.value.as_ref().map(|v| {
            let mut b = Vec::new();
            put_value(&mut b, &v.value());
            b
        });
        put_change(out, self.rows, self.path, self.at, value.as_deref());
    }

    fn back(&self) -> CBack<'a> {
        CBack {
            ty: self.ty,
            rows: self.rows.to_vec(),
            path: self.path.to_vec(),
            at: self.at,
            value: self.value.as_ref().map(V::value),
        }
    }
}

impl<'a> CBack<'a> {
    fn of(c: &Change<'a>) -> Self {
        CBack {
            ty: c.ty(),
            rows: c.rows().collect(),
            path: c.path().collect(),
            at: c.at(),
            value: c.value().map(|v| Reader::new(v).value_tree().unwrap()),
        }
    }
}

/// What a record holds, as a golden case says it.
#[derive(Clone, Debug, PartialEq)]
enum RB<'a> {
    Change(C<'a>),
    Outcome(&'a [Step<'a>], Outcome),
    /// A bare mark's output slot.
    Mark(u16),
    /// An expiry (kind 3): the row it removes, and its reason.
    Expiry(&'a [Step<'a>], Reason),
    Skipped(u8),
}

/// A record as a golden case says it (SHAPES 5.2). `numbers` is `None`
/// only for a kind a reader skips. `mark` is bit 6 of the kind byte, which
/// for kinds 0 to 2 must match the stream's bit 63.
#[derive(Clone, Debug, PartialEq)]
struct R<'a> {
    seq: u64,
    more: &'a [u8],
    numbers: Option<Numbers>,
    mark: bool,
    body: RB<'a>,
    tail: &'a [u8],
}

/// What a record holds, as the reader gives it back.
#[derive(Clone, Debug, PartialEq)]
enum RBBack<'a> {
    Change(CBack<'a>),
    Outcome(Vec<Step<'a>>, Outcome),
    Mark(u16),
    /// An expiry: the remove it reads as, and its reason.
    Expiry(CBack<'a>, Reason),
    Skipped(u8),
}

/// A record as the reader gives it back.
#[derive(Clone, Debug, PartialEq)]
struct RBack<'a> {
    seq: u64,
    more: &'a [u8],
    numbers: Option<Numbers>,
    mark: bool,
    body: RBBack<'a>,
    tail: &'a [u8],
}

impl<'a> R<'a> {
    /// Writes the record. One with no more flags and no tail is written by
    /// wire's record writers, which set bit 6 from the stream; wire writes
    /// no more flags, so the others are laid out here, field by field, from
    /// wire's field writers.
    fn write(&self, out: &mut Vec<u8>) {
        let plain = self.more.is_empty() && self.tail.is_empty();
        match (&self.body, self.numbers, plain) {
            (RB::Change(c), Some(n), true) => {
                let mut b = Vec::new();
                c.write(&mut b);
                let change = Reader::new(&b).change(c.ty, c.at.is_some(), &mut Keys::new()).unwrap();
                put_change_record(out, self.seq, &n, &change);
            }
            (RB::Outcome(rows, outcome), Some(n), true) => {
                let mut b = Vec::new();
                put_steps(&mut b, rows);
                let steps = Reader::new(&b).steps().unwrap();
                put_outcome_record(out, self.seq, &n, &steps, *outcome);
            }
            (RB::Mark(slot), Some(n), true) => put_mark_record(out, self.seq, &n, *slot),
            (RB::Expiry(rows, reason), Some(n), true) => {
                let mut b = Vec::new();
                put_steps(&mut b, rows);
                put_expiry_record(out, self.seq, &n, &b, *reason);
            }
            _ => self.lay_out(out),
        }
    }

    fn lay_out(&self, out: &mut Vec<u8>) {
        let flags = if self.mark { HAS_MARK } else { 0 } | if self.more.is_empty() { 0 } else { HAS_MORE };
        let mut inner = vec![match &self.body {
            RB::Change(c) => c.kind() | flags,
            RB::Outcome(..) => (1 << 2) | flags,
            RB::Mark(_) => (2 << 2) | flags,
            RB::Expiry(..) => unreachable!("an expiry has no more flags and no tail here"),
            RB::Skipped(kind) => (kind << 2) | flags,
        }];
        inner.extend_from_slice(self.more);
        put_varint(&mut inner, self.seq);
        if let Some(n) = self.numbers {
            put_u64(&mut inner, n.stream);
            put_varint(&mut inner, n.number);
            put_varint(&mut inner, n.floor);
        }
        match &self.body {
            RB::Change(c) => c.write(&mut inner),
            RB::Outcome(rows, outcome) => {
                let mut b = Vec::new();
                put_steps(&mut b, rows);
                put_outcome(&mut inner, &Reader::new(&b).steps().unwrap(), *outcome);
            }
            RB::Mark(slot) => put_u16(&mut inner, *slot),
            RB::Expiry(..) | RB::Skipped(_) => {}
        }
        inner.extend_from_slice(self.tail);
        put_varint(out, len64(&inner));
        out.extend_from_slice(&inner);
    }

    fn back(&self) -> RBack<'a> {
        RBack {
            seq: self.seq,
            more: self.more,
            numbers: self.numbers,
            mark: self.mark,
            body: match &self.body {
                RB::Change(c) => RBBack::Change(c.back()),
                RB::Outcome(rows, outcome) => RBBack::Outcome(rows.to_vec(), *outcome),
                RB::Mark(slot) => RBBack::Mark(*slot),
                RB::Expiry(rows, reason) => {
                    let gone = C { ty: Type::Remove, rows, path: &[], at: None, value: None };
                    RBBack::Expiry(gone.back(), *reason)
                }
                RB::Skipped(kind) => RBBack::Skipped(*kind),
            },
            tail: self.tail,
        }
    }
}

impl<'a> RBack<'a> {
    fn of(rec: &Record<'a>) -> Self {
        let (numbers, body) = match rec.body {
            Body::Change { numbers, change } => {
                let c = CBack::of(&change);
                (Some(numbers), rec.reason().map_or(RBBack::Change(c.clone()), |why| RBBack::Expiry(c, why)))
            }
            Body::Outcome { numbers, row, outcome } => (Some(numbers), RBBack::Outcome(row.collect(), outcome)),
            Body::Mark { numbers, slot } => (Some(numbers), RBBack::Mark(slot)),
            Body::Skipped { kind } => (None, RBBack::Skipped(kind)),
        };
        // Bit 6, from the kind byte the record's bytes hold after its length.
        let mut r = Reader::new(rec.bytes);
        r.varint().unwrap();
        let mark = r.u8().unwrap() & HAS_MARK != 0;
        if let Some(n) = numbers {
            assert_eq!(mark, n.is_mark(), "bit 6 read back against its stream");
        }
        RBack { seq: rec.seq, more: rec.more, numbers, mark, body, tail: rec.tail }
    }
}

/// `n` arrays one inside another, each holding one item, around null.
fn nested(n: u32) -> Value {
    (0..n).fold(Value::Null, |inner, _| Value::Array(vec![inner]))
}

/// How a hand-in's turn ended, as a golden case says it (SHAPES 10.2 fields
/// 3 to 5): the return value, or the refusal code and the reason.
#[derive(Clone, Debug, PartialEq)]
enum HO<'a> {
    Goes,
    Ended(V<'a>),
    Refused(u8, V<'a>),
}

/// How a hand-in's turn ended, as the reader gives it back.
#[derive(Clone, Debug, PartialEq)]
enum HOBack {
    Goes,
    Ended(Value),
    Refused(u8, Value),
}

/// What a write's more flags say (SHAPES 7.5 fields 14, 16 and 20): its ttl
/// in milliseconds, 0 for none, its op, and whether it is a room write. A
/// bound of an op is a value's bytes, as [`Guard::Equals`]'s is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct X<'a> {
    ttl: u64,
    op: Option<Op<'a>>,
    room: bool,
}

/// A write with no more flags.
const PLAIN: X<'static> = X { ttl: 0, op: None, room: false };
/// A room write.
const ROOM: X<'static> = X { room: true, ..PLAIN };

/// A write with a ttl.
const fn with_ttl(ms: u64) -> X<'static> {
    X { ttl: ms, ..PLAIN }
}

/// A write with an op, and a ttl unless it is 0.
const fn with_op(op: Op<'_>, ttl: u64) -> X<'_> {
    X { ttl, op: Some(op), room: false }
}

/// Writes one write of an ask, by the writer of `wire`'s that is made for
/// what it holds.
fn put_one(out: &mut Vec<u8>, c: &C<'_>, guard: Guard<'_>, marked: bool, x: X<'_>) {
    let value = c.value.as_ref().map(|v| {
        let mut b = Vec::new();
        put_value(&mut b, &v.value());
        b
    });
    let value = value.as_deref();
    match (x.room, x.ttl != 0 || x.op.is_some(), marked) {
        (true, false, false) => put_ask_room_write(out, c.ty, c.rows, c.path, c.at, value, guard),
        (true, ..) => unreachable!("a room write has no mark, no ttl and no op"),
        (false, true, _) => put_ask_more_write(out, marked, c.ty, c.rows, c.path, c.at, value, guard, x.ttl, x.op),
        (false, false, true) => put_ask_marked_write(out, c.ty, c.rows, c.path, c.at, value, guard),
        (false, false, false) => put_ask_write(out, c.ty, c.rows, c.path, c.at, value, guard),
    }
}

/// One change of a hand-in, as a golden case says it (SHAPES 10.2 field 6):
/// its number in the run, then the write's change, its guard and what its
/// more flags say. It has no mark: a hand-in holds none.
type HC<'a> = (u64, C<'a>, Guard<'a>, X<'a>);

/// One change of a hand-in, as the reader gives it back.
type HCBack<'a> = (u64, CBack<'a>, Guard<'a>, X<'a>);

/// A hand-in as a golden case says it (SHAPES 10.2).
#[derive(Clone, Debug, PartialEq)]
struct H<'a> {
    head: hand::Head,
    /// Field 3's bit 7: taken whole, with 0 checks (since slice 4's batches).
    whole: bool,
    outcome: HO<'a>,
    changes: &'a [HC<'a>],
}

/// A hand-in as the reader gives it back.
#[derive(Clone, Debug, PartialEq)]
struct HBack<'a> {
    head: hand::Head,
    whole: bool,
    outcome: HOBack,
    changes: Vec<HCBack<'a>>,
}

impl<'a> H<'a> {
    fn back(&self) -> HBack<'a> {
        HBack {
            head: self.head,
            whole: self.whole,
            outcome: match &self.outcome {
                HO::Goes => HOBack::Goes,
                HO::Ended(v) => HOBack::Ended(v.value()),
                HO::Refused(code, v) => HOBack::Refused(*code, v.value()),
            },
            changes: self.changes.iter().map(|(n, c, g, x)| (*n, c.back(), *g, *x)).collect(),
        }
    }
}

/// What a golden file's bytes say.
#[derive(Clone, Debug, PartialEq)]
enum Meaning<'a> {
    Varint(u64),
    Int(i64),
    U16(u16),
    U32(u32),
    U64(u64),
    Bytes(&'a [u8]),
    Text(&'a str),
    /// Bytes, then their `crc` as a `u32`.
    Crc(&'a [u8], u32),
    /// A version as a position: its epoch, then its sequence.
    Position(u32, u64),
    /// A text partition's payload, its UTF-8, then its slot as a `u16`.
    SlotText(&'a str, u16),
    /// A number partition's payload, its `varint`, then its slot as a `u16`.
    SlotNumber(u64, u16),
    /// A value (SHAPES 4).
    Value(V<'a>),
    /// A value of `n` arrays one inside another around null.
    Nested(u32),
    /// A value as the reader gives it back.
    Decoded(Value),
    /// A change (SHAPES 5.1).
    Change(C<'a>),
    /// A change as the reader gives it back.
    ChangeBack(CBack<'a>),
    /// An outcome's field 11: its row key's steps, then the outcome.
    Outcome(&'a [Step<'a>], Outcome),
    /// An outcome as the reader gives it back.
    OutcomeBack(Vec<Step<'a>>, Outcome),
    /// A record (SHAPES 5.2).
    Record(R<'a>),
    /// A record as the reader gives it back.
    RecordBack(RBack<'a>),
    /// A batch (SHAPES 5.3): its head's given fields, then its records.
    Batch(Head, &'a [R<'a>]),
    /// A batch as the reader gives it back.
    BatchBack(Head, Vec<RBack<'a>>),
    /// One write of an ask (SHAPES 7.5 fields 14 to 16 and 20): its change,
    /// its guard, bit 6 of its kind byte, a deriver's mark, and what its
    /// more flags say.
    AskWrite(C<'a>, Guard<'a>, bool, X<'a>),
    /// One write of an ask as the reader gives it back.
    AskWriteBack(CBack<'a>, Guard<'a>, bool, X<'a>),
    /// A bare mark as an ask's item (SHAPES 7.5 field 14): its output slot.
    AskMark(u16),
    /// A hand-in (SHAPES 10.2).
    Hand(H<'a>),
    /// A hand-in as the reader gives it back.
    HandBack(HBack<'a>),
}

/// Which form a file's bytes are read as.
#[derive(Clone, Copy, Debug)]
enum Form {
    Varint,
    Int,
    U16,
    U32,
    U64,
    Bytes,
    Text,
    Crc,
    Position,
    SlotText,
    SlotNumber,
    Value,
    /// A change: its kind byte, which holds its type and the flag for
    /// `at`, then the change.
    Change,
    /// An outcome's field 11.
    Outcome,
    /// A record.
    Record,
    /// A batch: one Raft entry's bytes.
    Batch,
    /// One write of an ask.
    AskWrite,
    /// A bare mark as an ask's item.
    AskMark,
    /// A hand-in: all the bytes the kernel's door is given.
    Hand,
}

/// A golden file's case: bytes that say a meaning, or bytes the page makes
/// illegal in a form, with the refusal they must get. The cases sit in one
/// constant table, so a large meaning costs nothing worth a box.
#[allow(clippy::large_enum_variant)]
enum Case {
    Good(Meaning<'static>),
    Bad(Form, Refused),
}

use Case::{Bad, Good};

const U1: Step<'static> = Step::Text("u1");
const N9: Numbers = Numbers { stream: 9, number: 3, floor: 2 };
/// The stream of the deriver reader "totals" from source slot 7 (SHAPES 5.2
/// field 5): bit 63, then in bits 12 to 62 the low 51 bits of FNV-1a 64 of
/// "totals", 0x10d39cf61f152e4a, then the slot.
const TOTALS: u64 = MARK_STREAM | (0x3_9cf6_1f15_2e4a << 12) | 7;
/// The head of the golden batches: a zero resource id, as in the
/// simulator, group 1, term 2, base offset 5, and a writer time.
const HEAD: Head = Head { resource: [0; 16], group: 1, term: 2, base: 5, time: 1_700_000_000_000 };
/// `record-long`: its length takes two bytes.
const RECORD_LONG: R<'static> = R {
    seq: 5,
    more: &[],
    numbers: Some(N9),
    mark: false,
    body: RB::Change(C {
        ty: Type::Update,
        rows: &[U1],
        path: &[Step::Text("notes")],
        at: None,
        value: Some(V::Text(
            "abcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghij\
                 abcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghij",
        )),
    }),
    tail: &[],
};
/// `record-wide-numbers`: each number takes more than one byte, and the
/// stream is past 2^53.
const RECORD_WIDE: R<'static> = R {
    seq: 1 << 32,
    more: &[],
    numbers: Some(Numbers { stream: (1 << 53) + 1, number: 70_000, floor: 300 }),
    mark: false,
    body: RB::Change(C { ty: Type::Update, rows: &[U1], path: &[], at: None, value: Some(V::Int(5)) }),
    tail: &[],
};
/// The records of `batch-long`.
const LONG: &[R<'static>] = &[RECORD_LONG, RECORD_WIDE];
/// The records of `batch-three`: those of `record-change` and
/// `record-outcome`, then a remove.
const THREE: &[R<'static>] = &[
    R {
        seq: 5,
        more: &[],
        numbers: Some(N9),
        mark: false,
        body: RB::Change(C {
            ty: Type::Update,
            rows: &[U1],
            path: &[Step::Text("name")],
            at: None,
            value: Some(V::Text("ab")),
        }),
        tail: &[],
    },
    R {
        seq: 6,
        more: &[],
        numbers: Some(Numbers { stream: 9, number: 4, floor: 4 }),
        mark: false,
        body: RB::Outcome(&[U1], Outcome::Refusal(50)),
        tail: &[],
    },
    R {
        seq: 7,
        more: &[],
        numbers: Some(Numbers { stream: 9, number: 5, floor: 1 }),
        mark: false,
        body: RB::Change(C {
            ty: Type::Remove,
            rows: &[Step::Text("eu"), U1],
            path: &[Step::Text("x")],
            at: None,
            value: None,
        }),
        tail: &[],
    },
];
/// An expiry of the row `eu`, `u1`, at sequence 300 of the slot leader's own
/// stream.
const fn expiry(why: Reason) -> R<'static> {
    R {
        seq: 300,
        more: &[],
        numbers: Some(Numbers { stream: 0, number: 300, floor: 300 }),
        mark: false,
        body: RB::Expiry(&[Step::Text("eu"), U1], why),
        tail: &[],
    }
}
/// A version, made in a constant.
const fn version(epoch: u32, seq: u64) -> Version {
    match Version::new(epoch, seq) {
        Ok(v) => v,
        Err(_) => panic!("not a version"),
    }
}
/// A change to row `u1` that sets it to `value`, or its field `n` when
/// `path` says so.
const fn u1_set<'a>(path: &'a [Step<'a>], value: V<'a>) -> C<'a> {
    C { ty: Type::Update, rows: &[U1], path, at: None, value: Some(value) }
}
/// Field `n`.
const N: &[Step<'static>] = &[Step::Text("n")];
/// A room `g1`'s one step.
const G1: &[Step<'static>] = &[Step::Text("g1")];
/// A room's rows: `u1`, 1.
const ROWS: V<'static> = V::Object(&[("u1", V::Int(1))]);

/// A change to row `u1` that sets it to null: 7 bytes.
const U1_NULL: C<'static> = C { ty: Type::Update, rows: &[U1], path: &[], at: None, value: Some(V::Null) };

/// The head most hand-in files share: a zero resource id, group 1, link 7,
/// ask 3. Its group's 18 bytes are not all zero, so they name a group.
const HAND: hand::Head = hand::Head { resource: [0; 16], group: 1, link: 7, ask: 3 };

/// The head of a root call's end: group "none", link 7, ask 3.
const HAND_NONE: hand::Head = hand::Head::of_no_group(7, 3);

/// A resource id that is not zero.
const RESOURCE_1_TO_16: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

/// A change that sets field `name` of row `u1` to "ab".
const U1_NAME: C<'static> =
    C { ty: Type::Update, rows: &[U1], path: &[Step::Text("name")], at: None, value: Some(V::Text("ab")) };

/// Every golden file, by name without `.txt`, and its case.
const CASES: &[(&str, Case)] = &[
    ("varint-0", Good(Meaning::Varint(0))),
    ("varint-1", Good(Meaning::Varint(1))),
    ("varint-127", Good(Meaning::Varint(127))),
    ("varint-128", Good(Meaning::Varint(128))),
    ("varint-max", Good(Meaning::Varint(u64::MAX))),
    ("int-i32-min", Good(Meaning::Int(i32::MIN as i64))),
    ("u16", Good(Meaning::U16(0x0102))),
    ("u32", Good(Meaning::U32(0x0102_0304))),
    ("u64", Good(Meaning::U64(0x0102_0304_0506_0708))),
    ("bad-varint-long", Bad(Form::Varint, Refused::LongVarint)),
    ("bad-varint-big", Bad(Form::Varint, Refused::BigVarint)),
    ("bad-varint-past-end", Bad(Form::Varint, Refused::PastEnd)),
    ("text-empty", Good(Meaning::Text(""))),
    ("text-fero", Good(Meaning::Text("fero"))),
    ("text-bom", Good(Meaning::Text("\u{feff}\u{e9}"))),
    ("bytes", Good(Meaning::Bytes(&[0x00, 0xff, 0x80]))),
    ("bad-text-not-utf8", Bad(Form::Text, Refused::NotUtf8)),
    ("bad-text-past-end", Bad(Form::Text, Refused::PastEnd)),
    ("bad-bytes-long-length", Bad(Form::Bytes, Refused::LongVarint)),
    ("crc-check", Good(Meaning::Crc(b"123456789", 0xcbf4_3926))),
    ("position-zero", Good(Meaning::Position(0, 0))),
    ("position-1-300", Good(Meaning::Position(1, 300))),
    ("position-top", Good(Meaning::Position(65_535, (1 << 47) - 1))),
    ("bad-position-epoch", Bad(Form::Position, Refused::EpochTooBig)),
    ("bad-position-seq", Bad(Form::Position, Refused::SeqTooBig)),
    ("slot-text", Good(Meaning::SlotText("caf\u{e9}", 3465))),
    ("slot-number", Good(Meaning::SlotNumber(300, 2187))),
    ("value-null", Good(Meaning::Value(V::Null))),
    ("value-undefined", Good(Meaning::Value(V::Undefined))),
    ("value-false", Good(Meaning::Value(V::Bool(false)))),
    ("value-true", Good(Meaning::Value(V::Bool(true)))),
    ("value-int-300", Good(Meaning::Value(V::Int(300)))),
    ("value-int-minus-1", Good(Meaning::Value(V::Int(-1)))),
    ("value-int-max", Good(Meaning::Value(V::Int(i32::MAX)))),
    ("value-text", Good(Meaning::Value(V::Text("fero")))),
    ("value-text-empty", Good(Meaning::Value(V::Text("")))),
    ("value-object", Good(Meaning::Value(V::Object(&[("a", V::Int(1)), ("b", V::Text("x"))])))),
    ("value-object-empty", Good(Meaning::Value(V::Object(&[])))),
    ("value-object-key-order", Good(Meaning::Value(V::Object(&[("b", V::Int(1)), ("a", V::Int(2))])))),
    ("value-object-nested", Good(Meaning::Value(V::Object(&[("a", V::Object(&[("b", V::Null)]))])))),
    ("value-array", Good(Meaning::Value(V::Array(&[V::Int(1), V::Text("a"), V::Null])))),
    ("value-array-empty", Good(Meaning::Value(V::Array(&[])))),
    ("value-bytes", Good(Meaning::Value(V::Bytes(&[0x00, 0xff, 0x80])))),
    ("value-deep-60", Good(Meaning::Nested(60))),
    ("bad-value-deep-61", Bad(Form::Value, Refused::TooDeep)),
    ("bad-value-tag-0", Bad(Form::Value, Refused::BadTag)),
    ("bad-value-tag-11", Bad(Form::Value, Refused::MustUnderstand)),
    ("bad-value-tag-12-body", Bad(Form::Value, Refused::MustUnderstand)),
    ("bad-value-tag-255", Bad(Form::Value, Refused::MustUnderstand)),
    ("bad-value-tag-13-nested", Bad(Form::Value, Refused::MustUnderstand)),
    ("bad-value-tag-11-past-end", Bad(Form::Value, Refused::PastEnd)),
    ("value-float", Good(Meaning::Value(V::Float(0x3ff8_0000_0000_0000)))),
    ("value-float-nan", Good(Meaning::Value(V::Float(0x7ff8_0000_0000_0000)))),
    ("value-float-minus-zero", Good(Meaning::Value(V::Float(0x8000_0000_0000_0000)))),
    ("value-float-infinity", Good(Meaning::Value(V::Float(0x7ff0_0000_0000_0000)))),
    ("value-float-minus-infinity", Good(Meaning::Value(V::Float(0xfff0_0000_0000_0000)))),
    ("value-float-max", Good(Meaning::Value(V::Float(0x7fef_ffff_ffff_ffff)))),
    ("value-float-min", Good(Meaning::Value(V::Float(1)))),
    ("value-float-2-31", Good(Meaning::Value(V::Float(0x41e0_0000_0000_0000)))),
    ("value-float-below-i32", Good(Meaning::Value(V::Float(0xc1e0_0000_0020_0000)))),
    (
        "value-object-float",
        Good(Meaning::Value(V::Object(&[
            ("a", V::Float(0x8000_0000_0000_0000)),
            ("b", V::Float(0x7ff8_0000_0000_0000)),
        ]))),
    ),
    ("bad-value-float-nan-payload", Bad(Form::Value, Refused::OtherNan)),
    ("bad-value-float-nan-sign", Bad(Form::Value, Refused::OtherNan)),
    ("bad-value-float-nan-signalling", Bad(Form::Value, Refused::OtherNan)),
    ("bad-value-float-nested", Bad(Form::Value, Refused::OtherNan)),
    ("bad-value-float-zero", Bad(Form::Value, Refused::IntAsFloat)),
    ("bad-value-float-one", Bad(Form::Value, Refused::IntAsFloat)),
    ("bad-value-float-int-max", Bad(Form::Value, Refused::IntAsFloat)),
    ("bad-value-float-int-min", Bad(Form::Value, Refused::IntAsFloat)),
    ("bad-value-float-past-end", Bad(Form::Value, Refused::PastEnd)),
    ("bad-value-int-big", Bad(Form::Value, Refused::IntTooBig)),
    ("bad-value-int-long", Bad(Form::Value, Refused::LongVarint)),
    ("bad-value-duplicate-key", Bad(Form::Value, Refused::DuplicateKey)),
    ("bad-value-key-not-utf8", Bad(Form::Value, Refused::NotUtf8)),
    ("bad-value-past-end", Bad(Form::Value, Refused::PastEnd)),
    (
        "change-depth-1",
        Good(Meaning::Change(C {
            ty: Type::Update,
            rows: &[U1],
            path: &[Step::Text("name")],
            at: None,
            value: Some(V::Text("ab")),
        })),
    ),
    (
        "change-depth-2",
        Good(Meaning::Change(C {
            ty: Type::Update,
            rows: &[Step::Text("eu"), U1],
            path: &[],
            at: None,
            value: Some(V::Object(&[("a", V::Int(1))])),
        })),
    ),
    (
        "change-number-steps",
        Good(Meaning::Change(C {
            ty: Type::Update,
            rows: &[Step::Number(300)],
            path: &[Step::Number(0), Step::Text("x")],
            at: None,
            value: Some(V::Bool(true)),
        })),
    ),
    (
        "change-remove",
        Good(Meaning::Change(C { ty: Type::Remove, rows: &[U1], path: &[Step::Text("x")], at: None, value: None })),
    ),
    (
        "change-insert-at",
        Good(Meaning::Change(C {
            ty: Type::Insert,
            rows: &[Step::Text("l")],
            path: &[],
            at: Some(Step::Number(2)),
            value: Some(V::Int(7)),
        })),
    ),
    (
        "change-step-max",
        Good(Meaning::Change(C {
            ty: Type::Update,
            rows: &[Step::Number((1 << 53) - 1)],
            path: &[],
            at: None,
            value: Some(V::Null),
        })),
    ),
    (
        "change-field-float",
        Good(Meaning::Change(C {
            ty: Type::Update,
            rows: &[U1],
            path: &[Step::Text("x")],
            at: None,
            value: Some(V::Float(0x7ff8_0000_0000_0000)),
        })),
    ),
    (
        "change-set-float",
        Good(Meaning::Change(C {
            ty: Type::Update,
            rows: &[U1],
            path: &[],
            at: None,
            value: Some(V::Float(0x8000_0000_0000_0000)),
        })),
    ),
    ("bad-change-float-nan", Bad(Form::Change, Refused::OtherNan)),
    ("bad-change-field-float-nan", Bad(Form::Change, Refused::OtherNan)),
    ("bad-change-step-2-53", Bad(Form::Change, Refused::StepTooBig)),
    ("bad-change-step-tag-3", Bad(Form::Change, Refused::BadStep)),
    ("bad-change-no-row", Bad(Form::Change, Refused::EmptyKey)),
    ("bad-change-kind-mark", Bad(Form::Change, Refused::BadKind)),
    ("outcome-refused", Good(Meaning::Outcome(&[U1], Outcome::Refusal(50)))),
    ("outcome-nothing", Good(Meaning::Outcome(&[Step::Text("eu"), U1], Outcome::Nothing))),
    ("outcome-call-taken", Good(Meaning::Outcome(&[Step::Number(7)], Outcome::CallTaken))),
    ("outcome-room-nothing", Good(Meaning::Outcome(&[Step::Text("g1")], Outcome::RoomNothing))),
    ("bad-outcome-path", Bad(Form::Outcome, Refused::BadOutcome)),
    ("bad-outcome-5", Bad(Form::Outcome, Refused::BadOutcome)),
    ("bad-outcome-room-row", Bad(Form::Outcome, Refused::BadOutcome)),
    ("bad-outcome-code-0", Bad(Form::Outcome, Refused::BadOutcome)),
    (
        "record-change",
        Good(Meaning::Record(R {
            seq: 5,
            more: &[],
            numbers: Some(N9),
            mark: false,
            body: RB::Change(C {
                ty: Type::Update,
                rows: &[U1],
                path: &[Step::Text("name")],
                at: None,
                value: Some(V::Text("ab")),
            }),
            tail: &[],
        })),
    ),
    (
        "record-change-float",
        Good(Meaning::Record(R {
            seq: 6,
            more: &[],
            numbers: Some(Numbers { stream: 9, number: 4, floor: 2 }),
            mark: false,
            body: RB::Change(C {
                ty: Type::Update,
                rows: &[U1],
                path: &[Step::Text("x")],
                at: None,
                value: Some(V::Float(0xfff0_0000_0000_0000)),
            }),
            tail: &[],
        })),
    ),
    (
        "record-outcome",
        Good(Meaning::Record(R {
            seq: 6,
            more: &[],
            numbers: Some(Numbers { stream: 9, number: 4, floor: 4 }),
            mark: false,
            body: RB::Outcome(&[U1], Outcome::Refusal(50)),
            tail: &[],
        })),
    ),
    (
        "record-remove-depth-2",
        Good(Meaning::Record(R {
            seq: 300,
            more: &[],
            numbers: Some(Numbers { stream: 9, number: 5, floor: 1 }),
            mark: false,
            body: RB::Change(C {
                ty: Type::Remove,
                rows: &[Step::Text("eu"), U1],
                path: &[Step::Text("x")],
                at: None,
                value: None,
            }),
            tail: &[],
        })),
    ),
    (
        "record-insert-at",
        Good(Meaning::Record(R {
            seq: 8,
            more: &[],
            numbers: Some(Numbers { stream: 9, number: 6, floor: 6 }),
            mark: false,
            body: RB::Change(C {
                ty: Type::Insert,
                rows: &[Step::Text("l")],
                path: &[],
                at: Some(Step::Number(2)),
                value: Some(V::Int(7)),
            }),
            tail: &[],
        })),
    ),
    (
        "record-mark",
        Good(Meaning::Record(R {
            seq: 7,
            more: &[],
            numbers: Some(Numbers { stream: TOTALS, number: 300 * 256 + 1, floor: 300 * 256 + 1 }),
            mark: true,
            body: RB::Change(C { ty: Type::Update, rows: &[U1], path: &[], at: None, value: Some(V::Int(5)) }),
            tail: &[],
        })),
    ),
    (
        "record-bare-mark",
        Good(Meaning::Record(R {
            seq: 7,
            more: &[],
            numbers: Some(Numbers { stream: TOTALS, number: 300 * 256 + 255, floor: 300 * 256 + 255 }),
            mark: true,
            body: RB::Mark(9),
            tail: &[],
        })),
    ),
    (
        "record-outcome-mark",
        Good(Meaning::Record(R {
            seq: 8,
            more: &[],
            numbers: Some(Numbers { stream: TOTALS, number: 300 * 256 + 2, floor: 300 * 256 + 1 }),
            mark: true,
            body: RB::Outcome(&[U1], Outcome::Refusal(50)),
            tail: &[],
        })),
    ),
    (
        "record-more-flags",
        Good(Meaning::Record(R {
            seq: 9,
            more: &[0x01],
            numbers: Some(Numbers { stream: 9, number: 7, floor: 7 }),
            mark: false,
            body: RB::Change(U1_NULL),
            tail: &[0xe8, 0x07],
        })),
    ),
    (
        "record-tail",
        Good(Meaning::Record(R {
            seq: 10,
            more: &[],
            numbers: Some(Numbers { stream: 9, number: 8, floor: 8 }),
            mark: false,
            body: RB::Change(U1_NULL),
            tail: &[0xaa, 0xbb, 0xcc],
        })),
    ),
    (
        "record-skip-kind-5",
        Good(Meaning::Record(R {
            seq: 11,
            more: &[],
            numbers: None,
            mark: false,
            body: RB::Skipped(5),
            tail: &[0x01, 0x02, 0x03, 0x04],
        })),
    ),
    ("record-long", Good(Meaning::Record(RECORD_LONG))),
    ("record-wide-numbers", Good(Meaning::Record(RECORD_WIDE))),
    // A handler's write to its own group, in the slot leader's own stream
    // (SHAPES 5.2 fields 5 and 7): stream 0, numbered by the slot sequence
    // the record takes, with its floor that number.
    (
        "record-own-stream",
        Good(Meaning::Record(R {
            seq: 12,
            more: &[],
            numbers: Some(Numbers { stream: 0, number: 12, floor: 12 }),
            mark: false,
            body: RB::Change(C {
                ty: Type::Update,
                rows: &[U1],
                path: &[Step::Text("name")],
                at: None,
                value: Some(V::Text("ab")),
            }),
            tail: &[],
        })),
    ),
    // An expiry (spec/SURFACE.md 5.13 pick 3): the slot leader's own stream,
    // its number and floor the slot sequence, and its one legal form.
    ("record-expiry-ttl", Good(Meaning::Record(expiry(Reason::Ttl)))),
    ("record-expiry", Good(Meaning::Record(expiry(Reason::Max)))),
    ("record-expiry-where", Good(Meaning::Record(expiry(Reason::Where)))),
    ("record-expiry-session", Good(Meaning::Record(expiry(Reason::Session)))),
    ("bad-record-expiry-update", Bad(Form::Record, Refused::BadKind)),
    ("bad-record-expiry-at", Bad(Form::Record, Refused::BadKind)),
    ("bad-record-expiry-mark", Bad(Form::Record, Refused::BadKind)),
    ("bad-record-expiry-more", Bad(Form::Record, Refused::BadKind)),
    ("bad-record-expiry-path", Bad(Form::Record, Refused::BadOutcome)),
    ("bad-record-expiry-reason-0", Bad(Form::Record, Refused::BadOutcome)),
    ("bad-record-expiry-reason-5", Bad(Form::Record, Refused::BadOutcome)),
    ("bad-record-no-stream", Bad(Form::Record, Refused::PastEnd)),
    ("bad-record-kind-7", Bad(Form::Record, Refused::MustUnderstand)),
    ("bad-record-type-3", Bad(Form::Record, Refused::MustUnderstand)),
    ("bad-record-value-tag-11", Bad(Form::Record, Refused::MustUnderstand)),
    ("bad-record-skip-type-3", Bad(Form::Record, Refused::MustUnderstand)),
    ("bad-record-outcome-at", Bad(Form::Record, Refused::BadKind)),
    ("bad-record-mark-slot", Bad(Form::Record, Refused::BadSlot)),
    ("bad-record-mark-no-bit", Bad(Form::Record, Refused::BadMark)),
    ("bad-record-mark-plain-stream", Bad(Form::Record, Refused::BadMark)),
    ("bad-record-bare-mark-no-bit", Bad(Form::Record, Refused::BadKind)),
    ("bad-record-bare-mark-plain-stream", Bad(Form::Record, Refused::BadMark)),
    ("bad-record-outcome-mark-plain-stream", Bad(Form::Record, Refused::BadMark)),
    ("bad-record-outcome-mark-no-bit", Bad(Form::Record, Refused::BadMark)),
    ("bad-record-flags-zero", Bad(Form::Record, Refused::EmptyFlags)),
    ("bad-record-change-past-length", Bad(Form::Record, Refused::PastEnd)),
    ("batch-empty", Good(Meaning::Batch(HEAD, &[]))),
    ("batch-one", Good(Meaning::Batch(HEAD, THREE.split_at(1).0))),
    ("batch-three", Good(Meaning::Batch(HEAD, THREE))),
    ("batch-long", Good(Meaning::Batch(HEAD, LONG))),
    ("bad-batch-crc", Bad(Form::Batch, Refused::BadCrc)),
    ("bad-batch-length", Bad(Form::Batch, Refused::BadLength)),
    ("bad-batch-short", Bad(Form::Batch, Refused::BadLength)),
    ("bad-batch-entry-kind-1", Bad(Form::Batch, Refused::BadEntryKind)),
    ("bad-batch-count-past", Bad(Form::Batch, Refused::PastEnd)),
    ("bad-batch-trailing", Bad(Form::Batch, Refused::Trailing)),
    ("bad-batch-record", Bad(Form::Batch, Refused::MustUnderstand)),
    (
        "ask-write-version",
        Good(Meaning::AskWrite(
            C { ty: Type::Update, rows: &[U1], path: &[Step::Text("name")], at: None, value: Some(V::Text("ab")) },
            Guard::Version(version(1, 300)),
            false,
            PLAIN,
        )),
    ),
    (
        "ask-write-remove",
        Good(Meaning::AskWrite(
            C { ty: Type::Remove, rows: &[U1], path: &[Step::Text("x")], at: None, value: None },
            Guard::None,
            false,
            PLAIN,
        )),
    ),
    (
        "ask-write-equals",
        Good(Meaning::AskWrite(
            C { ty: Type::Update, rows: &[U1], path: &[Step::Text("a")], at: None, value: Some(V::Int(2)) },
            Guard::Equals(&[0x05, 0x02]),
            false,
            PLAIN,
        )),
    ),
    ("ask-write-lock", Good(Meaning::AskWrite(U1_NULL, Guard::Lock("l", version(0, 7)), false, PLAIN))),
    (
        "ask-write-mark",
        Good(Meaning::AskWrite(
            C {
                ty: Type::Insert,
                rows: &[Step::Text("l")],
                path: &[],
                at: Some(Step::Number(2)),
                value: Some(V::Int(7)),
            },
            Guard::Absent,
            true,
            PLAIN,
        )),
    ),
    ("ask-mark", Good(Meaning::AskMark(9))),
    ("bad-ask-mark-slot", Bad(Form::AskMark, Refused::BadSlot)),
    ("bad-ask-mark-no-bit", Bad(Form::AskMark, Refused::BadKind)),
    ("bad-ask-mark-type", Bad(Form::AskMark, Refused::BadKind)),
    ("bad-ask-mark-at", Bad(Form::AskMark, Refused::BadKind)),
    ("bad-ask-mark-more", Bad(Form::AskMark, Refused::BadKind)),
    ("bad-ask-mark-type-3", Bad(Form::AskMark, Refused::MustUnderstand)),
    ("bad-ask-guard-7", Bad(Form::AskWrite, Refused::BadGuard)),
    ("bad-ask-kind-outcome", Bad(Form::AskWrite, Refused::BadKind)),
    ("bad-ask-more-flags", Bad(Form::AskWrite, Refused::BadKind)),
    ("bad-ask-type-3", Bad(Form::AskWrite, Refused::MustUnderstand)),
    ("bad-ask-type-3-outcome", Bad(Form::AskWrite, Refused::MustUnderstand)),
    ("bad-ask-type-3-more", Bad(Form::AskWrite, Refused::MustUnderstand)),
    // What a write's more flags say (since slice 4): a ttl, an op, and a
    // room write (SHAPES 7.5 fields 14, 16 and 20).
    ("ask-write-ttl", Good(Meaning::AskWrite(u1_set(&[], V::Int(7)), Guard::None, false, with_ttl(1000)))),
    ("ask-write-ttl-most", Good(Meaning::AskWrite(u1_set(N, V::Int(7)), Guard::Absent, false, with_ttl(TTL_MOST)))),
    ("ask-write-op-add", Good(Meaning::AskWrite(u1_set(N, V::Int(-1)), Guard::None, false, with_op(Op::Add, 0)))),
    ("ask-write-op-max", Good(Meaning::AskWrite(u1_set(N, V::Int(-1)), Guard::None, false, with_op(Op::Max, 0)))),
    ("ask-write-op-min", Good(Meaning::AskWrite(u1_set(N, V::Int(-1)), Guard::None, false, with_op(Op::Min, 0)))),
    (
        "ask-write-op-merge",
        Good(Meaning::AskWrite(
            u1_set(&[], V::Object(&[("a", V::Int(1))])),
            Guard::Present,
            false,
            with_op(Op::Merge, 0),
        )),
    ),
    (
        "ask-write-op-min-bound",
        Good(Meaning::AskWrite(
            u1_set(N, V::Int(1)),
            Guard::None,
            false,
            with_op(Op::Bounded { min: Some(&[0x05, 0x00]), max: None }, 0),
        )),
    ),
    (
        "ask-write-op-max-bound",
        Good(Meaning::AskWrite(
            u1_set(N, V::Int(1)),
            Guard::None,
            false,
            with_op(Op::Bounded { min: None, max: Some(&[0x05, 0xd0, 0x0f]) }, 0),
        )),
    ),
    (
        "ask-write-op-ttl",
        Good(Meaning::AskWrite(
            u1_set(N, V::Int(1)),
            Guard::None,
            true,
            with_op(Op::Bounded { min: Some(&[0x05, 0x00]), max: Some(&[0x05, 0xd0, 0x0f]) }, 300),
        )),
    ),
    (
        "ask-write-touch",
        Good(Meaning::AskWrite(u1_set(&[], V::Undefined), Guard::None, false, with_op(Op::Touch, 1000))),
    ),
    (
        "ask-write-room-set",
        Good(Meaning::AskWrite(
            C { ty: Type::Update, rows: G1, path: &[], at: None, value: Some(ROWS) },
            Guard::None,
            false,
            ROOM,
        )),
    ),
    (
        "ask-write-room-remove",
        Good(Meaning::AskWrite(
            C { ty: Type::Remove, rows: G1, path: &[], at: None, value: None },
            Guard::None,
            false,
            ROOM,
        )),
    ),
    ("bad-ask-ttl-0", Bad(Form::AskWrite, Refused::BadTtl)),
    ("bad-ask-ttl-past", Bad(Form::AskWrite, Refused::BadTtl)),
    ("bad-ask-ttl-remove", Bad(Form::AskWrite, Refused::BadTtl)),
    ("bad-ask-ttl-at", Bad(Form::AskWrite, Refused::BadTtl)),
    ("bad-ask-more-0", Bad(Form::AskWrite, Refused::BadKind)),
    ("bad-ask-more-room-ttl", Bad(Form::AskWrite, Refused::BadKind)),
    ("bad-ask-more-room-op", Bad(Form::AskWrite, Refused::BadKind)),
    ("bad-ask-more-tie-ttl", Bad(Form::AskWrite, Refused::BadKind)),
    ("bad-ask-op-0", Bad(Form::AskWrite, Refused::BadOp)),
    ("bad-ask-op-7", Bad(Form::AskWrite, Refused::BadOp)),
    ("bad-ask-op-bounds-0", Bad(Form::AskWrite, Refused::BadOp)),
    ("bad-ask-op-bounds-4", Bad(Form::AskWrite, Refused::BadOp)),
    ("bad-ask-op-insert", Bad(Form::AskWrite, Refused::BadOp)),
    ("bad-ask-touch-field", Bad(Form::AskWrite, Refused::BadOp)),
    ("bad-ask-touch-value", Bad(Form::AskWrite, Refused::BadOp)),
    ("bad-ask-room-mark", Bad(Form::AskWrite, Refused::BadMark)),
    ("bad-ask-room-guard", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-two-steps", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-path", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-not-object", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-insert", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-at", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-three-steps", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-array", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-remove-at", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-remove-guard", Bad(Form::AskWrite, Refused::BadRoom)),
    (
        "hand-goes-one",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Goes,
            changes: &[(1, U1_NAME, Guard::None, PLAIN)],
        })),
    ),
    ("hand-goes-empty", Good(Meaning::Hand(H { head: HAND, whole: false, outcome: HO::Goes, changes: &[] }))),
    (
        "hand-ends-empty",
        Good(Meaning::Hand(H { head: HAND, whole: false, outcome: HO::Ended(V::Undefined), changes: &[] })),
    ),
    (
        "hand-ends-two",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Ended(V::Int(7)),
            changes: &[
                (
                    1,
                    C {
                        ty: Type::Update,
                        rows: &[Step::Text("eu"), U1],
                        path: &[],
                        at: None,
                        value: Some(V::Object(&[("a", V::Int(1))])),
                    },
                    Guard::None,
                    PLAIN,
                ),
                (
                    2,
                    C { ty: Type::Remove, rows: &[U1], path: &[Step::Text("x")], at: None, value: None },
                    Guard::None,
                    PLAIN,
                ),
            ],
        })),
    ),
    (
        "hand-numbers-skip",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Goes,
            changes: &[
                (2, U1_NULL, Guard::None, PLAIN),
                (
                    5,
                    C { ty: Type::Update, rows: &[Step::Text("u2")], path: &[], at: None, value: Some(V::Bool(true)) },
                    Guard::None,
                    PLAIN,
                ),
            ],
        })),
    ),
    (
        "hand-guard-version",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Goes,
            changes: &[(1, U1_NAME, Guard::Version(version(1, 300)), PLAIN)],
        })),
    ),
    (
        "hand-guard-equals",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Goes,
            changes: &[(
                1,
                C { ty: Type::Update, rows: &[U1], path: &[Step::Text("a")], at: None, value: Some(V::Int(2)) },
                Guard::Equals(&[0x05, 0x02]),
                PLAIN,
            )],
        })),
    ),
    (
        "hand-insert-at",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Goes,
            changes: &[(
                1,
                C {
                    ty: Type::Insert,
                    rows: &[Step::Text("l")],
                    path: &[],
                    at: Some(Step::Number(2)),
                    value: Some(V::Int(7)),
                },
                Guard::Absent,
                PLAIN,
            )],
        })),
    ),
    (
        "hand-long-value",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Ended(V::Text(
                "abcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghij\
                 abcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghij",
            )),
            changes: &[],
        })),
    ),
    (
        "hand-refused",
        Good(Meaning::Hand(H { head: HAND, whole: false, outcome: HO::Refused(52, V::Text("no")), changes: &[] })),
    ),
    (
        "hand-threw",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Refused(56, V::Text("boom")),
            changes: &[(4, U1_NULL, Guard::None, PLAIN)],
        })),
    ),
    (
        "hand-wide-numbers",
        Good(Meaning::Hand(H {
            head: hand::Head { resource: RESOURCE_1_TO_16, group: 300, link: 0x0102_0304, ask: 300 },
            whole: false,
            outcome: HO::Ended(V::Int(-1)),
            changes: &[(
                1 << 32,
                C { ty: Type::Remove, rows: &[Step::Number(300)], path: &[], at: None, value: None },
                Guard::None,
                PLAIN,
            )],
        })),
    ),
    (
        "hand-group-0",
        Good(Meaning::Hand(H {
            head: hand::Head { resource: RESOURCE_1_TO_16, group: 0, link: 7, ask: 3 },
            whole: false,
            outcome: HO::Goes,
            changes: &[(1, U1_NULL, Guard::None, PLAIN)],
        })),
    ),
    (
        "hand-none-ended",
        Good(Meaning::Hand(H { head: HAND_NONE, whole: false, outcome: HO::Ended(V::Text("ok")), changes: &[] })),
    ),
    (
        "hand-none-refused",
        Good(Meaning::Hand(H {
            head: HAND_NONE,
            whole: false,
            outcome: HO::Refused(56, V::Text("boom")),
            changes: &[],
        })),
    ),
    // A hand-in taken whole (spec/SURFACE.md 5.8 pick 7): field 3's bit 7,
    // then field 7's count of 0 checks before the changes; a check, which
    // A9 draws, and bit 7 on group "none" are refused.
    (
        "hand-whole-goes",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: true,
            outcome: HO::Goes,
            changes: &[(1, U1_NAME, Guard::None, PLAIN), (2, U1_NULL, Guard::Absent, PLAIN)],
        })),
    ),
    // A handler's ttl and op (since slice 4's A2 and A3).
    (
        "hand-ttl-op",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Goes,
            changes: &[
                (1, u1_set(&[], V::Int(7)), Guard::None, with_ttl(1000)),
                (2, u1_set(N, V::Int(1)), Guard::None, with_op(Op::Add, 0)),
                (3, C { ty: Type::Remove, rows: &[U1], path: &[], at: None, value: None }, Guard::None, PLAIN),
            ],
        })),
    ),
    ("bad-hand-whole-check", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-whole-none", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-bit-6", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-outcome-3", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-code-0", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-code-61", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-code-255", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-rule-change", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-number-0", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-number-same", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-number-falls", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-marked-write", Bad(Form::Hand, Refused::BadMark)),
    ("bad-hand-marked-first", Bad(Form::Hand, Refused::BadMark)),
    ("bad-hand-bare-mark", Bad(Form::Hand, Refused::BadKind)),
    ("bad-hand-none-goes", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-none-change", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-none-threw-change", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-trailing", Bad(Form::Hand, Refused::Trailing)),
    ("bad-hand-count-past", Bad(Form::Hand, Refused::PastEnd)),
    ("bad-hand-count-long", Bad(Form::Hand, Refused::LongVarint)),
    ("bad-hand-ends-no-value", Bad(Form::Hand, Refused::BadTag)),
    ("bad-hand-goes-value", Bad(Form::Hand, Refused::PastEnd)),
    ("bad-hand-touch", Bad(Form::Hand, Refused::BadOp)),
    ("bad-hand-room", Bad(Form::Hand, Refused::BadRoom)),
    ("bad-hand-ttl-0", Bad(Form::Hand, Refused::BadTtl)),
    ("bad-hand-write-more-flags", Bad(Form::Hand, Refused::BadKind)),
    ("bad-hand-write-key-twice", Bad(Form::Hand, Refused::DuplicateKey)),
    ("bad-hand-result-key-twice", Bad(Form::Hand, Refused::DuplicateKey)),
    ("bad-hand-reason-not-utf8", Bad(Form::Hand, Refused::NotUtf8)),
    ("bad-hand-number-long", Bad(Form::Hand, Refused::LongVarint)),
];

impl Meaning<'_> {
    fn form(&self) -> Form {
        match self {
            Meaning::Varint(_) => Form::Varint,
            Meaning::Int(_) => Form::Int,
            Meaning::U16(_) => Form::U16,
            Meaning::U32(_) => Form::U32,
            Meaning::U64(_) => Form::U64,
            Meaning::Bytes(_) => Form::Bytes,
            Meaning::Text(_) => Form::Text,
            Meaning::Crc(..) => Form::Crc,
            Meaning::Position(..) => Form::Position,
            Meaning::SlotText(..) => Form::SlotText,
            Meaning::SlotNumber(..) => Form::SlotNumber,
            Meaning::Value(_) | Meaning::Nested(_) | Meaning::Decoded(_) => Form::Value,
            Meaning::Change(_) | Meaning::ChangeBack(_) => Form::Change,
            Meaning::Outcome(..) | Meaning::OutcomeBack(..) => Form::Outcome,
            Meaning::Record(_) | Meaning::RecordBack(_) => Form::Record,
            Meaning::Batch(..) | Meaning::BatchBack(..) => Form::Batch,
            Meaning::AskWrite(..) | Meaning::AskWriteBack(..) => Form::AskWrite,
            Meaning::AskMark(_) => Form::AskMark,
            Meaning::Hand(_) | Meaning::HandBack(_) => Form::Hand,
        }
    }

    /// The meaning as the reader gives it back: a value as a tree.
    fn read_back(&self) -> Self {
        match self {
            Meaning::Value(v) => Meaning::Decoded(v.value()),
            Meaning::Nested(n) => Meaning::Decoded(nested(*n)),
            Meaning::Change(c) => Meaning::ChangeBack(c.back()),
            Meaning::Outcome(rows, outcome) => Meaning::OutcomeBack(rows.to_vec(), *outcome),
            Meaning::Record(rec) => Meaning::RecordBack(rec.back()),
            Meaning::Batch(head, records) => Meaning::BatchBack(*head, records.iter().map(R::back).collect()),
            Meaning::AskWrite(c, guard, mark, x) => Meaning::AskWriteBack(c.back(), *guard, *mark, *x),
            Meaning::Hand(h) => Meaning::HandBack(h.back()),
            other => other.clone(),
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        match *self {
            Meaning::Varint(v) => put_varint(out, v),
            Meaning::Int(n) => put_int(out, n),
            Meaning::U16(v) => put_u16(out, v),
            Meaning::U32(v) => put_u32(out, v),
            Meaning::U64(v) => put_u64(out, v),
            Meaning::Bytes(b) => put_bytes(out, b),
            Meaning::Text(s) => put_text(out, s),
            Meaning::Crc(b, _) => {
                out.extend_from_slice(b);
                put_u32(out, crc32(b));
            }
            Meaning::Position(epoch, seq) => put_position(out, Version::new(epoch, seq).unwrap()),
            Meaning::SlotText(text, _) => {
                out.extend_from_slice(text.as_bytes());
                put_u16(out, slot_of(text.as_bytes(), SLOT_MASK));
            }
            Meaning::SlotNumber(n, _) => {
                let mut payload = Vec::new();
                put_varint(&mut payload, n);
                out.extend_from_slice(&payload);
                put_u16(out, slot_of(&payload, SLOT_MASK));
            }
            Meaning::Value(ref v) => put_value(out, &v.value()),
            Meaning::Nested(n) => put_value(out, &nested(n)),
            Meaning::Decoded(ref v) => put_value(out, v),
            Meaning::Change(ref c) => {
                out.push(c.kind());
                c.write(out);
            }
            Meaning::Outcome(rows, outcome) => {
                let mut b = Vec::new();
                put_steps(&mut b, rows);
                put_outcome(out, &Reader::new(&b).steps().unwrap(), outcome);
            }
            Meaning::Record(ref rec) => rec.write(out),
            Meaning::Batch(head, records) => {
                batch::begin(out);
                for rec in records {
                    rec.write(out);
                }
                batch::seal(out, &head, u32::try_from(records.len()).unwrap()).unwrap();
            }
            Meaning::AskWrite(ref c, guard, mark, x) => put_one(out, c, guard, mark, x),
            Meaning::AskMark(slot) => put_ask_mark(out, slot),
            Meaning::Hand(ref h) => {
                let mut value = Vec::new();
                let outcome = match &h.outcome {
                    HO::Goes => hand::Outcome::Goes,
                    HO::Ended(v) => {
                        put_value(&mut value, &v.value());
                        hand::Outcome::Ended(&value)
                    }
                    HO::Refused(code, v) => {
                        put_value(&mut value, &v.value());
                        hand::Outcome::Refused { code: *code, reason: &value }
                    }
                };
                if h.whole {
                    put_whole_hand_in(out, &h.head, outcome, len64(h.changes));
                } else {
                    put_hand_in(out, &h.head, outcome, len64(h.changes));
                }
                for (number, c, guard, x) in h.changes {
                    put_number(out, *number);
                    put_one(out, c, *guard, false, *x);
                }
            }
            Meaning::ChangeBack(_)
            | Meaning::OutcomeBack(..)
            | Meaning::RecordBack(_)
            | Meaning::BatchBack(..)
            | Meaning::AskWriteBack(..)
            | Meaning::HandBack(_) => {
                unreachable!("a meaning read back is never written")
            }
        }
    }
}

/// A case's meaning as one line of JSON, the form the first line of its
/// file holds, so a reader in another language can check what it read.
/// Every whole number is a decimal string, since some pass 2^53; bytes are
/// lowercase hex; a value, a step, a guard, an outcome and a record's body
/// are each an array whose first item names the kind.
mod json {
    use super::*;
    use crate::golden_common::json::*;

    /// A change's fields, with no braces, so a record and an ask can hold
    /// them.
    fn change_fields(c: &C<'_>) -> String {
        let ty = match c.ty {
            Type::Update => "update",
            Type::Insert => "insert",
            Type::Remove => "remove",
        };
        format!(
            "\"type\":\"{ty}\",\"rows\":{},\"path\":{},\"at\":{},\"value\":{}",
            steps(c.rows),
            steps(c.path),
            c.at.map_or("null".into(), step),
            c.value.as_ref().map_or("null".into(), |v| value(&v.value())),
        )
    }

    fn change(c: &C<'_>) -> String {
        format!("{{{}}}", change_fields(c))
    }

    fn record(r: &R<'_>) -> String {
        let numbers = r.numbers.map_or("null".into(), |n| {
            format!("{{\"stream\":{},\"number\":{},\"floor\":{}}}", num(n.stream), num(n.number), num(n.floor))
        });
        let body = match &r.body {
            RB::Change(c) => format!("[\"change\",{}]", change(c)),
            RB::Outcome(rows, o) => format!("[\"outcome\",{},{}]", steps(rows), outcome(*o)),
            RB::Mark(slot) => format!("[\"mark\",{}]", num(slot)),
            RB::Expiry(rows, _) => {
                let gone = C { ty: Type::Remove, rows, path: &[], at: None, value: None };
                format!("[\"change\",{}]", change(&gone))
            }
            RB::Skipped(kind) => format!("[\"skipped\",{}]", num(kind)),
        };
        // An expiry says its reason after its tail; no other record does.
        let why = match &r.body {
            RB::Expiry(_, why) => format!(",\"reason\":{}", reason(*why)),
            _ => String::new(),
        };
        format!(
            "{{\"seq\":{},\"more\":{},\"numbers\":{numbers},\"mark\":{},\"body\":{body},\"tail\":{}{why}}}",
            num(r.seq),
            hex(r.more),
            r.mark,
            hex(r.tail),
        )
    }

    fn head(h: &Head) -> String {
        format!(
            "{{\"resource\":{},\"group\":{},\"term\":{},\"base\":{},\"time\":{}}}",
            hex(&h.resource),
            num(h.group),
            num(h.term),
            num(h.base),
            num(h.time),
        )
    }

    /// A hand-in's fields: its head, how the turn ended, and each change
    /// with its number in the run.
    fn hand_fields(h: &H<'_>) -> String {
        let outcome = match &h.outcome {
            HO::Goes => "[\"goes\"]".into(),
            HO::Ended(v) => format!("[\"ended\",{}]", value(&v.value())),
            HO::Refused(code, v) => format!("[\"refused\",{},{}]", num(code), value(&v.value())),
        };
        let changes = h.changes.iter().map(|(n, c, g, x)| {
            format!("{{\"number\":{},\"change\":{},\"guard\":{}{}}}", num(n), change(c), guard(*g), more(*x))
        });
        // A whole hand-in says so; any other's meaning is as before it.
        let whole = if h.whole { ",\"whole\":true" } else { "" };
        format!(
            "\"resource\":{},\"group\":{},\"link\":{},\"ask\":{}{whole},\"outcome\":{outcome},\"changes\":{}",
            hex(&h.head.resource),
            num(h.head.group),
            num(h.head.link),
            num(h.head.ask),
            list(changes),
        )
    }

    /// What a write's more flags say, each only when it is there, so a
    /// write with none prints as it did before them.
    fn more(x: X<'_>) -> String {
        let ttl = if x.ttl == 0 { String::new() } else { format!(",\"ttl\":{}", num(x.ttl)) };
        let op = x.op.map_or_else(String::new, |o| format!(",\"op\":{}", op(o)));
        format!("{ttl}{op}{}", if x.room { ",\"room\":true" } else { "" })
    }

    pub fn form(f: Form) -> &'static str {
        match f {
            Form::Varint => "varint",
            Form::Int => "int",
            Form::U16 => "u16",
            Form::U32 => "u32",
            Form::U64 => "u64",
            Form::Bytes => "bytes",
            Form::Text => "text",
            Form::Crc => "crc",
            Form::Position => "position",
            Form::SlotText => "slot-text",
            Form::SlotNumber => "slot-number",
            Form::Value => "value",
            Form::Change => "change",
            Form::Outcome => "outcome",
            Form::Record => "record",
            Form::Batch => "batch",
            Form::AskWrite => "ask-write",
            Form::AskMark => "ask-mark",
            Form::Hand => "hand-in",
        }
    }

    /// A case's line.
    pub fn case(case: &Case) -> String {
        let (f, rest) = match case {
            Bad(f, why) => (*f, format!("\"refused\":\"{why:?}\"")),
            Good(m) => (
                m.form(),
                match m {
                    Meaning::Varint(v) | Meaning::U64(v) => format!("\"value\":{}", num(v)),
                    Meaning::Int(n) => format!("\"value\":{}", num(n)),
                    Meaning::U16(v) => format!("\"value\":{}", num(v)),
                    Meaning::U32(v) => format!("\"value\":{}", num(v)),
                    Meaning::Bytes(b) => format!("\"value\":{}", hex(b)),
                    Meaning::Text(t) => format!("\"value\":{}", text(t)),
                    Meaning::Crc(b, c) => format!("\"covered\":{},\"crc\":{}", hex(b), num(c)),
                    Meaning::Position(e, q) => format!("\"epoch\":{},\"seq\":{}", num(e), num(q)),
                    Meaning::SlotText(t, slot) => format!("\"payload\":{},\"slot\":{}", text(t), num(slot)),
                    Meaning::SlotNumber(n, slot) => format!("\"payload\":{},\"slot\":{}", num(n), num(slot)),
                    Meaning::Value(v) => format!("\"value\":{}", value(&v.value())),
                    Meaning::Nested(n) => format!("\"value\":{}", value(&nested(*n))),
                    Meaning::Change(c) => change_fields(c),
                    Meaning::Outcome(rows, o) => format!("\"rows\":{},\"outcome\":{}", steps(rows), outcome(*o)),
                    Meaning::Record(r) => format!("\"record\":{}", record(r)),
                    Meaning::Batch(h, rs) => {
                        format!("\"head\":{},\"records\":{}", head(h), list(rs.iter().map(record)))
                    }
                    Meaning::AskWrite(c, g, m, x) => {
                        format!("\"change\":{},\"guard\":{},\"mark\":{m}{}", change(c), guard(*g), more(*x))
                    }
                    Meaning::AskMark(slot) => format!("\"slot\":{}", num(slot)),
                    Meaning::Hand(h) => hand_fields(h),
                    Meaning::Decoded(_)
                    | Meaning::ChangeBack(_)
                    | Meaning::OutcomeBack(..)
                    | Meaning::RecordBack(_)
                    | Meaning::BatchBack(..)
                    | Meaning::AskWriteBack(..)
                    | Meaning::HandBack(_) => unreachable!("a case's meaning is never one read back"),
                },
            ),
        };
        format!("{{\"form\":\"{}\",{rest}}}", form(f))
    }
}

/// Reads one meaning of `form` from `r`.
fn read<'a>(form: Form, r: &mut Reader<'a>) -> Result<Meaning<'a>, Refused> {
    Ok(match form {
        Form::Varint => Meaning::Varint(r.varint()?),
        Form::Int => Meaning::Int(r.int()?),
        Form::U16 => Meaning::U16(r.u16()?),
        Form::U32 => Meaning::U32(r.u32()?),
        Form::U64 => Meaning::U64(r.u64()?),
        Form::Bytes => Meaning::Bytes(r.bytes()?),
        Form::Text => Meaning::Text(r.text()?),
        Form::Crc => {
            let covered = r.take(r.left().saturating_sub(4))?;
            let crc = r.u32()?;
            assert_eq!(crc32(covered), crc, "the checksum read is not the checksum of the bytes it covers");
            Meaning::Crc(covered, crc)
        }
        Form::Position => {
            let v = r.position()?;
            Meaning::Position(v.epoch(), v.seq())
        }
        Form::SlotText | Form::SlotNumber => {
            let payload = r.take(r.left().saturating_sub(2))?;
            let slot = r.u16()?;
            assert_eq!(slot_of(payload, SLOT_MASK), slot, "the slot read is not the slot of the payload");
            if let Form::SlotText = form {
                Meaning::SlotText(core::str::from_utf8(payload).map_err(|_| Refused::NotUtf8)?, slot)
            } else {
                let mut p = Reader::new(payload);
                let n = p.varint()?;
                assert!(p.is_done(), "bytes after the number's varint");
                Meaning::SlotNumber(n, slot)
            }
        }
        Form::Value => Meaning::Decoded(r.value_tree()?),
        Form::Change => {
            // A change alone, as in an ask's write: a kind byte of record
            // kind 0 with no more flags, then the change. Bit 6 is refused
            // too: a change alone has no stream for a mark to agree with.
            let mut c = *r;
            let kind = c.u8()?;
            if record_kind(kind) != KIND_CHANGE || kind & (HAS_MARK | HAS_MORE) != 0 {
                return Err(Refused::BadKind);
            }
            let change = c.change(Type::from_code(kind)?, kind & HAS_AT != 0, &mut Keys::new())?;
            *r = c;
            Meaning::ChangeBack(CBack::of(&change))
        }
        Form::Outcome => {
            let (row, outcome): (Steps<'a>, Outcome) = r.outcome()?;
            Meaning::OutcomeBack(row.collect(), outcome)
        }
        Form::Record => Meaning::RecordBack(RBack::of(&r.record(&mut Keys::new())?)),
        Form::Batch => {
            // A batch is one entry's bytes: all that is left.
            let b = batch::read(r.rest(), &mut Keys::new())?;
            r.take(r.left())?;
            let records = b.records().map(|rec| RBack::of(&rec)).collect();
            Meaning::BatchBack(b.head(), records)
        }
        Form::AskWrite => {
            let Write { change, guard, marked, op, room, ttl, next } = r.ask_write(&mut Keys::new())?;
            assert!(next.is_empty(), "one write read alone has writes after it");
            Meaning::AskWriteBack(CBack::of(&change), guard, marked, X { ttl, op, room })
        }
        Form::AskMark => match r.ask_item(&mut Keys::new())? {
            Item::Mark(slot) => Meaning::AskMark(slot),
            Item::Write(_) => panic!("an ask-mark file holds a write"),
        },
        Form::Hand => {
            // A hand-in is all the bytes the kernel's door is given.
            let h = hand::read(r.rest(), &mut Keys::new())?;
            r.take(r.left())?;
            let tree = |v: &[u8]| Reader::new(v).value_tree().unwrap();
            let outcome = match h.outcome() {
                hand::Outcome::Goes => HOBack::Goes,
                hand::Outcome::Ended(v) => HOBack::Ended(tree(v)),
                hand::Outcome::Refused { code, reason } => HOBack::Refused(code, tree(reason)),
            };
            let changes: Vec<HCBack<'a>> = h
                .writes()
                .map(|HandWrite { number, write }| {
                    assert!(!write.marked, "the walk gave a marked write, and a hand-in holds no mark");
                    let Write { op, room, ttl, .. } = write;
                    (number, CBack::of(&write.change), write.guard, X { ttl, op, room })
                })
                .collect();
            assert_eq!(len64(&changes), h.count(), "the walk gave fewer changes than the count");
            Meaning::HandBack(HBack { head: h.head(), whole: h.whole(), outcome, changes })
        }
    })
}

#[test]
fn every_golden_case_encodes_to_its_bytes_and_decodes_to_its_meaning() {
    for (name, case) in CASES {
        let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
        let bytes = bytes_of(name, &text);
        assert_eq!(
            meaning_of(name, &text),
            json::case(case),
            "{name}: the file's first line is not the case's meaning"
        );
        let mut r = Reader::new(&bytes);
        match case {
            Good(meaning) => {
                let mut out = Vec::new();
                meaning.write(&mut out);
                assert_eq!(out, bytes, "{name}: the meaning encodes to other bytes");
                assert_eq!(
                    read(meaning.form(), &mut r),
                    Ok(meaning.read_back()),
                    "{name}: the bytes decode to another meaning"
                );
                assert!(r.is_done(), "{name}: bytes are left after the meaning");
            }
            Bad(form, why) => {
                assert_eq!(read(*form, &mut r), Err(*why), "{name}: the bytes are not refused by name");
                assert_eq!(r.rest(), &bytes[..], "{name}: a refused read moved the reader");
            }
        }
    }
}

/// Golden files whose cases live in another test file, by the start of
/// their names, each with that file.
const ELSEWHERE: &[&str] = &[
    "tape-",        // tests/tape.rs: the recorder's tape (SHAPES 10.4)
    "bad-tape-",    // tests/tape.rs
    "again-",       // tests/again.rs: the read that encodes again (`links.5`)
    "bad-again-",   // tests/again.rs
    "journal-",     // tests/journal.rs: a journal segment and its rows (SHAPES 6.3, 6.6)
    "bad-journal-", // tests/journal.rs
    "boot-",        // tests/boot.rs: the boot record (SHAPES 6.2)
    "bad-boot-",    // tests/boot.rs
    "heal-",        // tests/golden_heal.rs: slice 2's new shapes (spec/HEAL.md 6, step GW)
    "bad-heal-",    // tests/golden_heal.rs
];

/// Every record file's length (SHAPES 5.2 field 1) counts the bytes after
/// it, refused files too, unless the length is the fault: so a refused
/// file holds only the fault its name says, and a reader that checks the
/// length first still meets that fault.
#[test]
fn every_record_file_s_length_counts_the_bytes_after_it() {
    let length_faults = ["bad-record-change-past-length"];
    let mut checked = 0;
    for (name, case) in CASES {
        let form = match case {
            Good(meaning) => meaning.form(),
            Bad(form, _) => *form,
        };
        if !matches!(form, Form::Record) || length_faults.contains(name) {
            continue;
        }
        let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
        let bytes = bytes_of(name, &text);
        let mut r = Reader::new(&bytes);
        let len = r.varint().unwrap_or_else(|e| panic!("{name}: no length: {e:?}"));
        assert_eq!(len, r.left(), "{name}: the length does not count the bytes after it");
        checked += 1;
    }
    assert!(checked > 20, "{checked} record files checked");
}

#[test]
fn every_golden_file_has_a_case_and_every_case_a_file() {
    // The link messages' files have their cases in `tests/golden_link.rs`.
    let mut files: Vec<String> = fs::read_dir(golden_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| !is_link(name) && !ELSEWHERE.iter().any(|p| name.starts_with(p)))
        .collect();
    files.sort();
    let mut cases: Vec<String> = CASES.iter().map(|(name, _)| format!("{name}.txt")).collect();
    cases.sort();
    assert_eq!(files, cases);
}

#[test]
fn the_golden_reader_refuses_a_bad_line() {
    let bad =
        ["80 01", "8 01  # SHAPES 1", "80 1g  # SHAPES 1", "80 01  # 1 varint", "  # SHAPES 1", "80 0A  # SHAPES 1"];
    for line in bad {
        let text = format!("= {{}}\n{line}");
        assert!(std::panic::catch_unwind(|| bytes_of("plant", &text)).is_err(), "`{line}` was read");
    }
    let good = "= {\"form\":\"varint\",\"value\":\"128\"}\n80 01  # SHAPES 1 varint\n02  # SHAPES 1 u8";
    assert_eq!(bytes_of("plant", good), [0x80, 0x01, 0x02]);
    assert_eq!(meaning_of("plant", good), "{\"form\":\"varint\",\"value\":\"128\"}");
    assert!(std::panic::catch_unwind(|| meaning_of("plant", "80 01  # SHAPES 1 varint")).is_err());
}
