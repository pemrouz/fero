//! The judge in Rust, and the stand-in for the network.
//!
//! This probe's question: the leader's built-in check, the `version` guard of
//! `judged-writes.1`, done in Rust when a write arrives, on the log-end state
//! (`writer-judging.1`: the committed rows plus the tail judged and not yet
//! committed or folded). A write that needs app code (here, a method call)
//! goes up to JavaScript, which runs the app's function and hands the write
//! it makes back down. Rust judges that write's guard too, in the same one
//! order as every other write, so two writes cannot both pass against one
//! version.
//!
//! Copied from probes/p4-perf/rust/src/judge.rs (the baseline's, with the
//! test split from the record's encoding, the record written in place, and
//! the feeder's ring of answers). Added here for the stacked form: the answer
//! to a write that waited behind a call (`answer_row`, from
//! probes/p4-perf/main), and written numbers spread by a hash (`hashed`, from
//! probes/p4-perf/reads) for the served views.

use crate::kernel::{slot_of, Batcher, Op, SESSION, SLOTS};
use crate::value::{self, put_int, put_row, put_text, put_varint};
use std::collections::BTreeMap;
use std::vec::Vec;

/// An ask, as it arrives: a write (the probe's own form of one write of
/// SHAPES 7.5's `ASK`: its change, as 5.1 with a kind byte, then its guard).
pub const ASK_WRITE: u8 = 1;
/// A method call: its path, its guard and its argument (7.5 fields 12, 15, 18).
pub const ASK_CALL: u8 = 2;
/// A call JavaScript refused: only its answer goes back.
pub const ASK_REFUSED: u8 = 3;
/// Guard kind 1, `version` (SHAPES 7.5 field 15).
pub const GUARD_VERSION: u8 = 1;
/// The answer of a refused write: no version.
pub const REFUSED: u64 = u64::MAX;
/// No row with that key.
pub const NO_ROW: u32 = u32::MAX;

/// The planted mistakes, for the check.
pub const PLANT_NONE: u32 = 0;
/// The judge reads each row's version as last applied (or handed up), not
/// at the log end: the tail judged since is not seen.
pub const PLANT_APPLIED: u32 = 1;
/// The judge takes a write JavaScript made without testing its guard again,
/// trusting the test JavaScript made against the rows `data` holds.
pub const PLANT_TRUST: u32 = 2;

/// One ask's parts, as spans of the bytes it came in.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ask {
    /// `ASK_WRITE`, `ASK_CALL` or `ASK_REFUSED`.
    pub kind: u8,
    /// The asker's own number for it; the answer names it (it stands for the
    /// link and the ask number of SHAPES 10.2 field 2).
    pub tag: u64,
    /// The call id (SHAPES 5.2 field 6).
    pub call: u64,
    /// A write's change: from its kind byte to the end of its value.
    pub change: (usize, usize),
    /// The row's key: the text of the path's first step.
    pub key: (usize, usize),
    /// The guard: the row version the asker last saw.
    pub guard: u64,
    /// A call's argument.
    pub arg: u64,
    /// Steps in the write's key path.
    pub nk: u8,
    /// The second key step's text, when it is text (a field name).
    pub field: (usize, usize),
    /// The write's value (empty for a remove).
    pub val: (usize, usize),
}

/// A key step: `(start, end, next)`; a number step has an empty span.
fn step(buf: &[u8], p: usize) -> Option<(usize, usize, usize)> {
    match *buf.get(p)? {
        1 => {
            let (s, e) = value::text_end(buf, p + 1)?;
            Some((s, e, e))
        }
        2 => {
            let (_, q) = value::varint(buf, p + 1)?;
            Some((q, q, q))
        }
        _ => None,
    }
}

/// A path's parts: the first step's span, the second's when it is text, the
/// count and the end.
type Path = ((usize, usize), (usize, usize), u8, usize);

/// A path: a count, then its steps.
fn path(buf: &[u8], p: usize) -> Option<Path> {
    let (nk, mut q) = value::varint(buf, p)?;
    if nk == 0 || nk > 64 {
        return None;
    }
    let mut key = (0, 0);
    let mut field = (0, 0);
    for j in 0..nk {
        let text = buf.get(q) == Some(&1);
        let (s, e, r) = step(buf, q)?;
        if j == 0 {
            key = (s, e);
        } else if j == 1 && text {
            field = (s, e);
        }
        q = r;
    }
    Some((key, field, u8::try_from(nk).unwrap_or(u8::MAX), q))
}

/// Reads one ask that starts at `p`. Returns it and where the next starts.
pub fn parse(buf: &[u8], p: usize) -> Option<(Ask, usize)> {
    let kind = *buf.get(p)?;
    let (tag, mut q) = value::varint(buf, p + 1)?;
    let mut a = Ask { kind, tag, ..Ask::default() };
    match kind {
        ASK_REFUSED => return Some((a, q)),
        ASK_WRITE => {
            let (call, r) = value::varint(buf, q)?;
            a.call = call;
            let cs = r;
            let kb = *buf.get(cs)?;
            // A plain change only: record kind 0, no mark, no more flags.
            if kb & 0xdc != 0 {
                return None;
            }
            let (key, field, nk, r) = path(buf, cs + 1)?;
            q = r;
            if kb & 0x20 != 0 {
                q = step(buf, q)?.2;
            }
            if kb & 3 != 2 {
                let vs = q;
                q = value::skip(buf, q, 0)?;
                a.val = (vs, q);
            }
            a.key = key;
            a.field = field;
            a.nk = nk;
            a.change = (cs, q);
        }
        ASK_CALL => {
            let (call, r) = value::varint(buf, q)?;
            a.call = call;
            let (key, _, _, r) = path(buf, r)?;
            a.key = key;
            q = r;
        }
        _ => return None,
    }
    if *buf.get(q)? != GUARD_VERSION {
        return None;
    }
    let (g, r) = value::varint(buf, q + 1)?;
    a.guard = g;
    q = r;
    if kind == ASK_CALL {
        let (arg, r) = value::varint(buf, q)?;
        a.arg = arg;
        q = r;
    }
    Some((a, q))
}

/// What a judged ask came to: its answer, and for a write taken, its row
/// and its version.
#[derive(Debug, Default)]
pub struct Verdicts {
    /// `(tag, version)`, or `(tag, REFUSED)`, one per write or refusal, in order.
    pub answers: Vec<(u64, u64)>,
    /// Each record's row number, in record order.
    pub ids: Vec<u32>,
    /// Each record's version, in record order.
    pub seqs: Vec<u64>,
    /// Records encoded.
    pub records: u32,
}

impl Verdicts {
    /// Empties it for a new step.
    pub fn clear(&mut self) {
        self.answers.clear();
        self.ids.clear();
        self.seqs.clear();
        self.records = 0;
    }
}

/// The judge: the `version` guard on the log-end state, the slot sequence
/// and the record's bytes. Rows are named by their slot in the byte store.
/// The caller reads the row's version at the log end, wherever it lives (in
/// `versions` here, or in the store's slot, way 2), and writes it back when
/// a write is taken.
#[derive(Debug)]
pub struct Judge {
    /// Each row's version at the log end, when the judge holds them (empty
    /// when the store does): set when a write is taken, before it commits
    /// or is folded (`writer-judging.1`).
    pub versions: Vec<u64>,
    /// Each row's version as last applied. Only the planted mistake judges
    /// against it, so it is kept only when asked (empty otherwise).
    pub applied: Vec<u64>,
    /// Rows, for `applied` when it is asked for later.
    pub rows: usize,
    slot_seq: Vec<u64>,
    stream_no: Vec<u64>,
    body: Vec<u8>,
    /// A planted mistake, for the check.
    pub plant: u32,
    /// Every judged write, in the order judged: row, guard, version or
    /// `REFUSED`, 1 when JavaScript made it. Kept only when on (the check).
    pub audit: Option<Vec<[u64; 4]>>,
    /// Writes taken and refused, from the network and from JavaScript.
    pub counts: [u64; 4],
}

impl Judge {
    /// A judge over `rows` rows, every one at version 0. `own` keeps the
    /// versions here; else the store keeps them. `applied` keeps the planted
    /// mistake's table from the start (the baseline always kept it).
    pub fn new(rows: usize, own: bool, applied: bool) -> Self {
        Judge {
            versions: if own { vec![0; rows] } else { Vec::new() },
            applied: if applied { vec![0; rows] } else { Vec::new() },
            rows,
            slot_seq: vec![0; SLOTS],
            stream_no: vec![0; SLOTS],
            body: Vec::with_capacity(256),
            plant: PLANT_NONE,
            audit: None,
            counts: [0; 4],
        }
    }

    /// Tests one write of `src` whose row is `row` and whose version at the
    /// log end is `cur`. A write taken is stamped with its slot's next
    /// sequence (`slot-sequence.1`), which becomes its row's version at the
    /// log end (the caller writes it back). Returns the version and the
    /// write number, or `None` when refused.
    pub fn decide(
        &mut self,
        src: &[u8],
        a: &Ask,
        row: u32,
        cur: u64,
        from_js: bool,
        v: &mut Verdicts,
    ) -> Option<(u64, u64)> {
        let k = usize::from(from_js) * 2;
        if row == NO_ROW {
            // absent-row: the probe never writes a row that is not there
            self.counts[k + 1] += 1;
            v.answers.push((a.tag, REFUSED));
            return None;
        }
        let ok = cur == a.guard || (from_js && self.plant == PLANT_TRUST);
        if !ok {
            self.counts[k + 1] += 1;
            if let Some(au) = &mut self.audit {
                au.push([u64::from(row), a.guard, REFUSED, u64::from(from_js)]);
            }
            v.answers.push((a.tag, REFUSED)); // refused `conflict`, with the row's current version
            return None;
        }
        let key = &src[a.key.0..a.key.1];
        let slot = slot_of(key);
        self.slot_seq[slot] += 1;
        self.stream_no[slot] += 1;
        let seq = self.slot_seq[slot];
        if let Some(au) = &mut self.audit {
            au.push([u64::from(row), a.guard, seq, u64::from(from_js)]);
        }
        self.counts[k] += 1;
        v.answers.push((a.tag, seq));
        v.ids.push(row);
        v.seqs.push(seq);
        v.records += 1;
        Some((seq, self.stream_no[slot]))
    }

    /// The baseline's encoding: the record (SHAPES 5.2: its change's bytes
    /// copied as they came) built in a scratch buffer, then appended to `rec`
    /// with its length, for `Commit` to check and copy into batches.
    pub fn encode(&mut self, src: &[u8], a: &Ask, seq: u64, stream: u64, rec: &mut Vec<u8>) {
        let b = &mut self.body;
        b.clear();
        b.push(src[a.change.0]);
        put_varint(b, seq);
        b.extend_from_slice(&SESSION.to_le_bytes());
        put_varint(b, a.call);
        put_varint(b, stream);
        b.extend_from_slice(&src[a.change.0 + 1..a.change.1]);
        put_text(rec, b);
    }

    /// Way 1: the record written straight into its batch, once, and what
    /// the apply needs of it, from the spans the ask's parse found.
    pub fn encode_in_place(src: &[u8], a: &Ask, row: u32, seq: u64, stream: u64, now_ms: u64, out: &mut Batcher) -> Op {
        let rest0 = a.change.0 + 1;
        let (batch, at) = out.push(src[a.change.0], seq, a.call, stream, &src[rest0..a.change.1], now_ms);
        let map = |(s, e): (usize, usize)| -> (u32, u32) {
            if e == 0 {
                return (0, 0);
            }
            (u32::try_from(at + s - rest0).unwrap_or(0), u32::try_from(at + e - rest0).unwrap_or(0))
        };
        Op {
            batch,
            slot: row,
            typ: src[a.change.0] & 3,
            nk: a.nk,
            seq,
            key: map(a.key),
            field: map(a.field),
            val: map(a.val),
        }
    }

    /// The bytes the judge's tables hold.
    pub fn bytes_held(&self) -> usize {
        (self.versions.capacity() + self.applied.capacity() + self.slot_seq.capacity() + self.stream_no.capacity()) * 8
    }
}

/// The stand-in for the network: clients that send writes, as P4's writers
/// make them (the same random rows, the same values, the same guards), and
/// method calls. Each write carries the version its row last answered with.
/// A second write to one row in one step carries a version no longer
/// current and is refused, as a real pipelined writer's would be.
#[derive(Debug)]
pub struct Feeder {
    rows: u32,
    x: u32,
    y: u32,
    c: u64,
    /// The version each row's last answer named.
    pub ver: Vec<u64>,
    /// When set, one write in `stale` names an older version (the check).
    pub stale: u64,
    /// Method calls in a thousand writes.
    pub permille: u32,
    /// Calls sent up and not yet answered, by tag: their row.
    pending: BTreeMap<u64, u32>,
    /// Each recent ask's row, by its tag: the answers to the last steps.
    ring: Vec<u32>,
    /// The written numbers are spread by a hash of the write's count, not the
    /// count itself, so a top 10 by `n` is not always the newest writes
    /// (probes/p4-perf/reads).
    pub hashed: bool,
}

/// The number a write sets: its count, or (`hashed`) a hash of it, in 20 bits.
pub fn value_of(c: u64, hashed: bool) -> u32 {
    let x = if hashed {
        let mut h = c.wrapping_add(0x9e37_79b9_7f4a_7c15);
        h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        h ^ (h >> 31)
    } else {
        c
    };
    u32::try_from(x & 0xfffff).unwrap_or(0)
}

/// Tags the feeder remembers rows for: far more than the asks of the steps
/// that can wait for their answers (16 at most, with 256 asks each).
const RING: usize = 1 << 16;

impl Feeder {
    /// Clients over rows `u0` to `u{rows-1}`.
    pub fn new(rows: u32, permille: u32, stale: u64) -> Self {
        Feeder {
            rows: rows.max(1),
            x: 0x9e37_79b9,
            y: 0x2545_f491,
            c: 0,
            ver: vec![0; rows as usize],
            stale,
            permille,
            pending: BTreeMap::new(),
            ring: vec![0; RING],
            hashed: false,
        }
    }

    /// Appends `n` asks to `out`. Writes in the mix P4's writers make: half
    /// set field `n`, half set a whole row, on rows spread evenly, every one
    /// changing its row. With `permille` set, that many in a thousand are a
    /// method call on the row instead.
    pub fn make(&mut self, n: u32, out: &mut Vec<u8>) {
        let mut key = [0u8; 12];
        for _ in 0..n {
            let mut x = self.x;
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            self.x = x;
            let i = x % self.rows;
            let call = self.permille > 0 && {
                let mut y = self.y;
                y ^= y << 13;
                y ^= y >> 17;
                y ^= y << 5;
                self.y = y;
                y % 1000 < self.permille
            };
            let c = self.c;
            let mut guard = self.ver[i as usize];
            if self.stale != 0 && c.is_multiple_of(self.stale) {
                guard = guard.wrapping_sub(1);
            }
            let klen = {
                let mut t = [0u8; 10];
                let mut m = 0;
                let mut v = i;
                loop {
                    t[m] = b'0' + u8::try_from(v % 10).unwrap_or(0);
                    m += 1;
                    v /= 10;
                    if v == 0 {
                        break;
                    }
                }
                key[0] = b'u';
                for j in 0..m {
                    key[1 + j] = t[m - 1 - j];
                }
                1 + m
            };
            let k = &key[..klen];
            let v32 = value_of(c, self.hashed);
            if call {
                out.push(ASK_CALL);
                put_varint(out, c);
                put_varint(out, c + 1);
                out.extend_from_slice(&[1, 1]);
                put_text(out, k);
                out.push(GUARD_VERSION);
                put_varint(out, guard);
                put_varint(out, (c & 0xff) + 1);
                self.pending.insert(c, i);
            } else {
                out.push(ASK_WRITE);
                put_varint(out, c);
                put_varint(out, c + 1);
                if c & 1 == 0 {
                    out.extend_from_slice(&[0, 2, 1]);
                    put_text(out, k);
                    out.push(1);
                    put_text(out, b"n");
                    put_int(out, v32);
                } else {
                    out.extend_from_slice(&[0, 1, 1]);
                    put_text(out, k);
                    put_row(out, v32);
                }
                out.push(GUARD_VERSION);
                put_varint(out, guard);
            }
            self.ring[usize::try_from(c & (RING as u64 - 1)).unwrap_or(0)] = i;
            self.c += 1;
        }
    }

    /// Hears one answer: a write of this step (by its tag), or one
    /// JavaScript made for a call (`from_js`).
    pub fn answer(&mut self, tag: u64, seq: u64, from_js: bool) {
        let row = if from_js {
            match self.pending.remove(&tag) {
                Some(r) => r,
                None => return,
            }
        } else if tag < self.c && self.c - tag <= RING as u64 {
            self.ring[usize::try_from(tag & (RING as u64 - 1)).unwrap_or(0)]
        } else {
            return;
        };
        if seq != REFUSED {
            self.ver[row as usize] = seq;
        }
    }

    /// Hears the answer to a write that waited behind a call on its row
    /// (the fairness rule): its step is gone, so it is named by its row.
    pub fn answer_row(&mut self, row: u32, seq: u64) {
        if seq != REFUSED {
            if let Some(v) = self.ver.get_mut(row as usize) {
                *v = seq;
            }
        }
    }

    /// Calls sent up and not answered yet.
    pub fn pending(&self) -> usize {
        self.pending.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(buf: &[u8]) -> Vec<Ask> {
        let mut out = Vec::new();
        let mut p = 0;
        while p < buf.len() {
            let (a, q) = parse(buf, p).unwrap();
            out.push(a);
            p = q;
        }
        out
    }

    #[test]
    fn the_feeder_makes_p4s_rows_and_values() {
        let mut f = Feeder::new(1000, 0, 0);
        let mut b = Vec::new();
        f.make(4, &mut b);
        let a = asks(&b);
        assert_eq!(a.len(), 4);
        // P4's writers: x = 0x9e3779b9, xorshift 13/17/5, row = x % rows.
        let mut x: u32 = 0x9e37_79b9;
        for (j, ask) in a.iter().enumerate() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            assert_eq!(&b[ask.key.0..ask.key.1], format!("u{}", x % 1000).as_bytes());
            assert_eq!(ask.kind, ASK_WRITE);
            assert_eq!(ask.tag, u64::try_from(j).unwrap());
            assert_eq!(ask.guard, 0);
        }
    }

    #[test]
    fn the_guard_is_judged_at_the_log_end() {
        let mut f = Feeder::new(10, 0, 0);
        let mut b = Vec::new();
        f.make(64, &mut b);
        let a = asks(&b);
        // Rows u0..u9 are slots 0..9.
        let rows: Vec<u32> =
            a.iter().map(|x| std::str::from_utf8(&b[x.key.0 + 1..x.key.1]).unwrap().parse().unwrap()).collect();
        let mut j = Judge::new(10, true, false);
        let mut rec = Vec::new();
        let mut v = Verdicts::default();
        for (x, &r) in a.iter().zip(rows.iter()) {
            let cur = j.versions[r as usize];
            if let Some((seq, st)) = j.decide(&b, x, r, cur, false, &mut v) {
                j.versions[r as usize] = seq;
                j.encode(&b, x, seq, st, &mut rec);
            }
        }
        // All 64 name version 0; only the first write to each row passes.
        let distinct: std::collections::BTreeSet<u32> = rows.iter().copied().collect();
        assert_eq!(v.records as usize, distinct.len());
        assert_eq!(usize::try_from(j.counts[1]).unwrap(), 64 - distinct.len());
    }

    #[test]
    fn a_record_in_place_is_the_record_encoded() {
        let mut f = Feeder::new(1000, 0, 0);
        let mut b = Vec::new();
        f.make(300, &mut b);
        let a = asks(&b);
        let mut j = Judge::new(1000, true, false);
        let mut rec = Vec::new();
        let mut v = Verdicts::default();
        let mut out = Batcher::default();
        let mut ops = Vec::new();
        for (r, x) in a.iter().enumerate() {
            let r = u32::try_from(r).unwrap();
            let (seq, st) = j.decide(&b, x, r, 0, false, &mut v).unwrap();
            j.encode(&b, x, seq, st, &mut rec);
            ops.push(Judge::encode_in_place(&b, x, r, seq, st, 5, &mut out));
        }
        out.close(5);
        let mut c = crate::kernel::Commit::default();
        let mut got = Vec::new();
        c.hand_in(&rec, 300, 5, |x| got.push(x)).unwrap();
        assert_eq!(got, out.done);
        // Each op's spans name its key, field and value in its batch.
        for (op, x) in ops.iter().zip(a.iter()) {
            let bb = &out.done[op.batch as usize];
            assert_eq!(&bb[op.key.0 as usize..op.key.1 as usize], &b[x.key.0..x.key.1]);
            assert_eq!(&bb[op.val.0 as usize..op.val.1 as usize], &b[x.val.0..x.val.1]);
            if x.nk == 2 {
                assert_eq!(&bb[op.field.0 as usize..op.field.1 as usize], b"n");
            }
        }
    }

    #[test]
    fn a_call_parses_with_its_argument() {
        let mut f = Feeder::new(100, 1000, 0);
        let mut b = Vec::new();
        f.make(3, &mut b);
        let a = asks(&b);
        assert!(a.iter().all(|x| x.kind == ASK_CALL));
        assert_eq!(a[2].arg, 3);
        assert_eq!(f.pending(), 3);
        f.answer(1, 7, true);
        assert_eq!(f.pending(), 2);
    }
}
