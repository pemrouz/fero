//! Way 2: the rows as bytes, laid out for the processor's cache.
//!
//! The baseline's store keeps a row in five places: an index entry, a slot
//! (version, key length, the key's first bytes, a pointer), a buffer of its
//! own for its bytes, and three shadow columns; the judge keeps its version
//! at the log end in a sixth. At a million rows none of these fit in the
//! cache, so a write misses in each.
//!
//! Here a row is one slot of 128 bytes, two cache lines side by side: its
//! version at the log end (the judge's), its version as applied, its shadow
//! marks, its key and, when they fit, its value's bytes. A value that does
//! not fit moves, with its key, to a buffer of its own (`big`). The index is
//! the baseline's. So the judge misses once in the index and once in the
//! slot, and the apply finds the slot still in the cache. Edits are made in
//! place, and nothing is allocated for a write whose row still fits.
//!
//! What a read, a notice and the shadow give is exactly the baseline's
//! (`store.rs`); the check compares both with a plain model.
//!
//! Copied from probes/p4-perf/rust (way 2). Added here for the stacked form:
//! lean notices (`lean`, from probes/p4-perf/main: a notice is its flags,
//! the key and the new version; the bytes a row had before go to `images`,
//! for the shadow, and the new bytes stay in the slot), the row's slot in
//! each notice (`slot_notes`, from probes/p4-perf/reads), a full pass for
//! `data`'s `each` (`dump`), and a count of the notices of a window. The
//! prefetch way (5e) is gone: it needed `unsafe` in the kernel.

use crate::kernel::Op;
use crate::rows::Rows;
use crate::store::{Refused, Span, N_ADD, N_PREV, N_REMOVE, N_SAME};
use crate::value::{self, put_text, put_varint};
use std::sync::atomic::{AtomicU64, Ordering};
use std::vec::Vec;

/// Bytes of key and value kept in the slot itself.
pub const INLINE: usize = 87;
/// The slot's bytes are in `big`, not inline.
const NO_BIG: u32 = u32::MAX;
/// A shadow mark: the row's bytes are as `data` knows them; only its
/// version moved.
const LIVE: u32 = u32::MAX;

/// One row. 41 bytes of facts, then 87 of bytes: 128 in all, aligned so the
/// slot is two whole cache lines. The facts and the key's first bytes sit
/// in the first line, which is all the judge reads.
#[repr(C, align(128))]
#[derive(Debug)]
struct Slot {
    /// The version at the log end: the judge's (`writer-judging.1`), set
    /// when a write is taken, before it commits or is applied. Only the
    /// kernel's thread writes it.
    logend: AtomicU64,
    /// The version as applied.
    ver: u64,
    /// The version `data` was told, while the slot is shadowed.
    shadow_ver: u64,
    /// The window in which the slot was last shadowed.
    shadow_gen: u32,
    /// Where the shadow's image starts in `notices`, plus one; 0 when the
    /// row was not live as `data` knows it; `LIVE` when only the version
    /// moved.
    shadow_at: u32,
    /// The slot's bytes in `big`, or `NO_BIG` when they are inline.
    big: u32,
    /// Bytes of key and value in use, when inline.
    len: u16,
    /// The key's length.
    klen: u16,
    /// Not live.
    dead: bool,
    /// The key, then the value, when they fit.
    bytes: [u8; INLINE],
}

/// The slot's key and value.
fn all<'a>(s: &'a Slot, big: &'a [Vec<u8>]) -> &'a [u8] {
    if s.big == NO_BIG {
        &s.bytes[..s.len as usize]
    } else {
        &big[s.big as usize]
    }
}

fn key_of<'a>(s: &'a Slot, big: &'a [Vec<u8>]) -> &'a [u8] {
    &all(s, big)[..s.klen as usize]
}

fn value_of<'a>(s: &'a Slot, big: &'a [Vec<u8>]) -> &'a [u8] {
    &all(s, big)[s.klen as usize..]
}

/// The slot's key and value, to edit in place.
fn all_mut<'a>(s: &'a mut Slot, big: &'a mut [Vec<u8>]) -> &'a mut [u8] {
    if s.big == NO_BIG {
        &mut s.bytes[..s.len as usize]
    } else {
        &mut big[s.big as usize]
    }
}

/// Sets the slot's value, keeping its key: inline when key and value fit,
/// else in a buffer of `big` (one freed earlier, when there is one).
fn set_value(s: &mut Slot, big: &mut Vec<Vec<u8>>, free: &mut Vec<u32>, val: &[u8]) {
    let k = s.klen as usize;
    let n = k + val.len();
    if s.big == NO_BIG {
        if n <= INLINE {
            s.bytes[k..n].copy_from_slice(val);
            s.len = u16::try_from(n).unwrap_or(0);
            return;
        }
        let (spare, mut b) = match free.pop() {
            Some(i) => (Some(i), std::mem::take(&mut big[i as usize])),
            None => (None, Vec::new()),
        };
        b.clear();
        b.extend_from_slice(&s.bytes[..k]);
        b.extend_from_slice(val);
        let i = match spare {
            Some(i) => {
                big[i as usize] = b;
                i as usize
            }
            None => {
                big.push(b);
                big.len() - 1
            }
        };
        s.big = u32::try_from(i).unwrap_or(NO_BIG);
        return;
    }
    let b = &mut big[s.big as usize];
    b.truncate(k);
    b.extend_from_slice(val);
}

/// FNV-1a, 64 bits, folded to 32 (as the baseline store's).
fn hash(key: &[u8]) -> u32 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in key {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    u32::try_from((h ^ (h >> 32)) & 0xffff_ffff).unwrap_or(0)
}

/// The rows, one slot each.
#[derive(Debug)]
pub struct Store2 {
    /// Open addressing: `hash << 32 | (slot + 1)`; 0 is empty.
    index: Vec<u64>,
    mask: usize,
    slots: Vec<Slot>,
    big: Vec<Vec<u8>>,
    free_big: Vec<u32>,
    live: usize,
    told_live: usize,
    /// Leave notices for JavaScript.
    pub notify: bool,
    /// Reads see the rows as `data` was last told (a thread applies ahead).
    pub shadowing: bool,
    /// The judge's versions at the log end live in the slots (else the
    /// judge keeps them: with the apply on a second thread, so the two
    /// threads do not write one cache line).
    pub logend_here: bool,
    /// How `warm` brings rows into the cache: 0 as the baseline (hash and
    /// touch in one loop), 1 hash first then touch (way 5d).
    pub warm_mode: u8,
    /// Lean notices: flags, key and version only; the old bytes go to
    /// `images`, and the new bytes are not copied.
    pub lean: bool,
    /// Each notice carries the row's slot after its version.
    pub slot_notes: bool,
    /// Lean: the old bytes of rows changed in this window (the shadow's).
    images: Vec<u8>,
    /// Notices in this window.
    pub noticed: u64,
    notices: Vec<u8>,
    gen: u32,
    scratch: Vec<u8>,
    hs: Vec<u32>,
    in_batch: bool,
    /// A planted mistake for the check: skip every n-th field write.
    pub plant_skip: u64,
    /// A planted mistake for the check: reads ignore the shadow, so they
    /// give the rows as applied, not as `data` was last told them.
    pub plant_live: bool,
    fields: u64,
    /// Counters: records applied, batches applied, records refused.
    pub applied: u64,
    pub batches: u64,
    pub refused: u64,
}

impl Store2 {
    /// An empty store with room for `n` rows before its index grows.
    pub fn with_capacity(n: usize) -> Self {
        let cap = (n.max(8) * 2).next_power_of_two();
        Store2 {
            index: vec![0; cap],
            mask: cap - 1,
            slots: Vec::with_capacity(n),
            big: Vec::new(),
            free_big: Vec::new(),
            live: 0,
            told_live: 0,
            notify: false,
            shadowing: false,
            logend_here: true,
            warm_mode: 0,
            lean: false,
            slot_notes: false,
            images: Vec::new(),
            noticed: 0,
            notices: Vec::new(),
            gen: 1,
            scratch: Vec::new(),
            hs: Vec::new(),
            in_batch: false,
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
            let Store2 { slots, big, free_big, .. } = self;
            let s = &mut slots[slot];
            set_value(s, big, free_big, &v);
            s.dead = false;
            self.live += 1;
        }
        self.told_live = self.live;
    }

    fn key_is(&self, slot: usize, key: &[u8]) -> bool {
        let s = &self.slots[slot];
        if s.klen as usize != key.len() {
            return false;
        }
        if s.big == NO_BIG {
            return &s.bytes[..key.len()] == key;
        }
        &self.big[s.big as usize][..key.len()] == key
    }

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
                if self.key_is(slot, key) {
                    return Some(slot);
                }
            }
            i = (i + 1) & self.mask;
        }
    }

    /// Brings the index entries and then the slots (both lines) of many keys
    /// into the cache, each step for all keys before the next, so the misses
    /// overlap instead of coming one after another. Fills `hs` with the
    /// keys' hashes. Changes nothing. (Plain loads, not prefetch
    /// instructions: those need `unsafe`, which the kernel does not allow.)
    fn warm<'k>(&self, keys: impl Iterator<Item = &'k [u8]>, hs: &mut Vec<u32>) {
        if self.warm_mode != 0 {
            return self.warm_split(keys, hs);
        }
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
                let s = &self.slots[(e & 0xffff_ffff) as usize - 1];
                acc2 ^= s.ver ^ u64::from(s.bytes[INLINE - 1]);
            }
        }
        std::hint::black_box((acc, acc2));
    }

    /// As `warm`, with the keys hashed first, so each pass that touches
    /// memory is a short loop and many of its misses are in flight at once
    /// (way 5d). Plain loads: no `unsafe`.
    fn warm_split<'k>(&self, keys: impl Iterator<Item = &'k [u8]>, hs: &mut Vec<u32>) {
        hs.clear();
        for k in keys {
            hs.push(hash(k));
        }
        let mut acc = 0u64;
        for &h in hs.iter() {
            acc ^= self.index[h as usize & self.mask];
        }
        let mut acc2 = 0u64;
        for &h in hs.iter() {
            let e = self.index[h as usize & self.mask];
            if e != 0 {
                let s = &self.slots[(e & 0xffff_ffff) as usize - 1];
                acc2 ^= s.ver ^ u64::from(s.bytes[INLINE - 1]);
            }
        }
        std::hint::black_box((acc, acc2));
    }

    /// Brings the slots of the judge's ops into the cache (way 1).
    fn warm_slots(&self, ops: &[Op]) {
        let mut acc = 0u64;
        for op in ops {
            if let Some(s) = self.slots.get(op.slot as usize) {
                acc ^= s.ver ^ u64::from(s.bytes[INLINE - 1]);
            }
        }
        std::hint::black_box(acc);
    }

    fn add_slot(&mut self, key: &[u8]) -> usize {
        if (self.slots.len() + 1) * 2 > self.index.len() {
            self.grow();
        }
        let slot = self.slots.len();
        let h = hash(key);
        let mut i = h as usize & self.mask;
        while self.index[i] != 0 {
            i = (i + 1) & self.mask;
        }
        self.index[i] = (u64::from(h) << 32) | (slot as u64 + 1);
        let mut s = Slot {
            logend: AtomicU64::new(0),
            ver: 0,
            shadow_ver: 0,
            shadow_gen: 0,
            shadow_at: 0,
            big: NO_BIG,
            len: 0,
            klen: u16::try_from(key.len()).unwrap_or(u16::MAX),
            dead: true,
            bytes: [0; INLINE],
        };
        if key.len() <= INLINE {
            s.bytes[..key.len()].copy_from_slice(key);
            s.len = s.klen;
        } else {
            self.big.push(key.to_vec());
            s.big = u32::try_from(self.big.len() - 1).unwrap_or(NO_BIG);
        }
        self.slots.push(s);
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

    fn shadowed(&self, slot: usize) -> bool {
        self.shadowing && !self.plant_live && self.slots[slot].shadow_gen == self.gen
    }

    /// A row's newest version as applied (tests).
    pub fn version(&self, key: &[u8]) -> Option<u64> {
        let s = &self.slots[self.find(key)?];
        (!s.dead).then_some(s.ver)
    }

    /// A row's value as `data` knows it (tests).
    pub fn read(&self, key: &[u8]) -> Option<&[u8]> {
        Rows::read_ver(self, key).map(|(v, _)| v)
    }

    // ── the fold, in Rust ──────────────────────────────────────────────────

    /// Applies one record's body (SHAPES 5.2 after its length): parses it
    /// and finds its row, as the baseline does.
    fn apply_record(&mut self, rec: &[u8]) -> Result<(), Refused> {
        let r = crate::store::parse_record(rec)?;
        let key = &rec[r.key.0..r.key.1];
        match (r.typ, r.field, r.val) {
            (0 | 1, None, Some((vs, ve))) => {
                let slot = match self.find(key) {
                    Some(s) => s,
                    None => self.add_slot(key),
                };
                self.set_row_at(slot, &rec[vs..ve], r.seq);
                Ok(())
            }
            (0, Some((fs, fe)), Some((vs, ve))) => {
                let slot = self.find(key).ok_or(Refused::NotLive)?;
                self.set_field_at(slot, &rec[fs..fe], Some(&rec[vs..ve]), r.seq)
            }
            (2, None, None) => {
                if let Some(slot) = self.find(key) {
                    self.remove_at(slot, r.seq);
                }
                Ok(())
            }
            (2, Some((fs, fe)), None) => {
                let slot = self.find(key).ok_or(Refused::NotLive)?;
                self.set_field_at(slot, &rec[fs..fe], None, r.seq)
            }
            _ => Err(Refused::Path),
        }
    }

    /// Way 1: one record at the slot the judge found, from its parts.
    fn apply_op(&mut self, b: &[u8], op: &Op) -> Result<(), Refused> {
        let span = |(s, e): (u32, u32)| &b[s as usize..e as usize];
        let has_field = op.field.1 > 0;
        if op.nk == 0 || op.nk > 2 || (op.nk == 2 && !has_field) {
            return Err(Refused::Path);
        }
        let slot = if op.slot == u32::MAX {
            let key = span(op.key);
            match (self.find(key), op.typ, op.nk) {
                (Some(s), _, _) => s,
                (None, 0 | 1, 1) => self.add_slot(key),
                (None, 2, 1) => return Ok(()),
                (None, _, _) => return Err(Refused::NotLive),
            }
        } else {
            op.slot as usize
        };
        match (op.typ, op.nk) {
            (0 | 1, 1) => {
                self.set_row_at(slot, span(op.val), op.seq);
                Ok(())
            }
            (0, 2) => self.set_field_at(slot, span(op.field), Some(span(op.val)), op.seq),
            (2, 1) => {
                self.remove_at(slot, op.seq);
                Ok(())
            }
            (2, 2) => self.set_field_at(slot, span(op.field), None, op.seq),
            _ => Err(Refused::Path),
        }
    }

    /// Starts a notice, as the baseline's `note`: flags, key, version (and
    /// with `slot_notes` the slot), then the old bytes when this is the
    /// row's first change in the window. Lean: the old bytes go to `images`.
    fn note(&mut self, slot: usize, op: u8, same: bool, told: u64) {
        let Store2 { slots, big, notices: n, images, gen, lean, slot_notes, noticed, .. } = self;
        let s = &mut slots[slot];
        *noticed += 1;
        let first = s.shadow_gen != *gen;
        let need = first || s.shadow_at == LIVE;
        let had = !s.dead;
        let prev = need && had && !same;
        let flags = op | if prev { N_PREV } else { 0 } | if same { N_SAME } else { 0 };
        n.push(flags);
        put_text(n, key_of(s, big));
        put_varint(n, s.ver);
        if *slot_notes {
            put_varint(n, slot as u64);
        }
        if first {
            s.shadow_gen = *gen;
            s.shadow_ver = told;
        }
        if same {
            if first {
                s.shadow_at = LIVE;
            }
            return;
        }
        if need {
            s.shadow_at = 0;
            if prev {
                let img = if *lean { images } else { n };
                s.shadow_at = u32::try_from(img.len() + 1).unwrap_or(0);
                put_text(img, value_of(s, big));
            }
        }
    }

    /// Ends a notice with the row's new bytes (not when lean).
    fn note_new(&mut self, slot: usize) {
        if self.lean {
            return;
        }
        let Store2 { slots, big, notices, .. } = self;
        put_text(notices, value_of(&slots[slot], big));
    }

    /// Rows from `start` in slot order, as `data` knows them, each as `text`
    /// key then `text` value (with `slots`, its slot as a varint first), as
    /// many as fit in `dst`. Returns the bytes filled and the next slot.
    pub fn dump_rows(&self, start: usize, dst: &mut [u8], slots: bool) -> (usize, usize) {
        let mut p = 0;
        let mut out = Vec::new();
        let mut slot = start;
        while slot < self.slots.len() {
            if let Some((v, _)) = Rows::read_slot_ver(self, slot) {
                out.clear();
                if slots {
                    put_varint(&mut out, slot as u64);
                }
                put_text(&mut out, key_of(&self.slots[slot], &self.big));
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

    fn set_row_at(&mut self, slot: usize, val: &[u8], seq: u64) {
        let was = !self.slots[slot].dead;
        let told = self.slots[slot].ver;
        self.slots[slot].ver = seq;
        if self.notify {
            self.note(slot, if was { 0 } else { N_ADD }, false, told);
        }
        let Store2 { slots, big, free_big, .. } = self;
        let s = &mut slots[slot];
        set_value(s, big, free_big, val);
        s.dead = false;
        if !was {
            self.live += 1;
        }
        if self.notify {
            self.note_new(slot);
        }
    }

    fn remove_at(&mut self, slot: usize, seq: u64) {
        if self.slots[slot].dead {
            return; // idempotent, as data's remove is
        }
        let told = self.slots[slot].ver;
        self.slots[slot].ver = seq;
        if self.notify {
            self.note(slot, N_REMOVE, false, told);
        }
        let Store2 { slots, big, free_big, .. } = self;
        let s = &mut slots[slot];
        set_value(s, big, free_big, &[]);
        s.dead = true;
        self.live -= 1;
    }

    fn set_field_at(&mut self, slot: usize, name: &[u8], val: Option<&[u8]>, seq: u64) -> Result<(), Refused> {
        if self.slots[slot].dead {
            return Err(Refused::NotLive);
        }
        self.fields += 1;
        if self.plant_skip > 0 && self.fields.is_multiple_of(self.plant_skip) {
            return Ok(()); // the planted mistake: the field write is lost
        }
        let (f, same) = {
            let v = value_of(&self.slots[slot], &self.big);
            let f = value::field(v, name).ok_or(Refused::NotObject)?;
            let same = match (val, f.found) {
                (Some(x), Some((_, vs, ve))) => value::by_value(x) && &v[vs..ve] == x,
                (None, None) => true,
                _ => false,
            };
            (f, same)
        };
        let told = self.slots[slot].ver;
        self.slots[slot].ver = seq;
        if self.notify {
            self.note(slot, 0, same, told);
        }
        if same {
            return Ok(());
        }
        let Store2 { slots, big, free_big, scratch, .. } = self;
        let s = &mut slots[slot];
        let k = s.klen as usize;
        match (val, f.found) {
            (Some(v), Some((_, vs, ve))) if ve - vs == v.len() => {
                all_mut(s, big)[k + vs..k + ve].copy_from_slice(v); // in place
            }
            (Some(v), _) => {
                scratch.clear();
                value::with_field(value_of(s, big), &f, name, v, scratch);
                set_value(s, big, free_big, scratch);
            }
            (None, _) => {
                scratch.clear();
                value::without_field(value_of(s, big), &f, scratch);
                set_value(s, big, free_big, scratch);
            }
        }
        if self.notify {
            self.note_new(slot);
        }
        Ok(())
    }
}

impl Rows for Store2 {
    fn find_all(&self, src: &[u8], keys: &[(usize, usize)], hs: &mut Vec<u32>, out: &mut Vec<u32>) {
        self.warm(keys.iter().map(|&(s, e)| &src[s..e]), hs);
        out.clear();
        for (&(s, e), &h) in keys.iter().zip(hs.iter()) {
            out.push(self.find_h(&src[s..e], h).map_or(u32::MAX, |x| u32::try_from(x).unwrap_or(u32::MAX)));
        }
    }

    fn holds_logend(&self) -> bool {
        self.logend_here
    }

    fn logend(&self, slot: u32) -> u64 {
        self.slots[slot as usize].logend.load(Ordering::Relaxed)
    }

    fn set_logend(&self, slot: u32, v: u64) {
        self.slots[slot as usize].logend.store(v, Ordering::Relaxed);
    }

    fn apply_spans(&mut self, b: &[u8], spans: &[Span]) {
        let mut hs = std::mem::take(&mut self.hs);
        self.warm(spans.iter().map(|s| &b[s.key.0..s.key.1]), &mut hs);
        self.hs = hs;
        for s in spans {
            match self.apply_record(&b[s.body..s.end]) {
                Ok(()) => self.applied += 1,
                Err(_) => self.refused += 1,
            }
        }
    }

    fn apply_ops(&mut self, batches: &[Vec<u8>], ops: &[Op]) {
        self.warm_slots(ops);
        for op in ops {
            match self.apply_op(&batches[op.batch as usize], op) {
                Ok(()) => self.applied += 1,
                Err(_) => self.refused += 1,
            }
        }
    }

    fn begin_batch(&mut self) {
        self.in_batch = true;
    }

    fn end_batch(&mut self) {
        self.in_batch = false;
        self.batches += 1;
    }

    fn in_batch(&self) -> bool {
        self.in_batch
    }

    fn read_slot_ver(&self, slot: usize) -> Option<(&[u8], u64)> {
        let s = self.slots.get(slot)?;
        if self.shadowed(slot) {
            let at = s.shadow_at;
            let told = s.shadow_ver;
            if at == LIVE {
                return (!s.dead).then(|| (value_of(s, &self.big), told));
            }
            let at = at as usize;
            if at == 0 {
                return None;
            }
            let buf = if self.lean { &self.images } else { &self.notices };
            let (a, e) = value::text_end(buf, at - 1)?;
            return Some((&buf[a..e], told));
        }
        (!s.dead).then(|| (value_of(s, &self.big), s.ver))
    }

    fn read_ver(&self, key: &[u8]) -> Option<(&[u8], u64)> {
        self.read_slot_ver(self.find(key)?)
    }

    fn slot_of(&self, key: &[u8]) -> Option<usize> {
        let s = self.find(key)?;
        self.read_slot_ver(s).map(|_| s)
    }

    fn live_ver(&self, slot: usize) -> Option<(&[u8], u64)> {
        let s = self.slots.get(slot)?;
        (!s.dead).then(|| (value_of(s, &self.big), s.ver))
    }

    fn size(&self) -> usize {
        if self.shadowing {
            self.told_live
        } else {
            self.live
        }
    }

    fn take(&mut self, dst: &mut [u8]) -> Result<usize, Refused> {
        let n = self.notices.len();
        if n > dst.len() {
            return Err(Refused::Small);
        }
        dst[..n].copy_from_slice(&self.notices);
        self.notices.clear();
        // Nothing is shadowed once the window turns, so the old bytes go.
        self.images.clear();
        self.noticed = 0;
        self.gen = self.gen.wrapping_add(1).max(1);
        self.told_live = self.live;
        Ok(n)
    }

    fn bytes_held(&self) -> usize {
        let big: usize = self.big.iter().map(Vec::capacity).sum();
        self.slots.capacity() * size_of::<Slot>() + self.index.len() * 8 + big + self.big.capacity() * 24
    }

    fn counts(&self) -> (u64, u64, u64) {
        (self.applied, self.batches, self.refused)
    }

    fn set_plant_skip(&mut self, n: u64) {
        self.plant_skip = n;
    }

    fn noticed(&self) -> u64 {
        self.noticed
    }

    fn set_plant_live(&mut self) {
        self.plant_live = true;
    }

    fn dump(&self, start: usize, dst: &mut [u8], slots: bool) -> (usize, usize) {
        self.dump_rows(start, dst, slots)
    }

    fn regions(&self) -> Vec<(usize, usize)> {
        vec![
            (self.index.as_ptr() as usize, self.index.capacity() * 8),
            (self.slots.as_ptr() as usize, self.slots.capacity() * size_of::<Slot>()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Store, N_ADD, N_PREV};
    use crate::value::{put_int, put_row};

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
    fn a_slot_is_two_cache_lines() {
        assert_eq!(size_of::<Slot>(), 128);
        assert_eq!(align_of::<Slot>(), 128);
    }

    /// The same records, of every kind, through both stores: every read, the
    /// shadow and the notices agree, byte for byte; a value that outgrows
    /// the slot moves out and back.
    #[test]
    fn both_stores_give_the_same_bytes() {
        let mut a = Store::with_capacity(8);
        let mut b = Store2::with_capacity(8);
        a.fill(4);
        b.fill(4);
        a.notify = true;
        a.shadowing = true;
        b.notify = true;
        b.shadowing = true;
        let long = {
            let mut v = vec![7u8];
            put_text(&mut v, &[b'x'; 200]);
            v
        };
        let mut r = Vec::new();
        rec(&mut r, 0, 3, "u0", Some("n"), Some(&int(50)));
        rec(&mut r, 0, 4, "u0", Some("n"), Some(&int(70_000)));
        rec(&mut r, 0, 5, "u1", None, Some(&row(9)));
        rec(&mut r, 0, 6, "u2", Some("n"), Some(&int(2)));
        rec(&mut r, 0, 7, "u3", Some("big"), Some(&long));
        rec(&mut r, 2, 8, "u1", None, None);
        rec(&mut r, 0, 9, "u7", None, Some(&row(7)));
        rec(&mut r, 2, 10, "u3", Some("big"), None);
        rec(&mut r, 2, 11, "u2", Some("zz"), None);
        let bt = batch(&r, 9);
        assert_eq!(a.apply_batch(&bt), Ok(9));
        let mut spans = Vec::new();
        Store::spans(&bt, &mut spans).unwrap();
        b.begin_batch();
        Rows::apply_spans(&mut b, &bt, &spans);
        b.end_batch();
        let keys = ["u0", "u1", "u2", "u3", "u7", "u9"];
        for k in keys {
            assert_eq!(Rows::read_ver(&a, k.as_bytes()), Rows::read_ver(&b, k.as_bytes()), "{k} as data knows it");
        }
        assert_eq!(Rows::size(&a), Rows::size(&b));
        let (mut da, mut db) = (vec![0u8; 4096], vec![0u8; 4096]);
        let na = Rows::take(&mut a, &mut da).unwrap();
        let nb = Rows::take(&mut b, &mut db).unwrap();
        assert_eq!(&da[..na], &db[..nb], "the notices");
        for k in keys {
            assert_eq!(Rows::read_ver(&a, k.as_bytes()), Rows::read_ver(&b, k.as_bytes()), "{k} as applied");
            assert_eq!(a.version(k.as_bytes()), b.version(k.as_bytes()));
        }
        assert_eq!(b.read(b"u0"), Some(&row(70_000)[..]));
        assert_eq!(Rows::counts(&a), Rows::counts(&b));
    }

    /// Lean notices are flags, key, version (and the slot, when asked);
    /// reads still see the rows as `data` was last told them, from the old
    /// bytes kept apart; a full pass gives every row with its slot.
    #[test]
    fn lean_notices_carry_no_bytes_and_reads_keep_the_shadow() {
        let mut s = Store2::with_capacity(8);
        s.fill(3);
        s.notify = true;
        s.shadowing = true;
        s.lean = true;
        s.slot_notes = true;
        let mut r = Vec::new();
        rec(&mut r, 0, 3, "u0", Some("n"), Some(&int(50)));
        rec(&mut r, 0, 4, "u0", Some("n"), Some(&int(51)));
        rec(&mut r, 0, 5, "u7", None, Some(&row(7)));
        let bt = batch(&r, 3);
        let mut spans = Vec::new();
        Store::spans(&bt, &mut spans).unwrap();
        s.begin_batch();
        Rows::apply_spans(&mut s, &bt, &spans);
        s.end_batch();
        // Reads see what data was last told, from the old bytes kept apart.
        assert_eq!(s.read(b"u0"), Some(&row(0)[..]));
        assert_eq!(s.read(b"u7"), None);
        assert_eq!(Rows::noticed(&s), 3);
        let mut dst = vec![0u8; 4096];
        let n = Rows::take(&mut s, &mut dst).unwrap();
        let d = &dst[..n];
        let mut p = 0;
        let mut seen = Vec::new();
        while p < n {
            let fl = d[p];
            let (ks, ke) = value::text_end(d, p + 1).unwrap();
            let (v, q) = value::varint(d, ke).unwrap();
            let (slot, q) = value::varint(d, q).unwrap();
            seen.push((fl, d[ks..ke].to_vec(), v, slot));
            p = q;
        }
        assert_eq!(
            seen,
            vec![(N_PREV, b"u0".to_vec(), 3, 0), (0, b"u0".to_vec(), 4, 0), (N_ADD, b"u7".to_vec(), 5, 3)]
        );
        // Once taken, reads see the rows as applied, and no notice is left.
        assert_eq!(s.read(b"u0"), Some(&row(51)[..]));
        assert_eq!(s.read(b"u7"), Some(&row(7)[..]));
        assert_eq!(Rows::noticed(&s), 0);
        // The full pass: slot, key and value of every live row, in slot order.
        let (m, next) = Rows::dump(&s, 0, &mut dst, true);
        assert_eq!(next, 4);
        let mut p = 0;
        let mut rows = Vec::new();
        while p < m {
            let (slot, q) = value::varint(&dst, p).unwrap();
            let (ks, ke) = value::text_end(&dst, q).unwrap();
            let (vs, ve) = value::text_end(&dst, ke).unwrap();
            rows.push((slot, dst[ks..ke].to_vec(), dst[vs..ve].to_vec()));
            p = ve;
        }
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0], (0, b"u0".to_vec(), row(51)));
        assert_eq!(rows[3], (3, b"u7".to_vec(), row(7)));
    }

    #[test]
    fn the_index_grows_and_finds_every_row() {
        let mut s = Store2::with_capacity(1);
        s.fill(10_000);
        for i in (0..10_000).step_by(97) {
            assert_eq!(s.read(format!("u{i}").as_bytes()), Some(&row(i)[..]));
        }
        assert_eq!(s.read(b"u10000"), None);
    }
}
