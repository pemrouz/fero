//! Slice 2's Raft verbs (SHAPES 7.4; spec/HEAL.md 3.3): `SNAPSHOT`,
//! `QUIET`, `REPAIR`, `REPAIRED`, `TRANSFER` and `LEAVE`; and the two new
//! flag bits on slice 1's verbs, `APPENDED`'s bit 5 (the sender's main
//! thread is not healthy) and `TIMEOUT-NOW`'s bit 0 (a hand-back's).
//!
//! Slice 1 sends none of these, so they live apart from [`crate::raft`],
//! whose [`Raft`] the kernel matches in full: a verb added there would
//! break that match. The step that wires slice 2's Raft into the kernel
//! moves them in. The frame's walk ([`crate::frame::flags_named`]) takes
//! `QUIET`, which Node sends (spec/HEAL.md 2.9), and still refuses the
//! others and the bits, so this module reads one message's verb, flags and
//! body, as [`crate::raft::read`] does.
//!
//! **The head.** Each new verb starts with SHAPES 7.4's common fields in
//! slice 2's order: the group (18 bytes), the group's incarnation
//! (`varint`), the sender's and the receiver's peer ids and the term (a
//! `u64` each): [`Head`]. Slice 1's five verbs do not carry the
//! incarnation yet, since it would move their bytes; so the two new bits
//! ride slice 1's head ([`crate::raft::Head`]), as today.
//!
//! **One legal form.** Flags are zero but on `SNAPSHOT`: bit 0 the first
//! chunk, with the head before it; bit 1 the last; bit 2, alone, the
//! receiver's refusal of a third snapshot, with no head and no chunk
//! ([`Refused::BadFlags`] for any other bit, or for bit 2 with another). A
//! chunk is at most 64 KiB ([`Refused::TooBig`]). A snapshot's voters, and
//! its learners, rise strictly, and no peer is in both
//! ([`Refused::BadList`]). `QUIET`'s kind is 1 to 3 and `LEAVE`'s 1 or 2
//! ([`Refused::BadCode`]). A `REPAIRED`'s batch is at least an empty
//! batch's 55 bytes by its own length ([`Refused::BadLength`]), and the
//! body ends with it; its checksum is the receiver's to check, as an
//! `APPEND`'s is. Every term and index is at most the bound the caller
//! gives ([`Refused::RaftTooBig`], `links.7`), as in [`crate::raft`]. The
//! whole body is read ([`Refused::Trailing`]).
//!
//! **What the reader leaves to the receiver.** The chunks' order (the
//! first at place 0, each where the last ended, the last ending at the
//! head's size) is not checked here: SHAPES 7.4 says what the receiver
//! does with chunks out of order (it unlinks its part file and sends
//! nothing), which is not what a frame that does not decode gets (the link
//! ends). So a chunk's place and length are read as they come.

use alloc::vec::Vec;

use crate::batch::EMPTY;
use crate::frame::{
    begin_message, end_message, APPENDED, LEAVE, QUIET, REPAIR, REPAIRED, SNAPSHOT, TIMEOUT_NOW, TRANSFER,
};
use crate::num::{len64, put_u16, put_u64, put_varint};
use crate::raft::{self, Raft};
use crate::tape::Group;
use crate::text::put_bytes;
use crate::{Reader, Refused};

/// `SNAPSHOT`'s flag bit 0: the first chunk, with the head before it.
pub const FIRST: u8 = 1;
/// `SNAPSHOT`'s flag bit 1: the last chunk.
pub const LAST: u8 = 1 << 1;
/// `SNAPSHOT`'s flag bit 2, alone: a third snapshot at a time refused
/// (`healing-self.18`).
pub const THIRD: u8 = 1 << 2;
/// `APPENDED`'s flag bit 5: the sender's main thread is not healthy
/// (`watchdog.3`), on any answer.
pub const UNHEALTHY: u8 = 1 << 5;
/// `TIMEOUT-NOW`'s flag bit 0: a hand-back's (`handback.3`).
pub const HAND_BACK: u8 = 1;
/// The most bytes one `SNAPSHOT` chunk carries: 64 KiB.
pub const CHUNK_MOST: u64 = 1 << 16;

/// `QUIET`'s kinds.
pub mod quiet {
    /// "Quiet at i" (`quiet-groups.3`).
    pub const AT: u8 = 1;
    /// A follower's ask to wake the group (`quiet-groups.4`).
    pub const WAKE: u8 = 2;
    /// The log's end on the sender, for a link that came back
    /// (`quiet-groups.7`).
    pub const END: u8 = 3;
}

/// `LEAVE`'s kinds.
pub mod leave {
    /// The ask: "may I go?" (`clean-stop.2`).
    pub const ASK: u8 = 1;
    /// The yes, with the index the leaver must not pass.
    pub const YES: u8 = 2;
}

/// The common fields of slice 2's Raft verbs, in their bytes' order.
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

/// A list of peer ids that rises strictly, read in place: a `varint` count
/// then a `u64` each (SHAPES 9 field 5, 8's group record).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Peers<'a> {
    count: u64,
    bytes: &'a [u8],
}

impl<'a> Peers<'a> {
    /// How many peers it holds.
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.count
    }

    /// Its peers, in order.
    #[must_use]
    pub const fn iter(&self) -> PeerIter<'a> {
        PeerIter(Reader::new(self.bytes))
    }

    /// Whether it holds `peer`.
    #[must_use]
    pub fn holds(&self, peer: u64) -> bool {
        self.iter().any(|p| p == peer)
    }
}

/// The peers of a [`Peers`], in order.
#[derive(Clone, Copy, Debug)]
pub struct PeerIter<'a>(Reader<'a>);

impl Iterator for PeerIter<'_> {
    type Item = u64;

    fn next(&mut self) -> Option<u64> {
        self.0.u64().ok()
    }
}

/// Appends a list of peer ids: its count, then each.
pub fn put_peers(out: &mut Vec<u8>, peers: &[u64]) {
    put_varint(out, len64(peers));
    for &p in peers {
        put_u64(out, p);
    }
}

impl<'a> Reader<'a> {
    /// A list of peer ids that rises strictly.
    ///
    /// # Errors
    /// [`Refused::BadList`] for a peer not above the one before it; as the
    /// readers of a `varint` and a `u64`. The reader does not move then.
    pub fn peers(&mut self) -> Result<Peers<'a>, Refused> {
        let mut r = *self;
        let count = r.varint()?;
        let from = r;
        let mut last = None;
        for _ in 0..count {
            let p = r.u64()?;
            if last.is_some_and(|l| p <= l) {
                return Err(Refused::BadList);
            }
            last = Some(p);
        }
        let bytes = r.since(from);
        *self = r;
        Ok(Peers { count, bytes })
    }

    /// Slice 2's common fields of a Raft verb, the term at most `most`.
    fn heal_head(&mut self, most: u64) -> Result<Head, Refused> {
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

/// A snapshot's head, before its first chunk: the place it stands at and
/// the group's members there (SHAPES 9 fields 4 and 5), and how many bytes
/// its chunks carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotHead<'a> {
    /// The last index the snapshot holds.
    pub index: u64,
    /// Its term.
    pub term: u64,
    /// The voters at that index, rising.
    pub voters: Peers<'a>,
    /// The learners at that index, rising.
    pub learners: Peers<'a>,
    /// The bytes the chunks carry, all told.
    pub size: u64,
}

/// A `SNAPSHOT` message's own part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snapshot<'a> {
    /// One chunk: the head when it is the first, whether it is the last,
    /// its place in what the chunks carry and its bytes.
    Chunk {
        /// Flag bit 0's head.
        first: Option<SnapshotHead<'a>>,
        /// Flag bit 1.
        last: bool,
        /// Where its bytes go.
        place: u64,
        /// Its bytes, at most 64 KiB.
        bytes: &'a [u8],
    },
    /// Flag bit 2: a third snapshot at a time refused.
    Third,
}

/// A `QUIET` message's own part, by kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quiet {
    /// Kind 1: quiet at this index.
    At(u64),
    /// Kind 2: wake the group.
    Wake,
    /// Kind 3: the sender's log ends at this index and term.
    End {
        /// The last index.
        index: u64,
        /// Its term.
        term: u64,
    },
}

/// A `LEAVE` message's own part, by kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    /// Kind 1: may I go?
    Ask,
    /// Kind 2: yes, while your copy holds no entry past this index.
    Yes(u64),
}

/// One of slice 2's Raft verbs, after the common fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb<'a> {
    /// `SNAPSHOT`.
    Snapshot(Snapshot<'a>),
    /// `QUIET`.
    Quiet(Quiet),
    /// `REPAIR`: the bad batch's index and term, from its row's head.
    Repair {
        /// The index.
        index: u64,
        /// The term.
        term: u64,
    },
    /// `REPAIRED`: the index and term the `REPAIR` named, and the batch.
    Repaired {
        /// The index.
        index: u64,
        /// The term.
        term: u64,
        /// The batch, whole, its checksum not read here.
        batch: &'a [u8],
    },
    /// `TRANSFER`: the common fields alone.
    Transfer,
    /// `LEAVE`.
    Leave(Leave),
}

/// One of slice 2's Raft messages: its common fields and its own part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Message<'a> {
    /// The common fields.
    pub head: Head,
    /// The verb and what follows them.
    pub verb: Verb<'a>,
}

/// Whether `verb` is one of the six this module reads.
#[must_use]
pub const fn is_heal(verb: u8) -> bool {
    matches!(verb, SNAPSHOT | QUIET | REPAIR | REPAIRED | TRANSFER | LEAVE)
}

/// The verb's code and flags for `v`.
const fn code_of(v: &Verb<'_>) -> (u8, u8) {
    match v {
        Verb::Snapshot(Snapshot::Third) => (SNAPSHOT, THIRD),
        Verb::Snapshot(Snapshot::Chunk { first, last, .. }) => {
            (SNAPSHOT, if first.is_some() { FIRST } else { 0 } | if *last { LAST } else { 0 })
        }
        Verb::Quiet(_) => (QUIET, 0),
        Verb::Repair { .. } => (REPAIR, 0),
        Verb::Repaired { .. } => (REPAIRED, 0),
        Verb::Transfer => (TRANSFER, 0),
        Verb::Leave(_) => (LEAVE, 0),
    }
}

fn put_head(out: &mut Vec<u8>, h: &Head) {
    out.extend_from_slice(&h.group.resource);
    put_u16(out, h.group.group);
    put_varint(out, h.incarnation);
    put_u64(out, h.from);
    put_u64(out, h.to);
    put_u64(out, h.term);
}

/// Appends one of slice 2's Raft messages, whole: its head, flags and
/// length, then its body. A snapshot head's voters and learners are given
/// as lists, since a writer has them so.
///
/// # Errors
/// As [`end_message`]: a body past a `u32`'s count of bytes.
pub fn put(out: &mut Vec<u8>, m: &Message<'_>) -> Result<(), Refused> {
    let (code, flags) = code_of(&m.verb);
    let at = begin_message(out, code, flags);
    put_head(out, &m.head);
    match m.verb {
        Verb::Snapshot(Snapshot::Third) | Verb::Transfer => {}
        Verb::Snapshot(Snapshot::Chunk { first, place, bytes, .. }) => {
            if let Some(h) = first {
                put_u64(out, h.index);
                put_u64(out, h.term);
                put_varint(out, h.voters.count);
                out.extend_from_slice(h.voters.bytes);
                put_varint(out, h.learners.count);
                out.extend_from_slice(h.learners.bytes);
                put_u64(out, h.size);
            }
            put_u64(out, place);
            put_bytes(out, bytes);
        }
        Verb::Quiet(q) => match q {
            Quiet::At(index) => {
                out.push(quiet::AT);
                put_u64(out, index);
            }
            Quiet::Wake => out.push(quiet::WAKE),
            Quiet::End { index, term } => {
                out.push(quiet::END);
                put_u64(out, index);
                put_u64(out, term);
            }
        },
        Verb::Repair { index, term } => {
            put_u64(out, index);
            put_u64(out, term);
        }
        Verb::Repaired { index, term, batch } => {
            put_u64(out, index);
            put_u64(out, term);
            out.extend_from_slice(batch);
        }
        Verb::Leave(l) => match l {
            Leave::Ask => out.push(leave::ASK),
            Leave::Yes(index) => {
                out.push(leave::YES);
                put_u64(out, index);
            }
        },
    }
    end_message(out, at, 0)
}

/// A snapshot's first chunk as a writer has it: the head's members as
/// lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirstChunk<'a> {
    /// The last index the snapshot holds.
    pub index: u64,
    /// Its term.
    pub term: u64,
    /// The voters at that index, rising.
    pub voters: &'a [u64],
    /// The learners at that index, rising.
    pub learners: &'a [u64],
    /// The bytes the chunks carry, all told.
    pub size: u64,
    /// Whether it is also the last chunk.
    pub last: bool,
    /// Its bytes, at place 0.
    pub bytes: &'a [u8],
}

/// Appends the first chunk of a snapshot, its head written from lists of
/// voters and learners.
///
/// # Errors
/// As [`end_message`].
pub fn put_first_chunk(out: &mut Vec<u8>, head: &Head, c: &FirstChunk<'_>) -> Result<(), Refused> {
    let at = begin_message(out, SNAPSHOT, FIRST | if c.last { LAST } else { 0 });
    put_head(out, head);
    put_u64(out, c.index);
    put_u64(out, c.term);
    put_peers(out, c.voters);
    put_peers(out, c.learners);
    put_u64(out, c.size);
    put_u64(out, 0);
    put_bytes(out, c.bytes);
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

/// The flag bits `verb` names.
const fn named(verb: u8) -> u8 {
    match verb {
        SNAPSHOT => FIRST | LAST | THIRD,
        _ => 0,
    }
}

/// Reads one of slice 2's Raft messages' bodies, its verb and flags as the
/// message's head gave them, every term and index at most `most`
/// ([`crate::raft::MOST`] for a peer's frame).
///
/// # Errors
/// [`Refused::BadVerb`] for a verb that is not one of the six;
/// [`Refused::BadFlags`] for a flag bit the verb does not name, or
/// `SNAPSHOT`'s bit 2 with another; [`Refused::RaftTooBig`] for a term or an
/// index past `most`; [`Refused::BadList`] for a snapshot's members out of
/// order or a peer among both; [`Refused::TooBig`] for a chunk past 64 KiB;
/// [`Refused::BadCode`] for a `QUIET`'s or a `LEAVE`'s kind it does not
/// name; [`Refused::BadLength`] for a `REPAIRED`'s batch shorter than an
/// empty one; [`Refused::Trailing`] for bytes after the last field; and as
/// the readers of each field.
pub fn read(verb: u8, flags: u8, body: &[u8], most: u64) -> Result<Message<'_>, Refused> {
    if !is_heal(verb) {
        return Err(Refused::BadVerb);
    }
    if flags & !named(verb) != 0 || flags & THIRD != 0 && flags != THIRD {
        return Err(Refused::BadFlags);
    }
    let mut r = Reader::new(body);
    let head = r.heal_head(most)?;
    let verb = match verb {
        SNAPSHOT if flags == THIRD => Verb::Snapshot(Snapshot::Third),
        SNAPSHOT => Verb::Snapshot(chunk(&mut r, flags, most)?),
        QUIET => Verb::Quiet(match r.u8()? {
            quiet::AT => Quiet::At(bounded(r.u64()?, most)?),
            quiet::WAKE => Quiet::Wake,
            quiet::END => Quiet::End { index: bounded(r.u64()?, most)?, term: bounded(r.u64()?, most)? },
            _ => return Err(Refused::BadCode),
        }),
        REPAIR => Verb::Repair { index: bounded(r.u64()?, most)?, term: bounded(r.u64()?, most)? },
        REPAIRED => {
            let index = bounded(r.u64()?, most)?;
            let term = bounded(r.u64()?, most)?;
            let len = { r }.u32()?;
            if len < EMPTY {
                return Err(Refused::BadLength);
            }
            Verb::Repaired { index, term, batch: r.take(u64::from(len))? }
        }
        TRANSFER => Verb::Transfer,
        _ => Verb::Leave(match r.u8()? {
            leave::ASK => Leave::Ask,
            leave::YES => Leave::Yes(bounded(r.u64()?, most)?),
            _ => return Err(Refused::BadCode),
        }),
    };
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    Ok(Message { head, verb })
}

/// A `SNAPSHOT`'s chunk, with its head when `flags` has bit 0.
fn chunk<'a>(r: &mut Reader<'a>, flags: u8, most: u64) -> Result<Snapshot<'a>, Refused> {
    let first = if flags & FIRST == 0 {
        None
    } else {
        let index = bounded(r.u64()?, most)?;
        let term = bounded(r.u64()?, most)?;
        let voters = r.peers()?;
        let learners = r.peers()?;
        if voters.iter().any(|p| learners.holds(p)) {
            return Err(Refused::BadList);
        }
        Some(SnapshotHead { index, term, voters, learners, size: r.u64()? })
    };
    let place = r.u64()?;
    let len = { *r }.varint()?;
    if len > CHUNK_MOST {
        return Err(Refused::TooBig);
    }
    let bytes = r.bytes()?;
    Ok(Snapshot::Chunk { first, last: flags & LAST != 0, place, bytes })
}

/// What slice 1's two verbs say in slice 2's new bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Said {
    /// `APPENDED`'s bit 5: the sender's main thread is not healthy.
    pub unhealthy: bool,
    /// `TIMEOUT-NOW`'s bit 0: a hand-back's.
    pub hand_back: bool,
}

/// Appends an `APPENDED` message with bit 5 as `unhealthy` says, its other
/// bytes as [`raft::put_appended`] writes them.
///
/// # Errors
/// As [`raft::put_appended`].
pub fn put_appended(out: &mut Vec<u8>, a: &raft::Appended<'_>, unhealthy: bool) -> Result<(), Refused> {
    let at = out.len();
    raft::put_appended(out, a)?;
    if unhealthy {
        if let Some(f) = out.get_mut(at + 1) {
            *f |= UNHEALTHY;
        }
    }
    Ok(())
}

/// Appends a `TIMEOUT-NOW` message with bit 0 as `hand_back` says.
///
/// # Errors
/// As [`raft::put_timeout_now`].
pub fn put_timeout_now(out: &mut Vec<u8>, h: &raft::Head, hand_back: bool) -> Result<(), Refused> {
    let at = out.len();
    raft::put_timeout_now(out, h)?;
    if hand_back {
        if let Some(f) = out.get_mut(at + 1) {
            *f |= HAND_BACK;
        }
    }
    Ok(())
}

/// Reads one of slice 1's Raft messages as [`raft::read`] does, with
/// slice 2's two new bits read too: `APPENDED`'s bit 5 and `TIMEOUT-NOW`'s
/// bit 0. Bytes without them read exactly as [`raft::read`] reads them,
/// with nothing said.
///
/// # Errors
/// As [`raft::read`].
pub fn read_said(verb: u8, flags: u8, body: &[u8], most: u64) -> Result<(Raft<'_>, Said), Refused> {
    let bit = match verb {
        APPENDED => UNHEALTHY,
        TIMEOUT_NOW => HAND_BACK,
        _ => 0,
    } & flags;
    let read = raft::read(verb, flags & !bit, body, most)?;
    let said = Said { unhealthy: verb == APPENDED && bit != 0, hand_back: verb == TIMEOUT_NOW && bit != 0 };
    Ok((read, said))
}
