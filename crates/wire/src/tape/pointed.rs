//! A frame's pointer form (`input-recorder.3`; SHAPES 10.4, kinds 1 and
//! 25): the frame with the batches the journal holds left out, and the
//! frame put back together from it.
//!
//! **Bulk bytes by pointer.** A batch the journal holds goes on the tape as
//! a journal pointer, a first chain number and a count of rows, never as its
//! bytes (`input-recorder.3`). A log read's entry (kind 21) is one. A
//! member frame whose batches the step wrote as rows goes on in its
//! pointer form (SHAPES 10.4, kind 1): the link with bit 31 set
//! ([`POINTED`]), the list of rows as a read-back's, then the frame with
//! each batch left out ([`leave_out`], [`put_back`]). Its reader checks
//! the list as a read-back's and that the frame's header says at least an
//! empty batch's 55 bytes more for each row named than the bytes left; the
//! rest is the replay's, which puts each batch back from the journal and
//! reads the frame whole.

use alloc::vec::Vec;

use super::event::Event;
use super::lists::{chains, rising, Rising};
use super::read::Bad;
use super::FRAME_HEAD;
use crate::num::len64;
use crate::Reader;

/// An `APPEND`'s bytes before its entries' count (SHAPES 7.4): the group
/// 18, from, to and term 8 each, then the previous term, the previous
/// index and the commit, 8 each.
const APPEND_FIELDS: u64 = 66;

/// A frame event in its pointer form, after its link: the count, at least
/// 1, the list as a read-back's (each step up at least 1), then the frame
/// with its batches left out, at least its header, whose length says at
/// least [`crate::batch::EMPTY`] bytes more for each batch named than are
/// left.
pub(super) fn pointed<'a>(link: u32, b: &mut Reader<'a>) -> Result<Event<'a>, Bad> {
    let (count, rows, frame) = pointed_parts(b)?;
    Ok(Event::Pointed { link, count, rows, frame })
}

/// The count, the list and the frame of a pointer form, as [`pointed`]
/// reads them.
pub(super) fn pointed_parts<'a>(b: &mut Reader<'a>) -> Result<(u64, &'a [u8], &'a [u8]), Bad> {
    let count = b.varint()?;
    if count == 0 {
        return Err(Bad::EmptyPointer);
    }
    let start = *b;
    let mut at = b.u64()?;
    for _ in 1..count {
        let step = b.varint()?;
        if step == 0 {
            return Err(Bad::EmptyPointer);
        }
        at = at.checked_add(step).ok_or(Bad::TooBig)?;
    }
    let rows = b.since(start);
    let frame = b.take(b.left())?;
    let whole = match frame.get(4..8) {
        Some(&[a, c, d, e]) => u64::from(u32::from_le_bytes([a, c, d, e])) + u64::from(FRAME_HEAD),
        _ => return Err(Bad::NotOneFrame),
    };
    let least = count.checked_mul(u64::from(crate::batch::EMPTY)).and_then(|n| n.checked_add(len64(frame)));
    if least.is_none_or(|n| n > whole) {
        return Err(Bad::NotOneFrame);
    }
    Ok((count, rows, frame))
}

/// How many messages the frame of a [`Event::PartPointed`] holds, walked as
/// it stands: a message on `list` that is an `APPEND` by its entries and its
/// context (its batches are not there), any other by its length. `None`
/// where the walk cannot go on.
pub(super) fn pointed_messages(frame: &[u8], list: &[u8]) -> Option<u64> {
    let mut named = Named::Listed(rising(list).peekable());
    let mut r = Reader::new(frame.get(crate::num::ix64(u64::from(FRAME_HEAD))..)?);
    let mut place = 0;
    while !r.is_done() {
        let verb = r.u8().ok()?;
        let flags = r.u8().ok()?;
        let len = u64::from(r.u32().ok()?);
        if named.names(place) && verb == crate::frame::APPEND {
            r.take(APPEND_FIELDS).ok()?;
            for _ in 0..r.varint().ok()? {
                r.take(8).ok()?;
                r.u8().ok()?;
            }
            if flags & crate::raft::CONTEXT != 0 {
                let c = r.varint().ok()?;
                r.take(c).ok()?;
            }
        } else {
            r.take(len).ok()?;
        }
        place += 1;
    }
    Some(place)
}

/// How many whole messages a frame holds, walked by their lengths from
/// its header; where the walk cannot go on, it stops.
#[must_use]
pub fn messages(frame: &[u8]) -> u64 {
    let Some(body) = frame.get(crate::num::ix64(u64::from(FRAME_HEAD))..) else { return 0 };
    let mut r = Reader::new(body);
    let mut n = 0;
    while !r.is_done() {
        let (Ok(_), Ok(_), Ok(len)) = (r.u8(), r.u8(), r.u32()) else { return n };
        if r.take(u64::from(len)).is_err() {
            return n;
        }
        n += 1;
    }
    n
}

/// The messages of a frame a pointer form names the batches of: every
/// one (kind 1), or those whose places a rising list holds (kind 25).
#[derive(Clone, Debug)]
enum Named<'a> {
    Every,
    Listed(core::iter::Peekable<Rising<'a>>),
}

impl Named<'_> {
    /// Whether the message at `place` is named; asked of each place in
    /// turn, from 0.
    fn names(&mut self, place: u64) -> bool {
        match self {
            Named::Every => true,
            Named::Listed(list) => {
                while list.next_if(|&p| p < place).is_some() {}
                list.next_if_eq(&place).is_some()
            }
        }
    }
}

/// Each batch of a frame's `APPEND`s that `named` names, as offsets into
/// the whole frame, in order: a loose walk of its messages by their
/// lengths, as the frame's checksum's ([`crate::frame::body_crc`]). Where
/// the walk cannot go on, it stops.
fn batch_spans(frame: &[u8], mut named: Named<'_>, mut on: impl FnMut(u64, u64)) {
    let Some(body) = frame.get(crate::num::ix64(u64::from(FRAME_HEAD))..) else { return };
    let mut r = Reader::new(body);
    let mut place = 0;
    while !r.is_done() {
        let mut w = r;
        let (Ok(verb), Ok(_), Ok(len)) = (w.u8(), w.u8(), w.u32()) else { return };
        let Ok(b) = w.take(u64::from(len)) else { return };
        if named.names(place) && verb == crate::frame::APPEND {
            let at = u64::from(FRAME_HEAD) + len64(body) - w.left() - len64(b);
            crate::raft::batches(b, |start, end| on(at + start, at + end));
        }
        place += 1;
        r = w;
    }
}

/// Puts `frame` with each batch its `APPEND`s carry left out into `out`:
/// the bytes [`Event::Pointed`] holds. How many batches it left out.
pub fn leave_out(frame: &[u8], out: &mut Vec<u8>) -> u64 {
    leave_out_named(frame, Named::Every, out)
}

/// Puts `frame` with each batch left out that the `APPEND`s among the
/// messages on `list` carry, a rising list of places from 0
/// ([`put_rising`](super::put_rising)), into `out`: the bytes [`Event::PartPointed`] holds
/// (spec/SHELL.md 2.15). The batches of the messages not on the list stay
/// in. How many batches it left out.
pub fn leave_out_listed(frame: &[u8], list: &[u8], out: &mut Vec<u8>) -> u64 {
    leave_out_named(frame, Named::Listed(rising(list).peekable()), out)
}

fn leave_out_named(frame: &[u8], named: Named<'_>, out: &mut Vec<u8>) -> u64 {
    let mut done = 0;
    let mut count = 0;
    batch_spans(frame, named, |start, end| {
        out.extend_from_slice(frame.get(crate::num::ix64(done)..crate::num::ix64(start)).unwrap_or(&[]));
        done = end;
        count += 1;
    });
    out.extend_from_slice(frame.get(crate::num::ix64(done)..).unwrap_or(&[]));
    count
}

/// Puts the frame of an [`Event::Pointed`] back together into `out`: its
/// bytes, each type 1 entry of an `APPEND` followed by the batch `batch`
/// gives for the next row of `rows` (the event's list). It walks the
/// messages by their lengths, an `APPEND`'s by its entries, since its
/// batches are not there.
///
/// # Errors
/// [`Bad::NotOneFrame`] when the bytes do not walk so, when `batch` has no
/// batch for a row, when a batch given is shorter than its length field
/// says or not that long, or when rows are left over or run out.
pub fn put_back<'b>(
    frame: &[u8],
    rows: &[u8],
    batch: impl FnMut(u64) -> Option<&'b [u8]>,
    out: &mut Vec<u8>,
) -> Result<(), Bad> {
    put_back_named(frame, Named::Every, rows, batch, out)
}

/// Puts the frame of an [`Event::PartPointed`] back together into `out`,
/// as [`put_back`] does, but for the `APPEND`s among the messages on
/// `list` alone (its places, [`put_rising`](super::put_rising)): every other message is
/// there whole, its batches in it (spec/SHELL.md 2.15).
///
/// # Errors
/// As [`put_back`]'s.
pub fn put_back_listed<'b>(
    frame: &[u8],
    list: &[u8],
    rows: &[u8],
    batch: impl FnMut(u64) -> Option<&'b [u8]>,
    out: &mut Vec<u8>,
) -> Result<(), Bad> {
    put_back_named(frame, Named::Listed(rising(list).peekable()), rows, batch, out)
}

fn put_back_named<'b>(
    frame: &[u8],
    mut named: Named<'_>,
    rows: &[u8],
    mut batch: impl FnMut(u64) -> Option<&'b [u8]>,
    out: &mut Vec<u8>,
) -> Result<(), Bad> {
    let bad = |_| Bad::NotOneFrame;
    let mut list = chains(rows);
    let mut r = Reader::new(frame);
    out.extend_from_slice(r.take(u64::from(FRAME_HEAD)).map_err(bad)?);
    let mut place = 0;
    while !r.is_done() {
        let head = r;
        let verb = r.u8().map_err(bad)?;
        r.u8().map_err(bad)?;
        let len = u64::from(r.u32().map_err(bad)?);
        out.extend_from_slice(r.since(head));
        let this = place;
        place += 1;
        if !named.names(this) || verb != crate::frame::APPEND {
            out.extend_from_slice(r.take(len).map_err(bad)?);
            continue;
        }
        // The message's bytes so far, as the whole frame holds them.
        let from = len64(out);
        let start = r;
        r.take(APPEND_FIELDS).map_err(bad)?;
        let n = r.varint().map_err(bad)?;
        out.extend_from_slice(r.since(start));
        for _ in 0..n {
            let e = r;
            r.take(8).map_err(bad)?;
            let kind = r.u8().map_err(bad)?;
            out.extend_from_slice(r.since(e));
            if kind == 1 {
                let b = list.next().and_then(&mut batch).ok_or(Bad::NotOneFrame)?;
                let said = b.get(..4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]));
                if said.is_none_or(|l| u64::from(l) != len64(b)) {
                    return Err(Bad::NotOneFrame);
                }
                out.extend_from_slice(b);
            }
        }
        let put = len64(out) - from;
        let rest = len.checked_sub(put).ok_or(Bad::NotOneFrame)?;
        out.extend_from_slice(r.take(rest).map_err(bad)?);
    }
    if list.next().is_some() {
        return Err(Bad::NotOneFrame);
    }
    Ok(())
}
