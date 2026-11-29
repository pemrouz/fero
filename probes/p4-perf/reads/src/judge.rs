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

use crate::kernel::{slot_of, SESSION, SLOTS};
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

/// A path: a count, then its steps. Returns the first step's span and the end.
fn path(buf: &[u8], p: usize) -> Option<((usize, usize), usize)> {
    let (nk, mut q) = value::varint(buf, p)?;
    if nk == 0 || nk > 64 {
        return None;
    }
    let mut key = (0, 0);
    for j in 0..nk {
        let (s, e, r) = step(buf, q)?;
        if j == 0 {
            key = (s, e);
        }
        q = r;
    }
    Some((key, q))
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
            let (key, r) = path(buf, cs + 1)?;
            q = r;
            if kb & 0x20 != 0 {
                q = step(buf, q)?.2;
            }
            if kb & 3 != 2 {
                q = value::skip(buf, q, 0)?;
            }
            a.key = key;
            a.change = (cs, q);
        }
        ASK_CALL => {
            let (call, r) = value::varint(buf, q)?;
            a.call = call;
            let (key, r) = path(buf, r)?;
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

/// FNV-1a, 64 bits, folded to 32 (as the byte store's).
fn hash(key: &[u8]) -> u32 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in key {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    u32::try_from((h ^ (h >> 32)) & 0xffff_ffff).unwrap_or(0)
}

/// Writes `i` in decimal.
fn put_decimal(out: &mut Vec<u8>, mut i: u32) {
    let mut d = [0u8; 10];
    let mut n = 0;
    loop {
        d[n] = b'0' + u8::try_from(i % 10).unwrap_or(0);
        n += 1;
        i /= 10;
        if i == 0 {
            break;
        }
    }
    out.extend(d[..n].iter().rev());
}

/// Form A-R's table from a row's key to its number id, in Rust (way 2 of
/// probes/p4-ids: ids inside one process only; the log keeps keys). The id
/// is the row's place in `data`'s array of rows.
#[derive(Debug)]
pub struct Index {
    /// Open addressing: `hash << 32 | (id + 1)`; 0 is empty.
    index: Vec<u64>,
    mask: usize,
    /// Where each id's key starts in `arena`; one more at the end.
    starts: Vec<u32>,
    arena: Vec<u8>,
}

impl Index {
    /// Rows `u0` to `u{n-1}`, ids 0 to n-1, as P4's setup makes them.
    pub fn fill(n: u32) -> Self {
        let cap = ((n as usize).max(8) * 2).next_power_of_two();
        let mut ix =
            Index { index: vec![0; cap], mask: cap - 1, starts: Vec::with_capacity(n as usize + 1), arena: Vec::new() };
        ix.starts.push(0);
        for i in 0..n {
            ix.arena.push(b'u');
            put_decimal(&mut ix.arena, i);
            ix.starts.push(u32::try_from(ix.arena.len()).unwrap_or(u32::MAX));
            let s = ix.starts[i as usize] as usize;
            let e = ix.arena.len();
            let h = hash(&ix.arena[s..e]);
            let mut j = h as usize & ix.mask;
            while ix.index[j] != 0 {
                j = (j + 1) & ix.mask;
            }
            ix.index[j] = (u64::from(h) << 32) | (u64::from(i) + 1);
        }
        ix
    }

    fn key(&self, id: usize) -> &[u8] {
        &self.arena[self.starts[id] as usize..self.starts[id + 1] as usize]
    }

    fn find_h(&self, key: &[u8], h: u32) -> u32 {
        let mut j = h as usize & self.mask;
        loop {
            let e = self.index[j];
            if e == 0 {
                return NO_ROW;
            }
            if (e >> 32) as u32 == h {
                let id = (e & 0xffff_ffff) as usize - 1;
                if self.key(id) == key {
                    return u32::try_from(id).unwrap_or(NO_ROW);
                }
            }
            j = (j + 1) & self.mask;
        }
    }

    /// Each key's id (`NO_ROW` when it has none) into `out`. Each step is
    /// taken for every key before the next, so the cache misses overlap.
    pub fn find_all(&self, src: &[u8], keys: &[(usize, usize)], hs: &mut Vec<u32>, out: &mut Vec<u32>) {
        hs.clear();
        let mut acc = 0u64;
        for &(s, e) in keys {
            let h = hash(&src[s..e]);
            hs.push(h);
            acc ^= self.index[h as usize & self.mask];
        }
        let mut acc2 = 0u32;
        for &h in hs.iter() {
            let e = self.index[h as usize & self.mask];
            if e != 0 {
                acc2 ^= self.starts[(e & 0xffff_ffff) as usize - 1];
            }
        }
        std::hint::black_box((acc, acc2));
        out.clear();
        for (&(s, e), &h) in keys.iter().zip(hs.iter()) {
            out.push(self.find_h(&src[s..e], h));
        }
    }

    /// The bytes the table holds.
    pub fn bytes_held(&self) -> usize {
        self.index.capacity() * 8 + self.starts.capacity() * 4 + self.arena.capacity()
    }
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
/// and the record's bytes. Rows are named by number: form A-R's id, form
/// B-R's slot in the byte store.
#[derive(Debug)]
pub struct Judge {
    /// Each row's version at the log end: set when a write is taken, before
    /// it commits or is folded (`writer-judging.1`).
    pub versions: Vec<u64>,
    /// Each row's version as last handed up (A-R) or applied (B-R). Only the
    /// planted mistake judges against it.
    pub applied: Vec<u64>,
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
    /// A judge over `rows` rows, every one at version 0.
    pub fn new(rows: usize) -> Self {
        Judge {
            versions: vec![0; rows],
            applied: vec![0; rows],
            slot_seq: vec![0; SLOTS],
            stream_no: vec![0; SLOTS],
            body: Vec::with_capacity(256),
            plant: PLANT_NONE,
            audit: None,
            counts: [0; 4],
        }
    }

    /// Judges one write of `src` whose row is `row`. A write taken is
    /// stamped with its slot's next sequence (`slot-sequence.1`), becomes its
    /// row's version at the log end, and is appended to `rec` as a record
    /// (SHAPES 5.2: its change's bytes copied as they came, `encode once`).
    pub fn judge(&mut self, src: &[u8], a: &Ask, row: u32, from_js: bool, rec: &mut Vec<u8>, v: &mut Verdicts) {
        let k = usize::from(from_js) * 2;
        if row == NO_ROW {
            // absent-row: the probe never writes a row that is not there
            self.counts[k + 1] += 1;
            v.answers.push((a.tag, REFUSED));
            return;
        }
        let r = row as usize;
        let cur = if self.plant == PLANT_APPLIED { self.applied[r] } else { self.versions[r] };
        let ok = cur == a.guard || (from_js && self.plant == PLANT_TRUST);
        if !ok {
            self.counts[k + 1] += 1;
            if let Some(au) = &mut self.audit {
                au.push([u64::from(row), a.guard, REFUSED, u64::from(from_js)]);
            }
            v.answers.push((a.tag, REFUSED)); // refused `conflict`, with the row's current version
            return;
        }
        let key = &src[a.key.0..a.key.1];
        let slot = slot_of(key);
        self.slot_seq[slot] += 1;
        self.stream_no[slot] += 1;
        let seq = self.slot_seq[slot];
        self.versions[r] = seq;
        if let Some(au) = &mut self.audit {
            au.push([u64::from(row), a.guard, seq, u64::from(from_js)]);
        }
        let b = &mut self.body;
        b.clear();
        b.push(src[a.change.0]);
        put_varint(b, seq);
        b.extend_from_slice(&SESSION.to_le_bytes());
        put_varint(b, a.call);
        put_varint(b, self.stream_no[slot]);
        b.extend_from_slice(&src[a.change.0 + 1..a.change.1]);
        put_text(rec, b);
        self.counts[k] += 1;
        v.answers.push((a.tag, seq));
        v.ids.push(row);
        v.seqs.push(seq);
        v.records += 1;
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
    /// This step's first tag, and each of its asks' rows.
    c0: u64,
    step_rows: Vec<u32>,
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
            c0: 0,
            step_rows: Vec::new(),
            hashed: false,
        }
    }

    /// Appends `n` asks to `out`. Writes in the mix P4's writers make: half
    /// set field `n`, half set a whole row, on rows spread evenly, every one
    /// changing its row. With `permille` set, that many in a thousand are a
    /// method call on the row instead.
    pub fn make(&mut self, n: u32, out: &mut Vec<u8>) {
        self.c0 = self.c;
        self.step_rows.clear();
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
            self.step_rows.push(i);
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
        } else {
            match usize::try_from(tag.wrapping_sub(self.c0)).ok().and_then(|j| self.step_rows.get(j)) {
                Some(&r) => r,
                None => return,
            }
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
    fn the_index_finds_every_key() {
        let ix = Index::fill(5000);
        let src = b"u0u4999u5000u12";
        let keys = [(0, 2), (2, 7), (7, 12), (12, 15)];
        let (mut hs, mut out) = (Vec::new(), Vec::new());
        ix.find_all(src, &keys, &mut hs, &mut out);
        assert_eq!(out, vec![0, 4999, NO_ROW, 12]);
    }

    #[test]
    fn the_guard_is_judged_at_the_log_end() {
        let mut f = Feeder::new(10, 0, 0);
        let mut b = Vec::new();
        f.make(64, &mut b);
        let a = asks(&b);
        let ix = Index::fill(10);
        let keys: Vec<(usize, usize)> = a.iter().map(|x| x.key).collect();
        let (mut hs, mut rows) = (Vec::new(), Vec::new());
        ix.find_all(&b, &keys, &mut hs, &mut rows);
        let mut j = Judge::new(10);
        let mut rec = Vec::new();
        let mut v = Verdicts::default();
        for (x, &r) in a.iter().zip(rows.iter()) {
            j.judge(&b, x, r, false, &mut rec, &mut v);
        }
        // All 64 name version 0; only the first write to each row passes.
        let distinct: std::collections::BTreeSet<u32> = rows.iter().copied().collect();
        assert_eq!(v.records as usize, distinct.len());
        assert_eq!(usize::try_from(j.counts[1]).unwrap(), 64 - distinct.len());
        // The planted mistake lets them all pass.
        let mut j2 = Judge::new(10);
        j2.plant = PLANT_APPLIED;
        let mut v2 = Verdicts::default();
        for (x, &r) in a.iter().zip(rows.iter()) {
            j2.judge(&b, x, r, false, &mut rec, &mut v2);
        }
        assert_eq!(v2.records, 64);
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
