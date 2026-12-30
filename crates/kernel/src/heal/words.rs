//! Healing's table of each machine's word (spec/HEAL.md 2.13, 2.14): what
//! each machine said of itself, by server number, kept beside the table of
//! machines. A pick and an add take only a machine that can run one of the
//! resource's allowed code hashes and speaks the group's version; a raise
//! of a version or a fold waits for every copy to say it.

use alloc::vec::Vec;

use wire::num::ix;

/// What each machine said, by server number: its code hashes, from its
/// `HELLO` and from each directory listing; when a listing last named it;
/// and the versions and folds its `HELLO` of the life it runs now said.
#[derive(Clone, Debug, Default)]
pub struct Words {
    /// One a machine.
    rows: Vec<Word>,
    /// When a listing last named each machine: [`NEVER`] for one no
    /// listing named, and no entry past the last machine one named. Kept
    /// apart from the rows, so that a pick's and a dial's walk, which reads
    /// it for every machine of the table, reads one word a machine at most:
    /// kept in the rows, those walks took 10 to 30 % longer at 100 and
    /// 1,000 machines (`tests/heal_speed.rs`).
    listed: Vec<u64>,
}

/// What one machine said, but when a listing named it.
#[derive(Clone, Debug)]
struct Word {
    /// The code hashes it can run, 16 bytes each, back to back.
    hashes: Vec<u8>,
    /// Whether it said its versions since its link last closed.
    said: bool,
    lowest: u8,
    highest: u8,
    folds: Vec<(u64, u64)>,
}

/// The time of a listing that never named a machine.
const NEVER: u64 = u64::MAX;

impl Words {
    /// A table that knows no machine's word.
    #[must_use]
    pub fn new() -> Words {
        Words::default()
    }

    /// Machine `n`'s row, made empty if it has none.
    fn row(&mut self, n: u32) -> &mut Word {
        if self.rows.len() <= ix(n) {
            let empty = || Word { hashes: Vec::new(), said: false, lowest: 0, highest: 0, folds: Vec::new() };
            self.rows.resize_with(ix(n) + 1, empty);
        }
        &mut self.rows[ix(n)]
    }

    /// Machine `n` said it can run `hashes`, 16 bytes each, back to back:
    /// they replace what it said before.
    pub fn said(&mut self, n: u32, hashes: &[u8]) {
        let row = &mut self.row(n).hashes;
        row.clear();
        row.extend_from_slice(hashes);
    }

    /// A directory's listing named machine `n` at `now`, saying it can run
    /// `hashes`, 16 bytes each, back to back: they replace what it said
    /// before.
    pub fn listed(&mut self, n: u32, hashes: &[u8], now: u64) {
        self.said(n, hashes);
        if self.listed.len() <= ix(n) {
            self.listed.resize(ix(n) + 1, NEVER);
        }
        self.listed[ix(n)] = now;
    }

    /// When a directory's listing last named machine `n`; none for one no
    /// listing named.
    #[must_use]
    pub fn listed_at(&self, n: u32) -> Option<u64> {
        self.listed.get(ix(n)).copied().filter(|&at| at != NEVER)
    }

    /// Whether machine `n` said it can run one of `allowed`, 16 bytes
    /// each, back to back. False for a machine that said nothing; true
    /// for every machine when `allowed` is empty, which allows every build
    /// (spec/HEAL.md 2.4, "With no directory").
    #[must_use]
    pub fn runs(&self, n: u32, allowed: &[u8]) -> bool {
        // Compared as arrays of 16 bytes, two words, not as slices, which
        // would call `memcmp` for each.
        let allowed = allowed.as_chunks::<16>().0;
        allowed.is_empty()
            || self.rows.get(ix(n)).is_some_and(|w| w.hashes.as_chunks::<16>().0.iter().any(|h| allowed.contains(h)))
    }

    /// Machine `n`'s `HELLO` of the life it runs now said it speaks
    /// resource versions `lowest` to `highest` and runs the fold versions
    /// `folds` (HEAL 2.14): they replace what it said before.
    pub fn spoke(&mut self, n: u32, lowest: u8, highest: u8, folds: &[(u64, u64)]) {
        let w = self.row(n);
        w.said = true;
        w.lowest = lowest;
        w.highest = highest;
        w.folds.clear();
        w.folds.extend_from_slice(folds);
    }

    /// Machine `n`'s link closed: what it said of its versions is
    /// forgotten, so a copy that is down holds a raise (HEAL 2.14, the
    /// format model's `now`).
    pub fn down(&mut self, n: u32) {
        if let Some(w) = self.rows.get_mut(ix(n)) {
            w.said = false;
        }
    }

    /// Whether machine `n` said, since its link last opened, that it
    /// speaks resource version `v`; version 0 every machine speaks.
    #[must_use]
    pub fn speaks(&self, n: u32, v: u8) -> bool {
        v == 0 || self.rows.get(ix(n)).is_some_and(|w| w.said && w.lowest <= v && v <= w.highest)
    }

    /// Whether machine `n` said, since its link last opened, that it runs
    /// fold version `pair`.
    #[must_use]
    pub fn folds(&self, n: u32, pair: (u64, u64)) -> bool {
        self.rows.get(ix(n)).is_some_and(|w| w.said && w.folds.contains(&pair))
    }

    /// The room its lists hold, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.rows) + cap(&self.listed) + self.rows.iter().map(|w| cap(&w.hashes) + cap(&w.folds)).sum::<u64>()
    }
}
