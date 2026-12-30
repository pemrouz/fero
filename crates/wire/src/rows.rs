//! Slice 2's journal rows (SHAPES 6.3, 6.7 and 7.4's config changes; slice
//! 2's draft, spec/HEAL.md 3.1 and 3.3): a repair row (kind 4), an install
//! row (kind 5) and an entry row of type 2, a member change, or of type 3,
//! growth's joint change or Raft's leave of it. Slice 1 writes none of
//! them.
//!
//! **The rows.** Each has 6.3's 40-byte head, as [`crate::journal`]'s rows
//! do; what its checksum covers past the head's first 36 bytes is the
//! kind's:
//! - a member change, kind 1 of type 2: its whole body, 26 bytes: the
//!   entry's index and term (`u64` each), the type, then the change as
//!   7.4 draws it, its kind (`u8`: 0 add a voter, 1 remove, 3 add a
//!   learner, etcd's numbers; 2, etcd's update, and every other value do
//!   not decode) and the peer id it names (`u64`);
//! - a joint change, kind 1 of type 3: its whole body, 36 or 18 bytes: the
//!   index, the term, the type, then a count (`u8`, 2 for growth's two
//!   learners made voters, 0 for Raft's leave) and each change as type
//!   2's, of kind 0 (HEAL 2.4); any other count or kind does not decode;
//! - a repair, kind 4: the index and term of the entry it replaces (`u64`
//!   each), 16 bytes, but not the batch after them, which has its own
//!   checksum and is not read here, as an entry's is not;
//! - an install, kind 5: its whole body, 17 bytes: the snapshot's last
//!   index and term (`u64` each), then "log kept" (`u8`, 1 when the log
//!   after the snapshot is kept, 0 when it all goes; any other value does
//!   not decode).
//!
//! **The reader.** [`Reader::any_journal_row`] reads one row of any kind
//! SHAPES 6.3 draws, slice 2's with slice 1's, each as strictly as
//! [`Reader::journal_row`] reads slice 1's, in the same order: the head,
//! the kind, the reserved bytes, the body's length for the kind, the
//! checksum, then the fields the checksum covers. Slice 1's reader is left
//! as it was: it still refuses kind 4 and type 2 (`bad-journal-row-kind-4`,
//! `bad-journal-row-entry-type-2`), until the step that turns slice 2's
//! rows on in the journal.
//!
//! [`Row::any_body`] reads the body of a row read so; [`put_any_row`]
//! writes a row of any kind from its body, with the checksum's reach its
//! kind gives.

use alloc::vec::Vec;

use crate::crc::{crc32, update};
use crate::journal::{entry, kind, put_head_fields, Bad, Entry, Row, CUT_LEN, ENTRY_HEAD, ROW_HEAD, TERM_VOTE_LEN};
use crate::num::{ix, ix64, len32, len64, put_u32};
use crate::tape::Group;
use crate::Reader;

/// SHAPES 11.5: a repair row.
pub const REPAIR: u8 = 4;
/// SHAPES 11.5: an install row.
pub const INSTALL: u8 = 5;
/// SHAPES 6.3 field 8, an entry's type 2: a member change.
pub const MEMBER: u8 = 2;
/// SHAPES 6.3 field 8, an entry's type 3: a joint change (HEAL 2.4).
pub const JOINT: u8 = 3;
/// A member change's body: index, term, type, the change's kind and its
/// peer id. Its checksum covers all of it.
pub const MEMBER_LEN: u32 = 26;
/// The part of a repair row's body under the row's checksum: the index and
/// the term. The batch follows.
pub const REPAIR_HEAD: u32 = 16;
/// An install row's body: index, term and "log kept".
pub const INSTALL_LEN: u32 = 17;

/// A member change (SHAPES 7.4, an `APPEND`'s entry of type 2; 6.3): what
/// it does, etcd's numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// 0: add a voter, which is how a learner is promoted.
    Voter,
    /// 1: remove.
    Remove,
    /// 3: add a learner.
    Learner,
}

impl Change {
    /// The change's code.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Change::Voter => 0,
            Change::Remove => 1,
            Change::Learner => 3,
        }
    }

    /// The change a code names: 0, 1 or 3; `None` for 2 (etcd's update) and
    /// every other value.
    #[must_use]
    pub const fn of(code: u8) -> Option<Change> {
        match code {
            0 => Some(Change::Voter),
            1 => Some(Change::Remove),
            3 => Some(Change::Learner),
            _ => None,
        }
    }
}

/// A member change's 9 bytes (SHAPES 7.4): what it does and the peer it
/// names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemberChange {
    /// What it does.
    pub change: Change,
    /// The peer id it names.
    pub peer: u64,
}

/// A config entry's change (SHAPES 7.4, types 2 and 3): one simple change,
/// or growth's joint change and Raft's leave of it (HEAL 2.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conf {
    /// Type 2: one simple change.
    Simple(MemberChange),
    /// Type 3 with two changes: these two learners made voters at once.
    Enter([u64; 2]),
    /// Type 3 with none: Raft's leave of the joint config.
    Leave,
}

impl Conf {
    /// Its entry's type: 2 or 3.
    #[must_use]
    pub const fn ty(self) -> u8 {
        match self {
            Conf::Simple(_) => MEMBER,
            Conf::Enter(_) | Conf::Leave => JOINT,
        }
    }

    /// Its bytes past the entry's type (SHAPES 7.4), at the start of 19,
    /// and how many: a simple change's kind and peer id; a joint one's
    /// count, then each change as a simple one's.
    #[must_use]
    pub fn bytes(self) -> ([u8; 19], u32) {
        let mut b = [0u8; 19];
        let n = match self {
            Conf::Simple(m) => {
                b[0] = m.change.code();
                b[1..9].copy_from_slice(&m.peer.to_le_bytes());
                9
            }
            Conf::Enter([p, q]) => {
                b[0] = 2;
                b[1] = Change::Voter.code();
                b[2..10].copy_from_slice(&p.to_le_bytes());
                b[10] = Change::Voter.code();
                b[11..].copy_from_slice(&q.to_le_bytes());
                19
            }
            Conf::Leave => 1,
        };
        (b, n)
    }

    /// The length of its entry row's body (6.3): the index, the term, the
    /// type and its bytes, 26, 36 or 18.
    #[must_use]
    pub const fn row_len(self) -> u32 {
        match self {
            Conf::Simple(_) => MEMBER_LEN,
            Conf::Enter(_) => 36,
            Conf::Leave => 18,
        }
    }
}

/// The change an entry row's body `b` of type 2 or 3 holds (its index, its
/// term, the type, then the change); none for one that does not decode,
/// or whose length is not its change's.
fn conf_of(b: &[u8]) -> Option<Conf> {
    let voter = |at: u32| if b.get(ix(at)) == Some(&Change::Voter.code()) { u64_at(b, at + 1) } else { None };
    let conf = match (*b.get(16)?, *b.get(17)?) {
        (MEMBER, code) => Conf::Simple(MemberChange { change: Change::of(code)?, peer: u64_at(b, 18)? }),
        (JOINT, 0) => Conf::Leave,
        (JOINT, 2) => Conf::Enter([voter(18)?, voter(27)?]),
        _ => return None,
    };
    (len64(b) == u64::from(conf.row_len())).then_some(conf)
}

/// A row's body, by kind, read from a row [`Reader::any_journal_row`] gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body<'a> {
    /// Kind 1, type 0 or 1: Raft's own empty entry, or a batch.
    Entry(Entry<'a>),
    /// Kind 1, type 2 or 3: a config change at an index and a term.
    Member {
        /// The entry's Raft index.
        index: u64,
        /// Its term.
        term: u64,
        /// The change.
        change: Conf,
    },
    /// Kind 2: a term and vote (SHAPES 6.4).
    HardState {
        /// The term.
        term: u64,
        /// The vote, 0 for none.
        vote: u64,
        /// The commit index.
        commit: u64,
    },
    /// Kind 3: a cut (SHAPES 6.5).
    Cut {
        /// The last offset kept.
        offset: u64,
        /// The last index kept.
        index: u64,
    },
    /// Kind 4: a repair (SHAPES 6.7).
    Repair {
        /// The index of the entry it replaces.
        index: u64,
        /// That entry's term.
        term: u64,
        /// The good batch, whole.
        batch: &'a [u8],
    },
    /// Kind 5: an install (SHAPES 6.7).
    Install {
        /// The snapshot's last index.
        index: u64,
        /// Its term.
        term: u64,
        /// Whether the log after the snapshot is kept.
        kept: bool,
    },
}

/// The `u64` at `at` in `b`, if `b` holds it.
fn u64_at(b: &[u8], at: u32) -> Option<u64> {
    let from = ix(at);
    Some(u64::from_le_bytes(b.get(from..from + 8)?.try_into().ok()?))
}

impl<'a> Row<'a> {
    /// The row's body by its kind; `None` for bytes
    /// [`Reader::any_journal_row`] would refuse.
    #[must_use]
    pub fn any_body(&self) -> Option<Body<'a>> {
        let b = self.body;
        match self.kind {
            kind::ENTRY if matches!(b.get(16), Some(&(MEMBER | JOINT))) => {
                Some(Body::Member { index: u64_at(b, 0)?, term: u64_at(b, 8)?, change: conf_of(b)? })
            }
            kind::ENTRY => self.entry().map(Body::Entry),
            kind::TERM_VOTE if len64(b) == u64::from(TERM_VOTE_LEN) => {
                Some(Body::HardState { term: u64_at(b, 0)?, vote: u64_at(b, 8)?, commit: u64_at(b, 16)? })
            }
            kind::CUT if len64(b) == u64::from(CUT_LEN) => {
                Some(Body::Cut { offset: u64_at(b, 0)?, index: u64_at(b, 8)? })
            }
            REPAIR => {
                let batch = b.get(ix(REPAIR_HEAD)..).filter(|x| !x.is_empty())?;
                Some(Body::Repair { index: u64_at(b, 0)?, term: u64_at(b, 8)?, batch })
            }
            INSTALL if len64(b) == u64::from(INSTALL_LEN) => {
                let kept = match b.get(16)? {
                    0 => false,
                    1 => true,
                    _ => return None,
                };
                Some(Body::Install { index: u64_at(b, 0)?, term: u64_at(b, 8)?, kept })
            }
            _ => None,
        }
    }
}

/// Appends a row's head, fields 1 to 6, then its checksum over them and
/// `covered`, the part of the body its kind puts under it: the CRC of the
/// head carried on over `covered`, one pass over the bytes. (Slice 1's
/// rows work the same CRC out by combining two, which costs more.)
fn put_head(out: &mut Vec<u8>, k: u8, len: u32, chain: u64, group: &Group, covered: &[u8]) {
    let from = put_head_fields(out, k, len, chain, group);
    let crc = out.get(ix64(from)..).map_or(0, |head| update(crc32(head), covered));
    put_u32(out, crc);
}

/// Appends a repair row (kind 4): the head, its checksum over the index and
/// term, then the index, the term and the batch whole.
///
/// # Panics
/// When the batch is 2^32 - 16 bytes or more.
pub fn put_repair(out: &mut Vec<u8>, chain: u64, group: &Group, index: u64, term: u64, batch: &[u8]) {
    let len = len32(batch).and_then(|n| n.checked_add(REPAIR_HEAD)).expect("a journal row's body is below 2^32 bytes");
    let mut fields = [0u8; 16];
    fields[..8].copy_from_slice(&index.to_le_bytes());
    fields[8..].copy_from_slice(&term.to_le_bytes());
    put_head(out, REPAIR, len, chain, group, &fields);
    out.extend_from_slice(&fields);
    out.extend_from_slice(batch);
}

/// Appends an install row (kind 5): the head, its checksum over the whole
/// body, then the index, the term and "log kept".
pub fn put_install(out: &mut Vec<u8>, chain: u64, group: &Group, index: u64, term: u64, kept: bool) {
    let mut body = [0u8; 17];
    body[..8].copy_from_slice(&index.to_le_bytes());
    body[8..16].copy_from_slice(&term.to_le_bytes());
    body[16] = u8::from(kept);
    put_head(out, INSTALL, INSTALL_LEN, chain, group, &body);
    out.extend_from_slice(&body);
}

/// Appends a config change's entry row (kind 1, type 2 or 3): the head,
/// its checksum over the whole body, then the index, the term, the type
/// and the change's bytes ([`Conf::bytes`]).
pub fn put_member(out: &mut Vec<u8>, chain: u64, group: &Group, index: u64, term: u64, change: Conf) {
    let mut body = [0u8; 36];
    body[..8].copy_from_slice(&index.to_le_bytes());
    body[8..16].copy_from_slice(&term.to_le_bytes());
    body[16] = change.ty();
    let (bytes, n) = change.bytes();
    let n = ix(n);
    body[17..17 + n].copy_from_slice(&bytes[..n]);
    let body = &body[..17 + n];
    put_head(out, kind::ENTRY, change.row_len(), chain, group, body);
    out.extend_from_slice(body);
}

/// Appends a row of any kind from its body: slice 1's kinds as
/// [`crate::journal`] writes them, slice 2's as above.
///
/// # Panics
/// When the body passes a `u32`'s count of bytes.
pub fn put_any_row(out: &mut Vec<u8>, chain: u64, group: &Group, body: &Body<'_>) {
    match *body {
        Body::Entry(e) => crate::journal::put_entry(out, chain, group, &e),
        Body::Member { index, term, change } => put_member(out, chain, group, index, term, change),
        Body::HardState { term, vote, commit } => {
            let mut b = [0u8; 24];
            b[..8].copy_from_slice(&term.to_le_bytes());
            b[8..16].copy_from_slice(&vote.to_le_bytes());
            b[16..].copy_from_slice(&commit.to_le_bytes());
            put_head(out, kind::TERM_VOTE, TERM_VOTE_LEN, chain, group, &b);
            out.extend_from_slice(&b);
        }
        Body::Cut { offset, index } => {
            let mut b = [0u8; 16];
            b[..8].copy_from_slice(&offset.to_le_bytes());
            b[8..].copy_from_slice(&index.to_le_bytes());
            put_head(out, kind::CUT, CUT_LEN, chain, group, &b);
            out.extend_from_slice(&b);
        }
        Body::Repair { index, term, batch } => put_repair(out, chain, group, index, term, batch),
        Body::Install { index, term, kept } => put_install(out, chain, group, index, term, kept),
    }
}

impl<'a> Reader<'a> {
    /// One journal row of any kind SHAPES 6.3 draws, read strictly: slice
    /// 1's three kinds as [`Reader::journal_row`] reads them, and slice 2's
    /// repair and install rows and an entry's types 2 and 3, a config
    /// change. The reader moves only when it reads.
    ///
    /// # Errors
    /// The [`Bad`] that names what was wrong: [`Bad::Kind`] for a kind of 0
    /// or past 5; [`Bad::RowReserved`]; [`Bad::BodyLength`] for a body not
    /// of its kind's length (a member change's 26 bytes, a joint one's 36 or
    /// 18, an install's 17, a repair's index and term with a batch after
    /// them); [`Bad::RowCrc`]; [`Bad::EntryType`] for an entry's type past
    /// 3; [`Bad::LogKept`] for an install's "log kept" byte past 1;
    /// [`Bad::Change`] for a member change's kind other than 0, 1 or 3, or
    /// a joint one's count other than 2 or 0 or kind other than 0, or a
    /// count its length does not hold; [`Bad::Field`] of
    /// [`crate::Refused::PastEnd`] when the bytes end inside the row.
    pub fn any_journal_row(&mut self) -> Result<Row<'a>, Bad> {
        let mut r = *self;
        let head = r.take(u64::from(ROW_HEAD))?;
        let mut h = Reader::new(head);
        let k = h.u8()?;
        let reserved = h.take(3)?;
        let len = h.u32()?;
        let chain = h.u64()?;
        let resource = h.take16()?;
        let group = h.u16()?;
        let reserved2 = h.take(2)?;
        let covered = h.since(Reader::new(head));
        let crc = h.u32()?;
        if !(kind::ENTRY..=INSTALL).contains(&k) {
            return Err(Bad::Kind);
        }
        if reserved != [0, 0, 0] || reserved2 != [0, 0] {
            return Err(Bad::RowReserved);
        }
        let at_body = r;
        // The bytes under the checksum, by kind; an entry's reach is its
        // type's, so its first 17 bytes come first.
        let under = match k {
            kind::ENTRY => {
                if len < ENTRY_HEAD {
                    return Err(Bad::BodyLength);
                }
                let mut peek = r;
                let first = peek.take(u64::from(ENTRY_HEAD))?;
                let whole = match first.get(16) {
                    Some(&MEMBER) => Some(len == MEMBER_LEN),
                    Some(&JOINT) => Some(len == 36 || len == 18),
                    _ => None,
                };
                if whole == Some(false) {
                    return Err(Bad::BodyLength);
                }
                if whole.is_some() {
                    r.take(u64::from(len))?
                } else {
                    r.take(u64::from(ENTRY_HEAD))?
                }
            }
            kind::TERM_VOTE | kind::CUT | INSTALL => {
                let fixed = match k {
                    kind::TERM_VOTE => TERM_VOTE_LEN,
                    kind::CUT => CUT_LEN,
                    _ => INSTALL_LEN,
                };
                if len != fixed {
                    return Err(Bad::BodyLength);
                }
                r.take(u64::from(fixed))?
            }
            _ => {
                if len <= REPAIR_HEAD {
                    return Err(Bad::BodyLength);
                }
                r.take(u64::from(REPAIR_HEAD))?
            }
        };
        if update(crc32(covered), under) != crc {
            return Err(Bad::RowCrc);
        }
        match (k, under.get(16)) {
            (kind::ENTRY, Some(&entry::EMPTY)) if len != ENTRY_HEAD => return Err(Bad::BodyLength),
            (kind::ENTRY, Some(&entry::BATCH)) if len == ENTRY_HEAD => return Err(Bad::BodyLength),
            (kind::ENTRY, Some(&(MEMBER | JOINT))) if conf_of(under).is_none() => return Err(Bad::Change),
            (kind::ENTRY, Some(&entry::EMPTY | &entry::BATCH | &MEMBER | &JOINT)) => {}
            (kind::ENTRY, _) => return Err(Bad::EntryType),
            (INSTALL, Some(&(0 | 1))) => {}
            (INSTALL, _) => return Err(Bad::LogKept),
            _ => {}
        }
        r.take(u64::from(len) - len64(under))?;
        let body = r.since(at_body);
        *self = r;
        Ok(Row { kind: k, chain, group: Group { resource, group }, body })
    }

    /// One row of a group's log journal, read strictly: slice 1's three
    /// kinds, an entry of any of 6.3's types among them, a member change
    /// too. The reader moves only when it reads.
    ///
    /// # Errors
    /// As [`Reader::any_journal_row`], and [`Bad::Kind`] for a repair or an
    /// install row, which a group's store holds (6.7), never this journal.
    pub fn log_row(&mut self) -> Result<Row<'a>, Bad> {
        let mut r = *self;
        let row = r.any_journal_row()?;
        if row.kind > kind::CUT {
            return Err(Bad::Kind);
        }
        *self = r;
        Ok(row)
    }
}
