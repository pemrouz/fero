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

#[test]
fn a_texts_bytes_are_read_and_refused_as_the_text_is() {
    // `text_bytes` checks a text without making a `str`: bytes all ASCII
    // pass at once, a short text by one masked word. It must read and
    // refuse exactly as `text` does: for every length around a word, with
    // a character of 2, 3 or 4 bytes or a byte that is no UTF-8 at every
    // place, and with any bytes after the text, which the masked word
    // loads and must not judge.
    let odd: [&[u8]; 9] = [
        b"",
        "\u{e9}".as_bytes(),
        "\u{20ac}".as_bytes(),
        "\u{1f600}".as_bytes(),
        "\u{feff}".as_bytes(),
        &[0x80],
        &[0xff],
        &[0xc3],
        &[0xe2, 0x82],
    ];
    let after: [&[u8]; 4] = [&[], &[0xff; 3], &[0xff; 9], b"plain ascii after"];
    let mut cases = 0u32;
    for len in 0..=20usize {
        for piece in odd {
            for at in 0..=len {
                let mut body = vec![b'a'; len];
                body.splice(at..at, piece.iter().copied());
                for tail in after {
                    let mut bytes = Vec::new();
                    wire::num::put_varint(&mut bytes, wire::num::len64(&body));
                    bytes.extend_from_slice(&body);
                    bytes.extend_from_slice(tail);
                    let (mut a, mut b) = (Reader::new(&bytes), Reader::new(&bytes));
                    let (text, raw) = (a.text(), b.text_bytes());
                    assert_eq!(text.map(str::as_bytes), raw, "{body:?} then {tail:?}");
                    assert_eq!(a.rest(), b.rest(), "{body:?} then {tail:?}");
                    assert_eq!(raw.is_ok(), core::str::from_utf8(&body).is_ok());
                    cases += 1;
                }
            }
        }
    }
    assert!(cases > 7_000);
    // A length past the bytes left, and a length in a long form, as `text`.
    for bytes in [&[5, b'a', b'b'][..], &[0x81, 0x00, b'a'], &[9, 0xff]] {
        let (mut a, mut b) = (Reader::new(bytes), Reader::new(bytes));
        assert_eq!(a.text().map(str::as_bytes), b.text_bytes());
        assert_eq!(b.rest(), bytes);
    }
}
