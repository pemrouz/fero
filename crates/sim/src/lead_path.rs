//! The model's leader path: what one copy runs, as the model's page writes
//! it ("The path, as a state machine", R1 to R13 and E1 to E13). This file
//! holds the plain writes; calls, hand-ins and the stand-in come later on
//! the same trait.
//!
//! What a copy holds, per group:
//! - the row store (R4): a list of **places**, each with its key, its
//!   version applied and at the log end, whether the row is there applied
//!   and at the log end, and its bytes applied; and a key index;
//! - the **overlay** (R5): the log-end facts of keys judged with no place
//!   yet;
//! - the slot sequences (R6), the stream table (R7) and writer time (R8),
//!   each applied and at the log end;
//! - the **judge's parts** (R9): the batch bytes the judge wrote and the
//!   place it found for each record, kept for the apply of an entry this
//!   copy appended in its current term;
//! - the open batch (R10) and the waiting answers (R11).
//!
//! The bytes are a cut-down form of SHAPES 5.2, 5.3 and 4 (the model's page,
//! "The model's bytes"):
//!
//! ```text
//! batch    writer time u64; record count u32; the records
//! record   length varint; kind u8 (bits 0-1 the change type: 0 update,
//!          2 remove; bits 2-4 the record kind: 0 a data change, 1 a number
//!          with no change); slot sequence varint; stream u64; number
//!          varint; floor varint; the key as a count and text steps; then
//!          for a data change its field path as a count and text steps, and
//!          its value unless it removes; for a number with no change an
//!          outcome u8 (1 a resend refused, then its code u8; 2 a remove of
//!          nothing; 3 a call taken; 4 a call ended, K-b's end record)
//! value    tag u8: 1 null, 2 undefined, 3 false, 4 true, 5 int (varint,
//!          zigzag), 7 text, 8 object (varint count, then key as text and
//!          value, in the order written), 10 bytes (as a text; the `bytes`
//!          configuration only)
//! ```
//!
//! A row's value is held as bytes, and a field write edits them, by
//! `data` 5's laws (NOTES 50): a field write of `undefined` to a field the
//! row lacks writes nothing; a remove of a field that holds `undefined`
//! removes nothing; a parent that is not an object becomes a clean `{}`; a
//! new key goes after the others; the version moves even when the value
//! does not. Bytes, like an object, are never the same value as other
//! bytes. A field write whose path steps below bytes by a name is refused
//! `bad-shape` at the judge (`shape-rule.3`, V5-50), read from each key's
//! log-end value, which a copy keeps for every key a record touched since
//! its last gain; the world writes no index or `length` below bytes.
//!
//! Which reset is where. ROWSTORE part 6 lets a copy drop its judged tail's
//! state when it loses its leadership or when it gains one; the model checks
//! the result. Here a loss (E9) drops the overlay, the parts, the open batch
//! and the log-end stream table, and a gain (E8) sets the places' log-end
//! facts, the sequences, the marks and the time back to the applied ones
//! before it folds the tail. Each reset sits in one place only, so planted
//! mistakes X3 (a loss keeps the overlay) and M2r (a gain skips its reset)
//! can each be seen.
//!
//! It shares no code with the plain model (`tests/rules.rs` checks).

use crate::lead::RowVisit;
use crate::lead::{Answer, AnswerOut, Ask, AskBody, CallId, CallUp, Change, ChangeKind, EndItem, Guard, HandIn};
use crate::lead::{
    HandOutcome, Judged, Kernel, Key, LogEntry, Notice, NumberedVisit, Path, PathTally, Plant, Plantable,
};
use crate::lead::{StreamOption, TableItem, Taken, Val, Verdict, Version};
use crate::lead::{
    ABSENT_ROW, BAD_KEY, BAD_SHAPE, CONFLICT, DONE, GAP, MOVED, NO_LEADER, RETRY, SPARSE_HOLE, THREW, UNKNOWN,
};
use crate::num::{ix, ix64, len32, len64};
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec;
use alloc::vec::Vec;

const T_NULL: u8 = 1;
const T_UNDEF: u8 = 2;
const T_FALSE: u8 = 3;
const T_TRUE: u8 = 4;
const T_INT: u8 = 5;
const T_TEXT: u8 = 7;
const T_OBJ: u8 = 8;
const T_ARR: u8 = 9;
const T_BYTES: u8 = 10;

/// Change types, in a record's kind bits 0 to 1.
const UPDATE: u8 = 0;
const REMOVE: u8 = 2;
/// Record kinds, in a record's kind bits 2 to 4.
const DATA: u8 = 0;
const NUMBER: u8 = 1;
/// Outcomes of a number with no change.
const OUT_REFUSED: u8 = 1;
const OUT_NOTHING: u8 = 2;
const OUT_TAKEN: u8 = 3;
const OUT_ENDED: u8 = 4;

fn put_varint(b: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        b.push(v.to_le_bytes()[0] | 0x80);
        v >>= 7;
    }
    b.push(v.to_le_bytes()[0]);
}

fn put_text(b: &mut Vec<u8>, s: &[u8]) {
    put_varint(b, len64(s));
    b.extend_from_slice(s);
}

fn put_value(b: &mut Vec<u8>, v: &Val) {
    match v {
        Val::Null => b.push(T_NULL),
        Val::Undef => b.push(T_UNDEF),
        Val::Bool(false) => b.push(T_FALSE),
        Val::Bool(true) => b.push(T_TRUE),
        Val::Int(i) => {
            b.push(T_INT);
            let z = (i << 1) ^ (i >> 31);
            put_varint(b, u64::from(u32::from_le_bytes(z.to_le_bytes())));
        }
        Val::Text(s) => {
            b.push(T_TEXT);
            put_text(b, s);
        }
        Val::Bytes(s) => {
            b.push(T_BYTES);
            put_text(b, s);
        }
        Val::Array(items) => {
            b.push(T_ARR);
            put_varint(b, len64(items));
            for v in items {
                put_value(b, v);
            }
        }
        Val::Obj(fs) => {
            b.push(T_OBJ);
            put_varint(b, len64(fs));
            for (k, v) in fs {
                put_text(b, k);
                put_value(b, v);
            }
        }
    }
}

/// A reader over bytes this path wrote. It panics on bytes it cannot read:
/// they never came from outside.
struct Cur<'a> {
    b: &'a [u8],
    at: u64,
}

impl<'a> Cur<'a> {
    fn new(b: &'a [u8]) -> Cur<'a> {
        Cur { b, at: 0 }
    }

    fn u8(&mut self) -> u8 {
        let v = self.b[ix64(self.at)];
        self.at += 1;
        v
    }

    fn take(&mut self, n: u64) -> &'a [u8] {
        let s = &self.b[ix64(self.at)..ix64(self.at + n)];
        self.at += n;
        s
    }

    fn varint(&mut self) -> u64 {
        let mut v = 0u64;
        let mut shift = 0;
        loop {
            let b = self.u8();
            v |= u64::from(b & 0x7f) << shift;
            if b < 0x80 {
                return v;
            }
            shift += 7;
        }
    }

    fn u64(&mut self) -> u64 {
        let s = self.take(8);
        u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
    }

    fn u32(&mut self) -> u32 {
        let s = self.take(4);
        u32::from_le_bytes([s[0], s[1], s[2], s[3]])
    }

    fn text(&mut self) -> &'a [u8] {
        let n = self.varint();
        self.take(n)
    }

    /// Steps: a count, then each step as text.
    fn steps(&mut self) -> Vec<&'a [u8]> {
        let n = self.varint();
        (0..n).map(|_| self.text()).collect()
    }

    /// Skips one value; returns its bytes.
    fn value(&mut self) -> &'a [u8] {
        let from = self.at;
        match self.u8() {
            T_NULL | T_UNDEF | T_FALSE | T_TRUE => {}
            T_INT => {
                let _ = self.varint();
            }
            T_TEXT | T_BYTES => {
                let _ = self.text();
            }
            T_OBJ => {
                let n = self.varint();
                for _ in 0..n {
                    let _ = self.text();
                    let _ = self.value();
                }
            }
            T_ARR => {
                let n = self.varint();
                for _ in 0..n {
                    let _ = self.value();
                }
            }
            t => panic!("a value tag {t} this path does not write"),
        }
        &self.b[ix64(from)..ix64(self.at)]
    }
}

/// An object's fields as (key, value bytes), or `None` if `v` is not an
/// object.
fn fields(v: &[u8]) -> Option<Vec<(&[u8], &[u8])>> {
    let mut c = Cur::new(v);
    if v.is_empty() || c.u8() != T_OBJ {
        return None;
    }
    let n = c.varint();
    let mut out = Vec::new();
    for _ in 0..n {
        let k = c.text();
        let v = c.value();
        out.push((k, v));
    }
    Some(out)
}

/// An array's items as their bytes, or `None` if `v` is not an array.
fn items(v: &[u8]) -> Option<Vec<&[u8]>> {
    let mut c = Cur::new(v);
    if v.is_empty() || c.u8() != T_ARR {
        return None;
    }
    let n = c.varint();
    Some((0..n).map(|_| c.value()).collect())
}

fn array(items: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![T_ARR];
    put_varint(&mut b, len64(items));
    for v in items {
        b.extend_from_slice(v);
    }
    b
}

/// The index a step names in an array: its digits, with no 0 in front
/// but for `0` itself, as JavaScript reads an array's index.
fn index_of(step: &[u8]) -> Option<u64> {
    let digits = !step.is_empty() && step.iter().all(u8::is_ascii_digit);
    if !digits || (step.len() > 1 && step[0] == b'0') || step.len() > 9 {
        return None;
    }
    Some(step.iter().fold(0, |n, d| n * 10 + u64::from(d - b'0')))
}

fn object(fs: &[(&[u8], Vec<u8>)]) -> Vec<u8> {
    let mut b = vec![T_OBJ];
    put_varint(&mut b, len64(fs));
    for (k, v) in fs {
        put_text(&mut b, k);
        b.extend_from_slice(v);
    }
    b
}

/// The value at `path`, if every step goes through an object that has it
/// or an array that has the item it names.
fn leaf<'a>(v: &'a [u8], path: &[&[u8]]) -> Option<&'a [u8]> {
    let Some((first, rest)) = path.split_first() else { return Some(v) };
    if let Some(its) = items(v) {
        return leaf(its.get(ix64(index_of(first)?))?, rest);
    }
    let fs = fields(v)?;
    let (_, inner) = fs.into_iter().find(|(k, _)| k == first)?;
    leaf(inner, rest)
}

/// Writes `new` at `path`, by `data` 5's laws. `None` when the value does
/// not change.
fn set_at(v: &[u8], path: &[&[u8]], new: &[u8]) -> Option<Vec<u8>> {
    // @rule fold-all.1: data 5's laws, NOTES 50. The leaf is `undefined`
    // when any step is missing or goes through a value that is not an
    // object. A write that leaves the leaf as it was changes nothing.
    let old = leaf(v, path).unwrap_or(&[T_UNDEF]);
    if old == new && new[0] != T_OBJ && new[0] != T_BYTES && new[0] != T_ARR {
        return None;
    }
    Some(copy_set(v, path, new))
}

/// Whether a field write at `path` steps below bytes in `v` by a name,
/// which `wire`'s edits refuse (`shape-rule.3`).
fn below_bytes(v: &[u8], path: &[Vec<u8>]) -> bool {
    let mut cur = v;
    for step in path {
        match cur.first() {
            Some(&T_BYTES) => {
                let index = step == b"length" || (!step.is_empty() && step.iter().all(u8::is_ascii_digit));
                assert!(!index, "the model's path: the world writes no index or length below bytes");
                return true;
            }
            Some(&T_OBJ | &T_ARR) => match leaf(cur, &[step.as_slice()]) {
                Some(inner) => cur = inner,
                None => return false,
            },
            _ => return false,
        }
    }
    false
}

/// What `shape-rule.2` refuses of a field write at `path` (a field remove
/// with `remove`) on the row's log-end value `v` (V5-59; the kernel's
/// design 2.5), read a step at a time, the first parent that refuses
/// deciding: below a text, a number or null, a write is `bad-shape`; on an
/// array, an index inside it reads the item and one at its length appends,
/// any other step refuses a write `bad-shape`, and a remove whose last
/// step is an item of it or its `length` is `sparse-hole`. Absent,
/// `undefined` or a boolean, or bytes (`shape-rule.3`'s, judged before),
/// end the walk with no refusal.
fn shape_refusal(v: &[u8], path: &[Vec<u8>], remove: bool) -> Option<u8> {
    let mut cur = v;
    for (k, step) in path.iter().enumerate() {
        let last = k + 1 == path.len();
        match cur.first() {
            Some(&T_OBJ) => cur = leaf(cur, &[step.as_slice()])?,
            Some(&(T_NULL | T_INT | T_TEXT)) => return (!remove).then_some(BAD_SHAPE),
            Some(&T_ARR) => {
                let its = items(cur).expect("an array reads");
                match index_of(step) {
                    Some(i) if i < len64(&its) => {
                        if remove && last {
                            return Some(SPARSE_HOLE);
                        }
                        cur = its[ix64(i)];
                    }
                    Some(i) if i == len64(&its) && !remove => return None,
                    _ if remove => return (last && step == b"length").then_some(SPARSE_HOLE),
                    _ => return Some(BAD_SHAPE),
                }
            }
            _ => return None,
        }
    }
    None
}

/// Copies `v` with `new` at `path`. A parent that is not an object becomes
/// a clean `{}`; a new key goes after the others.
fn copy_set(v: &[u8], path: &[&[u8]], new: &[u8]) -> Vec<u8> {
    let Some((first, rest)) = path.split_first() else { return new.to_vec() };
    // An index inside an array sets its item, one at its length appends,
    // and the array is kept (V5-59); any other step through it makes a
    // clean `{}`, which the judge never lets a write reach.
    if let (Some(its), Some(i)) = (items(v), index_of(first)) {
        if i <= len64(&its) {
            let mut out: Vec<Vec<u8>> = its.iter().map(|x| x.to_vec()).collect();
            let inner = copy_set(its.get(ix64(i)).copied().unwrap_or(&[T_UNDEF]), rest, new);
            if i < len64(&out) {
                out[ix64(i)] = inner;
            } else {
                out.push(inner);
            }
            return array(&out);
        }
    }
    let fs = fields(v).unwrap_or_default();
    let mut out: Vec<(&[u8], Vec<u8>)> = fs.iter().map(|(k, v)| (*k, v.to_vec())).collect();
    match out.iter().position(|(k, _)| k == first) {
        Some(i) => {
            let inner = copy_set(fs[i].1, rest, new);
            out[i].1 = inner;
        }
        None => out.push((first, copy_set(&[T_OBJ, 0], rest, new))),
    }
    object(&out)
}

/// Removes the field at `path`, by `data` 5's laws. `None` when nothing is
/// removed: a step missing, a parent not an object, or a leaf that holds
/// `undefined`.
fn remove_at(v: &[u8], path: &[&[u8]]) -> Option<Vec<u8>> {
    let (first, rest) = path.split_first()?;
    // Through an array's item the array is kept; its own item, which the
    // judge refuses `sparse-hole`, is never removed.
    if let Some(its) = items(v) {
        let i = ix64(index_of(first).filter(|&i| i < len64(&its) && !rest.is_empty())?);
        let mut out: Vec<Vec<u8>> = its.iter().map(|x| x.to_vec()).collect();
        out[i] = remove_at(its[i], rest)?;
        return Some(array(&out));
    }
    let fs = fields(v)?;
    let i = fs.iter().position(|(k, _)| k == first)?;
    let mut out: Vec<(&[u8], Vec<u8>)> = fs.iter().map(|(k, v)| (*k, v.to_vec())).collect();
    if rest.is_empty() {
        if fs[i].1 == [T_UNDEF] {
            return None;
        }
        out.remove(i);
    } else {
        out[i].1 = remove_at(fs[i].1, rest)?;
    }
    Some(object(&out))
}

/// The slot of a partition: the low bit of FNV-1a over its bytes.
fn slot(partition: &[u8]) -> u32 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in partition {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    u32::from(h.to_le_bytes()[0] & 1)
}

/// A key's bytes: a count, then each step as text.
fn key_bytes(k: &Key) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint(&mut b, if k.row.is_some() { 2 } else { 1 });
    put_text(&mut b, &k.partition);
    if let Some(r) = &k.row {
        put_text(&mut b, r);
    }
    b
}

/// One record as read from a batch. Its key is the key's bytes as written.
#[derive(Debug)]
struct Rec<'a> {
    ctype: u8,
    seq: u64,
    stream: u64,
    number: u64,
    floor: u64,
    key: &'a [u8],
    part: &'a [u8],
    body: Body<'a>,
}

#[derive(Debug)]
enum Body<'a> {
    Change { path: Vec<&'a [u8]>, value: Option<&'a [u8]> },
    Outcome { what: u8, code: u8 },
}

/// Reads a batch: its writer time and its records.
fn read_batch(data: &[u8]) -> (u64, Vec<Rec<'_>>) {
    let mut c = Cur::new(data);
    let time = c.u64();
    let n = c.u32();
    let mut recs = Vec::new();
    for _ in 0..n {
        let len = c.varint();
        let mut r = Cur::new(c.take(len));
        let kind = r.u8();
        let seq = r.varint();
        let stream = r.u64();
        let number = r.varint();
        let floor = r.varint();
        let from = r.at;
        let steps = r.steps();
        let key = &r.b[ix64(from)..ix64(r.at)];
        let body = match kind >> 2 & 7 {
            DATA => {
                let path = r.steps();
                let value = (kind & 3 != REMOVE).then(|| r.value());
                Body::Change { path, value }
            }
            NUMBER => {
                let what = r.u8();
                let code = if what == OUT_REFUSED { r.u8() } else { 0 };
                Body::Outcome { what, code }
            }
            k => panic!("a record kind {k} this path does not write"),
        };
        recs.push(Rec { ctype: kind & 3, seq, stream, number, floor, key, part: steps[0], body });
    }
    (time, recs)
}

/// An answer as the stream table keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ans {
    code: u8,
    version: Option<Version>,
    current: Option<Version>,
    skipped: bool,
}

/// Where an answer's record sits: a batch not yet in the log, by its local
/// number, or a log entry. The open batch has its number before its seal
/// and keeps it after, as the kernel names a batch (its design, 2.6): so an
/// answer judged into the open batch between a seal and its `Appended` is
/// not moved onto the sealed batch's entry. An answer whose entry is at or
/// below the commit index can go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    Batch(u64),
    Index(u64),
}

#[derive(Clone, Copy, Debug)]
struct Kept {
    ans: Ans,
    at: At,
}

/// One stream of one slot: its high mark and the answers kept for it.
#[derive(Clone, Debug, Default)]
struct Stream {
    mark: u64,
    answers: BTreeMap<u64, Kept>,
}

type Table = BTreeMap<(u32, u64), Stream>;

/// A record's place in its writer's stream: (stream, number, floor).
type Num = (u64, u64, u64);

/// Notes a record's number in a stream table.
fn note(t: &mut Table, slot: u32, (stream, number, floor): Num, ans: Ans, at: At) {
    let s = t.entry((slot, stream)).or_default();
    // @rule stream-numbers.5: the record holds its stream and number, so the
    // mark moves with it.
    s.mark = s.mark.max(number);
    // @rule stream-numbers.9: an answer is kept until the floor passes it.
    s.answers.retain(|n, _| *n >= floor);
    s.answers.insert(number, Kept { ans, at });
}

/// A row's fixed spot in the store (R4).
#[derive(Clone, Debug)]
struct Place {
    key: Vec<u8>,
    /// The version applied and at the log end.
    va: Version,
    ve: Version,
    /// Whether the row is there, applied and at the log end (G1).
    pa: bool,
    pe: bool,
    bytes: Vec<u8>,
    /// The free list gave the place up: its key left the key index.
    vacant: bool,
}

/// A place as the main thread last took it (R13).
#[derive(Clone, Debug)]
struct Saved {
    key: Vec<u8>,
    va: Version,
    pa: bool,
    bytes: Vec<u8>,
}

/// One call in this term's table of running calls (R12).
#[derive(Clone, Debug)]
struct Running {
    /// The copy of the ask that was taken, for its answer.
    ask: Ask,
    /// Where each record of its run sits: its take record, then each
    /// hand-in taken.
    rests: Vec<At>,
    /// How its handler ended: the answer's code and the return value.
    ended: Option<(u8, Option<Val>)>,
    /// K-b: an ask taken with a number before below this call's number
    /// ended the run (`new:call.cancel`). Its hand-ins are dropped and it
    /// never answers `ok`.
    cancelled: bool,
    /// The call's number is in the log end: its take record (K-a forms) or
    /// its end record (K-b forms). It answers `ok` only once that record has
    /// committed too.
    counted: bool,
}

/// Where a record's number comes from: the writer's stream, or the slot
/// leader's own stream, numbered by the slot sequence (`stream-numbers.12`).
#[derive(Clone, Copy, Debug)]
enum Stamp {
    Of(Num),
    Own,
}

/// The judge's parts of one entry this copy appended (R9).
#[derive(Debug)]
struct Parts {
    index: u64,
    term: u64,
    batch: Vec<u8>,
    /// The place the judge found for each record; none for a new key.
    places: Vec<Option<u32>>,
}

/// An answer waiting for its record, or its judged log end, to commit.
/// `plain`: it answers a plain write's ask, which a dropped batch refuses
/// with the transfer's target; else a call's copy or a handed-in write,
/// which a dropped batch answers `unknown` (`writer-judging.11`).
#[derive(Clone, Debug)]
struct Wait {
    at: At,
    out: AnswerOut,
    plain: bool,
}

/// The row a judgement is about: its key's bytes, its partition, its place
/// if it has one, and its log-end version and presence.
#[derive(Clone, Copy, Debug)]
struct Judging<'a> {
    key: &'a [u8],
    part: &'a [u8],
    place: Option<u32>,
    end: (Version, bool),
}

/// What a judgement puts in the log.
#[derive(Clone, Copy, Debug)]
enum Take {
    Change { whole: bool, remove: bool },
    Nothing,
    Refused { code: u8, current: Option<Version> },
    Call,
    Ended,
}

/// The model's path of one copy.
#[derive(Debug)]
pub struct ModelPath {
    server: u32,
    group: u32,
    opt: StreamOption,
    plant: Plant,
    /// LT: the term this copy leads in, or none.
    lt: Option<u64>,
    /// The commit index C and the applied index A (R2, R3).
    commit: u64,
    applied: u64,
    /// R4: the places and the key index.
    places: Vec<Place>,
    index: BTreeMap<Vec<u8>, u32>,
    /// R5: per key with no place, its log-end version and presence.
    overlay: BTreeMap<Vec<u8>, (Version, bool)>,
    /// Each key a record touched since the last reset of the log end: its
    /// value there, `None` when the row is not there. Read by the
    /// below-bytes check (`shape-rule.3`).
    end_vals: BTreeMap<Vec<u8>, Option<Vec<u8>>>,
    /// R6: per slot, the last sequence, applied and at the log end.
    seq_a: Vec<u64>,
    seq_e: Vec<u64>,
    /// R7: the stream table, applied and at the log end.
    table_a: Table,
    table_e: Table,
    /// R8: the last writer time, applied and at the log end.
    time_a: u64,
    time_e: u64,
    /// The newest entry at the log end that holds a record; 0 if none past
    /// the applied index. A refusal rests on it.
    end_index: u64,
    /// R9: the judge's parts, oldest first.
    parts: VecDeque<Parts>,
    /// R10: the open batch's records, their places, and the batch proposed;
    /// the open batch's local number, the batch proposed's being the one
    /// before it.
    open: Vec<u8>,
    open_count: u32,
    open_places: Vec<Option<u32>>,
    proposed: Option<(Vec<u8>, Vec<Option<u32>>)>,
    open_no: u64,
    /// R11: the answers waiting.
    waits: Vec<Wait>,
    /// Field writes applied from the log's bytes (planted mistake X7).
    byte_fields: u64,
    tally: PathTally,
    /// R12: this term's table of running calls, and the calls not yet
    /// handed up, in the order taken.
    calls: BTreeMap<CallId, Running>,
    up: Vec<CallId>,
    /// Planted mistake s14's counter of the slot leader's stream, per slot.
    own_count: Vec<u64>,
    /// R13: the applied index at the last take; the open window of notices;
    /// whether notices carry bytes, and a switch asked for at the next take;
    /// each place first edited since the last take, as it was then (none for
    /// a place made since); planted mistake M7's drop in this window.
    taken: u64,
    window: Vec<Notice>,
    listening: bool,
    listen_next: Option<bool>,
    saved: BTreeMap<u32, Option<Saved>>,
    dropped_notice: bool,
    /// The table dial (`Config::call_table`), on in a new copy: whether a
    /// copy of a live call is looked up in this term's table of running
    /// calls and waits. Off, the judge's first check is skipped.
    table_on: bool,
    /// The free list, in the model only: removed places waiting to be freed,
    /// each with its remove's index; the free places; the keys whose place
    /// was freed, with the remove's version; the waits counted as held back.
    free_on: bool,
    freeing: Vec<(u32, u64)>,
    free: Vec<u32>,
    gone: BTreeMap<Vec<u8>, Version>,
    held: BTreeSet<(u32, u64)>,
}

impl ModelPath {
    /// The server and group this copy is, and its stream option.
    #[must_use]
    pub fn who(&self) -> (u32, u32, StreamOption) {
        (self.server, self.group, self.opt)
    }

    fn unknown(w: &AnswerOut) -> AnswerOut {
        let mut a = w.clone();
        a.answer.code = UNKNOWN;
        a.answer.version = None;
        a.answer.current = None;
        a.answer.skipped = false;
        a.answer.result = None;
        a
    }

    /// A refusal with a transfer's target (`raft-leader-transfer.2`):
    /// `moved` naming it, or `no-leader` naming none when there is none.
    fn moved(w: &AnswerOut, target: Option<u32>) -> AnswerOut {
        let mut a = ModelPath::unknown(w);
        a.answer.code = if target.is_some() { MOVED } else { NO_LEADER };
        a.answer.leader = target;
        a
    }

    /// An answer to one copy of an ask.
    fn out(ask: &Ask, a: Ans) -> AnswerOut {
        AnswerOut {
            to: ask.reply,
            answer: Answer {
                origin: ask.origin,
                session: ask.session,
                link_ask: ask.link_ask,
                copy: ask.copy,
                code: a.code,
                version: a.version,
                current: a.current,
                skipped: a.skipped,
                leader: None,
                result: None,
            },
        }
    }

    /// An answer to one write a handler handed in: it goes to the stand-in
    /// on this server.
    fn hand_out(&self, h: &HandIn, link: u64, a: Ans) -> AnswerOut {
        AnswerOut {
            to: self.server,
            answer: Answer {
                origin: self.server,
                session: h.session,
                link_ask: link,
                copy: 0,
                code: a.code,
                version: a.version,
                current: a.current,
                skipped: a.skipped,
                leader: None,
                result: None,
            },
        }
    }

    /// Sends an answer now if what it rests on has committed, else keeps it
    /// waiting. `plain`: it answers a plain write's ask.
    fn send(&mut self, o: AnswerOut, at: At, plain: bool, out: &mut Vec<AnswerOut>) {
        // @rule writer-judging.2, writer-judging.10: nothing leaves before
        // what it rests on has committed. (Planted mistake X5: it does.)
        let now = matches!(at, At::Index(i) if i <= self.commit) || self.plant == Plant::X5;
        if now {
            out.push(o);
        } else {
            self.waits.push(Wait { at, out: o, plain });
        }
    }

    fn answer(&mut self, ask: &Ask, a: Ans, at: At, out: &mut Vec<AnswerOut>) {
        self.send(ModelPath::out(ask, a), at, !ask.body.is_call(), out);
    }

    /// What a refusal outside the log, or a `skipped`, rests on: the log
    /// end it was judged on. That is the open batch while it holds records.
    /// Else, between a seal and its `Appended`, it is the sealed batch,
    /// which has no index yet: its `Appended` names the index, and a drop
    /// answers it at once (DESIGN 2.7).
    fn rest(&self) -> At {
        if self.open_count > 0 {
            At::Batch(self.open_no)
        } else if self.proposed.is_some() {
            At::Batch(self.open_no - 1)
        } else {
            At::Index(self.end_index)
        }
    }

    /// A key's log-end facts for the judge: its version, whether it is
    /// there, its place, and whether only the overlay knew it.
    fn facts(&self, key: &[u8], remove: bool) -> (Version, bool, Option<u32>, bool) {
        if let Some(&p) = self.index.get(key) {
            let pl = &self.places[ix(p)];
            // @rule writer-judging.1: the version at the log end. (Planted
            // mistake M1: the applied one.)
            let v = if self.plant == Plant::M1 { pl.va } else { pl.ve };
            // @rule judged-writes.4: presence at the log end (G1). (Planted
            // mistakes G1: no log-end bit; M1p: the applied one for a remove.)
            let here = if self.plant == Plant::G1 || (self.plant == Plant::M1p && remove) { pl.pa } else { pl.pe };
            return (v, here, Some(p), false);
        }
        // @rule fold-all.2: a key with no place is found in the overlay.
        // (Planted mistake M1o: it is not looked at.)
        if self.plant != Plant::M1o {
            if let Some(&(v, here)) = self.overlay.get(key) {
                return (v, here, None, true);
            }
        }
        // A key whose place the free list gave up keeps its remove's
        // version for the guard.
        if let Some(&v) = self.gone.get(key) {
            return (v, false, None, false);
        }
        (Version::default(), false, None, false)
    }

    /// Sets a key's log-end facts: on its place, or in the overlay.
    fn set_end(&mut self, key: &[u8], v: Version, here: bool) {
        match self.index.get(key) {
            Some(&p) => {
                let pl = &mut self.places[ix(p)];
                pl.ve = v;
                pl.pe = here;
            }
            None => {
                self.overlay.insert(key.to_vec(), (v, here));
            }
        }
    }

    /// The log-end facts of a key, as the fold reads them.
    fn end_of(&self, key: &[u8]) -> (Version, bool) {
        match self.index.get(key) {
            Some(&p) => (self.places[ix(p)].ve, self.places[ix(p)].pe),
            None => match self.overlay.get(key) {
                Some(o) => *o,
                None => (self.gone.get(key).copied().unwrap_or_default(), false),
            },
        }
    }

    /// A key's value at the log end, `None` when the row is not there.
    fn end_bytes(&self, key: &[u8]) -> Option<&[u8]> {
        match self.end_vals.get(key) {
            Some(v) => v.as_deref(),
            None => self.index.get(key).map(|&p| &self.places[ix(p)]).filter(|p| p.pa).map(|p| p.bytes.as_slice()),
        }
    }

    /// Notes a change's value at the log end: a whole set's value, nothing
    /// after a whole remove, else the field change made on the value there.
    fn end_value(&mut self, key: &[u8], path: &[&[u8]], value: Option<&[u8]>) {
        let old = self.end_bytes(key);
        let new = match (path.is_empty(), value) {
            (true, Some(b)) => Some(b.to_vec()),
            (true, None) => None,
            (false, Some(b)) => old.map(|o| set_at(o, path, b).unwrap_or_else(|| o.to_vec())),
            (false, None) => old.map(|o| remove_at(o, path).unwrap_or_else(|| o.to_vec())),
        };
        self.end_vals.insert(key.to_vec(), new);
    }

    /// The applied version of a key, or (0, 0).
    fn applied_of(&self, key: &[u8], place: Option<u32>) -> Version {
        match place {
            Some(p) => self.places[ix(p)].va,
            None => self.gone.get(key).copied().unwrap_or_default(),
        }
    }

    /// The answer a record gives, from the row's version just before it.
    fn ans_of(r: &Rec<'_>, before: Version) -> Ans {
        let version = Version { epoch: 0, seq: r.seq };
        match r.body {
            Body::Change { .. } => Ans { code: DONE, version: Some(version), current: None, skipped: false },
            Body::Outcome { what: OUT_NOTHING, .. } => {
                Ans { code: DONE, version: Some(before), current: None, skipped: false }
            }
            // A call's answer is its run's, not the stream table's: a copy of
            // a taken call that comes again answers `skipped`.
            Body::Outcome { what: OUT_TAKEN | OUT_ENDED, .. } => SKIPPED,
            Body::Outcome { code, .. } => {
                let current = (code == CONFLICT).then_some(before);
                Ans { code, version: None, current, skipped: false }
            }
        }
    }
    /// Folds one entry of the log's bytes into the log-end layers (E8, and a
    /// dropped proposal's rebuild).
    fn fold(&mut self, e: &LogEntry, rows_only: bool) {
        if e.data.is_empty() {
            return;
        }
        let (time, recs) = read_batch(&e.data);
        if !rows_only {
            self.time_e = self.time_e.max(time);
        }
        if !recs.is_empty() {
            self.end_index = e.index;
        }
        for r in &recs {
            let s = slot(r.part);
            let (v0, here) = self.end_of(r.key);
            if !rows_only {
                self.seq_e[ix(s)] = self.seq_e[ix(s)].max(r.seq);
                note(&mut self.table_e, s, (r.stream, r.number, r.floor), ModelPath::ans_of(r, v0), At::Index(e.index));
            }
            if let Body::Change { path, value } = &r.body {
                let v = Version { epoch: 0, seq: r.seq };
                self.end_value(r.key, path, *value);
                if let Some((v, h)) = end_after(here, path.is_empty(), r.ctype == REMOVE, v) {
                    self.set_end(r.key, v, h);
                }
            }
        }
    }

    /// E8's start: the log-end layers set back to the applied ones. The
    /// overlay is dropped at a loss (E9), not here.
    fn reset_end(&mut self) {
        self.end_vals.clear();
        for p in &mut self.places {
            p.ve = p.va;
            p.pe = p.pa;
        }
        self.seq_e.clone_from(&self.seq_a);
        self.table_e.clone_from(&self.table_a);
        self.time_e = self.time_a;
        self.end_index = 0;
        // Planted mistake s14's counter starts again at each term.
        self.own_count = vec![0; 2];
    }

    /// Builds the log-end layers again from the applied state and the tail
    /// (E8; a dropped proposal's E5).
    fn rebuild(&mut self, tail: &[LogEntry]) {
        // @rule writer-judging.5: from the rows as applied and every entry of
        // the log past them. (Planted mistakes M2r: no reset; M2: no fold;
        // M2c: a fold only up to the commit index; M2t: rows only.)
        if self.plant != Plant::M2r {
            self.reset_end();
        }
        if self.plant == Plant::M2 {
            return;
        }
        for e in tail {
            if self.plant == Plant::M2c && e.index > self.commit {
                break;
            }
            self.fold(e, self.plant == Plant::M2t);
        }
    }

    /// Puts one judged record in the open batch (E4's take). Returns its
    /// answer, its version and its number.
    fn put(&mut self, stamp: Stamp, ch: Option<&Change>, row: Judging<'_>, t: Take) -> (Ans, Version, u64) {
        let Judging { key, part, place, end } = row;
        let s = slot(part);
        // @rule slot-sequence.1: the next sequence, read from the log end.
        // (Planted mistake M1s: from the applied one.)
        let base = if self.plant == Plant::M1s { self.seq_a[ix(s)] } else { self.seq_e[ix(s)] };
        let seq = base + 1;
        self.seq_e[ix(s)] = seq;
        let v = Version { epoch: 0, seq };
        let (stream, number, floor) = match stamp {
            Stamp::Of(n) => n,
            // @rule stream-numbers.12: a hand-in goes in the slot leader's own
            // stream, 0, numbered by the slot sequence, which a gain builds
            // again. (Planted mistake s14: by a counter that starts again at
            // each term.)
            Stamp::Own => {
                let n = if self.plant == Plant::S14 {
                    self.own_count[ix(s)] += 1;
                    self.own_count[ix(s)]
                } else {
                    seq
                };
                (0, n, n)
            }
        };
        let mut r = Vec::new();
        let (ctype, kind) = match t {
            Take::Change { remove: true, .. } => (REMOVE, DATA),
            Take::Change { .. } => (UPDATE, DATA),
            _ => (UPDATE, NUMBER),
        };
        r.push(ctype | kind << 2);
        put_varint(&mut r, seq);
        r.extend_from_slice(&stream.to_le_bytes());
        put_varint(&mut r, number);
        put_varint(&mut r, floor);
        r.extend_from_slice(key);
        let ans = match t {
            Take::Change { whole, remove } => {
                let c = ch.expect("a data change has its change");
                put_varint(&mut r, len64(&c.path));
                for p in &c.path {
                    put_text(&mut r, p);
                }
                let mut value = Vec::new();
                if let ChangeKind::Set(val) = &c.kind {
                    put_value(&mut value, val);
                    r.extend_from_slice(&value);
                }
                let path: Vec<&[u8]> = c.path.iter().map(Vec::as_slice).collect();
                self.end_value(key, &path, (!remove).then_some(value.as_slice()));
                if let Some((v, h)) = end_after(end.1, whole, remove, v) {
                    self.set_end(key, v, h);
                }
                Ans { code: DONE, version: Some(v), current: None, skipped: false }
            }
            // @rule judged-writes.4 (G2): a remove of nothing logs a number
            // with no change; its answer is the row's version as it stands.
            Take::Nothing => {
                r.push(OUT_NOTHING);
                Ans { code: DONE, version: Some(end.0), current: None, skipped: false }
            }
            // client-sessions.7: a resend's refusal is logged, so a late copy
            // gets the same answer.
            Take::Refused { code, current } => {
                r.push(OUT_REFUSED);
                r.push(code);
                Ans { code, version: None, current, skipped: false }
            }
            // @rule stream-numbers.5: K-a logs a call's number in a record with
            // no change, the take record, in the step that takes the call.
            Take::Call => {
                r.push(OUT_TAKEN);
                SKIPPED
            }
            // @rule new:call.end: K-b's end record, a number with no change.
            Take::Ended => {
                r.push(OUT_ENDED);
                SKIPPED
            }
        };
        note(&mut self.table_e, s, (stream, number, floor), ans, At::Batch(self.open_no));
        put_varint(&mut self.open, len64(&r));
        self.open.extend_from_slice(&r);
        self.open_count += 1;
        self.open_places.push(if matches!(t, Take::Call | Take::Ended) { None } else { place });
        (ans, v, number)
    }

    /// A refusal on the row: outside the log for a first send, else logged.
    fn refuse(&mut self, ask: &Ask, row: Judging<'_>, code: u8, mark: u64, out: &mut Vec<AnswerOut>) -> Judged {
        let end = row.end;
        let current = (code == CONFLICT).then_some(end.0);
        let verdict = if code == CONFLICT { Verdict::Conflict(end.0) } else { Verdict::Refused(code) };
        if ask.copy == 0 {
            // @rule client-sessions.7: a first send's refusal is left out of
            // the log; it goes once the log end it was judged on commits.
            let at = self.rest();
            self.answer(ask, Ans { code, version: None, current, skipped: false }, at, out);
            return Judged { verdict, stamped: None, mark };
        }
        let num = (ask.stream, ask.number, ask.floor);
        let (ans, at, _) = self.put(Stamp::Of(num), None, row, Take::Refused { code, current });
        self.answer(ask, ans, At::Batch(self.open_no), out);
        Judged { verdict, stamped: Some(at), mark: ask.number }
    }

    /// E4's checks on one write past its stream, in `writer-judging.7`'s
    /// order: the shape, the version guard (unless `guard` is off), a remove
    /// of nothing. Returns the decision and the key's log-end facts.
    fn rules(&mut self, c: &Change, key: &[u8], guard: bool) -> (Decide, (Version, bool, Option<u32>)) {
        let whole = c.path.is_empty();
        let remove = matches!(c.kind, ChangeKind::Remove);
        // @rule shape-rule.2: a step `__proto__` is refused bad-key from the
        // path alone, before the key's facts are read.
        if c.path.iter().any(|s| s == b"__proto__") {
            return (Decide::Refuse(BAD_KEY), (Version::default(), false, None));
        }
        let (ve, pe, place, only_overlay) = self.facts(key, remove);
        if place.is_some_and(|p| self.places[ix(p)].va != ve) {
            self.tally.end_differs += 1;
        }
        if only_overlay {
            self.tally.overlay_only += 1;
        }
        let end = (ve, pe, place);
        // @rule shape-rule.2: a field write or remove on a row there, read
        // on its log-end value after shape-rule.3's check: bad-shape below
        // a text, a number or null or on an array by a name, `length` or an
        // index past its end; sparse-hole for an array's own item.
        let shape = |v: &[u8]| shape_refusal(v, &c.path, remove);
        // @rule writer-judging.7: the shape check before the guard.
        // @rule shape-rule.3: on a row there, a field write whose path steps
        // below bytes by a name at the log end is refused bad-shape.
        if !whole && !remove && pe && self.end_bytes(key).is_some_and(|v| below_bytes(v, &c.path)) {
            return (Decide::Refuse(BAD_SHAPE), end);
        }
        if let Some(code) = (!whole && pe).then(|| self.end_bytes(key).and_then(shape)).flatten() {
            return (Decide::Refuse(code), end);
        }
        // @rule judged-writes.6 (G3): a field write to a row not there is
        // refused absent-row. (Planted mistake G3: it is taken.)
        if !whole && !remove && !pe && self.plant != Plant::G3 {
            self.tally.absent += 1;
            return (Decide::Refuse(ABSENT_ROW), end);
        }
        // @rule judged-writes.1: the guard is tested at the log end; a
        // failed one is refused conflict with the row's current version.
        if let (true, Guard::Version(g)) = (guard, c.guard) {
            if g == Version::default() && ve == Version::default() {
                self.tally.never_written += 1;
            }
            if g != ve {
                self.tally.conflicts += 1;
                return (Decide::Refuse(CONFLICT), end);
            }
        }
        if remove && !pe {
            self.tally.nothing += 1;
            return (Decide::Nothing, end);
        }
        (Decide::Change { whole, remove }, end)
    }

    /// Whether a run of a call of `ask`'s stream to `k`'s partition is live
    /// in this term (taken, and its handler not yet ended), so that it makes
    /// `ask` wait.
    fn live_call(&self, ask: &Ask, k: &Key) -> bool {
        self.calls.iter().any(|(id, r)| {
            r.ended.is_none()
                && !r.cancelled
                && r.ask.stream == ask.stream
                && r.ask.body.key().is_some_and(|c| c.group == k.group && c.partition == k.partition)
                // Planted mistake s09, the first form: an ask made inside
                // the running call's own handler passes (decision E10).
                && !(self.plant == Plant::S09 && ask.inside == Some(*id))
        })
    }

    /// E2: the leader takes a call past its stream check.
    fn take_call(&mut self, ask: &Ask, key: &[u8], part: &[u8], mark: u64) -> Judged {
        // The stream option's kernel side (models/call-stream, "The
        // candidates"). K-a and K-a-gap take the call with a take record;
        // K-b-gap counts its number only at the call's end. The forms that
        // hold plug in here.
        let kb = match self.opt.kernel {
            Kernel::Ka | Kernel::Kag => false,
            Kernel::Kbg => true,
            k => panic!("the kernel side {k:?} is not built"),
        };
        self.tally.calls_taken += 1;
        let num = (ask.stream, ask.number, ask.floor);
        let row = Judging { key, part, place: None, end: (Version::default(), false) };
        let id = (ask.session, ask.link_ask);
        if kb {
            // @rule new:call.end: K-b's take logs no record and moves no
            // mark; the call's number counts only at its end, so a later ask
            // of the writer to the slot names it and is refused `gap` until
            // then (`stream-numbers.6`).
            // @rule new:call.cancel: a call taken past a running call's number
            // ends that run, as any ask taken does.
            self.cancel_by(ask);
            // @rule writer-judging.9, methods.1: the call goes up to the main
            // thread with no row, into this term's table of running calls.
            let r = Running { ask: ask.clone(), rests: Vec::new(), ended: None, cancelled: false, counted: false };
            self.calls.insert(id, r);
            self.up.push(id);
            return Judged { verdict: Verdict::Call, stamped: None, mark };
        }
        let (stamped, rests) = if self.plant == Plant::S03 {
            // Planted mistake s03: the number is kept only in memory: the
            // mark moves with no take record.
            note(&mut self.table_e, slot(part), num, SKIPPED, At::Batch(self.open_no));
            (None, Vec::new())
        } else {
            let (_, at, _) = self.put(Stamp::Of(num), None, row, Take::Call);
            (Some(at), vec![At::Batch(self.open_no)])
        };
        // @rule writer-judging.9, methods.1: the call goes up to the main
        // thread with no row, into this term's table of running calls.
        self.calls.insert(id, Running { ask: ask.clone(), rests, ended: None, cancelled: false, counted: true });
        self.up.push(id);
        Judged { verdict: Verdict::Call, stamped, mark: ask.number }
    }

    /// K-b: an ask of a stream taken with a number before below a running
    /// call's number, and a number above it, ends that run (models/
    /// call-stream's `CancelBy`).
    fn cancel_by(&mut self, ask: &Ask) {
        if self.opt.kernel != Kernel::Kbg {
            return;
        }
        let Some(k) = ask.body.key() else { return };
        let s = slot(&k.partition);
        for r in self.calls.values_mut() {
            let same = r.ask.stream == ask.stream && r.ask.body.key().is_some_and(|c| slot(&c.partition) == s);
            // @rule new:call.cancel: a live run of this term, not cancelled,
            // of the same stream, whose number lies between the ask's number
            // before and its number.
            if same && !r.cancelled && r.ended.is_none() && ask.before < r.ask.number && r.ask.number < ask.number {
                r.cancelled = true; // @rule new:call.cancel
            }
        }
    }

    /// K-b: the end of a run puts its call's end record in the open batch,
    /// if the take rule allows it at the log end: a record with no change
    /// that holds the call's stream and number, and moves the mark. Returns
    /// its judgement, or none if no record goes in.
    fn end_record(&mut self, id: CallId) -> Option<Judged> {
        let r = self.calls.get(&id)?;
        let ask = r.ask.clone();
        let k = ask.body.key().expect("a call taken by a group has a row");
        let (key, part) = (key_bytes(k), k.partition.clone());
        let mark = self.table_e.get(&(slot(&part), ask.stream)).map_or(0, |t| t.mark);
        // @rule new:call.end: only a run of this term, not cancelled, and only
        // if the take rule allows the call's number at the log end.
        if r.cancelled || ask.before > mark || ask.number <= mark {
            return None;
        }
        if self.plant == Plant::S03 {
            // Planted mistake s03, its K-b form: the number is kept only in
            // memory: the mark moves at the run's end with no end record.
            note(&mut self.table_e, slot(&part), (ask.stream, ask.number, ask.floor), SKIPPED, At::Batch(self.open_no));
            self.calls.get_mut(&id).expect("found above").counted = true;
            return None;
        }
        let row = Judging { key: &key, part: &part, place: None, end: (Version::default(), false) };
        // @rule new:call.end: the end record holds the call's stream and
        // number; it moves the mark.
        let (_, at, _) = self.put(Stamp::Of((ask.stream, ask.number, ask.floor)), None, row, Take::Ended);
        let r = self.calls.get_mut(&id).expect("found above");
        r.rests.push(At::Batch(self.open_no));
        r.counted = true;
        Some(Judged { verdict: Verdict::Ended, stamped: Some(at), mark: ask.number })
    }

    /// E3, one write of a hand-in from a run in this term's table: judged
    /// at the log end with only the guard it carries, in the slot leader's
    /// stream.
    fn judge_hand(&mut self, h: &HandIn, link: u64, c: &Change, out: &mut Vec<AnswerOut>) -> Judged {
        let key = key_bytes(&c.key);
        let part = c.key.partition.as_slice();
        let s = slot(part);
        let own = self.table_e.get(&(s, 0)).map_or(0, |t| t.mark);
        let mut stamp = Stamp::Own;
        if self.plant == Plant::S04 {
            // Planted mistake s04: the hand-in carries its call's stream and
            // number and meets the take rule (models/call-stream's s04).
            if let Some(r) = self.calls.get(&h.call) {
                let (st, n, before, floor) = (r.ask.stream, r.ask.number, r.ask.before, r.ask.floor);
                let mark = self.table_e.get(&(s, st)).map_or(0, |t| t.mark);
                if n <= mark {
                    // The call's number is in the log (K-a's take record, or
                    // an earlier hand-in under K-b): a repeat, dropped.
                    let o = self.hand_out(h, link, SKIPPED);
                    let at = self.rest();
                    self.send(o, at, false, out);
                    return Judged { verdict: Verdict::Repeat, stamped: None, mark };
                }
                if self.opt.kernel == Kernel::Kbg && before <= mark {
                    // K-b: the call's number is not in the log yet, so the
                    // write is taken under it, and moves the mark.
                    stamp = Stamp::Of((st, n, floor));
                }
            }
        }
        // @rule writer-judging.9: only the guard the write carries. (Planted
        // mistake M5: not even that.)
        let (d, (ve, pe, place)) = self.rules(c, &key, self.plant != Plant::M5);
        let row = Judging { key: &key, part, place, end: (ve, pe) };
        let (verdict, ans, take) = match d {
            Decide::Refuse(code) => {
                // A hand-in is a first send, never sent again: its refusal
                // stays out of the log and rests on its judged log end.
                let current = (code == CONFLICT).then_some(ve);
                let verdict = if code == CONFLICT { Verdict::Conflict(ve) } else { Verdict::Refused(code) };
                let o = self.hand_out(h, link, Ans { code, version: None, current, skipped: false });
                let at = self.rest();
                self.send(o, at, false, out);
                return Judged { verdict, stamped: None, mark: own };
            }
            Decide::Nothing => (Verdict::Nothing(ve), None, Take::Nothing),
            Decide::Change { whole, remove } => {
                (Verdict::Taken(Version::default()), Some(c), Take::Change { whole, remove })
            }
        };
        let (a, at, n) = self.put(stamp, ans, row, take);
        if let Some(r) = self.calls.get_mut(&h.call) {
            r.rests.push(At::Batch(self.open_no));
        }
        let o = self.hand_out(h, link, a);
        self.send(o, At::Batch(self.open_no), false, out);
        let verdict = if matches!(verdict, Verdict::Taken(_)) { Verdict::Taken(at) } else { verdict };
        Judged { verdict, stamped: Some(at), mark: n }
    }

    /// Calls whose handler ended and whose run's records have all committed
    /// answer now (`writer-judging.10`). (Planted mistake s15: at the
    /// handler's end.)
    fn answer_calls(&mut self, out: &mut Vec<AnswerOut>) {
        let commit = self.commit;
        let early = self.plant == Plant::S15;
        let due: Vec<CallId> = self
            .calls
            .iter()
            .filter(|(_, r)| {
                // @rule writer-judging.10: the run ended, was not cancelled,
                // and its call's number is in the log (its take or end
                // record), with every record of it committed.
                r.ended.is_some()
                    && !r.cancelled
                    && r.counted
                    && (early || r.rests.iter().all(|a| matches!(a, At::Index(i) if *i <= commit)))
            })
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            let r = self.calls.remove(&id).expect("found above");
            let (code, result) = r.ended.expect("ended");
            let mut o = ModelPath::out(&r.ask, Ans { code, version: None, current: None, skipped: false });
            o.answer.result = result;
            out.push(o);
        }
    }

    /// Saves a place as the main thread last took it, before its first edit
    /// since the last take (R13).
    fn touch(&mut self, p: u32) {
        if !self.saved.contains_key(&p) {
            let pl = &self.places[ix(p)];
            let s = Saved { key: pl.key.clone(), va: pl.va, pa: pl.pa, bytes: pl.bytes.clone() };
            self.saved.insert(p, Some(s));
        }
    }

    /// A notice for the open window (E7). (Planted mistake M7: while
    /// something listens, the first notice of each window is dropped.)
    fn notice(&mut self, p: u32, remove: bool, same: bool) {
        if self.listening && self.plant == Plant::M7 && !self.dropped_notice {
            self.dropped_notice = true;
            return;
        }
        let pl = &self.places[ix(p)];
        // @rule row-store.4: a notice carries the row's bytes only while
        // something listens.
        let bytes = (self.listening && !remove && !same).then(|| pl.bytes.clone());
        self.window.push(Notice { row: p, version: pl.va, remove, same, bytes, before: None });
    }

    /// A new key takes a place: a free one if the free list holds one, else
    /// a new one. On a leader its log-end facts come from the overlay
    /// (planted mistake X1: from this record).
    fn place_for(&mut self, key: &[u8], v: Version, leads: bool) -> u32 {
        let from = self.overlay.remove(key);
        self.gone.remove(key);
        let (ve, pe) = match from {
            Some(o) if leads && self.plant != Plant::X1 => o,
            _ => (v, true),
        };
        let fresh = Place { key: key.to_vec(), va: v, ve, pa: true, pe, bytes: Vec::new(), vacant: false };
        let p = match self.free.pop() {
            Some(p) => {
                self.touch(p);
                self.tally.places_given += 1;
                self.places[ix(p)] = fresh;
                p
            }
            None => {
                let p = len32(&self.places);
                self.places.push(fresh);
                self.saved.insert(p, None);
                p
            }
        };
        if !self.index.contains_key(key) {
            self.index.insert(key.to_vec(), p);
        }
        p
    }

    /// Whether a judged record not yet applied names a place: its log-end
    /// facts differ from its applied ones, or the judge's parts, the batch
    /// proposed or the open batch name it.
    fn named(&self, p: u32) -> bool {
        let pl = &self.places[ix(p)];
        let some = Some(p);
        pl.ve != pl.va
            || pl.pe != pl.pa
            || self.open_places.contains(&some)
            || self.proposed.as_ref().is_some_and(|(_, ps)| ps.contains(&some))
            || self.parts.iter().any(|x| x.places.contains(&some))
    }

    /// The free list, in the model only (`row-store.7`, slice 3): a removed
    /// row's place goes to another key only once nothing judged against it
    /// waits to be applied and the main thread has taken the window that
    /// told of the remove. Slice 1 has no cut, so the rule's third clause
    /// holds. (Planted mistake M4: the place goes while a judged record
    /// names it.)
    fn free_places(&mut self) {
        for (p, i) in core::mem::take(&mut self.freeing) {
            let pl = &self.places[ix(p)];
            if pl.pa || pl.vacant {
                continue;
            }
            if self.taken < i {
                self.freeing.push((p, i));
                continue;
            }
            // @rule row-store.7
            if self.plant != Plant::M4 && self.named(p) {
                if self.held.insert((p, i)) {
                    self.tally.places_held += 1;
                }
                self.freeing.push((p, i));
                continue;
            }
            let (key, va) = (pl.key.clone(), pl.va);
            self.places[ix(p)].vacant = true;
            if self.index.get(&key) == Some(&p) {
                self.index.remove(&key);
            }
            self.gone.insert(key, va);
            self.free.push(p);
        }
    }

    /// Applies one record (E7, E11).
    fn apply_rec(&mut self, r: &Rec<'_>, hint: Option<Option<u32>>, index: u64) {
        let s = slot(r.part);
        self.seq_a[ix(s)] = self.seq_a[ix(s)].max(r.seq);
        // The parts name the place; else the key index finds it. (Planted
        // mistake X2: a new key's second record skips the key index.)
        let whole_set = matches!(&r.body, Body::Change { path, .. } if path.is_empty()) && r.ctype != REMOVE;
        let place = match hint {
            Some(Some(p)) => Some(p),
            Some(None) if self.plant == Plant::X2 && whole_set => None,
            _ => self.index.get(r.key).copied(),
        };
        let before = self.applied_of(r.key, place);
        note(&mut self.table_a, s, (r.stream, r.number, r.floor), ModelPath::ans_of(r, before), At::Index(index));
        let Body::Change { path, value } = &r.body else { return };
        let v = Version { epoch: 0, seq: r.seq };
        let leads = self.lt.is_some();
        let (whole, remove) = (path.is_empty(), r.ctype == REMOVE);
        let p = match place {
            Some(p) => p,
            None if whole_set => self.place_for(r.key, v, leads),
            None => return,
        };
        // A field write, a field remove or a remove of a row not there
        // changes nothing: not even its version moves.
        if !self.places[ix(p)].pa && !whole_set {
            return;
        }
        self.touch(p);
        let pl = &mut self.places[ix(p)];
        let mut same = false;
        match (whole, remove, value) {
            (true, false, Some(b)) => {
                // A row there whose whole value is the value set, by
                // `Object.is`, is left as it was (SHAPES 10.6).
                same = pl.pa && set_at(&pl.bytes, &[], b).is_none();
                pl.bytes = b.to_vec();
                pl.pa = true;
            }
            (true, true, _) => {
                pl.pa = false;
                pl.bytes.clear();
            }
            (false, false, Some(b)) => match set_at(&pl.bytes, path, b) {
                Some(nb) => pl.bytes = nb,
                None => same = true,
            },
            (false, true, _) => match remove_at(&pl.bytes, path) {
                Some(nb) => pl.bytes = nb,
                None => same = true,
            },
            (_, false, None) => unreachable!("an update carries its value"),
        }
        // @rule fold-all.1: the version moves even when the value does not.
        pl.va = v;
        // A follower keeps no log-end facts apart.
        if !leads {
            pl.ve = pl.va;
            pl.pe = pl.pa;
        }
        self.notice(p, whole && remove, same);
        if whole && remove && self.free_on {
            self.freeing.push((p, index));
        }
    }
}

/// The answer the stream table keeps for a call's number: a copy of a call
/// taken that comes again answers `skipped`.
const SKIPPED: Ans = Ans { code: DONE, version: None, current: None, skipped: true };

/// What E4 decides for one write past its stream.
#[derive(Clone, Copy, Debug)]
enum Decide {
    Refuse(u8),
    Nothing,
    Change { whole: bool, remove: bool },
}

/// The log-end facts a change leaves, or `None` when it changes nothing:
/// a field write or a remove of a row not there.
fn end_after(here: bool, whole: bool, remove: bool, v: Version) -> Option<(Version, bool)> {
    match (whole, remove) {
        (true, false) => Some((v, true)),
        (true, true) | (false, _) => here.then_some((v, !(whole && remove))),
    }
}

impl Plantable for ModelPath {
    /// The page's plants. A kernel plant (`Plant::RuleOff`) switches a rule
    /// marker the model's path has none of, so it is refused by name: no
    /// run of this path passes with a rule never switched off.
    fn set_plant(&mut self, p: Plant) {
        if let Plant::RuleOff(id) = p {
            panic!("the model's path: {id} is a kernel plant, a rule switched off in the kernel; it runs on --path kernel only");
        }
        self.plant = p;
    }

    fn carry_from(&mut self, old: &ModelPath) {
        // Planted mistake X7 counts the field writes a copy applies from the
        // log's bytes over all its lives: one life of a 400-tick seed holds
        // fewer than 97.
        self.byte_fields = old.byte_fields;
    }

    fn set_free_list(&mut self, on: bool) {
        self.free_on = on;
    }

    fn set_call_table(&mut self, on: bool) {
        self.table_on = on;
    }
}

impl Path for ModelPath {
    fn new_copy(server: u32, group: u32, opt: StreamOption) -> ModelPath {
        ModelPath {
            server,
            group,
            opt,
            plant: Plant::None,
            lt: None,
            commit: 0,
            applied: 0,
            places: Vec::new(),
            index: BTreeMap::new(),
            overlay: BTreeMap::new(),
            end_vals: BTreeMap::new(),
            seq_a: vec![0; 2],
            seq_e: vec![0; 2],
            table_a: BTreeMap::new(),
            table_e: BTreeMap::new(),
            time_a: 0,
            time_e: 0,
            end_index: 0,
            parts: VecDeque::new(),
            open: Vec::new(),
            open_count: 0,
            open_places: Vec::new(),
            proposed: None,
            open_no: 0,
            waits: Vec::new(),
            byte_fields: 0,
            tally: PathTally::default(),
            calls: BTreeMap::new(),
            up: Vec::new(),
            own_count: vec![0; 2],
            taken: 0,
            window: Vec::new(),
            listening: false,
            listen_next: None,
            saved: BTreeMap::new(),
            dropped_notice: false,
            free_on: false,
            table_on: true,
            freeing: Vec::new(),
            free: Vec::new(),
            gone: BTreeMap::new(),
            held: BTreeSet::new(),
        }
    }

    fn judge(&mut self, ask: &Ask, out: &mut Vec<AnswerOut>) -> Judged {
        let k = ask.body.key().expect("a root call is never judged by a group's kernel");
        let key = key_bytes(k);
        let part = k.partition.as_slice();
        let s = slot(part);
        // @rule stream-numbers.4: the mark at the log end. (Planted mistake
        // M1m: the applied one.)
        let table = if self.plant == Plant::M1m { &self.table_a } else { &self.table_e };
        let stream = table.get(&(s, ask.stream));
        let mark = stream.map_or(0, |t| t.mark);
        // @rule stream-numbers.8 (the model's `new:call.table`): a copy of a
        // call whose run is live in this term (taken, not ended, not
        // cancelled) waits for that run's answer, which goes to the latest
        // copy (models/call-stream's `TableOn`).
        // Only the answer's way back changes; the run keeps what it was
        // taken with. With the table dial off (`Config::call_table`) this
        // check is skipped and nothing else changes: the copy falls to the
        // repeat check below.
        let live = if self.table_on { self.calls.get_mut(&(ask.session, ask.link_ask)) } else { None };
        if let Some(r) = live {
            if ask.body.is_call() && r.ended.is_none() && !r.cancelled && r.ask.number == ask.number {
                if ask.copy > r.ask.copy {
                    r.ask.copy = ask.copy;
                    r.ask.origin = ask.origin;
                    r.ask.reply = ask.reply;
                    r.ask.relayed = ask.relayed;
                }
                return Judged { verdict: Verdict::Waits, stamped: None, mark };
            }
        }
        if ask.number <= mark {
            // @rule stream-numbers.7, stream-numbers.8: a repeat is never
            // judged again. It gets its first answer once that has
            // committed, or `skipped` once the answer is no longer kept.
            // (Planted mistake s10: a kept answer goes at once.)
            let kept = stream.and_then(|t| t.answers.get(&ask.number)).copied();
            self.tally.repeats += 1;
            match kept {
                Some(k) => {
                    if matches!(k.at, At::Batch(_)) || matches!(k.at, At::Index(i) if i > self.commit) {
                        self.tally.repeats_tail += 1;
                    }
                    if self.plant == Plant::S10 {
                        out.push(ModelPath::out(ask, k.ans));
                    } else {
                        self.answer(ask, k.ans, k.at, out);
                    }
                }
                None => {
                    let at = self.rest();
                    let a = Ans { code: DONE, version: None, current: None, skipped: true };
                    self.answer(ask, a, at, out);
                }
            }
            return Judged { verdict: Verdict::Repeat, stamped: None, mark };
        }
        if ask.before > mark {
            // @rule stream-numbers.6: refused gap, at once; nothing changes.
            self.tally.gaps += 1;
            out.push(ModelPath::out(ask, Ans { code: GAP, version: None, current: None, skipped: false }));
            return Judged { verdict: Verdict::Gap, stamped: None, mark };
        }
        // @rule stream-numbers.16: under K-a-gap a later ask of a writer to a
        // partition while a run of that writer's call to it is live in this
        // term is refused retry (`route-smart.2`), at once; nothing changes,
        // and the writer sends it again. (Planted mistake s19: no retry.)
        if self.opt.kernel == Kernel::Kag && self.plant != Plant::S19 && self.live_call(ask, k) {
            out.push(ModelPath::out(ask, Ans { code: RETRY, version: None, current: None, skipped: false }));
            return Judged { verdict: Verdict::Retry, stamped: None, mark };
        }
        let c = match &ask.body {
            AskBody::Call(_) => return self.take_call(ask, &key, part, mark),
            AskBody::Write(c) => c,
        };
        let (d, (ve, pe, place)) = self.rules(c, &key, true);
        let row = Judging { key: &key, part, place, end: (ve, pe) };
        let num = (ask.stream, ask.number, ask.floor);
        let j = match d {
            Decide::Refuse(code) => self.refuse(ask, row, code, mark, out),
            Decide::Nothing => {
                // @rule judged-writes.4 (G2): a remove of nothing. (Planted
                // mistake G2: it appends nothing.)
                if self.plant == Plant::G2 {
                    let at = self.rest();
                    self.answer(ask, Ans { code: DONE, version: Some(ve), current: None, skipped: false }, at, out);
                    return Judged { verdict: Verdict::Nothing(ve), stamped: None, mark };
                }
                let (ans, at, _) = self.put(Stamp::Of(num), None, row, Take::Nothing);
                self.answer(ask, ans, At::Batch(self.open_no), out);
                Judged { verdict: Verdict::Nothing(ve), stamped: Some(at), mark: ask.number }
            }
            Decide::Change { whole, remove } => {
                let (ans, at, _) = self.put(Stamp::Of(num), Some(c), row, Take::Change { whole, remove });
                self.answer(ask, ans, At::Batch(self.open_no), out);
                Judged { verdict: Verdict::Taken(at), stamped: Some(at), mark: ask.number }
            }
        };
        // @rule new:call.cancel: an ask taken into the log past a running
        // call's number ends that run (K-b).
        if j.logged() {
            self.cancel_by(ask);
        }
        j
    }

    fn hand_in(&mut self, h: &HandIn, out: &mut Vec<AnswerOut>) -> Vec<Judged> {
        // @rule stream-numbers.13: a hand-in is dropped if this copy does not
        // lead, or its call is not in this term's table of running calls.
        // (Planted mistake X4: it is judged all the same while the copy
        // leads.)
        // @rule new:hand.late (its K-b half, which no ledger record holds):
        // so is a K-b run's that was cancelled.
        let known = self.calls.get(&h.call).is_some_and(|r| !r.cancelled);
        if self.lt.is_none() || !(known || self.plant == Plant::X4) {
            let mut js = Vec::new();
            for (link, _) in &h.changes {
                self.tally.hands_dropped += 1;
                let o = self.hand_out(h, *link, Ans { code: UNKNOWN, version: None, current: None, skipped: false });
                out.push(o);
                js.push(Judged { verdict: Verdict::Dropped, stamped: None, mark: 0 });
            }
            return js;
        }
        let mut js = Vec::new();
        for (link, c) in &h.changes {
            js.push(self.judge_hand(h, *link, c, out));
        }
        let end = match &h.outcome {
            HandOutcome::Goes => None,
            HandOutcome::Ends(v) => Some((DONE, Some(v.clone()))),
            HandOutcome::Threw => Some((THREW, None)),
        };
        if let Some(e) = end {
            // @rule new:call.end: K-b's run ends with its call's end record.
            if self.opt.kernel == Kernel::Kbg {
                js.extend(self.end_record(h.call));
            }
            if let Some(r) = self.calls.get_mut(&h.call) {
                r.ended = Some(e);
                self.answer_calls(out);
            }
        }
        js
    }

    fn take(&mut self) -> Taken {
        let lt = self.lt.unwrap_or(0);
        let ups = core::mem::take(&mut self.up);
        let calls = ups
            .iter()
            .filter_map(|id| self.calls.get(id))
            .map(|r| CallUp { ask: r.ask.clone(), group: self.group, term: lt })
            .collect();
        let notices = core::mem::take(&mut self.window);
        let records = len64(&notices);
        let t = Taken { notices, records, listened: self.listening, again: Vec::new(), calls };
        // @rule row-store.4: a listener's switch takes effect at the take.
        if let Some(on) = self.listen_next.take() {
            self.listening = on;
        }
        self.taken = self.applied;
        self.saved.clear();
        self.dropped_notice = false;
        t
    }

    fn taken(&self) -> u64 {
        self.taken
    }

    fn read(&self, key: &Key) -> Option<(Version, Vec<u8>)> {
        let kb = key_bytes(key);
        let p = *self.index.get(&kb)?;
        // @rule row-store.3: a read shows the row as of the main thread's
        // last take. (Planted mistake M6: as applied now.)
        if self.plant != Plant::M6 {
            if let Some(sv) = self.saved.get(&p) {
                return match sv {
                    Some(sv) if sv.key == kb && sv.pa => Some((sv.va, sv.bytes.clone())),
                    _ => None,
                };
            }
        }
        let pl = &self.places[ix(p)];
        pl.pa.then(|| (pl.va, pl.bytes.clone()))
    }

    fn read_pass(&self, f: &mut NumberedVisit<'_>) {
        for (i, pl) in self.places.iter().enumerate() {
            let row = u32::try_from(i).expect("a row number");
            match self.saved.get(&row) {
                Some(Some(sv)) if sv.pa => f(row, &sv.key, sv.va, &sv.bytes),
                Some(_) => {}
                None if pl.pa => f(row, &pl.key, pl.va, &pl.bytes),
                None => {}
            }
        }
    }

    fn key_at(&self, row: u32) -> Option<Vec<u8>> {
        match self.saved.get(&row) {
            Some(Some(sv)) => Some(sv.key.clone()),
            Some(None) => None,
            None => self.places.get(ix(row)).map(|pl| pl.key.clone()),
        }
    }

    fn listen(&mut self, on: bool) {
        self.listen_next = Some(on);
    }

    fn batch(&mut self, clock: u64) -> Option<Vec<u8>> {
        if self.open_count == 0 {
            return None;
        }
        // @rule writer-time.3: writer time never goes back: the larger of the
        // clock and the last time at the log end.
        self.time_e = self.time_e.max(clock);
        let mut b = Vec::with_capacity(12 + self.open.len());
        b.extend_from_slice(&self.time_e.to_le_bytes());
        b.extend_from_slice(&self.open_count.to_le_bytes());
        b.append(&mut self.open);
        self.open_count = 0;
        self.proposed = Some((b.clone(), core::mem::take(&mut self.open_places)));
        // The batch sealed keeps its number; the next open batch takes the
        // next.
        self.open_no += 1;
        Some(b)
    }

    fn appended(&mut self, index: u64, term: u64) {
        // @rule row-store.2: the parts are tied to the entry this copy
        // appended in its current term.
        let Some((batch, places)) = self.proposed.take() else {
            self.end_index = index;
            return;
        };
        self.parts.push_back(Parts { index, term, batch, places });
        self.end_index = index;
        // What rests on the batch sealed now rests on its entry; what was
        // judged into the open batch since its seal stays on the open batch.
        let sealed = At::Batch(self.open_no - 1);
        for w in &mut self.waits {
            if w.at == sealed {
                w.at = At::Index(index);
            }
        }
        for s in self.table_e.values_mut() {
            for k in s.answers.values_mut() {
                if k.at == sealed {
                    k.at = At::Index(index);
                }
            }
        }
        for r in self.calls.values_mut() {
            for a in &mut r.rests {
                if *a == sealed {
                    *a = At::Index(index);
                }
            }
        }
    }

    fn dropped(&mut self, target: Option<u32>, tail: &[LogEntry], out: &mut Vec<AnswerOut>) {
        // @rule writer-judging.11: each answer that rests on the dropped
        // batch goes now. A plain write's is refused with the transfer's
        // target (`raft-leader-transfer.2`): a taken write, a resend's
        // logged refusal, a remove of nothing, a first send's refusal or a
        // `skipped` judged on the batch's log end, and a repeat whose kept
        // answer is in it. A call's copy and a handed-in write answer
        // `unknown`. Answers resting on entries already appended wait on.
        // Then the log-end changes are built again as at a gain. (Planted
        // mistake D1: they are kept.)
        self.proposed = None;
        let (gone, kept): (Vec<Wait>, Vec<Wait>) = self.waits.drain(..).partition(|w| matches!(w.at, At::Batch(_)));
        self.waits = kept;
        for w in &gone {
            out.push(if w.plain { ModelPath::moved(&w.out, target) } else { ModelPath::unknown(&w.out) });
        }
        // @rule writer-judging.11: the calls it took, and those whose
        // hand-in it held, answer `unknown` and leave the table: their
        // later hand-ins are dropped.
        let dead: Vec<CallId> = self
            .calls
            .iter()
            .filter(|(_, r)| r.rests.iter().any(|a| matches!(a, At::Batch(_))))
            .map(|(id, _)| *id)
            .collect();
        for id in dead {
            let r = self.calls.remove(&id).expect("found above");
            out.push(ModelPath::unknown(&ModelPath::out(&r.ask, SKIPPED)));
            self.up.retain(|x| *x != id);
        }
        // @rule writer-judging.11: the open batch's records, judged after
        // the seal on the dropped batch's log end, go with it: their answers
        // went above (DESIGN 2.7). They go with the rule's plant D1 too, as
        // on the kernel's path.
        self.open.clear();
        self.open_count = 0;
        self.open_places.clear();
        if self.plant == Plant::D1 {
            return;
        }
        self.overlay.clear();
        self.rebuild(tail);
    }

    fn committed(&mut self, c: u64, out: &mut Vec<AnswerOut>) {
        // @rule writer-judging.10: an answer leaves only once its entry has
        // committed; E6: after any change of leadership in the same `Ready`.
        self.commit = self.commit.max(c);
        let commit = self.commit;
        let (due, kept): (Vec<Wait>, Vec<Wait>) =
            self.waits.drain(..).partition(|w| matches!(w.at, At::Index(i) if i <= commit));
        self.waits = kept;
        out.extend(due.into_iter().map(|w| w.out));
        self.answer_calls(out);
    }

    fn apply(&mut self, e: &LogEntry) -> u32 {
        assert_eq!(e.index, self.applied + 1, "copy {} group {} applies out of order", self.server, self.group);
        self.applied = e.index;
        if e.data.is_empty() {
            return 0;
        }
        if self.free_on {
            self.free_places();
        }
        while self.parts.front().is_some_and(|p| p.index < e.index) {
            self.parts.pop_front();
        }
        // @rule row-store.2, row-store.9: from the parts only for an entry
        // this copy appended in its current term; else from the log's bytes.
        // (Planted mistake M3: parts kept across a lost leadership are used
        // by index.)
        let mine = self.parts.front().is_some_and(|p| {
            p.index == e.index && (self.plant == Plant::M3 || (self.lt == Some(e.term) && p.term == e.term))
        });
        let parts = if mine { self.parts.pop_front() } else { None };
        let (time, recs, hints) = match &parts {
            Some(p) => {
                let (t, r) = read_batch(&p.batch);
                (t, r, Some(p.places.as_slice()))
            }
            None => {
                let (t, r) = read_batch(&e.data);
                (t, r, None)
            }
        };
        if hints.is_some() {
            self.tally.from_parts += 1;
        } else if self.lt.is_some() {
            self.tally.earlier_from_bytes += 1;
        }
        self.time_a = self.time_a.max(time);
        let n = len32(&recs);
        for (j, r) in recs.iter().enumerate() {
            if hints.is_none() && matches!(&r.body, Body::Change { path, value: Some(_) } if !path.is_empty()) {
                self.byte_fields += 1;
                // Planted mistake X7: the apply from bytes drops every 97th
                // field write.
                if self.plant == Plant::X7 && self.byte_fields.is_multiple_of(97) {
                    continue;
                }
            }
            let hint = hints.map(|h| h[j]);
            self.apply_rec(r, hint, e.index);
        }
        n
    }

    fn gained(&mut self, term: u64, tail: &[LogEntry]) {
        // @rule writer-judging.5: before any judgement, the log-end state is
        // built again from the applied state and the whole tail.
        self.rebuild(tail);
        self.lt = Some(term);
    }

    fn lost(&mut self, out: &mut Vec<AnswerOut>) {
        // @rule writer-judging.3: a deposed leader answers `unknown`.
        // (Planted mistake X6: it answers what it would have.)
        self.lt = None;
        for w in self.waits.drain(..) {
            out.push(if self.plant == Plant::X6 { w.out } else { ModelPath::unknown(&w.out) });
        }
        // E9: this term's table of running calls goes; each call waiting on
        // it is told `unknown`.
        for (_, r) in core::mem::take(&mut self.calls) {
            out.push(ModelPath::unknown(&ModelPath::out(&r.ask, SKIPPED)));
        }
        self.up.clear();
        self.open.clear();
        self.open_count = 0;
        self.open_places.clear();
        self.proposed = None;
        self.table_e.clear();
        self.end_index = 0;
        // ROWSTORE part 6: the judged tail's state goes. (Planted mistakes
        // M3: the parts are kept; X3: the overlay is kept.)
        if self.plant != Plant::M3 {
            self.parts.clear();
        }
        if self.plant != Plant::X3 {
            self.overlay.clear();
        }
    }

    fn cut(&mut self, _from: u64) {
        // E10: no row changes. A follower holds no parts and no overlay.
    }

    fn applied(&self) -> u64 {
        self.applied
    }

    fn rows(&self, f: &mut RowVisit<'_>) {
        // Walked by place, so a key with two places shows twice.
        for p in &self.places {
            if p.pa {
                f(&p.key, p.va, &p.bytes);
            }
        }
    }

    fn table(&self, f: &mut dyn FnMut(TableItem)) {
        for (s, seq) in self.seq_a.iter().enumerate() {
            f(TableItem::Seq { slot: u32::from(s == 1), seq: *seq });
        }
        for ((slot, stream), t) in &self.table_a {
            f(TableItem::Mark { slot: *slot, stream: *stream, mark: t.mark });
            for (n, k) in &t.answers {
                let At::Index(index) = k.at else { unreachable!("an applied answer has its entry") };
                let a = k.ans;
                f(TableItem::Kept {
                    slot: *slot,
                    stream: *stream,
                    number: *n,
                    code: a.code,
                    version: a.version,
                    current: a.current,
                    index,
                });
            }
        }
        f(TableItem::Time(self.time_a));
    }

    fn log_end(&self, f: &mut dyn FnMut(EndItem)) {
        // A key's `overlay` mark says it had no row fact applied: a key the
        // free list took the place of had one, its remove.
        for p in self.places.iter().filter(|p| !p.vacant) {
            f(EndItem::Row { key: p.key.clone(), version: p.ve, here: p.pe, overlay: false });
        }
        for (k, v) in self.gone.iter().filter(|(k, _)| !self.overlay.contains_key(*k)) {
            f(EndItem::Row { key: k.clone(), version: *v, here: false, overlay: false });
        }
        for (k, (v, h)) in &self.overlay {
            f(EndItem::Row { key: k.clone(), version: *v, here: *h, overlay: !self.gone.contains_key(k) });
        }
        for (s, seq) in self.seq_e.iter().enumerate() {
            f(EndItem::Seq { slot: u32::from(s == 1), seq: *seq });
        }
        for ((slot, stream), t) in &self.table_e {
            f(EndItem::Mark { slot: *slot, stream: *stream, mark: t.mark });
            for (n, k) in &t.answers {
                let index = match k.at {
                    At::Batch(_) => 0,
                    At::Index(i) => i,
                };
                let a = k.ans;
                f(EndItem::Kept {
                    slot: *slot,
                    stream: *stream,
                    number: *n,
                    code: a.code,
                    version: a.version,
                    current: a.current,
                    index,
                });
            }
        }
        f(EndItem::Time(self.time_e));
    }

    fn tally(&self) -> PathTally {
        self.tally
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lead::{Call, Method};

    fn enc(v: &Val) -> Vec<u8> {
        let mut b = Vec::new();
        put_value(&mut b, v);
        b
    }

    fn obj(fs: &[(&str, Val)]) -> Val {
        Val::Obj(fs.iter().map(|(k, v)| (k.as_bytes().to_vec(), v.clone())).collect())
    }

    const F: &[u8] = b"f";
    const G: &[u8] = b"g";
    const U: &[u8] = b"u";

    #[test]
    fn a_new_field_goes_after_the_others() {
        let row = enc(&obj(&[("g", Val::Int(1))]));
        let got = set_at(&row, &[F], &enc(&Val::Int(2))).unwrap();
        assert_eq!(got, enc(&obj(&[("g", Val::Int(1)), ("f", Val::Int(2))])));
        let got = set_at(&got, &[G], &enc(&Val::Int(3))).unwrap();
        assert_eq!(got, enc(&obj(&[("g", Val::Int(3)), ("f", Val::Int(2))])), "in place");
    }

    #[test]
    fn undefined_to_a_missing_field_writes_nothing() {
        let row = enc(&obj(&[("g", Val::Int(1))]));
        assert_eq!(set_at(&row, &[F], &enc(&Val::Undef)), None);
        assert_eq!(set_at(&enc(&Val::Int(4)), &[F, U], &enc(&Val::Undef)), None, "through a scalar");
        let kept = set_at(&row, &[G], &enc(&Val::Undef)).unwrap();
        assert_eq!(kept, enc(&obj(&[("g", Val::Undef)])), "a field set to undefined is kept");
    }

    #[test]
    fn a_parent_that_is_not_an_object_becomes_a_clean_one() {
        let row = enc(&obj(&[("f", Val::Text(b"ab".to_vec()))]));
        let got = set_at(&row, &[F, U], &enc(&Val::Int(1))).unwrap();
        assert_eq!(got, enc(&obj(&[("f", obj(&[("u", Val::Int(1))]))])));
        let got = set_at(&enc(&Val::Null), &[F], &enc(&Val::Int(1))).unwrap();
        assert_eq!(got, enc(&obj(&[("f", Val::Int(1))])));
    }

    #[test]
    fn removes_follow_the_laws() {
        let row = enc(&obj(&[("f", Val::Undef), ("g", obj(&[("u", Val::Null)]))]));
        assert_eq!(remove_at(&row, &[F]), None, "a field that holds undefined");
        assert_eq!(remove_at(&row, &[b"h"]), None, "a missing field");
        assert_eq!(remove_at(&enc(&Val::Int(3)), &[F]), None, "not an object");
        assert_eq!(remove_at(&row, &[G, U]).unwrap(), enc(&obj(&[("f", Val::Undef), ("g", obj(&[]))])));
    }

    #[test]
    fn ints_go_zigzag() {
        assert_eq!(enc(&Val::Int(-1)), [T_INT, 1]);
        assert_eq!(enc(&Val::Int(1)), [T_INT, 2]);
        assert_eq!(enc(&Val::Int(i32::MIN)), [T_INT, 0xff, 0xff, 0xff, 0xff, 0x0f]);
    }

    fn ask(n: u64, k: &str, kind: ChangeKind) -> Ask {
        let key = Key { group: 0, partition: k.as_bytes().to_vec(), row: None };
        Ask {
            group: 0,
            origin: 3,
            reply: 3,
            relayed: false,
            session: 9,
            link_ask: n,
            copy: 0,
            writer: crate::lead::Writer::Session(9),
            inside: None,
            stream: 9,
            number: n,
            before: n - 1,
            floor: n,
            body: AskBody::Write(Change { key, path: Vec::new(), kind, guard: Guard::None }),
        }
    }

    /// The leader judges one ask and appends it at `index`; the entry.
    fn logged(l: &mut ModelPath, a: &Ask, index: u64) -> LogEntry {
        let mut out = Vec::new();
        let j = l.judge(a, &mut out);
        let data = l.batch(index).unwrap_or_else(|| panic!("no batch: {j:?}"));
        l.appended(index, 1);
        LogEntry { index, term: 1, data }
    }

    fn key(k: &str) -> Key {
        Key { group: 0, partition: k.as_bytes().to_vec(), row: None }
    }

    #[test]
    fn a_read_shows_the_row_as_of_the_last_take() {
        for plant in [Plant::None, Plant::M6] {
            let mut l = ModelPath::new_copy(0, 0, StreamOption::CONTROL);
            l.set_plant(plant);
            l.gained(1, &[]);
            let e1 = logged(&mut l, &ask(1, "a", ChangeKind::Set(Val::Int(1))), 1);
            let _ = l.apply(&e1);
            let _ = l.take();
            let e2 = logged(&mut l, &ask(2, "a", ChangeKind::Set(Val::Int(2))), 2);
            let _ = l.apply(&e2);
            let v = l.read(&key("a")).map(|r| r.0.seq);
            assert_eq!(v, Some(if plant == Plant::M6 { 2 } else { 1 }), "{plant:?}");
            let t = l.take();
            assert_eq!(t.notices.len(), 1);
            assert_eq!(l.read(&key("a")).map(|r| r.0.seq), Some(2));
        }
    }

    #[test]
    fn notices_carry_bytes_from_the_take_after_a_listener_comes() {
        let mut l = ModelPath::new_copy(0, 0, StreamOption::CONTROL);
        l.gained(1, &[]);
        l.listen(true);
        let e1 = logged(&mut l, &ask(1, "a", ChangeKind::Set(Val::Int(1))), 1);
        let _ = l.apply(&e1);
        let t = l.take();
        assert!(!t.listened && t.notices[0].bytes.is_none(), "the switch comes at the take");
        let e2 = logged(&mut l, &ask(2, "a", ChangeKind::Set(Val::Int(2))), 2);
        let _ = l.apply(&e2);
        let t = l.take();
        assert!(t.listened && t.notices[0].bytes.is_some());
    }

    /// The table dial (`Config::call_table`; the kernel's design, 5.3). A
    /// copy of a call comes while the call's run is live. With the dial on,
    /// as a new copy has it, the copy waits for the run's answer. With it
    /// off the first check is skipped and nothing else changes: the take
    /// record has put the call's number at the mark, so the copy is a
    /// repeat, and it is told the take record's `skipped` once that record
    /// has committed, never before. The run keeps the copy it was taken
    /// with either way it is judged.
    #[test]
    fn with_the_table_dial_off_a_copy_of_a_live_call_is_a_repeat_told_skipped_at_the_commit() {
        let call = |copy: u32| {
            let mut a = ask(1, "a", ChangeKind::Remove);
            a.body = AskBody::Call(Call { method: Method::Sell, path: Some(key("a")), other: None, pick: 0 });
            a.copy = copy;
            a
        };
        for opt in [StreamOption::parse("kag-c0").expect("the pick"), StreamOption::CONTROL] {
            for table in [true, false] {
                let mut l = ModelPath::new_copy(0, 0, opt);
                l.set_call_table(table);
                l.gained(1, &[]);
                let mut out = Vec::new();
                let first = l.judge(&call(0), &mut out);
                assert_eq!(first.verdict, Verdict::Call, "{opt:?}");
                assert!(first.stamped.is_some() && first.mark == 1, "{opt:?}: the take record: {first:?}");
                let second = l.judge(&call(1), &mut out);
                assert!(second.stamped.is_none() && second.mark == 1, "{opt:?}: {second:?}");
                assert!(out.is_empty(), "{opt:?}, table {table}: nothing is answered before the take record commits");
                let data = l.batch(1).expect("the take record's batch");
                l.appended(1, 1);
                l.committed(0, &mut out);
                assert!(out.is_empty(), "{opt:?}, table {table}: a commit below the take record answers nothing");
                l.committed(1, &mut out);
                let up = l.take().calls;
                assert_eq!(up.len(), 1, "{opt:?}, table {table}: the call goes up once");
                if table {
                    assert_eq!(second.verdict, Verdict::Waits, "{opt:?}");
                    assert!(out.is_empty(), "{opt:?}: the copy waits for the run's answer");
                    assert_eq!(up[0].ask.copy, 1, "{opt:?}: the run's answer goes to the latest copy");
                } else {
                    assert_eq!(second.verdict, Verdict::Repeat, "{opt:?}");
                    assert_eq!(out.len(), 1, "{opt:?}: {out:?}");
                    let a = &out[0].answer;
                    assert_eq!((a.copy, a.code, a.skipped, a.version), (1, DONE, true, None), "{opt:?}: {a:?}");
                    assert_eq!(up[0].ask.copy, 0, "{opt:?}: the run keeps the copy taken");
                    // A copy judged after that commit is told at once.
                    let mut late = Vec::new();
                    assert_eq!(l.judge(&call(2), &mut late).verdict, Verdict::Repeat, "{opt:?}");
                    assert_eq!(late.len(), 1, "{opt:?}: {late:?}");
                    assert!(late[0].answer.skipped && late[0].answer.copy == 2, "{opt:?}: {late:?}");
                }
                // One record whichever way the copy was judged.
                let _ = l.apply(&LogEntry { index: 1, term: 1, data });
                assert_eq!(l.tally().calls_taken, 1, "{opt:?}, table {table}");
            }
        }
    }

    /// Between a seal and its `Appended`, a refusal left out of the log
    /// rests on the sealed batch, as the kernel's does: the `Appended`
    /// names the entry it waits for, and a drop answers it with the
    /// transfer's target (the kernel's design, 2.7). Before, it rested on
    /// the last entry appended, so with none it went at once.
    #[test]
    fn a_refusal_judged_between_a_seal_and_its_append_rests_on_the_sealed_batch() {
        let absent = || {
            // A field write to another row of the same partition, so the
            // same slot and stream, which is not there.
            let mut a = ask(2, "a", ChangeKind::Set(Val::Int(1)));
            if let AskBody::Write(c) = &mut a.body {
                c.key.row = Some(b"x".to_vec());
                c.path = vec![b"f".to_vec()];
            }
            a
        };
        let sealed = || {
            let mut l = ModelPath::new_copy(0, 0, StreamOption::CONTROL);
            l.gained(1, &[]);
            let mut out = Vec::new();
            let _ = l.judge(&ask(1, "a", ChangeKind::Set(Val::Int(1))), &mut out);
            assert!(l.batch(5).is_some());
            let j = l.judge(&absent(), &mut out);
            assert_eq!(j.verdict, Verdict::Refused(ABSENT_ROW));
            assert!(out.is_empty(), "both answers wait for the sealed batch");
            l
        };
        let codes = |out: &[AnswerOut]| out.iter().map(|o| (o.answer.code, o.answer.leader)).collect::<Vec<_>>();
        let mut l = sealed();
        let mut out = Vec::new();
        l.appended(1, 1);
        l.committed(1, &mut out);
        assert_eq!(codes(&out), [(DONE, None), (ABSENT_ROW, None)]);
        let mut l = sealed();
        let mut out = Vec::new();
        l.dropped(Some(2), &[], &mut out);
        assert_eq!(codes(&out), [(MOVED, Some(2)), (MOVED, Some(2))]);
    }

    /// A take judged between a seal and its `Appended` goes into the open
    /// batch and rests on it, as on the kernel's path: the `Appended` of
    /// the sealed batch moves only that batch's answers onto its entry, so
    /// the take is answered at its own entry's commit. And a drop in that
    /// window answers both batches' answers and clears the open batch's
    /// records, so none of them is sealed into the next batch (the
    /// kernel's design, 2.7). Before, the `Appended` moved the open batch's
    /// answers onto the sealed batch's entry, and the drop kept the open
    /// batch's records.
    #[test]
    fn a_take_judged_between_a_seal_and_its_append_rests_on_the_open_batch() {
        let sealed = || {
            let mut l = ModelPath::new_copy(0, 0, StreamOption::CONTROL);
            l.gained(1, &[]);
            let mut out = Vec::new();
            let _ = l.judge(&ask(1, "a", ChangeKind::Set(Val::Int(1))), &mut out);
            assert!(l.batch(5).is_some());
            let j = l.judge(&ask(2, "a", ChangeKind::Set(Val::Int(2))), &mut out);
            assert!(matches!(j.verdict, Verdict::Taken(_)), "{:?}", j.verdict);
            assert!(out.is_empty(), "both answers wait");
            l
        };
        let codes = |out: &[AnswerOut]| out.iter().map(|o| (o.answer.code, o.answer.leader)).collect::<Vec<_>>();
        let mut l = sealed();
        let mut out = Vec::new();
        l.appended(1, 1);
        l.committed(1, &mut out);
        assert_eq!(codes(&out), [(DONE, None)], "entry 1's commit answers its own take alone");
        let mut out = Vec::new();
        assert!(l.batch(6).is_some(), "the open batch holds the second take");
        l.appended(2, 1);
        l.committed(2, &mut out);
        assert_eq!(codes(&out), [(DONE, None)], "entry 2's commit answers the second take");
        let mut l = sealed();
        let mut out = Vec::new();
        l.dropped(Some(2), &[], &mut out);
        assert_eq!(codes(&out), [(MOVED, Some(2)), (MOVED, Some(2))]);
        assert!(l.batch(6).is_none(), "the drop cleared the open batch's records");
    }

    #[test]
    fn a_whole_set_of_the_rows_own_value_leaves_it_as_it_was() {
        // SHAPES 10.6: a whole-row set leaves the row as it was when the row
        // is there and its whole value is the value set, by `Object.is`, as
        // `data` 5's lane reads it. Its notice then carries no bytes. An
        // equal object is a change, and a set that makes the row is not the
        // same, even of undefined.
        let mut l = ModelPath::new_copy(0, 0, StreamOption::CONTROL);
        l.gained(1, &[]);
        l.listen(true);
        let _ = l.take();
        let obj = Val::Obj(vec![(b"a".to_vec(), Val::Int(1))]);
        let kinds = [
            (ChangeKind::Set(Val::Null), false),
            (ChangeKind::Set(Val::Null), true),
            (ChangeKind::Set(Val::Int(2)), false),
            (ChangeKind::Set(Val::Int(2)), true),
            (ChangeKind::Set(obj.clone()), false),
            (ChangeKind::Set(obj), false),
            (ChangeKind::Remove, false),
            (ChangeKind::Set(Val::Undef), false),
            (ChangeKind::Set(Val::Undef), true),
        ];
        for (n, (kind, same)) in (1..).zip(kinds) {
            let e = logged(&mut l, &ask(n, "a", kind), n);
            let _ = l.apply(&e);
            let t = l.take();
            let got: Vec<_> = t.notices.iter().map(|x| (x.version.seq, x.same, x.bytes.is_some())).collect();
            assert_eq!(got, [(n, same, !same && n != 7)], "record {n}");
        }
    }

    #[test]
    fn the_free_list_gives_a_place_up_only_once_taken() {
        let mut l = ModelPath::new_copy(0, 0, StreamOption::CONTROL);
        l.gained(1, &[]);
        let es = [
            logged(&mut l, &ask(1, "a", ChangeKind::Set(Val::Int(1))), 1),
            logged(&mut l, &ask(2, "a", ChangeKind::Remove), 2),
            logged(&mut l, &ask(3, "c", ChangeKind::Set(Val::Int(3))), 3),
        ];
        // A follower applies them from the log's bytes.
        let mut f = ModelPath::new_copy(1, 0, StreamOption::CONTROL);
        f.set_free_list(true);
        let _ = f.apply(&es[0]);
        let _ = f.apply(&es[1]);
        let _ = f.apply(&es[2]);
        assert_eq!(f.tally().places_given, 0, "not taken since the remove: kept");
        let mut g = ModelPath::new_copy(2, 0, StreamOption::CONTROL);
        g.set_free_list(true);
        let _ = g.apply(&es[0]);
        let _ = g.apply(&es[1]);
        let _ = g.take();
        let _ = g.apply(&es[2]);
        assert_eq!(g.tally().places_given, 1, "taken: the new key takes the place");
        let mut keys = Vec::new();
        g.rows(&mut |k, _, _| keys.push(k.to_vec()));
        assert_eq!(keys, [key_bytes(&key("c"))]);
    }

    #[test]
    fn a_later_ask_of_the_writer_behind_its_live_call_is_answered_retry() {
        // `stream-numbers.16` (K-a-gap): while a run of a writer's call to a
        // partition is live in this term, a later ask of that writer to it
        // is refused `retry` at once and changes nothing; another writer's
        // ask is judged. `retry` is never a final answer: the writer sends
        // the same ask again (`route-smart.2`).
        use crate::lead::{definite, Call, Method, Writer};
        let kag = StreamOption::parse("kag-c0").expect("a candidate");
        let mut l = ModelPath::new_copy(0, 0, kag);
        l.gained(1, &[]);
        let mut out = Vec::new();
        let call = Call { method: Method::Sell, path: Some(key("a")), other: None, pick: 1 };
        let call = Ask { body: AskBody::Call(call), ..ask(1, "a", ChangeKind::Remove) };
        assert_eq!(l.judge(&call, &mut out).verdict, Verdict::Call, "the call is taken and runs");
        assert!(out.is_empty(), "its answer waits for the run");
        let behind = ask(2, "a", ChangeKind::Set(Val::Int(1)));
        let j = l.judge(&behind, &mut out);
        assert_eq!(j, Judged { verdict: Verdict::Retry, stamped: None, mark: 1 }, "nothing logged, the mark stays");
        let got: Vec<(u64, u8, bool)> =
            out.iter().map(|o| (o.answer.link_ask, o.answer.code, o.answer.skipped)).collect();
        assert_eq!(got, [(2, RETRY, false)], "answered at once");
        assert!(!definite(RETRY, false), "retry is not a final answer");
        let other = Ask {
            session: 7,
            writer: Writer::Session(7),
            stream: 7,
            link_ask: 1,
            number: 1,
            before: 0,
            ..behind.clone()
        };
        assert!(matches!(l.judge(&other, &mut out).verdict, Verdict::Taken(_)), "another writer's ask is judged");
        out.clear();
        assert_eq!(
            l.judge(&Ask { copy: 1, ..behind.clone() }, &mut out).verdict,
            Verdict::Retry,
            "sent again: refused again"
        );
        // Planted mistake s19: no retry, so the ask is taken behind the run.
        let mut l = ModelPath::new_copy(0, 0, kag);
        l.set_plant(Plant::S19);
        l.gained(1, &[]);
        let _ = l.judge(&call, &mut out);
        assert!(matches!(l.judge(&behind, &mut out).verdict, Verdict::Taken(_)), "s19 takes it");
    }

    /// An answer as (session, link ask, copy, code, server named).
    type Row = (u64, u64, u32, u8, Option<u32>);

    /// Each answer a dropped batch held, as a [`Row`], sorted; and whether
    /// all of them carry nothing else.
    fn table_of(out: &[AnswerOut]) -> (Vec<Row>, bool) {
        let mut got: Vec<_> = out
            .iter()
            .map(|o| (o.answer.session, o.answer.link_ask, o.answer.copy, o.answer.code, o.answer.leader))
            .collect();
        got.sort_unstable();
        let bare = out.iter().all(|o| {
            let a = &o.answer;
            a.version.is_none() && a.current.is_none() && !a.skipped && a.result.is_none()
        });
        (got, bare)
    }

    #[test]
    fn a_dropped_batch_refuses_its_plain_writes_with_the_target_and_its_calls_unknown() {
        // `writer-judging.11`, by the design's table: what rests on the
        // dropped batch is answered at once. Every plain write is refused
        // `moved` naming the transfer's target, or `no-leader` naming none;
        // a call whose take record or hand-in the batch held, and the
        // handed-in write, answer `unknown`. A write in an entry already
        // appended keeps waiting for its commit. "a", "c", "e" and "g" are
        // all in slot 0, so writer 9's numbers form one stream.
        use crate::lead::{Call, CallId, HandIn, HandOutcome, Method, Writer};
        let set = |n: i32| ChangeKind::Set(Val::Int(n));
        let stale = Guard::Version(Version { epoch: 0, seq: 99 });
        let guarded = |n: u64| {
            let mut a = ask(n, "a", set(3));
            if let AskBody::Write(c) = &mut a.body {
                c.guard = stale;
            }
            a
        };
        let call = |session: u64, n: u64, k: &str| Ask {
            session,
            writer: Writer::Session(session),
            stream: session,
            link_ask: n,
            number: n,
            before: n - 1,
            body: AskBody::Call(Call { method: Method::Sell, path: Some(key(k)), other: None, pick: 1 }),
            ..ask(n, k, ChangeKind::Remove)
        };
        let x: CallId = (8, 1);
        for target in [Some(2), None] {
            let mut l = ModelPath::new_copy(0, 0, StreamOption::CONTROL);
            l.gained(1, &[]);
            let mut out = Vec::new();
            // Entry 1, appended and not committed: a write, and call X's
            // take record.
            assert!(matches!(l.judge(&ask(1, "a", set(1)), &mut out).verdict, Verdict::Taken(_)));
            assert_eq!(l.judge(&call(8, 1, "k"), &mut out).verdict, Verdict::Call);
            let e1 = LogEntry { index: 1, term: 1, data: l.batch(1).expect("two records") };
            l.appended(1, 1);
            // The batch Raft drops.
            assert!(matches!(l.judge(&ask(2, "c", set(2)), &mut out).verdict, Verdict::Taken(_)), "a taken write");
            assert!(matches!(l.judge(&guarded(3), &mut out).verdict, Verdict::Conflict(_)), "a first send's refusal");
            // Number 3 is a hole: its refusal is not logged.
            let resend = Ask { copy: 1, before: 2, ..guarded(4) };
            assert!(l.judge(&resend, &mut out).logged(), "a resend's refusal is logged");
            let nothing = l.judge(&ask(5, "e", ChangeKind::Remove), &mut out);
            assert!(matches!(nothing.verdict, Verdict::Nothing(_)), "a remove of nothing");
            let again = Ask { copy: 1, ..ask(2, "c", set(2)) };
            assert_eq!(l.judge(&again, &mut out).verdict, Verdict::Repeat, "a repeat waits on its kept answer");
            let late = Ask { copy: 1, ..ask(1, "a", set(1)) };
            assert_eq!(l.judge(&late, &mut out).verdict, Verdict::Repeat, "a copy whose answer is no longer kept");
            assert_eq!(l.judge(&call(9, 6, "g"), &mut out).verdict, Verdict::Call, "a call's take record");
            let w = Change { key: key("i"), path: Vec::new(), kind: set(4), guard: Guard::None };
            let h = HandIn { group: 0, call: x, session: 99, changes: vec![(1, w)], outcome: HandOutcome::Goes };
            assert!(l.hand_in(&h, &mut out)[0].logged(), "call X's hand-in");
            assert!(out.is_empty(), "nothing has committed: nothing went yet");
            let _ = l.batch(2).expect("the batch");
            l.dropped(target, core::slice::from_ref(&e1), &mut out);
            let refused = (if target.is_some() { MOVED } else { NO_LEADER }, target);
            let r = |link: u64, copy: u32| (9, link, copy, refused.0, refused.1);
            let unknown = |session: u64, link: u64| (session, link, 0, UNKNOWN, None);
            let want =
                [unknown(8, 1), r(1, 1), r(2, 0), r(2, 1), r(3, 0), r(4, 1), r(5, 0), unknown(9, 6), unknown(99, 1)];
            assert_eq!(table_of(&out), (want.to_vec(), true), "target {target:?}");
            // The log end is built again from the log: as a new leader's.
            let mut fresh = ModelPath::new_copy(0, 0, StreamOption::CONTROL);
            fresh.gained(1, core::slice::from_ref(&e1));
            let (mut got, mut new) = (Vec::new(), Vec::new());
            l.log_end(&mut |i| got.push(i));
            fresh.log_end(&mut |i| new.push(i));
            assert_eq!(got, new, "the log end, built again");
            // The write in entry 1 still waits, and goes once it commits.
            out.clear();
            l.committed(1, &mut out);
            let done: Vec<_> = out.iter().map(|o| (o.answer.session, o.answer.link_ask, o.answer.code)).collect();
            assert_eq!(done, [(9, 1, DONE)], "only the appended write, done once committed");
        }
    }

    #[test]
    fn under_d1_a_dropped_batch_keeps_its_log_end_changes() {
        // Planted mistake D1: the answers go as the table says, but the log
        // end is not built again.
        let mut l = ModelPath::new_copy(0, 0, StreamOption::CONTROL);
        l.set_plant(Plant::D1);
        l.gained(1, &[]);
        let mut out = Vec::new();
        let _ = l.judge(&ask(1, "a", ChangeKind::Set(Val::Int(1))), &mut out);
        let _ = l.batch(1).expect("one record");
        l.dropped(Some(1), &[], &mut out);
        assert_eq!(table_of(&out).0, [(9, 1, 0, MOVED, Some(1))]);
        let mut end = Vec::new();
        l.log_end(&mut |i| end.push(i));
        assert!(end.iter().any(|i| matches!(i, EndItem::Row { here: true, .. })), "the dropped write's row stays");
    }

    #[test]
    fn a_change_leaves_its_log_end_facts() {
        let v = Version { epoch: 0, seq: 9 };
        assert_eq!(end_after(false, true, false, v), Some((v, true)), "a set makes the row there");
        assert_eq!(end_after(true, true, true, v), Some((v, false)), "a remove takes it away");
        assert_eq!(end_after(false, true, true, v), None, "a remove of nothing changes nothing");
        assert_eq!(end_after(true, false, false, v), Some((v, true)), "a field write keeps it there");
        assert_eq!(end_after(false, false, true, v), None, "a field write to a row not there");
    }
}
