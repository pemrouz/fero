//! What a step of the links gives back (client DESIGN 2.10): frames for
//! remote links, batches and ends for the local link, a call to walk a
//! picture, and links to close, in buffers the caller owns.
//!
//! [`crate::Links::step`] and [`crate::Links::seal`] clear the [`Effects`]
//! they are given and keep their capacity, so in steady state the buffers
//! stop growing. Node reads them after each call.
//!
//! **A frame** is flow's messages for one link, as pieces in order: bytes
//! of flow's own ([`Piece::Own`], a span of [`Effects::bytes`]), and the
//! records of a batch as they sit in the ring ([`Piece::Shared`]), which
//! every subscriber of the batch's group shares and nothing copies. Node
//! puts flow's messages after its own in one frame: [`Effects::put_frame`]
//! appends the own bytes and leaves a gap for each shared part, with a
//! [`Splice`] that names it, and `wire::frame::seal` fills the header with
//! Node's protocol version and the combined checksum. The bytes sent are
//! the buffer with each shared part in its gap. [`Effects::whole_frame`]
//! makes the whole frame with the parts copied in, for a test or a caller
//! that does not splice.

use alloc::rc::Rc;
use alloc::vec::Vec;

use wire::frame::{begin, seal, Splice};
use wire::num::{ix64, len64};
use wire::{Refused, Version};

use crate::part::Run;
use crate::{GroupNo, LinkId, RingAt};

/// Where some items sit in one of [`Effects`]' lists, or some bytes in
/// [`Effects::bytes`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub at: u64,
    pub len: u64,
}

/// A batch's records, as the ring holds them, or one partition's records
/// of it, copied once: the shared part of every `DELTA` run of that batch,
/// or of that batch and partition (`subscribe.32`); or all of a `DELTA`
/// after its sub number, made once a seal for the subscriptions at one
/// place (client DESIGN 2.10, "One `DELTA` for a place"). It keeps the
/// bytes alive while a queue or a frame still holds them, after the ring
/// has dropped the batch.
#[derive(Clone, Debug)]
pub struct Records(pub(crate) Of);

/// What a [`Records`] holds.
#[derive(Clone, Debug)]
pub(crate) enum Of {
    Run(Run),
    Rest(Rc<Rest>),
}

/// All of a `DELTA` after its sub number, with its CRC, combined from its
/// records' own.
#[derive(Debug)]
pub(crate) struct Rest {
    pub(crate) bytes: Vec<u8>,
    pub(crate) crc: u32,
}

impl Records {
    /// The bytes: SHAPES 5.3 field 9 as the log holds them, or a
    /// partition's records of it, each whole, in order; or the rest of a
    /// `DELTA`.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        match &self.0 {
            Of::Run(r) => r.records(),
            Of::Rest(r) => &r.bytes,
        }
    }

    /// Their CRC, worked out once for the batch, or for the batch and
    /// partition, or for the place, whoever shares it.
    #[must_use]
    pub fn crc(&self) -> u32 {
        match &self.0 {
            Of::Run(r) => r.crc_made().0,
            Of::Rest(r) => r.crc,
        }
    }
}

/// One piece of a frame's messages.
#[derive(Clone, Debug)]
pub enum Piece {
    /// Bytes of flow's own, in [`Effects::bytes`].
    Own(Span),
    /// A batch's records, shared.
    Shared(Records),
}

/// One effect, in the order the call made them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Flow's messages for a remote link this round: the pieces in
    /// [`Effects::pieces`]. One a link a round, from [`crate::Links::seal`].
    Frame { link: LinkId, pieces: Span },
    /// Log mode, the local link: a whole batch for a subscription, in
    /// offset order. Node copies it out at once with
    /// [`crate::Links::batch`], since the ring may drop it later.
    Batch { link: LinkId, sub: u64, at: RingAt },
    /// The local link: a subscription ended, with its code (an `END`'s, SHAPES
    /// 7.6) and, with `expired`, the earliest place still kept, in
    /// [`Effects::earliest`].
    Ended { link: LinkId, sub: u64, code: u8, earliest: Option<Span> },
    /// A picture is needed: Node walks the group's rows into
    /// [`crate::Links::picture`] in this same step.
    NeedPicture { link: LinkId, sub: u64, group: GroupNo },
    /// A log reader is below the ring: Node gives [`crate::Input::LogFrom`]
    /// at once, then feeds the group's committed entries below log index
    /// `to` that `ask` names as [`crate::Input::Past`]. A second one for
    /// the same reader and ask moves the feed's end.
    NeedLog { link: LinkId, sub: u64, group: GroupNo, to: u64, ask: Ask },
    /// The local link: the batch the last [`crate::Input::Past`] fed goes up
    /// whole to the reader; Node copies the bytes it fed into a kind 1
    /// item.
    Past { link: LinkId, sub: u64 },
    /// Close this link (`backpressure`), after the frame given before it.
    Close { link: LinkId },
    /// Node gave what flow cannot take; it never happens. After an
    /// `Applied`, a batch that did not read (the kernel read the same
    /// bytes) or an index past the next: every subscription of the group
    /// ended `retry`, and the group serves no more. After a `LogFrom` or a
    /// `Past`, its slots and sequences or its entry did not read: that
    /// reader alone ended `retry`.
    Fault { group: GroupNo, why: Cause },
}

/// Which entries below a [`Effect::NeedLog`]'s `to` it asks for
/// (spec/LOG.md pick 5). `LogFrom`'s first index is the first fed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Each one from this index, or from the log's first kept index if
    /// that is past it: 0 the feed as built; `to - 1` the entry at an
    /// index.
    From(u64),
    /// The top part: the entries just below `to`, at most
    /// [`crate::PAST_CAP`] bytes of batches and at least one.
    Top,
}

/// Why flow gave [`Effect::Fault`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// Bytes flow could not read, and why.
    Bytes(Refused),
    /// `Applied` skipped an index: Node feeds every committed index, in
    /// order, so the ring would have a hole flow cannot see into. The last
    /// index applied, and the one given.
    Skipped { last: u64, applied: u64 },
}

/// What one call gave back. The caller owns the buffers and reads them
/// after each call; the next call clears them.
#[derive(Debug, Default)]
pub struct Effects {
    /// The effects, in order.
    pub list: Vec<Effect>,
    /// The frames' pieces, each frame's a span of them.
    pub pieces: Vec<Piece>,
    /// The bytes [`Piece::Own`] names.
    pub bytes: Vec<u8>,
    /// The places [`Effect::Ended`] names: each slot and its position.
    pub earliest: Vec<(u16, Version)>,
}

impl Effects {
    /// Empty buffers.
    #[must_use]
    pub fn new() -> Effects {
        Effects::default()
    }

    /// Empties every buffer and keeps its capacity.
    pub fn clear(&mut self) {
        self.list.clear();
        self.pieces.clear();
        self.bytes.clear();
        self.earliest.clear();
    }

    /// The pieces a frame names.
    #[must_use]
    pub fn frame(&self, pieces: Span) -> &[Piece] {
        slice(&self.pieces, pieces.at, pieces.len)
    }

    /// The bytes of one piece of flow's own.
    #[must_use]
    pub fn own(&self, s: Span) -> &[u8] {
        slice(&self.bytes, s.at, s.len)
    }

    /// The places an `Ended` names.
    #[must_use]
    pub fn places(&self, s: Span) -> &[(u16, Version)] {
        slice(&self.earliest, s.at, s.len)
    }

    /// Appends a frame's messages to `out`, a frame Node began with
    /// `wire::frame::begin` and may have put messages of its own in: the own
    /// bytes, and for each shared part a gap, named in `splices` by its place
    /// in `out`, its length and its CRC. Node then seals `out` with
    /// `wire::frame::seal` and these splices, and sends it with each shared
    /// part in its gap.
    pub fn put_frame(&self, pieces: Span, out: &mut Vec<u8>, splices: &mut Vec<Splice>) {
        for p in self.frame(pieces) {
            match p {
                Piece::Own(s) => out.extend_from_slice(self.own(*s)),
                Piece::Shared(r) => {
                    let len = u32::try_from(r.bytes().len()).unwrap_or(u32::MAX);
                    splices.push(Splice { at: len64(out), len, crc: r.crc() });
                }
            }
        }
    }

    /// The whole frame for `pieces`, with no message of Node's: the header
    /// at protocol version `version`, then the messages with each shared
    /// part copied in, as they go on the wire.
    ///
    /// # Errors
    /// As `wire::frame::seal`.
    pub fn whole_frame(&self, pieces: Span, version: u8, out: &mut Vec<u8>) -> Result<(), Refused> {
        begin(out);
        for p in self.frame(pieces) {
            match p {
                Piece::Own(s) => out.extend_from_slice(self.own(*s)),
                Piece::Shared(r) => out.extend_from_slice(r.bytes()),
            }
        }
        seal(out, version, &[])
    }

    /// The bytes of flow's messages in a frame, with the shared parts in
    /// place: the frame's body, less Node's messages.
    pub fn messages(&self, pieces: Span, out: &mut Vec<u8>) {
        for p in self.frame(pieces) {
            match p {
                Piece::Own(s) => out.extend_from_slice(self.own(*s)),
                Piece::Shared(r) => out.extend_from_slice(r.bytes()),
            }
        }
    }

    /// Appends an own piece for the bytes from `from` to the end of
    /// [`Effects::bytes`], if there are any.
    pub(crate) fn cut(&mut self, from: u64) {
        let end = len64(&self.bytes);
        if end > from {
            self.pieces.push(Piece::Own(Span { at: from, len: end - from }));
        }
    }

    /// The span of the pieces from `from` to the end of the list.
    pub(crate) fn pieces_since(&self, from: u64) -> Span {
        Span { at: from, len: len64(&self.pieces).saturating_sub(from) }
    }

    /// How many bytes the pieces of `pieces` hold.
    #[must_use]
    pub fn frame_len(&self, pieces: Span) -> u64 {
        self.frame(pieces)
            .iter()
            .map(|p| match p {
                Piece::Own(s) => s.len,
                Piece::Shared(r) => len64(r.bytes()),
            })
            .sum()
    }

    /// Notes the earliest places for an `Ended`, and gives their span.
    pub(crate) fn note_places(&mut self, places: &[(u16, Version)]) -> Span {
        let at = len64(&self.earliest);
        self.earliest.extend_from_slice(places);
        Span { at, len: len64(places) }
    }
}

/// The `len` items of `items` from `at`, or none when they are not all
/// there.
pub(crate) fn slice<T>(items: &[T], at: u64, len: u64) -> &[T] {
    items.get(ix64(at)..ix64(at.saturating_add(len))).unwrap_or(&[])
}
