//! A region's long rows (`row-store.1`; ROWSTORE parts 2 and 4; DESIGN
//! 2.2): the bytes of a row whose key and value do not fit in its place's
//! 88 bytes, kept apart from the place, one buffer a row.
//!
//! A row's place names its buffer by number (word 3, `place.rs`). A buffer
//! a row no longer needs, because its value shrank back into the place,
//! goes on a free list with the room it had, so the next long row takes it
//! and needs no new heap block while it fits (CP1). The free list is last
//! in, first out: the same steps reuse the same buffers on every copy and
//! in every replay.
//!
//! A buffer given back twice, or read once given back, is a fault, and
//! panics: two rows would share one buffer.
//!
//! In slice 1b a long row is never edited where a reader may be reading:
//! its first edit in a window writes a new buffer, and the old one becomes
//! the window's saved copy (ROWSTORE part 2). That comes with the reader on
//! another thread (1b). In slice 1a a buffer is edited in place: before a
//! row's first edit in a window, the window copies its value's bytes into
//! its own saved copies (`window.rs`, step B8).

use alloc::vec::Vec;

use wire::num::{ix, len32};

/// One buffer, and whether the free list holds it.
#[derive(Debug, Default)]
struct Buffer {
    bytes: Vec<u8>,
    free: bool,
}

/// A region's long rows: buffers by number, and the free list.
#[derive(Debug, Default)]
pub struct Big {
    buffers: Vec<Buffer>,
    free: Vec<u32>,
}

impl Big {
    /// Its buffers' room in bytes, with their list's and the free list's,
    /// when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.buffers) + cap(&self.free) + self.buffers.iter().map(|b| cap(&b.bytes)).sum::<u64>()
    }

    /// No long row yet.
    #[must_use]
    pub fn new() -> Big {
        Big::default()
    }

    /// An empty buffer for a long row, by its number: the one last given
    /// back, with the room it had, or else a new one.
    ///
    /// # Panics
    /// Past 2^32 buffers, which no region reaches.
    pub fn take(&mut self) -> u32 {
        if let Some(n) = self.free.pop() {
            self.buffers[ix(n)].free = false;
            return n;
        }
        let n = len32(&self.buffers).expect("row-store.1: a region holds fewer than 2^32 long rows");
        self.buffers.push(Buffer::default());
        n
    }

    /// Gives buffer `n` back: it is emptied, keeps its room, and goes on
    /// the free list.
    ///
    /// # Panics
    /// If `n` was never taken, or is given back already.
    pub fn give(&mut self, n: u32) {
        let b = self.held_mut(n);
        b.bytes.clear();
        b.free = true;
        self.free.push(n);
    }

    /// The bytes of buffer `n`.
    ///
    /// # Panics
    /// If `n` was never taken, or is given back.
    #[must_use]
    pub fn bytes(&self, n: u32) -> &[u8] {
        match self.buffers.get(ix(n)) {
            Some(b) if !b.free => &b.bytes,
            _ => gone(n),
        }
    }

    /// Buffer `n`, to write.
    ///
    /// # Panics
    /// If `n` was never taken, or is given back.
    pub fn bytes_mut(&mut self, n: u32) -> &mut Vec<u8> {
        &mut self.held_mut(n).bytes
    }

    /// How many buffers rows hold now.
    #[must_use]
    pub fn held(&self) -> u32 {
        self.made() - self.spare()
    }

    /// How many buffers wait on the free list.
    #[must_use]
    pub fn spare(&self) -> u32 {
        len32(&self.free).unwrap_or(u32::MAX)
    }

    /// How many buffers were ever made: held and spare.
    #[must_use]
    pub fn made(&self) -> u32 {
        len32(&self.buffers).unwrap_or(u32::MAX)
    }

    fn held_mut(&mut self, n: u32) -> &mut Buffer {
        match self.buffers.get_mut(ix(n)) {
            Some(b) if !b.free => b,
            _ => gone(n),
        }
    }
}

/// The fault of a buffer no row holds.
fn gone(n: u32) -> ! {
    panic!("row-store.1: long row buffer {n} is held by no row")
}
