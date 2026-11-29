//! The stand-in for the kernel, as in P4: judged records are committed at
//! once, in batches of up to 256 records, as SHAPES 5.3. No disk, no network,
//! no Raft. And the feeder: a stand-in for a leader elsewhere, which makes
//! committed batches for a copy to apply.

use crate::value::{put_int, put_row, put_text, put_varint, size};
use std::vec::Vec;

/// Records in one committed batch, at most (BUILD 3.3, probe P4).
pub const BATCH: u32 = 256;
/// A record is at most 1 MB, and so is a batch (SHAPES 1, the limits).
pub const LIMIT: usize = 1 << 20;
/// The probe's one group: a resource id of 16 bytes, then group number 0.
pub const GROUP: [u8; 18] = *b"probe-p4-groupid\0\0";
/// A batch's bytes before its records (SHAPES 5.3 fields 1 to 8).
pub const BATCH_HEAD: usize = 4 + 18 + 8 + 8 + 8 + 8 + 1 + 4;
/// A batch's bytes after its records: the checksum (field 10).
pub const BATCH_TAIL: usize = 4;
/// Item kind 1: committed batches (SHAPES 10.3).
pub const ITEM_COMMITTED: u8 = 1;
/// Fixed hash buckets of partitions (SHAPES 2).
pub const SLOTS: usize = 4096;
/// The leader's own stream: one session id for every write (as P4's).
pub const SESSION: u64 = 0x0000_0004_0b5e_55ed;

/// Why a hand-in was refused (as P4's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// A record's length does not decode, or runs past the bytes.
    Framing,
    /// A record is empty or over 1 MB.
    Size,
    /// The bytes hold more than `count` records.
    Count,
}

impl Refused {
    /// The message, ending in a zero byte for Node's C interface.
    pub fn message(self) -> &'static [u8] {
        match self {
            Refused::Framing => b"p4-bytes: a record's length does not decode or runs past the bytes\0",
            Refused::Size => b"p4-bytes: a record is empty or over 1 MB\0",
            Refused::Count => b"p4-bytes: the bytes hold more records than the count says\0",
        }
    }
}

fn record(buf: &[u8], pos: usize) -> Result<usize, Refused> {
    let (len, body) = size(buf, pos).ok_or(Refused::Framing)?;
    if len == 0 || len > LIMIT {
        return Err(Refused::Size);
    }
    let end = body.checked_add(len).ok_or(Refused::Framing)?;
    if end > buf.len() {
        return Err(Refused::Framing);
    }
    Ok(end)
}

/// Numbers batches as P4's stand-in does: term 1, the index counts batches,
/// the checksum left at zero (the real kernel makes it on its own threads).
#[derive(Debug, Default)]
pub struct Commit {
    index: u64,
    offset: u64,
    /// Records taken in.
    pub records: u64,
    /// Batches made.
    pub batches: u64,
}

impl Commit {
    /// Takes `count` records and commits them at once: a batch for each run
    /// of up to 256 records and up to 1 MB, each handed to `out`. All or
    /// nothing: the bytes are checked whole first.
    pub fn hand_in(
        &mut self,
        buf: &[u8],
        count: u32,
        now_ms: u64,
        mut out: impl FnMut(Vec<u8>),
    ) -> Result<u32, Refused> {
        let mut pos = 0;
        for _ in 0..count {
            pos = record(buf, pos)?;
        }
        if pos != buf.len() {
            return Err(Refused::Count);
        }
        let (mut start, mut n) = (0, 0u32);
        pos = 0;
        for _ in 0..count {
            let end = record(buf, pos)?;
            if n == BATCH || (n > 0 && end - start + BATCH_HEAD + BATCH_TAIL > LIMIT) {
                out(self.batch(&buf[start..pos], n, now_ms));
                start = pos;
                n = 0;
            }
            pos = end;
            n += 1;
        }
        if n > 0 {
            out(self.batch(&buf[start..pos], n, now_ms));
        }
        self.records += u64::from(count);
        Ok(count)
    }

    /// One batch of `n` records as SHAPES 5.3.
    pub fn batch(&mut self, records: &[u8], n: u32, now_ms: u64) -> Vec<u8> {
        let len = BATCH_HEAD + records.len() + BATCH_TAIL;
        let mut b = Vec::with_capacity(len);
        b.extend_from_slice(&u32::try_from(len).unwrap_or(u32::MAX).to_le_bytes());
        b.extend_from_slice(&GROUP);
        b.extend_from_slice(&1u64.to_le_bytes());
        b.extend_from_slice(&(self.index + 1).to_le_bytes());
        b.extend_from_slice(&self.offset.to_le_bytes());
        b.extend_from_slice(&now_ms.to_le_bytes());
        b.push(0);
        b.extend_from_slice(&n.to_le_bytes());
        b.extend_from_slice(records);
        b.extend_from_slice(&0u32.to_le_bytes());
        self.index += 1;
        self.offset += u64::from(n);
        self.batches += 1;
        b
    }
}

/// Wraps one batch as an item of kind 1 (SHAPES 10.3), as P4's `take` gives.
pub fn item(batch: &[u8], out: &mut Vec<u8>) {
    out.push(ITEM_COMMITTED);
    out.extend_from_slice(&u32::try_from(GROUP.len() + batch.len()).unwrap_or(u32::MAX).to_le_bytes());
    out.extend_from_slice(&GROUP);
    out.extend_from_slice(batch);
}

/// A key's partition slot: FNV-1a over its characters, as P4's `slotOf`.
pub fn slot_of(key: &[u8]) -> usize {
    let mut h: u32 = 0x811c_9dc5;
    for &b in key {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h as usize & (SLOTS - 1)
}

/// A stand-in for a leader elsewhere: committed records on keys spread
/// evenly, half a set of the number field `n`, half a set of a whole row, as
/// P4's writers make them (the same random sequence and the same values), so
/// every record changes its row.
#[derive(Debug)]
pub struct Feeder {
    rows: u32,
    x: u32,
    c: u32,
    seqs: Vec<u64>,
    nos: Vec<u64>,
    call: u64,
    key: Vec<u8>,
    rec: Vec<u8>,
    recs: Vec<u8>,
    commit: Commit,
}

impl Feeder {
    /// A feeder over rows `u0` to `u{rows-1}`.
    pub fn new(rows: u32) -> Self {
        Feeder {
            rows,
            x: 0x9e37_79b9,
            c: 0,
            seqs: vec![0; SLOTS],
            nos: vec![0; SLOTS],
            call: 0,
            key: Vec::new(),
            rec: Vec::new(),
            recs: Vec::new(),
            commit: Commit::default(),
        }
    }

    /// The next committed batch of `n` records.
    pub fn next_batch(&mut self, n: u32, now_ms: u64) -> Vec<u8> {
        self.recs.clear();
        for _ in 0..n {
            let mut x = self.x;
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            self.x = x;
            let i = x % self.rows;
            self.key.clear();
            self.key.push(b'u');
            self.key.extend_from_slice(i.to_string().as_bytes());
            let slot = slot_of(&self.key);
            self.seqs[slot] += 1;
            self.nos[slot] += 1;
            self.call += 1;
            let r = &mut self.rec;
            r.clear();
            r.push(0); // an update, record kind 0
            put_varint(r, self.seqs[slot]);
            r.extend_from_slice(&SESSION.to_le_bytes());
            put_varint(r, self.call);
            put_varint(r, self.nos[slot]);
            let v = self.c & 0xfffff;
            if self.c & 1 == 0 {
                r.extend_from_slice(&[2, 1]);
                put_text(r, &self.key);
                r.push(1);
                put_text(r, b"n");
                put_int(r, v);
            } else {
                r.extend_from_slice(&[1, 1]);
                put_text(r, &self.key);
                put_row(r, v);
            }
            self.c = self.c.wrapping_add(1);
            put_text(&mut self.recs, &self.rec);
        }
        let recs = std::mem::take(&mut self.recs);
        let b = self.commit.batch(&recs, n, now_ms);
        self.recs = recs;
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn records(n: u32, size: usize) -> Vec<u8> {
        let mut out = Vec::new();
        for i in 0..n {
            put_varint(&mut out, size as u64);
            out.extend((0..size).map(|j| u8::try_from((j + i as usize) & 0xff).unwrap_or(0)));
        }
        out
    }

    #[test]
    fn a_hand_in_commits_in_batches_of_256() {
        let mut c = Commit::default();
        let mut got = Vec::new();
        assert_eq!(c.hand_in(&records(600, 40), 600, 7, |b| got.push(b)), Ok(600));
        let counts: Vec<u32> = got.iter().map(|b| u32::from_le_bytes([b[55], b[56], b[57], b[58]])).collect();
        assert_eq!(counts, vec![256, 256, 88]);
        let bases: Vec<u64> = got.iter().map(|b| u64::from_le_bytes(b[38..46].try_into().unwrap())).collect();
        assert_eq!(bases, vec![0, 256, 512]);
    }

    #[test]
    fn bad_bytes_are_refused_whole() {
        let mut c = Commit::default();
        let recs = records(3, 5);
        let mut got = 0;
        assert_eq!(c.hand_in(&recs, 4, 0, |_| got += 1), Err(Refused::Framing));
        assert_eq!(c.hand_in(&recs, 2, 0, |_| got += 1), Err(Refused::Count));
        assert_eq!(c.hand_in(&[0], 1, 0, |_| got += 1), Err(Refused::Size));
        assert_eq!(got, 0);
    }

    #[test]
    fn the_feeders_batches_apply_and_change_rows() {
        let mut s = Store::with_capacity(100);
        s.fill(100);
        let mut f = Feeder::new(100);
        for _ in 0..8 {
            let b = f.next_batch(BATCH, 0);
            assert_eq!(s.apply_batch(&b), Ok(BATCH));
        }
        assert_eq!((s.applied, s.refused), (8 * u64::from(BATCH), 0));
        assert_eq!(s.size(), 100);
    }

    #[test]
    fn the_partition_slot_is_p4s() {
        // FNV-1a of "u0" into 4,096 buckets, as JavaScript's slotOf gives.
        let mut h: u32 = 0x811c_9dc5;
        for c in *b"u0" {
            h ^= u32::from(c);
            h = h.wrapping_mul(0x0100_0193);
        }
        assert_eq!(slot_of(b"u0"), h as usize & 4095);
    }
}
