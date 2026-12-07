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
use wire::num::{ix, ix64, len64};
use wire::{Refused, Version};

use crate::ring::Entry;
use crate::{GroupNo, LinkId, RingAt};

/// Where some items sit in one of [`Effects`]' lists, or some bytes in
/// [`Effects::bytes`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub at: u32,
    pub len: u32,
}

/// A batch's records, as the ring holds them: the shared part of every
/// `DELTA` run of that batch (`subscribe.32`). It keeps the batch's bytes
/// alive while a queue or a frame still holds it, after the ring has
/// dropped the batch.
#[derive(Clone, Debug)]
pub struct Records(pub(crate) Rc<Entry>);

impl Records {
    /// The records' bytes, SHAPES 5.3 field 9, as the log holds them.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.0.records()
    }

    /// Their CRC, worked out once for the batch, whoever shares it.
    #[must_use]
    pub fn crc(&self) -> u32 {
        self.0.crc()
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
    /// Close this link (`backpressure`), after the frame given before it.
    Close { link: LinkId },
    /// A committed batch did not read. It never happens: the kernel read the
    /// same bytes. Every subscription of the group ended `retry`, and the
    /// group serves no more.
    Fault { group: GroupNo, why: Refused },
}

impl PartialEq for Piece {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Piece::Own(a), Piece::Own(b)) => a == b,
            (Piece::Shared(a), Piece::Shared(b)) => Rc::ptr_eq(&a.0, &b.0),
            _ => false,
        }
    }
}

impl Eq for Piece {}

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
        let at = ix(pieces.at);
        self.pieces.get(at..at + ix(pieces.len)).unwrap_or(&[])
    }

    /// The bytes of one piece of flow's own.
    #[must_use]
    pub fn own(&self, s: Span) -> &[u8] {
        let at = ix(s.at);
        self.bytes.get(at..at + ix(s.len)).unwrap_or(&[])
    }

    /// The places an `Ended` names.
    #[must_use]
    pub fn places(&self, s: Span) -> &[(u16, Version)] {
        let at = ix(s.at);
        self.earliest.get(at..at + ix(s.len)).unwrap_or(&[])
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
            let (at, len) = (u32::try_from(from), u32::try_from(end - from));
            if let (Ok(at), Ok(len)) = (at, len) {
                self.pieces.push(Piece::Own(Span { at, len }));
            }
        }
    }

    /// The span of the pieces from `from` to the end of the list.
    pub(crate) fn pieces_since(&self, from: u64) -> Span {
        let end = len64(&self.pieces);
        Span { at: u32::try_from(from).unwrap_or(u32::MAX), len: u32::try_from(end - from).unwrap_or(0) }
    }

    /// How many bytes the pieces of `pieces` hold.
    #[must_use]
    pub fn frame_len(&self, pieces: Span) -> u64 {
        self.frame(pieces)
            .iter()
            .map(|p| match p {
                Piece::Own(s) => u64::from(s.len),
                Piece::Shared(r) => len64(r.bytes()),
            })
            .sum()
    }

    /// Notes the earliest places for an `Ended`, and gives their span.
    pub(crate) fn note_places(&mut self, places: &[(u16, Version)]) -> Span {
        let at = u32::try_from(self.earliest.len()).unwrap_or(u32::MAX);
        self.earliest.extend_from_slice(places);
        Span { at, len: u32::try_from(places.len()).unwrap_or(u32::MAX) }
    }
}

/// The bytes of `s` in `bytes`, as a slice.
pub(crate) fn slice(bytes: &[u8], at: u64, len: u64) -> &[u8] {
    bytes.get(ix64(at)..ix64(at.saturating_add(len))).unwrap_or(&[])
}
