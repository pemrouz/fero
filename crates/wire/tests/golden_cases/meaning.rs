//! What a golden file's bytes say ([`Meaning`]), written by `wire`'s
//! writers and read by its readers. Each shape is here twice: as a case says
//! it, borrowed, so that a case can be a constant, and as the reader gives it
//! back, a value as a tree.

use wire::ask::{
    put_ask_mark, put_ask_marked_write, put_ask_more_write, put_ask_room_write, put_ask_tied_write, put_ask_write,
    Guard, Item, Write, TTL_KEPT,
};
use wire::batch::{self, Head};
use wire::change::{put_change, put_steps, Change, Step, Steps, Type};
use wire::crc::crc32;
use wire::cursor::put_slots;
use wire::hand::{self, put_hand_in_as, put_number, HandWrite};
use wire::num::{len64, put_int, put_u16, put_u32, put_u64, put_varint};
use wire::op::Op;
use wire::record::{
    put_change_record, put_expiry_record, put_mark_record, put_outcome, put_outcome_record, record_kind, Body, Numbers,
    Outcome, Reason, Record, HAS_AT, HAS_MARK, HAS_MORE, KIND_CHANGE,
};
use wire::slot::{slot_of, SLOT_MASK};
use wire::step::{flag, put_look, put_question, End, Question};
use wire::text::{put_bytes, put_text};
use wire::value::{put_value, Value};
use wire::version::put_position;
use wire::{Keys, Reader, Refused, Version};

/// A value as a golden case says it, borrowed, so a case can be a
/// constant. It becomes a [`Value`] to write and to compare.
#[derive(Clone, Debug, PartialEq)]
pub enum V<'a> {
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
    pub fn value(&self) -> Value {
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
pub struct C<'a> {
    pub ty: Type,
    pub rows: &'a [Step<'a>],
    pub path: &'a [Step<'a>],
    pub at: Option<Step<'a>>,
    pub value: Option<V<'a>>,
}

/// A change as the reader gives it back.
#[derive(Clone, Debug, PartialEq)]
pub struct CBack<'a> {
    pub ty: Type,
    pub rows: Vec<Step<'a>>,
    pub path: Vec<Step<'a>>,
    pub at: Option<Step<'a>>,
    pub value: Option<Value>,
}

impl<'a> C<'a> {
    /// The kind byte's bits for this change: its type, and the flag for
    /// `at`.
    pub fn kind(&self) -> u8 {
        self.ty.code() | if self.at.is_some() { HAS_AT } else { 0 }
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        let value = self.value.as_ref().map(|v| {
            let mut b = Vec::new();
            put_value(&mut b, &v.value());
            b
        });
        put_change(out, self.rows, self.path, self.at, value.as_deref());
    }

    pub fn back(&self) -> CBack<'a> {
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
    pub fn of(c: &Change<'a>) -> Self {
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
pub enum RB<'a> {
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
pub struct R<'a> {
    pub seq: u64,
    pub more: &'a [u8],
    pub numbers: Option<Numbers>,
    pub mark: bool,
    pub body: RB<'a>,
    pub tail: &'a [u8],
}

/// What a record holds, as the reader gives it back.
#[derive(Clone, Debug, PartialEq)]
pub enum RBBack<'a> {
    Change(CBack<'a>),
    Outcome(Vec<Step<'a>>, Outcome),
    Mark(u16),
    /// An expiry: the remove it reads as, and its reason.
    Expiry(CBack<'a>, Reason),
    Skipped(u8),
}

/// A record as the reader gives it back.
#[derive(Clone, Debug, PartialEq)]
pub struct RBack<'a> {
    pub seq: u64,
    pub more: &'a [u8],
    pub numbers: Option<Numbers>,
    pub mark: bool,
    pub body: RBBack<'a>,
    pub tail: &'a [u8],
}

impl<'a> R<'a> {
    /// Writes the record. One with no more flags and no tail is written by
    /// wire's record writers, which set bit 6 from the stream. The others
    /// are laid out here, field by field, from wire's field writers, since
    /// a tail may hold fields no writer makes (`tests/record.rs` checks the
    /// writers of fields 12 and 13).
    pub fn write(&self, out: &mut Vec<u8>) {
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

    pub fn lay_out(&self, out: &mut Vec<u8>) {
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

    pub fn back(&self) -> RBack<'a> {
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
    pub fn of(rec: &Record<'a>) -> Self {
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
pub fn nested(n: u32) -> Value {
    (0..n).fold(Value::Null, |inner, _| Value::Array(vec![inner]))
}

/// How a hand-in's turn ended, as a golden case says it (SHAPES 10.2 fields
/// 3 to 5): the return value, or the refusal code and the reason.
#[derive(Clone, Debug, PartialEq)]
pub enum HO<'a> {
    Goes,
    Ended(V<'a>),
    Refused(u8, V<'a>),
}

/// How a hand-in's turn ended, as the reader gives it back.
#[derive(Clone, Debug, PartialEq)]
pub enum HOBack {
    Goes,
    Ended(Value),
    Refused(u8, Value),
}

/// What a write's more flags say (SHAPES 7.5 fields 14, 16 and 20): its ttl
/// in milliseconds, 0 for none, whether it ties its row to its session,
/// its op, and whether it is a room write. A bound of an op is a value's
/// bytes, as [`Guard::Equals`]'s is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct X<'a> {
    pub ttl: u64,
    pub tie: bool,
    pub op: Option<Op<'a>>,
    pub room: bool,
}

/// A write with no more flags.
pub const PLAIN: X<'static> = X { ttl: 0, tie: false, op: None, room: false };
/// A room write.
pub const ROOM: X<'static> = X { room: true, ..PLAIN };

/// A write with a ttl.
pub const fn with_ttl(ms: u64) -> X<'static> {
    X { ttl: ms, ..PLAIN }
}

/// A write with an op, and a ttl unless it is 0.
pub const fn with_op(op: Op<'_>, ttl: u64) -> X<'_> {
    X { ttl, tie: false, op: Some(op), room: false }
}

/// Writes one write of an ask, by the writer of `wire`'s that is made for
/// what it holds.
pub fn put_one(out: &mut Vec<u8>, c: &C<'_>, guard: Guard<'_>, marked: bool, x: X<'_>) {
    let value = c.value.as_ref().map(|v| {
        let mut b = Vec::new();
        put_value(&mut b, &v.value());
        b
    });
    let value = value.as_deref();
    // A touch with no ttl reads as one that keeps its row's.
    let x = if x.ttl == TTL_KEPT { X { ttl: 0, ..x } } else { x };
    if x.tie {
        assert!(!x.room, "no golden write ties a room write");
        return put_ask_tied_write(out, marked, c.ty, c.rows, c.path, c.at, value, guard, x.ttl, x.op);
    }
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
pub type HC<'a> = (u64, C<'a>, Guard<'a>, X<'a>);

/// One change of a hand-in, as the reader gives it back.
pub type HCBack<'a> = (u64, CBack<'a>, Guard<'a>, X<'a>);

/// A hand-in as a golden case says it (SHAPES 10.2).
#[derive(Clone, Debug, PartialEq)]
pub struct H<'a> {
    pub head: hand::Head,
    /// Field 3's bit 7: taken whole, with 0 checks (since slice 4's batches).
    pub whole: bool,
    pub outcome: HO<'a>,
    /// Field 8, with field 3's bit 6: where the run's own asks wrote.
    pub places: Option<&'a [(u16, Version)]>,
    pub changes: &'a [HC<'a>],
}

/// A hand-in as the reader gives it back.
#[derive(Clone, Debug, PartialEq)]
pub struct HBack<'a> {
    pub head: hand::Head,
    pub whole: bool,
    pub outcome: HOBack,
    pub places: Option<Vec<(u16, Version)>>,
    pub changes: Vec<HCBack<'a>>,
}

impl<'a> H<'a> {
    pub fn back(&self) -> HBack<'a> {
        HBack {
            head: self.head,
            whole: self.whole,
            places: self.places.map(<[_]>::to_vec),
            outcome: match &self.outcome {
                HO::Goes => HOBack::Goes,
                HO::Ended(v) => HOBack::Ended(v.value()),
                HO::Refused(code, v) => HOBack::Refused(*code, v.value()),
            },
            changes: self.changes.iter().map(|(n, c, g, x)| (*n, c.back(), *g, *x)).collect(),
        }
    }
}

/// A step's question as a golden case says it (SHAPES 10.2): its call, its
/// flags, how the handler ended with the code and the value, its writes, and
/// its reads, each of a partition or a row.
#[derive(Clone, Debug, PartialEq)]
pub struct Q<'a> {
    pub call: (u32, u64),
    pub first: bool,
    pub behind: bool,
    pub end: Option<(u8, V<'a>)>,
    pub writes: &'a [(C<'a>, Guard<'a>, X<'a>)],
    pub reads: &'a [(bool, &'a [Step<'a>])],
}

/// A step's question as the reader gives it back.
#[derive(Clone, Debug, PartialEq)]
pub struct QBack<'a> {
    pub call: (u32, u64),
    pub first: bool,
    pub behind: bool,
    pub end: Option<(u8, Value)>,
    pub writes: Vec<(CBack<'a>, Guard<'a>, X<'a>)>,
    pub reads: Vec<(bool, Vec<Step<'a>>)>,
}

impl<'a> Q<'a> {
    fn write(&self, out: &mut Vec<u8>) {
        let flags = (if self.first { flag::FIRST } else { 0 }) | (if self.behind { flag::BEHIND } else { 0 });
        let mut value = Vec::new();
        let end = self.end.as_ref().map(|(code, v)| {
            put_value(&mut value, &v.value());
            End { code: *code, value: &value }
        });
        put_question(out, self.call, flags, end.as_ref(), len64(self.writes));
        for (c, guard, x) in self.writes {
            put_one(out, c, *guard, false, *x);
        }
        if self.end.is_none() {
            put_varint(out, len64(self.reads));
        }
        for (partition, key) in self.reads {
            let mut steps = Vec::new();
            put_steps(&mut steps, key);
            put_look(out, *partition, &steps);
        }
    }

    fn back(&self) -> QBack<'a> {
        QBack {
            call: self.call,
            first: self.first,
            behind: self.behind,
            end: self.end.as_ref().map(|(code, v)| (*code, v.value())),
            writes: self.writes.iter().map(|(c, g, x)| (c.back(), *g, *x)).collect(),
            reads: self.reads.iter().map(|(p, key)| (*p, key.to_vec())).collect(),
        }
    }
}

impl<'a> QBack<'a> {
    pub fn of(q: &Question<'a>) -> Self {
        let (mut writes, mut reads) = (q.writes, q.reads);
        QBack {
            call: (q.link, q.ask),
            first: q.first,
            behind: q.behind,
            end: q.end.map(|e| (e.code, Reader::new(e.value).value_tree().unwrap())),
            writes: core::iter::from_fn(|| writes.write())
                .map(|w| (CBack::of(&w.change), w.guard, X { ttl: w.ttl, tie: w.tie, op: w.op, room: w.room }))
                .collect(),
            reads: core::iter::from_fn(|| reads.look()).map(|l| (l.partition, l.key.collect())).collect(),
        }
    }
}

/// What a golden file's bytes say.
#[derive(Clone, Debug, PartialEq)]
pub enum Meaning<'a> {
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
    /// A question of a step (SHAPES 10.2).
    Question(Q<'a>),
    /// A question as the reader gives it back.
    QuestionBack(QBack<'a>),
}

/// Which form a file's bytes are read as.
#[derive(Clone, Copy, Debug)]
pub enum Form {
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
    Question,
}

/// A golden file's case: bytes that say a meaning, or bytes the page makes
/// illegal in a form, with the refusal they must get. The cases sit in one
/// constant table, so a large meaning costs nothing worth a box.
#[allow(clippy::large_enum_variant)]
pub enum Case {
    Good(Meaning<'static>),
    Bad(Form, Refused),
}

impl Meaning<'_> {
    pub fn form(&self) -> Form {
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
            Meaning::Question(_) | Meaning::QuestionBack(_) => Form::Question,
        }
    }

    /// The meaning as the reader gives it back: a value as a tree.
    pub fn read_back(&self) -> Self {
        match self {
            Meaning::Value(v) => Meaning::Decoded(v.value()),
            Meaning::Nested(n) => Meaning::Decoded(nested(*n)),
            Meaning::Change(c) => Meaning::ChangeBack(c.back()),
            Meaning::Outcome(rows, outcome) => Meaning::OutcomeBack(rows.to_vec(), *outcome),
            Meaning::Record(rec) => Meaning::RecordBack(rec.back()),
            Meaning::Batch(head, records) => Meaning::BatchBack(*head, records.iter().map(R::back).collect()),
            Meaning::AskWrite(c, guard, mark, x) => Meaning::AskWriteBack(c.back(), *guard, *mark, *x),
            Meaning::Hand(h) => Meaning::HandBack(h.back()),
            Meaning::Question(q) => Meaning::QuestionBack(q.back()),
            other => other.clone(),
        }
    }

    pub fn write(&self, out: &mut Vec<u8>) {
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
            Meaning::Question(ref q) => q.write(out),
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
                let mut places = Vec::new();
                put_slots(&mut places, h.places.unwrap_or(&[]));
                let places = h.places.map(|_| &places[..]);
                put_hand_in_as(out, &h.head, outcome, places, h.whole, len64(h.changes));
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
            | Meaning::HandBack(_)
            | Meaning::QuestionBack(_) => {
                unreachable!("a meaning read back is never written")
            }
        }
    }
}

/// Reads one meaning of `form` from `r`.
pub fn read<'a>(form: Form, r: &mut Reader<'a>) -> Result<Meaning<'a>, Refused> {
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
            let Write { change, guard, marked, op, room, ttl, tie, next } = r.ask_write(&mut Keys::new())?;
            assert!(next.is_empty(), "one write read alone has writes after it");
            Meaning::AskWriteBack(CBack::of(&change), guard, marked, X { ttl, tie, op, room })
        }
        Form::AskMark => match r.ask_item(&mut Keys::new())? {
            Item::Mark(slot) => Meaning::AskMark(slot),
            Item::Write(_) => panic!("an ask-mark file holds a write"),
        },
        Form::Question => Meaning::QuestionBack(QBack::of(&r.question(&mut Keys::new())?)),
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
                    let Write { op, room, ttl, tie, .. } = write;
                    (number, CBack::of(&write.change), write.guard, X { ttl, tie, op, room })
                })
                .collect();
            assert_eq!(len64(&changes), h.count(), "the walk gave fewer changes than the count");
            Meaning::HandBack(HBack {
                head: h.head(),
                whole: h.whole(),
                outcome,
                places: h.places().map(Iterator::collect),
                changes,
            })
        }
    })
}
