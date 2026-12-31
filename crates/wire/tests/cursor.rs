//! A reader's place (SHAPES 3.3), read strictly: slots and a place in a
//! group's log read back what was written, and each refusal is by name and
//! leaves the reader where it was.

use wire::cursor::{put_place, put_slots, Empty, Place};
use wire::num::{put_u16, put_varint};
use wire::version::put_position;
use wire::{Reader, Refused, Version};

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

/// A place in a group's log reads back, and names its next entry: the one
/// after an entry read whole, else the entry itself. A count beside index 0
/// is no place.
#[test]
fn a_place_in_a_group_s_log_reads_back_and_names_its_next_entry() {
    for (at, count, next) in [(v(0, 0), 0, 1), (v(0, 7), 0, 8), (v(3, 1 << 40), 2, 1 << 40)] {
        let p = Place { at, count };
        let mut out = Vec::new();
        put_place(&mut out, p);
        let mut r = Reader::new(&out);
        assert_eq!((r.place(), p.next()), (Ok(p), next));
        assert!(r.is_done());
    }
    for (bytes, why) in [
        (&[0, 0, 1][..], Refused::BadCount),
        (&[0, 7], Refused::PastEnd),
        (&[0x80, 0x80, 4, 7, 0], Refused::EpochTooBig),
    ] {
        let mut r = Reader::new(bytes);
        assert_eq!((r.place(), r.rest()), (Err(why), bytes));
    }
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
}
