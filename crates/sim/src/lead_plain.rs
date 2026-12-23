//! The plain model: a second, simple program that decides the same things
//! as the path another way, and shares no code with it (the model's page,
//! "The plain model").
//!
//! It has its own decoder, its own encoder and its own value tree. It holds
//! no places, no overlay, no judge's parts and no second layer. Per group it
//! keeps a sorted map of key to (version, there or not), the values as
//! trees, the slot sequences, the stream table and the last writer time,
//! folded from the committed entries in index order, once per index, with a
//! full copy every 32nd index.
//!
//! **How it judges.** For each write the path judges, it builds the judging
//! copy's log end from scratch: its own state at index k, the lower of the
//! highest index any copy has applied and the judging copy's commit index
//! (its nearest full copy at or below k, folded up to k); then the judging
//! copy's own log from k + 1 to its last index; then the records that copy
//! accepted earlier in the same step. Then it applies E4's rules in their
//! plain form.
//!
//! **How it answers.** From its own verdicts, the commit indexes and the
//! leadership events, in the order the world reports them.
//!
//! **Its bytes.** It writes and reads the log in the form its world's path
//! writes ([`Bytes`]): the model's own, with its own encoder and decoder
//! here, or SHAPES's, through its own SHAPES codec,
//! [`crate::lead_plain_shapes`], which shares no code with `wire`. In
//! SHAPES's form it writes a batch's whole head: the group, the copy's
//! term, the offset of the batch's first record, counted from the copy's
//! log, and the CRC.

use crate::lead::{Answer, AnswerOut, Ask, AskBody, Bytes, Change, ChangeKind, EndItem, EntryFacts, Guard, HandIn};
use crate::lead::{HandOutcome, Judged, Key, LogEntry, RecFact, TableItem, Val, Verdict, Version};
use crate::lead_plain_shapes::{self, Body, Head, Numbers, Outcome, Record, Step, Type, Value};
use crate::num::{ix, ix64, len64};
use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

// Answer codes, as SHAPES 11.7 numbers them.
const OK: u8 = 0;
const BAD_KEY: u8 = 3;
const BAD_SHAPE: u8 = 5;
const ABSENT: u8 = 15;
const SPARSE_HOLE: u8 = 17;
const CONFLICT: u8 = 50;
const THREW: u8 = 56;
const UNKNOWN: u8 = 91;
const NO_LEADER: u8 = 140;
const MOVED: u8 = 141;
const RETRY: u8 = 142;
const GAP: u8 = 144;

/// What the stream table keeps for a call's number: a copy of a taken call
/// that comes again is told `skipped`.
const CALL_SAID: Said = Said { code: OK, version: None, current: None, skipped: true };

/// A visitor of rows: the key's bytes, its version, its value's bytes.
pub type Visit<'a> = dyn FnMut(&[u8], Version, &[u8]) + 'a;

/// A full copy every this many indexes.
const EVERY: u64 = 32;

/// The offset of a group's first record (SHAPES 5.3 field 5). Offsets count
/// records from it; 0 names no record.
const FIRST_OFFSET: u64 = 1;

/// A version: (epoch, sequence).
type V = (u32, u64);

fn version(v: V) -> Version {
    Version { epoch: v.0, seq: v.1 }
}

fn plain(v: Version) -> V {
    (v.epoch, v.seq)
}

/// A value as a tree. Object fields keep the order they were written in.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Tree {
    Null,
    Undefined,
    False,
    True,
    Int(i64),
    Text(Vec<u8>),
    Object(Vec<(Vec<u8>, Tree)>),
    /// A `Uint8Array`, in the `bytes` configuration only.
    Bytes(Vec<u8>),
    /// An array, in the `shapes` configuration only (V5-59).
    Array(Vec<Tree>),
}

/// The item a step names in an array, as JavaScript reads an index: a
/// plain run of digits, with no 0 in front but `0` itself.
fn item_index(step: &[u8]) -> Option<u64> {
    let plain = match step {
        [] => false,
        [b'0'] => true,
        [first, ..] => *first != b'0' && step.iter().all(u8::is_ascii_digit),
    };
    if !plain {
        return None;
    }
    core::str::from_utf8(step).ok()?.parse().ok()
}

impl Tree {
    /// The same value by JavaScript's `Object.is`: a primitive equal to a
    /// primitive. Two objects never are, nor two bytes.
    fn same(&self, other: &Tree) -> bool {
        !matches!(self, Tree::Object(_) | Tree::Bytes(_) | Tree::Array(_)) && self == other
    }

    /// Whether a field write at `path` steps below bytes by a name, which
    /// `wire`'s edits refuse (`shape-rule.3`): a step whose parent holds
    /// bytes. The world sends no index or `length` below bytes, whose
    /// spread into keys this model does not hold, so it stops on one.
    fn below_bytes(&self, path: &[Vec<u8>]) -> bool {
        let mut cur = self;
        for step in path {
            match cur {
                Tree::Bytes(_) => {
                    let index = step == b"length" || (!step.is_empty() && step.iter().all(u8::is_ascii_digit));
                    assert!(!index, "plain: the world writes no index or length below bytes");
                    return true;
                }
                Tree::Object(fs) => match fs.iter().find(|(k, _)| k == step) {
                    Some((_, v)) => cur = v,
                    None => return false,
                },
                Tree::Array(items) => match item_index(step).and_then(|i| items.get(ix64(i))) {
                    Some(v) => cur = v,
                    None => return false,
                },
                _ => return false,
            }
        }
        false
    }

    /// What `shape-rule.2` refuses of a field write at `path`, or with
    /// `remove` a field remove, on this value, the row's at the log end
    /// (V5-59; the kernel's design 2.5): the first parent that refuses
    /// decides. A text, a number or null refuses a write, `bad-shape`. An
    /// array takes an index inside it (its item read next) and, for a
    /// write, one at its length (an append, nothing below); any other step
    /// refuses a write, `bad-shape`, and a remove's last step that is an
    /// item of it or its `length` is `sparse-hole`. Absent, `undefined`, a
    /// boolean or bytes end the walk: no refusal of this rule.
    fn shape(&self, path: &[Vec<u8>], remove: bool) -> Option<u8> {
        let mut cur = self;
        for (n, step) in path.iter().enumerate() {
            let last = n + 1 == path.len();
            cur = match cur {
                Tree::Object(fs) => &fs.iter().find(|(k, _)| k == step)?.1,
                Tree::Null | Tree::Int(_) | Tree::Text(_) => return (!remove).then_some(BAD_SHAPE),
                Tree::Array(items) => match item_index(step) {
                    Some(i) if i < len64(items) && remove && last => return Some(SPARSE_HOLE),
                    Some(i) if i < len64(items) => &items[ix64(i)],
                    Some(i) if i == len64(items) && !remove => return None,
                    _ if remove => return (last && step == b"length").then_some(SPARSE_HOLE),
                    _ => return Some(BAD_SHAPE),
                },
                Tree::Undefined | Tree::False | Tree::True | Tree::Bytes(_) => return None,
            };
        }
        None
    }
}

/// A plain reader of the log's bytes. Every read is checked.
struct Reader<'a> {
    bytes: &'a [u8],
    pos: u64,
}

impl Reader<'_> {
    fn byte(&mut self) -> u8 {
        let b = *self.bytes.get(ix64(self.pos)).expect("plain: the bytes end too soon");
        self.pos += 1;
        b
    }

    fn fixed(&mut self, n: u32) -> u64 {
        let mut v = 0u64;
        for k in 0..n {
            v |= u64::from(self.byte()) << (8 * k);
        }
        v
    }

    fn number(&mut self) -> u64 {
        let mut v = 0u64;
        for k in 0..10 {
            let b = self.byte();
            v |= u64::from(b & 0x7f) << (7 * k);
            if b & 0x80 == 0 {
                return v;
            }
        }
        panic!("plain: a varint longer than ten bytes")
    }

    fn string(&mut self) -> Vec<u8> {
        let n = self.number();
        (0..n).map(|_| self.byte()).collect()
    }

    fn list(&mut self) -> Vec<Vec<u8>> {
        let n = self.number();
        (0..n).map(|_| self.string()).collect()
    }

    fn tree(&mut self) -> Tree {
        match self.byte() {
            1 => Tree::Null,
            2 => Tree::Undefined,
            3 => Tree::False,
            4 => Tree::True,
            5 => {
                let z = self.number();
                let half = i64::try_from(z >> 1).expect("an int fits");
                Tree::Int(if z & 1 == 0 { half } else { -half - 1 })
            }
            7 => Tree::Text(self.string()),
            8 => {
                let n = self.number();
                Tree::Object((0..n).map(|_| (self.string(), self.tree())).collect())
            }
            9 => {
                let n = self.number();
                Tree::Array((0..n).map(|_| self.tree()).collect())
            }
            10 => Tree::Bytes(self.string()),
            t => panic!("plain: value tag {t} is not in the model"),
        }
    }
}

/// Writes a number as a varint, its own way.
fn write_number(out: &mut Vec<u8>, v: u64) {
    let mut v = v;
    loop {
        let low = v.to_le_bytes()[0] & 0x7f;
        v >>= 7;
        if v == 0 {
            out.push(low);
            return;
        }
        out.push(low | 0x80);
    }
}

fn write_string(out: &mut Vec<u8>, s: &[u8]) {
    write_number(out, len64(s));
    out.extend(s.iter().copied());
}

fn write_list(out: &mut Vec<u8>, l: &[Vec<u8>]) {
    write_number(out, len64(l));
    for s in l {
        write_string(out, s);
    }
}

fn write_tree(out: &mut Vec<u8>, t: &Tree) {
    match t {
        Tree::Null => out.push(1),
        Tree::Undefined => out.push(2),
        Tree::False => out.push(3),
        Tree::True => out.push(4),
        Tree::Int(i) => {
            out.push(5);
            let z = if *i < 0 { (i.unsigned_abs() - 1) * 2 + 1 } else { i.unsigned_abs() * 2 };
            write_number(out, z);
        }
        Tree::Text(s) => {
            out.push(7);
            write_string(out, s);
        }
        Tree::Bytes(b) => {
            out.push(10);
            write_string(out, b);
        }
        Tree::Array(items) => {
            out.push(9);
            write_number(out, len64(items));
            for v in items {
                write_tree(out, v);
            }
        }
        Tree::Object(fs) => {
            out.push(8);
            write_number(out, len64(fs));
            for (k, v) in fs {
                write_string(out, k);
                write_tree(out, v);
            }
        }
    }
}

/// An ask's value as a tree.
fn tree_of(v: &Val) -> Tree {
    match v {
        Val::Null => Tree::Null,
        Val::Undef => Tree::Undefined,
        Val::Bool(false) => Tree::False,
        Val::Bool(true) => Tree::True,
        Val::Int(i) => Tree::Int(i64::from(*i)),
        Val::Text(s) => Tree::Text(s.clone()),
        Val::Bytes(b) => Tree::Bytes(b.clone()),
        Val::Array(items) => Tree::Array(items.iter().map(tree_of).collect()),
        Val::Obj(fs) => Tree::Object(fs.iter().map(|(k, v)| (k.clone(), tree_of(v))).collect()),
    }
}

/// The value at a path, or `undefined` when a step is missing or goes
/// through something that is neither an object nor an array that holds
/// the item (`data` 5's `leafAt`).
fn read_at<'a>(t: &'a Tree, path: &[Vec<u8>]) -> Option<&'a Tree> {
    let mut cur = t;
    for step in path {
        cur = match cur {
            Tree::Object(fs) => &fs.iter().find(|(k, _)| k == step)?.1,
            Tree::Array(items) => items.get(ix64(item_index(step)?))?,
            _ => return None,
        };
    }
    Some(cur)
}

/// `data` 5's field write: no change when the leaf is already the same
/// value; else an index inside an array sets its item and one at its
/// length appends, the array kept (V5-59); every other parent that is not
/// an object becomes `{}`, and a new field goes last.
fn write_at(t: &mut Tree, path: &[Vec<u8>], value: Tree) {
    let old = read_at(t, path).unwrap_or(&Tree::Undefined);
    if old.same(&value) {
        return;
    }
    put_at(t, path, value);
}

/// Puts `value` at `path` below `cur`, a step at a time: an array keeps
/// an index inside it or at its length, any other parent that is not an
/// object becomes `{}`.
fn put_at(cur: &mut Tree, path: &[Vec<u8>], value: Tree) {
    let Some((step, rest)) = path.split_first() else {
        *cur = value;
        return;
    };
    let kept = match cur {
        Tree::Array(items) => item_index(step).filter(|&i| i <= len64(items)),
        _ => None,
    };
    if let (Some(i), Tree::Array(items)) = (kept, &mut *cur) {
        if i == len64(items) {
            items.push(Tree::Undefined);
        }
        put_at(&mut items[ix64(i)], rest, value);
        return;
    }
    if !matches!(cur, Tree::Object(_)) {
        *cur = Tree::Object(Vec::new());
    }
    let Tree::Object(fs) = cur else { unreachable!("made an object above") };
    let at = match fs.iter().position(|(k, _)| k == step) {
        Some(i) => i,
        None => {
            fs.push((step.clone(), Tree::Undefined));
            fs.len() - 1
        }
    };
    put_at(&mut fs[at].1, rest, value);
}

/// `data` 5's field remove: nothing when a parent is missing or neither
/// an object nor an array that holds the item, when the field is
/// missing, or when it holds `undefined`. An array a remove goes through
/// is kept; its own item, which the judge refuses, is never removed.
fn remove_at(t: &mut Tree, path: &[Vec<u8>]) {
    let Some((last, parents)) = path.split_last() else { return };
    let mut cur = t;
    for step in parents {
        cur = match cur {
            Tree::Object(fs) => {
                let Some(i) = fs.iter().position(|(k, _)| k == step) else { return };
                &mut fs[i].1
            }
            Tree::Array(items) => {
                let Some(i) = item_index(step).filter(|&i| i < len64(items)) else { return };
                &mut items[ix64(i)]
            }
            _ => return,
        };
    }
    let Tree::Object(fs) = cur else { return };
    if let Some(i) = fs.iter().position(|(k, _)| k == last) {
        if fs[i].1 != Tree::Undefined {
            fs.remove(i);
        }
    }
}

/// The slot of a partition: FNV-1a over its bytes, its lowest bit.
fn slot_of_part(part: &[u8]) -> u32 {
    let mut h: u64 = 14_695_981_039_346_656_037;
    for b in part {
        h ^= u64::from(*b);
        h = h.wrapping_mul(1_099_511_628_211);
    }
    u32::from(h % 2 == 1)
}

/// A key as its steps.
fn steps_of(k: &Key) -> Vec<Vec<u8>> {
    let mut s = vec![k.partition.clone()];
    if let Some(r) = &k.row {
        s.push(r.clone());
    }
    s
}

/// A key's steps as SHAPES's text steps.
fn steps_out(key: &[Vec<u8>]) -> Vec<Step> {
    key.iter().map(|s| Step::Text(s.clone())).collect()
}

/// A key's bytes as this model shows a row's key: its own list, or
/// SHAPES's row-key list (5.1 field 2), the bytes a record holds.
fn key_out(key: &[Vec<u8>], bytes: Bytes) -> Vec<u8> {
    let mut k = Vec::new();
    match bytes {
        Bytes::Model => write_list(&mut k, key),
        Bytes::Shapes => lead_plain_shapes::put_steps(&mut k, &steps_out(key)),
    }
    k
}

/// A value's bytes, by this model's encoder or its SHAPES codec. The two
/// agree on every tag the model has; each form is written by its own code.
fn value_out(t: &Tree, bytes: Bytes) -> Vec<u8> {
    let mut v = Vec::new();
    match bytes {
        Bytes::Model => write_tree(&mut v, t),
        Bytes::Shapes => lead_plain_shapes::put_value(&mut v, &shapes_value(t)),
    }
    v
}

fn shapes_value(t: &Tree) -> Value {
    match t {
        Tree::Null => Value::Null,
        Tree::Undefined => Value::Undefined,
        Tree::False => Value::Bool(false),
        Tree::True => Value::Bool(true),
        Tree::Int(i) => Value::Int(i32::try_from(*i).expect("plain: an int past 32 bits has no SHAPES form")),
        Tree::Text(s) => Value::Text(s.clone()),
        Tree::Bytes(b) => Value::Bytes(b.clone()),
        Tree::Array(items) => Value::Array(items.iter().map(shapes_value).collect()),
        Tree::Object(fs) => Value::Object(fs.iter().map(|(k, v)| (k.clone(), shapes_value(v))).collect()),
    }
}

fn tree_from(v: Value) -> Tree {
    match v {
        Value::Null => Tree::Null,
        Value::Undefined => Tree::Undefined,
        Value::Bool(false) => Tree::False,
        Value::Bool(true) => Tree::True,
        Value::Int(i) => Tree::Int(i64::from(i)),
        Value::Text(s) => Tree::Text(s),
        Value::Bytes(b) => Tree::Bytes(b),
        Value::Array(items) => Tree::Array(items.into_iter().map(tree_from).collect()),
        Value::Object(fs) => Tree::Object(fs.into_iter().map(|(k, v)| (k, tree_from(v))).collect()),
        Value::Float(_) => {
            panic!("plain: a SHAPES value kind that is not in the model")
        }
    }
}

/// A SHAPES key's steps, which in the model are all text.
fn texts(steps: Vec<Step>) -> Vec<Vec<u8>> {
    let text = |s| match s {
        Step::Text(t) => t,
        Step::Number(_) => panic!("plain: a number step is not in the model"),
    };
    steps.into_iter().map(text).collect()
}

/// One record, as this model reads and writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Item {
    /// A data change, or a number with no change.
    change: bool,
    remove: bool,
    seq: u64,
    stream: u64,
    number: u64,
    floor: u64,
    key: Vec<Vec<u8>>,
    path: Vec<Vec<u8>>,
    value: Option<Tree>,
    /// For a number with no change: 1 a resend refused (with `code`), 2 a
    /// remove of nothing, 3 a call taken, 4 a call ended (K-b).
    outcome: u8,
    code: u8,
}

/// Reads one entry's data in the form `bytes`: its writer time and its
/// records.
fn read(data: &[u8], bytes: Bytes) -> (u64, Vec<Item>) {
    match bytes {
        Bytes::Model => read_model(data),
        Bytes::Shapes => read_shapes(data),
    }
}

/// Reads one entry's data in the model's form.
fn read_model(data: &[u8]) -> (u64, Vec<Item>) {
    let mut r = Reader { bytes: data, pos: 0 };
    let time = r.fixed(8);
    let count = r.fixed(4);
    let mut items = Vec::new();
    for _ in 0..count {
        let length = r.number();
        let end = r.pos + length;
        let kind = r.byte();
        let seq = r.number();
        let stream = r.fixed(8);
        let number = r.number();
        let floor = r.number();
        let key = r.list();
        let change = (kind >> 2) & 7 == 0;
        assert!(change || (kind >> 2) & 7 == 1, "plain: record kind {} is not in the model", (kind >> 2) & 7);
        let remove = kind & 3 == 2;
        let mut it = Item {
            change,
            remove,
            seq,
            stream,
            number,
            floor,
            key,
            path: Vec::new(),
            value: None,
            outcome: 0,
            code: 0,
        };
        if change {
            it.path = r.list();
            if !remove {
                it.value = Some(r.tree());
            }
        } else {
            it.outcome = r.byte();
            if it.outcome == 1 {
                it.code = r.byte();
            }
        }
        assert_eq!(r.pos, end, "plain: a record's length does not match its fields");
        items.push(it);
    }
    (time, items)
}

/// Writes a batch the way the model's page lays it out.
fn write_batch(time: u64, items: &[Item]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(time.to_le_bytes());
    out.extend(u32::try_from(items.len()).expect("a count").to_le_bytes());
    for it in items {
        let mut body = Vec::new();
        let kind = if it.change { 0 } else { 4 } | if it.remove { 2 } else { 0 };
        body.push(kind);
        write_number(&mut body, it.seq);
        body.extend(it.stream.to_le_bytes());
        write_number(&mut body, it.number);
        write_number(&mut body, it.floor);
        write_list(&mut body, &it.key);
        if it.change {
            write_list(&mut body, &it.path);
            if let Some(v) = &it.value {
                write_tree(&mut body, v);
            }
        } else {
            body.push(it.outcome);
            if it.outcome == 1 {
                body.push(it.code);
            }
        }
        write_number(&mut out, len64(&body));
        out.extend(body);
    }
    out
}

/// Reads one entry's data in SHAPES's form, checked whole: its length, its
/// CRC, its head and each record, strictly. The model writes only what it
/// has, so anything else is a failure of the run.
fn read_shapes(data: &[u8]) -> (u64, Vec<Item>) {
    let (head, records) =
        lead_plain_shapes::read_batch(data).unwrap_or_else(|why| panic!("plain: SHAPES refuses an entry: {why:?}"));
    (head.time, records.into_iter().map(item_from).collect())
}

fn item_from(r: Record) -> Item {
    assert!(r.more.is_empty() && !r.mark && r.tail.is_empty(), "plain: a record field not in the model");
    let n = r.numbers.expect("plain: a record kind not in the model");
    let mut it = Item {
        change: true,
        remove: false,
        seq: r.seq,
        stream: n.stream,
        number: n.number,
        floor: n.floor,
        key: Vec::new(),
        path: Vec::new(),
        value: None,
        outcome: 0,
        code: 0,
    };
    match r.body {
        Body::Change(c) => {
            assert!(c.ty != Type::Insert && c.at.is_none(), "plain: an insert is not in the model");
            it.remove = c.ty == Type::Remove;
            it.key = texts(c.rows);
            it.path = texts(c.path);
            it.value = c.value.map(tree_from);
        }
        Body::Outcome(rows, o) => {
            it.change = false;
            it.key = texts(rows);
            (it.outcome, it.code) = match o {
                Outcome::Refusal(code) => (1, code),
                Outcome::Nothing => (2, 0),
                Outcome::CallTaken => (3, 0),
                Outcome::RoomNothing => panic!("plain: a room write is not in the model"),
            };
        }
        Body::Mark(_) | Body::Expiry(..) | Body::Skipped(_) => panic!("plain: a record kind not in the model"),
    }
    it
}

fn record_of(it: &Item) -> Record {
    let rows = steps_out(&it.key);
    let body = if it.change {
        let ty = if it.remove { Type::Remove } else { Type::Update };
        let value = it.value.as_ref().map(shapes_value);
        Body::Change(lead_plain_shapes::Change { ty, rows, path: steps_out(&it.path), at: None, value })
    } else {
        let o = match it.outcome {
            1 => Outcome::Refusal(it.code),
            2 => Outcome::Nothing,
            3 => Outcome::CallTaken,
            n => panic!("plain: outcome {n}, a K-b call's end, has no SHAPES form"),
        };
        Body::Outcome(rows, o)
    };
    let numbers = Some(Numbers { stream: it.stream, number: it.number, floor: it.floor });
    Record { seq: it.seq, more: Vec::new(), numbers, mark: false, body, tail: Vec::new() }
}

/// The simulator's resource id, as a batch's head names it in SHAPES's
/// form: not all zero, since the zero id with group 0 names no group
/// (SHAPES 10.2 field 1). The plain model's own statement of it; the path
/// writes its own, and the `append` monitor compares the bytes.
const RESOURCE: [u8; 16] = [1; 16];

/// Writes a batch in SHAPES's form (5.3): the head names the group (with
/// the simulator's resource id), the term and the offset of its first
/// record.
fn write_shapes(group: u32, term: u64, base: u64, time: u64, items: &[Item]) -> Vec<u8> {
    let group = u16::try_from(group).expect("a group number fits 16 bits");
    let head = Head { resource: RESOURCE, group, term, base, time };
    let records: Vec<Record> = items.iter().map(record_of).collect();
    lead_plain_shapes::put_batch(&head, &records)
}

/// A key's facts: its version and whether it is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fact {
    version: V,
    here: bool,
}

/// An answer as the stream table keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Said {
    code: u8,
    version: Option<V>,
    current: Option<V>,
    skipped: bool,
}

/// One writer's stream in one slot: the high mark, and each kept answer
/// with the index of the entry that holds it (0: the batch now open).
#[derive(Clone, Debug, Default)]
struct Line {
    mark: u64,
    said: BTreeMap<u64, (Said, u64)>,
}

/// What the judge reads, at one point of the log.
#[derive(Clone, Debug, Default)]
struct Facts {
    rows: BTreeMap<Vec<Vec<u8>>, Fact>,
    seqs: [u64; 2],
    lines: BTreeMap<(u32, u64), Line>,
    time: u64,
    /// How many records are folded in: the next record's offset, less the
    /// first offset.
    records: u64,
}

impl Facts {
    /// Folds one record in. Returns the key's version just before it.
    fn fold(&mut self, it: &Item, index: u64) -> V {
        let s = slot_of_part(&it.key[0]);
        self.records += 1;
        self.seqs[ix(s)] = self.seqs[ix(s)].max(it.seq);
        let before = self.rows.get(&it.key).map_or((0, 0), |f| f.version);
        let said = if it.change {
            Said { code: OK, version: Some((0, it.seq)), current: None, skipped: false }
        } else if it.outcome == 2 {
            Said { code: OK, version: Some(before), current: None, skipped: false }
        } else if it.outcome == 3 || it.outcome == 4 {
            CALL_SAID
        } else {
            let current = if it.code == CONFLICT { Some(before) } else { None };
            Said { code: it.code, version: None, current, skipped: false }
        };
        let line = self.lines.entry((s, it.stream)).or_default();
        line.mark = line.mark.max(it.number);
        line.said.retain(|n, _| *n >= it.floor);
        line.said.insert(it.number, (said, index));
        if it.change {
            let v = (0, it.seq);
            let whole = it.path.is_empty();
            match self.rows.get_mut(&it.key) {
                Some(f) if f.here => {
                    f.version = v;
                    if whole && it.remove {
                        f.here = false;
                    }
                }
                Some(f) => {
                    if whole && !it.remove {
                        *f = Fact { version: v, here: true };
                    }
                }
                None => {
                    if whole && !it.remove {
                        self.rows.insert(it.key.clone(), Fact { version: v, here: true });
                    }
                }
            }
        }
        before
    }

    /// Folds one entry's data in.
    fn fold_entry(&mut self, index: u64, data: &[u8], bytes: Bytes) -> bool {
        if data.is_empty() {
            return false;
        }
        let (time, items) = read(data, bytes);
        self.time = self.time.max(time);
        for it in &items {
            self.fold(it, index);
        }
        !items.is_empty()
    }
}

/// The values of one group's rows, as trees.
type Values = BTreeMap<Vec<Vec<u8>>, Tree>;

/// Folds one committed entry into the facts and the values.
fn fold_both(facts: &mut Facts, values: &mut Values, index: u64, data: &[u8], bytes: Bytes) -> Option<EntryFacts> {
    if data.is_empty() {
        return None;
    }
    let (time, items) = read(data, bytes);
    facts.time = facts.time.max(time);
    let mut recs = Vec::new();
    for it in &items {
        let here = facts.rows.get(&it.key).is_some_and(|f| f.here);
        fold_value(values, here, it);
        let before = facts.fold(it, index);
        recs.push(RecFact {
            slot: slot_of_part(&it.key[0]),
            seq: it.seq,
            stream: it.stream,
            number: it.number,
            before: version(before),
            change: it.change,
        });
    }
    Some(EntryFacts { time, recs })
}

/// Folds one record into the values. `here`: the row was there before.
fn fold_value(values: &mut Values, here: bool, it: &Item) {
    if !it.change {
        return;
    }
    match (it.path.is_empty(), &it.value) {
        (true, Some(v)) => {
            values.insert(it.key.clone(), v.clone());
        }
        (true, None) => {
            if here {
                values.remove(&it.key);
            }
        }
        (false, Some(v)) => {
            if let (true, Some(t)) = (here, values.get_mut(&it.key)) {
                write_at(t, &it.path, v.clone());
            }
        }
        (false, None) => {
            if let (true, Some(t)) = (here, values.get_mut(&it.key)) {
                remove_at(t, &it.path);
            }
        }
    }
}

/// Folds one record into one key's value, `None` when the row is not
/// there: as [`fold_value`] does, for one key.
fn fold_one(t: &mut Option<Tree>, it: &Item) {
    if !it.change {
        return;
    }
    match (it.path.is_empty(), &it.value, t.as_mut()) {
        (true, Some(v), _) => *t = Some(v.clone()),
        (true, None, _) => *t = None,
        (false, Some(v), Some(x)) => write_at(x, &it.path, v.clone()),
        (false, None, Some(x)) => remove_at(x, &it.path),
        (false, _, None) => {}
    }
}

/// What the log end refuses of the field write or remove `c` by its
/// value there: its key's value folded from the plain rows at `k`, then
/// `tail`, then `items`, the records the copy accepted earlier in this
/// step. A field write below bytes by a name is `bad-shape`
/// (`shape-rule.3`); then `shape-rule.2`'s kinds (V5-59), for every field
/// write and remove.
fn shape_at(g: &mut Group, k: u64, tail: &[LogEntry], items: &[Item], c: &Change) -> Option<u8> {
    let remove = matches!(c.kind, ChangeKind::Remove);
    if c.path.is_empty() {
        return None;
    }
    let key = steps_of(&c.key);
    let bytes = g.bytes;
    let mut t = g.state_at(k).1.get(&key).cloned();
    for e in tail.iter().filter(|e| !e.data.is_empty()) {
        read(&e.data, bytes).1.iter().filter(|it| it.key == key).for_each(|it| fold_one(&mut t, it));
    }
    items.iter().filter(|it| it.key == key).for_each(|it| fold_one(&mut t, it));
    let t = t?;
    if !remove && t.below_bytes(&c.path) {
        return Some(BAD_SHAPE);
    }
    t.shape(&c.path, remove)
}

/// The plain model of one group.
#[derive(Clone, Debug, Default)]
struct Group {
    /// The form of the log's bytes.
    bytes: Bytes,
    /// Every committed entry's data, index 1 first.
    log: Vec<Vec<u8>>,
    facts: Facts,
    values: Values,
    /// The state at index 0, 32, 64, ...
    snaps: Vec<(Facts, Values)>,
    /// The judge's facts at the index last asked for, kept so that many
    /// judgements between two commits fold the committed log once. The same
    /// value as a fold from the nearest full copy.
    at_k: Option<(u64, Facts)>,
    /// The same, for the `current` monitor's lookups.
    at_v: Option<(u64, Facts)>,
    /// The rows and values at the index the stand-in's reads last asked for.
    at_r: Option<(u64, Facts, Values)>,
}

impl Group {
    fn applied(&self) -> u64 {
        len64(&self.log)
    }

    /// The judge's facts at index `i`, kept for the next judgement.
    fn facts_at_kept(&mut self, i: u64) -> &Facts {
        if self.at_k.as_ref().is_none_or(|(k, _)| *k != i) {
            self.at_k = Some((i, self.facts_at(i)));
        }
        &self.at_k.as_ref().expect("just set").1
    }

    /// The rows and their values at index `i`, kept for the next read.
    fn state_at(&mut self, i: u64) -> (&Facts, &Values) {
        if self.at_r.as_ref().is_none_or(|(k, _, _)| *k != i) {
            assert!(i <= self.applied(), "plain: rows at {i} past {}", self.applied());
            let n = i / EVERY;
            let (mut f, mut v) = self.snaps[ix64(n)].clone();
            for idx in n * EVERY + 1..=i {
                fold_both(&mut f, &mut v, idx, &self.log[ix64(idx - 1)], self.bytes);
            }
            self.at_r = Some((i, f, v));
        }
        let (_, f, v) = self.at_r.as_ref().expect("just set");
        (f, v)
    }

    /// The judge's facts at index `i`: the nearest full copy at or below,
    /// folded up to `i`.
    fn facts_at(&self, i: u64) -> Facts {
        assert!(i <= self.applied(), "plain: facts at {i} past {}", self.applied());
        let n = i / EVERY;
        let mut f = self.snaps[ix64(n)].0.clone();
        for idx in n * EVERY + 1..=i {
            f.fold_entry(idx, &self.log[ix64(idx - 1)], self.bytes);
        }
        f
    }
}

/// Where a waiting answer rests: the batch this step is filling, the batch
/// sealed and not yet appended, or a log entry. Entry 0 rests on nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rest {
    Batch,
    Sealed,
    Entry(u64),
}

/// What an owed answer answers: a plain write's ask, or a call (a copy of
/// it, or a write its handler handed in).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum For {
    Write,
    Call,
}

/// A copy's log end, kept between judgements while what it is built from
/// stays the same.
#[derive(Clone, Debug)]
struct End {
    /// (k, the last index of the copy's log, that entry's term). By Raft's
    /// log matching these name the whole log.
    inputs: (u64, u64, u64),
    facts: Facts,
    /// The newest entry past k that holds a record; 0 if none.
    last: u64,
    /// How many of this step's records are folded in.
    folded: u32,
    /// `last` is the batch sealed and not yet appended.
    sealed: bool,
}

impl End {
    /// What an answer made at entry `i` rests on.
    fn rest(&self, i: u64) -> Rest {
        if self.sealed && i == self.last {
            Rest::Sealed
        } else {
            Rest::Entry(i)
        }
    }
}

/// One call the copy took in this term: the answer it owes, what its run's
/// records rest on, and how its handler ended.
#[derive(Clone, Debug)]
struct Run {
    reply: AnswerOut,
    rests: Vec<Rest>,
    ended: Option<(u8, Option<Val>)>,
    /// The call's stream, number, number before and floor, its key, and the
    /// group and partition it is on.
    stream: u64,
    number: u64,
    before: u64,
    floor: u64,
    key: Vec<Vec<u8>>,
    on: (u32, Vec<u8>),
    /// K-b: a later ask taken past its number ended it.
    cancelled: bool,
    /// Its number is in the log: a take record, or K-b's end record.
    counted: bool,
}

/// K-b: an ask of `stream` in slot `s`, taken with number before `before`
/// and number `number`, ends every live run of the stream in that slot
/// whose number lies between the two.
fn cancel_runs(runs: &mut BTreeMap<(u64, u64), Run>, stream: u64, s: u32, before: u64, number: u64) {
    for r in runs.values_mut() {
        let between = before < r.number && r.number < number;
        if r.stream == stream && slot_of_part(&r.on.1) == s && r.ended.is_none() && !r.cancelled && between {
            r.cancelled = true;
        }
    }
}

/// What the plain model expects of one copy that leads.
#[derive(Clone, Debug, Default)]
struct Mine {
    /// The log end built for the last judgement, kept while its inputs
    /// stay the same.
    end: Option<End>,
    /// The records this copy accepted in this step.
    items: Vec<Item>,
    /// The answers it owes, what each rests on, and what each answers.
    waits: Vec<(Rest, For, AnswerOut)>,
    /// The last writer time at its log end.
    time: u64,
    /// The calls it took in this term, by (session, link ask).
    runs: BTreeMap<(u64, u64), Run>,
    /// A batch is sealed and not yet appended or dropped.
    sealed: bool,
}

impl Mine {
    /// What rests on `from` now rests on `to`.
    fn moves(&mut self, from: Rest, to: Rest) {
        let runs = self.runs.values_mut().flat_map(|r| &mut r.rests);
        for r in self.waits.iter_mut().map(|(r, _, _)| r).chain(runs).filter(|r| **r == from) {
            *r = to;
        }
    }
}

/// E4's checks on a write past its stream, in plain form.
#[derive(Clone, Copy, Debug)]
enum Plan {
    Refuse(u8, Option<V>),
    Nothing,
    Change,
}

fn plan(fact: Fact, c: &Change, shape: Option<u8>) -> Plan {
    let whole = c.path.is_empty();
    let remove = matches!(c.kind, ChangeKind::Remove);
    // A step `__proto__`, from the path alone: `bad-key` (`shape-rule.2`,
    // V5-59), before the row is read.
    if c.path.iter().any(|s| s.as_slice() == b"__proto__") {
        return Plan::Refuse(BAD_KEY, None);
    }
    // On a row there, read at the log end: a field write below bytes by a
    // name, `bad-shape` (`shape-rule.3`, V5-50); then `shape-rule.2`'s
    // kinds, `bad-shape` or `sparse-hole` (V5-59). Before `absent-row`.
    if let (Some(code), true) = (shape, fact.here) {
        return Plan::Refuse(code, None);
    }
    if !whole && !remove && !fact.here {
        return Plan::Refuse(ABSENT, None);
    }
    if let Guard::Version(g) = c.guard {
        if plain(g) != fact.version {
            return Plan::Refuse(CONFLICT, Some(fact.version));
        }
    }
    if remove && !fact.here {
        return Plan::Nothing;
    }
    Plan::Change
}

/// The record a write puts in the log, by its plan.
fn item_of(c: &Change, key: Vec<Vec<u8>>, p: Plan, seq: u64, (stream, number, floor): (u64, u64, u64)) -> Item {
    let mut it = Item {
        change: true,
        remove: matches!(c.kind, ChangeKind::Remove),
        seq,
        stream,
        number,
        floor,
        key,
        path: Vec::new(),
        value: None,
        outcome: 0,
        code: 0,
    };
    match p {
        Plan::Refuse(code, _) => {
            it.change = false;
            it.remove = false;
            it.outcome = 1;
            it.code = code;
        }
        Plan::Nothing => {
            it.change = false;
            it.remove = false;
            it.outcome = 2;
        }
        Plan::Change => {
            it.path.clone_from(&c.path);
            if let ChangeKind::Set(v) = &c.kind {
                it.value = Some(tree_of(v));
            }
        }
    }
    it
}

/// Folds the step's records not yet folded into a copy's kept log end.
fn fold_items(m: &mut Mine) {
    let end = m.end.as_mut().expect("a log end is built");
    for it in &m.items[ix(end.folded)..] {
        end.facts.fold(it, 0);
    }
    end.folded = u32::try_from(m.items.len()).expect("a count");
    m.time = end.facts.time;
}

/// The plain model of every group.
#[derive(Clone, Debug)]
pub struct Plain {
    /// The form of the log's bytes, the same as the path's.
    bytes: Bytes,
    groups: Vec<Group>,
    mine: BTreeMap<(u32, u32), Mine>,
    /// The stream option refuses `retry` behind a writer's live call
    /// (K-a-gap, `stream-numbers.16`).
    retry: bool,
    /// The stream option counts a call's number at its end (K-b-gap).
    at_end: bool,
    /// The first form (planted mistake s09): an ask made inside a running
    /// call's own handler does not wait for that run.
    first: bool,
    /// The table dial (`Config::call_table`): a copy of a call that runs
    /// here waits for the run's answer. Off, it is asked again like any
    /// other.
    table: bool,
}

fn reply(ask: &Ask, s: Said) -> AnswerOut {
    AnswerOut {
        to: ask.reply,
        answer: Answer {
            origin: ask.origin,
            session: ask.session,
            link_ask: ask.link_ask,
            copy: ask.copy,
            code: s.code,
            version: s.version.map(version),
            current: s.current.map(version),
            skipped: s.skipped,
            leader: None,
            result: None,
        },
    }
}

fn unknown(o: &AnswerOut) -> AnswerOut {
    let mut u = o.clone();
    u.answer.code = UNKNOWN;
    u.answer.version = None;
    u.answer.current = None;
    u.answer.skipped = false;
    u.answer.result = None;
    u
}

impl Plain {
    /// The plain model of `groups` groups whose logs hold `bytes`.
    #[must_use]
    pub fn new(groups: u32, bytes: Bytes) -> Plain {
        let mut gs = Vec::new();
        for _ in 0..groups {
            let mut g = Group { bytes, ..Group::default() };
            g.snaps.push((Facts::default(), Values::new()));
            gs.push(g);
        }
        Plain { bytes, groups: gs, mine: BTreeMap::new(), retry: false, at_end: false, first: false, table: true }
    }

    /// The stream option's kernel side (K-a-gap): a later ask of a writer to
    /// a partition while that writer's call to it runs is refused `retry`
    /// (`stream-numbers.16`).
    pub fn retry_behind_calls(&mut self, on: bool) {
        self.retry = on;
    }

    /// The stream option's kernel side counts a call's number at its end
    /// (K-b-gap): no take record, an end record when the run ends.
    pub fn count_at_end(&mut self, on: bool) {
        self.at_end = on;
    }

    /// The first form of the wait (planted mistake s09): an ask made inside
    /// a running call's own handler passes that run's `retry`.
    pub fn first_form(&mut self, on: bool) {
        self.first = on;
    }

    /// The table dial (`Config::call_table`), on in a new model. Off, the
    /// judge's first check is skipped and nothing else changes: a copy of a
    /// call that runs here is asked again, so it gets the take record's
    /// `skipped` once that record has committed. A kernel run sets it off,
    /// since the kernel builds no table in slice 1.
    pub fn call_table(&mut self, on: bool) {
        self.table = on;
    }

    /// The index the fold of a group has reached.
    #[must_use]
    pub fn applied(&self, group: u32) -> u64 {
        self.groups[ix(group)].applied()
    }

    /// Where a judgement's log end starts from: the lower of the highest
    /// index any copy applied and the judging copy's commit index.
    #[must_use]
    pub fn base(&self, group: u32, commit: u64) -> u64 {
        self.applied(group).min(commit)
    }

    /// Folds one committed entry. Each index is folded once, in order. An
    /// entry with no records gives nothing.
    pub fn apply(&mut self, group: u32, index: u64, data: &[u8]) -> Option<EntryFacts> {
        let g = &mut self.groups[ix(group)];
        assert_eq!(index, g.applied() + 1, "plain: group {group} folds index {index} after {}", g.applied());
        g.log.push(data.to_vec());
        let facts = fold_both(&mut g.facts, &mut g.values, index, data, g.bytes);
        if index.is_multiple_of(EVERY) {
            g.snaps.push((g.facts.clone(), g.values.clone()));
        }
        facts
    }

    fn visit_rows(facts: &Facts, values: &Values, bytes: Bytes, f: &mut Visit<'_>) {
        for (key, fact) in &facts.rows {
            if !fact.here {
                continue;
            }
            let v = value_out(values.get(key).expect("plain: a row there has a value"), bytes);
            f(&key_out(key, bytes), version(fact.version), &v);
        }
    }

    /// Each row there now, by key: the key's bytes, its version, its value's
    /// bytes, all made by this model's own encoder.
    pub fn rows(&self, group: u32, f: &mut Visit<'_>) {
        let g = &self.groups[ix(group)];
        Plain::visit_rows(&g.facts, &g.values, g.bytes, f);
    }

    /// The rows as they were at index `i`: now, or a 32nd index.
    pub fn rows_at(&self, group: u32, i: u64, f: &mut Visit<'_>) {
        let g = &self.groups[ix(group)];
        if i == g.applied() {
            return Plain::visit_rows(&g.facts, &g.values, g.bytes, f);
        }
        assert!(i.is_multiple_of(EVERY), "plain: no full copy at {i}");
        let (facts, values) = &g.snaps[ix64(i / EVERY)];
        Plain::visit_rows(facts, values, g.bytes, f);
    }

    /// The slot sequences, the stream table and the writer time now.
    pub fn table(&self, group: u32, f: &mut dyn FnMut(TableItem)) {
        let facts = &self.groups[ix(group)].facts;
        for (s, seq) in facts.seqs.iter().enumerate() {
            f(TableItem::Seq { slot: u32::from(s == 1), seq: *seq });
        }
        for ((slot, stream), line) in &facts.lines {
            f(TableItem::Mark { slot: *slot, stream: *stream, mark: line.mark });
            for (n, (s, index)) in &line.said {
                f(TableItem::Kept {
                    slot: *slot,
                    stream: *stream,
                    number: *n,
                    code: s.code,
                    version: s.version.map(version),
                    current: s.current.map(version),
                    index: *index,
                });
            }
        }
        f(TableItem::Time(facts.time));
    }

    /// A copy's log end, from its applied index `a` and its log past it:
    /// each written key's version and presence (and whether it had no row
    /// at `a`), the sequences, the marks and the time.
    pub fn end_view(&self, group: u32, a: u64, tail: &[LogEntry], f: &mut dyn FnMut(EndItem)) {
        let had = self.groups[ix(group)].facts_at(a);
        let mut facts = had.clone();
        for e in tail {
            facts.fold_entry(e.index, &e.data, self.bytes);
        }
        self.visit_end(&facts, &had, f);
    }

    /// The log end copy `server` of `group` judges its next ask on, as
    /// [`Plain::end_view`] gives one: the records it accepted since its last
    /// batch are in it, their answers at index 0. `tail` and `commit` are
    /// [`Plain::judge`]'s.
    pub fn log_end(&mut self, group: u32, server: u32, tail: &[LogEntry], commit: u64, f: &mut dyn FnMut(EndItem)) {
        self.prepare(group, server, tail, commit);
        let end = self.mine[&(server, group)].end.as_ref().expect("prepared");
        self.visit_end(&end.facts, &self.groups[ix(group)].facts, f);
    }

    /// A key's version at the log end copy `server` of `group` judges its
    /// next ask on, and as applied: none where the key has none. `tail` and
    /// `commit` are [`Plain::judge`]'s.
    pub fn versions(
        &mut self,
        group: u32,
        server: u32,
        key: &Key,
        tail: &[LogEntry],
        commit: u64,
    ) -> (Option<Version>, Option<Version>) {
        self.prepare(group, server, tail, commit);
        let key = steps_of(key);
        let of = |f: &Facts| f.rows.get(&key).map(|r| version(r.version));
        let end = self.mine[&(server, group)].end.as_ref().expect("prepared");
        (of(&end.facts), of(&self.groups[ix(group)].facts))
    }

    /// A log end's facts; a key `had` has no row fact of is marked `overlay`.
    fn visit_end(&self, facts: &Facts, had: &Facts, f: &mut dyn FnMut(EndItem)) {
        for (key, fact) in &facts.rows {
            f(EndItem::Row {
                key: key_out(key, self.bytes),
                version: version(fact.version),
                here: fact.here,
                overlay: !had.rows.contains_key(key),
            });
        }
        for (s, seq) in facts.seqs.iter().enumerate() {
            f(EndItem::Seq { slot: u32::from(s == 1), seq: *seq });
        }
        for ((slot, stream), line) in &facts.lines {
            f(EndItem::Mark { slot: *slot, stream: *stream, mark: line.mark });
            for (n, (s, index)) in &line.said {
                f(EndItem::Kept {
                    slot: *slot,
                    stream: *stream,
                    number: *n,
                    code: s.code,
                    version: s.version.map(version),
                    current: s.current.map(version),
                    index: *index,
                });
            }
        }
        f(EndItem::Time(facts.time));
    }

    /// A key's committed version after every entry below `index` and the
    /// first `records` records of entry `index`.
    pub fn version_at(&mut self, group: u32, key: &Key, index: u64, records: u32) -> Version {
        let g = &mut self.groups[ix(group)];
        if g.at_v.as_ref().is_none_or(|(i, _)| *i != index - 1) {
            g.at_v = Some((index - 1, g.facts_at(index - 1)));
        }
        let mut facts = g.at_v.as_ref().expect("just set").1.clone();
        if records > 0 {
            let (_, items) = read(&g.log[ix64(index - 1)], g.bytes);
            for it in items.iter().take(ix(records)) {
                facts.fold(it, index);
            }
        }
        version(facts.rows.get(&steps_of(key)).map_or((0, 0), |f| f.version))
    }

    /// Builds the log end of copy `server` of `group` for a judgement, or
    /// keeps the one built while its inputs stay the same: its state at k,
    /// then `tail` (that copy's log from `base(group, commit) + 1` to its
    /// last index), then the records it accepted earlier in this step.
    fn prepare(&mut self, group: u32, server: u32, tail: &[LogEntry], commit: u64) {
        let k = self.base(group, commit);
        let inputs = (k, tail.last().map_or(k, |e| e.index), tail.last().map_or(0, |e| e.term));
        let Plain { groups, mine, bytes, .. } = self;
        let m = mine.entry((server, group)).or_default();
        if m.end.as_ref().is_none_or(|e| e.inputs != inputs) {
            let mut facts = groups[ix(group)].facts_at_kept(k).clone();
            let mut last = 0;
            for e in tail {
                assert!(e.index > k, "plain: the copy's log starts at {} past {k}", e.index);
                if facts.fold_entry(e.index, &e.data, *bytes) {
                    last = e.index;
                }
            }
            m.end = Some(End { inputs, facts, last, folded: 0, sealed: m.sealed });
        }
        fold_items(m);
    }

    /// Judges one ask as the copy `server` of `group` would, from its log:
    /// `tail` is that copy's log from `base(group, commit) + 1` to its last
    /// index, and past it the batch sealed and not yet appended, if there is
    /// one. Returns the judgement and the answers that go at once.
    pub fn judge(
        &mut self,
        group: u32,
        server: u32,
        ask: &Ask,
        tail: &[LogEntry],
        commit: u64,
    ) -> (Judged, Vec<AnswerOut>) {
        self.prepare(group, server, tail, commit);
        let shape = match &ask.body {
            AskBody::Write(c) => {
                let k = self.base(group, commit);
                let items = self.mine.get(&(server, group)).map_or(&[][..], |m| &m.items[..]);
                shape_at(&mut self.groups[ix(group)], k, tail, items, c)
            }
            AskBody::Call(_) => None,
        };
        let (retry, at_end, first, table) = (self.retry, self.at_end, self.first, self.table);
        let m = self.mine.get_mut(&(server, group)).expect("prepared");
        let Mine { end, items, waits, runs, .. } = m;
        let end = end.as_ref().expect("prepared");
        let facts = &end.facts;
        // A refusal outside the log rests on the log end it was judged on.
        let rest = if items.is_empty() { end.rest(end.last) } else { Rest::Batch };
        let mut now = Vec::new();
        // An answer goes now if what it rests on has committed.
        let what = if matches!(ask.body, AskBody::Call(_)) { For::Call } else { For::Write };
        let mut owe = |rest: Rest, o: AnswerOut| match rest {
            Rest::Entry(i) if i <= commit => now.push(o),
            _ => waits.push((rest, what, o)),
        };
        let k = match &ask.body {
            AskBody::Write(c) => &c.key,
            AskBody::Call(c) => c.path.as_ref().expect("plain: a root call is judged by no kernel"),
        };
        let key = steps_of(k);
        let s = slot_of_part(&k.partition);
        let line = facts.lines.get(&(s, ask.stream));
        let mark = line.map_or(0, |l| l.mark);
        // Another copy of a call that runs here, not ended or cancelled: it
        // waits for the run's answer, which goes to the newest copy. With
        // the table dial off this check is skipped.
        let live = if table { runs.get_mut(&(ask.session, ask.link_ask)) } else { None };
        if let (AskBody::Call(_), Some(r)) = (&ask.body, live) {
            if r.ended.is_none() && !r.cancelled && r.number == ask.number {
                if ask.copy > r.reply.answer.copy {
                    r.reply = reply(ask, CALL_SAID);
                }
                return (Judged { verdict: Verdict::Waits, stamped: None, mark }, now);
            }
        }
        // Asked again: answered from what the log says, never judged again.
        if ask.number <= mark {
            match line.and_then(|l| l.said.get(&ask.number)) {
                Some((said, 0)) => owe(Rest::Batch, reply(ask, *said)),
                Some((said, index)) => owe(end.rest(*index), reply(ask, *said)),
                None => owe(rest, reply(ask, Said { code: OK, version: None, current: None, skipped: true })),
            }
            return (Judged { verdict: Verdict::Repeat, stamped: None, mark }, now);
        }
        // A number before that the log does not hold yet.
        if ask.before > mark {
            let gap = reply(ask, Said { code: GAP, version: None, current: None, skipped: false });
            return (Judged { verdict: Verdict::Gap, stamped: None, mark }, vec![gap]);
        }
        // K-a-gap: the writer's own call to this partition still runs here
        // (in the first form, unless the ask was made inside that call), so
        // the ask is refused `retry` and the writer sends it again
        // (`stream-numbers.16`).
        let on = (k.group, k.partition.clone());
        let waits = |id: &(u64, u64), r: &Run| {
            r.ended.is_none()
                && !r.cancelled
                && r.stream == ask.stream
                && r.on == on
                && !(first && ask.inside == Some(*id))
        };
        if retry && runs.iter().any(|(id, r)| waits(id, r)) {
            let b = reply(ask, Said { code: RETRY, version: None, current: None, skipped: false });
            return (Judged { verdict: Verdict::Retry, stamped: None, mark }, vec![b]);
        }
        let seq = facts.seqs[ix(s)] + 1;
        let num = (ask.stream, ask.number, ask.floor);
        let c = match &ask.body {
            AskBody::Write(c) => c,
            AskBody::Call(_) => {
                let run = Run {
                    reply: reply(ask, CALL_SAID),
                    rests: Vec::new(),
                    ended: None,
                    stream: ask.stream,
                    number: ask.number,
                    before: ask.before,
                    floor: ask.floor,
                    key: key.clone(),
                    on,
                    cancelled: false,
                    counted: !at_end,
                };
                if at_end {
                    // K-b-gap: the call runs; nothing is logged and the mark
                    // stays, so its number counts only at its end. It ends
                    // the runs it passes, as any ask taken does.
                    cancel_runs(runs, ask.stream, s, ask.before, ask.number);
                    runs.insert((ask.session, ask.link_ask), run);
                    return (Judged { verdict: Verdict::Call, stamped: None, mark }, now);
                }
                // A call: its number goes in a record with no change, and it
                // runs; its answer waits for the run.
                let it = Item {
                    change: false,
                    remove: false,
                    seq,
                    stream: ask.stream,
                    number: ask.number,
                    floor: ask.floor,
                    key,
                    path: Vec::new(),
                    value: None,
                    outcome: 3,
                    code: 0,
                };
                items.push(it);
                runs.insert((ask.session, ask.link_ask), Run { rests: vec![Rest::Batch], ..run });
                return (Judged { verdict: Verdict::Call, stamped: Some(version((0, seq))), mark: ask.number }, now);
            }
        };
        let fact = facts.rows.get(&key).copied().unwrap_or(Fact { version: (0, 0), here: false });
        let p = plan(fact, c, shape);
        let (verdict, said) = match p {
            Plan::Refuse(code, current) => {
                let verdict =
                    if code == CONFLICT { Verdict::Conflict(version(fact.version)) } else { Verdict::Refused(code) };
                let said = Said { code, version: None, current, skipped: false };
                if ask.copy == 0 {
                    // A first send's refusal stays out of the log.
                    owe(rest, reply(ask, said));
                    return (Judged { verdict, stamped: None, mark }, now);
                }
                (verdict, said)
            }
            Plan::Nothing => (
                Verdict::Nothing(version(fact.version)),
                Said { code: OK, version: Some(fact.version), current: None, skipped: false },
            ),
            Plan::Change => (
                Verdict::Taken(version((0, seq))),
                Said { code: OK, version: Some((0, seq)), current: None, skipped: false },
            ),
        };
        owe(Rest::Batch, reply(ask, said));
        items.push(item_of(c, key, p, seq, num));
        if at_end {
            cancel_runs(runs, ask.stream, s, ask.before, ask.number);
        }
        (Judged { verdict, stamped: Some(version((0, seq))), mark: ask.number }, now)
    }

    /// E3, as the plain model reads it: the hand-in `h` at copy `server` of
    /// `group`, which leads now or not. Its writes are judged with only the
    /// guard each carries, in the slot leader's own stream, numbered by the
    /// slot sequence; a call not taken in this term drops them.
    pub fn hand_in(
        &mut self,
        group: u32,
        server: u32,
        leads: bool,
        h: &HandIn,
        tail: &[LogEntry],
        commit: u64,
    ) -> (Vec<Judged>, Vec<AnswerOut>) {
        let to_hand = |link: u64, s: Said| AnswerOut {
            to: server,
            answer: Answer {
                origin: server,
                session: h.session,
                link_ask: link,
                copy: 0,
                code: s.code,
                version: s.version.map(version),
                current: s.current.map(version),
                skipped: s.skipped,
                leader: None,
                result: None,
            },
        };
        let mut js = Vec::new();
        let mut now = Vec::new();
        let live = |m: &Mine| m.runs.get(&h.call).is_some_and(|r| !r.cancelled);
        let known = leads && self.mine.get(&(server, group)).is_some_and(live);
        if !known {
            for (link, _) in &h.changes {
                let u = Said { code: UNKNOWN, version: None, current: None, skipped: false };
                now.push(to_hand(*link, u));
                js.push(Judged { verdict: Verdict::Dropped, stamped: None, mark: 0 });
            }
            return (js, now);
        }
        self.prepare(group, server, tail, commit);
        let k = self.base(group, commit);
        let Plain { groups, mine, at_end, .. } = self;
        let at_end = *at_end;
        let m = mine.get_mut(&(server, group)).expect("prepared");
        for (link, c) in &h.changes {
            let end = m.end.as_ref().expect("prepared");
            let facts = &end.facts;
            let rest = if m.items.is_empty() { end.rest(end.last) } else { Rest::Batch };
            let key = steps_of(&c.key);
            let s = slot_of_part(&c.key.partition);
            let own = facts.lines.get(&(s, 0)).map_or(0, |l| l.mark);
            let fact = facts.rows.get(&key).copied().unwrap_or(Fact { version: (0, 0), here: false });
            let seq = facts.seqs[ix(s)] + 1;
            let shape = shape_at(&mut groups[ix(group)], k, tail, &m.items, c);
            let p = plan(fact, c, shape);
            let (verdict, said) = match p {
                Plan::Refuse(code, current) => {
                    let verdict = if code == CONFLICT {
                        Verdict::Conflict(version(fact.version))
                    } else {
                        Verdict::Refused(code)
                    };
                    // A hand-in is never sent again: its refusal stays out of
                    // the log.
                    let o = to_hand(*link, Said { code, version: None, current, skipped: false });
                    match rest {
                        Rest::Entry(i) if i <= commit => now.push(o),
                        _ => m.waits.push((rest, For::Call, o)),
                    }
                    js.push(Judged { verdict, stamped: None, mark: own });
                    continue;
                }
                Plan::Nothing => (
                    Verdict::Nothing(version(fact.version)),
                    Said { code: OK, version: Some(fact.version), current: None, skipped: false },
                ),
                Plan::Change => (
                    Verdict::Taken(version((0, seq))),
                    Said { code: OK, version: Some((0, seq)), current: None, skipped: false },
                ),
            };
            m.waits.push((Rest::Batch, For::Call, to_hand(*link, said)));
            m.items.push(item_of(c, key, p, seq, (0, seq, seq)));
            fold_items(m);
            m.runs.get_mut(&h.call).expect("known").rests.push(Rest::Batch);
            js.push(Judged { verdict, stamped: Some(version((0, seq))), mark: seq });
        }
        let end = match &h.outcome {
            HandOutcome::Goes => None,
            HandOutcome::Ends(v) => Some((OK, Some(v.clone()))),
            HandOutcome::Threw => Some((THREW, None)),
        };
        if let Some(e) = end {
            // K-b-gap: the run's end logs its call's number, if the take rule
            // lets it in at the log end.
            if at_end {
                let r = m.runs.get(&h.call).expect("known");
                let s = slot_of_part(&r.on.1);
                let facts = &m.end.as_ref().expect("prepared").facts;
                let mark = facts.lines.get(&(s, r.stream)).map_or(0, |l| l.mark);
                if r.before <= mark && mark < r.number {
                    let seq = facts.seqs[ix(s)] + 1;
                    let it = Item {
                        change: false,
                        remove: false,
                        seq,
                        stream: r.stream,
                        number: r.number,
                        floor: r.floor,
                        key: r.key.clone(),
                        path: Vec::new(),
                        value: None,
                        outcome: 4,
                        code: 0,
                    };
                    let number = r.number;
                    m.items.push(it);
                    fold_items(m);
                    let r = m.runs.get_mut(&h.call).expect("known");
                    r.rests.push(Rest::Batch);
                    r.counted = true;
                    js.push(Judged { verdict: Verdict::Ended, stamped: Some(version((0, seq))), mark: number });
                }
            }
            m.runs.get_mut(&h.call).expect("known").ended = Some(e);
            now.extend(Plain::runs_due(m, commit));
        }
        (js, now)
    }

    /// The calls whose handler ended and whose records all rest on entries
    /// at or below `commit`: their answers, which leave.
    fn runs_due(m: &mut Mine, commit: u64) -> Vec<AnswerOut> {
        let due: Vec<(u64, u64)> = m
            .runs
            .iter()
            .filter(|(_, r)| {
                r.ended.is_some()
                    && !r.cancelled
                    && r.counted
                    && r.rests.iter().all(|x| matches!(x, Rest::Entry(i) if *i <= commit))
            })
            .map(|(id, _)| *id)
            .collect();
        let mut out = Vec::new();
        for id in due {
            let r = m.runs.remove(&id).expect("found above");
            let (code, result) = r.ended.expect("ended");
            let mut o = r.reply;
            o.answer.code = code;
            o.answer.skipped = false;
            o.answer.result = result;
            out.push(o);
        }
        out
    }

    /// The batch the copy should propose now, stamped at the larger of its
    /// clock and its log end's last time, or none. In SHAPES's form its head
    /// carries `term`, the term the copy leads in, and its first record's
    /// offset: the first offset, plus the records in the copy's log.
    pub fn batch(&mut self, group: u32, server: u32, term: u64, clock: u64) -> Option<Vec<u8>> {
        let bytes = self.bytes;
        let mine = self.mine.entry((server, group)).or_default();
        if mine.items.is_empty() {
            return None;
        }
        mine.time = mine.time.max(clock);
        let b = match bytes {
            Bytes::Model => write_batch(mine.time, &mine.items),
            Bytes::Shapes => {
                // The log end the records were judged on holds the copy's
                // whole log, and this batch's records folded so far.
                let end = mine.end.as_ref().expect("plain: a record was judged on a log end");
                let base = FIRST_OFFSET + end.facts.records - u64::from(end.folded);
                write_shapes(group, term, base, mine.time, &mine.items)
            }
        };
        mine.items.clear();
        mine.end = None;
        mine.moves(Rest::Batch, Rest::Sealed);
        mine.sealed = true;
        Some(b)
    }

    /// The batch is in the copy's log at `index`.
    pub fn appended(&mut self, group: u32, server: u32, index: u64) {
        let mine = self.mine.entry((server, group)).or_default();
        mine.moves(Rest::Sealed, Rest::Entry(index));
        mine.sealed = false;
        if let Some(end) = &mut mine.end {
            end.sealed = false;
        }
    }

    /// Raft dropped the batch sealed, while a transfer to `target` ran if
    /// Raft names one: what rests on it, or on a record judged after it, is
    /// answered now. A plain write is
    /// refused `moved` naming the target, or `no-leader` naming none when
    /// there is none; a call, and a write its handler handed in, is
    /// `unknown`; the calls it held a record of leave the table, told
    /// `unknown`. What rests on an entry already in the log waits on.
    pub fn dropped(&mut self, group: u32, server: u32, target: Option<u32>) -> Vec<AnswerOut> {
        let mine = self.mine.entry((server, group)).or_default();
        mine.items.clear();
        mine.end = None;
        mine.sealed = false;
        mine.moves(Rest::Batch, Rest::Sealed);
        let (gone, kept): (Vec<_>, Vec<_>) = mine.waits.drain(..).partition(|(r, _, _)| *r == Rest::Sealed);
        mine.waits = kept;
        let refuse = |o: &AnswerOut| {
            let mut r = unknown(o);
            r.answer.code = match target {
                Some(_) => MOVED,
                None => NO_LEADER,
            };
            r.answer.leader = target;
            r
        };
        let mut out: Vec<AnswerOut> = gone
            .iter()
            .map(|(_, what, o)| match what {
                For::Write => refuse(o),
                For::Call => unknown(o),
            })
            .collect();
        let dead: Vec<(u64, u64)> =
            mine.runs.iter().filter(|(_, r)| r.rests.contains(&Rest::Sealed)).map(|(id, _)| *id).collect();
        for id in dead {
            let r = mine.runs.remove(&id).expect("found above");
            out.push(unknown(&r.reply));
        }
        out
    }

    /// The copy's commit index is `c`: what rests at or below it goes.
    pub fn committed(&mut self, group: u32, server: u32, c: u64) -> Vec<AnswerOut> {
        let Some(mine) = self.mine.get_mut(&(server, group)) else { return Vec::new() };
        let (due, kept): (Vec<_>, Vec<_>) =
            mine.waits.drain(..).partition(|(r, _, _)| matches!(r, Rest::Entry(i) if *i <= c));
        mine.waits = kept;
        let mut out: Vec<AnswerOut> = due.into_iter().map(|(_, _, o)| o).collect();
        out.extend(Plain::runs_due(mine, c));
        out
    }

    /// The copy no longer leads: every answer it owes is `unknown`, the
    /// calls it took included.
    pub fn lost(&mut self, group: u32, server: u32) -> Vec<AnswerOut> {
        let Some(mine) = self.mine.remove(&(server, group)) else { return Vec::new() };
        let mut out: Vec<AnswerOut> = mine.waits.iter().map(|(_, _, o)| unknown(o)).collect();
        out.extend(mine.runs.values().map(|r| unknown(&r.reply)));
        out
    }

    /// A row as it stood at index `i` of `group`: its version and its
    /// value's bytes, or none if it was not there.
    pub fn row_at(&mut self, group: u32, key: &Key, i: u64) -> Option<(Version, Vec<u8>)> {
        let (facts, values) = self.groups[ix(group)].state_at(i);
        let k = steps_of(key);
        let f = facts.rows.get(&k).filter(|f| f.here)?;
        let v = value_out(values.get(&k).expect("plain: a row there has a value"), self.bytes);
        Some((version(f.version), v))
    }

    /// Every row there at index `i` of `group`, by key.
    pub fn rows_upto(&mut self, group: u32, i: u64, f: &mut Visit<'_>) {
        let bytes = self.bytes;
        let (facts, values) = self.groups[ix(group)].state_at(i);
        Plain::visit_rows(facts, values, bytes, f);
    }

    /// A server crashed: it owes nothing.
    pub fn crash(&mut self, server: u32) {
        self.mine.retain(|(s, _), _| *s != server);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lead::Writer;

    fn obj(fs: &[(&str, Tree)]) -> Tree {
        Tree::Object(fs.iter().map(|(k, v)| (k.as_bytes().to_vec(), v.clone())).collect())
    }

    fn p(s: &[&str]) -> Vec<Vec<u8>> {
        s.iter().map(|x| x.as_bytes().to_vec()).collect()
    }

    #[test]
    fn the_laws_on_a_tree() {
        let mut t = obj(&[("g", Tree::Int(1))]);
        write_at(&mut t, &p(&["f"]), Tree::Undefined);
        assert_eq!(t, obj(&[("g", Tree::Int(1))]), "undefined to a missing field");
        write_at(&mut t, &p(&["f", "u"]), Tree::Int(2));
        assert_eq!(t, obj(&[("g", Tree::Int(1)), ("f", obj(&[("u", Tree::Int(2))]))]));
        write_at(&mut t, &p(&["g", "u"]), Tree::Null);
        assert_eq!(t, obj(&[("g", obj(&[("u", Tree::Null)])), ("f", obj(&[("u", Tree::Int(2))]))]));
        let mut u = obj(&[("f", Tree::Undefined)]);
        remove_at(&mut u, &p(&["f"]));
        assert_eq!(u, obj(&[("f", Tree::Undefined)]), "a field that holds undefined");
        remove_at(&mut t, &p(&["f", "u"]));
        assert_eq!(t, obj(&[("g", obj(&[("u", Tree::Null)])), ("f", obj(&[]))]));
    }

    #[test]
    fn ints_round_trip() {
        for i in [0i64, 1, -1, 2, -2, i64::from(i32::MAX), i64::from(i32::MIN)] {
            let mut b = Vec::new();
            write_tree(&mut b, &Tree::Int(i));
            assert_eq!(Reader { bytes: &b, pos: 0 }.tree(), Tree::Int(i));
        }
    }

    #[test]
    fn records_round_trip() {
        let a = Item {
            change: true,
            remove: false,
            seq: 300,
            stream: 1 << 40,
            number: 2,
            floor: 1,
            key: p(&["r", "x"]),
            path: p(&["f"]),
            value: Some(obj(&[("u", Tree::Text(b"t".to_vec()))])),
            outcome: 0,
            code: 0,
        };
        let b = Item { change: false, outcome: 1, code: CONFLICT, path: Vec::new(), value: None, ..a.clone() };
        let c = Item { outcome: 2, code: 0, ..b.clone() };
        let bytes = write_batch(7, &[a.clone(), b.clone(), c.clone()]);
        assert_eq!(read(&bytes, Bytes::Model), (7, vec![a.clone(), b.clone(), c.clone()]));
        let bytes = write_shapes(1, 2, 3, 7, &[a.clone(), b.clone(), c.clone()]);
        assert_eq!(read(&bytes, Bytes::Shapes), (7, vec![a, b, c]));
    }

    fn ask(number: u64, before: u64, copy: u32, kind: ChangeKind, guard: Guard) -> Ask {
        let key = Key { group: 0, partition: b"a".to_vec(), row: None };
        Ask {
            group: 0,
            origin: 3,
            reply: 3,
            relayed: false,
            session: 9,
            link_ask: number,
            copy,
            writer: Writer::Session(9),
            inside: None,
            stream: 9,
            number,
            before,
            floor: 1,
            body: AskBody::Write(Change { key, path: Vec::new(), kind, guard }),
        }
    }

    #[test]
    fn it_judges_by_the_copys_whole_log() {
        let mut m = Plain::new(1, Bytes::Model);
        let set = ChangeKind::Set(Val::Int(1));
        let (j, now) = m.judge(0, 0, &ask(1, 0, 0, set.clone(), Guard::None), &[], 0);
        assert_eq!(j, Judged { verdict: Verdict::Taken(version((0, 1))), stamped: Some(version((0, 1))), mark: 1 });
        assert!(now.is_empty(), "a taken write answers once it commits");
        // The same step: the second write reads the first one's version.
        let g = Guard::Version(version((0, 0)));
        let (j, _) = m.judge(0, 0, &ask(2, 1, 0, set.clone(), g), &[], 0);
        assert_eq!(j.verdict, Verdict::Conflict(version((0, 1))));
        assert!(!j.logged(), "a first send's refusal stays out of the log");
        let b = m.batch(0, 0, 1, 5).expect("one record");
        m.appended(0, 0, 1);
        // A copy that has that batch in its log, not yet committed.
        let tail = [LogEntry { index: 1, term: 1, data: b }];
        let (j, now) = m.judge(0, 0, &ask(1, 0, 1, set.clone(), Guard::None), &tail, 0);
        assert_eq!((j.verdict, now.len()), (Verdict::Repeat, 0), "a repeat waits for its entry");
        let (j, _) = m.judge(0, 0, &ask(3, 1, 0, ChangeKind::Remove, Guard::None), &tail, 0);
        assert_eq!(j.verdict, Verdict::Taken(version((0, 2))));
        let (j, _) = m.judge(0, 0, &ask(4, 3, 0, ChangeKind::Remove, Guard::None), &tail, 0);
        assert_eq!(j, Judged { verdict: Verdict::Nothing(version((0, 2))), stamped: Some(version((0, 3))), mark: 4 });
        let (j, now) = m.judge(0, 0, &ask(6, 5, 0, set, Guard::None), &tail, 0);
        assert_eq!((j.verdict, now[0].answer.code), (Verdict::Gap, GAP));
        let answered = m.committed(0, 0, 1);
        assert_eq!(answered.len(), 3, "the first write, its repeat, and the conflict resting on entry 1");
    }

    #[test]
    fn in_shapes_form_a_batch_carries_the_term_and_the_offset_of_its_first_record() {
        let mut m = Plain::new(1, Bytes::Shapes);
        let set = |n| ChangeKind::Set(Val::Int(n));
        let _ = m.judge(0, 0, &ask(1, 0, 0, set(1), Guard::None), &[], 0);
        let _ = m.judge(0, 0, &ask(2, 1, 0, set(2), Guard::None), &[], 0);
        let b = m.batch(0, 0, 3, 5).expect("two records");
        let (head, records) = lead_plain_shapes::read_batch(&b).expect("SHAPES reads the batch");
        assert_eq!(head, Head { resource: [1; 16], group: 0, term: 3, base: FIRST_OFFSET, time: 5 });
        assert_eq!(records.iter().map(|r| r.seq).collect::<Vec<_>>(), [1, 2]);
        m.appended(0, 0, 1);
        // The batch is in the copy's log, not yet committed: the next one
        // starts after its two records.
        let tail = [LogEntry { index: 1, term: 3, data: b.clone() }];
        let _ = m.judge(0, 0, &ask(3, 2, 0, ChangeKind::Remove, Guard::None), &tail, 0);
        let b2 = m.batch(0, 0, 3, 4).expect("one record");
        let (head, _) = lead_plain_shapes::read_batch(&b2).expect("SHAPES reads the batch");
        assert_eq!((head.term, head.base, head.time), (3, FIRST_OFFSET + 2, 5), "and its time never goes back");
        // A new leader in term 4, past an empty entry: offsets count
        // records, not entries.
        let _ = m.lost(0, 0);
        assert!(m.apply(0, 1, &b).is_some());
        let tail = [LogEntry { index: 2, term: 3, data: b2 }, LogEntry { index: 3, term: 4, data: Vec::new() }];
        let _ = m.judge(0, 0, &ask(4, 3, 0, set(5), Guard::None), &tail, 1);
        let b3 = m.batch(0, 0, 4, 9).expect("one record");
        let (head, _) = lead_plain_shapes::read_batch(&b3).expect("SHAPES reads the batch");
        assert_eq!((head.term, head.base), (4, FIRST_OFFSET + 3));
        // A row's key is SHAPES's row-key list: a count, then each step's
        // tag and text. Its value is SHAPES's: int 2.
        let mut rows = Vec::new();
        m.rows(0, &mut |k, _, v| rows.push((k.to_vec(), v.to_vec())));
        assert_eq!(rows, [(vec![1, 1, 1, b'a'], vec![5, 4])]);
        let mut model = Plain::new(1, Bytes::Model);
        let _ = model.judge(0, 0, &ask(1, 0, 0, set(2), Guard::None), &[], 0);
        let b = model.batch(0, 0, 3, 5).expect("one record");
        assert!(model.apply(0, 1, &b).is_some());
        let mut rows = Vec::new();
        model.rows(0, &mut |k, _, v| rows.push((k.to_vec(), v.to_vec())));
        assert_eq!(rows, [(vec![1, 1, b'a'], vec![5, 4])], "the model's own form has no step tag");
    }

    #[test]
    fn in_shapes_form_a_batch_after_a_drop_starts_where_the_log_ends() {
        // Raft drops a batch of two records: the next batch's first offset
        // is the one after the last record in the copy's log, as if the
        // dropped batch had never been made, and its records take the
        // same slot sequences again.
        let mut m = Plain::new(1, Bytes::Shapes);
        let set = |n| ChangeKind::Set(Val::Int(n));
        let _ = m.judge(0, 0, &ask(1, 0, 0, set(1), Guard::None), &[], 0);
        let b1 = m.batch(0, 0, 3, 5).expect("one record");
        m.appended(0, 0, 1);
        let tail = [LogEntry { index: 1, term: 3, data: b1 }];
        let _ = m.judge(0, 0, &ask(2, 1, 0, set(2), Guard::None), &tail, 0);
        let _ = m.judge(0, 0, &ask(3, 2, 0, set(3), Guard::None), &tail, 0);
        let gone = m.batch(0, 0, 3, 6).expect("two records");
        let (head, records) = lead_plain_shapes::read_batch(&gone).expect("SHAPES reads the batch");
        assert_eq!((head.base, records.iter().map(|r| r.seq).collect::<Vec<_>>()), (FIRST_OFFSET + 1, vec![2, 3]));
        let out = m.dropped(0, 0, Some(2));
        let codes: Vec<_> = out.iter().map(|o| (o.answer.link_ask, o.answer.code, o.answer.leader)).collect();
        assert_eq!(codes, [(2, MOVED, Some(2)), (3, MOVED, Some(2))], "both writes are refused moved");
        // The first write comes again, sent once more, on the same log.
        let (j, _) = m.judge(0, 0, &ask(2, 1, 1, set(2), Guard::None), &tail, 0);
        assert_eq!(j.verdict, Verdict::Taken(version((0, 2))), "taken again at the same place");
        let b2 = m.batch(0, 0, 3, 7).expect("one record");
        let (head, records) = lead_plain_shapes::read_batch(&b2).expect("SHAPES reads the batch");
        assert_eq!((head.term, head.base, head.time), (3, FIRST_OFFSET + 1, 7));
        assert_eq!(records.iter().map(|r| r.seq).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn a_dropped_batch_refuses_its_plain_writes_with_the_target_and_its_calls_unknown() {
        // `writer-judging.11`, in the plain model's own form: what rests on
        // the dropped batch goes at once. A plain write is refused `moved`
        // naming the target, or `no-leader` naming none; a call whose take
        // record or hand-in the batch held, and the handed-in write, are
        // `unknown`. A write in an entry already appended waits on. "a",
        // "c", "e" and "g" share slot 0, so writer 9's numbers are one
        // stream.
        use crate::lead::{Call, HandIn, HandOutcome, Method};
        let set = |n: i32| ChangeKind::Set(Val::Int(n));
        let on = |k: &str| Key { group: 0, partition: k.as_bytes().to_vec(), row: None };
        let w = |n: u64, before: u64, copy: u32, k: &str, kind: ChangeKind, guard: Guard| {
            let body = AskBody::Write(Change { key: on(k), path: Vec::new(), kind, guard });
            Ask { floor: n, body, ..ask(n, before, copy, ChangeKind::Remove, Guard::None) }
        };
        let call = |session: u64, n: u64, k: &str| Ask {
            session,
            writer: Writer::Session(session),
            stream: session,
            link_ask: n,
            floor: n,
            body: AskBody::Call(Call { method: Method::Sell, path: Some(on(k)), other: None, pick: 1 }),
            ..ask(n, n - 1, 0, ChangeKind::Remove, Guard::None)
        };
        let stale = Guard::Version(version((0, 99)));
        for target in [Some(2), None] {
            let mut m = Plain::new(1, Bytes::Model);
            // Entry 1, appended and not committed: a write, and call X's
            // take record.
            let (j, _) = m.judge(0, 0, &w(1, 0, 0, "a", set(1), Guard::None), &[], 0);
            assert_eq!(j.verdict, Verdict::Taken(version((0, 1))));
            assert_eq!(m.judge(0, 0, &call(8, 1, "k"), &[], 0).0.verdict, Verdict::Call);
            let tail = [LogEntry { index: 1, term: 1, data: m.batch(0, 0, 1, 1).expect("two records") }];
            m.appended(0, 0, 1);
            // The batch Raft drops.
            let judge = |m: &mut Plain, a: &Ask| m.judge(0, 0, a, &tail, 0);
            assert!(matches!(judge(&mut m, &w(2, 1, 0, "c", set(2), Guard::None)).0.verdict, Verdict::Taken(_)));
            let (j, now) = judge(&mut m, &w(3, 2, 0, "a", set(3), stale));
            assert!(matches!(j.verdict, Verdict::Conflict(_)) && now.is_empty(), "a first send's refusal waits");
            assert!(judge(&mut m, &w(4, 2, 1, "a", set(3), stale)).0.logged(), "a resend's refusal is logged");
            let (j, _) = judge(&mut m, &w(5, 4, 0, "e", ChangeKind::Remove, Guard::None));
            assert!(matches!(j.verdict, Verdict::Nothing(_)), "a remove of nothing");
            let (j, _) = judge(&mut m, &w(2, 1, 1, "c", set(2), Guard::None));
            assert_eq!(j.verdict, Verdict::Repeat, "a repeat waits on its kept answer");
            let (j, _) = judge(&mut m, &w(1, 0, 1, "a", set(1), Guard::None));
            assert_eq!(j.verdict, Verdict::Repeat, "a copy whose answer is no longer kept");
            assert_eq!(judge(&mut m, &call(9, 6, "g")).0.verdict, Verdict::Call, "a call's take record");
            let c = Change { key: on("i"), path: Vec::new(), kind: set(4), guard: Guard::None };
            let h = HandIn { group: 0, call: (8, 1), session: 99, changes: vec![(1, c)], outcome: HandOutcome::Goes };
            let (js, now) = m.hand_in(0, 0, true, &h, &tail, 0);
            assert!(js[0].logged() && now.is_empty(), "call X's hand-in");
            let _ = m.batch(0, 0, 1, 2).expect("the batch");
            let out = m.dropped(0, 0, target);
            let mut got: Vec<_> = out
                .iter()
                .map(|o| (o.answer.session, o.answer.link_ask, o.answer.copy, o.answer.code, o.answer.leader))
                .collect();
            got.sort_unstable();
            let code = if target.is_some() { MOVED } else { NO_LEADER };
            let r = |link: u64, copy: u32| (9, link, copy, code, target);
            let u = |session: u64, link: u64| (session, link, 0, UNKNOWN, None);
            assert_eq!(got, [u(8, 1), r(1, 1), r(2, 0), r(2, 1), r(3, 0), r(4, 1), r(5, 0), u(9, 6), u(99, 1)]);
            let bare = |o: &AnswerOut| {
                let a = &o.answer;
                a.version.is_none() && a.current.is_none() && !a.skipped && a.result.is_none()
            };
            assert!(out.iter().all(bare), "a refusal carries nothing else");
            // The write in entry 1 waits on, and goes once it commits.
            let done: Vec<_> = m.committed(0, 0, 1).iter().map(|o| (o.answer.link_ask, o.answer.code)).collect();
            assert_eq!(done, [(1, OK)], "target {target:?}");
        }
    }

    #[test]
    fn a_later_ask_of_the_writer_behind_its_live_call_is_refused_retry() {
        // `stream-numbers.16` (K-a-gap): while a writer's call to a
        // partition runs, its later ask to that partition is refused
        // `retry` at once and changes nothing; another writer's ask is
        // judged. Without the option the same ask is taken.
        use crate::lead::{Call, Method};
        let set = ChangeKind::Set(Val::Int(1));
        let key = Key { group: 0, partition: b"a".to_vec(), row: None };
        let call = Call { method: Method::Sell, path: Some(key), other: None, pick: 1 };
        let call = Ask { body: AskBody::Call(call), ..ask(1, 0, 0, set.clone(), Guard::None) };
        let behind = ask(2, 1, 0, set.clone(), Guard::None);
        for on in [true, false] {
            let mut m = Plain::new(1, Bytes::Model);
            m.retry_behind_calls(on);
            let (j, now) = m.judge(0, 0, &call, &[], 0);
            assert_eq!((j.verdict, now.len()), (Verdict::Call, 0), "the call is taken and runs");
            let (j, now) = m.judge(0, 0, &behind, &[], 0);
            if !on {
                assert_eq!(j.verdict, Verdict::Taken(version((0, 2))), "no option: taken");
                continue;
            }
            assert_eq!(j, Judged { verdict: Verdict::Retry, stamped: None, mark: 1 }, "nothing logged, the mark stays");
            assert_eq!(now.iter().map(|o| o.answer.code).collect::<Vec<_>>(), [RETRY], "answered at once");
            let w = Writer::Session(7);
            let other = Ask { session: 7, writer: w, stream: 7, link_ask: 1, number: 1, before: 0, ..behind.clone() };
            let (j, _) = m.judge(0, 0, &other, &[], 0);
            assert_eq!(j.verdict, Verdict::Taken(version((0, 2))), "another writer's ask is judged");
            let (j, now) = m.judge(0, 0, &Ask { copy: 1, ..behind.clone() }, &[], 0);
            assert_eq!((j.verdict, now[0].answer.code), (Verdict::Retry, RETRY), "sent again: refused again");
        }
    }
}
