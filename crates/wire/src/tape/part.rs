//! A frame taken in part (SHAPES 10.4, kind 25): the event cut from the
//! whole frame, with every byte of the messages not taken left out.
//!
//! The event holds the places of the messages taken, the frame's count of
//! messages, and the *part*: the frame's header as it came, then each
//! message taken. The writer here copies them straight from the frame to
//! the tape, so a recorder makes no second copy and needs no room.
//!
//! The header names the frame: the parts of one frame on several tapes have
//! the same, and so has the frame its sender handed out. Its checksum
//! covers messages the event leaves out, so the reader holds the part to
//! the list, the count and the header's length instead ([`fits`]).

use alloc::vec::Vec;

use super::kind;
use super::lists::rising;
use super::read::Bad;
use crate::batch::EMPTY;
use crate::frame::{loose_message, whole_len, APPEND, HEAD, MESSAGE_HEAD};
use crate::num::{ix, len64, put_u32, put_varint, varint_len};
use crate::raft::{past_entry_head, past_fields};
use crate::Reader;

/// Walks the messages of the whole frame `frame` by their lengths, gives
/// `on` the bytes of those at the places on `list`, a neighbour with its
/// neighbour in one run, and says how many the frame holds. `None` where
/// the messages do not end with the frame, or a place is past them.
fn listed<'a>(frame: &'a [u8], list: &[u8], mut on: impl FnMut(&'a [u8])) -> Option<u64> {
    let mut r = Reader::new(frame.get(ix(HEAD)..)?);
    let mut places = rising(list).peekable();
    let mut count = 0;
    // Where the run under way began.
    let mut run = None;
    while !r.is_done() {
        let start = r;
        loose_message(&mut r).ok()?;
        if places.next_if_eq(&count).is_some() {
            run.get_or_insert(start);
        } else if let Some(from) = run.take() {
            on(start.since(from));
        }
        count += 1;
    }
    if let Some(from) = run {
        on(r.since(from));
    }
    places.next().is_none().then_some(count)
}

/// Appends kind 25's event of the whole frame `frame` received on `link`,
/// of which a thread takes the messages at the places on `list`
/// ([`put_rising`](super::put_rising)), as [`put_event`](super::put_event) writes
/// [`Event::Part`](super::Event::Part). Whether it did: it appends nothing for a frame whose
/// messages do not end with it, or that has no message at a place.
pub fn put_part(out: &mut Vec<u8>, link: u32, list: &[u8], frame: &[u8]) -> bool {
    let mut taken = 0;
    let Some(of) = listed(frame, list, |run| taken += len64(run)) else { return false };
    out.push(kind::PART);
    put_varint(out, 4 + len64(list) + u64::from(varint_len(of)) + u64::from(HEAD) + taken);
    put_u32(out, link);
    out.extend_from_slice(list);
    put_varint(out, of);
    out.extend_from_slice(&frame[..ix(HEAD)]);
    listed(frame, list, |run| out.extend_from_slice(run)).is_some()
}

/// The part of the whole frame `frame` the places on `list` name, into
/// `out`: its header, then those messages, as [`Event::Part`](super::Event::Part) holds them.
/// The frame's count of messages, or `None` as [`put_part`] appends
/// nothing.
pub fn part_of(frame: &[u8], list: &[u8], out: &mut Vec<u8>) -> Option<u64> {
    out.clear();
    out.extend_from_slice(frame.get(..ix(HEAD))?);
    listed(frame, list, |run| out.extend_from_slice(run))
}

/// Holds a part read to what a thread that took some messages of a frame
/// of `of`, and not all, can write: its places below `of` and fewer, a
/// message for each and nothing after them, and a length in its header with
/// room for them and for a head for each message left out. `pointed` says
/// the batches are left out: an `APPEND` is then walked by its entries and
/// its context, any other message by its length.
pub(super) fn fits(list: &[u8], of: u64, part: &[u8], pointed: bool) -> Result<(), Bad> {
    let (mut count, mut last) = (0, None);
    for place in rising(list) {
        (count, last) = (count + 1, Some(place));
    }
    if last.is_none_or(|l| l >= of) || count >= of {
        return Err(Bad::Part);
    }
    let whole = whole_len(part).ok_or(Bad::NotOneFrame)?;
    let (held, said) = walk(part, pointed).ok_or(Bad::NotOneFrame)?;
    if held != count {
        return Err(Bad::Part);
    }
    let least = (of - count).checked_mul(u64::from(MESSAGE_HEAD)).and_then(|n| n.checked_add(u64::from(HEAD) + said));
    if least.is_none_or(|n| n > whole) {
        return Err(Bad::NotOneFrame);
    }
    Ok(())
}

/// How many messages a part holds, and the bytes they say they take, the
/// batches left out among them. `None` where the walk cannot go on.
fn walk(part: &[u8], pointed: bool) -> Option<(u64, u64)> {
    let mut r = Reader::new(part.get(ix(HEAD)..)?);
    let (mut count, mut said) = (0, 0u64);
    while !r.is_done() {
        let verb = r.u8().ok()?;
        let flags = r.u8().ok()?;
        let len = u64::from(r.u32().ok()?);
        if pointed && verb == APPEND {
            let (start, mut batches) = (r, 0);
            past_fields(&mut r).ok()?;
            for _ in 0..r.varint().ok()? {
                batches += u64::from(past_entry_head(&mut r).ok()? == 1);
            }
            if flags & crate::raft::CONTEXT != 0 {
                let c = r.varint().ok()?;
                r.take(c).ok()?;
            }
            // The length it gives covers what is here and the batches left
            // out, each at least an empty one (SHAPES 10.4).
            if len64(r.since(start)) + batches * u64::from(EMPTY) > len {
                return None;
            }
        } else {
            r.take(len).ok()?;
        }
        count += 1;
        said += u64::from(MESSAGE_HEAD) + len;
    }
    Some((count, said))
}
