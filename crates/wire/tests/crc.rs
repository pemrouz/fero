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

#[test]
fn a_crc_combines_from_two_parts_at_every_cut() {
    use wire::crc::combine;
    let bytes = noise(300, 13);
    for cut in 0..=bytes.len() {
        let (a, b) = bytes.split_at(cut);
        assert_eq!(combine(crc32(a), crc32(b), b.len() as u64), crc32(&bytes), "cut at {cut}");
    }
    let big = noise(1 << 20, 17);
    for cut in [0, 1, 7, 8, 4096, 65_537, (1 << 20) - 1, 1 << 20] {
        let (a, b) = big.split_at(cut);
        assert_eq!(combine(crc32(a), crc32(b), b.len() as u64), crc32(&big), "cut at {cut}");
    }
}

#[test]
fn a_crc_combines_over_many_parts_in_order() {
    use wire::crc::combine;
    let bytes = noise(1000, 19);
    let mut crc = 0;
    let mut start = 0;
    for (i, len) in [0usize, 3, 1, 8, 0, 64, 129, 255, 2, 300].into_iter().enumerate() {
        let part = &bytes[start..start + len];
        crc = combine(crc, crc32(part), part.len() as u64);
        start += len;
        assert_eq!(crc, crc32(&bytes[..start]), "after part {i}");
    }
}

#[test]
fn combining_with_nothing_changes_nothing() {
    use wire::crc::combine;
    for crc in [0, 1, 0xcbf4_3926, u32::MAX] {
        assert_eq!(combine(crc, 0, 0), crc);
    }
}

#[test]
fn a_long_length_moves_a_crc_as_its_parts_do() {
    use wire::crc::combine;
    // Against bytes: 2^24 zero bytes after "123456789", read whole.
    let mut long = b"123456789".to_vec();
    long.resize(9 + (1 << 24), 0);
    let zeros = crc32(&long[9..]);
    assert_eq!(combine(crc32(b"123456789"), zeros, 1 << 24), crc32(&long));
    // Past what a test can read: moving past m then n bytes is moving past
    // m + n, which reaches every power in the table, up to a length of
    // 2^64 - 1 bytes.
    let a = crc32(b"123456789");
    let lens = [1u64, 3, 1 << 32, (1 << 40) + 5, 1 << 62, (1 << 63) - 1];
    for &m in &lens {
        for &n in &lens {
            let Some(sum) = m.checked_add(n) else { continue };
            assert_eq!(combine(combine(a, 0, m), 0, n), combine(a, 0, sum), "{m} then {n}");
        }
    }
    assert_eq!(combine(combine(a, 0, 1 << 63), 0, (1 << 63) - 1), combine(a, 0, u64::MAX));
}

/// FNV-1a 64 a byte at a time, from its definition.
fn fnv_by_bytes(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3))
}

#[test]
fn the_one_pass_crc_and_fnv_equal_each_apart_at_every_cut() {
    // A local snapshot's writer carries a block's CRC and the digest on
    // over each row as it is written; the reader over each block. Both
    // must give the two hashes of the whole, wherever the bytes are cut.
    let b = noise(300, 11);
    for cut in 0..=b.len() {
        let (a, rest) = b.split_at(cut);
        let (crc, fnv) = wire::crc::update_fnv(0, 0xcbf2_9ce4_8422_2325, a);
        let (crc, fnv) = wire::crc::update_fnv(crc, fnv, rest);
        assert_eq!(crc, by_bits(&b), "cut {cut}");
        assert_eq!(fnv, fnv_by_bytes(&b), "cut {cut}");
        assert_eq!(fnv, wire::slot::fnv1a64(&b), "cut {cut}");
    }
}
