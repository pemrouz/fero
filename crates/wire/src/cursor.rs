//! A reader's place (SHAPES 3.3): one position per slot, or, a whole
//! resource's in one group, an entry of the group's log. A cursor's text is
//! the client's alone to read, so its head (format, resource, incarnation)
//! has no reader here.
//!
//! | # | Field | Bytes |
//! |---|---|---|
//! | 4 | count | `varint`, at most 4,096 |
//! | 5 | per slot: slot | `u16`, below 4,096 |
//! | 6 | per slot: position | as 3.1 |
//! | 8 | a group's place | a position as 3.1, then a count, `varint` |
//!
//! They stand inside messages (7.6): a `SUB`'s cursor and an `END`'s
//! earliest place, a `SNAP`'s place and a `DELTA`'s slots touched. The
//! slots are read with [`Reader::slots`], a group's place with
//! [`Reader::place`].
//!
//! **One legal form.** A count of at most 4,096; slots strictly rising, so
//! none twice, each below 4,096 ([`Refused::BadSlot`]); each position
//! within 3.1's bound ([`Refused::EpochTooBig`], [`Refused::SeqTooBig`]). A
//! count of 0 is legal only where a shape says so, as a `SUB`'s "from now":
//! the caller says whether it may be empty ([`Empty`]). A count past 4,096,
//! slots out of order and a count of 0 where none is allowed are refused as
//! [`Refused::BadCursor`]; a count of records beside index 0, which is no
//! entry's, as [`Refused::BadCount`].

use alloc::vec::Vec;

use crate::num::{put_u16, put_varint, Reader};
use crate::slot::SLOTS;
use crate::version::{put_position, Version};
use crate::Refused;

/// The most slots a call's answer names of those its run wrote.
pub const PLACES_MOST: u64 = 16;

/// Whether a run of slots may hold none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Empty {
    /// A count of 0 is legal: a `SUB`'s "from now".
    Allowed,
    /// At least one slot: a whole cursor, a `SNAP`'s place, an `END`'s
    /// earliest place and a `DELTA`'s slots touched.
    Refused,
}

/// Appends fields 4 to 6: the count, then each slot and its position, as
/// given. It writes what it is given; the strict read is the check.
pub fn put_slots(out: &mut Vec<u8>, slots: &[(u16, Version)]) {
    put_varint(out, crate::num::len64(slots));
    for &(slot, at) in slots {
        put_u16(out, slot);
        put_position(out, at);
    }
}

/// A place in a group's log (field 8): an entry, and how many of its
/// records were read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The log's epoch and the entry's index, written as a position is.
    pub at: Version,
    /// How many of the entry's records were read; 0 for all.
    pub count: u64,
}

impl Place {
    /// The index of the first entry not read whole.
    #[must_use]
    pub const fn next(&self) -> u64 {
        if self.count == 0 {
            self.at.seq() + 1
        } else {
            self.at.seq()
        }
    }
}

/// Appends a group's place: its position, then its count.
pub fn put_place(out: &mut Vec<u8>, p: Place) {
    put_position(out, p.at);
    put_varint(out, p.count);
}

/// Fields 4 to 6, read strictly, in place: a walk over the slots and their
/// positions. It is made only by [`Reader::slots`], so every entry reads.
#[derive(Clone, Copy, Debug)]
pub struct Slots<'a> {
    left: u64,
    r: Reader<'a>,
    bytes: &'a [u8],
}

/// Two walks are equal when the same entries, as the same bytes, are left,
/// as the other walks of this crate compare: where each walk began does
/// not count.
impl PartialEq for Slots<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.left == other.left && self.r.rest() == other.r.rest()
    }
}

impl Eq for Slots<'_> {}

impl<'a> Slots<'a> {
    /// No slot, where a place stands in their stead.
    pub(crate) const NONE: Slots<'static> = Slots { left: 0, r: Reader::new(&[]), bytes: &[] };

    /// How many entries are left to walk: all of them, for a run not walked.
    #[inline]
    #[must_use]
    pub const fn left(&self) -> u64 {
        self.left
    }

    /// The run's bytes, its count first, as they were read.
    #[inline]
    #[must_use]
    pub const fn bytes(&self) -> &'a [u8] {
        self.bytes
    }
}

impl Iterator for Slots<'_> {
    type Item = (u16, Version);

    fn next(&mut self) -> Option<(u16, Version)> {
        if self.left == 0 {
            return None;
        }
        // The run was read strictly, so this read gives an entry. Were it
        // ever to fail, the walk ends; it never panics.
        let mut r = self.r;
        match (r.u16(), r.position()) {
            (Ok(slot), Ok(at)) => {
                self.r = r;
                self.left -= 1;
                Some((slot, at))
            }
            _ => {
                self.left = 0;
                None
            }
        }
    }
}

impl<'a> Reader<'a> {
    /// Sixteen bytes as they stand: an `id16` (SHAPES 1), such as a
    /// resource or member id, or a `HELLO`'s nonce.
    ///
    /// # Errors
    /// [`Refused::PastEnd`] for fewer than 16 bytes.
    pub fn take16(&mut self) -> Result<[u8; 16], Refused> {
        let mut r = *self;
        let mut id = [0; 16];
        id.copy_from_slice(r.take(16)?);
        *self = r;
        Ok(id)
    }

    /// Fields 4 to 6 of a cursor: the count, then each slot and its
    /// position, in one legal form; `empty` says whether a count of 0 is.
    ///
    /// # Errors
    /// [`Refused::BadCursor`] for a count past 4,096, a count of 0 where
    /// none is allowed, or slots that do not strictly rise;
    /// [`Refused::BadSlot`] for a slot of 4,096 or more; and as
    /// [`Reader::varint`], [`Reader::u16`] and [`Reader::position`].
    pub fn slots(&mut self, empty: Empty) -> Result<Slots<'a>, Refused> {
        self.slots_to(empty, u64::from(SLOTS))
    }

    /// [`Reader::slots`] of at most `most`, the count refused before a slot is read.
    fn slots_to(&mut self, empty: Empty, most: u64) -> Result<Slots<'a>, Refused> {
        let mut r = *self;
        let count = r.varint()?;
        if count > most || (count == 0 && empty == Empty::Refused) {
            return Err(Refused::BadCursor);
        }
        let first = r;
        let mut last: Option<u16> = None;
        for _ in 0..count {
            let slot = r.u16()?;
            if slot >= SLOTS {
                return Err(Refused::BadSlot);
            }
            if last.is_some_and(|l| slot <= l) {
                return Err(Refused::BadCursor);
            }
            last = Some(slot);
            r.position()?;
        }
        let entries = Reader::new(r.since(first));
        let bytes = r.since(*self);
        *self = r;
        Ok(Slots { left: count, r: entries, bytes })
    }

    /// A run's places (SHAPES 7.5 field 15; 10.2 field 8): a slot list.
    ///
    /// # Errors
    /// [`Refused::BadCursor`] past [`PLACES_MOST`]; as [`Reader::slots`].
    pub fn places(&mut self) -> Result<Slots<'a>, Refused> {
        self.slots_to(Empty::Allowed, PLACES_MOST)
    }

    /// A group's place: a position, then a count.
    ///
    /// # Errors
    /// [`Refused::BadCount`] for a count beside index 0; and as
    /// [`Reader::position`] and [`Reader::varint`].
    pub fn place(&mut self) -> Result<Place, Refused> {
        let mut r = *self;
        let p = Place { at: r.position()?, count: r.varint()? };
        if p.count > 0 && p.at.seq() == 0 {
            return Err(Refused::BadCount);
        }
        *self = r;
        Ok(p)
    }
}
