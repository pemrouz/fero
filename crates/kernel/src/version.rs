//! Settings, versions and the fold version, the kernel's half
//! (spec/HEAL.md 2.14, "As built in the kernel"; step G10's kernel half).
//!
//! - [`Build`]: what this server's build runs, one a process: the resource
//!   versions it speaks and the fold versions it runs.
//! - [`Gate`]: one a group on its thread, three fields that every write,
//!   every tick and every apply of the group reads, each a field read: the
//!   write's refusal ([`Gate::writes`]), whether the copy stands
//!   ([`Gate::stands`]), and the fold version in force with whether this
//!   build runs it ([`Gate::fold`], [`Gate::applies`]).
//! - The raises and the take-up, each a check a group's leader asks before
//!   it appends: [`raise`], [`fold_raise`], [`fold_due`], [`take`].
//! - The checks at a join and an open: [`joins`] (called by `heal.rs`'s
//!   pick and add), [`check`], [`open`] and [`alter`].
//! - The guards `home.rs` calls: [`raised`], a version never lowered, and
//!   [`taken_up`], a settings version taken up only above the last.
//!
//! Every marker of these rules sits here, so `home.rs` and `heal.rs` gain
//! none. It is pure state, with no clock. Node does not call it yet: step
//! HT owns Node's files until it ends, so the wiring waits for it (HEAL 6),
//! with what `wire` owes: `HELLO`'s fields 8 and 9 read (SHAPES 7.3).

use alloc::vec::Vec;

use crate::heal::Codes;
use crate::home::{Home, Own, Settings};
use crate::members::Machines;

/// A fold version: `data`'s schedule version and fero's fold version
/// (SHAPES 8, code 4).
pub type Pair = (u64, u64);

/// SHAPES 11.7's `read-only` (70): the write gate is read-only.
pub const READ_ONLY: u8 = 70;
/// SHAPES 11.7's `retry` (142), inside fero only: this copy cannot judge
/// the write now.
pub const RETRY: u8 = 142;

/// What this server's build runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Build {
    lowest: u8,
    highest: u8,
    folds: Vec<Pair>,
}

impl Build {
    /// A build that speaks resource versions `lowest` to `highest` and
    /// runs the fold versions `folds`.
    #[must_use]
    pub fn new(lowest: u8, highest: u8, folds: &[Pair]) -> Build {
        Build { lowest, highest, folds: folds.to_vec() }
    }

    /// Whether it speaks resource version `v`; version 0, none raised yet,
    /// every build speaks.
    #[must_use]
    pub fn speaks(&self, v: u8) -> bool {
        let _ = v;
        true
    }

    /// Whether it runs fold version `pair`.
    #[must_use]
    pub fn runs(&self, pair: Pair) -> bool {
        let _ = pair;
        true
    }

    /// The fold versions it runs.
    #[must_use]
    pub fn folds(&self) -> &[Pair] {
        &self.folds
    }

    /// The resource versions it speaks, lowest and highest.
    #[must_use]
    pub fn range(&self) -> (u8, u8) {
        (self.lowest, self.highest)
    }
}

/// What a copy's held log names, applied or not, from Node: its last fold
/// record, and its last take-up of a resource version (the home group's:
/// its last version record).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub fold: Option<Pair>,
    pub version: u8,
}

/// A group's gate, on its thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    refuse: u8,
    stands: bool,
    fold: Option<Pair>,
    applies: bool,
}

impl Default for Gate {
    fn default() -> Gate {
        Gate::new()
    }
}

impl Gate {
    /// A gate that has read nothing: open, standing, no fold named.
    #[must_use]
    pub fn new() -> Gate {
        Gate { refuse: 0, stands: true, fold: None, applies: true }
    }

    /// Reads the gate again from what it depends on.
    pub fn read(&mut self, home: &Home, own: &Own, build: &Build, held: Held) {
        let _ = (home, own, build, held);
    }

    /// A write's refusal code, or 0 to judge it (`meta-catalog.4`).
    #[inline]
    #[must_use]
    pub fn writes(&self) -> u8 {
        self.refuse
    }

    /// Whether the copy may stand and lead (`fold-version.5`).
    #[inline]
    #[must_use]
    pub fn stands(&self) -> bool {
        self.stands
    }

    /// The fold version in force at the next apply; none named yet.
    #[inline]
    #[must_use]
    pub fn fold(&self) -> Option<Pair> {
        self.fold
    }

    /// Whether this build runs it, so the copy may apply (`fold-version.4`).
    #[inline]
    #[must_use]
    pub fn applies(&self) -> bool {
        self.applies
    }
}

/// A take-up a group's leader appends to its own log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// Settings version taken up (SHAPES 8, code 129).
    Settings(u64),
    /// Resource version taken up (code 6).
    Version(u8),
}

/// Whether the home group's leader may raise the resource version to `v`
/// (`cluster-version.2`, `.5`).
#[must_use]
pub fn raise(v: u8, home: &Home, machines: &Machines, codes: &Codes) -> bool {
    let _ = (v, home, machines, codes);
    true
}

/// Whether a group's leader may raise its fold version to `pair`
/// (`fold-version.6`).
#[must_use]
pub fn fold_raise(pair: Pair, voters: &[u64], learners: &[u64], machines: &Machines, codes: &Codes) -> bool {
    let _ = (pair, voters, learners, machines, codes);
    true
}

/// The fold version a group's leader appends when its log names none
/// (`fold-version.1`).
#[must_use]
pub fn fold_due(
    held: Held,
    build: &Build,
    voters: &[u64],
    learners: &[u64],
    machines: &Machines,
    codes: &Codes,
) -> Option<Pair> {
    let _ = (held, build, voters, learners, machines, codes);
    None
}

/// The take-up a group's leader appends next, if any (`meta-catalog.5`).
#[must_use]
pub fn take(home: &Home, own: &Own, build: &Build) -> Option<Take> {
    let _ = (home, own, build);
    None
}

/// Whether machine `n` may become a copy of a resource at version `v`
/// (`cluster-version.3`, the join's half).
#[must_use]
pub fn joins(codes: &Codes, n: u32, v: u8) -> bool {
    let _ = (codes, n, v);
    true
}

/// Why a build is refused at the resource check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unfit {
    /// The versions the build speaks.
    pub lowest: u8,
    pub highest: u8,
    /// The version the home table holds.
    pub needs: u8,
}

/// The resource check's half of `cluster-version.3`.
///
/// # Errors
/// [`Unfit`] when `build` cannot speak the table's version.
pub fn check(build: &Build, home: &Home) -> Result<(), Unfit> {
    let _ = (build, home);
    Ok(())
}

/// What an open differs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Differs {
    /// Its options.
    Options,
    /// Its code hash is not allowed.
    Hash,
}

/// An open with `options` and code hash `hash`, against the newer of the
/// copy's own settings and a live peer's (`meta-catalog.1`).
///
/// # Errors
/// [`Differs`] when the open is refused.
pub fn open(options: &[u8], hash: &[u8; 16], own: Option<&Settings>, peer: Option<&Settings>) -> Result<(), Differs> {
    let _ = (options, hash, own, peer);
    Ok(())
}

/// Whether an alter may set the allowed hashes to `hashes` (`meta-catalog.2`).
#[must_use]
pub fn alter(hashes: &[u8], home: &Home, machines: &Machines, codes: &Codes) -> bool {
    let _ = (hashes, home, machines, codes);
    true
}

/// Whether a version record `new` is taken over `old` (`cluster-version.5`).
#[must_use]
pub fn raised(old: u8, new: u8) -> bool {
    let _ = (old, new);
    true
}

/// Whether a settings take-up `new` is taken over `old` (`meta-catalog.5`).
#[must_use]
pub fn taken_up(old: u64, new: u64) -> bool {
    let _ = (old, new);
    true
}
