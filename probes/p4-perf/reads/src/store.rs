//! The rows, held as bytes: each row is its key, its version and its value
//! (SHAPES 4), as V5-21 item 1 names a row in a snapshot. A small hash index
//! finds a row's slot from its key. Committed records (SHAPES 5.2, in batches
//! as 5.3) are applied here, in Rust.
//!
//! When `notify` is on, each applied record leaves a notice for JavaScript:
//! which key changed, its new version, its new bytes, and, the first time the
//! row changes since the last `take`, the bytes it had before. That last part
//! is `data`'s `prev`, and it is also the image a read gets while `data` has
//! not yet been told (`shadowing`): reads must see the rows as `data` knows
//! them, not as a thread ahead of it has made them.
//!
//! Copied from probes/p4-bytes/src/store.rs. Changed here: the shadow keeps
//! the version `data` was told as well as the bytes (`read_slot_ver`), so a
//! method judged in JavaScript can read the row and its version as `data`
//! knows them; a record that changes nothing `data` can see is shadowed too,
//! for its version; and `find_all` gives the judge many slots at once.
//!
//! Changed again for probes/p4-perf/main: a lean mode (`lean`). A notice is
//! then only its flags, the key and the new version. The bytes a row had
//! before go to a buffer of their own (`images`), kept one window longer
//! (`told_images`), so `fetch` can give JavaScript the new and the old bytes
//! of every row told, in one crossing, only when a reader asks.

use crate::value::{self, put_text, put_varint};
use std::vec::Vec;

/// Notice flags: bits 0 to 1 are the change (0 update, 1 add, 2 remove).
pub const N_REMOVE: u8 = 2;
/// Notice flag: the add of a row `data` did not hold.
pub const N_ADD: u8 = 1;
/// Notice flag: the bytes the row had before follow.
pub const N_PREV: u8 = 4;
/// Notice flag: the record changed nothing `data` can see (a field set to the
/// same plain value); only the version moved.
pub const N_SAME: u8 = 8;

/// Why a record or a call was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// A length does not decode, or runs past the bytes.
    Framing,
    /// A key path the probe does not apply: not one text step, or one text
    /// step and one field name.
    Path,
    /// A field write to a row that is not live.
    NotLive,
    /// A field write to a row that is not an object.
    NotObject,
    /// A value is malformed.
    Value,
    /// The caller's buffer is too small.
    Small,
}

impl Refused {
    /// The message, ending in a zero byte for Node's C interface.
    pub fn message(self) -> &'static [u8] {
        match self {
            Refused::Framing => b"p4-rust-judge: a length does not decode or runs past the bytes\0",
            Refused::Path => b"p4-rust-judge: a key path this probe does not apply\0",
            Refused::NotLive => b"p4-rust-judge: a field write to a row that is not live\0",
            Refused::NotObject => b"p4-rust-judge: a field write to a row that is not an object\0",
            Refused::Value => b"p4-rust-judge: a malformed value\0",
            Refused::Small => b"p4-rust-judge: the buffer is too small\0",
        }
    }
}

/// A shadow mark: the row's bytes are as `data` knows them; only its
/// version moved.
const LIVE: u32 = u32::MAX;

/// Bytes of a key kept in the row's slot as well, so a lookup of a short key
/// compares it there and does not go to the row's buffer.
const KIN: usize = 16;

/// One row: its version, where its key ends, the key's first bytes, and its
/// bytes (key, then value).
#[derive(Debug, Default)]
struct Row {
    ver: u64,
    klen: u32,
    dead: bool,
    kin: [u8; KIN],
    bytes: Vec<u8>,
}

impl Row {
    fn key(&self) -> &[u8] {
        &self.bytes[..self.klen as usize]
    }
    fn value(&self) -> &[u8] {
        &self.bytes[self.klen as usize..]
    }
    fn is(&self, key: &[u8]) -> bool {
        let n = key.len();
        if self.klen as usize != n {
            return false;
        }
        if n <= KIN {
            return &self.kin[..n] == key;
        }
        self.kin[..] == key[..KIN] && self.bytes[KIN..n] == key[KIN..]
    }
}

/// FNV-1a, 64 bits, folded to 32.
fn hash(key: &[u8]) -> u32 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in key {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    u32::try_from((h ^ (h >> 32)) & 0xffff_ffff).unwrap_or(0)
}

/// The rows.
#[derive(Debug)]
pub struct Store {
    /// Open addressing: `hash << 32 | (slot + 1)`; 0 is empty.
    index: Vec<u64>,
    mask: usize,
    rows: Vec<Row>,
    live: usize,
    told_live: usize,
    /// Leave notices for JavaScript.
    pub notify: bool,
    /// Reads see the rows as `data` was last told (a thread applies ahead).
    pub shadowing: bool,
    notices: Vec<u8>,
    gen: u32,
    shadow_gen: Vec<u32>,
    /// Per slot: where the image's length starts in `notices`, plus one; 0 when
    /// the row was not live as `data` knows it.
    shadow_at: Vec<u32>,
    /// Per slot: the version `data` was told, while the slot is shadowed.
    shadow_ver: Vec<u64>,
    scratch: Vec<u8>,
    hs: Vec<u32>,
    spans_buf: Vec<Span>,
    in_batch: bool,
    /// Lean notices: flags, key and version only; the old bytes go to
    /// `images`, and nothing else is copied.
    pub lean: bool,
    /// Each notice carries the row's slot after its version (probes/p4-perf/reads).
    pub slot_notices: bool,
    /// Lean: the old bytes of rows changed in this window (the shadow's).
    images: Vec<u8>,
    /// Lean: the window last taken: its old bytes, and per notice its slot
    /// and where its old bytes start in `told_images`, plus one (0: none).
    told_images: Vec<u8>,
    meta: Vec<(u32, u32)>,
    told_meta: Vec<(u32, u32)>,
    /// Notices in this window.
    pub noticed: u64,
    /// A planted mistake for the check: skip every n-th field write.
    pub plant_skip: u64,
    /// A planted mistake for the check: `fetch` gives the rows as applied,
    /// not as `data` knows them.
    pub plant_live: bool,
    fields: u64,
    /// Counters: records applied, batches applied, records refused.
    pub applied: u64,
    pub batches: u64,
    pub refused: u64,
}

impl Default for Store {
    fn default() -> Self {
        Store::with_capacity(16)
    }
}

impl Store {
    /// An empty store with room for about `n` rows before its index grows.
    pub fn with_capacity(n: usize) -> Self {
        let cap = (n.max(8) * 2).next_power_of_two();
        Store {
            index: vec![0; cap],
            mask: cap - 1,
            rows: Vec::with_capacity(n),
            live: 0,
            told_live: 0,
            notify: false,
            shadowing: false,
            notices: Vec::new(),
            gen: 1,
            shadow_gen: Vec::with_capacity(n),
            shadow_at: Vec::with_capacity(n),
            shadow_ver: Vec::with_capacity(n),
            scratch: Vec::new(),
            hs: Vec::new(),
            spans_buf: Vec::new(),
            in_batch: false,
            lean: false,
            slot_notices: false,
            images: Vec::new(),
            told_images: Vec::new(),
            meta: Vec::new(),
            told_meta: Vec::new(),
            noticed: 0,
            plant_skip: 0,
            plant_live: false,
            fields: 0,
            applied: 0,
            batches: 0,
            refused: 0,
        }
    }

    /// Fills `n` rows `u0` to `u{n-1}`, each `{ name: 'user', n: i, tags:
    /// ['a', 'b'] }` at version 0, as P4's setup does.
    pub fn fill(&mut self, n: u32) {
        let mut v = Vec::with_capacity(64);
        for i in 0..n {
            let key = format!("u{i}");
            v.clear();
            value::put_row(&mut v, i);
            let slot = self.add_slot(key.as_bytes());
            let r = &mut self.rows[slot];
            r.bytes.extend_from_slice(&v);
            r.dead = false;
            self.live += 1;
        }
        self.told_live = self.live;
    }

    /// The slot of `key`, live or not.
    fn find(&self, key: &[u8]) -> Option<usize> {
        self.find_h(key, hash(key))
    }

    fn find_h(&self, key: &[u8], h: u32) -> Option<usize> {
        let mut i = h as usize & self.mask;
        loop {
            let e = self.index[i];
            if e == 0 {
                return None;
            }
            if (e >> 32) as u32 == h {
                let slot = (e & 0xffff_ffff) as usize - 1;
                if self.rows[slot].is(key) {
                    return Some(slot);
                }
            }
            i = (i + 1) & self.mask;
        }
    }

    /// Brings the index entries, the slots and, with `bytes`, the row buffers
    /// of many keys into the cache, each step for all keys before the next,
    /// so the misses overlap instead of coming one after another. Fills `hs`
    /// with the keys' hashes. Changes nothing.
    pub fn warm<'k>(&self, keys: impl Iterator<Item = &'k [u8]> + Clone, hs: &mut Vec<u32>, bytes: bool) {
        hs.clear();
        let mut acc = 0u64;
        for k in keys {
            let h = hash(k);
            hs.push(h);
            acc ^= self.index[h as usize & self.mask];
        }
        let mut acc2 = 0u64;
        for &h in hs.iter() {
            let e = self.index[h as usize & self.mask];
            if e != 0 && (e >> 32) as u32 == h {
                let r = &self.rows[(e & 0xffff_ffff) as usize - 1];
                acc2 ^= r.ver;
                if bytes {
                    acc2 ^= u64::from(r.bytes.first().copied().unwrap_or(0));
                }
            }
        }
        std::hint::black_box((acc, acc2));
    }

    /// Each key's slot (`u32::MAX` when it has none) into `out`: the judge's
    /// lookup. `keys` are spans of `src`. The misses overlap ([`Store::warm`]).
    pub fn find_all(&self, src: &[u8], keys: &[(usize, usize)], hs: &mut Vec<u32>, out: &mut Vec<u32>) {
        self.warm(keys.iter().map(|&(s, e)| &src[s..e]), hs, false);
        out.clear();
        for (&(s, e), &h) in keys.iter().zip(hs.iter()) {
            out.push(self.find_h(&src[s..e], h).map_or(u32::MAX, |x| u32::try_from(x).unwrap_or(u32::MAX)));
        }
    }

    /// Each key's newest version (as [`Store::version`]) into `out`, `None`
    /// when it is not live. The lookups' misses overlap ([`Store::warm`]).
    pub fn versions<'k>(
        &self,
        keys: impl Iterator<Item = &'k [u8]> + Clone,
        hs: &mut Vec<u32>,
        out: &mut Vec<Option<u64>>,
    ) {
        self.warm(keys.clone(), hs, false);
        out.clear();
        for (k, &h) in keys.zip(hs.iter()) {
            out.push(self.find_h(k, h).and_then(|s| {
                let r = &self.rows[s];
                (!r.dead).then_some(r.ver)
            }));
        }
    }

    /// A new slot for `key` (not in the index), dead, with no value yet.
    fn add_slot(&mut self, key: &[u8]) -> usize {
        if (self.rows.len() + 1) * 2 > self.index.len() {
            self.grow();
        }
        let slot = self.rows.len();
        let h = hash(key);
        let mut i = h as usize & self.mask;
        while self.index[i] != 0 {
            i = (i + 1) & self.mask;
        }
        self.index[i] = (u64::from(h) << 32) | (slot as u64 + 1);
        let mut bytes = Vec::with_capacity(key.len() + 40);
        bytes.extend_from_slice(key);
        let mut kin = [0u8; KIN];
        let n = key.len().min(KIN);
        kin[..n].copy_from_slice(&key[..n]);
        self.rows.push(Row { ver: 0, klen: u32::try_from(key.len()).unwrap_or(u32::MAX), dead: true, kin, bytes });
        self.shadow_gen.push(0);
        self.shadow_at.push(0);
        self.shadow_ver.push(0);
        slot
    }

    fn grow(&mut self) {
        let cap = self.index.len() * 2;
        let mut index = vec![0u64; cap];
        let mask = cap - 1;
        for &e in &self.index {
            if e != 0 {
                let mut i = (e >> 32) as usize & mask;
                while index[i] != 0 {
                    i = (i + 1) & mask;
                }
                index[i] = e;
            }
        }
        self.index = index;
        self.mask = mask;
    }

    // ── reads (JavaScript's, through the crossing) ─────────────────────────

    /// Whether a slot is in the shadow: changed since `data` was last told.
    fn shadowed(&self, slot: usize) -> bool {
        self.shadowing && self.shadow_gen[slot] == self.gen
    }

    /// A slot's value as `data` knows it.
    pub fn read_slot(&self, slot: usize) -> Option<&[u8]> {
        self.read_slot_ver(slot).map(|(v, _)| v)
    }

    /// A slot's value and version as `data` knows them.
    pub fn read_slot_ver(&self, slot: usize) -> Option<(&[u8], u64)> {
        let r = self.rows.get(slot)?;
        if self.shadowed(slot) {
            let at = self.shadow_at[slot];
            let told = self.shadow_ver[slot];
            if at == LIVE {
                return (!r.dead).then(|| (r.value(), told));
            }
            let at = at as usize;
            if at == 0 {
                return None;
            }
            let buf = if self.lean { &self.images } else { &self.notices };
            let (s, e) = value::text_end(buf, at - 1)?;
            return Some((&buf[s..e], told));
        }
        (!r.dead).then(|| (r.value(), r.ver))
    }

    /// A slot's value and version as applied (not as `data` was told).
    pub fn live_ver(&self, slot: usize) -> Option<(&[u8], u64)> {
        let r = self.rows.get(slot)?;
        (!r.dead).then(|| (r.value(), r.ver))
    }

    /// A row's value and version as `data` knows them.
    pub fn read_ver(&self, key: &[u8]) -> Option<(&[u8], u64)> {
        self.read_slot_ver(self.find(key)?)
    }

    /// A row's value as `data` knows it.
    pub fn read(&self, key: &[u8]) -> Option<&[u8]> {
        self.read_slot(self.find(key)?)
    }

    /// A row's slot, if `data` knows it as live.
    pub fn slot_of(&self, key: &[u8]) -> Option<usize> {
        let s = self.find(key)?;
        self.read_slot(s).map(|_| s)
    }

    /// A row's newest version, applied or not yet told: the judge's read.
    pub fn version(&self, key: &[u8]) -> Option<u64> {
        let r = &self.rows[self.find(key)?];
        (!r.dead).then_some(r.ver)
    }

    /// Live rows as `data` knows them.
    pub fn size(&self) -> usize {
        if self.shadowing {
            self.told_live
        } else {
            self.live
        }
    }

    /// Rows from `start` in slot order, each as `text` key then `text` value,
    /// as many as fit in `dst`. Returns the bytes filled and the next slot.
    pub fn dump(&self, start: usize, dst: &mut [u8], slots: bool) -> (usize, usize) {
        let mut p = 0;
        let mut out = Vec::new();
        let mut slot = start;
        while slot < self.rows.len() {
            if let Some(v) = self.read_slot(slot) {
                out.clear();
                if slots {
                    put_varint(&mut out, slot as u64);
                }
                put_text(&mut out, self.rows[slot].key());
                put_text(&mut out, v);
                if p + out.len() > dst.len() {
                    break;
                }
                dst[p..p + out.len()].copy_from_slice(&out);
                p += out.len();
            }
            slot += 1;
        }
        (p, slot)
    }

    /// The bytes the rows hold: each row's buffer and slot, and the index.
    pub fn bytes_held(&self) -> usize {
        let rows: usize = self.rows.iter().map(|r| r.bytes.capacity()).sum();
        rows + self.rows.capacity() * size_of::<Row>()
            + self.index.len() * 8
            + (self.shadow_gen.capacity() + self.shadow_at.capacity()) * 4
            + self.shadow_ver.capacity() * 8
    }

    /// Live rows applied, told or not.
    pub fn live(&self) -> usize {
        self.live
    }

    /// Bytes of notices waiting.
    pub fn waiting(&self) -> usize {
        self.notices.len()
    }

    // ── data's own writes (not the log path) ───────────────────────────────

    /// Sets a row's whole value, as `data`'s own write through its store does
    /// (`data` makes its change record itself, so no notice). Keeps the
    /// version. Returns whether the row was live.
    pub fn put(&mut self, key: &[u8], val: &[u8]) -> bool {
        let slot = match self.find(key) {
            Some(s) => s,
            None => self.add_slot(key),
        };
        let r = &mut self.rows[slot];
        let was = !r.dead;
        r.bytes.truncate(r.klen as usize);
        r.bytes.extend_from_slice(val);
        r.dead = false;
        if !was {
            self.live += 1;
            self.told_live += 1;
        }
        was
    }

    /// Removes a row, as `data`'s own remove through its store does.
    pub fn del(&mut self, key: &[u8]) -> bool {
        let Some(slot) = self.find(key) else { return false };
        let r = &mut self.rows[slot];
        if r.dead {
            return false;
        }
        r.dead = true;
        r.bytes.truncate(r.klen as usize);
        self.live -= 1;
        self.told_live -= 1;
        true
    }

    // ── the fold, in Rust ──────────────────────────────────────────────────

    /// Where each record's body sits in a committed batch (SHAPES 5.3), and
    /// where its row's key sits. Checks the framing whole first.
    pub fn spans(b: &[u8], out: &mut Vec<Span>) -> Result<(), Refused> {
        out.clear();
        if b.len() < 59 + 4 {
            return Err(Refused::Framing);
        }
        let blen = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
        let count = u32::from_le_bytes([b[55], b[56], b[57], b[58]]);
        if blen != b.len() {
            return Err(Refused::Framing);
        }
        let end = blen - 4;
        let mut p = 59;
        for _ in 0..count {
            let (len, body) = value::size(b, p).ok_or(Refused::Framing)?;
            let rend = body.checked_add(len).ok_or(Refused::Framing)?;
            if rend > end {
                return Err(Refused::Framing);
            }
            let key = record_key(&b[body..rend]).map_or((0, 0), |(s, e)| (body + s, body + e));
            out.push(Span { body, end: rend, key });
            p = rend;
        }
        Ok(())
    }

    /// Opens a batch: until it closes, `take` waits.
    pub fn begin_batch(&mut self) {
        self.in_batch = true;
    }

    /// Closes a batch.
    pub fn end_batch(&mut self) {
        self.in_batch = false;
        self.batches += 1;
    }

    /// Whether a batch is part applied.
    pub fn in_batch(&self) -> bool {
        self.in_batch
    }

    /// Applies some records of a batch, their rows brought into the cache
    /// first. A record that is refused is counted and skipped, as `data`'s
    /// lane rejects one record alone.
    pub fn apply_spans(&mut self, b: &[u8], spans: &[Span]) {
        let mut hs = std::mem::take(&mut self.hs);
        self.warm(spans.iter().map(|s| &b[s.key.0..s.key.1]), &mut hs, true);
        self.hs = hs;
        for s in spans {
            match self.apply_record(&b[s.body..s.end]) {
                Ok(()) => self.applied += 1,
                Err(_) => self.refused += 1,
            }
        }
    }

    /// Applies one committed batch (SHAPES 5.3) whole. Returns its records.
    pub fn apply_batch(&mut self, b: &[u8]) -> Result<u32, Refused> {
        let mut spans = std::mem::take(&mut self.spans_buf);
        let r = Store::spans(b, &mut spans);
        if r.is_ok() {
            self.begin_batch();
            for c in spans.chunks(32) {
                self.apply_spans(b, c);
            }
            self.end_batch();
        }
        let n = u32::try_from(spans.len()).unwrap_or(u32::MAX);
        self.spans_buf = spans;
        r.map(|()| n)
    }

    /// Applies one record's body (SHAPES 5.2 after its length).
    pub fn apply_record(&mut self, rec: &[u8]) -> Result<(), Refused> {
        let byte = |i: usize| rec.get(i).copied().ok_or(Refused::Framing);
        let mut p = 0;
        let kind = byte(p)?;
        p += 1;
        let typ = kind & 3;
        if kind & 0x80 != 0 {
            while byte(p)? & 0x80 != 0 {
                p += 1;
            }
            p += 1;
        }
        let (seq, q) = value::varint(rec, p).ok_or(Refused::Framing)?;
        p = q + 8; // the session id
        p = value::varint(rec, p).ok_or(Refused::Framing)?.1; // call id
        p = value::varint(rec, p).ok_or(Refused::Framing)?.1; // write number
        if kind & 0x40 != 0 {
            p = value::text_end(rec, p).ok_or(Refused::Framing)?.1 + 2;
            p = value::varint(rec, p).ok_or(Refused::Framing)?.1;
        }
        let (nk, q) = value::varint(rec, p).ok_or(Refused::Framing)?;
        p = q;
        if nk == 0 || nk > 2 {
            return Err(Refused::Path);
        }
        let (ks, ke) = text_step(rec, p)?;
        p = ke;
        let field = if nk == 2 {
            let (fs, fe) = text_step(rec, p)?;
            p = fe;
            Some((fs, fe))
        } else {
            None
        };
        if kind & 0x20 != 0 {
            // `at`: one step; the row's key is already in the path
            p = match byte(p)? {
                1 => value::text_end(rec, p + 1).ok_or(Refused::Framing)?.1,
                2 => value::varint(rec, p + 1).ok_or(Refused::Framing)?.1,
                _ => return Err(Refused::Path),
            };
        }
        let val = if typ == 2 {
            None
        } else {
            let e = value::skip(rec, p, 0).ok_or(Refused::Value)?;
            Some((p, e))
        };
        let key = &rec[ks..ke];
        match (typ, field, val) {
            (0 | 1, None, Some((vs, ve))) => {
                self.set_row(key, &rec[vs..ve], seq);
                Ok(())
            }
            (0, Some((fs, fe)), Some((vs, ve))) => self.set_field(key, &rec[fs..fe], Some(&rec[vs..ve]), seq),
            (2, None, None) => {
                self.remove_row(key, seq);
                Ok(())
            }
            (2, Some((fs, fe)), None) => self.set_field(key, &rec[fs..fe], None, seq),
            _ => Err(Refused::Path),
        }
    }

    /// Starts a notice: its flags, key and version, and the bytes the row had
    /// before when this is its first change since the last take. Keeps the
    /// shadow up to date.
    fn note(&mut self, slot: usize, op: u8, same: bool, told: u64) {
        let first = self.shadow_gen[slot] != self.gen;
        // No image of the bytes `data` knows is kept yet in this window.
        let need = first || self.shadow_at[slot] == LIVE;
        let r = &self.rows[slot];
        let had = !r.dead;
        let prev = need && had && !same;
        let flags = op | if prev { N_PREV } else { 0 } | if same { N_SAME } else { 0 };
        let lean = self.lean;
        let n = &mut self.notices;
        n.push(flags);
        put_text(n, r.key());
        put_varint(n, r.ver);
        if self.slot_notices {
            put_varint(n, slot as u64);
        }
        self.noticed += 1;
        if first {
            self.shadow_gen[slot] = self.gen;
            self.shadow_ver[slot] = told;
        }
        let mut prev_at = 0u32;
        if !same && need {
            self.shadow_at[slot] = 0;
            if prev {
                let img = if lean { &mut self.images } else { &mut self.notices };
                prev_at = u32::try_from(img.len() + 1).unwrap_or(0);
                self.shadow_at[slot] = prev_at;
                put_text(img, r.value());
            }
        } else if same && first {
            self.shadow_at[slot] = LIVE; // the bytes did not change; the version did
        }
        if lean {
            self.meta.push((u32::try_from(slot).unwrap_or(u32::MAX), prev_at));
        }
    }

    /// Ends a notice with the row's new bytes.
    fn note_new(&mut self, slot: usize) {
        if self.lean {
            return; // lean: the new bytes stay here until `fetch`
        }
        let r = &self.rows[slot];
        put_text(&mut self.notices, r.value());
    }

    fn set_row(&mut self, key: &[u8], val: &[u8], seq: u64) {
        let slot = match self.find(key) {
            Some(s) => s,
            None => self.add_slot(key),
        };
        let was = !self.rows[slot].dead;
        let told = self.rows[slot].ver;
        if self.notify {
            // Versions first, so the notice names the new one.
            let op = if was { 0 } else { N_ADD };
            self.rows[slot].ver = seq;
            self.note(slot, op, false, told);
        }
        let r = &mut self.rows[slot];
        r.ver = seq;
        r.bytes.truncate(r.klen as usize);
        r.bytes.extend_from_slice(val);
        r.dead = false;
        if !was {
            self.live += 1;
        }
        if self.notify {
            self.note_new(slot);
        }
    }

    fn remove_row(&mut self, key: &[u8], seq: u64) {
        let Some(slot) = self.find(key) else { return };
        if self.rows[slot].dead {
            return; // idempotent, as data's remove is
        }
        let told = self.rows[slot].ver;
        self.rows[slot].ver = seq;
        if self.notify {
            self.note(slot, N_REMOVE, false, told);
        }
        let r = &mut self.rows[slot];
        r.dead = true;
        r.bytes.truncate(r.klen as usize);
        self.live -= 1;
    }

    /// Sets (`Some`) or deletes (`None`) one field of a live object row.
    fn set_field(&mut self, key: &[u8], name: &[u8], val: Option<&[u8]>, seq: u64) -> Result<(), Refused> {
        let Some(slot) = self.find(key) else { return Err(Refused::NotLive) };
        if self.rows[slot].dead {
            return Err(Refused::NotLive);
        }
        self.fields += 1;
        if self.plant_skip > 0 && self.fields.is_multiple_of(self.plant_skip) {
            return Ok(()); // the planted mistake: the field write is lost
        }
        let f = value::field(self.rows[slot].value(), name).ok_or(Refused::NotObject)?;
        let k = self.rows[slot].klen as usize;
        // What data would see: a plain value set to itself, or a field that
        // is not there deleted, changes nothing (no-phantom-events).
        let same = match (val, f.found) {
            (Some(v), Some((_, vs, ve))) => value::by_value(v) && &self.rows[slot].bytes[k + vs..k + ve] == v,
            (None, None) => true,
            _ => false,
        };
        let told = self.rows[slot].ver;
        self.rows[slot].ver = seq;
        if self.notify {
            self.note(slot, 0, same, told);
        }
        if same {
            return Ok(());
        }
        let Store { rows, scratch, .. } = self;
        let r = &mut rows[slot];
        match (val, f.found) {
            (Some(v), Some((_, vs, ve))) if ve - vs == v.len() => {
                r.bytes[k + vs..k + ve].copy_from_slice(v); // in place
            }
            (Some(v), _) => {
                scratch.clear();
                scratch.extend_from_slice(&r.bytes[..k]);
                value::with_field(&r.bytes[k..], &f, name, v, scratch);
                std::mem::swap(&mut r.bytes, scratch);
            }
            (None, _) => {
                scratch.clear();
                scratch.extend_from_slice(&r.bytes[..k]);
                value::without_field(&r.bytes[k..], &f, scratch);
                std::mem::swap(&mut r.bytes, scratch);
            }
        }
        if self.notify {
            self.note_new(slot);
        }
        Ok(())
    }

    /// Hands the notices to JavaScript and starts a new window: from here on
    /// `data` knows the rows as they are now. Refused whole when they do not
    /// fit, and then nothing changes.
    pub fn take(&mut self, dst: &mut [u8]) -> Result<usize, Refused> {
        let n = self.notices.len();
        if n > dst.len() {
            return Err(Refused::Small);
        }
        dst[..n].copy_from_slice(&self.notices);
        self.notices.clear();
        self.gen = self.gen.wrapping_add(1).max(1);
        self.told_live = self.live;
        if self.lean {
            // The old bytes of the window just taken stay one window more,
            // for `fetch`; the window before that is dropped.
            std::mem::swap(&mut self.images, &mut self.told_images);
            self.images.clear();
            std::mem::swap(&mut self.meta, &mut self.told_meta);
            self.meta.clear();
        }
        self.noticed = 0;
        Ok(n)
    }

    /// Lean: the rows of the window last taken, as `data` was told them, in
    /// notice order: for each notice its new bytes (as `data` knows the row
    /// now) and its old bytes (when the notice carried the first change of
    /// its row in that window), each as a varint of its length plus one (0:
    /// none) and the bytes. Refused whole when they do not fit.
    pub fn fetch(&self, dst: &mut [u8]) -> Result<usize, Refused> {
        let mut out = Vec::with_capacity(self.told_meta.len() * 64);
        for &(slot, prev_at) in &self.told_meta {
            let now = if self.plant_live {
                self.live_ver(slot as usize).map(|(v, _)| v)
            } else {
                self.read_slot(slot as usize)
            };
            match now {
                Some(v) => {
                    put_varint(&mut out, v.len() as u64 + 1);
                    out.extend_from_slice(v);
                }
                None => out.push(0),
            }
            if prev_at == 0 {
                out.push(0);
            } else {
                let (s, e) = value::text_end(&self.told_images, prev_at as usize - 1).ok_or(Refused::Framing)?;
                put_varint(&mut out, (e - s) as u64 + 1);
                out.extend_from_slice(&self.told_images[s..e]);
            }
        }
        if out.len() > dst.len() {
            return Err(Refused::Small);
        }
        dst[..out.len()].copy_from_slice(&out);
        Ok(out.len())
    }
}

/// Where one record's body sits in a batch, and its row's key.
#[derive(Debug, Clone, Copy, Default)]
pub struct Span {
    /// Where the body starts (after the record's length).
    pub body: usize,
    /// Where it ends.
    pub end: usize,
    /// Where the row's key starts and ends; (0, 0) when it does not parse.
    pub key: (usize, usize),
}

/// Where a record body's row key sits (SHAPES 5.2 fields 2 to 7 and the
/// first key step), for bringing the row into the cache before it applies.
fn record_key(rec: &[u8]) -> Option<(usize, usize)> {
    let kind = *rec.first()?;
    let mut p = 1;
    if kind & 0x80 != 0 {
        while *rec.get(p)? & 0x80 != 0 {
            p += 1;
        }
        p += 1;
    }
    p = value::varint(rec, p)?.1 + 8;
    p = value::varint(rec, p)?.1;
    p = value::varint(rec, p)?.1;
    if kind & 0x40 != 0 {
        p = value::text_end(rec, p)?.1 + 2;
        p = value::varint(rec, p)?.1;
    }
    p = value::varint(rec, p)?.1;
    match rec.get(p)? {
        1 => value::text_end(rec, p + 1),
        _ => None,
    }
}

/// One key step that is text (tag 1): where its bytes start and end.
fn text_step(rec: &[u8], p: usize) -> Result<(usize, usize), Refused> {
    match rec.get(p) {
        Some(1) => value::text_end(rec, p + 1).ok_or(Refused::Framing),
        Some(_) => Err(Refused::Path),
        None => Err(Refused::Framing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::{put_int, put_row};

    /// One record as SHAPES 5.2, as JavaScript's encoder writes it.
    fn rec(out: &mut Vec<u8>, typ: u8, seq: u64, key: &str, field: Option<&str>, val: Option<&[u8]>) {
        let mut b = vec![typ];
        put_varint(&mut b, seq);
        b.extend_from_slice(&[0; 8]);
        put_varint(&mut b, 1);
        put_varint(&mut b, 1);
        b.push(if field.is_some() { 2 } else { 1 });
        b.push(1);
        put_text(&mut b, key.as_bytes());
        if let Some(f) = field {
            b.push(1);
            put_text(&mut b, f.as_bytes());
        }
        if let Some(v) = val {
            b.extend_from_slice(v);
        }
        put_text(out, &b);
    }

    fn batch(records: &[u8], n: u32) -> Vec<u8> {
        let mut b = Vec::new();
        let len = u32::try_from(59 + records.len() + 4).unwrap();
        b.extend_from_slice(&len.to_le_bytes());
        b.extend_from_slice(&[0; 51]);
        b.extend_from_slice(&n.to_le_bytes());
        b.extend_from_slice(records);
        b.extend_from_slice(&[0; 4]);
        b
    }

    fn int(n: u32) -> Vec<u8> {
        let mut v = Vec::new();
        put_int(&mut v, n);
        v
    }

    fn row(n: u32) -> Vec<u8> {
        let mut v = Vec::new();
        put_row(&mut v, n);
        v
    }

    #[test]
    fn records_apply_to_rows() {
        let mut s = Store::with_capacity(4);
        s.fill(3);
        let mut r = Vec::new();
        rec(&mut r, 0, 5, "u1", Some("n"), Some(&int(99)));
        rec(&mut r, 0, 6, "u2", None, Some(&row(42)));
        rec(&mut r, 0, 7, "u9", None, Some(&row(9)));
        rec(&mut r, 2, 8, "u0", None, None);
        assert_eq!(s.apply_batch(&batch(&r, 4)), Ok(4));
        assert_eq!(s.read(b"u1"), Some(&row(99)[..]));
        assert_eq!(s.version(b"u1"), Some(5));
        assert_eq!(s.read(b"u2"), Some(&row(42)[..]));
        assert_eq!(s.read(b"u9"), Some(&row(9)[..]));
        assert_eq!(s.read(b"u0"), None);
        assert_eq!(s.size(), 3);
        assert_eq!((s.applied, s.refused), (4, 0));
    }

    #[test]
    fn a_field_write_to_a_missing_row_is_refused_alone() {
        let mut s = Store::with_capacity(4);
        s.fill(1);
        let mut r = Vec::new();
        rec(&mut r, 0, 1, "zz", Some("n"), Some(&int(1)));
        rec(&mut r, 0, 2, "u0", Some("n"), Some(&int(1)));
        assert_eq!(s.apply_batch(&batch(&r, 2)), Ok(2));
        assert_eq!((s.applied, s.refused), (1, 1));
        assert_eq!(s.read(b"u0"), Some(&row(1)[..]));
    }

    #[test]
    fn the_shadow_keeps_what_data_knows_until_take() {
        let mut s = Store::with_capacity(4);
        s.fill(2);
        s.notify = true;
        s.shadowing = true;
        let mut r = Vec::new();
        rec(&mut r, 0, 3, "u0", Some("n"), Some(&int(50)));
        rec(&mut r, 0, 4, "u0", Some("n"), Some(&int(51)));
        rec(&mut r, 0, 5, "u7", None, Some(&row(7)));
        s.apply_batch(&batch(&r, 3)).unwrap();
        // Reads still see what data was last told.
        assert_eq!(s.read(b"u0"), Some(&row(0)[..]));
        assert_eq!(s.read(b"u7"), None);
        assert_eq!(s.size(), 2);
        // The judge sees the newest version.
        assert_eq!(s.version(b"u0"), Some(4));
        let mut dst = vec![0u8; 4096];
        let n = s.take(&mut dst).unwrap();
        assert_eq!(s.read(b"u0"), Some(&row(51)[..]));
        assert_eq!(s.read(b"u7"), Some(&row(7)[..]));
        assert_eq!(s.size(), 3);
        // Three notices: the first of u0 carries its bytes before.
        let d = &dst[..n];
        assert_eq!(d[0], N_PREV);
        let (ks, ke) = value::text_end(d, 1).unwrap();
        assert_eq!(&d[ks..ke], b"u0");
        let (v, p) = value::varint(d, ke).unwrap();
        assert_eq!(v, 3);
        let (ps, pe) = value::text_end(d, p).unwrap();
        assert_eq!(&d[ps..pe], &row(0)[..]);
        let (ns, ne) = value::text_end(d, pe).unwrap();
        assert_eq!(&d[ns..ne], &row(50)[..]);
        assert_eq!(d[ne], 0); // the second of u0: no bytes before
        assert_eq!(s.take(&mut dst), Ok(0));
    }

    #[test]
    fn a_notice_can_carry_its_slot() {
        let mut s = Store::with_capacity(4);
        s.fill(3);
        s.notify = true;
        s.shadowing = true;
        s.slot_notices = true;
        let mut r = Vec::new();
        rec(&mut r, 0, 9, "u2", Some("n"), Some(&int(5)));
        s.apply_batch(&batch(&r, 1)).unwrap();
        let mut dst = vec![0u8; 4096];
        let n = s.take(&mut dst).unwrap();
        let d = &dst[..n];
        assert_eq!(d[0], N_PREV);
        let (ks, ke) = value::text_end(d, 1).unwrap();
        assert_eq!(&d[ks..ke], b"u2");
        let (v, p) = value::varint(d, ke).unwrap();
        assert_eq!(v, 9);
        let (slot, p) = value::varint(d, p).unwrap();
        assert_eq!(slot, 2);
        let (ps, pe) = value::text_end(d, p).unwrap();
        assert_eq!(&d[ps..pe], &row(2)[..]);
        let (ns, ne) = value::text_end(d, pe).unwrap();
        assert_eq!(&d[ns..ne], &row(5)[..]);
        assert_eq!(ne, n);
    }

    #[test]
    fn lean_notices_carry_no_bytes_and_fetch_gives_them() {
        let mut s = Store::with_capacity(4);
        s.fill(2);
        s.notify = true;
        s.shadowing = true;
        s.lean = true;
        let mut r = Vec::new();
        rec(&mut r, 0, 3, "u0", Some("n"), Some(&int(50)));
        rec(&mut r, 0, 4, "u0", Some("n"), Some(&int(51)));
        rec(&mut r, 0, 5, "u7", None, Some(&row(7)));
        s.apply_batch(&batch(&r, 3)).unwrap();
        // Reads still see what data was last told, from the lean images.
        assert_eq!(s.read(b"u0"), Some(&row(0)[..]));
        assert_eq!(s.read(b"u7"), None);
        let mut dst = vec![0u8; 4096];
        let n = s.take(&mut dst).unwrap();
        // Three notices, each flags, key and version only.
        let d = &dst[..n];
        let mut p = 0;
        let mut seen = Vec::new();
        while p < n {
            let fl = d[p];
            let (ks, ke) = value::text_end(d, p + 1).unwrap();
            let (v, q) = value::varint(d, ke).unwrap();
            seen.push((fl, d[ks..ke].to_vec(), v));
            p = q;
        }
        assert_eq!(seen, vec![(N_PREV, b"u0".to_vec(), 3), (0, b"u0".to_vec(), 4), (N_ADD, b"u7".to_vec(), 5)]);
        // A write applied after the take is not what data was told.
        let mut r2 = Vec::new();
        rec(&mut r2, 0, 6, "u0", Some("n"), Some(&int(52)));
        s.apply_batch(&batch(&r2, 1)).unwrap();
        // fetch: per notice the new bytes as data knows the row now, and the
        // old bytes for the first change of a row.
        let mut f = vec![0u8; 4096];
        let m = s.fetch(&mut f).unwrap();
        let mut p = 0;
        let mut got = Vec::new();
        while p < m {
            for _ in 0..2 {
                let (len, q) = value::varint(&f, p).unwrap();
                let len = usize::try_from(len).unwrap();
                got.push(if len == 0 { None } else { Some(f[q..q + len - 1].to_vec()) });
                p = q + len.saturating_sub(1);
            }
        }
        assert_eq!(got, vec![Some(row(51)), Some(row(0)), Some(row(51)), None, Some(row(7)), None]);
        // The planted mistake gives the rows as applied instead.
        s.plant_live = true;
        let m = s.fetch(&mut f).unwrap();
        let (len, q) = value::varint(&f, 0).unwrap();
        assert!(m > 0);
        assert_eq!(&f[q..q + usize::try_from(len).unwrap() - 1], &row(52)[..]);
    }

    #[test]
    fn a_field_set_to_itself_changes_nothing_data_sees() {
        let mut s = Store::with_capacity(4);
        s.fill(1);
        s.notify = true;
        let mut r = Vec::new();
        rec(&mut r, 0, 9, "u0", Some("n"), Some(&int(0)));
        s.apply_batch(&batch(&r, 1)).unwrap();
        let mut dst = vec![0u8; 64];
        let n = s.take(&mut dst).unwrap();
        assert_eq!(dst[0], N_SAME);
        assert_eq!(n, 1 + 3 + 1);
        assert_eq!(s.version(b"u0"), Some(9));
    }

    #[test]
    fn the_index_grows_and_finds_every_row() {
        let mut s = Store::with_capacity(1);
        s.fill(10_000);
        for i in (0..10_000).step_by(97) {
            assert_eq!(s.read(format!("u{i}").as_bytes()), Some(&row(i)[..]));
        }
        assert_eq!(s.read(b"u10000"), None);
    }

    #[test]
    fn dump_gives_every_row_once_in_slot_order() {
        let mut s = Store::with_capacity(8);
        s.fill(5);
        assert!(s.del(b"u2"));
        let mut dst = vec![0u8; 40];
        let (n, next) = s.dump(0, &mut dst, false);
        assert!(next < 5 && n > 0);
        let mut keys = Vec::new();
        let mut start = 0;
        loop {
            let (n, next) = s.dump(start, &mut dst, false);
            let mut p = 0;
            while p < n {
                let (ks, ke) = value::text_end(&dst, p).unwrap();
                keys.push(String::from_utf8(dst[ks..ke].to_vec()).unwrap());
                p = value::text_end(&dst, ke).unwrap().1;
            }
            if next >= 5 {
                break;
            }
            start = next;
        }
        assert_eq!(keys, vec!["u0", "u1", "u3", "u4"]);
    }
}
