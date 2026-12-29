//! The Raft family (SHAPES 7.4): `VOTE`, `VOTED`, `APPEND`, `APPENDED` and
//! `TIMEOUT-NOW`, the five verbs slice 1 sends between members.
//!
//! Every Raft message starts with the same five fields, in this order:
//!
//! | # | Field | Bytes |
//! |---|---|---|
//! | 1 | group | 18: the resource id, then the group number (`u16`) |
//! | 5 | incarnation | `varint`: the group's incarnation as the sender holds it |
//! | 2 | from | `u64`: the sender's peer id |
//! | 3 | to | `u64`: the receiver's peer id |
//! | 4 | term | `u64`: the sender's term |
//!
//! Then, by verb:
//! - `VOTE`: the last log term and the last log index, each a `u64`. Flag
//!   bit 0: a pre-vote; bit 1: sent for a leader transfer.
//! - `VOTED`: nothing more. Flag bit 0: answers a pre-vote; bit 1:
//!   refused.
//! - `APPEND`: the previous log term, the previous log index and the
//!   commit, each a `u64`; a `varint` count of entries; each entry its term
//!   (`u64`) and its type (`u8`: 0 Raft's own empty entry, 1 a batch, 2 a
//!   member change, 3 a joint change); for type 1 its batch exactly as
//!   SHAPES 5.3, whose first field is its length; for type 2 the change's
//!   kind (`u8`, etcd's numbers: 0 add a voter, 1 remove, 3 add a learner)
//!   and the peer id (`u64`) it names; for type 3 a count (`u8`, 2 or 0)
//!   and that many changes as type 2's, each of kind 0. An entry's index is the previous index plus its
//!   place, from 1. Flag bit 0: a heartbeat; bit 3: asks for a read index;
//!   bit 4: a context follows, a `varint` length and its bytes.
//! - `APPENDED`: the index, the hint index and the hint term, each a `u64`.
//!   Flag bit 0: refused; bit 1: answers a heartbeat; bit 3: gives a read
//!   index; bit 4: a context follows, as on `APPEND`; bit 5: the sender's
//!   main thread is not healthy (`watchdog.3`), on any answer.
//! - `TIMEOUT-NOW`: nothing more. Flag bit 0: a hand-back's
//!   (`handback.3`).
//!
//! **One legal form** (spec/SHELL.md 3.2). A heartbeat and a read index
//! are never both, and either carries no entry ([`Refused::BadCount`]); a
//! context goes only with one of them, or with an answer to one, and holds
//! at least one byte, since no context is bit 4 clear; refused goes only
//! on a plain `APPENDED` ([`Refused::BadFlags`] for each). An entry's type
//! is 0, 1 or 2, and a member change's kind 0, 1 or 3, never etcd's update
//! (2) ([`Refused::BadCode`] for each); a type 1 entry's batch is at least
//! an empty batch's 55 bytes by its length ([`Refused::BadLength`]). The
//! incarnation is not judged here: what a receiver does with one above or
//! below its own is its own (spec/HEAL.md 2.15).
//! The batch is not read here: its checksum and its records are the
//! receiver's one read (`batch-checksum.1`). Fields a form does not use,
//! such as a heartbeat's previous term and index, are carried as they
//! come, so what a read gives writes the same bytes again.
//!
//! **The bound** (`links.7`). Every term and index a message carries must be
//! at most the bound its reader is given: a message's term, `VOTE`'s last
//! term and index, `APPEND`'s previous term and index, its commit and each
//! entry's term and index, and `APPENDED`'s index and two hints. A peer's
//! frame is given [`MOST`], 2^62 - 1; past it the message does not decode
//! ([`Refused::RaftTooBig`]). An entry's index past 2^64 is refused so
//! whatever the bound. This crate holds the check and no marker: its caller
//! gives the bound, and the rule's marker sits there, as the frame's cap
//! does (crates/kernel/DESIGN.md 1.1, call 2).
//!
//! Each writer appends one whole message, its length filled last; an
//! `APPEND` is written in three parts ([`begin_append`], [`put_entry`] for
//! each entry, [`end_append`]). The writers write what they are given; the
//! read is the check. The reader is strict and in place: every part it
//! gives back is a slice of the body, and it must take the whole body
//! ([`Refused::Trailing`]).

use alloc::vec::Vec;

use crate::batch::EMPTY;
use crate::frame::{begin_message, end_message, APPEND, APPENDED, TIMEOUT_NOW, VOTE, VOTED};
use crate::num::{ix, len64, put_u16, put_u64, put_varint, Reader};
use crate::rows::{Change, Conf, MemberChange, JOINT, MEMBER};
use crate::tape::Group;
use crate::Refused;

/// The largest term or index a peer's frame may carry: 2^62 - 1
/// (`links.7`, V5-29).
pub const MOST: u64 = (1 << 62) - 1;

/// `VOTE`'s and `VOTED`'s flag bit 0: a pre-vote, or its answer.
pub const PRE: u8 = 1;
/// `VOTE`'s flag bit 1: sent for a leader transfer.
pub const TRANSFER: u8 = 1 << 1;
/// `VOTED`'s flag bit 1: refused.
pub const VOTE_REFUSED: u8 = 1 << 1;
/// `APPEND`'s flag bit 0: a heartbeat.
pub const HEARTBEAT: u8 = 1;
/// `APPENDED`'s flag bit 0: refused.
pub const REFUSED: u8 = 1;
/// `APPENDED`'s flag bit 1: answers a heartbeat.
pub const HEARTBEAT_ANSWER: u8 = 1 << 1;
/// `APPEND`'s and `APPENDED`'s flag bit 3: a read index, asked or given.
pub const READ_INDEX: u8 = 1 << 3;
/// `APPEND`'s and `APPENDED`'s flag bit 4: a context follows.
pub const CONTEXT: u8 = 1 << 4;
/// `APPENDED`'s flag bit 5: the sender's main thread is not healthy
/// (`watchdog.3`), on any answer.
pub const UNHEALTHY: u8 = 1 << 5;
/// `TIMEOUT-NOW`'s flag bit 0: a hand-back's (`handback.3`).
pub const HAND_BACK: u8 = 1;

/// The five fields every Raft message starts with, slice 2's verbs
/// ([`crate::raft_heal`]) too, in their bytes' order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    /// Field 1: which group.
    pub group: Group,
    /// Field 5: the group's incarnation as the sender holds it.
    pub incarnation: u64,
    /// Field 2: the sender's peer id.
    pub from: u64,
    /// Field 3: the receiver's peer id.
    pub to: u64,
    /// Field 4: the sender's term.
    pub term: u64,
}

/// What an `APPEND` is, or what an `APPENDED` answers: by flag bits 0 (or
/// 1) and 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Neither bit: entries, or their answer.
    Entries,
    /// A heartbeat, or its answer.
    Heartbeat,
    /// A read index, asked or given.
    ReadIndex,
}

/// A `VOTE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vote {
    /// The common fields.
    pub head: Head,
    /// The sender's last log term.
    pub last_term: u64,
    /// The sender's last log index.
    pub last_index: u64,
    /// Flag bit 0: a pre-vote.
    pub pre: bool,
    /// Flag bit 1: sent for a leader transfer.
    pub transfer: bool,
}

/// A `VOTED`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Voted {
    /// The common fields.
    pub head: Head,
    /// Flag bit 0: answers a pre-vote.
    pub pre: bool,
    /// Flag bit 1: refused.
    pub refused: bool,
}

/// An `APPEND`'s fields but its entries: what [`begin_append`] writes and
/// [`end_append`] ends, and what a read gives beside the entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppendHead<'a> {
    /// The common fields.
    pub head: Head,
    /// The term of the entry before the first.
    pub prev_term: u64,
    /// The index of the entry before the first.
    pub prev_index: u64,
    /// The leader's commit index.
    pub commit: u64,
    /// Entries, a heartbeat or a read index.
    pub kind: Kind,
    /// Flag bit 4's context, at least one byte when there is one.
    pub context: Option<&'a [u8]>,
}

/// An `APPEND`, read: its fields and its entries, walked by
/// [`Append::entries`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Append<'a> {
    /// Its fields.
    pub fields: AppendHead<'a>,
    /// How many entries.
    count: u64,
    /// The entries' bytes.
    entries: &'a [u8],
}

impl<'a> Append<'a> {
    /// How many entries it carries.
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.count
    }

    /// Its entries, in order. The read checked them all, so this walk meets
    /// no fault.
    #[must_use]
    pub const fn entries(&self) -> Entries<'a> {
        Entries { r: Reader::new(self.entries), index: self.fields.prev_index, left: self.count }
    }
}

/// One entry of an `APPEND`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    /// Its index: the previous index plus its place.
    pub index: u64,
    /// Its term.
    pub term: u64,
    /// What it holds, by its type.
    pub data: Data<'a>,
}

/// What an entry holds, by its type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Data<'a> {
    /// Type 0: Raft's own empty entry.
    Empty,
    /// Type 1: a batch, whole as SHAPES 5.3.
    Batch(&'a [u8]),
    /// Type 2 or 3: a config change, one simple change or a joint one.
    Member(Conf),
}

impl<'a> Data<'a> {
    /// Its batch, for type 1.
    #[must_use]
    pub const fn batch(&self) -> Option<&'a [u8]> {
        match self {
            Data::Batch(b) => Some(b),
            _ => None,
        }
    }
}

/// The entries of an `APPEND` read, in order.
#[derive(Clone, Copy, Debug)]
pub struct Entries<'a> {
    r: Reader<'a>,
    index: u64,
    left: u64,
}

impl<'a> Iterator for Entries<'a> {
    type Item = Entry<'a>;

    fn next(&mut self) -> Option<Entry<'a>> {
        if self.left == 0 {
            return None;
        }
        let (term, data) = entry(&mut self.r).ok()?;
        self.left -= 1;
        self.index = self.index.checked_add(1)?;
        Some(Entry { index: self.index, term, data })
    }
}

/// An `APPENDED`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Appended<'a> {
    /// The common fields.
    pub head: Head,
    /// The index.
    pub index: u64,
    /// The hint index.
    pub hint_index: u64,
    /// The hint term.
    pub hint_term: u64,
    /// Answers entries, a heartbeat or a read index.
    pub kind: Kind,
    /// Flag bit 0: refused; only on an answer to entries.
    pub refused: bool,
    /// Flag bit 4's context, at least one byte when there is one.
    pub context: Option<&'a [u8]>,
    /// Flag bit 5: the sender's main thread is not healthy.
    pub unhealthy: bool,
}

/// A `TIMEOUT-NOW`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeoutNow {
    /// The common fields.
    pub head: Head,
    /// Flag bit 0: a hand-back's.
    pub hand_back: bool,
}

/// A Raft message read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raft<'a> {
    /// `VOTE`.
    Vote(Vote),
    /// `VOTED`.
    Voted(Voted),
    /// `APPEND`.
    Append(Append<'a>),
    /// `APPENDED`.
    Appended(Appended<'a>),
    /// `TIMEOUT-NOW`.
    TimeoutNow(TimeoutNow),
}

impl Raft<'_> {
    /// Its common fields.
    #[must_use]
    pub const fn head(&self) -> &Head {
        match self {
            Raft::Vote(v) => &v.head,
            Raft::Voted(v) => &v.head,
            Raft::Append(a) => &a.fields.head,
            Raft::Appended(a) => &a.head,
            Raft::TimeoutNow(t) => &t.head,
        }
    }
}

/// Whether `verb` is one of the five this module reads.
#[must_use]
pub const fn is_raft(verb: u8) -> bool {
    matches!(verb, VOTE | VOTED | APPEND | APPENDED | TIMEOUT_NOW)
}

/// Appends the five common fields, in their bytes' order.
pub(crate) fn put_head(out: &mut Vec<u8>, h: &Head) {
    out.extend_from_slice(&h.group.resource);
    put_u16(out, h.group.group);
    put_varint(out, h.incarnation);
    put_u64(out, h.from);
    put_u64(out, h.to);
    put_u64(out, h.term);
}

fn put_context(out: &mut Vec<u8>, context: Option<&[u8]>) {
    if let Some(c) = context {
        put_varint(out, len64(c));
        out.extend_from_slice(c);
    }
}

/// Appends a `VOTE` message.
///
/// # Errors
/// None in practice: its body is at most 68 bytes. As [`end_message`].
pub fn put_vote(out: &mut Vec<u8>, v: &Vote) -> Result<(), Refused> {
    let flags = if v.pre { PRE } else { 0 } | if v.transfer { TRANSFER } else { 0 };
    let at = begin_message(out, VOTE, flags);
    put_head(out, &v.head);
    put_u64(out, v.last_term);
    put_u64(out, v.last_index);
    end_message(out, at, 0)
}

/// Appends a `VOTED` message.
///
/// # Errors
/// None in practice: its body is at most 52 bytes. As [`end_message`].
pub fn put_voted(out: &mut Vec<u8>, v: &Voted) -> Result<(), Refused> {
    let flags = if v.pre { PRE } else { 0 } | if v.refused { VOTE_REFUSED } else { 0 };
    let at = begin_message(out, VOTED, flags);
    put_head(out, &v.head);
    end_message(out, at, 0)
}

/// Appends a `TIMEOUT-NOW` message.
///
/// # Errors
/// None in practice: its body is at most 52 bytes. As [`end_message`].
pub fn put_timeout_now(out: &mut Vec<u8>, t: &TimeoutNow) -> Result<(), Refused> {
    let at = begin_message(out, TIMEOUT_NOW, if t.hand_back { HAND_BACK } else { 0 });
    put_head(out, &t.head);
    end_message(out, at, 0)
}

/// Appends an `APPENDED` message.
///
/// # Errors
/// As [`end_message`]: a body past a `u32`'s count of bytes.
pub fn put_appended(out: &mut Vec<u8>, a: &Appended<'_>) -> Result<(), Refused> {
    let flags = match a.kind {
        Kind::Entries => 0,
        Kind::Heartbeat => HEARTBEAT_ANSWER,
        Kind::ReadIndex => READ_INDEX,
    } | if a.refused { REFUSED } else { 0 }
        | if a.context.is_some() { CONTEXT } else { 0 }
        | if a.unhealthy { UNHEALTHY } else { 0 };
    let at = begin_message(out, APPENDED, flags);
    put_head(out, &a.head);
    put_u64(out, a.index);
    put_u64(out, a.hint_index);
    put_u64(out, a.hint_term);
    put_context(out, a.context);
    end_message(out, at, 0)
}

/// Begins an `APPEND` message of `count` entries: its head, its fields and
/// the count. Each entry follows by [`put_entry`], then [`end_append`].
/// Gives the place it starts.
pub fn begin_append(out: &mut Vec<u8>, a: &AppendHead<'_>, count: u64) -> u64 {
    let flags = match a.kind {
        Kind::Entries => 0,
        Kind::Heartbeat => HEARTBEAT,
        Kind::ReadIndex => READ_INDEX,
    } | if a.context.is_some() { CONTEXT } else { 0 };
    let at = begin_message(out, APPEND, flags);
    put_head(out, &a.head);
    put_u64(out, a.prev_term);
    put_u64(out, a.prev_index);
    put_u64(out, a.commit);
    put_varint(out, count);
    at
}

/// Appends one entry of an `APPEND`: its term, then its type and what it
/// holds: nothing for type 0, the batch's bytes whole for type 1, the
/// change's bytes for types 2 and 3 ([`Conf::bytes`]).
pub fn put_entry(out: &mut Vec<u8>, term: u64, data: Data<'_>) {
    put_u64(out, term);
    match data {
        Data::Empty => out.push(0),
        Data::Batch(b) => {
            out.push(1);
            out.extend_from_slice(b);
        }
        Data::Member(c) => {
            out.push(c.ty());
            let (bytes, n) = c.bytes();
            out.extend_from_slice(&bytes[..ix(n)]);
        }
    }
}

/// Ends the `APPEND` begun at `at` by [`begin_append`] with `a`: its
/// context, then its length.
///
/// # Errors
/// As [`end_message`].
pub fn end_append(out: &mut Vec<u8>, at: u64, a: &AppendHead<'_>) -> Result<(), Refused> {
    put_context(out, a.context);
    end_message(out, at, 0)
}

/// A term or an index, at most `most`.
const fn bounded(v: u64, most: u64) -> Result<u64, Refused> {
    if v > most {
        Err(Refused::RaftTooBig)
    } else {
        Ok(v)
    }
}

impl Reader<'_> {
    /// The five common fields, the term at most `most`. Inlined, as it is
    /// read on every Raft message (SHAPES 7.4).
    #[inline]
    pub(crate) fn raft_head(&mut self, most: u64) -> Result<Head, Refused> {
        let mut r = *self;
        let resource = r.take16()?;
        let group = r.u16()?;
        let incarnation = r.varint()?;
        let from = r.u64()?;
        let to = r.u64()?;
        let term = bounded(r.u64()?, most)?;
        *self = r;
        Ok(Head { group: Group { resource, group }, incarnation, from, to, term })
    }
}

/// One entry's term and what it holds, by structure: its term, its type,
/// for type 1 the batch by its own length, for types 2 and 3 the change.
/// The terms' bound is the caller's.
fn entry<'a>(r: &mut Reader<'a>) -> Result<(u64, Data<'a>), Refused> {
    let mut w = *r;
    let term = w.u64()?;
    let data = match w.u8()? {
        0 => Data::Empty,
        1 => {
            let len = { w }.u32()?;
            if len < EMPTY {
                return Err(Refused::BadLength);
            }
            Data::Batch(w.take(u64::from(len))?)
        }
        MEMBER => {
            let change = Change::of(w.u8()?).ok_or(Refused::BadCode)?;
            Data::Member(Conf::Simple(MemberChange { change, peer: w.u64()? }))
        }
        JOINT => Data::Member(match w.u8()? {
            0 => Conf::Leave,
            2 => {
                let mut two = [0; 2];
                for p in &mut two {
                    if w.u8()? != Change::Voter.code() {
                        return Err(Refused::BadCode);
                    }
                    *p = w.u64()?;
                }
                Conf::Enter(two)
            }
            _ => return Err(Refused::BadCode),
        }),
        _ => return Err(Refused::BadCode),
    };
    *r = w;
    Ok((term, data))
}

/// A context, when `flags` has bit 4: a length and at least one byte.
fn context<'a>(r: &mut Reader<'a>, flags: u8) -> Result<Option<&'a [u8]>, Refused> {
    if flags & CONTEXT == 0 {
        return Ok(None);
    }
    let len = r.varint()?;
    if len == 0 {
        return Err(Refused::BadFlags);
    }
    Ok(Some(r.take(len)?))
}

/// The flag bits `verb` names, for a Raft verb read here.
const fn named(verb: u8) -> u8 {
    match verb {
        VOTE | VOTED => 0b11,
        APPEND => HEARTBEAT | READ_INDEX | CONTEXT,
        APPENDED => REFUSED | HEARTBEAT_ANSWER | READ_INDEX | CONTEXT | UNHEALTHY,
        TIMEOUT_NOW => HAND_BACK,
        _ => 0,
    }
}

/// Reads one Raft message's body, its verb and flags as the frame's walk
/// gave them, every term and index at most `most` ([`MOST`] for a peer's
/// frame).
///
/// # Errors
/// [`Refused::BadVerb`] for a verb that is not one of the five;
/// [`Refused::BadFlags`] for a flag bit the verb does not name, or flags
/// that do not fit together, or a context of no byte;
/// [`Refused::RaftTooBig`] for a term or an index past `most`, or an
/// entry's index past 2^64; [`Refused::BadCount`] for a heartbeat or a read
/// index with an entry; [`Refused::BadCode`] for an entry's type other than
/// 0, 1 or 2, or a change's kind other than 0, 1 or 3;
/// [`Refused::BadLength`] for a batch shorter than an empty one;
/// [`Refused::Trailing`] for bytes after the last field; and as the readers
/// of each field.
pub fn read(verb: u8, flags: u8, body: &[u8], most: u64) -> Result<Raft<'_>, Refused> {
    read_within(verb, flags, body, most, u64::MAX)
}

/// As [`read`], each batch an `APPEND` carries at most `batch` bytes by its
/// length (`links.4`'s batch half, given by [`crate::parts::Limits`]),
/// checked in the read's one walk of the entries.
///
/// # Errors
/// As [`read`]; then [`Refused::TooBig`] for a batch past `batch` in a
/// message that reads whole.
#[inline]
pub(crate) fn read_within(verb: u8, flags: u8, body: &[u8], most: u64, batch: u64) -> Result<Raft<'_>, Refused> {
    if !is_raft(verb) {
        return Err(Refused::BadVerb);
    }
    if flags & !named(verb) != 0 {
        return Err(Refused::BadFlags);
    }
    let mut r = Reader::new(body);
    let head = r.raft_head(most)?;
    // Each form is made where it is given back, after its last field and
    // the check that no byte is left: a message is read on every Raft
    // verb a peer sends (SHAPES 7.4).
    match verb {
        VOTE => {
            let last_term = bounded(r.u64()?, most)?;
            let last_index = bounded(r.u64()?, most)?;
            whole(&r)?;
            Ok(Raft::Vote(Vote { head, last_term, last_index, pre: flags & PRE != 0, transfer: flags & TRANSFER != 0 }))
        }
        VOTED => {
            whole(&r)?;
            Ok(Raft::Voted(Voted { head, pre: flags & PRE != 0, refused: flags & VOTE_REFUSED != 0 }))
        }
        APPEND => append(&mut r, head, flags, most, batch),
        APPENDED => appended(&mut r, head, flags, most),
        _ => {
            whole(&r)?;
            Ok(Raft::TimeoutNow(TimeoutNow { head, hand_back: flags & HAND_BACK != 0 }))
        }
    }
}

/// No byte left after a message's last field.
const fn whole(r: &Reader<'_>) -> Result<(), Refused> {
    if r.is_done() {
        Ok(())
    } else {
        Err(Refused::Trailing)
    }
}

/// An `APPEND`'s fields after the common five. Always inlined, so
/// [`read_within`] makes the form where it gives it back, with no copy.
#[inline(always)]
fn append<'a>(r: &mut Reader<'a>, head: Head, flags: u8, most: u64, batch: u64) -> Result<Raft<'a>, Refused> {
    let kind = match (flags & HEARTBEAT != 0, flags & READ_INDEX != 0) {
        (false, false) => Kind::Entries,
        (true, false) => Kind::Heartbeat,
        (false, true) => Kind::ReadIndex,
        (true, true) => return Err(Refused::BadFlags),
    };
    if kind == Kind::Entries && flags & CONTEXT != 0 {
        return Err(Refused::BadFlags);
    }
    let prev_term = bounded(r.u64()?, most)?;
    let prev_index = bounded(r.u64()?, most)?;
    let commit = bounded(r.u64()?, most)?;
    let count = r.varint()?;
    if kind != Kind::Entries && count != 0 {
        return Err(Refused::BadCount);
    }
    prev_index.checked_add(count).filter(|&last| last <= most).ok_or(Refused::RaftTooBig)?;
    let from = *r;
    let mut big = false;
    for _ in 0..count {
        let (term, data) = entry(r)?;
        bounded(term, most)?;
        big |= data.batch().is_some_and(|b| len64(b) > batch);
    }
    let entries = r.since(from);
    let context = context(r, flags)?;
    whole(r)?;
    if big {
        return Err(Refused::TooBig);
    }
    let fields = AppendHead { head, prev_term, prev_index, commit, kind, context };
    Ok(Raft::Append(Append { fields, count, entries }))
}

/// An `APPENDED`'s fields after the common five. Always inlined, as
/// [`append`] is.
#[inline(always)]
fn appended<'a>(r: &mut Reader<'a>, head: Head, flags: u8, most: u64) -> Result<Raft<'a>, Refused> {
    let kind = match (flags & HEARTBEAT_ANSWER != 0, flags & READ_INDEX != 0) {
        (false, false) => Kind::Entries,
        (true, false) => Kind::Heartbeat,
        (false, true) => Kind::ReadIndex,
        (true, true) => return Err(Refused::BadFlags),
    };
    let refused = flags & REFUSED != 0;
    if kind == Kind::Entries && flags & CONTEXT != 0 || refused && kind != Kind::Entries {
        return Err(Refused::BadFlags);
    }
    let index = bounded(r.u64()?, most)?;
    let hint_index = bounded(r.u64()?, most)?;
    let hint_term = bounded(r.u64()?, most)?;
    let context = context(r, flags)?;
    whole(r)?;
    Ok(Raft::Appended(Appended {
        head,
        index,
        hint_index,
        hint_term,
        kind,
        refused,
        context,
        unhealthy: flags & UNHEALTHY != 0,
    }))
}

/// Where each batch an `APPEND`'s body carries starts and ends, as offsets
/// into the body, in order: the bytes a frame's checksum leaves out, found
/// by a loose walk of the fields. Where the walk cannot go on (the bytes
/// end, or a batch's length is below 4 or runs past the body), it stops,
/// and the frame's checksum covers the rest (spec/SHELL.md 3.2).
pub(crate) fn batches(body: &[u8], mut on: impl FnMut(u64, u64)) {
    let _ = loose(body, &mut on);
}

/// The loose walk of [`batches`]: past the fields and each entry's head,
/// then past each batch by its length.
fn loose(body: &[u8], on: &mut impl FnMut(u64, u64)) -> Result<(), Refused> {
    let mut r = Reader::new(body);
    past_fields(&mut r)?;
    for _ in 0..r.varint()? {
        if past_entry_head(&mut r)? == 1 {
            let len = { r }.u32()?;
            if len < 4 {
                return Err(Refused::BadLength);
            }
            let start = len64(body) - r.left();
            r.take(u64::from(len))?;
            on(start, len64(body) - r.left());
        }
    }
    Ok(())
}

/// Past an `APPEND`'s fields before its entries' count (SHAPES 7.4),
/// reading none of them: the group's 18 bytes, the incarnation, from, to
/// and term 8 each, then the previous term, the previous index and the
/// commit, 8 each. The loose walk's, here and in the tape's pointer form.
#[inline]
pub(crate) fn past_fields(r: &mut Reader<'_>) -> Result<(), Refused> {
    r.take(18)?;
    r.varint()?;
    r.take(48).map(drop)
}

/// Past one entry's term and type, and a config change's bytes (SHAPES
/// 7.4: a member change's 9, a joint one's count and 9 for each), as
/// [`past_fields`] walks; gives its type. A batch, type 1, is the caller's
/// to step past or put in.
#[inline]
pub(crate) fn past_entry_head(r: &mut Reader<'_>) -> Result<u8, Refused> {
    r.take(8)?;
    let ty = r.u8()?;
    if ty == MEMBER {
        r.take(9)?;
    } else if ty == JOINT {
        let n = r.u8()?;
        r.take(9 * u64::from(n))?;
    }
    Ok(ty)
}
