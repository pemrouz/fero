//! The checksum: CRC-32/IEEE (SHAPES 1 `crc`), as a batch carries it over
//! its fields 1 to 9 (SHAPES 5.3 field 10, `batch-checksum.1`).
//!
//! CRC-32/IEEE is the reflected polynomial `0xedb88320`, started at all
//! ones and inverted at the end. Its check value: the CRC of the ASCII
//! bytes `123456789` is `0xcbf43926`.
//!
//! The form is slice-by-8: eight tables of 256 words, built at compile time,
//! read eight bytes a step, in safe Rust. On a 60-byte record it took about
//! a quarter of the time of a byte at a time, in a scratch measure made once
//! outside the repo, so provisional (the kernel's design, 3.7). A faster
//! form needs SIMD, so `unsafe` or an outside crate, and this crate takes
//! neither.

use crate::num::{ix, ix8};

/// The polynomial, reflected.
const POLY: u32 = 0xedb8_8320;

/// The eight tables. `TABLES[0]` is the byte-at-a-time table; `TABLES[k]`
/// is a byte's effect when `k` more bytes follow it in the step.
static TABLES: [[u32; 256]; 8] = tables();

/// Builds the tables, at compile time.
const fn tables() -> [[u32; 256]; 8] {
    let mut t = [[0u32; 256]; 8];
    let mut n: u32 = 0;
    while n < 256 {
        let mut c = n;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 == 1 { POLY ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[0][ix(n)] = c;
        n += 1;
    }
    let mut n: u32 = 0;
    while n < 256 {
        let mut k: u32 = 1;
        while k < 8 {
            let c = t[ix(k - 1)][ix(n)];
            t[ix(k)][ix(n)] = (c >> 8) ^ t[0][ix8(c.to_le_bytes()[0])];
            k += 1;
        }
        n += 1;
    }
    t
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
    let t = &TABLES;
    let mut c = !crc;
    let (steps, tail) = bytes.as_chunks::<8>();
    for &[b0, b1, b2, b3, b4, b5, b6, b7] in steps {
        let [l0, l1, l2, l3] = (c ^ u32::from_le_bytes([b0, b1, b2, b3])).to_le_bytes();
        c = t[7][ix8(l0)]
            ^ t[6][ix8(l1)]
            ^ t[5][ix8(l2)]
            ^ t[4][ix8(l3)]
            ^ t[3][ix8(b4)]
            ^ t[2][ix8(b5)]
            ^ t[1][ix8(b6)]
            ^ t[0][ix8(b7)];
    }
    for &b in tail {
        c = (c >> 8) ^ t[0][ix8(c.to_le_bytes()[0] ^ b)];
    }
    !c
}
