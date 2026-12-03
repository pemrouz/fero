//! Every read is strict, over seeded random bytes: it never panics, a
//! refused read leaves the reader where it was, and an accepted read took
//! exactly the bytes the writer would give for what it read. So a value has
//! one legal form, and a strict decode shows bytes canonical (SHAPES 1).
//! The full fuzz loop over records and batches comes with them (the
//! kernel's design, 3.5 and step B11).

use wire::num::{put_int, put_u16, put_u32, put_u64, put_varint};
use wire::text::{put_bytes, put_text};
use wire::version::put_position;
use wire::{Reader, Refused};

/// A fixed xorshift, so every run reads the same bytes.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A byte, drawn often from the edges a varint and UTF-8 turn on.
    fn byte(&mut self) -> u8 {
        let x = self.next();
        let edges = [0x00, 0x01, 0x7f, 0x80, 0x81, 0xc3, 0xa9, 0xef, 0xff];
        if x.is_multiple_of(2) {
            edges[usize::try_from(x >> 8).unwrap() % edges.len()]
        } else {
            (x >> 16).to_le_bytes()[0]
        }
    }
}

/// Reads one field of kind `k` and, when it is accepted, writes what it read
/// again.
fn read_and_write(k: u64, r: &mut Reader<'_>) -> Result<Vec<u8>, Refused> {
    let mut out = Vec::new();
    match k {
        0 => put_varint(&mut out, r.varint()?),
        1 => put_int(&mut out, r.int()?),
        2 => out.push(r.u8()?),
        3 => put_u16(&mut out, r.u16()?),
        4 => put_u32(&mut out, r.u32()?),
        5 => put_u64(&mut out, r.u64()?),
        6 => put_bytes(&mut out, r.bytes()?),
        7 => put_text(&mut out, r.text()?),
        _ => put_position(&mut out, r.position()?),
    }
    Ok(out)
}

#[test]
fn random_bytes_are_read_strictly() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let mut accepted = [0u32; 9];
    for _ in 0..200_000 {
        let len = usize::try_from(rng.next() % 16).unwrap();
        let bytes: Vec<u8> = (0..len).map(|_| rng.byte()).collect();
        let k = rng.next() % 9;
        let mut r = Reader::new(&bytes);
        match read_and_write(k, &mut r) {
            Ok(again) => {
                let took = bytes.len() - r.rest().len();
                assert_eq!(again, bytes[..took], "kind {k} took {:02x?} from {bytes:02x?}", &bytes[..took]);
                accepted[usize::try_from(k).unwrap()] += 1;
            }
            Err(_) => assert_eq!(r.rest(), &bytes[..], "kind {k}: a refused read moved the reader"),
        }
    }
    // Each kind was accepted often enough for the check to mean something.
    assert!(accepted.iter().all(|&n| n > 1_000), "{accepted:?}");
}
