//! A version (SHAPES 3.1 and 3.2): a place in one slot's order, made of the
//! slot's epoch and its sequence. A version never names a group, so a slot
//! move breaks none.
//!
//! - **As bytes**, a position (3.1): the epoch as a `varint`, then the
//!   sequence as a `varint`.
//! - **As a number** (3.2 field 1): below 2^63, the epoch in the high bits
//!   and the sequence in the low bits, so plain `<` on numbers is the order
//!   of versions, across failovers, moves and restores.
//!
//! How the 63 bits split between the two is SHAPES question 7, which is the
//! owner's. The draft pick, 16 bits of epoch and 47 of sequence, is held
//! here as one constant, [`SEQ_BITS`], and nothing else repeats it. Change
//! it only when the owner answers. A version whose epoch or sequence does
//! not fit the split cannot be made, and a position that says one is refused
//! by name, so every version has its number.
//!
//! The version's text (3.2 fields 2 and 3) is not built here yet.

use alloc::vec::Vec;

use crate::num::{put_varint, Reader};
use crate::Refused;

/// How many low bits of a version's number hold the sequence. The epoch
/// takes the rest of the 63. SHAPES question 7, the owner's: the draft
/// pick is 47 here and 16 for the epoch. The 47 leave room for a mark,
/// which packs a sequence times 256 and needs sequences below 2^45 (3.2).
pub const SEQ_BITS: u32 = 47;

/// How many bits of a version's number hold the epoch: the rest of the 63.
pub const EPOCH_BITS: u32 = 63 - SEQ_BITS;

// The epoch is a `u32`, and has at least one bit.
const _: () = assert!(EPOCH_BITS >= 1 && EPOCH_BITS <= 32);

/// The largest sequence a version holds.
pub const SEQ_MAX: u64 = (1 << SEQ_BITS) - 1;

/// The largest epoch a version holds.
pub const EPOCH_MAX: u32 = u32::MAX >> (32 - EPOCH_BITS);

/// A version: a slot's epoch, then its sequence. Its order is the order of
/// its number. `Version::ZERO`, the default, is a key never written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    epoch: u32,
    seq: u64,
}

impl Version {
    /// Epoch 0, sequence 0: a key never written.
    pub const ZERO: Version = Version { epoch: 0, seq: 0 };

    /// The version at `epoch` and `seq`.
    ///
    /// # Errors
    /// [`Refused::EpochTooBig`] past [`EPOCH_MAX`], and
    /// [`Refused::SeqTooBig`] past [`SEQ_MAX`].
    #[inline]
    pub const fn new(epoch: u32, seq: u64) -> Result<Version, Refused> {
        if epoch > EPOCH_MAX {
            Err(Refused::EpochTooBig)
        } else if seq > SEQ_MAX {
            Err(Refused::SeqTooBig)
        } else {
            Ok(Version { epoch, seq })
        }
    }

    /// The slot's epoch.
    #[inline]
    #[must_use]
    pub const fn epoch(self) -> u32 {
        self.epoch
    }

    /// The slot's sequence.
    #[inline]
    #[must_use]
    pub const fn seq(self) -> u64 {
        self.seq
    }

    /// The version as one number below 2^63: the epoch in the high bits,
    /// the sequence in the low [`SEQ_BITS`].
    #[inline]
    #[must_use]
    pub const fn number(self) -> u64 {
        ((self.epoch as u64) << SEQ_BITS) | self.seq
    }

    /// The version a number says.
    ///
    /// # Errors
    /// [`Refused::NumberTooBig`] for a number of 2^63 or more.
    #[inline]
    pub fn from_number(n: u64) -> Result<Version, Refused> {
        if n >> 63 != 0 {
            return Err(Refused::NumberTooBig);
        }
        let epoch = u32::try_from(n >> SEQ_BITS).map_err(|_| Refused::EpochTooBig)?;
        Version::new(epoch, n & SEQ_MAX)
    }
}

/// Appends `v` as a position: its epoch, then its sequence, each a `varint`.
#[inline]
pub fn put_position(out: &mut Vec<u8>, v: Version) {
    put_varint(out, u64::from(v.epoch));
    put_varint(out, v.seq);
}

impl Reader<'_> {
    /// A position, as a version.
    ///
    /// # Errors
    /// As [`Reader::varint`] for each part, and [`Refused::EpochTooBig`] or
    /// [`Refused::SeqTooBig`] for a part past the split, which no version
    /// holds.
    #[inline]
    pub fn position(&mut self) -> Result<Version, Refused> {
        let mut r = *self;
        let epoch = r.varint()?;
        let seq = r.varint()?;
        let epoch = u32::try_from(epoch).map_err(|_| Refused::EpochTooBig)?;
        let v = Version::new(epoch, seq)?;
        *self = r;
        Ok(v)
    }
}
