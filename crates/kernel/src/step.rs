//! A throwaway sketch (sketches/two-methods/FRAME.md), never shipped: the two forms of a method
//! tried side by side. It holds
//! - form A's step: a hand-in taken whole or not at all, after a check that nothing it read has
//!   changed at the log end; and form B's batch, the same without the check;
//! - reads at the log end, by key and by partition;
//! - form B's planned tools the kernel does not have yet: an op with bounds, and the guards
//!   `equals`, `absent` and `present`.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use wire::ask::{Guard, Write};
use wire::change::{Step, Type};
use wire::edit::{leaf_at, Leaf};
use wire::hand::{read, Outcome};
use wire::num::{ix, len64, put_varint};
use wire::value::{equals, put_value, Value, OBJECT};
use wire::version::{put_position, Version, EPOCH_MAX, SEQ_MAX};
use wire::Reader;

use crate::batch::{Fit, RECORD_MOST};
use crate::chunks::Chunks;
use crate::effect::Effects;
use crate::end::{end_of, At, End, Store};
use crate::group::Group;
use crate::input::Held;
use crate::place::KeyWords;
use crate::tail::Spot;

/// A write numbered from here on is a step's: it answers nothing by itself.
pub(crate) const QUIET: u64 = 1 << 40;

/// Verdicts of a step.
const TAKEN: u8 = 1;
const CLASH: u8 = 2;
const LATE: u8 = 3;

/// What an op starts with: an object whose first field is `$op`.
const OP: [u8; 6] = [OBJECT, 1, 3, b'$', b'o', b'p'];

#[derive(Debug, Default)]
pub(crate) struct Sketch {
    /// Each partition's row keys ever seen, for rows below a partition.
    parts: BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>>,
    /// Per slot, the sequence of its last change at the log end (a call's
    /// take moves the slot's sequence, and never this).
    moved: Vec<u64>,
    /// The hand-in the maps below are of, and in it: each slot's last change before its first move,
    /// the steps that changed each slot (how many, and the last), and each row's last step.
    round: u64,
    start: BTreeMap<u16, u64>,
    slots: BTreeMap<u16, (u64, u64)>,
    rows: BTreeMap<Vec<u8>, u64>,
    /// The slot held for a step that has clashed often: others' writes to it come again later,
    /// until the group's next step or take.
    pub(crate) hold: Option<u16>,
    /// Results of ops taken and not yet answered, by link, ask and number.
    ops: BTreeMap<(u32, u64, u64), Vec<u8>>,
}

impl Sketch {
    pub(crate) fn new(slots: u32) -> Sketch {
        Sketch { moved: alloc::vec![0; ix(slots)], ..Sketch::default() }
    }

    pub(crate) fn moved(&mut self, slot: u16, seq: u64) {
        let m = &mut self.moved[ix(u32::from(slot))];
        if self.round > 0 {
            self.start.entry(slot).or_insert(*m);
        }
        *m = seq;
    }

    /// A step of hand-in `round` comes: its first clears what the last held.
    fn turn(&mut self, round: u64) {
        if self.round != round {
            self.round = round;
            self.start.clear();
            self.slots.clear();
            self.rows.clear();
        }
    }

    /// Step `at` was taken: its row `key` in `slot` is its own now.
    fn wrote(&mut self, key: &[u8], slot: u16, at: u64) {
        self.rows.insert(key.to_vec(), at);
        let s = self.slots.entry(slot).or_insert((0, u64::MAX));
        if s.1 != at {
            *s = (s.0 + 1, at);
        }
    }

    /// A gain or a drop: each slot counts as changed at its last sequence.
    pub(crate) fn reset(&mut self, seqs: &[u64]) {
        self.moved.copy_from_slice(seqs);
        self.ops.clear();
    }

    /// Notes a row key that names a partition and more.
    pub(crate) fn part(&mut self, key: &[u8]) {
        if let Some(part) = part_of(key) {
            let part = part.to_vec();
            self.parts.entry(part).or_default().insert(key.to_vec());
        }
    }
}

/// The bytes of a row key's first step, for a key of two steps or more.
fn part_of(key: &[u8]) -> Option<&[u8]> {
    let mut r = Reader::new(key);
    if r.varint().ok()? < 2 {
        return None;
    }
    let from = len64(key) - r.left();
    r.step().ok()?;
    let to = len64(key) - r.left();
    Some(&key[usize::try_from(from).ok()?..usize::try_from(to).ok()?])
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Int(n) => Some(f64::from(*n)),
        Value::Float(b) => Some(f64::from_bits(*b)),
        _ => None,
    }
}

/// What an op gives.
enum Op {
    /// The field's new value, encoded.
    Value(Vec<u8>),
    /// A bound crossed, or no number there.
    Crossed,
}

impl Group {
    /// The log end of the row `key`.
    fn end_now(&self, c: &Chunks, key: &[u8]) -> End {
        let kw = KeyWords::pack(key);
        let h = self.index.hash(key);
        let store = Store { chunks: c, big: &self.big, index: &self.index, overlay: &self.overlay };
        end_of(store, h, &kw, self.index.first(h), false)
    }

    /// The value at the log end of the row at `at`, into `out`; false for no row.
    fn end_value(&mut self, c: &Chunks, at: At, held: &dyn Held, out: &mut Vec<u8>) -> bool {
        let Group { ends, big, overlay, tail, open, .. } = self;
        let mut room = Vec::new();
        let v = match at {
            At::Row(r) => {
                let p = c.place(r);
                let applied = p.here_applied().then(|| p.value(big, &mut room));
                if p.end() == p.applied() {
                    applied
                } else {
                    ends.fold(Spot::Row(r), applied, tail, overlay, &open.bytes, held)
                }
            }
            At::Overlay(o) => ends.fold(Spot::Overlay(o), None, tail, overlay, &open.bytes, held),
            At::Hole(_) => None,
        };
        out.clear();
        match v {
            Some(b) => {
                out.extend_from_slice(b);
                true
            }
            None => false,
        }
    }

    /// A read at the log end of `key`: 1 with its version and value, or 0 with its version.
    pub(crate) fn put_end(&mut self, c: &Chunks, key: &[u8], held: &dyn Held, out: &mut Vec<u8>) {
        let end = self.end_now(c, key);
        let mut value = Vec::new();
        if end.here && self.end_value(c, end.at, held, &mut value) {
            out.push(1);
            put_position(out, end.version);
            out.extend_from_slice(&value);
        } else {
            out.push(0);
            put_position(out, end.version);
        }
    }

    /// A read of `key` as of the last take, as `put_end` gives one; the version is one no row has
    /// when the log end holds something newer.
    pub(crate) fn put_taken(&mut self, c: &Chunks, key: &[u8], out: &mut Vec<u8>) {
        let mut room = Vec::new();
        let end = self.end_now(c, key);
        let got = self.read(c, key, &mut room);
        let same = got.as_ref().map(|(v, _)| *v) == end.here.then_some(end.version);
        let v = if same { Ok(end.version) } else { Version::new(EPOCH_MAX, SEQ_MAX) };
        out.push(u8::from(got.is_some()));
        put_position(out, v.expect("sketch: a version"));
        if let Some((_, bytes)) = got {
            out.extend_from_slice(bytes);
        }
    }

    /// A read of `key` as of the last take: 1 with its version and value, or 0.
    pub(crate) fn put_row(&self, c: &Chunks, key: &[u8], out: &mut Vec<u8>) {
        let mut room = Vec::new();
        match self.read(c, key, &mut room) {
            Some((v, bytes)) => {
                out.push(1);
                put_position(out, v);
                out.extend_from_slice(bytes);
            }
            None => out.push(0),
        }
    }

    /// The rows of one partition, at the log end or (`taken`) as of the last take: the slot's last
    /// change first, then for each row 1, its key, version and value; 0 ends it.
    pub(crate) fn put_part(
        &mut self,
        c: &Chunks,
        part: &[u8],
        slot: u16,
        taken: bool,
        held: &dyn Held,
        out: &mut Vec<u8>,
    ) {
        let first = out.len();
        let mut newer = false;
        let keys: Vec<Vec<u8>> = self.sketch.parts.get(part).map(|s| s.iter().cloned().collect()).unwrap_or_default();
        let mut row = Vec::new();
        for key in keys {
            row.clear();
            if taken {
                let mut room = Vec::new();
                let end = self.end_now(c, &key);
                let got = self.read(c, &key, &mut room);
                newer |= got.as_ref().map(|(v, _)| *v) != end.here.then_some(end.version);
                match got {
                    Some((v, bytes)) => {
                        row.push(1);
                        put_position(&mut row, v);
                        row.extend_from_slice(bytes);
                    }
                    None => continue,
                }
            } else {
                self.put_end(c, &key, held, &mut row);
                if row[0] == 0 {
                    continue;
                }
            }
            out.push(1);
            out.extend_from_slice(&key);
            out.extend_from_slice(&row[1..]);
        }
        out.push(0);
        // A read of taken rows with newer ones behind it can hold no check: 0 says so.
        let seq = if newer { 0 } else { self.sketch.moved[ix(u32::from(slot))] };
        let rows = out.split_off(first);
        put_varint(out, seq);
        out.extend_from_slice(&rows);
    }

    /// Whether a sketch's guard holds at the log end.
    pub(crate) fn guard_holds(&mut self, c: &Chunks, end: &End, w: &Write<'_>, held: &dyn Held) -> bool {
        let whole = w.change.path().left() == 0;
        let mut value = Vec::new();
        let here = end.here && self.end_value(c, end.at, held, &mut value);
        let leaf = match (here, whole) {
            (false, _) => Leaf::Undefined,
            (true, true) => Leaf::Value(&value),
            (true, false) => leaf_at(&value, w.change.path()).unwrap_or(Leaf::Undefined),
        };
        match w.guard {
            Guard::None => true,
            Guard::Version(v) => v == end.version,
            Guard::Absent => matches!(leaf, Leaf::Undefined),
            Guard::Present => !matches!(leaf, Leaf::Undefined),
            Guard::Equals(b) => matches!(leaf, Leaf::Value(v) if equals(v, b)),
            Guard::Lock(..) | Guard::Expired => false,
        }
    }

    /// The op a change holds, computed at the log end; none when it holds none.
    fn op(&mut self, c: &Chunks, w: &Write<'_>, held: &dyn Held) -> Option<Op> {
        let operand = w.change.value().filter(|v| v.starts_with(&OP))?;
        let Ok(Value::Object(fields)) = Reader::new(operand).value_tree() else { return Some(Op::Crossed) };
        let Some((_, Value::Array(args))) = fields.into_iter().next() else { return Some(Op::Crossed) };
        let by = args.first().and_then(number).unwrap_or(0.0);
        let (least, most) = (args.get(1).and_then(number), args.get(2).and_then(number));
        let end = self.end_now(c, w.change.rows().bytes());
        let mut value = Vec::new();
        let here = end.here && self.end_value(c, end.at, held, &mut value);
        let now = if !here {
            Some(0.0)
        } else if w.change.path().left() == 0 {
            Reader::new(&value).value_tree().ok().as_ref().and_then(number)
        } else {
            match leaf_at(&value, w.change.path()) {
                Ok(Leaf::Undefined) => Some(0.0),
                Ok(Leaf::Value(v)) => Reader::new(v).value_tree().ok().as_ref().and_then(number),
                _ => None,
            }
        };
        let Some(now) = now else { return Some(Op::Crossed) };
        let next = now + by;
        if least.is_some_and(|m| next < m) || most.is_some_and(|m| next > m) {
            return Some(Op::Crossed);
        }
        #[allow(clippy::cast_possible_truncation, clippy::as_conversions, clippy::float_cmp)]
        let v = if f64::from(next as i32) == next { Value::Int(next as i32) } else { Value::Float(next.to_bits()) };
        let mut out = Vec::new();
        put_value(&mut out, &v);
        Some(Op::Value(out))
    }

    /// `w` with its op worked out: the change's new bytes, whether a bound was crossed.
    pub(crate) fn worked(&mut self, c: &Chunks, w: &Write<'_>, held: &dyn Held) -> Option<(Vec<u8>, Vec<u8>, bool)> {
        match self.op(c, w, held)? {
            Op::Crossed => Some((Vec::new(), Vec::new(), true)),
            Op::Value(v) => {
                let key = w.change.rows().bytes();
                let mut b = Vec::new();
                b.extend_from_slice(key);
                if self.end_now(c, key).here {
                    b.extend_from_slice(w.change.path().bytes());
                    b.extend_from_slice(&v);
                } else {
                    // The row is made, its fields down the path to the result.
                    let mut now = Reader::new(&v).value_tree().ok()?;
                    let mut path = w.change.path();
                    let mut names = Vec::new();
                    while let Some(Step::Text(t)) = path.next() {
                        names.push(t);
                    }
                    for n in names.into_iter().rev() {
                        now = Value::Object(alloc::vec![(n.into(), now)]);
                    }
                    put_varint(&mut b, 0);
                    put_value(&mut b, &now);
                }
                Some((b, v, false))
            }
        }
    }

    pub(crate) fn op_note(&mut self, link: u32, ask: u64, number: u64, value: Vec<u8>) {
        self.sketch.ops.insert((link, ask, number), value);
    }

    pub(crate) fn op_result(&mut self, link: u32, ask: u64, number: u64) -> Option<Vec<u8>> {
        self.sketch.ops.remove(&(link, ask, number))
    }

    /// One step (`alone`, form A) or one batch (form B), all or none.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step_in(
        &mut self,
        c: &mut Chunks,
        checks: &[u8],
        hand: &[u8],
        at: Option<(u64, u64)>,
        held: &dyn Held,
        fx: &mut Effects,
    ) {
        let alone = at.is_some();
        self.sketch.hold = None;
        self.sketch.turn(at.map_or(0, |a| a.0));
        let mut keys = core::mem::take(&mut self.room.keys);
        let h = read(hand, &mut keys);
        self.room.keys = keys;
        let h = match h {
            Ok(h) => h,
            Err(why) => panic!("sketch: a step's hand-in does not read: {why:?}"),
        };
        let head = h.head();
        let run = self.calls.find(head.link, head.ask);
        let (Some(i), Some(_)) = (run, self.term) else {
            if !alone {
                self.drop_hand(&head, h.writes().map(|w| w.number), fx);
            }
            fx.step = LATE;
            return;
        };
        let most: u64 = h.writes().map(|w| RECORD_MOST + 16 + len64(w.write.change.bytes())).sum();
        match self.fit(most) {
            Fit::Full => {
                fx.full = Some(0);
                return;
            }
            Fit::Fits | Fit::Wait => {}
            Fit::Never => panic!("sketch: a step past one batch"),
        }
        let bad = "sketch: a step's checks do not read";
        let mut rd = Reader::new(checks);
        let mut clash = false;
        for _ in 0..rd.varint().expect(bad) {
            match rd.u8().expect(bad) {
                1 => {
                    let key = rd.steps().expect(bad);
                    let v = rd.position().expect(bad);
                    clash |= self.end_now(c, key.bytes()).version != v;
                }
                // The partition as it was before this hand-in, and then as the steps before made it.
                2 => {
                    let slot = rd.u16().expect(bad);
                    let seq = rd.varint().expect(bad);
                    let (n, last) = (rd.varint().expect(bad), rd.varint().expect(bad));
                    let was = self.sketch.start.get(&slot).copied().unwrap_or(self.sketch.moved[ix(u32::from(slot))]);
                    let by = self.sketch.slots.get(&slot).copied().unwrap_or((0, 0));
                    clash |= was != seq || by != (n, last);
                }
                // A row as an earlier step of this hand-in made it.
                3 => {
                    let key = rd.steps().expect(bad);
                    let by = rd.varint().expect(bad);
                    clash |= self.sketch.rows.get(key.bytes()) != Some(&by);
                }
                k => panic!("{bad}: kind {k}"),
            }
        }
        // Form B's guards and ops, each before any write of the batch lands.
        let mut made: Vec<&[u8]> = Vec::new();
        for w in h.writes() {
            let w = &w.write;
            let key = w.change.rows().bytes();
            let end = self.end_now(c, key);
            clash |= !self.guard_holds(c, &end, w, held);
            let op = self.op(c, w, held);
            clash |= matches!(op, Some(Op::Crossed));
            // A field write to a row not there is refused, but an op starts from nothing.
            let (whole, remove) = (w.change.path().left() == 0, w.change.ty() == Type::Remove);
            clash |= !whole && !remove && op.is_none() && !end.here && !made.contains(&key);
            if (whole || op.is_some()) && !remove {
                made.push(key);
            }
        }
        if clash {
            fx.step = CLASH;
            if !alone {
                // Each write is refused `conflict`, its answer resting as any refusal's.
                let never = Guard::Version(Version::new(EPOCH_MAX, SEQ_MAX).expect(bad));
                let reply = self.calls.reply(i);
                for w in h.writes() {
                    let w2 = Write { guard: never, ..w.write };
                    self.hand_write(c, reply, run, w.number, &w2, held, fx);
                }
            }
            return;
        }
        let reply = self.calls.reply(i);
        for w in h.writes() {
            // The guards held; a write that made the row its next write reads is no reason to refuse.
            let w2 = Write { guard: Guard::None, ..w.write };
            self.hand_write(c, reply, run, w.number, &w2, held, fx);
        }
        fx.step = TAKEN;
        if let Some((_, at)) = at {
            for w in h.writes() {
                let key = w.write.change.rows();
                let slot = key.slot(4095).expect(bad);
                self.sketch.wrote(key.bytes(), slot, at);
            }
        }
        // What it read may not have committed yet, so its answer waits for the log end it was
        // judged on, writes or none.
        if let (true, Some(on)) = (alone, self.tail.end_mark(self.open.count)) {
            self.calls.logged(i, on);
        }
        match h.outcome() {
            Outcome::Goes => {}
            Outcome::Ended(value) => self.calls.end(i, 0, value, &self.tail, fx),
            Outcome::Refused { code, reason } => self.calls.end(i, code, reason, &self.tail, fx),
        }
    }
}
