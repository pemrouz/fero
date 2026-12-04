//! The kernel's place written as bytes, for the bench's PK8 only
//! (crates/kernel/DESIGN.md 2.3 and 5.6). Never shipped.
//!
//! The kernel holds a place as sixteen `u64` words, so that in slice 1b a
//! reader on another thread can read each word with no lock and no
//! `unsafe` (ROWSTORE part 2). Safe Rust reads a word's bytes only by
//! shifting them out, so words cost something on every key compare and
//! every value copy. PK8 times that cost: the same frame on this form,
//! where the place is 128 plain bytes, against the kernel's.
//!
//! Everything else is the kernel's, to keep the two forms like for like:
//! the same layout (the facts in bytes 0 to 39, as words 0 to 4; the key
//! and, when they fit, the value in bytes 40 to 127), the same long rows
//! (`kernel::Big`), the same chunk size, and the same code paths, written
//! line for line after `crates/kernel/src/place.rs` and `chunks.rs`. Only
//! the key compare and the value's copy read and write bytes in place of
//! words. The facts are read and written as little-endian numbers, which a
//! compiler makes one load or store, as for a word.
//!
//! It is a crate of its own so the bench calls both forms across a crate
//! line: the kernel's from `kernel`, this one from here. With no link-time
//! optimisation the compiler still inlines some of the kernel's small
//! functions into the bench on its own (`Place::word`, `here_applied`,
//! `set_applied`), and not their twins here, which read and write bytes.
//! So those twins, and the helpers they call, are marked `#[inline]`: the
//! two forms are then called alike, and PK8 compares like for like. The
//! bench's `calls.mjs` reads the calls each form's timed round makes in the
//! built bench and fails if they are not.

#![no_std]

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use kernel::chunks::{CHUNK, CHUNKS_MAX, CHUNK_BITS};
use kernel::Big;
use wire::Version;

/// Bytes of key and value a place holds itself.
pub const INLINE: usize = 88;

/// The longest key a place takes: its length has 24 bits in the facts.
pub const KEY_MAX: u32 = (1 << 24) - 1;

/// Where each fact sits: the kernel's words 0, 1, 3 and 4, as bytes.
const VA: usize = 0;
const VE: usize = 8;
const BIG: usize = 24;
const META: usize = 32;

/// Where the bytes of key and value start: the kernel's word 5.
const BYTES_AT: usize = 40;

/// The facts' flags: here applied, here at the log end, inline.
const PA: u64 = 1 << 56;
const PE: u64 = 1 << 57;
const IN: u64 = 1 << 58;

/// The facts' two lengths.
const VALUE_LEN: u64 = (1 << 32) - 1;
const KEY_SHIFT: u32 = 32;

/// One place: 128 bytes, two whole cache lines.
#[repr(C, align(128))]
#[derive(Clone, Copy, Debug)]
pub struct PlaceBytes {
    b: [u8; 128],
}

impl PlaceBytes {
    /// A place no key has been given.
    pub const EMPTY: PlaceBytes = PlaceBytes { b: [0; 128] };

    /// The eight bytes the kernel's word `k` covers, as a number, as the
    /// kernel's `Place::word`.
    ///
    /// # Panics
    /// If `k` is 16 or more.
    #[must_use]
    #[inline]
    pub fn word(&self, k: u32) -> u64 {
        self.word_at(k as usize * 8)
    }

    /// The version as applied.
    #[must_use]
    pub fn applied(&self) -> Version {
        version(self.word_at(VA))
    }

    /// The version at the log end.
    #[must_use]
    pub fn end(&self) -> Version {
        version(self.word_at(VE))
    }

    /// Whether the row is there, as applied.
    #[must_use]
    #[inline]
    pub fn here_applied(&self) -> bool {
        self.meta() & PA != 0
    }

    /// The key's length in bytes; 0 for a place no key has been given.
    #[must_use]
    pub fn key_len(&self) -> u32 {
        u32::try_from((self.meta() >> KEY_SHIFT) & u64::from(KEY_MAX)).unwrap_or(0)
    }

    /// The value's length in bytes.
    #[must_use]
    pub fn value_len(&self) -> u32 {
        u32::try_from(self.meta() & VALUE_LEN).unwrap_or(0)
    }

    /// The buffer of `Big` that holds a long row, or none for a row inline.
    #[must_use]
    pub fn big(&self) -> Option<u32> {
        let n = self.word_at(BIG);
        (n != 0).then(|| u32::try_from(n - 1).unwrap_or(u32::MAX))
    }

    /// Sets the version and the presence as applied.
    #[inline]
    pub fn set_applied(&mut self, v: Version, here: bool) {
        self.set_word(VA, v.number());
        self.set_flag(PA, here);
    }

    /// Sets the version and the presence at the log end.
    pub fn set_end(&mut self, v: Version, here: bool) {
        self.set_word(VE, v.number());
        self.set_flag(PE, here);
    }

    /// Gives this empty place to `key`, as the kernel's `Place::make`.
    ///
    /// # Panics
    /// As the kernel's.
    pub fn make(&mut self, big: &mut Big, key: &[u8], value: &[u8], applied: Version, end: (Version, bool)) {
        assert!(self.key_len() == 0, "row-store.1: a place is given to one key only, once");
        let klen = match u32::try_from(key.len()) {
            Ok(n) if (1..=KEY_MAX).contains(&n) => n,
            _ => panic!("row-store.1: a key is 1 to {KEY_MAX} bytes, not {}", key.len()),
        };
        let head = key.len().min(INLINE);
        self.b[BYTES_AT..BYTES_AT + head].copy_from_slice(&key[..head]);
        self.set_word(META, u64::from(klen) << KEY_SHIFT);
        if key.len() > INLINE {
            let n = big.take();
            big.bytes_mut(n).extend_from_slice(key);
            self.set_big(Some(n));
        }
        self.set_value(big, value);
        self.set_applied(applied, true);
        self.set_end(end.0, end.1);
    }

    /// Whether the place's key is `key`: its bytes compared as bytes.
    #[must_use]
    pub fn key_is(&self, big: &Big, key: &[u8]) -> bool {
        let klen = self.key_len() as usize;
        if klen != key.len() {
            return false;
        }
        let head = klen.min(INLINE);
        if self.b[BYTES_AT..BYTES_AT + head] != key[..head] {
            return false;
        }
        klen <= INLINE || self.big().is_some_and(|n| big.bytes(n)[INLINE..klen] == key[INLINE..])
    }

    /// The value's bytes, where they sit: no copy, unlike the kernel's.
    #[must_use]
    pub fn value<'a>(&'a self, big: &'a Big) -> &'a [u8] {
        let (klen, vlen) = (self.key_len() as usize, self.value_len() as usize);
        match self.big() {
            Some(n) => &big.bytes(n)[klen..klen + vlen],
            None => &self.b[BYTES_AT + klen..BYTES_AT + klen + vlen],
        }
    }

    /// Sets the whole value, keeping the key, as the kernel's
    /// `Place::set_value`.
    ///
    /// # Panics
    /// As the kernel's.
    pub fn set_value(&mut self, big: &mut Big, value: &[u8]) {
        let klen = self.key_len() as usize;
        assert!(klen != 0, "row-store.1: a value is set on a place that has a key");
        let vlen = u32::try_from(value.len()).expect("row-store.1: a value is under 2^32 bytes");
        if klen + value.len() <= INLINE {
            let at = BYTES_AT + klen;
            self.b[at..at + value.len()].copy_from_slice(value);
            if let Some(n) = self.big() {
                big.give(n);
                self.set_big(None);
            }
            self.set_word(META, self.meta() | IN);
        } else {
            let n = match self.big() {
                Some(n) => n,
                None => {
                    let n = big.take();
                    big.bytes_mut(n).extend_from_slice(&self.b[BYTES_AT..BYTES_AT + klen]);
                    self.set_big(Some(n));
                    n
                }
            };
            let b = big.bytes_mut(n);
            b.truncate(klen);
            b.extend_from_slice(value);
            self.set_word(META, self.meta() & !IN);
        }
        self.set_word(META, (self.meta() & !VALUE_LEN) | u64::from(vlen));
    }

    #[inline]
    fn word_at(&self, at: usize) -> u64 {
        let mut w = [0; 8];
        w.copy_from_slice(&self.b[at..at + 8]);
        u64::from_le_bytes(w)
    }

    #[inline]
    fn set_word(&mut self, at: usize, v: u64) {
        self.b[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }

    #[inline]
    fn meta(&self) -> u64 {
        self.word_at(META)
    }

    #[inline]
    fn set_flag(&mut self, flag: u64, on: bool) {
        let m = self.meta();
        self.set_word(META, if on { m | flag } else { m & !flag });
    }

    fn set_big(&mut self, n: Option<u32>) {
        self.set_word(BIG, n.map_or(0, |n| u64::from(n) + 1));
    }
}

/// The version a fact holds: always one a version wrote.
fn version(n: u64) -> Version {
    Version::from_number(n).expect("row-store.1: a place's version holds a version")
}

/// The resource's chunks of byte places, as the kernel's `Chunks`.
#[derive(Debug, Default)]
pub struct ChunksBytes {
    chunks: Vec<Box<[PlaceBytes]>>,
}

impl ChunksBytes {
    /// A list with no chunk yet.
    #[must_use]
    pub fn new() -> ChunksBytes {
        ChunksBytes::default()
    }

    /// The row number of place `at` in chunk `chunk`.
    #[must_use]
    pub const fn row(chunk: u32, at: u32) -> u32 {
        (chunk << CHUNK_BITS) | (at & (CHUNK - 1))
    }

    /// A new chunk of empty places, by its number.
    ///
    /// # Panics
    /// Past the kernel's most chunks.
    pub fn take(&mut self) -> u32 {
        let n = u32::try_from(self.chunks.len()).unwrap_or(u32::MAX);
        assert!(n < CHUNKS_MAX, "row-store.1: a resource holds at most {CHUNKS_MAX} chunks");
        self.chunks.push(vec![PlaceBytes::EMPTY; CHUNK as usize].into_boxed_slice());
        n
    }

    /// The place with row number `row`.
    ///
    /// # Panics
    /// If its chunk was never taken.
    #[must_use]
    pub fn place(&self, row: u32) -> &PlaceBytes {
        match self.chunks.get((row >> CHUNK_BITS) as usize) {
            Some(c) => &c[(row & (CHUNK - 1)) as usize],
            None => panic!("row-store.1: row {row} is in a chunk not taken"),
        }
    }

    /// The place with row number `row`, to write.
    ///
    /// # Panics
    /// If its chunk was never taken.
    pub fn place_mut(&mut self, row: u32) -> &mut PlaceBytes {
        match self.chunks.get_mut((row >> CHUNK_BITS) as usize) {
            Some(c) => &mut c[(row & (CHUNK - 1)) as usize],
            None => panic!("row-store.1: row {row} is in a chunk not taken"),
        }
    }
}

/// A region's share of the byte chunks, as the kernel's `Share`.
#[derive(Debug, Default)]
pub struct ShareBytes {
    mine: Vec<u32>,
    given: u32,
}

impl ShareBytes {
    /// A share with no chunk yet.
    #[must_use]
    pub fn new() -> ShareBytes {
        ShareBytes::default()
    }

    /// The row number of the region's next unused place.
    pub fn give(&mut self, chunks: &mut ChunksBytes) -> u32 {
        let k = self.given >> CHUNK_BITS;
        if k as usize == self.mine.len() {
            self.mine.push(chunks.take());
        }
        let row = ChunksBytes::row(self.mine[k as usize], self.given);
        self.given += 1;
        row
    }
}
