//! Runs of bytes and text (SHAPES 1): round trips, and each refusal by
//! name.

use wire::text::{put_bytes, put_text};
use wire::{Reader, Refused};

fn text(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_text(&mut out, s);
    out
}

#[test]
fn text_round_trips_and_keeps_a_leading_bom() {
    let long = "x".repeat(300);
    for s in ["", "a", "fero", "\u{feff}", "\u{feff}a", "caf\u{e9}", "\u{1f600} and \u{0}", long.as_str()] {
        let bytes = text(s);
        let mut r = Reader::new(&bytes);
        assert_eq!(r.text(), Ok(s), "{s:?}");
        assert!(r.is_done());
    }
    // The length counts bytes, not characters: 300 bytes take two.
    assert_eq!(&text(&long)[..2], [0xac, 0x02]);
    assert_eq!(text("caf\u{e9}")[0], 5);
}

#[test]
fn bytes_round_trip_and_are_not_read_as_text() {
    let all: Vec<u8> = (0..=255).collect();
    let mut out = Vec::new();
    put_bytes(&mut out, &all);
    put_bytes(&mut out, &[]);
    let mut r = Reader::new(&out);
    assert_eq!(r.bytes(), Ok(&all[..]));
    assert_eq!(r.bytes(), Ok(&[][..]));
    assert!(r.is_done());
    assert_eq!(Reader::new(&out).text(), Err(Refused::NotUtf8));
}

#[test]
fn text_that_is_not_utf8_is_refused_by_name() {
    // A lone continuation byte, a pair cut short, an overlong form, a
    // surrogate and a code point past U+10FFFF.
    let bad: [&[u8]; 5] = [&[0x80], &[0xc3], &[0xc0, 0x80], &[0xed, 0xa0, 0x80], &[0xf4, 0x90, 0x80, 0x80]];
    for b in bad {
        let mut bytes = Vec::new();
        put_bytes(&mut bytes, b);
        let mut r = Reader::new(&bytes);
        assert_eq!(r.text(), Err(Refused::NotUtf8), "{b:02x?}");
        assert_eq!(r.rest(), &bytes[..], "a refused read moved the reader");
    }
}

#[test]
fn a_run_cut_short_is_refused_past_the_end_and_moves_nothing() {
    let bytes = text("fero");
    for cut in 0..bytes.len() {
        let mut r = Reader::new(&bytes[..cut]);
        assert_eq!(r.text(), Err(Refused::PastEnd), "cut to {cut}");
        assert_eq!(r.rest(), &bytes[..cut]);
        assert_eq!(Reader::new(&bytes[..cut]).bytes(), Err(Refused::PastEnd));
    }
    // A length near 2^64 is past the end too, on either build.
    let huge = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01, 0x61];
    assert_eq!(Reader::new(&huge).bytes(), Err(Refused::PastEnd));
}

#[test]
fn a_length_not_in_its_shortest_form_is_refused_by_name() {
    let bytes = [0x84, 0x00, b'f', b'e', b'r', b'o'];
    assert_eq!(Reader::new(&bytes).text(), Err(Refused::LongVarint));
}
