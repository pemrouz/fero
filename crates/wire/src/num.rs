//! Whole numbers in bytes (SHAPES 1), the strict reader, and the one bridge
//! to `usize`.
//!
//! **The bridge.** Rust indexes a slice with `usize`, which is 64 bits in the
//! native build and 32 in the WASM build. The two builds must write the same
//! bytes, so no state holds a `usize`, and no other file of this crate or of
//! the kernel names the type: a count or a position is a `u32` or a `u64`,
//! and becomes a slice index here only. `ix` is a `const fn`, so the kernel
//! can size an array with it too, as `[u64; ix(WORDS)]`.
//!
//! **The forms.**
//! - `u16`, `u32`, `u64`: least significant byte first.
//! - `varint`: a whole number below 2^64, seven bits a byte, low bits first;
//!   the top bit of each byte says more follow. Only the shortest form is
//!   legal, so a longer form is refused by name ([`Refused::LongVarint`]).
//! - `int`: a signed number as a `varint` through zigzag, which maps 0, -1,
//!   1, -2, ... to 0, 1, 2, 3, ..., so a small number of either sign stays
//!   short. SHAPES 4 holds a value's int (tag 5) this way.
//!
//! **Reads.** A [`Reader`] takes fields from the front of some bytes. A read
//! never panics and never reads past the end: it gives a [`Refused`] that
//! names what was wrong, and leaves the reader where it was. Each module
//! adds the reads of its own forms to `Reader`.
//!
//! **The count of bytes stepped over**, in the crate's own unit test build
//! only (`cfg(test)`; no build that ships, and no other crate's test,
//! has it). Every byte a reader takes is taken here, by [`Reader::take`],
//! a fixed-size read or a `varint`, so `STEPPED` counts every byte any
//! reader steps over, a walk's and a skip's among them, whoever made the
//! reader. `equals`' count of what it reads (E3, in `value.rs`) reads it,
//! so a compare cannot step over bytes it does not count.

use alloc::vec::Vec;

use crate::Refused;

// Both builds have a `usize` of 32 to 64 bits, so `ix` and `len64` lose
// nothing. A build where this fails is not one fero makes.
const _: () = assert!(usize::BITS >= 32 && usize::BITS <= 64);

/// A `u32` count or position as a slice index or an array's length.
#[inline]
#[must_use]
pub const fn ix(n: u32) -> usize {
    n as usize
}

/// A `u64` position as a slice index. Past what a `usize` holds, which only
/// the 32-bit build can meet, it is the largest index, which no slice
/// reaches: a slice taken there is empty or refused, never another's.
#[inline]
#[must_use]
pub fn ix64(n: u64) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// A byte as an index into a table of 256.
#[inline]
#[must_use]
pub const fn ix8(b: u8) -> usize {
    b as usize
}

/// A slice's length as a `u64`.
#[inline]
#[must_use]
pub const fn len64<T>(s: &[T]) -> u64 {
    s.len() as u64
}

/// A slice's length as a `u32`, or `None` when it is 2^32 or longer.
#[inline]
#[must_use]
pub fn len32<T>(s: &[T]) -> Option<u32> {
    u32::try_from(s.len()).ok()
}

/// The most bytes a `varint` takes: ten, for a number of 2^63 or more.
pub const VARINT_MAX: u32 = 10;

/// The low byte of a number.
#[inline]
const fn low(v: u64) -> u8 {
    v.to_le_bytes()[0]
}

/// How many bytes `v` takes as a `varint`: 1 to 10.
#[inline]
#[must_use]
pub const fn varint_len(v: u64) -> u32 {
    let bits = u64::BITS - v.leading_zeros();
    if bits == 0 {
        1
    } else {
        bits.div_ceil(7)
    }
}

/// Appends `v` as a `varint`, in its shortest form.
#[inline]
pub fn put_varint(out: &mut Vec<u8>, v: u64) {
    if v < 0x80 {
        out.push(low(v));
        return;
    }
    let mut buf = [0u8; 10];
    let n = varint_into(&mut buf, v);
    out.extend_from_slice(&buf[..n]);
}

/// Writes `v` as a `varint`, in its shortest form, at the start of `buf`,
/// which holds 10 bytes at least: gives how many it wrote.
///
/// # Panics
/// When `buf` is shorter than the varint.
#[inline]
pub fn varint_into(buf: &mut [u8], v: u64) -> usize {
    let mut n = 0;
    let mut v = v;
    while v >= 0x80 {
        buf[n] = low(v) | 0x80;
        v >>= 7;
        n += 1;
    }
    buf[n] = low(v);
    n + 1
}

/// `n` through zigzag: 0, -1, 1, -2, ... become 0, 1, 2, 3, ...
#[inline]
#[must_use]
pub const fn zigzag(n: i64) -> u64 {
    ((n << 1) ^ (n >> 63)).cast_unsigned()
}

/// The signed number `z` stands for through zigzag. Every `u64` stands for
/// one `i64`, so this never fails.
#[inline]
#[must_use]
pub const fn unzigzag(z: u64) -> i64 {
    (z >> 1).cast_signed() ^ (z & 1).cast_signed().wrapping_neg()
}

/// Appends `n` as a `varint` through zigzag.
#[inline]
pub fn put_int(out: &mut Vec<u8>, n: i64) {
    put_varint(out, zigzag(n));
}

/// Appends `v` as a `u16`, least significant byte first.
#[inline]
pub fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Appends `v` as a `u32`, least significant byte first.
#[inline]
pub fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Appends `v` as a `u64`, least significant byte first.
#[inline]
pub fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// The bytes every reader has stepped over, in the crate's unit test build
/// (see the module's head). The one test there reads it before and after a
/// compare; it is the only state the crate holds, and no build that ships
/// has it.
#[cfg(test)]
pub(crate) static STEPPED: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Counts `n` bytes stepped over, in the unit test build.
#[cfg(test)]
#[inline]
fn stepped(n: usize) {
    STEPPED.fetch_add(u64::try_from(n).unwrap_or(u64::MAX), core::sync::atomic::Ordering::Relaxed);
}

/// Nothing, in every other build.
#[cfg(not(test))]
#[inline(always)]
const fn stepped(_: usize) {}

/// A strict reader: each read takes one field from the front of the bytes
/// left. A refused read leaves the reader where it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    /// A reader at the start of `bytes`.
    #[inline]
    #[must_use]
    pub const fn new(bytes: &'a [u8]) -> Self {
        Reader { rest: bytes }
    }

    /// The bytes not read yet.
    #[inline]
    #[must_use]
    pub const fn rest(&self) -> &'a [u8] {
        self.rest
    }

    /// How many bytes are not read yet.
    #[inline]
    #[must_use]
    pub const fn left(&self) -> u64 {
        len64(self.rest)
    }

    /// True once every byte is read.
    #[inline]
    #[must_use]
    pub const fn is_done(&self) -> bool {
        self.rest.is_empty()
    }

    /// The bytes read since `from`, a copy of this reader made before: so a
    /// read gives the bytes of what it read, and an edit copies a run of
    /// bytes it stepped over. Given a copy made after, it gives no bytes;
    /// it never panics.
    #[inline]
    #[must_use]
    pub fn since(&self, from: Reader<'a>) -> &'a [u8] {
        let n = from.rest.len().saturating_sub(self.rest.len());
        from.rest.get(..n).unwrap_or_default()
    }

    /// The next `n` bytes.
    ///
    /// # Errors
    /// [`Refused::PastEnd`] when fewer than `n` are left.
    #[inline]
    pub fn take(&mut self, n: u64) -> Result<&'a [u8], Refused> {
        let n = usize::try_from(n).map_err(|_| Refused::PastEnd)?;
        let (head, rest) = self.rest.split_at_checked(n).ok_or(Refused::PastEnd)?;
        self.rest = rest;
        stepped(n);
        Ok(head)
    }

    /// The next `N` bytes, as an array.
    #[inline]
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Refused> {
        let (head, rest) = self.rest.split_first_chunk::<N>().ok_or(Refused::PastEnd)?;
        self.rest = rest;
        stepped(N);
        Ok(*head)
    }

    /// A `u8`.
    ///
    /// # Errors
    /// [`Refused::PastEnd`] when no byte is left.
    #[inline]
    pub fn u8(&mut self) -> Result<u8, Refused> {
        self.array().map(|[b]| b)
    }

    /// A `u16`, least significant byte first.
    ///
    /// # Errors
    /// [`Refused::PastEnd`] when fewer than 2 bytes are left.
    #[inline]
    pub fn u16(&mut self) -> Result<u16, Refused> {
        self.array().map(u16::from_le_bytes)
    }

    /// A `u32`, least significant byte first.
    ///
    /// # Errors
    /// [`Refused::PastEnd`] when fewer than 4 bytes are left.
    #[inline]
    pub fn u32(&mut self) -> Result<u32, Refused> {
        self.array().map(u32::from_le_bytes)
    }

    /// A `u64`, least significant byte first.
    ///
    /// # Errors
    /// [`Refused::PastEnd`] when fewer than 8 bytes are left.
    #[inline]
    pub fn u64(&mut self) -> Result<u64, Refused> {
        self.array().map(u64::from_le_bytes)
    }

    /// A `varint`, in its shortest form only.
    ///
    /// # Errors
    /// [`Refused::PastEnd`] when the bytes end inside it,
    /// [`Refused::LongVarint`] when a shorter form says the same number, and
    /// [`Refused::BigVarint`] when it says 2^64 or more.
    #[inline]
    pub fn varint(&mut self) -> Result<u64, Refused> {
        match self.rest.split_first() {
            Some((&b, rest)) if b < 0x80 => {
                self.rest = rest;
                stepped(1);
                Ok(u64::from(b))
            }
            _ => self.varint_long(),
        }
    }

    /// A `varint` of two bytes or more, or a refusal.
    fn varint_long(&mut self) -> Result<u64, Refused> {
        let mut rest = self.rest;
        let mut v = 0u64;
        let mut shift = 0u32;
        loop {
            let (&b, tail) = rest.split_first().ok_or(Refused::PastEnd)?;
            rest = tail;
            // The tenth byte holds bit 63 only, and ends the number.
            if shift == 63 && b > 1 {
                return Err(Refused::BigVarint);
            }
            v |= u64::from(b & 0x7f) << shift;
            if b < 0x80 {
                // A last byte of zero adds nothing: the form one byte
                // shorter says the same number.
                if b == 0 {
                    return Err(Refused::LongVarint);
                }
                stepped(self.rest.len() - rest.len());
                self.rest = rest;
                return Ok(v);
            }
            shift += 7;
        }
    }

    /// An `int`: a `varint` through zigzag.
    ///
    /// # Errors
    /// As [`Reader::varint`].
    #[inline]
    pub fn int(&mut self) -> Result<i64, Refused> {
        self.varint().map(unzigzag)
    }
}
