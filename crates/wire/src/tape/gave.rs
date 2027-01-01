//! What a line call gave the main thread (kind 30; SHAPES 10.4): a take's
//! items, a read's rows, what is said to a step, or the number of an open.
//! The writer is given a take's items as the take gave them, or as a tape
//! keeps them, and writes the same.

use alloc::vec::Vec;

use super::{Bad, Event};
use crate::line::{call, item};
use crate::num::{ix64, len64};
use crate::Reader;

/// Bit 7 of an item's kind: its head stands alone.
const ALONE: u8 = 1 << 7;

/// Whether the disk holds the bytes of an item of kind `k` already, so its
/// head stands alone on a tape.
const fn on_disk(k: u8) -> bool {
    matches!(k, item::BATCHES | item::NOTICES | item::AGAIN | item::CHECK)
}

/// The bytes call `of` filled as a tape keeps them, run by run.
fn kept(of: u8, bytes: &[u8], mut put: impl FnMut(&[u8])) {
    if of != call::TAKE {
        return put(bytes);
    }
    let (mut from, mut at) = (0, 0);
    while let Some(&[k, a, b, c, d]) = bytes.get(at..).and_then(<[u8]>::first_chunk) {
        let head = at;
        at += 5;
        if k & ALONE == 0 {
            at += ix64(u32::from_le_bytes([a, b, c, d]).into());
            if on_disk(k) {
                put(&bytes[from..head]);
                put(&[k | ALONE, a, b, c, d]);
                from = at;
            }
        }
    }
    put(bytes.get(from..).unwrap_or_default());
}

/// How many bytes [`put_body`] writes.
pub(super) fn body_len(of: u8, bytes: Option<&[u8]>) -> u64 {
    let mut n = u64::from(of != call::OPEN);
    kept(of, bytes.unwrap_or_default(), |run| n += len64(run));
    n
}

/// The body past the number the call gave.
pub(super) fn put_body(out: &mut Vec<u8>, of: u8, bytes: Option<&[u8]>) {
    if of != call::OPEN {
        out.push(u8::from(bytes.is_some()));
    }
    kept(of, bytes.unwrap_or_default(), |run| out.extend_from_slice(run));
}

/// How many bytes the call filled, by what a tape keeps of them; none for
/// what no tape keeps so.
fn filled(of: u8, bytes: &[u8]) -> Option<u64> {
    if of != call::TAKE {
        return Some(len64(bytes));
    }
    let (mut r, mut n) = (Reader::new(bytes), 0);
    while !r.is_done() {
        let (k, len) = (r.u8().ok()?, u64::from(r.u32().ok()?));
        if on_disk(k & !ALONE) != (k & ALONE != 0) {
            return None;
        }
        if k & ALONE == 0 {
            r.take(len).ok()?;
        }
        n += 5 + len;
    }
    Some(n)
}

/// Reads the body.
pub(super) fn read<'a>(b: &mut Reader<'a>) -> Result<Event<'a>, Bad> {
    let (of, gave) = (b.u8()?, b.varint()?);
    let here = of != call::OPEN && b.flag()?;
    let bytes = here.then(|| b.take(b.left())).transpose()?;
    if !call::said(of) || gave == 0 || bytes.is_some_and(|x| filled(of, x) != Some(gave)) {
        return Err(Bad::Gave);
    }
    Ok(Event::Gave { call: of, gave, bytes })
}
