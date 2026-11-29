//! The stand-in for the kernel, as in P4: judged records are committed at
//! once, in batches of up to 256 records, as SHAPES 5.3. No disk, no network,
//! no Raft. Copied from probes/p4-bytes/src/kernel.rs, without its feeder
//! (this probe's stand-in for the network is in judge.rs).

use crate::value::size;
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
            Refused::Framing => b"p4-rust-judge: a record's length does not decode or runs past the bytes\0",
            Refused::Size => b"p4-rust-judge: a record is empty or over 1 MB\0",
            Refused::Count => b"p4-rust-judge: the bytes hold more records than the count says\0",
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::put_varint;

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
    fn the_partition_slot_is_p4s() {
        let mut h: u32 = 0x811c_9dc5;
        for c in *b"u0" {
            h ^= u32::from(c);
            h = h.wrapping_mul(0x0100_0193);
        }
        assert_eq!(slot_of(b"u0"), h as usize & 4095);
    }
}
