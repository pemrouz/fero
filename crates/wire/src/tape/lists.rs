//! The lists an event holds as their bytes, each with its writer, its
//! strict reader and the walk of what the reader passed: sessions, rising
//! numbers, a cut's positions and a read-back's rows.

use alloc::string::String;
use alloc::vec::Vec;

use super::read::Bad;
use crate::num::{len64, put_u16, put_u64, put_varint};
use crate::slot::SLOTS;
use crate::text::put_text;
use crate::Reader;

/// Appends a list of sessions: a `varint` count, then each `u64`.
pub fn put_sessions(out: &mut Vec<u8>, sessions: &[u64]) {
    put_varint(out, len64(sessions));
    for &s in sessions {
        put_u64(out, s);
    }
}

/// A list of sessions: a count, then each a `u64`.
pub(super) fn session_list<'a>(b: &mut Reader<'a>) -> Result<&'a [u8], Bad> {
    let start = *b;
    for _ in 0..b.varint()? {
        b.u64()?;
    }
    Ok(b.since(start))
}

/// The sessions of a list read before ([`put_sessions`]), in order. It
/// gives nothing past a byte it cannot read.
#[must_use]
pub fn sessions(bytes: &[u8]) -> Sessions<'_> {
    let mut r = Reader::new(bytes);
    let left = r.varint().unwrap_or(0);
    Sessions { r, left }
}

/// The sessions of a list ([`sessions`]).
#[derive(Clone, Copy, Debug)]
pub struct Sessions<'a> {
    r: Reader<'a>,
    left: u64,
}

impl Iterator for Sessions<'_> {
    type Item = u64;

    fn next(&mut self) -> Option<u64> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        self.r.u64().ok()
    }
}

/// Appends the addresses of a folder's other live servers: a `varint` count,
/// then each a text, which rise strictly.
pub fn put_addresses(out: &mut Vec<u8>, addresses: &[String]) {
    put_varint(out, len64(addresses));
    for a in addresses {
        put_text(out, a);
    }
}

/// A list of addresses, strictly rising.
pub(super) fn address_list<'a>(b: &mut Reader<'a>) -> Result<&'a [u8], Bad> {
    let (start, mut before) = (*b, "");
    for _ in 0..b.varint()? {
        let a = b.text()?;
        if a <= before {
            return Err(Bad::HandOff);
        }
        before = a;
    }
    Ok(b.since(start))
}

/// The addresses of a list read before ([`put_addresses`]), in order. It
/// gives nothing past a byte it cannot read.
#[must_use]
pub fn addresses(bytes: &[u8]) -> Addresses<'_> {
    let mut r = Reader::new(bytes);
    let left = r.varint().unwrap_or(0);
    Addresses { r, left }
}

/// The addresses of a list ([`addresses`]).
#[derive(Clone, Copy, Debug)]
pub struct Addresses<'a> {
    r: Reader<'a>,
    left: u64,
}

impl<'a> Iterator for Addresses<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        self.r.text().ok()
    }
}

/// Appends a strictly rising list of numbers: a `varint` count, then each
/// as a `varint`. A take's threads (kind 24) and a frame's places (kind
/// 25) are such lists.
pub fn put_rising(out: &mut Vec<u8>, numbers: &[u64]) {
    put_varint(out, len64(numbers));
    for &n in numbers {
        put_varint(out, n);
    }
}

/// A strictly rising list of `varint`s, at least `least` long, each below
/// `below` when it is given: its bytes, or `bad`.
pub(super) fn rising_list<'a>(b: &mut Reader<'a>, least: u64, below: Option<u64>, bad: Bad) -> Result<&'a [u8], Bad> {
    let start = *b;
    let count = b.varint()?;
    if count < least {
        return Err(bad);
    }
    let mut last: Option<u64> = None;
    for _ in 0..count {
        let n = b.varint()?;
        if last.is_some_and(|l| n <= l) || below.is_some_and(|w| n >= w) {
            return Err(bad);
        }
        last = Some(n);
    }
    Ok(b.since(start))
}

/// The numbers of a rising list read before ([`put_rising`]), in order.
#[must_use]
pub fn rising(bytes: &[u8]) -> Rising<'_> {
    let mut r = Reader::new(bytes);
    let left = r.varint().unwrap_or(0);
    Rising { r, left }
}

/// The numbers of a rising list ([`rising`]).
#[derive(Clone, Copy, Debug)]
pub struct Rising<'a> {
    r: Reader<'a>,
    left: u64,
}

impl Iterator for Rising<'_> {
    type Item = u64;

    fn next(&mut self) -> Option<u64> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        self.r.varint().ok()
    }
}

/// Appends a cut's positions, for a `LogFrom`'s `cut`: their count, then
/// each `(slot, sequence)`.
pub fn put_cut(out: &mut Vec<u8>, positions: &[(u16, u64)]) {
    put_varint(out, len64(positions));
    for &(slot, seq) in positions {
        put_u16(out, slot);
        put_varint(out, seq);
    }
}

/// A cut's positions: a count, then each its slot and sequence, the
/// slots strictly rising and each below 4,096.
pub(super) fn cut_list<'a>(b: &mut Reader<'a>) -> Result<&'a [u8], Bad> {
    let start = *b;
    let count = b.varint()?;
    // The least slot the next position may name; none past 4,095.
    let mut least = Some(0u16);
    for _ in 0..count {
        let slot = b.u16()?;
        b.varint()?;
        match least {
            Some(l) if slot >= l && slot < SLOTS => least = slot.checked_add(1),
            _ => return Err(Bad::LogRead),
        }
    }
    Ok(b.since(start))
}

/// The `(slot, sequence)` of each position in a cut read by
/// [`Reader::tape_event`], in order. It walks bytes read strictly before,
/// and gives nothing past a byte it cannot read.
#[must_use]
pub fn cut(bytes: &[u8]) -> Cut<'_> {
    let mut r = Reader::new(bytes);
    let left = r.varint().unwrap_or(0);
    Cut { r, left }
}

/// The positions of a cut ([`cut`]).
#[derive(Clone, Copy, Debug)]
pub struct Cut<'a> {
    r: Reader<'a>,
    left: u64,
}

impl Iterator for Cut<'_> {
    type Item = (u16, u64);

    fn next(&mut self) -> Option<(u16, u64)> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        Some((self.r.u16().ok()?, self.r.varint().ok()?))
    }
}

/// Writes a read-back's rows ([`Event::Back`](super::Event::Back)): the first chain number as
/// a `u64`, then each next as a `varint` step up from the one before. It
/// writes what it is given; the reader is the check.
pub fn put_chains(out: &mut Vec<u8>, chains: impl IntoIterator<Item = u64>) {
    let mut last = None;
    for c in chains {
        match last {
            None => put_u64(out, c),
            Some(l) => put_varint(out, c.wrapping_sub(l)),
        }
        last = Some(c);
    }
}

/// A read-back's rows: `count` chain numbers, the first a `u64`, then
/// each next as a `varint` step up of at least 1, none past `u64::MAX`.
pub(super) fn chain_list<'a>(b: &mut Reader<'a>, count: u64) -> Result<&'a [u8], Bad> {
    let start = *b;
    let mut at = b.u64()?;
    for _ in 1..count {
        let step = b.varint()?;
        if step == 0 {
            return Err(Bad::LogRead);
        }
        at = at.checked_add(step).ok_or(Bad::TooBig)?;
    }
    Ok(b.since(start))
}

/// The chain numbers of a read-back's rows, read before ([`Event::Back`](super::Event::Back)),
/// in order. It walks by the structure the read checked, and gives nothing
/// past a byte it cannot read.
#[must_use]
pub fn chains(rows: &[u8]) -> Chains<'_> {
    Chains { r: Reader::new(rows), last: None }
}

/// The chain numbers of a read-back ([`chains`]).
#[derive(Clone, Copy, Debug)]
pub struct Chains<'a> {
    r: Reader<'a>,
    last: Option<u64>,
}

impl Iterator for Chains<'_> {
    type Item = u64;

    fn next(&mut self) -> Option<u64> {
        if self.r.is_done() {
            return None;
        }
        let c = match self.last {
            None => self.r.u64().ok()?,
            Some(l) => l.checked_add(self.r.varint().ok()?)?,
        };
        self.last = Some(c);
        Some(c)
    }
}
