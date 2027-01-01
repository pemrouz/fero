//! What a door test asks: a write or a call of one row, built part by part
//! from [`set`], [`remove`], [`add`] and the rest, and turned into the
//! bytes of SHAPES 7.5 by `wire`'s own writer.

use wire::ask::{put_ask_more_write, put_ask_room_write, put_ask_tied_write, Guard};
use wire::change::{put_steps, Step, Type};
use wire::op::{put_number, Op};
use wire::record::MARK_STREAM;
use wire::slot::slot_of;
use wire::value::{put_value, Value};
use wire::Version;

/// The partition a row is in, unless its test names another.
pub const P: &str = "p";

/// The link an ask's copy `copy` comes in on: one of its own, so two
/// copies of one ask are told apart.
pub fn link(copy: u64) -> u32 {
    3 + u32::try_from(copy).unwrap()
}

/// A partition of the slot [`P`] is not in, of a group of two.
pub fn other_part() -> &'static str {
    let slot = |p: &str| slot_of(p.as_bytes(), 1);
    ["q", "r", "s", "t", "u"].into_iter().find(|q| slot(q) != slot(P)).expect("a partition of the other slot")
}

/// A deriver reader's stream: bit 63, a name part, source slot 7.
pub const DERIVER: u64 = MARK_STREAM | (0x3_9cf6_1f15_2e4a << 12) | 7;

/// The version of sequence `seq`, under epoch 0.
pub fn v(seq: u64) -> Version {
    Version::new(0, seq).unwrap()
}

/// A value's bytes.
pub fn enc(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, value);
    out
}

pub fn obj(fields: &[(&str, Value)]) -> Value {
    Value::Object(fields.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}

pub fn text(s: &str) -> Value {
    Value::Text(s.to_string())
}

/// The number `x` is, in its one legal form.
pub fn num(x: f64) -> Vec<u8> {
    let mut out = Vec::new();
    put_number(&mut out, x.to_bits());
    out
}

/// The row key `[part, row]`'s bytes.
pub fn key(part: &str, row: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, &[Step::Text(part), Step::Text(row)]);
    out
}

/// One step of a key or a path, as an ask holds it.
#[derive(Clone, Debug)]
pub enum S {
    Text(String),
    Number(u64),
}

impl From<&str> for S {
    fn from(s: &str) -> S {
        S::Text(s.to_string())
    }
}

impl From<u64> for S {
    fn from(n: u64) -> S {
        S::Number(n)
    }
}

impl From<Step<'_>> for S {
    fn from(s: Step<'_>) -> S {
        match s {
            Step::Text(s) => s.into(),
            Step::Number(n) => n.into(),
        }
    }
}

impl S {
    pub fn step(&self) -> Step<'_> {
        match self {
            S::Text(s) => Step::Text(s),
            S::Number(n) => Step::Number(*n),
        }
    }
}

pub fn steps(steps: &[S]) -> Vec<Step<'_>> {
    steps.iter().map(S::step).collect()
}

/// A guard, as a test names it; `equals` with its operand.
#[derive(Clone, Debug)]
pub enum G {
    None,
    Version(u64),
    Absent,
    Present,
    Equals(Value),
    Expired,
    /// `lock`: the lock's name and its token.
    Lock(String, Version),
}

/// A guard given as a number is the row's version.
impl From<u64> for G {
    fn from(seq: u64) -> G {
        G::Version(seq)
    }
}

/// An op, as a test names it; a bound is any value.
#[derive(Clone, Debug)]
pub enum O {
    Add,
    Max,
    Min,
    Merge,
    /// The row's end moved, its value kept.
    Touch,
    /// The leader's writer time, plus the operand.
    Now,
    /// The operand's items put at an array's end.
    Push,
    Bounded(Option<Value>, Option<Value>),
}

/// What an ask does to its row.
#[derive(Clone, Debug)]
pub enum What {
    Set(Value),
    Remove,
    /// An insert, and a set at an order step: no judge takes them.
    Insert(Value),
    At(Value),
    /// An op, with its operand.
    Op(O, Value),
    /// A room write, on the partition: `room.set` of these rows, or with
    /// none `room.remove()`.
    Room(Option<Value>),
    /// A call on the row, which a handler answers.
    Call,
    /// A deriver's bare mark to this output slot; the row is not read.
    Mark(u16),
}

/// One ask: what it does, where, and its numbers. [`batch`] joins several
/// writes into one.
#[derive(Clone, Debug)]
pub struct Ask {
    /// The row's key: its partition, then its name.
    pub key: Vec<S>,
    /// The field path; empty for the whole row.
    pub path: Vec<S>,
    pub what: What,
    pub guard: G,
    /// The time to live it gives its row; 0 for none.
    pub ttl: u64,
    /// A deriver's write, bit 6 of its kind byte.
    pub marked: bool,
    /// Whether it ties its row to its stream, more-flags bit 1
    /// (spec/SURFACE.md 5.17).
    pub tie: bool,
    /// A batch's writes after the first; only what they do is read.
    pub more: Vec<Ask>,
    /// How many writes the ask says it holds.
    pub count: u64,
    pub stream: u64,
    /// Its number in the stream; with none, the bench gives it the next.
    pub number: Option<u64>,
    /// The link and the ask number of its reply token, where a test names
    /// them; else a link for each copy, and its number.
    pub token: Option<(u32, u64)>,
    /// The number before it: 0 with a number of the bench's, so a refused
    /// ask, whose number is never used again, leaves no gap.
    pub before: u64,
    /// The first number of its stream whose answer the writer still needs.
    pub floor: u64,
    pub copy: u64,
}

/// An ask of `what` at `path` of `row`, in stream 1.
pub fn ask(row: &str, path: &[&str], what: What) -> Ask {
    Ask {
        key: vec![P.into(), row.into()],
        path: path.iter().map(|&s| s.into()).collect(),
        what,
        guard: G::None,
        ttl: 0,
        marked: false,
        tie: false,
        more: Vec::new(),
        count: 1,
        stream: 1,
        number: None,
        token: None,
        before: 0,
        floor: 0,
        copy: 0,
    }
}

pub fn set(row: &str, path: &[&str], value: Value) -> Ask {
    ask(row, path, What::Set(value))
}

pub fn remove(row: &str, path: &[&str]) -> Ask {
    ask(row, path, What::Remove)
}

/// [`set`], numbered `number` right after `number - 1`.
pub fn nth_set(row: &str, path: &[&str], value: Value, number: u64) -> Ask {
    set(row, path, value).numbered(number)
}

/// [`remove`], numbered `number` right after `number - 1`.
pub fn nth_remove(row: &str, path: &[&str], number: u64) -> Ask {
    remove(row, path).numbered(number)
}

pub fn op(row: &str, path: &[&str], o: O, operand: Value) -> Ask {
    ask(row, path, What::Op(o, operand))
}

pub fn add(row: &str, path: &[&str], n: Value) -> Ask {
    op(row, path, O::Add, n)
}

/// `touch`: the ttl alone, on a row there.
pub fn touch(row: &str, ttl: u64) -> Ask {
    op(row, &[], O::Touch, Value::Undefined).ttl(ttl)
}

/// A room write on the room of partition [`P`].
pub fn room(rows: Option<Value>) -> Ask {
    ask("", &[], What::Room(rows))
}

/// One ask of all of `writes`, with the first one's numbers.
pub fn batch(writes: &[Ask]) -> Ask {
    Ask { more: writes[1..].to_vec(), count: writes.len() as u64, ..writes[0].clone() }
}

impl Ask {
    pub fn part(mut self, part: impl Into<S>) -> Ask {
        self.key[0] = part.into();
        self
    }
    /// On the row of this key, any count of names.
    pub fn keyed(self, key: &[&str]) -> Ask {
        Ask { key: key.iter().map(|&s| s.into()).collect(), ..self }
    }
    pub fn guard(self, guard: impl Into<G>) -> Ask {
        Ask { guard: guard.into(), ..self }
    }
    /// Under the lock `name`, at `token` (spec/SURFACE.md 5.16).
    pub fn under(self, name: &str, token: Version) -> Ask {
        self.guard(G::Lock(name.into(), token))
    }
    pub fn ttl(self, ttl: u64) -> Ask {
        Ask { ttl, ..self }
    }
    pub fn count(self, count: u64) -> Ask {
        Ask { count, ..self }
    }
    /// Ties its row to its stream (spec/SURFACE.md 5.17).
    pub fn tied(self) -> Ask {
        Ask { tie: true, ..self }
    }
    pub fn marked(self) -> Ask {
        Ask { marked: true, ..self }
    }
    /// Ask `number` of its stream, right after `number - 1`.
    pub fn numbered(self, number: u64) -> Ask {
        Ask { number: Some(number), before: number - 1, ..self }
    }
    pub fn before(self, before: u64) -> Ask {
        Ask { before, ..self }
    }
    pub fn stream(self, stream: u64) -> Ask {
        Ask { stream, ..self }
    }
    pub fn floor(self, floor: u64) -> Ask {
        Ask { floor, ..self }
    }
    /// The same ask, sent again as copy `copy`, on that copy's link.
    pub fn copy(&self, copy: u64) -> Ask {
        Ask { copy, token: self.token.map(|t| (link(copy), t.1)), ..self.clone() }
    }
    /// Copy `copy` of ask `number`, sent again.
    pub fn again(self, number: u64, copy: u64) -> Ask {
        Ask { number: Some(number), copy, ..self }
    }
    /// A deriver's marked write, numbered `number` in its reader's stream.
    pub fn derived(self, number: u64) -> Ask {
        Ask { number: Some(number), stream: DERIVER, ..self.marked() }
    }

    /// The row key's steps, as SHAPES 5.1 writes one list.
    pub fn rows(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put_steps(&mut out, &steps(&self.key));
        out
    }

    /// The write's bytes, SHAPES 7.5 fields 14 to 16; none for a bare mark.
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let (rows, path) = (steps(&self.key), steps(&self.path));
        let (ty, value, o) = match &self.what {
            What::Set(value) => (Type::Update, Some(enc(value)), None),
            What::Remove => (Type::Remove, None, None),
            What::Insert(value) => (Type::Insert, Some(enc(value)), None),
            What::At(value) => (Type::Update, Some(enc(value)), None),
            What::Op(o, operand) => (Type::Update, Some(enc(operand)), Some(o)),
            What::Room(Some(rows)) => (Type::Update, Some(enc(rows)), None),
            What::Room(None) => (Type::Remove, None, None),
            What::Call => panic!("a call holds no write"),
            What::Mark(_) => return out,
        };
        let (min, max) = match o {
            Some(O::Bounded(min, max)) => (min.as_ref().map(enc), max.as_ref().map(enc)),
            _ => (None, None),
        };
        let o = o.map(|o| match o {
            O::Add => Op::Add,
            O::Max => Op::Max,
            O::Min => Op::Min,
            O::Merge => Op::Merge,
            O::Touch => Op::Touch,
            O::Now => Op::Now,
            O::Push => Op::Push,
            O::Bounded(..) => Op::Bounded { min: min.as_deref(), max: max.as_deref() },
        });
        let operand = if let G::Equals(operand) = &self.guard { enc(operand) } else { Vec::new() };
        let guard = match &self.guard {
            G::None => Guard::None,
            G::Version(seq) => Guard::Version(v(*seq)),
            G::Absent => Guard::Absent,
            G::Present => Guard::Present,
            G::Equals(_) => Guard::Equals(&operand),
            G::Expired => Guard::Expired,
            G::Lock(name, token) => Guard::Lock(name, *token),
        };
        let value = value.as_deref();
        let at = matches!(self.what, What::At(_)).then_some(Step::Number(0));
        if let What::Room(_) = self.what {
            put_ask_room_write(&mut out, ty, &rows[..1], &path, None, value, guard);
        } else if self.tie {
            put_ask_tied_write(&mut out, self.marked, ty, &rows, &path, at, value, guard, self.ttl, o);
        } else {
            put_ask_more_write(&mut out, self.marked, ty, &rows, &path, at, value, guard, self.ttl, o);
        }
        out
    }
}
