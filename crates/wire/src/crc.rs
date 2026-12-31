//! The checksum: CRC-32/IEEE (SHAPES 1 `crc`), as a batch carries it over
//! its fields 1 to 9 (SHAPES 5.3 field 10, `batch-checksum.1`).
//!
//! CRC-32/IEEE is the reflected polynomial `0xedb88320`, started at all
//! ones and inverted at the end. Its check value: the CRC of the ASCII
//! bytes `123456789` is `0xcbf43926`.
//!
//! The form is slice-by-8, in safe Rust: eight tables of 256 words, built at
//! compile time, take eight bytes a step. Each step waits on the one before
//! it, so bytes enough for it are read in [`LANES`] lanes side by side, as
//! zlib's braids are: a lane takes every third word, and its tables carry
//! its checksum past the two words between. On the cloud box, provisional
//! (the kernel's design, 3.7), 100 bytes take 38 ns and not 59, and 64 KiB
//! go at 3.6 GB/s and not 1.85. A faster form needs SIMD, so `unsafe` or an
//! outside crate, and this crate takes neither.
//!
//! **Combining.** [`combine`] gives the CRC of `a` then `b` from the CRC of
//! each and the length of `b`, without reading the bytes again. A frame's
//! checksum covers bytes that several links share (SHAPES 7.1 field 5,
//! question 10): the fan-out works out a shared part's CRC once, and each
//! link's frame combines it with the CRCs of its own bytes (the client's
//! design, 2.10, `subscribe.32`). The math is zlib's `crc32_combine`: the
//! CRC of `a` is moved past `len(b)` zero bytes by a product with x^(8 len)
//! modulo the polynomial, worked out from the powers x^(2^k) in a table
//! built at compile time, then added to the CRC of `b`.

use crate::num::{ix, ix8};

/// The polynomial, reflected.
const POLY: u32 = 0xedb8_8320;

/// The lanes [`update`] reads side by side. Four were as fast, and take 64
/// bytes to begin.
const LANES: u32 = 3;

/// A step's tables: `[k]` is a byte's effect when `k` more bytes of its word
/// follow it, and then the bytes the tables were made for.
type Tables = [[u32; 256]; 8];

/// The tables of a word that the next one follows at once.
static NEXT: Tables = tables(0);

/// The tables of a lane's word: the other lanes' follow it.
static LANE: Tables = tables(8 * (LANES - 1));

/// Builds the tables of a word that `past` more bytes follow, at compile
/// time.
const fn tables(past: u32) -> Tables {
    let mut byte = [0u32; 256];
    let mut n: u32 = 0;
    while n < 256 {
        let mut c = n;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 == 1 { POLY ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        byte[ix(n)] = c;
        n += 1;
    }
    let mut t = [[0u32; 256]; 8];
    let mut at = byte;
    let mut k = 0;
    while k < past + 8 {
        if k >= past {
            t[ix(k - past)] = at;
        }
        let mut n: u32 = 0;
        while n < 256 {
            let c = at[ix(n)];
            at[ix(n)] = (c >> 8) ^ byte[ix8(c.to_le_bytes()[0])];
            n += 1;
        }
        k += 1;
    }
    t
}

/// One step: `crc` over the word `w`, with the tables of what follows it.
#[inline]
fn step(t: &Tables, crc: u32, w: [u8; 8]) -> u32 {
    let [b0, b1, b2, b3, b4, b5, b6, b7] = (u64::from(crc) ^ u64::from_le_bytes(w)).to_le_bytes();
    t[7][ix8(b0)]
        ^ t[6][ix8(b1)]
        ^ t[5][ix8(b2)]
        ^ t[4][ix8(b3)]
        ^ t[3][ix8(b4)]
        ^ t[2][ix8(b5)]
        ^ t[1][ix8(b6)]
        ^ t[0][ix8(b7)]
}

/// The CRC-32/IEEE of `bytes`.
#[inline]
#[must_use]
pub fn crc32(bytes: &[u8]) -> u32 {
    update(0, bytes)
}

/// `crc` carried on over more bytes, so that the CRC of `a` then `b` is
/// `update(crc32(a), b)`.
#[must_use]
pub fn update(crc: u32, bytes: &[u8]) -> u32 {
    let mut c = !crc;
    let (blocks, rest) = bytes.as_chunks::<{ ix(8 * LANES) }>();
    if let Some((last, blocks)) = blocks.split_last() {
        let mut lanes = [0; ix(LANES)];
        lanes[0] = c;
        for b in blocks {
            for (lane, w) in lanes.iter_mut().zip(b.as_chunks().0) {
                *lane = step(&LANE, *lane, *w);
            }
        }
        // The last block's words one after another bring the lanes together.
        c = 0;
        for (lane, w) in lanes.iter().zip(last.as_chunks().0) {
            c = step(&NEXT, c ^ lane, *w);
        }
    }
    let (words, tail) = rest.as_chunks();
    for w in words {
        c = step(&NEXT, c, *w);
    }
    for &b in tail {
        c = (c >> 8) ^ NEXT[0][ix8(c.to_le_bytes()[0] ^ b)];
    }
    !c
}

/// `a` times `b` modulo the polynomial, both reflected: bit 31 is x^0.
const fn mul(a: u32, b: u32) -> u32 {
    let mut p = 0;
    let mut b = b;
    let mut k = 0;
    while k < 32 {
        if a & (1 << (31 - k)) != 0 {
            p ^= b;
        }
        b = if b & 1 == 1 { (b >> 1) ^ POLY } else { b >> 1 };
        k += 1;
    }
    p
}

/// How many powers [`POWERS`] holds: a length below 2^64 bytes is below
/// 2^67 bits, so x^(2^k) for k from 0 to 66.
const POWER_COUNT: u32 = 67;

/// `POWERS[k]` is x^(2^k) modulo the polynomial, reflected.
static POWERS: [u32; ix(POWER_COUNT)] = powers();

/// Builds [`POWERS`], at compile time.
const fn powers() -> [u32; ix(POWER_COUNT)] {
    let mut t = [0u32; ix(POWER_COUNT)];
    // x^1, reflected.
    let mut p: u32 = 1 << 30;
    let mut k: u32 = 0;
    while k < POWER_COUNT {
        t[ix(k)] = p;
        p = mul(p, p);
        k += 1;
    }
    t
}

/// The CRC-32/IEEE of `a` then `b`, given `crc_a`, the CRC of `a`, `crc_b`,
/// the CRC of `b`, and `len_b`, the length of `b` in bytes. It reads no
/// byte: its cost is one product for each bit set in `len_b`, and one more.
#[must_use]
pub fn combine(crc_a: u32, crc_b: u32, len_b: u64) -> u32 {
    // x^(8 len_b), reflected: start at x^0 and take x^(2^k) for each bit of
    // len_b, a byte being x^8 = x^(2^3).
    let mut shift: u32 = 1 << 31;
    let mut n = len_b;
    let mut k: u32 = 3;
    while n != 0 {
        if n & 1 == 1 {
            shift = mul(POWERS[ix(k)], shift);
        }
        n >>= 1;
        k += 1;
    }
    mul(shift, crc_a) ^ crc_b
}
