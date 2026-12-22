//! Repair from a peer, the kernel's half (spec/HEAL.md 2.12, step G13's
//! kernel half): one [`Repair`] a copy of a group, which holds the copy's
//! bad batches and its unsure mark, says whether the copy may vote or
//! stand, and gives the repair's steps.
//!
//! A copy that reads a batch whose checksum fails **marks** it bad, by the
//! index and the term its row's head names (`disk-incarnation.1`). A copy
//! whose boot cut a bad row at the journal's very end is **unsure**: that
//! row may have held a committed batch (HEAL 2.12 item 1). A copy holding a
//! mark or the unsure mark grants no vote and does not stand (`par-repair.1`,
//! `.2`), and one that leads hands its group over (item 3). It asks every
//! other copy for each bad batch (`REPAIR`), again each `election.ms` until
//! it keeps an answer (item 6); a peer answers only when its own entry there
//! has the asked term, and only when its own copy is not marked (`.3`,
//! item 4, `.4`). An answer (`REPAIRED`) is kept only if its term is the
//! mark's and its batch's checksum passes, once (`.5`, item 2), as a repair
//! row of its own (item 5), and the mark clears only once that row is
//! flushed (`.6`). The unsure mark clears once the copy's commit lands on an
//! entry of its leader's term. A leader's append or snapshot that replaces
//! an entry takes its mark with it (item 6).
//!
//! It is pure state: each input is a method, time comes in as a number
//! (Node's steady clock, in milliseconds), and what it gives goes out in
//! [`Fx`], buffers the caller owns. Raft stays outside it: Node hands in
//! what its Raft says as plain numbers ([`Facts`]). Each message is
//! `wire::raft_heal`'s and each mark `wire::marks::Mark`; the one batch it
//! reads, a `REPAIRED`'s, it checks with `wire::batch::check` alone.
//!
//! A copy with no mark costs one field read for [`Repair::votes`],
//! [`Repair::stands`], [`Repair::appended`] and [`Repair::cut`], and its
//! [`Repair::due`] is [`NEVER`], so it takes no look.
//!
//! Node does not call it yet: step HT owns Node's files until it ends, so
//! the wiring waits for it (HEAL 6).
//!
//! This is its door: the types and the inputs, each giving nothing yet.
//! The rows (`tests/repairs/`) come first; the code comes next.

use alloc::vec::Vec;

use wire::batch;
use wire::marks::Mark;
use wire::num::len64;
use wire::raft_heal::{Message, Verb};

/// A time that never comes: a copy that asks nothing needs no look.
pub const NEVER: u64 = u64::MAX;

/// The repair's dials.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opts {
    /// `election.ms`: an ask with no answer goes again after it, and so
    /// does a leader's hand-over that has not ended.
    pub again_ms: u64,
    /// HEAL 7.3 item 15's seam. On, as the page writes it (2.12 item 4), a
    /// peer answers a `REPAIR` when its own entry there has the asked
    /// term; off, its commit must cover the index too, as `par-repair.3`'s
    /// words say.
    pub by_term: bool,
}

/// What the copy's Raft says, as plain numbers, at the input that reads
/// it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts<'a> {
    /// The term.
    pub term: u64,
    /// The leader it knows, by peer id; 0 for none.
    pub lead: u64,
    /// The commit index.
    pub commit: u64,
    /// The term of its own entry at the commit index.
    pub commit_term: u64,
    /// On a leader, each other voter's match, in the order of the voters
    /// [`Repair::copies`] was given. Read only to pick the voter a leader
    /// hands over to.
    pub matches: &'a [u64],
}

/// What the inputs gave, in buffers the caller owns.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fx {
    /// Each `REPAIR` to send: the peer, and the mark it names.
    pub asks: Vec<(u64, Mark)>,
    /// Each `REPAIRED` to send: the peer, and the mark it names; the batch
    /// is this copy's own entry's bytes at that index.
    pub answers: Vec<(u64, Mark)>,
    /// The marks' files are to be written again as [`Repair::marks`] and
    /// [`Repair::unsure`] say once the step ends; Node calls
    /// [`Repair::written`] once they are flushed.
    pub write: bool,
    /// The copy leads and holds a mark: hand the group to this voter.
    pub transfer: Option<u64>,
}

impl Fx {
    /// Empty effects.
    #[must_use]
    pub fn new() -> Fx {
        Fx::default()
    }

    /// Empties every buffer, keeping its room.
    pub fn clear(&mut self) {
        self.asks.clear();
        self.answers.clear();
        self.write = false;
        self.transfer = None;
    }

    /// The room its buffers hold, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.asks) + cap(&self.answers)
    }
}

/// What became of a `REPAIRED` taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// Kept: write a repair row naming this index and term, with the
    /// answer's batch as it came, and call [`Repair::flushed`] once it is
    /// flushed.
    Keep(Mark),
    /// No mark of this index waits for it: it came late, or was never
    /// asked for.
    Late,
    /// A good batch for this mark is kept already: it came twice.
    Doubled,
    /// Its term is not the mark's: another history's batch.
    Term,
    /// Its batch's checksum fails.
    Checksum,
    /// The message is not a `REPAIRED`.
    Other,
}

/// What a copy counted, for health.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// `REPAIR`s sent.
    pub asks: u64,
    /// `REPAIR`s answered.
    pub answered: u64,
    /// `REPAIR`s not answered.
    pub refused: u64,
    /// Answers kept.
    pub kept: u64,
    /// Answers dropped as late.
    pub late: u64,
    /// Answers dropped as doubled.
    pub doubled: u64,
    /// Answers dropped for another term.
    pub term: u64,
    /// Answers dropped for a checksum that fails.
    pub checksum: u64,
    /// Hand-overs given.
    pub transfers: u64,
}

/// One bad batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bad {
    /// Its index and term, from its row's head.
    mark: Mark,
    /// When its `REPAIR` next goes; [`NEVER`] once kept.
    next: u64,
    /// A good batch is kept: its repair row is written and not yet
    /// flushed.
    kept: bool,
}

/// One other copy of the group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Copy {
    /// Its peer id.
    peer: u64,
    /// A voter, not a learner.
    voter: bool,
}

/// One copy's bad batches, its unsure mark and the repair's steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repair {
    /// This copy's peer id.
    me: u64,
    opts: Opts,
    /// A mark or the unsure mark is held: the copy neither votes nor
    /// stands.
    held: bool,
    /// When the copy next needs a look.
    due: u64,
    /// The bad batches, the index rising.
    bad: Vec<Bad>,
    /// Boot cut a bad row at the journal's end, and no leader's append has
    /// since given the copy an entry of its term at the commit.
    unsure: bool,
    /// The other copies, voters then learners, each in the config's order.
    copies: Vec<Copy>,
    /// When a leader holding a mark next hands over; [`NEVER`].
    down: u64,
    /// The voter it handed to last; 0 for none.
    tried: u64,
    /// A write of the marks' files is in flight.
    writing: bool,
    /// The marks changed since that write was asked for.
    dirty: bool,
    counts: Counts,
}

impl Repair {
    /// The repair state of the copy whose peer id is `me`, holding no mark,
    /// with no other copy known.
    #[must_use]
    pub fn new(me: u64, opts: Opts) -> Repair {
        Repair {
            me,
            opts,
            held: false,
            due: NEVER,
            bad: Vec::new(),
            unsure: false,
            copies: Vec::new(),
            down: NEVER,
            tried: 0,
            writing: false,
            dirty: false,
            counts: Counts::default(),
        }
    }

    /// The group's copies, voters and learners, at each config change the
    /// copy applies, before boot's findings at its open. This copy is left
    /// out if named. The voters' order is the order of [`Facts::matches`].
    pub fn copies(&mut self, voters: &[u64], learners: &[u64]) {
        let me = self.me;
        self.copies.clear();
        self.copies.extend(voters.iter().filter(|&&p| p != me).map(|&peer| Copy { peer, voter: true }));
        self.copies.extend(learners.iter().filter(|&&p| p != me).map(|&peer| Copy { peer, voter: false }));
    }

    /// Whether the copy may grant a vote or a pre-vote.
    #[must_use]
    pub fn votes(&self) -> bool {
        true
    }

    /// Whether the copy may stand, by its own tick or a `TIMEOUT-NOW`.
    #[must_use]
    pub fn stands(&self) -> bool {
        true
    }

    /// When the copy next needs a look ([`Repair::look`]); [`NEVER`] while
    /// it asks nothing.
    #[must_use]
    pub fn due(&self) -> u64 {
        self.due
    }

    /// The lowest index held marked, kept or not; [`NEVER`] for none. Node
    /// applies only below it.
    #[must_use]
    pub fn first(&self) -> u64 {
        NEVER
    }

    /// Whether the copy is unsure.
    #[must_use]
    pub fn unsure(&self) -> bool {
        self.unsure
    }

    /// The marks held, the index rising: what the `bad` file holds once
    /// written.
    pub fn marks(&self) -> impl Iterator<Item = Mark> + '_ {
        self.bad.iter().map(|b| b.mark)
    }

    /// What the copy counted, for health.
    #[must_use]
    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// The room its lists hold, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.bad) + cap(&self.copies)
    }

    /// Boot's findings, at the copy's open: the bad batches it read below
    /// the tail (`found`), the marks the `bad` file names whose entry its
    /// log still holds with no repair row in its place (`filed`, the index
    /// rising), and whether the copy is unsure, which boot has flushed.
    pub fn boot(&mut self, now: u64, found: &[Mark], filed: &[Mark], unsure: bool, fx: &mut Fx) {
        let _ = (now, found, filed, unsure, fx, self.writing, self.dirty, self.down, self.tried, self.held);
    }

    /// A read-back found a bad batch while the copy runs.
    pub fn found(&mut self, now: u64, mark: Mark, f: &Facts<'_>, fx: &mut Fx) {
        let _ = (now, mark, f, fx);
    }

    /// A `REPAIR` asked of this copy, with its commit and the term of its
    /// own entry at the asked index (`None` when it holds none there).
    pub fn asked(&mut self, m: &Message<'_>, own: Option<u64>, commit: u64, fx: &mut Fx) {
        let _ = (m, own, commit, fx, self.opts.by_term);
    }

    /// A `REPAIRED` taken.
    pub fn repaired(&mut self, m: &Message<'_>, fx: &mut Fx) -> Taken {
        let _ = (fx, batch::check);
        match m.verb {
            Verb::Repaired { .. } => Taken::Late,
            _ => Taken::Other,
        }
    }

    /// The repair row of `mark` is flushed.
    pub fn flushed(&mut self, mark: Mark, fx: &mut Fx) {
        let _ = (mark, fx);
    }

    /// A leader's append is flushed, with what the copy's Raft holds after
    /// it.
    pub fn appended(&mut self, f: &Facts<'_>, fx: &mut Fx) {
        let _ = (f, fx);
    }

    /// A leader's append replaced the log from index `from` on, its rows
    /// flushed.
    pub fn cut(&mut self, from: u64, fx: &mut Fx) {
        let _ = (from, fx);
    }

    /// A leader's snapshot at `index` is installed, the log after it `kept`
    /// or not.
    pub fn installed(&mut self, index: u64, kept: bool, fx: &mut Fx) {
        let _ = (index, kept, fx);
    }

    /// The time, at or past [`Repair::due`].
    pub fn look(&mut self, now: u64, f: &Facts<'_>, fx: &mut Fx) {
        let _ = (now, f, fx, self.opts.again_ms, len64(&self.copies));
    }

    /// The marks' files the last [`Fx::write`] asked for are flushed.
    pub fn written(&mut self, fx: &mut Fx) {
        let _ = fx;
    }
}
