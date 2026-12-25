//! A partition's slot (SHAPES 2): one of 4,096 fixed buckets of partitions.
//! A position never says its slot; the slot comes from the partition's hash,
//! so every client must route the same way, the TypeScript client included.
//!
//! The hash is FNV-1a 64 over the partition step's payload, with no tag and
//! no length: a text's UTF-8 bytes, or a number's `varint`. It starts at
//! `0xcbf29ce484222325` and, for each byte, takes the XOR with the byte and
//! multiplies by `0x100000001b3`, keeping the low 64 bits. The slot is the
//! hash masked by a power-of-two count less one: the low 12 bits for SHAPES's
//! 4,096 slots, so no division is needed; the low bit for the simulator's
//! runs of one group, which have 2.
//!
//! The page's check values: the text `café` (`63 61 66 c3 a9`) hashes to
//! `0x48e8823acfa40d89`, slot 3,465; the number 300 (`ac 02`) hashes to
//! `0x09865e07b60c288b`, slot 2,187.

/// How many slots a resource has.
pub const SLOTS: u16 = 4096;

/// The mask for [`SLOTS`]: the low 12 bits.
pub const SLOT_MASK: u16 = SLOTS - 1;

/// Where a resource's two groups split its slots: group 0 holds the slots
/// below, group 1 the rest (server/DESIGN.md 2.4).
pub const SPLIT: u16 = SLOTS / 2;

/// FNV-1a 64's start.
const FNV_START: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a 64's multiplier.
pub(crate) const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a 64 of `bytes`.
#[inline]
#[must_use]
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    fnv1a64_on(FNV_START, bytes)
}

/// FNV-1a 64 carried on from `h` over `bytes`: the hash of bytes before
/// them, then these, with nothing joined.
#[inline]
#[must_use]
pub fn fnv1a64_on(h: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(h, |h, &b| (h ^ u64::from(b)).wrapping_mul(FNV_PRIME))
}

/// The slot of a partition, from its step's payload: a text's UTF-8 bytes or
/// a number's `varint`, with no tag and no length. `mask` is a power-of-two
/// count of slots less one: [`SLOT_MASK`] for a resource, 1 for the
/// simulator's runs of one group.
#[inline]
#[must_use]
pub fn slot_of(payload: &[u8], mask: u16) -> u16 {
    let [b0, b1, ..] = fnv1a64(payload).to_le_bytes();
    u16::from_le_bytes([b0, b1]) & mask
}

/// The group of a resource's two that holds `slot`.
#[inline]
#[must_use]
pub fn slot_group(slot: u16) -> u16 {
    u16::from(slot >= SPLIT)
}

/// The group of a resource's two that holds a partition, from its step's
/// payload.
#[inline]
#[must_use]
pub fn part_group(payload: &[u8]) -> u16 {
    slot_group(slot_of(payload, SLOT_MASK))
}
