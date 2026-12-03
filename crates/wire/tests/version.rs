//! A version (SHAPES 3.1 and 3.2): its number keeps the order, the split is
//! one constant, and what does not fit is refused by name.

use wire::num::put_varint;
use wire::version::{put_position, EPOCH_BITS, EPOCH_MAX, SEQ_BITS, SEQ_MAX};
use wire::{Reader, Refused, Version};

fn v(epoch: u32, seq: u64) -> Version {
    Version::new(epoch, seq).unwrap()
}

#[test]
fn the_split_is_the_draft_pick_16_and_47() {
    // SHAPES question 7 is the owner's; this pins the draft pick so that a
    // change to it is a change to this test too.
    assert_eq!((EPOCH_BITS, SEQ_BITS), (16, 47));
    assert_eq!(EPOCH_BITS + SEQ_BITS, 63);
    assert_eq!((EPOCH_MAX, SEQ_MAX), (0xffff, (1 << 47) - 1));
}

#[test]
fn the_number_puts_the_epoch_above_the_sequence() {
    assert_eq!(Version::ZERO, Version::default());
    assert_eq!(Version::ZERO.number(), 0);
    assert_eq!(v(0, 1).number(), 1);
    assert_eq!(v(0, SEQ_MAX).number(), (1 << 47) - 1);
    assert_eq!(v(1, 0).number(), 1 << 47);
    assert_eq!(v(EPOCH_MAX, SEQ_MAX).number(), (1 << 63) - 1);
    assert_eq!((v(3, 9).epoch(), v(3, 9).seq()), (3, 9));
}

#[test]
fn plain_less_than_on_numbers_is_the_order_of_versions() {
    let mut vs = Vec::new();
    for epoch in [0, 1, 2, 255, 256, EPOCH_MAX - 1, EPOCH_MAX] {
        for seq in [0, 1, 127, 128, 1 << 32, SEQ_MAX - 1, SEQ_MAX] {
            vs.push(v(epoch, seq));
        }
    }
    for a in &vs {
        for b in &vs {
            assert_eq!(a.cmp(b), a.number().cmp(&b.number()), "{a:?} and {b:?}");
        }
        assert_eq!(Version::from_number(a.number()), Ok(*a));
    }
}

#[test]
fn what_does_not_fit_the_split_is_refused_by_name() {
    assert_eq!(Version::new(EPOCH_MAX + 1, 0), Err(Refused::EpochTooBig));
    assert_eq!(Version::new(u32::MAX, 0), Err(Refused::EpochTooBig));
    assert_eq!(Version::new(0, SEQ_MAX + 1), Err(Refused::SeqTooBig));
    assert_eq!(Version::new(0, u64::MAX), Err(Refused::SeqTooBig));
    assert_eq!(Version::from_number(1 << 63), Err(Refused::NumberTooBig));
    assert_eq!(Version::from_number(u64::MAX), Err(Refused::NumberTooBig));
}

#[test]
fn positions_round_trip() {
    for (epoch, seq) in [(0, 0), (0, 1), (1, 300), (7, 1 << 40), (EPOCH_MAX, SEQ_MAX)] {
        let mut out = Vec::new();
        put_position(&mut out, v(epoch, seq));
        let mut r = Reader::new(&out);
        assert_eq!(r.position(), Ok(v(epoch, seq)));
        assert!(r.is_done());
    }
}

#[test]
fn a_position_past_the_split_is_refused_and_moves_nothing() {
    let cases = [
        (u64::from(EPOCH_MAX) + 1, 0, Refused::EpochTooBig),
        (u64::from(u32::MAX) + 1, 0, Refused::EpochTooBig),
        (0, SEQ_MAX + 1, Refused::SeqTooBig),
        (0, u64::MAX, Refused::SeqTooBig),
    ];
    for (epoch, seq, why) in cases {
        let mut bytes = Vec::new();
        put_varint(&mut bytes, epoch);
        put_varint(&mut bytes, seq);
        let mut r = Reader::new(&bytes);
        assert_eq!(r.position(), Err(why), "epoch {epoch}, sequence {seq}");
        assert_eq!(r.rest(), &bytes[..]);
    }
}

#[test]
fn a_position_cut_short_or_in_a_longer_form_is_refused_by_name() {
    let mut r = Reader::new(&[0x01]);
    assert_eq!(r.position(), Err(Refused::PastEnd));
    assert_eq!(r.rest(), [0x01]);
    assert_eq!(Reader::new(&[0x81, 0x00, 0x01]).position(), Err(Refused::LongVarint));
    assert_eq!(Reader::new(&[0x01, 0x80, 0x00]).position(), Err(Refused::LongVarint));
}
