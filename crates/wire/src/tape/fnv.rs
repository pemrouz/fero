//! The digest (RECORDER 2.4): the kernel folds each step's effects into an
//! [`Fnv`], and puts it on the tape every so many inputs as kind 17, so a
//! replay can compare.

/// FNV-1a 64, running: the hash `slot` takes of a partition
/// ([`crate::slot::fnv1a64`]), fed a piece at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fnv(u64);

impl Fnv {
    /// The hash of no bytes.
    #[must_use]
    pub const fn new() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }

    /// Folds `bytes` in.
    pub fn fold(&mut self, bytes: &[u8]) {
        self.0 = bytes.iter().fold(self.0, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3));
    }

    /// Folds `v` in as its eight bytes, least significant first.
    pub fn fold_u64(&mut self, v: u64) {
        self.fold(&v.to_le_bytes());
    }

    /// The hash so far.
    #[must_use]
    pub const fn value(&self) -> u64 {
        self.0
    }
}

impl Default for Fnv {
    fn default() -> Self {
        Self::new()
    }
}
