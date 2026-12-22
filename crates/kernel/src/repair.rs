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
//! has the asked term and its commit covers the index, as `.3`'s words say,
//! and only when its own copy is not marked (`.3`, `.4`); answering on the
//! term alone (item 4) is a seam, off until the owner answers HEAL 7.3
//! item 15 ([`Opts::by_term`]). An answer (`REPAIRED`) is kept only if its
//! term is the mark's and its batch's checksum passes, once (`.5`, item 2),
//! as a repair row of its own (item 5), and the mark clears only once that
//! row is flushed (`.6`). The unsure mark clears once the copy holds, flushed, its
//! leader's log past the index boot cut at, its commit there on an entry of
//! the leader's term, or once a leader's append or snapshot replaced its log
//! at or below that index; till then it takes no leader's message of a
//! term below its log's last after the cut (HEAL 7.2 item 14). A leader's
//! append or snapshot that replaces an entry takes its mark with it (item
//! 6).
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

use alloc::vec::Vec;

use rule::rule;
use wire::batch;
use wire::marks::Mark;
use wire::num::len64;
use wire::raft_heal::{Message, Verb};

/// A time that never comes: a copy that asks nothing needs no look.
pub const NEVER: u64 = u64::MAX;

/// The repair's dials; [`Opts::new`] gives the defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opts {
    /// `election.ms`: an ask with no answer goes again after it, and so
    /// does a leader's hand-over that has not ended.
    pub again_ms: u64,
    /// HEAL 7.3 item 15's seam, off by default. Off, a peer answers a
    /// `REPAIR` only when its own entry there has the asked term and its
    /// commit covers the index, as `par-repair.3`'s words say; on (2.12
    /// item 4), on the term alone, before its commit covers it. On only
    /// once the owner answers item 15.
    pub by_term: bool,
}

impl Opts {
    /// The defaults with `election.ms` as `again_ms`: the seam off.
    #[must_use]
    pub const fn new(again_ms: u64) -> Opts {
        Opts { again_ms, by_term: false }
    }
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
    /// The last index its flushes cover.
    pub flushed: u64,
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

/// Boot found the copy unsure (HEAL 2.12 item 1): a bad row at the
/// journal's end cut at this boot, or the `unsure` file there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unsure {
    /// The copy's last index after the cut: the batch the cut row may have
    /// held is the one past it.
    pub end: u64,
    /// The term of its log's last entry after the cut. A cut term row
    /// may have held a term up to it that the rows before it do not (HEAL
    /// 7.2 item 14), so the copy takes nothing from a lower term.
    pub term: u64,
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
    /// Boot cut a bad row at the journal's end, and no leader's append or
    /// snapshot has since given the copy its log past `end`, or replaced it
    /// at or below `end`.
    unsure: bool,
    /// The copy's last index after boot's cut, while unsure.
    end: u64,
    /// Its log's last term after boot's cut, while unsure: it takes no
    /// leader's message of a lower term.
    floor: u64,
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
            end: 0,
            floor: 0,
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

    /// Whether the copy may grant a vote or a pre-vote: not while it holds
    /// a mark or the unsure mark.
    #[must_use]
    pub fn votes(&self) -> bool {
        rule!("par-repair.1", !self.held, off = true)
    }

    /// Whether the copy may stand, by its own tick or a `TIMEOUT-NOW`: not
    /// while it holds a mark or the unsure mark.
    #[must_use]
    pub fn stands(&self) -> bool {
        rule!("par-repair.2", !self.held, off = true)
    }

    /// Whether the copy may take a leader's append, heartbeat or snapshot of
    /// `term`: not while unsure, from a term below its log's last after
    /// boot's cut (HEAL 7.2 item 14). Raft keeps its term at or above its
    /// log's last; a term row lost at the journal's end can leave it below,
    /// and a stale leader's append could then replace entries the copy had
    /// acked, and its commit or cut clear the unsure mark. Node drops such
    /// a message unread. One field read for a copy that is not unsure.
    #[must_use]
    pub fn takes(&self, term: u64) -> bool {
        rule!("disk-incarnation.1", !self.unsure || term >= self.floor, off = true)
    }

    /// When the copy next needs a look ([`Repair::look`]); [`NEVER`] while
    /// it asks nothing, and always while [`Repair::stands`] is true, so a
    /// tick that finds the copy may stand reads nothing more.
    #[must_use]
    pub fn due(&self) -> u64 {
        self.due
    }

    /// The lowest index held marked above `applied`, kept or not; [`NEVER`]
    /// for none. Node gives its applied index and applies only below it: a
    /// mark at or below the applied index, a batch read back bad after its
    /// apply, stops no apply, though it still keeps the copy from voting
    /// and standing. A leader gives 0: it sends no batch it holds marked.
    #[must_use]
    pub fn first(&self, applied: u64) -> u64 {
        let i = self.bad.partition_point(|b| b.mark.index <= applied);
        self.bad.get(i).map_or(NEVER, |b| b.mark.index)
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
    /// rising), and whether the copy is unsure, which boot has flushed, with
    /// its last index and term after the cut. Each mark is asked at once;
    /// the `bad` file is written again only when the marks held are not the
    /// file's.
    pub fn boot(&mut self, now: u64, found: &[Mark], filed: &[Mark], unsure: Option<Unsure>, fx: &mut Fx) {
        rule!("disk-incarnation.1", {
            for &m in found.iter().chain(filed) {
                self.hold(m, now);
            }
            if let Some(u) = unsure {
                self.unsure = true;
                self.end = u.end;
                self.floor = u.term;
            }
        });
        self.reheld();
        if !self.marks().eq(filed.iter().copied()) {
            self.changed(fx);
        }
        self.ask(now, fx);
        self.redue();
    }

    /// A read-back found a bad batch while the copy runs: it is marked and
    /// asked at once, and a copy that leads hands over.
    pub fn found(&mut self, now: u64, mark: Mark, f: &Facts<'_>, fx: &mut Fx) {
        if !rule!("disk-incarnation.1", self.hold(mark, now), off = false) {
            return;
        }
        self.reheld();
        self.changed(fx);
        self.ask(now, fx);
        self.hand(now, f, fx);
        self.redue();
    }

    /// A `REPAIR` asked of this copy, with its commit and the term of its
    /// own entry at the asked index (`None` when it holds none there). It
    /// answers when that entry has the asked term (and, with `by_term`
    /// off, the commit covers it) and this copy holds no mark there. A
    /// message of another verb changes nothing.
    pub fn asked(&mut self, m: &Message<'_>, own: Option<u64>, commit: u64, fx: &mut Fx) {
        let Verb::Repair { index, term } = m.verb else { return };
        let by_term = self.opts.by_term;
        let peer = rule!("par-repair.3", own == Some(term) && (by_term || commit >= index), off = true);
        let good = rule!("par-repair.4", self.find(index).is_none(), off = true);
        if peer && good {
            fx.answers.push((m.head.from, Mark { index, term }));
            self.counts.answered += 1;
        } else {
            self.counts.refused += 1;
        }
    }

    /// A `REPAIRED` taken: kept only for a mark of its index not yet kept,
    /// of its term, with a batch whose checksum passes. The mark then
    /// waits for its repair row's flush.
    pub fn repaired(&mut self, m: &Message<'_>, fx: &mut Fx) -> Taken {
        let Verb::Repaired { index, term, batch } = m.verb else { return Taken::Other };
        let found = self.bad.binary_search_by_key(&index, |b| b.mark.index).ok();
        let Some((i, b)) = found.and_then(|i| Some((i, self.bad.get_mut(i)?))) else {
            self.counts.late += 1;
            return Taken::Late;
        };
        if let Err(why) = rule!("par-repair.5", judge(b, term, batch), off = Ok(())) {
            match why {
                Taken::Doubled => self.counts.doubled += 1,
                Taken::Term => self.counts.term += 1,
                _ => self.counts.checksum += 1,
            }
            return why;
        }
        b.kept = true;
        b.next = NEVER;
        let mark = b.mark;
        self.counts.kept += 1;
        // The mark waits for its repair row's flush; off, it clears here.
        if rule!("par-repair.6", false, off = true) {
            self.bad.remove(i);
            self.cleared(fx);
        }
        self.redue();
        Taken::Keep(mark)
    }

    /// The repair row of `mark` is flushed: its mark clears, and it gives
    /// true. A mark no longer held, or not kept, changes nothing and gives
    /// false: a leader's append or snapshot replaced its entry before the
    /// row's flush, so the batch is another history's, and Node applies the
    /// kept batch only on true.
    #[must_use = "Node applies the kept batch only when its mark cleared"]
    pub fn flushed(&mut self, mark: Mark, fx: &mut Fx) -> bool {
        let found = self.bad.binary_search_by_key(&mark.index, |b| b.mark.index).ok();
        let Some(i) = found.filter(|&i| self.bad.get(i).is_some_and(|b| b.kept && b.mark == mark)) else {
            return false;
        };
        self.bad.remove(i);
        self.cleared(fx);
        self.redue();
        true
    }

    /// A leader's append is flushed, with what the copy's Raft holds after
    /// it: an unsure copy clears once its commit is past `end`, at or below
    /// its flushed last index, on an entry of its leader's term. Past `end`
    /// the append's check made the copy's log that leader's, which holds
    /// every committed entry, the one boot cut among them if it was.
    pub fn appended(&mut self, f: &Facts<'_>, fx: &mut Fx) {
        if !self.unsure {
            return;
        }
        let led = f.lead != 0 && f.lead != self.me;
        let past = self.end < f.commit && f.commit <= f.flushed && f.commit_term == f.term;
        if rule!("disk-incarnation.1", led && past, off = true) {
            self.unsure = false;
            self.reheld();
            self.changed(fx);
        }
    }

    /// A leader's append replaced the log from index `from` on, its rows
    /// flushed: the marks at or past it go, with their asks, and an unsure
    /// copy clears when `from` is at or below `end`.
    #[inline]
    pub fn cut(&mut self, from: u64, fx: &mut Fx) {
        if self.held {
            self.replaced(from, fx);
        }
    }

    /// The marks at or past `from` go, and the unsure mark when `from` is at
    /// or below `end`: a leader's log that differs from the copy's there
    /// differs at the batch boot cut too, which was then never committed.
    fn replaced(&mut self, from: u64, fx: &mut Fx) {
        rule!("disk-incarnation.1", {
            let keep = self.bad.partition_point(|b| b.mark.index < from);
            let marks = keep < self.bad.len();
            self.bad.truncate(keep);
            let sure = self.unsure && from <= self.end;
            self.unsure &= !sure;
            if marks || sure {
                self.reheld();
                self.changed(fx);
                self.redue();
            }
        });
    }

    /// A leader's snapshot at `index` is installed: the marks at or below
    /// it go, and every mark when the log after it is not `kept`; an unsure
    /// copy clears when `index` is past `end` or the log is not kept.
    pub fn installed(&mut self, index: u64, kept: bool, fx: &mut Fx) {
        if !self.held {
            return;
        }
        rule!("disk-incarnation.1", {
            let before = self.bad.len();
            if kept {
                self.bad.retain(|b| b.mark.index > index);
            } else {
                self.bad.clear();
            }
            let sure = self.unsure && (index > self.end || !kept);
            self.unsure &= !sure;
            if self.bad.len() != before || sure {
                self.reheld();
                self.changed(fx);
                self.redue();
            }
        });
    }

    /// The time, at or past [`Repair::due`]: each mark not kept whose ask
    /// is due is asked again, and a copy that still leads holding a mark
    /// hands over again.
    pub fn look(&mut self, now: u64, f: &Facts<'_>, fx: &mut Fx) {
        if now < self.due {
            return;
        }
        self.ask(now, fx);
        self.hand(now, f, fx);
        self.redue();
    }

    /// The marks' files the last [`Fx::write`] asked for are flushed: a
    /// change since is written now.
    pub fn written(&mut self, fx: &mut Fx) {
        self.writing = false;
        if self.dirty {
            self.dirty = false;
            self.writing = true;
            fx.write = true;
        }
    }

    /// The mark of `index`, if one is held.
    fn find(&self, index: u64) -> Option<Bad> {
        let i = self.bad.binary_search_by_key(&index, |b| b.mark.index).ok()?;
        self.bad.get(i).copied()
    }

    /// Holds `mark`, asked at `now`: a mark of its index and term is held
    /// once, and one of another term takes its place. Gives whether it
    /// changed.
    fn hold(&mut self, mark: Mark, now: u64) -> bool {
        let fresh = Bad { mark, next: now, kept: false };
        match self.bad.binary_search_by_key(&mark.index, |b| b.mark.index) {
            Ok(i) => match self.bad.get_mut(i) {
                Some(b) if b.mark != mark => {
                    *b = fresh;
                    true
                }
                _ => false,
            },
            Err(i) => {
                self.bad.insert(i, fresh);
                true
            }
        }
    }

    /// A kept mark cleared: `held` read again and the files asked for.
    fn cleared(&mut self, fx: &mut Fx) {
        self.reheld();
        self.changed(fx);
    }

    /// Each mark not kept whose ask is due goes to every other copy.
    fn ask(&mut self, now: u64, fx: &mut Fx) {
        let again = self.opts.again_ms;
        rule!("par-repair.5", {
            for b in &mut self.bad {
                if !b.kept && b.next <= now {
                    for c in &self.copies {
                        fx.asks.push((c.peer, b.mark));
                    }
                    self.counts.asks += len64(&self.copies);
                    b.next = now.saturating_add(again);
                }
            }
        });
    }

    /// A copy that leads holding a mark hands over, at once and again each
    /// `election.ms` while it leads: to the other voter with the highest
    /// match, passing over the one tried last when another is there.
    fn hand(&mut self, now: u64, f: &Facts<'_>, fx: &mut Fx) {
        if f.lead != self.me || self.bad.is_empty() {
            self.down = NEVER;
            self.tried = 0;
            return;
        }
        if self.down == NEVER {
            self.down = now;
        }
        if now < self.down {
            return;
        }
        rule!("par-repair.2", {
            let many = self.copies.iter().filter(|c| c.voter).nth(1).is_some();
            let voters = self.copies.iter().filter(|c| c.voter).map(|c| c.peer);
            let mut matches = f.matches.iter().copied();
            let mut best: Option<(u64, u64)> = None;
            for peer in voters {
                let m = matches.next().unwrap_or(0);
                if many && peer == self.tried {
                    continue;
                }
                if best.is_none_or(|(_, top)| m > top) {
                    best = Some((peer, m));
                }
            }
            if let Some((peer, _)) = best {
                fx.transfer = Some(peer);
                self.tried = peer;
                self.counts.transfers += 1;
            }
            self.down = now.saturating_add(self.opts.again_ms);
        });
    }

    /// Notes a change to the marks' files: written now, or once the write
    /// in flight is flushed.
    fn changed(&mut self, fx: &mut Fx) {
        if self.writing {
            self.dirty = true;
        } else {
            self.writing = true;
            fx.write = true;
        }
    }

    /// Sets `held` again; with no mark left, nothing is due, so a copy
    /// that may stand never needs a look.
    fn reheld(&mut self) {
        self.held = self.unsure || !self.bad.is_empty();
        if self.bad.is_empty() {
            self.down = NEVER;
            self.tried = 0;
            self.due = NEVER;
        }
    }

    /// The earliest ask due, or a leader's next hand-over.
    fn redue(&mut self) {
        let asks = self.bad.iter().filter(|b| !b.kept).map(|b| b.next).min().unwrap_or(NEVER);
        self.due = asks.min(self.down);
    }
}

/// Whether a `REPAIRED` of `term` with `batch` may be kept for `b`: not
/// once a good batch is kept, nor of another term, nor with a checksum that
/// fails.
fn judge(b: &Bad, term: u64, batch: &[u8]) -> Result<(), Taken> {
    if b.kept {
        return Err(Taken::Doubled);
    }
    if b.mark.term != term {
        return Err(Taken::Term);
    }
    batch::check(batch).map_err(|_| Taken::Checksum)
}
