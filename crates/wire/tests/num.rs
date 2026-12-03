//! Whole numbers (SHAPES 1) and the strict reader: round trips, every
//! length a varint can have, and each refusal by name.

use wire::num::{
    ix, ix8, len32, len64, put_int, put_u16, put_u32, put_u64, put_varint, unzigzag, varint_len, zigzag, VARINT_MAX,
};
use wire::{Reader, Refused};

fn varint(v: u64) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint(&mut out, v);
    out
}

/// Numbers at every edge a varint has: each power of two, one under it and
/// one over it, and the ends.
fn edges() -> Vec<u64> {
    let mut vs = vec![0, 1, u64::MAX, u64::MAX - 1];
    for k in 1..64 {
        let p = 1u64 << k;
        vs.extend([p - 1, p, p + 1]);
    }
    vs
}

#[test]
fn varints_round_trip_at_every_edge() {
    for v in edges() {
        let bytes = varint(v);
        assert_eq!(u64::try_from(bytes.len()).unwrap(), u64::from(varint_len(v)), "length of {v}");
        let mut r = Reader::new(&bytes);
        assert_eq!(r.varint(), Ok(v));
        assert!(r.is_done());
    }
}

#[test]
fn a_varint_takes_one_byte_a_seven_bits() {
    let lens: Vec<u32> = [0, 127, 128, 16_383, 16_384, (1 << 56) - 1, 1 << 56, (1 << 63) - 1, 1 << 63, u64::MAX]
        .into_iter()
        .map(varint_len)
        .collect();
    assert_eq!(lens, [1, 1, 2, 2, 3, 8, 9, 9, 10, 10]);
    assert_eq!(varint_len(u64::MAX), VARINT_MAX);
}

#[test]
fn every_longer_form_is_refused_by_name() {
    // Each number that fits in fewer than ten bytes, padded by one more
    // byte: its last byte gets "more", then a zero byte follows.
    for v in edges().into_iter().filter(|&v| varint_len(v) < VARINT_MAX) {
        let mut long = varint(v);
        *long.last_mut().unwrap() |= 0x80;
        long.push(0);
        assert_eq!(Reader::new(&long).varint(), Err(Refused::LongVarint), "{v} as {long:02x?}");
    }
    // Zero in every length from two to ten bytes.
    for n in 2..=10 {
        let mut zero = vec![0x80; n - 1];
        zero.push(0);
        assert_eq!(Reader::new(&zero).varint(), Err(Refused::LongVarint), "zero in {n} bytes");
    }
}

#[test]
fn a_varint_of_2_to_the_64_or_more_is_refused_by_name() {
    for last in [0x02, 0x03, 0x7f, 0x80, 0x81, 0xff] {
        let mut big = vec![0xff; 9];
        big.push(last);
        big.push(0x01);
        assert_eq!(Reader::new(&big).varint(), Err(Refused::BigVarint), "{big:02x?}");
    }
}

#[test]
fn a_varint_cut_short_is_refused_past_the_end() {
    assert_eq!(Reader::new(&[]).varint(), Err(Refused::PastEnd));
    for v in edges().into_iter().filter(|&v| v >= 0x80) {
        let bytes = varint(v);
        for cut in 0..bytes.len() {
            assert_eq!(Reader::new(&bytes[..cut]).varint(), Err(Refused::PastEnd), "{v} cut to {cut}");
        }
    }
}

#[test]
fn a_refused_read_leaves_the_reader_where_it_was() {
    let bytes = [0x05, 0x80, 0x80, 0x00];
    let mut r = Reader::new(&bytes);
    assert_eq!(r.varint(), Ok(5));
    assert_eq!(r.varint(), Err(Refused::LongVarint));
    assert_eq!(r.rest(), &bytes[1..]);
    assert_eq!(r.u32(), Err(Refused::PastEnd));
    assert_eq!(r.u64(), Err(Refused::PastEnd));
    assert_eq!(r.take(4), Err(Refused::PastEnd));
    assert_eq!(r.take(u64::MAX), Err(Refused::PastEnd));
    assert_eq!(r.rest(), &bytes[1..]);
    assert_eq!(r.left(), 3);
    assert_eq!(r.take(3), Ok(&bytes[1..]));
    assert!(r.is_done());
    assert_eq!(r.u8(), Err(Refused::PastEnd));
}

#[test]
fn fixed_ints_are_least_significant_byte_first() {
    let mut out = Vec::new();
    put_u16(&mut out, 0xbeef);
    put_u32(&mut out, 0xdead_beef);
    put_u64(&mut out, u64::MAX - 1);
    assert_eq!(out, [0xef, 0xbe, 0xef, 0xbe, 0xad, 0xde, 0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
    let mut r = Reader::new(&out);
    assert_eq!((r.u16(), r.u32(), r.u64()), (Ok(0xbeef), Ok(0xdead_beef), Ok(u64::MAX - 1)));
    assert!(r.is_done());
    assert_eq!(Reader::new(&out[..1]).u16(), Err(Refused::PastEnd));
    assert_eq!(Reader::new(&out[..3]).u32(), Err(Refused::PastEnd));
    assert_eq!(Reader::new(&out[..7]).u64(), Err(Refused::PastEnd));
}

#[test]
fn zigzag_keeps_small_numbers_of_either_sign_small() {
    let pairs = [(0, 0), (-1, 1), (1, 2), (-2, 3), (2, 4), (i64::MAX, u64::MAX - 1), (i64::MIN, u64::MAX)];
    for (n, z) in pairs {
        assert_eq!(zigzag(n), z, "zigzag({n})");
        assert_eq!(unzigzag(z), n, "unzigzag({z})");
    }
    assert_eq!(zigzag(i64::from(i32::MIN)), u64::from(u32::MAX));
    for v in edges() {
        assert_eq!(zigzag(unzigzag(v)), v);
        let n = unzigzag(v);
        let mut out = Vec::new();
        put_int(&mut out, n);
        assert_eq!(Reader::new(&out).int(), Ok(n));
    }
}

#[test]
fn the_bridge_loses_nothing() {
    const WORDS: u32 = 16;
    let place = [0u64; ix(WORDS)];
    assert_eq!(len64(&place), 16);
    assert_eq!(ix(u32::MAX), 4_294_967_295);
    assert_eq!(ix8(255), 255);
    assert_eq!(len32(&place), Some(16));
    assert_eq!(len32::<u8>(&[]), Some(0));
}

#[test]
fn since_gives_the_bytes_read_and_never_panics() {
    let bytes = [0x05, 0xac, 0x02, 0x07];
    let mut r = Reader::new(&bytes);
    let start = r;
    assert_eq!(r.since(start), []);
    assert_eq!(r.varint(), Ok(5));
    let mid = r;
    assert_eq!(r.varint(), Ok(300));
    assert_eq!(r.since(start), &bytes[..3]);
    assert_eq!(r.since(mid), &bytes[1..3]);
    // A refused read moves nothing, so it adds nothing.
    assert_eq!(r.u32(), Err(Refused::PastEnd));
    assert_eq!(r.since(mid), &bytes[1..3]);
    // A copy made after this reader gives no bytes.
    assert_eq!(start.since(r), []);
    // Readers over other bytes: still no panic.
    let other = [0u8; 9];
    assert!(Reader::new(&other).since(Reader::new(&bytes)).is_empty());
}
