//! A batch (SHAPES 5.3): the records one leader appends together, encoded
//! once, under one checksum.
//!
//! | # | Field | Bytes |
//! |---|---|---|
//! | 1 | length | `u32`: the whole batch's bytes, the checksum's included |
//! | 2 | group | 18 bytes: the resource id, 16, then the group number as a `u16` |
//! | 3 | term | `u64` |
//! | 4 | not used | no bytes: Raft names each entry's index itself |
//! | 5 | base offset | `u64`: the first record's offset; record i is at base + i |
//! | 6 | writer time | `u64`, milliseconds since 1970 |
//! | 7 | entry kind | `u8`: 0 records, 1 a member change |
//! | 8 | count | `u32`: how many records follow |
//! | 9 | records | as SHAPES 5.2, one after another |
//! | 10 | checksum | `crc` over fields 1 to 9 |
//!
//! The head, fields 1 to 8, is [`HEAD`] bytes, so a batch is [`EMPTY`]
//! bytes with its checksum, beside its records. A new leader's first entry
//! is Raft's own empty entry, with no bytes, so it holds no batch (SHAPES
//! 5.3 field 7). In the simulator the resource id is zero.
//!
//! **The writer** works in place, in one buffer: [`begin`] keeps room for
//! the head, the record writers ([`crate::record`]) append each record, and
//! [`seal`] fills the head, with the length and the count it now knows, then
//! appends the checksum in one pass over the bytes. It allocates nothing
//! beyond the buffer it is given.
//!
//! **The read** ([`read`]) takes one Raft entry's bytes, since a batch is
//! one entry (SHAPES question 4). It is strict and never panics. It checks
//! the length against the entry's, then the checksum, before it trusts any
//! other field. Then it reads the head and every record, strictly, so a
//! batch it gives holds only records that read. It refuses by name a length
//! that is not the entry's or is shorter than an empty batch
//! ([`Refused::BadLength`]), a checksum that does not match
//! ([`Refused::BadCrc`]), an entry kind other than 0
//! ([`Refused::BadEntryKind`]: a member change's bytes are open, SHAPES
//! question 11), bytes after the counted records ([`Refused::Trailing`]),
//! and, as [`Reader::logged_record`] does, a record that does not read: a
//! log's batch may hold system records (SHAPES 8), which a client's
//! records never are.
//!
//! **Once read, a batch is walked by its structure.** Each receiver checks a
//! batch once (`batch-checksum.1`): [`read`] runs the checksum and reads
//! every record strictly, and nothing reads them strictly again. The walk
//! over a batch's records ([`Batch::records`]) steps over each value by its
//! structure, with no UTF-8 check and no check for a key named twice, which
//! the read made. Bytes this process read with [`read`] before, such as an
//! entry a link thread checked on receipt, are opened with [`open`], which
//! checks the length and the head but not the checksum or the records, and
//! walked the same way. To open bytes, a caller hands over the mark the
//! read gave ([`Checked`], from [`Batch::checked`]): their length and their
//! checksum. No other code makes one, and none is kept across a restart,
//! so bytes no read took in this process, such as a journal's after a
//! restart, cannot be opened by mistake: they go through [`read`]. A batch
//! is applied whole or not at all, so its records are all checked before
//! any is walked: no walk checks as it goes.
//!
//! **A batch checked as it comes** ([`check`]): a member's `APPEND` carries
//! batches the frame's checksum leaves out (SHAPES 7.1 field 5), so the
//! receiver checks each one's length and checksum before it keeps it
//! (spec/SHELL.md 2.6). It reads neither the head nor the records, and
//! gives no mark: the apply still reads the batch with [`read`] until an
//! entry can carry the mark through Raft.
//!
//! Two things are not checked here, on purpose: the 1 MB cap on a batch,
//! whose exact count and whose fit with a 1 MB record are SHAPES question 27,
//! and whether the group, the term, the offset or the time are right, which
//! the kernel judges.

use alloc::vec::Vec;

use crate::crc::crc32;
use crate::num::{ix, len32, len64, put_u32, Reader};
use crate::record::Record;
use crate::value::{Check, Keys};
use crate::Refused;

/// Bytes of a batch's head: fields 1 to 8 (4 + 18 + 8 + 8 + 8 + 1 + 4).
pub const HEAD: u32 = 51;
/// Bytes of the checksum, field 10.
pub const CRC_LEN: u32 = 4;
/// Bytes of an empty batch: the head and the checksum.
pub const EMPTY: u32 = HEAD + CRC_LEN;

/// The one entry kind: records. Kind 1 is out of use and not reused, and a
/// batch of it does not decode (SHAPES 5.3 field 7; HEAL 3.3).
pub const ENTRY_RECORDS: u8 = 0;

/// A batch's head fields, those the writer gives: fields 2, 3, 5 and 6.
/// The length, the entry kind and the count are filled at the seal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    /// Field 2's resource id: 16 bytes.
    pub resource: [u8; 16],
    /// Field 2's group number. The home group is 0.
    pub group: u16,
    /// Field 3: which leader wrote it.
    pub term: u64,
    /// Field 5: the first record's offset.
    pub base: u64,
    /// Field 6: the time of every record in the batch, in milliseconds.
    pub time: u64,
}

/// Opens a batch in `out`: clears it, then keeps the head's bytes, zero for
/// now. Records are appended after them; [`seal`] closes the batch. Given a
/// buffer of capacity [`HEAD`] or more, it allocates nothing.
pub fn begin(out: &mut Vec<u8>) {
    out.clear();
    out.resize(ix(HEAD), 0);
}

/// Closes the batch opened in `out` by [`begin`], whose records number
/// `count`: fills the head with `head`, the length and the count, then
/// appends the checksum over it all. Given room for the checksum's 4 bytes,
/// it allocates nothing.
///
/// # Errors
/// [`Refused::BadLength`] when `out` is shorter than the head, so no batch
/// was opened, or when the batch's length does not fit a `u32`. Then `out`
/// is left as it was.
pub fn seal(out: &mut Vec<u8>, head: &Head, count: u32) -> Result<(), Refused> {
    fill_head(out, head, count)?;
    let crc = crc32(out);
    put_u32(out, crc);
    Ok(())
}

/// The first half of [`seal`]: fills the head of the batch opened in `out`
/// by [`begin`], whose records number `count`, with `head`, the count and
/// the length the batch has once its checksum's 4 bytes follow. The caller
/// appends the checksum, [`crc32`] over `out`, as `seal` does. A writer
/// that marks the checksum where it is made calls this half, so the mark
/// sits on the checksum alone (`batch-checksum.1`).
///
/// # Errors
/// As [`seal`]'s, leaving `out` as it was.
pub fn fill_head(out: &mut [u8], head: &Head, count: u32) -> Result<(), Refused> {
    if len64(out) < u64::from(HEAD) {
        return Err(Refused::BadLength);
    }
    let len = len32(out).and_then(|n| n.checked_add(CRC_LEN)).ok_or(Refused::BadLength)?;
    let fields = len
        .to_le_bytes()
        .into_iter()
        .chain(head.resource)
        .chain(head.group.to_le_bytes())
        .chain(head.term.to_le_bytes())
        .chain(head.base.to_le_bytes())
        .chain(head.time.to_le_bytes())
        .chain([ENTRY_RECORDS])
        .chain(count.to_le_bytes());
    for (b, field) in out.iter_mut().zip(fields) {
        *b = field;
    }
    Ok(())
}

/// The mark that [`read`] took one batch's bytes strictly in this
/// process: their length and the checksum they carry. Only [`read`] makes
/// one, and [`open`] takes it, so a caller cannot open bytes no read took.
/// It names the bytes by their length and checksum, so it opens only bytes
/// that carry both: a mark handed with the wrong entry is refused, but for
/// the one chance in 2^32 that two entries of one length share a checksum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checked {
    len: u32,
    crc: u32,
}

/// A batch, read strictly from one entry's bytes, in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Batch<'a> {
    head: Head,
    count: u32,
    records: &'a [u8],
    bytes: &'a [u8],
    checked: Checked,
}

impl<'a> Batch<'a> {
    /// Fields 2, 3, 5 and 6.
    #[inline]
    #[must_use]
    pub const fn head(&self) -> Head {
        self.head
    }

    /// Field 8: how many records it holds.
    #[inline]
    #[must_use]
    pub const fn count(&self) -> u32 {
        self.count
    }

    /// The records' bytes, field 9, as they stand.
    #[inline]
    #[must_use]
    pub const fn records_bytes(&self) -> &'a [u8] {
        self.records
    }

    /// The whole batch's bytes, as read.
    #[inline]
    #[must_use]
    pub const fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// The mark that [`read`] took these bytes, for [`open`] to open them
    /// again.
    #[inline]
    #[must_use]
    pub const fn checked(&self) -> Checked {
        self.checked
    }

    /// A walk over its records, in order, each read by its structure: the
    /// read checked them all strictly already, and [`open`] takes the mark
    /// that it did. It gives at most [`Batch::count`] records.
    #[inline]
    #[must_use]
    pub const fn records(&self) -> Records<'a> {
        Records { r: Reader::new(self.records), left: self.count }
    }
}

/// A walk over a batch's records, each read in place by its structure.
#[derive(Clone, Copy, Debug)]
pub struct Records<'a> {
    r: Reader<'a>,
    left: u32,
}

impl<'a> Iterator for Records<'a> {
    type Item = Record<'a>;

    fn next(&mut self) -> Option<Record<'a>> {
        if self.left == 0 {
            return None;
        }
        // The batch's read read every record, so this read gives one. Were
        // it ever to fail, on bytes never read but opened with a mark that
        // matches them by chance, the walk ends; it never panics.
        let read = match self.r.record_as(Check::Structure) {
            // A log's system record, which only this arm costs.
            Err(Refused::MustUnderstand) => self.r.system_as_record(),
            r => r,
        };
        match read {
            Ok(rec) => {
                self.left -= 1;
                Some(rec)
            }
            Err(_) => {
                self.left = 0;
                None
            }
        }
    }
}

/// The checked parts of one entry's bytes: the fields the checksum covers,
/// with the length checked against the entry's; then the length and the
/// checksum the bytes carry.
fn fields(entry: &[u8]) -> Result<(&[u8], Checked), Refused> {
    let mut r = Reader::new(entry);
    let len = r.u32()?;
    if Some(len) != len32(entry) || len < EMPTY {
        return Err(Refused::BadLength);
    }
    let (fields, crc) = entry.split_last_chunk::<4>().ok_or(Refused::BadLength)?;
    Ok((fields, Checked { len, crc: u32::from_le_bytes(*crc) }))
}

/// The head of a batch's `fields`, its count, and a reader at its records.
fn head(fields: &[u8]) -> Result<(Head, u32, Reader<'_>), Refused> {
    let mut r = Reader::new(fields);
    r.u32()?;
    let resource = <[u8; 16]>::try_from(r.take(16)?).map_err(|_| Refused::PastEnd)?;
    let group = r.u16()?;
    let term = r.u64()?;
    let base = r.u64()?;
    let time = r.u64()?;
    if r.u8()? != ENTRY_RECORDS {
        return Err(Refused::BadEntryKind);
    }
    let count = r.u32()?;
    Ok((Head { resource, group, term, base, time }, count, r))
}

/// One batch: one Raft entry's bytes, read strictly. `keys` is the room the
/// records' values keep a wide object's keys in ([`Keys`]).
///
/// # Errors
/// [`Refused::BadLength`], [`Refused::BadCrc`], [`Refused::BadEntryKind`]
/// and [`Refused::Trailing`] as the module says, and as
/// [`Reader::logged_record`] for a record that does not read,
/// [`Refused::PastEnd`] among them when the records end before the count
/// does.
pub fn read<'a>(entry: &'a [u8], keys: &mut Keys) -> Result<Batch<'a>, Refused> {
    let (fields, checked) = fields(entry)?;
    if crc32(fields) != checked.crc {
        return Err(Refused::BadCrc);
    }
    let (head, count, mut r) = head(fields)?;
    let records = r.rest();
    // Each record takes two bytes at least, so a count past the bytes left
    // ends in a refusal, never in a long loop.
    for _ in 0..count {
        // A log's batch may hold system records (SHAPES 8), which the read
        // of a client's record refuses: each is read again by its own
        // reader, so a data record's read costs what it did.
        match r.record(keys) {
            Err(Refused::MustUnderstand) => {
                r.system_as_record()?;
            }
            Err(e) => return Err(e),
            Ok(_) => {}
        }
    }
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    Ok(Batch { head, count, records, bytes: entry, checked })
}

/// One entry's bytes checked as a batch as they come, before they are kept:
/// the length against the entry's, then the checksum (`batch-checksum.1`).
/// The head and the records are not read; [`read`] reads them.
///
/// # Errors
/// [`Refused::BadLength`] and [`Refused::BadCrc`] as [`read`] gives them,
/// and [`Refused::PastEnd`] for an entry too short for a length.
pub fn check(entry: &[u8]) -> Result<(), Refused> {
    let (fields, checked) = fields(entry)?;
    if crc32(fields) != checked.crc {
        return Err(Refused::BadCrc);
    }
    Ok(())
}

/// One batch this process read with [`read`] before, opened with the mark
/// the read gave (`checked`): its length and its head are checked, and the
/// checksum it carries is compared with the mark's, but the checksum is not
/// run and its records are not read. So each receiver runs the checksum and
/// the strict read once (`batch-checksum.1`), and what reads the batch
/// again pays for neither. Its walk reads by structure and never panics.
///
/// # Errors
/// [`Refused::BadLength`] and [`Refused::BadEntryKind`] as [`read`] gives
/// them, and [`Refused::PastEnd`] for an entry too short for a length;
/// [`Refused::BadLength`] too when the entry's length is not the mark's,
/// and [`Refused::BadCrc`] when the checksum it carries is not the mark's.
pub fn open(entry: &[u8], checked: Checked) -> Result<Batch<'_>, Refused> {
    let (fields, carried) = fields(entry)?;
    if carried.len != checked.len {
        return Err(Refused::BadLength);
    }
    if carried.crc != checked.crc {
        return Err(Refused::BadCrc);
    }
    let (head, count, r) = head(fields)?;
    Ok(Batch { head, count, records: r.rest(), bytes: entry, checked })
}
