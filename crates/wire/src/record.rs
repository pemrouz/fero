//! A record in the log (SHAPES 5.2): one write, or one fact about a
//! writer's stream, inside a batch.
//!
//! | # | Field | Bytes |
//! |---|---|---|
//! | 1 | length | `varint`: the bytes of the rest of the record |
//! | 2 | kind | `u8`: bits 0 to 1 the change's type, bits 2 to 4 the record kind, bit 5 `at` follows, bit 6 a mark (fields 5 and 6 are a deriver reader's stream and mark), bit 7 more flags follow |
//! | 3 | more flags | `u8`s, when bit 7 is set: each byte's bit 7 says one more follows |
//! | 4 | slot sequence | `varint` |
//! | 5 | stream | `u64` |
//! | 6 | number | `varint` |
//! | 7 | floor | `varint` |
//! | 8 to 10 | not used | dropped: the stream and number carry the mark |
//! | 11 | the change | as SHAPES 5.1; for an outcome, its key with no field-path step, then the outcome; for a bare mark, its output slot as a `u16` |
//! | 12 to 16 | the tail | the rest, up to the length: the more flags' fields, and what a newer writer adds |
//!
//! Fields 1, 2 and 4 are in every record (and 3 when bit 7 says so), so a
//! reader steps over a kind it may skip and still has its slot sequence
//! (SHAPES 11.11 rule 2). Fields 5 to 7 are in every record of kinds 0 to 3.
//!
//! **An expiry time and an expiry** (spec/SURFACE.md 5.13 picks 3 and 4). A
//! whole-row set the leader stamps with a row's end has more-flags bit 0
//! ([`MORE_EXPIRY`]), field 12 after the change, the end as a `varint` of
//! milliseconds in writer time, not 0, and field 15 last, the end's length,
//! the ttl it came from, a `varint` from 1 to [`TTL_MOST`] (V5-81;
//! [`Ending`], [`put_set_record_ending`], [`put_change_record_ending`]).
//! The length comes after the lock and the once name, so their places do
//! not move (SHAPES 11.11 rule 1). The read keeps both in the tail, and
//! [`Record::ending`] reads them from there. An expiry (kind 3,
//! [`put_expiry_record`]) has one form: change type 2, no `at`, no mark and
//! no more flags ([`Refused::BadKind`] else); its key with no field-path
//! step, then its reason, 1 to 4 ([`Reason`]; [`Refused::BadOutcome`]
//! else).
//!
//! **A lock** (spec/SURFACE.md 5.16; `fence-tokens.2`). A write taken under
//! a `lock` guard has more-flags bit 2 ([`MORE_LOCK`]) on its first record
//! and field 13, the lock ([`Lock`]): its name as `text`, then its token as
//! a position, after field 12 when bit 0 is set too ([`More`],
//! [`put_change_record_more`], [`put_set_record_more`]). A remove of
//! nothing taken under one carries it on its outcome
//! ([`put_outcome_record_locked`]). [`Record::lock`] reads it from the
//! tail.
//!
//! **A tie** (spec/SURFACE.md 5.17; `presence-rows.4`). A whole-row set
//! written `while: 'session'` has more-flags bit 1 ([`MORE_TIE`]), with no
//! field: the record's stream names the session ([`More::tie`],
//! [`Record::tied`]). The read refuses it on any other record
//! ([`Refused::BadKind`]): a remove, an insert, `at`, a field path, stream
//! 0, or a stream with bit 63.
//!
//! **The kinds** (SHAPES 11.3). 0 a data change; 1 an outcome with no
//! change, which is its key, then 1 a resent attempt's refusal and its code
//! (a session's end in a group among them, its first `lapsed`), 2 a remove
//! of nothing, 3 a call taken, or 4 a room write that made no record, whose
//! key is its room's one step (spec/SURFACE.md 5.9); 2 a bare mark, which
//! has a mark and no change, only its output slot. 5 and 6 may be skipped:
//! the read gives [`Body::Skipped`]. 3, an expiry (spec/SURFACE.md 5.13
//! pick 3), is a remove the writer makes when writer time passes a row's
//! end: read as [`Body::Change`], a remove of the whole row, with its
//! reason ([`Record::reason`]). 4, a system record, is taken only in a
//! log's batch ([`Reader::logged_record`]), checked by [`crate::system`]'s
//! reader and given as [`Body::Skipped`]; [`Reader::record`], which reads a
//! client's records, refuses it, and 7, as ones it must understand:
//! [`Refused::MustUnderstand`]. So is change type 3, the one
//! free code, in a record of any kind, and a value tag past the base set,
//! 11 and up, in a change's value (SHAPES 11.2).
//!
//! **Marks** (SHAPES 5.2 fields 2, 5 and 6; the deriver's design, 3). A
//! deriver reader writes on a stream of its own: bit 63 set, the low 51 bits
//! of the hash of its name in bits 12 to 62, and the source slot in bits 0
//! to 11. Its numbers are its marks: the source record's sequence × 256 and
//! the write's place among that record's writes to one output slot, 255 for
//! a bare mark. Bit 6 of the kind byte says so, and it is set exactly when
//! the stream's bit 63 is: a record where the two disagree is refused
//! ([`Refused::BadMark`]). So a mark costs no byte beyond a plain record's.
//!
//! **The writers** put a record into an open batch's buffer, in place: the
//! length first, worked out from the parts' sizes, then each field once.
//! They take the change as a strict read gave it, so its bytes are copied
//! once, whole, from the ask (the kernel's design, 5.5, CP2). They allocate
//! nothing beyond the buffer they are given. They set bit 6 from the
//! stream, so a record of a deriver's stream has it and no other does. A
//! bare mark is always a mark: given a stream without bit 63,
//! [`put_mark_record`] writes what it is given, and the read refuses it.
//! The more flags they write are a row's end, a tie and a lock.
//!
//! **The read** is strict and in place: each part is a slice of the bytes
//! read. Beyond what every read refuses, it refuses by name the bits of a
//! kind byte that do not fit together ([`Refused::BadKind`]), a bit 6 that
//! does not match the stream ([`Refused::BadMark`]), a last more flags byte
//! of 0 ([`Refused::EmptyFlags`]), a more flag a record of its kind never
//! sets ([`Refused::BadKind`]: a data change sets only bits 0 to 2, bit 1
//! as above, a remove of nothing only bit 2, and no other outcome nor a
//! bare mark any),
//! a bare mark's output slot past 4,095 ([`Refused::BadSlot`]), a bad
//! outcome ([`Refused::BadOutcome`]), a field that runs past the
//! record's length ([`Refused::PastEnd`]), and an end of 0, an end with
//! no length after it, or a length of 0 or past [`TTL_MOST`]
//! ([`Refused::BadTtl`]). Fields 12, 13 and 15 are read strictly when
//! their bits say they follow. The bytes after the fields it knows, up to
//! the length, are given as the tail, and stepped over (SHAPES 11.11 rule
//! 1).

use alloc::vec::Vec;

use crate::ask::TTL_MOST;
use crate::change::{Change, Steps, Type};
use crate::num::{len64, put_u16, put_u64, put_varint, varint_into, varint_len, Reader};
use crate::slot::SLOTS;
use crate::text::put_text;
use crate::value::{Check, Keys};
use crate::version::put_position;
use crate::{Refused, Version};

/// Record kind 0: a data change.
pub const KIND_CHANGE: u8 = 0;
/// Record kind 1: an outcome with no change.
pub const KIND_OUTCOME: u8 = 1;
/// Record kind 2: a bare mark.
pub const KIND_MARK: u8 = 2;
/// Record kind 3: an expiry.
pub const KIND_EXPIRY: u8 = 3;
/// Kind 4: a system record (SHAPES 8), taken only in a log's batch.
pub const KIND_SYSTEM: u8 = 4;

/// A record's more-flags bit 0 (SHAPES 5.2 field 3): field 12, the row's
/// end, follows the change, and field 15, its length, comes last.
pub const MORE_EXPIRY: u8 = 1;
/// A record's more-flags bit 1 (SHAPES 5.2 field 3): the row is tied to
/// the record's stream, its writer's session (spec/SURFACE.md 5.17), with
/// no field. Only on a whole-row update with no `at`, in a stream that is
/// not 0 and has no bit 63, since no lease binds those. An ask's bit 1
/// says the same (SHAPES 7.5 field 14).
pub const MORE_TIE: u8 = 1 << 1;
/// A record's more-flags bit 2 (SHAPES 5.2 field 3): field 13, the lock
/// the write was taken under, follows the change, after field 12 when bit
/// 0 is set too.
pub const MORE_LOCK: u8 = 1 << 2;

/// Kind byte bit 5: `at` follows in the change.
pub const HAS_AT: u8 = 1 << 5;
/// Kind byte bit 6: a mark. The record's stream (field 5) is a deriver
/// reader's, and its number (field 6) is the reader's mark (SHAPES 5.2).
pub const HAS_MARK: u8 = 1 << 6;

/// A stream's bit 63: set on a deriver reader's stream, and on no other
/// (SHAPES 5.2 field 5). Bit 6 of a kind byte is set exactly when the
/// stream has it.
pub const MARK_STREAM: u64 = 1 << 63;
/// Kind byte bit 7: more flags follow the kind byte.
pub const HAS_MORE: u8 = 1 << 7;

/// The most bytes a record's fields before its body can take as this
/// crate's writers write them: field 1's length and fields 4, 6 and 7 at
/// a `varint`'s widest, 10 bytes each, the kind byte and the stream's 8
/// (SHAPES 5.2). Not counted here: the more-flags byte, field 12, a row's
/// end, and field 15, its length, which a whole-row set with an end
/// carries; whoever reckons such a record adds them, 19 bytes at most (the
/// kernel's `TTL_MORE`). A
/// record's bytes are this at most, then its body: a change's bytes, an
/// outcome's row steps and at most 3 bytes more (an expiry's reason among
/// them), or a bare mark's 2. It is loose by up to 9 bytes, since a
/// record's length never takes a `varint`'s widest; the leader's seal at 1
/// MiB reckons an item's bound from it (spec/SHELL.md 2.6).
pub const HEAD_MOST: u64 = 10 + 1 + 10 + 8 + 10 + 10;

/// The change's type: bits 0 to 1 of a kind byte.
const TYPE_BITS: u8 = 0b11;

/// Outcome 1: a resent attempt's refusal, then its refusal code; since
/// V5-54 also a session's end in a group, code 60, on a first send too.
const OUTCOME_REFUSAL: u8 = 1;
/// Outcome 2: a remove of nothing.
const OUTCOME_NOTHING: u8 = 2;
/// Outcome 3: a call taken.
const OUTCOME_CALL_TAKEN: u8 = 3;
/// Outcome 4: a room write that made no record (spec/SURFACE.md 5.9, "The answers").
const OUTCOME_ROOM_NOTHING: u8 = 4;

/// The record kind of a kind byte: bits 2 to 4.
#[inline]
#[must_use]
pub const fn record_kind(kind: u8) -> u8 {
    (kind >> 2) & 0b111
}

/// A record's stream fields (SHAPES 5.2 fields 5 to 7): the writer's
/// stream, the record's number in it, and the writer's floor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numbers {
    /// Field 5, a `u64`.
    pub stream: u64,
    /// Field 6.
    pub number: u64,
    /// Field 7.
    pub floor: u64,
}

impl Numbers {
    /// Whether the stream is a deriver reader's, bit 63 set: then the
    /// number is a mark, and the kind byte's bit 6 must be set.
    #[inline]
    #[must_use]
    pub const fn is_mark(&self) -> bool {
        self.stream & MARK_STREAM != 0
    }
}

/// What an outcome record says (SHAPES 5.2 field 11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 1: a resent attempt's refusal, with its refusal code (SHAPES 11.7),
    /// never 0, which means done. Since V5-54 also a session's end in a
    /// group: code 60, `lapsed`, logged on a first send too (SHAPES 5.2).
    Refusal(u8),
    /// 2: a remove of nothing.
    Nothing,
    /// 3: a call taken.
    CallTaken,
    /// 4: a room write that made no record, `room.remove()` on an empty
    /// room or `room.set({})` on one; its key is the room's one step
    /// (spec/SURFACE.md 5.9, "The answers").
    /// A copy keeps a remove of nothing's answer as its row's version
    /// before it, and this one's as the record's own version.
    RoomNothing,
}

impl Outcome {
    /// How many bytes the outcome takes: 2 for a refusal, else 1.
    #[inline]
    const fn len(self) -> u64 {
        match self {
            Outcome::Refusal(_) => 2,
            Outcome::Nothing | Outcome::CallTaken | Outcome::RoomNothing => 1,
        }
    }
}

/// Why fero removed a row: an expiry's reason (SHAPES 5.2 field 11 of
/// kind 3; API 3.10's words on a remove fero made).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// 1: its ttl passed (`writer-time.4`).
    Ttl,
    /// 2: the resource's `max` rows rule.
    Max,
    /// 3: the resource's `where` rows rule.
    Where,
    /// 4: its session ended.
    Session,
}

impl Reason {
    /// The reason's byte.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Reason::Ttl => 1,
            Reason::Max => 2,
            Reason::Where => 3,
            Reason::Session => 4,
        }
    }

    /// The reason a byte names, if any.
    #[must_use]
    pub const fn of(code: u8) -> Option<Reason> {
        match code {
            1 => Some(Reason::Ttl),
            2 => Some(Reason::Max),
            3 => Some(Reason::Where),
            4 => Some(Reason::Session),
            _ => None,
        }
    }
}

/// What a record holds, by its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body<'a> {
    /// Kind 0: a data change. Bit 6 is set when `numbers` is a mark. Kind
    /// 3, an expiry, reads as this too: a remove of the whole row, with no
    /// mark ([`Record::reason`] gives its reason).
    Change {
        /// Fields 5 to 7.
        numbers: Numbers,
        /// Field 11.
        change: Change<'a>,
    },
    /// Kind 1: an outcome with no change. Bit 6 is set when `numbers` is a
    /// mark, a deriver reader's stream.
    Outcome {
        /// Fields 5 to 7.
        numbers: Numbers,
        /// Field 11's key: the row's steps. Its field path has none.
        row: Steps<'a>,
        /// What happened.
        outcome: Outcome,
    },
    /// Kind 2: a bare mark, with no change. Its numbers are always a mark.
    Mark {
        /// Fields 5 to 7.
        numbers: Numbers,
        /// Field 11: the output slot, below 4,096.
        slot: u16,
    },
    /// Kind 5 or 6, which a reader may skip, or a log's system record,
    /// kind 4: only fields 1 to 4 are read, and the rest is the tail.
    Skipped {
        /// The record kind.
        kind: u8,
    },
}

/// A record, read strictly, in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record<'a> {
    /// Field 4: the slot's sequence.
    pub seq: u64,
    /// Field 3: the more-flags bytes; empty when bit 7 is clear.
    pub more: &'a [u8],
    /// What the record holds.
    pub body: Body<'a>,
    /// The bytes after the fields this reader knows, up to the length:
    /// fields 12 to 16, stepped over.
    pub tail: &'a [u8],
    /// The whole record's bytes, its length first.
    pub bytes: &'a [u8],
}

impl Record<'_> {
    /// Fields 12 and 15, the row's end in writer time and its length, when
    /// more-flags bit 0 says they follow: the tail's first `varint`, and
    /// the one after field 13 when bit 2 is set too. None when the bit is
    /// clear. The read took the record only once the fields read strictly.
    #[must_use]
    pub fn ending(&self) -> Option<Ending> {
        let flags = *self.more.first()?;
        if flags & MORE_EXPIRY == 0 {
            return None;
        }
        let mut r = Reader::new(self.tail);
        let end = r.varint().ok()?;
        if flags & MORE_LOCK != 0 {
            r.text().ok()?;
            r.position().ok()?;
        }
        Some(Ending { end, length: r.varint().ok()? })
    }

    /// Field 13, the lock the write was taken under, when more-flags bit 2
    /// says it follows: in the tail, after field 12 when bit 0 is set too.
    /// None when the bit is clear. The read took the record only once the
    /// field read strictly.
    #[must_use]
    pub fn lock(&self) -> Option<Lock<'_>> {
        let flags = *self.more.first()?;
        if flags & MORE_LOCK == 0 {
            return None;
        }
        let mut r = Reader::new(self.tail);
        if flags & MORE_EXPIRY != 0 {
            r.varint().ok()?;
        }
        Some(Lock { name: r.text().ok()?, token: r.position().ok()? })
    }

    /// Whether the record ties its row to its stream: more-flags bit 1
    /// ([`MORE_TIE`]), which the read took only on a whole-row update.
    #[must_use]
    pub fn tied(&self) -> bool {
        self.more.first().is_some_and(|f| f & MORE_TIE != 0)
    }

    /// An expiry's reason (kind 3), the byte before the tail; none for any
    /// other kind.
    #[must_use]
    pub fn reason(&self) -> Option<Reason> {
        let mut r = Reader::new(self.bytes);
        r.varint().ok()?;
        if record_kind(r.u8().ok()?) != KIND_EXPIRY {
            return None;
        }
        let at = self.bytes.len().checked_sub(self.tail.len() + 1)?;
        Reason::of(*self.bytes.get(at)?)
    }
}

/// Field 13 (SHAPES 5.2): the lock a write was taken under, its name and
/// its token, the version of the write that took the lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lock<'a> {
    /// The lock's name.
    pub name: &'a str,
    /// Its token.
    pub token: Version,
}

impl Lock<'_> {
    /// Field 13's bytes: the name as `text`, then the token as a position.
    #[must_use]
    pub fn size(&self) -> u64 {
        let name = len64(self.name.as_bytes());
        u64::from(varint_len(name))
            + name
            + u64::from(varint_len(u64::from(self.token.epoch())))
            + u64::from(varint_len(self.token.seq()))
    }
}

/// A row's end and its length (SHAPES 5.2 fields 12 and 15; V5-81): the
/// time in writer time past which the leader removes the row, and the ttl
/// in milliseconds it came from, so `touch()` with no ttl can set the end
/// again from it. A copy keeps both with the row; all zero is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ending {
    /// Field 12, the end.
    pub end: u64,
    /// Field 15, the length: 1 to [`TTL_MOST`] on a record.
    pub length: u64,
}

impl Ending {
    /// No end: what a row with none holds.
    pub const NONE: Ending = Ending { end: 0, length: 0 };

    /// Whether it is [`Ending::NONE`].
    #[inline]
    #[must_use]
    pub const fn is_none(&self) -> bool {
        self.end == 0 && self.length == 0
    }

    /// Fields 12 and 15's bytes.
    #[inline]
    #[must_use]
    pub const fn size(&self) -> u32 {
        varint_len(self.end) + varint_len(self.length)
    }
}

/// What a data change's more flags say (SHAPES 5.2 fields 3, 12, 13 and
/// 15): a row's end and its length, a tie and a lock, any of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct More<'a> {
    /// Fields 12 and 15, the row's end in writer time and its length.
    pub end: Option<Ending>,
    /// Bit 1, no field: the row is tied to the record's stream.
    pub tie: bool,
    /// Field 13, the lock the write was taken under.
    pub lock: Option<Lock<'a>>,
}

impl More<'_> {
    /// None of them: a record with no more flags.
    pub const NONE: More<'static> = More { end: None, tie: false, lock: None };

    /// The more-flags byte: 0 when there is none.
    #[must_use]
    pub fn flags(&self) -> u8 {
        (if self.end.is_some() { MORE_EXPIRY } else { 0 })
            | (if self.tie { MORE_TIE } else { 0 })
            | if self.lock.is_some() { MORE_LOCK } else { 0 }
    }

    /// The bytes of fields 12, 13 and 15 after the change.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.end.map_or(0, |e| u64::from(e.size())) + self.lock.map_or(0, |l| l.size())
    }

    /// Whether there is none, so a record of it has no more flags.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.end.is_none() && !self.tie && self.lock.is_none()
    }

    /// Appends fields 12, 13 and 15, each when it is there: the length
    /// last, after the lock, as SHAPES 11.11 rule 1 puts a new field.
    fn put(&self, out: &mut Vec<u8>) {
        match (self.end, self.lock) {
            // The two numbers in one copy of a fixed size, cut back to
            // theirs: a ttl's record pays one, and no call to copy it.
            (Some(e), None) => {
                let mut buf = [0u8; 20];
                let n = varint_into(&mut buf, e.end);
                let m = varint_into(&mut buf[n..], e.length);
                let len = out.len() + n + m;
                out.extend_from_slice(&buf);
                out.truncate(len);
            }
            (end, lock) => {
                if let Some(e) = end {
                    put_varint(out, e.end);
                }
                if let Some(l) = lock {
                    put_text(out, l.name);
                    put_position(out, l.token);
                }
                if let Some(e) = end {
                    put_varint(out, e.length);
                }
            }
        }
    }
}

/// Whether a record that sets more-flags bit 1 may tie its row (SHAPES 5.2
/// field 3 bit 1): a data change that is a whole-row update with no `at`
/// (`kind`), whose field path has no step (`path`, how many), in a stream
/// a lease may bind, not 0 (the slot leader's own) and with no bit 63 (a
/// deriver reader's). [`Reader::record_as`] asks in the change's arm, only
/// for a record that sets bit 1, from what it has read: nothing on a plain
/// record's read touches the change after the body is made, since a read
/// of it there keeps the body in memory and copies every record out
/// (V5-70).
#[inline]
fn ties(kind: u8, n: &Numbers, path: u64) -> bool {
    Type::from_code(kind) == Ok(Type::Update) && kind & HAS_AT == 0 && path == 0 && n.stream != 0 && !n.is_mark()
}

/// Appends fields 1, 2 and 4 to 7: the length of a record whose fields after
/// them take `rest` bytes, then the kind byte, with bit 6 set when the
/// stream is a mark's, and the numbers.
fn put_head(out: &mut Vec<u8>, kind: u8, seq: u64, n: &Numbers, rest: u64) {
    let len =
        1 + u64::from(varint_len(seq)) + 8 + u64::from(varint_len(n.number)) + u64::from(varint_len(n.floor)) + rest;
    put_varint(out, len);
    out.push(if n.is_mark() { kind | HAS_MARK } else { kind });
    put_varint(out, seq);
    put_u64(out, n.stream);
    put_varint(out, n.number);
    put_varint(out, n.floor);
}

/// Appends a record of a data change (kind 0) to an open batch's buffer:
/// slot sequence `seq`, the numbers `n`, and `change`, whose bytes it copies
/// whole; bit 6 when `n` is a mark. It allocates nothing beyond `out`.
pub fn put_change_record(out: &mut Vec<u8>, seq: u64, n: &Numbers, change: &Change<'_>) {
    let at = if change.at().is_some() { HAS_AT } else { 0 };
    let kind = change.ty().code() | (KIND_CHANGE << 2) | at;
    let bytes = change.bytes();
    put_head(out, kind, seq, n, len64(bytes));
    out.extend_from_slice(bytes);
}

/// Appends a record of a data change (kind 0) that sets `value` at
/// `change`'s key: an update of the same row key and field path, with no
/// `at`, its value the one given, not the change's. The leader logs an
/// op's result so (`writer-judging.4`; SHAPES 7.5 field 16): `change` is
/// the op's update, and `value` the value read strictly or made in its
/// legal form. Bit 6 when `n` is a mark. It allocates nothing beyond `out`.
pub fn put_set_record(out: &mut Vec<u8>, seq: u64, n: &Numbers, change: &Change<'_>, value: &[u8]) {
    let key = key_bytes(change);
    let kind = Type::Update.code() | (KIND_CHANGE << 2);
    put_head(out, kind, seq, n, len64(key) + len64(value));
    out.extend_from_slice(key);
    out.extend_from_slice(value);
}

/// Appends fields 1 to 7 of a record with the more-flags byte `flags`,
/// not 0: as [`put_head`], with bit 7 and the byte.
fn put_head_more(out: &mut Vec<u8>, kind: u8, flags: u8, seq: u64, n: &Numbers, rest: u64) {
    let len =
        2 + u64::from(varint_len(seq)) + 8 + u64::from(varint_len(n.number)) + u64::from(varint_len(n.floor)) + rest;
    put_varint(out, len);
    let kind = kind | HAS_MORE;
    out.push(if n.is_mark() { kind | HAS_MARK } else { kind });
    out.push(flags);
    put_varint(out, seq);
    put_u64(out, n.stream);
    put_varint(out, n.number);
    put_varint(out, n.floor);
}

/// Appends a record of a data change (kind 0) as [`put_change_record`]
/// does, with the row's end and its length `e` as fields 12 and 15 after
/// it: a whole-row set with a ttl, its end stamped by the leader
/// (`writer-time.4`; spec/SURFACE.md 5.13 pick 1).
pub fn put_change_record_ending(out: &mut Vec<u8>, seq: u64, n: &Numbers, change: &Change<'_>, e: Ending) {
    put_change_record_more(out, seq, n, change, &More { end: Some(e), ..More::NONE });
}

/// Appends a record that sets `value` at `change`'s key as
/// [`put_set_record`] does, with the row's end and its length `e` as
/// fields 12 and 15 after it: a whole-row op's result or a touch.
pub fn put_set_record_ending(out: &mut Vec<u8>, seq: u64, n: &Numbers, change: &Change<'_>, value: &[u8], e: Ending) {
    put_set_record_more(out, seq, n, change, value, &More { end: Some(e), ..More::NONE });
}

/// Appends a record of a data change (kind 0) as [`put_change_record`]
/// does, with what `more` says after it: field 12, the row's end, bit 1, a
/// tie (5.17), field 13, the lock it was taken under (spec/SURFACE.md
/// 5.16), and field 15, the end's length, each when it is there. With
/// none, the record has no more flags.
pub fn put_change_record_more(out: &mut Vec<u8>, seq: u64, n: &Numbers, change: &Change<'_>, more: &More<'_>) {
    if more.is_empty() {
        return put_change_record(out, seq, n, change);
    }
    let at = if change.at().is_some() { HAS_AT } else { 0 };
    let kind = change.ty().code() | (KIND_CHANGE << 2) | at;
    let bytes = change.bytes();
    put_head_more(out, kind, more.flags(), seq, n, len64(bytes) + more.len());
    out.extend_from_slice(bytes);
    more.put(out);
}

/// Appends a record that sets `value` at `change`'s key as
/// [`put_set_record`] does, with what `more` says after it, as
/// [`put_change_record_more`] puts it: an op's result, a touch or a
/// merge's row, with an end, a tie or a lock.
pub fn put_set_record_more(
    out: &mut Vec<u8>,
    seq: u64,
    n: &Numbers,
    change: &Change<'_>,
    value: &[u8],
    more: &More<'_>,
) {
    if more.is_empty() {
        return put_set_record(out, seq, n, change, value);
    }
    let key = key_bytes(change);
    let kind = Type::Update.code() | (KIND_CHANGE << 2);
    put_head_more(out, kind, more.flags(), seq, n, len64(key) + len64(value) + more.len());
    out.extend_from_slice(key);
    out.extend_from_slice(value);
    more.put(out);
}

/// Appends an expiry (kind 3; `writer-time.5`; spec/SURFACE.md 5.13 pick
/// 3): slot sequence `seq`, the numbers `n` (the slot leader's own stream,
/// its number and floor `seq`), the remove of the whole row whose row key's
/// list is `row` (its bytes as [`Steps::bytes`] gives them), then
/// `reason`. It allocates nothing beyond `out`.
pub fn put_expiry_record(out: &mut Vec<u8>, seq: u64, n: &Numbers, row: &[u8], reason: Reason) {
    let kind = Type::Remove.code() | (KIND_EXPIRY << 2);
    put_head(out, kind, seq, n, len64(row) + 2);
    out.extend_from_slice(row);
    put_varint(out, 0);
    out.push(reason.code());
}

/// A change's key's bytes, its row key's list then its field path's: the
/// front of its bytes, before its `at` and its value.
#[must_use]
pub fn key_bytes<'a>(change: &Change<'a>) -> &'a [u8] {
    let bytes = change.bytes();
    let key = change.rows().bytes().len() + change.path().bytes().len();
    bytes.get(..key).unwrap_or(bytes)
}

/// Appends an outcome's field 11 (SHAPES 5.2): the row's steps, as a list
/// read strictly gave them, a field path of no steps, then the outcome. The
/// row of [`Outcome::RoomNothing`] is a room's one step: given more it
/// writes what it is given, and the read refuses it.
pub fn put_outcome(out: &mut Vec<u8>, row: &Steps<'_>, outcome: Outcome) {
    out.extend_from_slice(row.bytes());
    put_varint(out, 0);
    match outcome {
        Outcome::Refusal(code) => {
            out.push(OUTCOME_REFUSAL);
            out.push(code);
        }
        Outcome::Nothing => out.push(OUTCOME_NOTHING),
        Outcome::CallTaken => out.push(OUTCOME_CALL_TAKEN),
        Outcome::RoomNothing => out.push(OUTCOME_ROOM_NOTHING),
    }
}

/// Appends a record of an outcome with no change (kind 1) to an open
/// batch's buffer: slot sequence `seq`, the numbers `n`, the row `row` (a
/// change's [`Change::rows`]: the key keeps no field path) and `outcome`;
/// bit 6 when `n` is a mark. It allocates nothing beyond `out`.
pub fn put_outcome_record(out: &mut Vec<u8>, seq: u64, n: &Numbers, row: &Steps<'_>, outcome: Outcome) {
    let rest = len64(row.bytes()) + 1 + outcome.len();
    put_head(out, KIND_OUTCOME << 2, seq, n, rest);
    put_outcome(out, row, outcome);
}

/// Appends a remove of nothing (kind 1, outcome 2) taken under `lock`, as
/// [`put_outcome_record`] does, with more-flags bit 2 and field 13 after
/// the outcome (spec/SURFACE.md 5.16 pick 2).
pub fn put_outcome_record_locked(out: &mut Vec<u8>, seq: u64, n: &Numbers, row: &Steps<'_>, lock: Lock<'_>) {
    let more = More { lock: Some(lock), ..More::NONE };
    let rest = len64(row.bytes()) + 1 + Outcome::Nothing.len() + more.len();
    put_head_more(out, KIND_OUTCOME << 2, MORE_LOCK, seq, n, rest);
    put_outcome(out, row, Outcome::Nothing);
    more.put(out);
}

/// Appends a bare mark (kind 2) to an open batch's buffer: slot sequence
/// `seq`, the numbers `n`, whose stream must be a mark's for the record to
/// read, and the output slot `slot`, below 4,096. Bit 6 is set from `n`, so
/// a stream without bit 63 gives bytes the read refuses. It allocates
/// nothing beyond `out`.
pub fn put_mark_record(out: &mut Vec<u8>, seq: u64, n: &Numbers, slot: u16) {
    put_head(out, KIND_MARK << 2, seq, n, 2);
    put_u16(out, slot);
}

impl<'a> Reader<'a> {
    /// More-flags bytes: one, and one more for each byte whose bit 7 is set.
    ///
    /// # Errors
    /// [`Refused::EmptyFlags`] when the last byte is 0, and
    /// [`Refused::PastEnd`] when the bytes end first.
    fn more_flags(&mut self) -> Result<&'a [u8], Refused> {
        let mut r = *self;
        loop {
            let b = r.u8()?;
            if b & HAS_MORE == 0 {
                if b == 0 {
                    return Err(Refused::EmptyFlags);
                }
                break;
            }
        }
        let flags = r.since(*self);
        *self = r;
        Ok(flags)
    }

    /// Checks a record's more flags against what it holds, and reads the
    /// fields they say follow, strictly, from the tail (SHAPES 5.2: a data
    /// change sets only bits 0 to 2, bit 1 only on a whole-row update with
    /// no `at` in a stream not 0 and with no bit 63, a remove of nothing
    /// only bit 2, no other outcome nor a bare mark any). Kinds 5 and 6 are
    /// skipped whole.
    ///
    /// # Errors
    /// [`Refused::BadKind`] for a flag the record's kind never sets, or a
    /// second more-flags byte, which sets a flag past bit 6;
    /// [`Refused::BadTtl`] for an end of 0 (field 12), an end with no
    /// length after it, or a length of 0 or past [`TTL_MOST`] (field 15);
    /// and as [`Reader::varint`], [`Reader::text`] and [`Reader::position`]
    /// for fields 12 and 13.
    fn more_fields(more: &[u8], body: &Body<'_>, tie: bool, tail: &'a [u8]) -> Result<(), Refused> {
        let may = match body {
            Body::Skipped { .. } => return Ok(()),
            Body::Change { .. } => MORE_EXPIRY | MORE_LOCK | if tie { MORE_TIE } else { 0 },
            Body::Outcome { outcome: Outcome::Nothing, .. } => MORE_LOCK,
            Body::Outcome { .. } | Body::Mark { .. } => 0,
        };
        let [flags] = more else { return Err(Refused::BadKind) };
        if flags & !may != 0 {
            return Err(Refused::BadKind);
        }
        let mut r = Reader::new(tail);
        // An end is writer time plus a length of 1 at least: never 0.
        if flags & MORE_EXPIRY != 0 && r.varint()? == 0 {
            return Err(Refused::BadTtl);
        }
        if flags & MORE_LOCK != 0 {
            r.text()?;
            r.position()?;
        }
        // The end's length, last of the fields this reader knows: an end
        // with none is a record of format version 1's form.
        if flags & MORE_EXPIRY != 0 {
            let length = r.varint().map_err(|why| if why == Refused::PastEnd { Refused::BadTtl } else { why })?;
            if length == 0 || length > TTL_MOST {
                return Err(Refused::BadTtl);
            }
        }
        Ok(())
    }

    /// An outcome's field 11: its key, whose field path has no step, then
    /// the outcome.
    ///
    /// # Errors
    /// [`Refused::BadOutcome`] for a field-path step, an outcome other than
    /// 1 to 4, a refusal code of 0, or an outcome 4 whose key has more steps
    /// than the room's one; and as [`Reader::key`].
    pub fn outcome(&mut self) -> Result<(Steps<'a>, Outcome), Refused> {
        let mut r = *self;
        let (row, path) = r.key()?;
        if path.left() != 0 {
            return Err(Refused::BadOutcome);
        }
        let outcome = match r.u8()? {
            OUTCOME_REFUSAL => match r.u8()? {
                0 => return Err(Refused::BadOutcome),
                code => Outcome::Refusal(code),
            },
            OUTCOME_NOTHING => Outcome::Nothing,
            OUTCOME_CALL_TAKEN => Outcome::CallTaken,
            // Its key is a room, one step: a key of more steps names a row.
            OUTCOME_ROOM_NOTHING if row.left() == 1 => Outcome::RoomNothing,
            _ => return Err(Refused::BadOutcome),
        };
        *self = r;
        Ok((row, outcome))
    }

    /// An expiry's field 11 (kind 3): the remove of a whole row, its key
    /// with no field-path step, then its reason. Gives the remove.
    ///
    /// # Errors
    /// [`Refused::BadOutcome`] for a field-path step or a reason other than
    /// 1 to 4, and as [`Reader::change`].
    fn expiry(&mut self, check: Check<'_>) -> Result<Change<'a>, Refused> {
        let mut r = *self;
        let change = r.change_as(Type::Remove, false, check)?;
        if change.path().left() != 0 || Reason::of(r.u8()?).is_none() {
            return Err(Refused::BadOutcome);
        }
        *self = r;
        Ok(change)
    }

    /// A bare mark's field 11: its output slot.
    ///
    /// # Errors
    /// [`Refused::BadSlot`] for a slot of 4,096 or more, and as
    /// [`Reader::u16`].
    pub fn output_slot(&mut self) -> Result<u16, Refused> {
        let mut r = *self;
        let slot = r.u16()?;
        if slot >= SLOTS {
            return Err(Refused::BadSlot);
        }
        *self = r;
        Ok(slot)
    }

    /// Fields 5 to 7.
    fn numbers(&mut self) -> Result<Numbers, Refused> {
        let mut r = *self;
        let n = Numbers { stream: r.u64()?, number: r.varint()?, floor: r.varint()? };
        *self = r;
        Ok(n)
    }

    /// One record, read strictly, in place.
    ///
    /// # Errors
    /// [`Refused::MustUnderstand`] for change type 3, in a record of any
    /// kind (SHAPES 11.11 rule 3 names no kind), and for record kinds 4
    /// and 7; [`Refused::BadKind`] for an outcome or a bare mark with a
    /// change type or `at`, a bare mark with bit 6 clear, an expiry
    /// whose kind byte is not a remove's alone, and a more flag the
    /// record's kind never sets; fields 12 and 13 as their reads refuse;
    /// [`Refused::BadMark`] for a bit 6 that does not match the stream's
    /// bit 63; [`Refused::EmptyFlags`], [`Refused::BadSlot`] and
    /// [`Refused::BadOutcome`] as above; [`Refused::PastEnd`] for a field
    /// that runs past the record's length or bytes that end before it; and
    /// as [`Reader::change`] for the change. A refused read leaves the
    /// reader where it was. `keys` is the room the change's value keeps a
    /// wide object's keys in ([`Keys`]).
    #[inline]
    pub fn record(&mut self, keys: &mut Keys) -> Result<Record<'a>, Refused> {
        self.record_as(Check::Strict(keys))
    }

    /// One record of a log's batch, read strictly as [`Reader::record`]
    /// reads one, but a system record (kind 4) is taken: read strictly by
    /// [`Reader::system_record`] and given as [`Body::Skipped`], so rows,
    /// `flow` and clients see none, and a group's apply reads it again
    /// from [`Record::bytes`] (spec/HEAL.md 2.3, "Wired in Node and `io`").
    /// A client's records are read by [`Reader::record`], which refuses it.
    ///
    /// # Errors
    /// As [`Reader::record`], and as [`Reader::system_record`] for a system
    /// record.
    pub fn logged_record(&mut self, keys: &mut Keys) -> Result<Record<'a>, Refused> {
        match self.record(keys) {
            Err(Refused::MustUnderstand) => self.system_as_record(),
            r => r,
        }
    }

    /// One record, its change's value read as `check` says: strictly, or by
    /// its structure for bytes read strictly before (a batch's walk). Every
    /// other field is read as [`Reader::record`] reads it.
    pub(crate) fn record_as(&mut self, check: Check<'_>) -> Result<Record<'a>, Refused> {
        let mut outer = *self;
        let len = outer.varint()?;
        let mut r = Reader::new(outer.take(len)?);
        let kind = r.u8()?;
        let ty = Type::from_code(kind)?;
        let code = record_kind(kind);
        match code {
            KIND_CHANGE | 5 | 6 => {}
            KIND_OUTCOME | KIND_MARK => {
                if kind & (TYPE_BITS | HAS_AT) != 0 || (code == KIND_MARK && kind & HAS_MARK == 0) {
                    return Err(Refused::BadKind);
                }
            }
            // An expiry has one kind byte: a remove, nothing else set.
            KIND_EXPIRY => {
                if kind != Type::Remove.code() | (KIND_EXPIRY << 2) {
                    return Err(Refused::BadKind);
                }
            }
            _ => return Err(Refused::MustUnderstand),
        }
        let more = if kind & HAS_MORE != 0 { r.more_flags()? } else { &[] };
        let seq = r.varint()?;
        let mut tie = false;
        let body = if code <= KIND_EXPIRY {
            let numbers = r.numbers()?;
            if numbers.is_mark() != (kind & HAS_MARK != 0) {
                return Err(Refused::BadMark);
            }
            match code {
                KIND_CHANGE => {
                    let change = r.change_as(ty, kind & HAS_AT != 0, check)?;
                    if more.first().is_some_and(|f| f & MORE_TIE != 0) {
                        tie = ties(kind, &numbers, change.path().left());
                    }
                    Body::Change { numbers, change }
                }
                KIND_OUTCOME => {
                    let (row, outcome) = r.outcome()?;
                    Body::Outcome { numbers, row, outcome }
                }
                KIND_MARK => Body::Mark { numbers, slot: r.output_slot()? },
                _ => Body::Change { numbers, change: r.expiry(check)? },
            }
        } else {
            Body::Skipped { kind: code }
        };
        let tail = r.rest();
        if !more.is_empty() {
            Reader::more_fields(more, &body, tie, tail)?;
        }
        let bytes = outer.since(*self);
        *self = outer;
        Ok(Record { seq, more, body, tail, bytes })
    }

    /// A system record, read strictly by [`Reader::system_record`], as a
    /// record to skip; [`Refused::MustUnderstand`] for any other kind. The
    /// reader does not move on a refusal.
    pub(crate) fn system_as_record(&mut self) -> Result<Record<'a>, Refused> {
        let mut outer = *self;
        let len = outer.varint()?;
        let whole = outer.take(len)?;
        if whole.first() != Some(&crate::system::KIND_BYTE) {
            return Err(Refused::MustUnderstand);
        }
        let mut r = *self;
        r.system_record()?;
        let bytes = r.since(*self);
        *self = r;
        let tail = whole.get(2..).unwrap_or(&[]);
        Ok(Record { seq: 0, more: &[], body: Body::Skipped { kind: KIND_SYSTEM }, tail, bytes })
    }
}
