//! The checksum: CRC-32/IEEE, slice-by-8, against a byte-at-a-time form
//! written here from the algorithm's definition, and against published
//! values.

use wire::crc::{crc32, update};

/// CRC-32/IEEE a bit at a time: the definition, with no table.
fn by_bits(bytes: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in bytes {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/// Bytes from a fixed xorshift, so every run checks the same ones.
fn noise(n: usize, seed: u64) -> Vec<u8> {
    let mut x = seed | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x.to_le_bytes()[3]
        })
        .collect()
}

#[test]
fn the_check_value_of_123456789_is_cbf43926() {
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
}

#[test]
fn published_values_hold() {
    assert_eq!(crc32(b""), 0);
    assert_eq!(crc32(b"a"), 0xe8b7_be43);
    assert_eq!(crc32(b"abc"), 0x3524_41c2);
    assert_eq!(crc32(b"The quick brown fox jumps over the lazy dog"), 0x414f_a339);
}

#[test]
fn slice_by_8_equals_a_bit_at_a_time_at_every_length_and_start() {
    let bytes = noise(300, 7);
    for start in 0..9 {
        for end in start..bytes.len() {
            let b = &bytes[start..end];
            assert_eq!(crc32(b), by_bits(b), "bytes {start}..{end}");
        }
    }
    let big = noise(1 << 16, 11);
    assert_eq!(crc32(&big), by_bits(&big));
}

#[test]
fn a_crc_carries_on_over_more_bytes() {
    let bytes = noise(100, 3);
    for cut in 0..=bytes.len() {
        let (a, b) = bytes.split_at(cut);
        assert_eq!(update(crc32(a), b), crc32(&bytes), "cut at {cut}");
    }
}

#[test]
fn a_crc_sees_one_bit_changed_anywhere() {
    let bytes = noise(64, 5);
    let whole = crc32(&bytes);
    for i in 0..bytes.len() * 8 {
        let mut hit = bytes.clone();
        hit[i / 8] ^= 1 << (i % 8);
        assert_ne!(crc32(&hit), whole, "bit {i}");
    }
}
