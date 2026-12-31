//! A cursor (SHAPES 3.3), read strictly: a whole cursor and its slots read
//! back what was written, and each refusal is by name and leaves the reader
//! where it was.

use wire::cursor::{put_cursor, put_slots, Empty, FORMAT};
use wire::num::{put_u16, put_varint};
use wire::version::put_position;
use wire::{Reader, Refused, Version};

const RES: [u8; 16] = [7; 16];

fn v(epoch: u32, seq: u64) -> Version {
    Version::new(epoch, seq).unwrap()
}

/// Fields 4 to 6 by hand: a count, then each slot and its position.
fn raw(count: u64, slots: &[(u16, Version)]) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint(&mut out, count);
    for &(slot, at) in slots {
        put_u16(&mut out, slot);
        put_position(&mut out, at);
    }
    out
}

/// A walk of slots compares by what is left to walk, as the crate's other
/// walks do: a run of two walked one step equals a fresh run of the one
/// slot it has left, and not a fresh run of both.
#[test]
fn a_walk_of_slots_compares_by_what_is_left() {
    let two = raw(2, &[(3, v(0, 7)), (9, v(1, 2))]);
    let mut walked = Reader::new(&two).slots(Empty::Refused).unwrap();
    assert_eq!(walked.next(), Some((3, v(0, 7))));
    let one = raw(1, &[(9, v(1, 2))]);
    let mut fresh = Reader::new(&one).slots(Empty::Refused).unwrap();
    assert_eq!(walked.left(), fresh.left());
    assert_eq!(walked, fresh);
    assert_ne!(walked, Reader::new(&two).slots(Empty::Refused).unwrap());
    assert_eq!(walked.next(), fresh.next());
    assert_eq!(walked, fresh);
}

#[test]
fn a_whole_cursor_reads_back_what_was_written() {
    let slots = [(0, v(0, 1)), (9, v(0, 0)), (4095, v(3, 9))];
    let mut c = Vec::new();
    put_cursor(&mut c, &RES, 2, &slots);
    assert_eq!(c[0], FORMAT);
    let mut r = Reader::new(&c);
    let read = r.cursor().unwrap();
    assert!(r.is_done());
    assert_eq!((read.resource, read.incarnation), (RES, 2));
    assert_eq!(read.slots.left(), 3);
    assert_eq!(read.slots.bytes(), &c[18..]);
    assert_eq!(read.slots.collect::<Vec<_>>(), slots);
    // The run of slots alone, as messages hold it.
    let mut run = Vec::new();
    put_slots(&mut run, &slots);
    assert_eq!(run, c[18..]);
    assert_eq!(Reader::new(&run).slots(Empty::Refused).unwrap().collect::<Vec<_>>(), slots);
}

#[test]
fn every_slot_once_reads_and_a_count_of_0_only_where_allowed() {
    let all: Vec<_> = (0..4096).map(|s| (s, v(0, u64::from(s)))).collect();
    let mut wide = Vec::new();
    put_slots(&mut wide, &all);
    let read = Reader::new(&wide).slots(Empty::Refused).unwrap();
    assert_eq!(read.left(), 4096);
    assert!(read.eq(all.iter().copied()));
    let none = raw(0, &[]);
    assert_eq!(Reader::new(&none).slots(Empty::Allowed).map(|s| s.left()), Ok(0));
    assert_eq!(Reader::new(&none).slots(Empty::Refused).map(|_| ()), Err(Refused::BadCursor));
    let mut c = Vec::new();
    put_cursor(&mut c, &RES, 2, &[]);
    assert_eq!(Reader::new(&c).cursor().map(|_| ()), Err(Refused::BadCursor));
}

#[test]
fn each_refusal_is_named_and_leaves_the_reader_where_it_was() {
    let cases = [
        (raw(4097, &[]), Refused::BadCursor),
        (raw(u64::MAX, &[]), Refused::BadCursor),
        (raw(2, &[(9, v(0, 1)), (3, v(0, 1))]), Refused::BadCursor),
        (raw(2, &[(3, v(0, 1)), (3, v(0, 2))]), Refused::BadCursor),
        (raw(1, &[(4096, v(0, 1))]), Refused::BadSlot),
        (raw(1, &[(u16::MAX, v(0, 1))]), Refused::BadSlot),
        (raw(2, &[(3, v(0, 1))]), Refused::PastEnd),
        (vec![0x80], Refused::PastEnd),
    ];
    for (bytes, why) in cases {
        let mut r = Reader::new(&bytes);
        assert_eq!(r.slots(Empty::Allowed).map(|_| ()), Err(why), "{bytes:02x?}");
        assert_eq!(r.rest(), &bytes[..]);
    }
    // A run's places: at most 16, said before a slot is read, as the client's reader says it.
    let places = |count| Reader::new(&raw(count, &[])).places().map(|_| ());
    assert_eq!((places(0), places(16), places(17)), (Ok(()), Err(Refused::PastEnd), Err(Refused::BadCursor)));
    // A position past 3.1's bound: an epoch past 16 bits.
    let mut far = raw(1, &[]);
    put_u16(&mut far, 1);
    put_varint(&mut far, 1 << 16);
    put_varint(&mut far, 0);
    assert_eq!(Reader::new(&far).slots(Empty::Refused).map(|_| ()), Err(Refused::EpochTooBig));
    // The whole cursor: a format other than 1; cut in its id.
    let mut c = Vec::new();
    put_cursor(&mut c, &RES, 2, &[(0, v(0, 1))]);
    for format in [0, 2, 255] {
        let mut bad = c.clone();
        bad[0] = format;
        let mut r = Reader::new(&bad);
        assert_eq!(r.cursor().map(|_| ()), Err(Refused::BadCode));
        assert_eq!(r.rest(), &bad[..]);
    }
    assert_eq!(Reader::new(&c[..10]).cursor().map(|_| ()), Err(Refused::PastEnd));
}
