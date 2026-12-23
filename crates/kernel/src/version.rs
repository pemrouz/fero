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
//!   it appends: [`raise`] (its answer, [`Raise`], names the copy a raise
//!   waits on), [`fold_raise`], [`fold_due`], [`take`].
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

use rule::rule;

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
        v == 0 || (self.lowest <= v && v <= self.highest)
    }

    /// Whether it runs fold version `pair`.
    #[must_use]
    pub fn runs(&self, pair: Pair) -> bool {
        self.folds.contains(&pair)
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
/// record, its last take-up of a resource version (the home group's: its
/// last version record), and its last take-up of a settings version (0
/// for none; the home group takes none up).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub fold: Option<Pair>,
    pub version: u8,
    pub settings: u64,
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
    ///
    /// The version in force in a group is the one its own log took up
    /// (the home group's: its own version record, which the home table
    /// holds), and its held log may name a later one not yet applied; the
    /// fold in force at the next apply is the group's applied fold record.
    pub fn read(&mut self, home: &Home, own: &Own, build: &Build, held: Held) {
        let taken = if own.group() == 0 { home.version() } else { own.version().map_or(0, |(v, _)| v) };
        let named = taken.max(held.version);
        let fold = held.fold.or(own.fold().map(|f| (f.schedule, f.fold)));
        // The format model's `rtake`: a write is judged by the version the
        // group took up, not by the home table's, which can lag.
        let writes = build.speaks(named) && fold.is_none_or(|p| build.runs(p));
        // `fold-version.5` and the format model's `stand`: a copy whose
        // build cannot run what its own logs name, the home log's version
        // among them, does not stand. Off, it stands.
        self.stands = rule!("fold-version.5", writes && build.speaks(home.version()), off = true);
        // The settings the group took up past the home table's, or holds
        // taken up and not yet applied, or a version, mean the table lags:
        // the gate it would read is not yet known, so the write waits.
        let set = home.settings().map_or(0, |s| s.version);
        let settings = own.settings().map_or(0, |(v, _)| v).max(held.settings);
        let lags = settings > set || taken > home.version();
        let shut = home.settings().is_some_and(|s| s.read_only);
        self.refuse = if !self.stands || lags {
            RETRY
        } else if rule!("meta-catalog.4", shut, off = false) {
            // `meta-catalog.4`: while the write gate is read-only, every
            // group refuses every write, with the reason. Off, it judges.
            READ_ONLY
        } else {
            0
        };
        self.fold = own.fold().map(|f| (f.schedule, f.fold));
        // `fold-version.4`: a copy never folds an entry under another
        // version than the one in force, so it applies only under one its
        // build runs. Off, it applies under any.
        self.applies = rule!("fold-version.4", self.fold.is_none_or(|p| build.runs(p)), off = true);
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

/// A raise's answer ([`raise`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raise {
    /// It may go.
    Goes,
    /// The version is not above the one in force (`cluster-version.5`).
    Low,
    /// This copy, by its peer id, the first one met, has not said it speaks
    /// the version (`cluster-version.2`): health can name it.
    Waits(u64),
}

impl Raise {
    /// Whether the raise may go.
    #[inline]
    #[must_use]
    pub fn goes(self) -> bool {
        self == Raise::Goes
    }
}

/// Whether the home group's leader may raise the resource version to `v`
/// (`cluster-version.2`, `.5`), and if not, why.
#[must_use]
///
/// Every copy in every group's config, as the home table's records name
/// them, voters and learners, must have said by a `HELLO` of the life it
/// runs now that it speaks `v`: a copy that is down has said nothing
/// (`Codes::down`), so it holds the raise (the format model's `now`). The
/// first copy that has not is the answer, found by the walk the check
/// makes anyway.
pub fn raise(v: u8, home: &Home, machines: &Machines, codes: &Codes) -> Raise {
    // `cluster-version.5`: a version is never raised to or below the one
    // in force. Off, it may be.
    if !rule!("cluster-version.5", v > home.version(), off = true) {
        return Raise::Low;
    }
    let silent = home.groups().find_map(|(_, r)| {
        r.voters.iter().chain(r.learners).copied().find(|&p| !machines.server(p).is_some_and(|n| codes.speaks(n, v)))
    });
    // `cluster-version.2`: only once every copy speaks it. Off, at once.
    match rule!("cluster-version.2", silent, off = None) {
        Some(p) => Raise::Waits(p),
        None => Raise::Goes,
    }
}

/// Whether a group's leader may raise its fold version to `pair`
/// (`fold-version.6`).
#[must_use]
pub fn fold_raise(pair: Pair, voters: &[u64], learners: &[u64], machines: &Machines, codes: &Codes) -> bool {
    // `fold-version.6`: only once every copy in the config, voters and
    // learners, said by a `HELLO` of its life now that it runs it. Off, at
    // once.
    rule!("fold-version.6", every(pair, voters, learners, machines, codes), off = true)
}

/// Whether every copy of a config said it runs `pair`.
fn every(pair: Pair, voters: &[u64], learners: &[u64], machines: &Machines, codes: &Codes) -> bool {
    voters.iter().chain(learners).all(|&p| machines.server(p).is_some_and(|n| codes.folds(n, pair)))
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
    if held.fold.is_some() {
        return None;
    }
    // `fold-version.1`: each group's log names the fold version in force,
    // the highest this build and every copy of its config run. Off, it
    // names none.
    let pick = build.folds.iter().copied().filter(|&p| every(p, voters, learners, machines, codes)).max();
    rule!("fold-version.1", pick, off = None)
}

/// The take-up a group's leader appends next, if any (`meta-catalog.5`),
/// for a group whose own config is `voters` and `learners`.
#[must_use]
///
/// The home table holds only what the home log committed, so a take-up is
/// of a committed record; the settings go first, then the version, which
/// is taken up only under a leader whose build speaks it (the format
/// model's `rtake`) and once every copy of the group's own config said by
/// a `HELLO` of its life now that it speaks it, as a raise counts them: a
/// copy the home table's record did not name yet holds it. The home group
/// takes nothing up: its own records are in force once applied.
pub fn take(
    home: &Home,
    own: &Own,
    build: &Build,
    voters: &[u64],
    learners: &[u64],
    machines: &Machines,
    codes: &Codes,
) -> Option<Take> {
    // `meta-catalog.5`: each group takes up a settings version, and a
    // raised version, by an entry in its own log. Off, it takes none up.
    if own.group() == 0 || !rule!("meta-catalog.5", true, off = false) {
        return None;
    }
    let set = home.settings().map_or(0, |s| s.version);
    if set > own.settings().map_or(0, |(v, _)| v) {
        return Some(Take::Settings(set));
    }
    let v = home.version();
    (v > own.version().map_or(0, |(x, _)| x)
        && build.speaks(v)
        && voters.iter().chain(learners).all(|&p| machines.server(p).is_some_and(|n| codes.speaks(n, v))))
    .then_some(Take::Version(v))
}

/// Whether machine `n` may become a copy of a group whose own records are
/// `own` (`cluster-version.3`, the join's half): it must speak the
/// group's version, the higher of the home table's and the group's own
/// take-up, since the table can lag the group.
#[must_use]
pub fn joins(codes: &Codes, n: u32, home: &Home, own: &Own) -> bool {
    let v = home.version().max(own.version().map_or(0, |(x, _)| x));
    // `cluster-version.3`: a server that cannot speak the resource's
    // version is refused as a copy. Off, any is taken. Row 0 is this
    // server, whose own build the resource check holds.
    rule!("cluster-version.3", n == 0 || codes.speaks(n, v), off = true)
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
    let needs = home.version();
    if rule!("cluster-version.3", build.speaks(needs), off = true) {
        Ok(())
    } else {
        Err(Unfit { lowest: build.lowest, highest: build.highest, needs })
    }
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
///
/// The newer record is the one checked (the format model's `peerset`): a
/// copy that was down while an alter added a hash reads the old record
/// in its own home log. An alter is in progress while the record allows
/// more than one hash, and then an open whose hash it allows is taken
/// whatever its options.
pub fn open(options: &[u8], hash: &[u8; 16], own: Option<&Settings>, peer: Option<&Settings>) -> Result<(), Differs> {
    let s = match (own, peer) {
        (Some(a), Some(b)) => {
            if b.version > a.version {
                b
            } else {
                a
            }
        }
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => return Ok(()),
    };
    let allowed = s.hashes.as_chunks::<16>().0;
    // `meta-catalog.1`: a later open whose options differ from the
    // settings record is refused, unless an alter in progress allows its
    // code hash. Off, any open is taken.
    if !rule!("meta-catalog.1", allowed.contains(hash), off = true) {
        return Err(Differs::Hash);
    }
    if options == s.options.as_slice() || allowed.len() > 1 || !rule!("meta-catalog.1", true, off = false) {
        Ok(())
    } else {
        Err(Differs::Options)
    }
}

/// Whether an alter may set the allowed hashes to `hashes` (`meta-catalog.2`).
#[must_use]
///
/// Every copy in every group's config must have said it runs a hash of
/// the new list, so a roll adds the new hash first and drops the old one
/// only after every copy runs the new.
pub fn alter(hashes: &[u8], home: &Home, machines: &Machines, codes: &Codes) -> bool {
    // `meta-catalog.2`: off, any list is taken.
    rule!(
        "meta-catalog.2",
        home.groups().all(|(_, r)| {
            r.voters.iter().chain(r.learners).all(|&p| machines.server(p).is_some_and(|n| codes.runs(n, hashes)))
        }),
        off = true
    )
}

/// Whether a version record `new` is taken over `old` (`cluster-version.5`).
#[must_use]
pub fn raised(old: u8, new: u8) -> bool {
    // `cluster-version.5`: once raised, never lowered. Off, any is taken.
    rule!("cluster-version.5", new >= old, off = true)
}

/// Whether a settings take-up `new` is taken over `old` (`meta-catalog.5`).
#[must_use]
pub fn taken_up(old: u64, new: u64) -> bool {
    // `meta-catalog.5`: a group takes up settings only above what it took.
    // Off, any is taken.
    rule!("meta-catalog.5", new > old, off = true)
}
