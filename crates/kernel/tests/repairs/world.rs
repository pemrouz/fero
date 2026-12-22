//! A small group drawn at random, to check the page's properties over
//! runs: three voters, and a learner in some runs, each a plain Raft
//! stand-in with its own `Repair` beside it, wired as HEAL 2.12 says Node
//! and io will wire it ("What Node and io do"). Each `REPAIR` and
//! `REPAIRED` goes through `wire`'s writer and reader, and each batch is a
//! real one, sealed by `wire::batch`.
//!
//! The faults, each drawn: a flushed batch goes bad on one copy, only
//! while another copy holds it good or no other copy holds it at all and
//! it is not committed (so a committed batch is never lost to the faults
//! alone, HEAL 2.12's world, and a leader's own new batch may go bad
//! before it is sent), found by a read-back, by a leader
//! reading it to send, by a peer reading it to answer, by the apply or at
//! boot; a crash, which loses what no flush covered; a message lost,
//! late, doubled or garbled; a leader change, by an election or by a
//! marked leader's hand-over. A leader's append may send only part of what
//! a follower lacks, and a heartbeat carries the leader's commit held to
//! its match for the follower and, as Node will hold it, to the follower's
//! last index (HEAL 2.12, "Found beside the page", (b)), so a copy's
//! commit can land below the row boot cut. Each run ends in a calm part: no fault,
//! every copy up, time going on, the leader writing until its log passes
//! every copy's.
//!
//! The properties are read from the world's own truth (each copy's log
//! and disk, the committed entries as each leader committed them, what the
//! world told each copy), never from what a `Repair` says of itself:
//! 1. `Lost`: no committed batch lost or changed: each commit extends the
//!    last, every leader holds every committed entry, and at each run's end
//!    a copy holds each committed batch good;
//! 2. `Mixed`: no two histories mixed: two disks that hold an entry of one
//!    index and term hold the same batch there, and the entries before it,
//!    and each copy applies the committed batch at each index;
//! 3. `Voted`: a copy that holds a bad batch it was told of, or that lost a
//!    committed entry at boot's cut and has not got it back on its disk,
//!    never grants a vote or a pre-vote and never stands;
//! 4. `Cleared`: a mark goes only once the copy's disk holds a good batch
//!    of its index and term, or once its entry there was replaced;
//! 5. `Stuck`: at the calm part's end, a voter leads, the calm part's
//!    writes are committed and no copy holds a mark or the unsure mark;
//!    unless the voters holding no mark and not unsure are too few for a
//!    majority and either a voter holds a mark no copy holds good (the
//!    edge, HEAL 2.12 and 7.3 item 16), or, with no leader, a voter is
//!    unsure (the repair model's F7: only a leader could make it sure, 7.3
//!    item 18), or, with the seam `Opts::by_term` off, a voter holds a mark
//!    that only copies whose commit is below it hold good (the model's F4,
//!    7.3 item 15).
//!
//! Every copy's repair runs with the seam as the rows set it; the runner
//! runs every row with it off, the default, and on. A follower drops a
//! leader's append or heartbeat its repair does not take (`takes`), as
//! Node will.

use alloc::collections::{BTreeMap, BTreeSet};

use kernel::repair::{Facts, Fx, Opts, Repair, Taken, Unsure, NEVER};
use wire::marks::Mark;
use wire::raft_heal::{Message, Verb};

use super::{batch, message, read, E};

/// The voters' peer ids, and the learner's.
const VOTERS: [u64; 3] = [1, 2, 3];
const LEARNER: u64 = 4;
/// A majority of the voters.
const MAJORITY: u64 = 2;

/// The most of each fault a run draws.
const ROTS: u64 = 3;
const CRASHES: u64 = 3;
const LOSSES: u64 = 4;
const GARBLES: u64 = 3;
const DOUBLES: u64 = 4;
/// The most messages in flight.
const BAG: usize = 64;
/// The calm part's rounds, each `election.ms` long.
const CALM: u64 = 40;

/// The property a run broke.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prop {
    Lost,
    Mixed,
    Voted,
    Cleared,
    Stuck,
    /// A scripted row's steps did not go as it says.
    Script,
}

/// What the runs reached, summed for the rows.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reach {
    /// Boots that cut a bad end: the copy unsure.
    pub unsure: u64,
    pub commits: u64,
    /// Elections won, the first leader's not counted.
    pub leaders: u64,
    pub repaired: u64,
    pub term: u64,
    pub checksum: u64,
    pub doubled: u64,
    pub late: u64,
    /// Votes and pre-votes a copy holding a bad batch, or a lost entry,
    /// was asked and did not grant.
    pub refused_votes: u64,
    pub transfers: u64,
    /// Marks cleared once a good batch was flushed.
    pub cleared: u64,
    /// Crashes that lost a repair row before its flush.
    pub lost_keeps: u64,
    /// Runs that ended repaired; runs that ended at the edge (item 16);
    /// and runs that ended with too few voters sure and no leader to make
    /// them sure (the model's F7, item 18).
    pub calm: u64,
    pub edge: u64,
    pub edge_unsure: u64,
    /// With the seam off (7.3 item 15), runs that ended with too few
    /// voters free and a voter's mark held good only by copies whose
    /// commit does not cover it, so none answers (the model's F4).
    pub edge_commit: u64,
}

impl Reach {
    pub fn add(&mut self, o: &Reach) {
        self.unsure += o.unsure;
        self.commits += o.commits;
        self.leaders += o.leaders;
        self.repaired += o.repaired;
        self.term += o.term;
        self.checksum += o.checksum;
        self.doubled += o.doubled;
        self.late += o.late;
        self.refused_votes += o.refused_votes;
        self.transfers += o.transfers;
        self.cleared += o.cleared;
        self.lost_keeps += o.lost_keeps;
        self.calm += o.calm;
        self.edge += o.edge;
        self.edge_unsure += o.edge_unsure;
        self.edge_commit += o.edge_commit;
    }
}

/// One entry of a log: its term, its batch (by the world's number for
/// it), and whether its bytes went bad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    term: u64,
    id: u64,
    bad: bool,
}

/// One copy: Raft's state, its log in memory and on disk, its repair
/// state, and what io holds for it.
struct Copy {
    id: u64,
    up: bool,
    /// Raft's term and vote, flushed as they change.
    term: u64,
    voted: u64,
    lead: u64,
    log: Vec<Entry>,
    disk: Vec<Entry>,
    commit: u64,
    /// The commit as last flushed, with the entries it covers.
    commit_disk: u64,
    applied: u64,
    repair: Repair,
    fx: Fx,
    /// The `bad` and `unsure` files as flushed, and a write of them asked
    /// for and not flushed yet.
    bad_file: Vec<Mark>,
    unsure_file: bool,
    file_pending: Option<(Vec<Mark>, bool)>,
    /// Repair rows written, not flushed: each mark, and the batch kept (by
    /// the world's number for it; `None` for bytes no good batch has).
    kept: Vec<(Mark, Option<u64>)>,
    /// A leader's append replaced the log from here on, not flushed;
    /// `NEVER` for none.
    cut_from: u64,
    /// A leader's append waits for its flush.
    appended: bool,
    /// The marks the world told this copy since its boot.
    told: BTreeSet<(u64, u64)>,
    /// Entries this copy flushed and lost at boot's cut of a bad end.
    lost: Vec<(u64, u64)>,
    /// As leader: each voter's match, by its place in `VOTERS`.
    matches: [u64; 3],
}

/// The world.
pub struct World {
    seed: u64,
    draw: u64,
    now: u64,
    learner: bool,
    /// A leader's append may be drawn short; off in a scripted row.
    shorts: bool,
    /// Each copy's repair dials: HEAL 7.3 item 15's seam as the rows set it.
    opts: Opts,
    copies: Vec<Copy>,
    /// Each `REPAIR` and `REPAIRED` in flight: to whom, and its bytes.
    bag: Vec<(u64, Vec<u8>)>,
    /// The committed entries, as (term, batch).
    ghost: Vec<(u64, u64)>,
    /// Each good batch's bytes, and what it is.
    batches: BTreeMap<Vec<u8>, (u64, u64)>,
    next_id: u64,
    faults: [u64; 5],
    /// Each copy's indices that went bad before.
    weak: BTreeSet<(u64, u64)>,
    /// The calm part's writes.
    calm_writes: Vec<(u64, u64)>,
    pub reach: Reach,
    pub broke: Option<(Prop, String)>,
    trail: Vec<String>,
}

fn len(v: &[Entry]) -> u64 {
    u64::try_from(v.len()).unwrap()
}

/// The entry at `index`, counted from 1.
fn at(v: &[Entry], index: u64) -> Option<Entry> {
    let i = usize::try_from(index.checked_sub(1)?).ok()?;
    v.get(i).copied()
}

fn slot(index: u64) -> usize {
    usize::try_from(index - 1).unwrap()
}

/// The index of the last entry the two logs share, by term.
fn common(a: &[Entry], b: &[Entry]) -> u64 {
    u64::try_from(a.iter().zip(b).take_while(|(x, y)| x.term == y.term).count()).unwrap()
}

/// The last term and index of a log.
fn last(v: &[Entry]) -> (u64, u64) {
    (v.last().map_or(0, |e| e.term), len(v))
}

fn place(id: u64) -> usize {
    usize::try_from(id - 1).unwrap()
}

impl World {
    /// A world of three voters and no learner, for a scripted row.
    fn three(seed: u64) -> World {
        let mut w = World::new(seed);
        w.learner = false;
        w.shorts = false;
        w.copies.truncate(3);
        for c in &mut w.copies {
            c.repair.copies(&VOTERS, &[]);
        }
        w
    }

    /// A world of three voters and the learner, for a scripted row, each
    /// copy's repair with `opts`.
    fn four(seed: u64, opts: Opts) -> World {
        let mut w = World::new(seed);
        w.opts = opts;
        w.learner = true;
        w.shorts = false;
        w.copies.clear();
        w.fill();
        w
    }

    fn new(seed: u64) -> World {
        let mut w = World {
            seed,
            draw: seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1,
            now: 1_000_000,
            learner: false,
            shorts: true,
            opts: super::opts(),
            copies: Vec::new(),
            bag: Vec::new(),
            ghost: vec![(1, 1)],
            batches: BTreeMap::new(),
            next_id: 2,
            faults: [0; 5],
            weak: BTreeSet::new(),
            calm_writes: Vec::new(),
            reach: Reach::default(),
            broke: None,
            trail: Vec::new(),
        };
        w.learner = w.below(3) == 0;
        w.batches.insert(batch(1, 1), (1, 1));
        w.fill();
        w
    }

    /// The copies, each holding the first entry, committed.
    fn fill(&mut self) {
        let n = if self.learner { 4 } else { 3 };
        let first = Entry { term: 1, id: 1, bad: false };
        for id in 1..=n {
            let mut repair = Repair::new(id, self.opts);
            repair.copies(&VOTERS, self.learners());
            self.copies.push(Copy {
                id,
                up: true,
                term: 1,
                voted: 1,
                lead: 1,
                log: vec![first],
                disk: vec![first],
                commit: 1,
                commit_disk: 1,
                applied: 1,
                repair,
                fx: Fx::new(),
                bad_file: Vec::new(),
                unsure_file: false,
                file_pending: None,
                kept: Vec::new(),
                cut_from: NEVER,
                appended: false,
                told: BTreeSet::new(),
                lost: Vec::new(),
                matches: [1; 3],
            });
        }
    }

    fn learners(&self) -> &'static [u64] {
        if self.learner {
            &[LEARNER]
        } else {
            &[]
        }
    }

    fn below(&mut self, n: u64) -> u64 {
        self.draw ^= self.draw << 13;
        self.draw ^= self.draw >> 7;
        self.draw ^= self.draw << 17;
        self.draw % n
    }

    fn pick(&mut self) -> u64 {
        let n = len64(&self.copies);
        self.below(n) + 1
    }

    fn c(&mut self, id: u64) -> &mut Copy {
        &mut self.copies[place(id)]
    }

    fn cc(&self, id: u64) -> &Copy {
        &self.copies[place(id)]
    }

    fn leader(&self) -> Option<u64> {
        self.copies.iter().find(|c| c.up && c.lead == c.id).map(|c| c.id)
    }

    fn fail(&mut self, p: Prop, why: String) {
        if self.broke.is_none() {
            let tail = self.trail.iter().rev().take(12).rev().cloned().collect::<Vec<_>>().join("; ");
            self.broke = Some((p, format!("seed {}: {why}; the last steps: {tail}", self.seed)));
        }
    }

    fn note(&mut self, s: String) {
        self.trail.push(s);
    }

    /// The facts the copy's Raft gives.
    fn facts(&self, id: u64) -> (u64, u64, u64, u64, u64, Vec<u64>) {
        let c = self.cc(id);
        let commit_term = at(&c.log, c.commit).map_or(0, |e| e.term);
        let matches = VOTERS.iter().filter(|&&v| v != id).map(|&v| c.matches[place(v)]).collect();
        (c.term, c.lead, c.commit, commit_term, len(&c.disk), matches)
    }

    /// Runs `f` on the copy's repair with its facts, then takes its
    /// effects.
    fn with<R>(&mut self, id: u64, f: impl FnOnce(&mut Repair, &Facts<'_>, &mut Fx) -> R) -> R {
        let (term, lead, commit, commit_term, flushed, matches) = self.facts(id);
        let facts = Facts { term, lead, commit, commit_term, flushed, matches: &matches };
        let c = &mut self.copies[place(id)];
        let out = f(&mut c.repair, &facts, &mut c.fx);
        self.effects(id);
        out
    }

    /// What a copy's repair gave: asks and answers onto the wire, the
    /// files' write, the hand-over.
    fn effects(&mut self, id: u64) {
        let c = &mut self.copies[place(id)];
        let fx = core::mem::take(&mut c.fx);
        for &(to, m) in &fx.asks {
            let bytes = message(id, to, Verb::Repair { index: m.index, term: m.term });
            self.post(to, bytes);
        }
        for &(to, m) in &fx.answers {
            let c = self.cc(id);
            let Some(e) = at(&c.log, m.index) else { continue };
            let mut b = batch(e.term, e.id);
            if e.bad {
                garble(&mut b);
            }
            let bytes = message(id, to, Verb::Repaired { index: m.index, term: m.term, batch: &b });
            self.post(to, bytes);
        }
        if fx.write {
            let c = self.c(id);
            c.file_pending = Some((c.repair.marks().collect(), c.repair.unsure()));
        }
        if let Some(to) = fx.transfer {
            self.reach.transfers += 1;
            self.note(format!("{id} hands over to {to}"));
            self.c(id).lead = 0;
            self.elect(to, true);
        }
        let mut fx = fx;
        fx.clear();
        self.c(id).fx = fx;
    }

    fn post(&mut self, to: u64, bytes: Vec<u8>) {
        if self.bag.len() >= BAG {
            self.bag.remove(0);
        }
        self.bag.push((to, bytes));
    }

    /// Tells the copy a bad batch it read, and marks it in the world's
    /// truth.
    fn found(&mut self, id: u64, index: u64, term: u64) {
        let now = self.now;
        self.c(id).told.insert((index, term));
        self.note(format!("{id} finds {index}:{term} bad"));
        self.with(id, |r, f, fx| r.found(now, Mark { index, term }, f, fx));
    }

    /// Whether the copy, by the world's truth, holds a bad batch it was
    /// told of or lacks a committed entry boot cut, and why.
    fn tainted(&self, id: u64) -> Option<String> {
        let c = self.cc(id);
        for &(i, t) in &c.told {
            if at(&c.disk, i).is_some_and(|e| e.term == t && e.bad) {
                return Some(format!("{id} holds {i}:{t} bad"));
            }
        }
        for &(i, t) in &c.lost {
            let committed = self.ghost.get(slot(i)).is_some_and(|g| g.0 == t);
            let held = at(&c.disk, i).is_some_and(|e| e.term == t);
            if committed && !held {
                return Some(format!("{id} lost the committed {i}:{t}"));
            }
        }
        None
    }

    /// A leader's write of a new batch.
    fn write(&mut self, calm: bool) {
        let Some(l) = self.leader() else { return };
        let id = self.next_id;
        self.next_id += 1;
        let term = self.cc(l).term;
        self.batches.insert(batch(term, id), (term, id));
        self.c(l).log.push(Entry { term, id, bad: false });
        if calm {
            self.calm_writes.push((term, id));
        }
        self.note(format!("{l} writes {id} at {term}"));
    }

    /// The leader `l` sends `f` what it lacks, up to the first batch it
    /// cannot read, with its commit.
    fn sync(&mut self, l: u64, f: u64) {
        if l == f || !self.cc(l).up || !self.cc(f).up || self.cc(l).lead != l {
            return;
        }
        if self.cc(f).term > self.cc(l).term {
            let t = self.cc(f).term;
            let c = self.c(l);
            c.term = t;
            c.voted = 0;
            c.lead = 0;
            return;
        }
        if !self.cc(f).repair.takes(self.cc(l).term) {
            self.note(format!("{f} drops {l}'s append, its term below its log's last"));
            return;
        }
        let k = common(&self.cc(f).log, &self.cc(l).log);
        let mut upto = len(&self.cc(l).log);
        let first = self.cc(l).repair.first(0);
        if first != NEVER {
            upto = upto.min(first - 1);
        }
        // A short append: only part of what the follower lacks.
        if self.shorts && upto > k && self.below(4) == 0 {
            upto = k + self.below(upto - k);
        }
        let mut j = k + 1;
        while j <= upto {
            let e = at(&self.cc(l).log, j).unwrap();
            if e.bad {
                self.found(l, j, e.term);
                upto = j - 1;
                break;
            }
            j += 1;
        }
        if self.cc(l).lead != l {
            return;
        }
        let lterm = self.cc(l).term;
        let lcommit = self.cc(l).commit;
        let sent: Vec<Entry> = if upto > k { self.cc(l).log[slot(k + 1)..slot(upto + 1)].to_vec() } else { Vec::new() };
        let c = self.c(f);
        if c.term < lterm {
            c.term = lterm;
            c.voted = 0;
        }
        c.lead = l;
        let mut index = k;
        for e in sent {
            index += 1;
            match at(&c.log, index) {
                Some(old) if old.term == e.term => {}
                Some(_) => {
                    c.log.truncate(slot(index));
                    c.cut_from = c.cut_from.min(index);
                    c.log.push(e);
                }
                None => c.log.push(e),
            }
        }
        let matched = upto.max(k).min(len(&c.log));
        c.commit = c.commit.max(lcommit.min(matched));
        c.appended = true;
        let acked = common(&self.cc(f).disk, &self.cc(l).log);
        if let Some(v) = VOTERS.iter().position(|&v| v == f) {
            let m = &mut self.c(l).matches[v];
            *m = (*m).max(acked);
        }
        self.commit(l);
        self.apply(f);
    }

    /// The leader `l`'s heartbeat to `f`: its commit held to its match for
    /// `f`, which may be stale, and to `f`'s last index, as Node will hold
    /// it; `f` flushes before it reads it, as after an append.
    fn heartbeat(&mut self, l: u64, f: u64) {
        let (lc, fc) = (self.cc(l), self.cc(f));
        if l == f || !lc.up || !fc.up || lc.lead != l || fc.term > lc.term || !fc.repair.takes(lc.term) {
            return;
        }
        let (lterm, lcommit) = (lc.term, lc.commit);
        let matched = VOTERS.iter().position(|&v| v == f).map_or(0, |v| lc.matches[v]);
        let c = self.c(f);
        if c.term < lterm {
            c.term = lterm;
            c.voted = 0;
        }
        c.lead = l;
        let to = lcommit.min(matched).min(len(&c.log));
        if to > c.commit {
            c.commit = to;
            c.appended = true;
        }
        self.note(format!("{l} beats {f}, its commit to {to}"));
        self.apply(f);
    }

    /// The leader's commit: the highest entry of its term a majority of the
    /// voters flushed.
    fn commit(&mut self, l: u64) {
        let own = common(&self.cc(l).disk, &self.cc(l).log);
        if let Some(v) = VOTERS.iter().position(|&v| v == l) {
            self.c(l).matches[v] = own;
        }
        let c = self.cc(l);
        let mut n = c.commit;
        for i in (c.commit + 1)..=len(&c.log) {
            let acks = len64(&c.matches.iter().filter(|&&m| m >= i).collect::<Vec<_>>());
            if acks >= MAJORITY && at(&c.log, i).unwrap().term == c.term {
                n = i;
            }
        }
        if n == c.commit {
            return;
        }
        let log: Vec<(u64, u64)> = c.log.iter().map(|e| (e.term, e.id)).collect();
        for i in 1..=n {
            let e = log[slot(i)];
            match self.ghost.get(slot(i)) {
                Some(&g) if g != e => {
                    self.fail(Prop::Lost, format!("{l} commits {i} as {e:?}, committed as {g:?}"));
                    return;
                }
                Some(_) => {}
                None => self.ghost.push(e),
            }
        }
        self.reach.commits += 1;
        self.c(l).commit = n;
        self.apply(l);
    }

    /// The copy applies what its commit covers below its first mark above
    /// its applied index, reading each batch.
    fn apply(&mut self, id: u64) {
        loop {
            let c = self.cc(id);
            let first = c.repair.first(c.applied);
            let next = c.applied + 1;
            if !c.up || next > c.commit || next >= first || next > len(&c.log) {
                return;
            }
            let e = at(&c.log, next).unwrap();
            if e.bad {
                self.found(id, next, e.term);
                return;
            }
            if self.ghost.get(slot(next)).is_some_and(|&g| g != (e.term, e.id)) {
                let g = self.ghost[slot(next)];
                self.fail(Prop::Mixed, format!("{id} applies {next} as {:?}, committed as {g:?}", (e.term, e.id)));
                return;
            }
            self.c(id).applied = next;
        }
    }

    /// The copy flushes: its log, the files, its repair rows; then what
    /// waited on the flush.
    fn flush(&mut self, id: u64) {
        if !self.cc(id).up {
            return;
        }
        let c = self.c(id);
        c.disk = c.log.clone();
        c.commit_disk = c.commit;
        let file = c.file_pending.take();
        if let Some((m, u)) = &file {
            c.bad_file.clone_from(m);
            c.unsure_file = *u;
        }
        let cut = core::mem::replace(&mut c.cut_from, NEVER);
        let appended = core::mem::take(&mut c.appended);
        let kept = core::mem::take(&mut c.kept);
        if cut != NEVER {
            self.with(id, |r, _, fx| r.cut(cut, fx));
        }
        if appended {
            self.with(id, |r, f, fx| r.appended(f, fx));
        }
        for (m, what) in kept {
            if self.with(id, |r, _, fx| r.flushed(m, fx)) {
                self.place(id, m, what);
            }
        }
        if file.is_some() {
            self.with(id, |r, _, fx| r.written(fx));
        }
        if self.cc(id).lead == id {
            self.commit(id);
        }
    }

    /// A kept batch whose mark cleared at its repair row's flush takes its
    /// entry's place, in the log and on disk, as Node takes it, with no
    /// look at the entry there: the mark's clear is what says it is still
    /// that entry. Then the copy applies.
    fn place(&mut self, id: u64, m: Mark, what: Option<u64>) {
        let c = self.c(id);
        let Some(old) = at(&c.log, m.index) else {
            self.fail(Prop::Mixed, format!("{id} cleared {}:{} past its log's end", m.index, m.term));
            return;
        };
        let e = match what {
            Some(bid) => Entry { term: m.term, id: bid, bad: false },
            None => Entry { term: m.term, id: old.id, bad: true },
        };
        c.log[slot(m.index)] = e;
        c.disk[slot(m.index)] = e;
        self.apply(id);
    }

    /// The copy stands, if it may; `now` for a `TIMEOUT-NOW`, which skips
    /// the pre-vote.
    fn elect(&mut self, id: u64, now: bool) {
        if !self.cc(id).up || !VOTERS.contains(&id) || self.cc(id).lead == id {
            return;
        }
        if !self.cc(id).repair.stands() {
            return;
        }
        if let Some(why) = self.tainted(id) {
            self.fail(Prop::Voted, format!("{id} stands: {why}"));
            return;
        }
        // A candidate learns a higher term from the answers it gets, as
        // Raft's do, so it stands past it.
        let top = VOTERS.iter().filter(|&&v| self.cc(v).up).map(|&v| self.cc(v).term).max().unwrap_or(0);
        let term = top.max(self.cc(id).term) + 1;
        let mine = last(&self.cc(id).log);
        let mut grants = 1;
        let mut granted = Vec::new();
        for v in VOTERS {
            if v == id || !self.cc(v).up {
                continue;
            }
            let c = self.cc(v);
            let free = c.term < term || (c.term == term && (c.voted == 0 || c.voted == id));
            let fresh = mine >= last(&c.log);
            if !(free && fresh) {
                continue;
            }
            if !c.repair.votes() {
                if self.tainted(v).is_some() {
                    self.reach.refused_votes += 1;
                }
                continue;
            }
            if let Some(why) = self.tainted(v) {
                self.fail(Prop::Voted, format!("{v} votes for {id}: {why}"));
                return;
            }
            grants += 1;
            granted.push(v);
        }
        if grants < MAJORITY && !now {
            return;
        }
        for v in VOTERS {
            if self.cc(v).up && self.cc(v).term < term {
                let c = self.c(v);
                c.term = term;
                c.voted = 0;
                c.lead = 0;
            }
        }
        if grants < MAJORITY {
            return;
        }
        let c = self.c(id);
        c.voted = id;
        c.lead = id;
        c.matches = [0; 3];
        let nid = self.next_id;
        self.next_id += 1;
        self.batches.insert(batch(term, nid), (term, nid));
        self.c(id).log.push(Entry { term, id: nid, bad: false });
        self.reach.leaders += 1;
        self.note(format!("{id} leads at {term}"));
        for v in granted {
            self.c(v).voted = id;
        }
    }

    fn crash(&mut self, id: u64) {
        let c = self.c(id);
        if !c.up {
            return;
        }
        let lost_keep = !c.kept.is_empty();
        c.up = false;
        c.lead = 0;
        c.log = c.disk.clone();
        c.commit = c.commit_disk;
        c.kept.clear();
        c.file_pending = None;
        c.cut_from = NEVER;
        c.appended = false;
        c.applied = 0;
        c.matches = [0; 3];
        if lost_keep {
            self.reach.lost_keeps += 1;
        }
        self.bag.retain(|(to, _)| *to != id);
        self.note(format!("{id} crashes"));
    }

    /// Boot: a bad end is cut and the copy unsure; each bad batch below it
    /// found; the `bad` file's marks still bad filed.
    fn boot(&mut self, id: u64) {
        let now = self.now;
        let learners = self.learners();
        let opts = self.opts;
        let c = self.c(id);
        if c.up {
            return;
        }
        c.up = true;
        let mut cut = false;
        if let Some(e) = c.disk.pop_if(|e| e.bad) {
            let i = len(&c.disk) + 1;
            c.lost.push((i, e.term));
            c.unsure_file = true;
            cut = true;
        }
        c.log = c.disk.clone();
        c.commit = c.commit.min(len(&c.disk));
        let found: Vec<Mark> =
            c.disk.iter().zip(1..).filter(|(e, _)| e.bad).map(|(e, index)| Mark { index, term: e.term }).collect();
        let filed: Vec<Mark> = c
            .bad_file
            .iter()
            .copied()
            .filter(|m| at(&c.disk, m.index).is_some_and(|e| e.term == m.term && e.bad))
            .collect();
        let unsure = c.unsure_file.then_some(Unsure { end: len(&c.disk), term: last(&c.disk).0 });
        c.told = found.iter().chain(&filed).map(|m| (m.index, m.term)).collect();
        let mut repair = Repair::new(id, opts);
        repair.copies(&VOTERS, learners);
        c.repair = repair;
        if cut {
            self.reach.unsure += 1;
        }
        self.note(format!("{id} boots, found {found:?}, unsure {unsure:?}"));
        self.with(id, |r, _, fx| r.boot(now, &found, &filed, unsure, fx));
        self.apply(id);
    }

    /// A flushed batch goes bad on one copy, while another holds it good;
    /// half the time at an index that went bad on that copy before, a weak
    /// spot, so a batch that replaced a bad one may go bad too.
    fn rot(&mut self) {
        let id = self.pick();
        let n = len(&self.cc(id).disk);
        if n == 0 {
            return;
        }
        let weak: Vec<u64> = self.weak.iter().filter(|w| w.0 == id && w.1 <= n).map(|w| w.1).collect();
        let i = if !weak.is_empty() && self.below(2) == 0 {
            weak[usize::try_from(self.below(len64(&weak))).unwrap()]
        } else {
            self.below(n) + 1
        };
        let e = at(&self.cc(id).disk, i).unwrap();
        let same = |x: Entry| x.term == e.term && x.id == e.id;
        let others = || self.copies.iter().filter(|o| o.id != id).filter_map(|o| at(&o.log, i).or(at(&o.disk, i)));
        let good_elsewhere =
            self.copies.iter().any(|o| o.id != id && at(&o.disk, i).is_some_and(|x| same(x) && !x.bad));
        let alone = !others().any(same) && !self.ghost.get(slot(i)).is_some_and(|&g| g == (e.term, e.id));
        if e.bad || !(good_elsewhere || alone) {
            return;
        }
        self.faults[0] += 1;
        self.weak.insert((id, i));
        let c = self.c(id);
        c.disk[slot(i)].bad = true;
        if at(&c.log, i).is_some_and(|x| x.term == e.term && x.id == e.id) {
            c.log[slot(i)].bad = true;
        }
        self.note(format!("{i}:{} goes bad on {id}", e.term));
    }

    /// The copy reads one of its flushed batches back.
    fn read_back(&mut self, id: u64) {
        let n = len(&self.cc(id).log);
        if !self.cc(id).up || n == 0 {
            return;
        }
        let i = self.below(n) + 1;
        let e = at(&self.cc(id).log, i).unwrap();
        if e.bad && !self.cc(id).repair.marks().any(|m| m.index == i && m.term == e.term) {
            self.found(id, i, e.term);
        }
    }

    /// One message in flight is lost, doubled, garbled, left or taken.
    fn deliver(&mut self, faults: bool) {
        if self.bag.is_empty() {
            return;
        }
        let k = usize::try_from(self.below(len64(&self.bag))).unwrap();
        let roll = if faults { self.below(12) } else { 11 };
        if roll == 0 && self.faults[2] < LOSSES {
            self.faults[2] += 1;
            self.bag.remove(k);
            return;
        }
        if roll == 1 && self.faults[3] < GARBLES {
            let (to, bytes) = self.bag[k].clone();
            let m = read(&bytes);
            if let Verb::Repaired { index, term, batch } = m.verb {
                self.faults[3] += 1;
                let mut b = batch.to_vec();
                garble(&mut b);
                let again = message(m.head.from, to, Verb::Repaired { index, term, batch: &b });
                self.bag[k] = (to, again);
            }
            return;
        }
        if roll == 2 {
            return;
        }
        let (to, bytes) = if roll == 3 && self.faults[4] < DOUBLES {
            self.faults[4] += 1;
            self.bag[k].clone()
        } else {
            self.bag.remove(k)
        };
        if !self.cc(to).up {
            return;
        }
        let m = read(&bytes);
        self.take(to, &m);
    }

    /// A `REPAIR` or `REPAIRED` taken by `id`, as Node takes it.
    fn take(&mut self, id: u64, m: &Message<'_>) {
        match m.verb {
            Verb::Repair { index, .. } => {
                let mine = at(&self.cc(id).log, index);
                if let Some(e) = mine {
                    if e.bad && !self.cc(id).repair.marks().any(|x| x.index == index && x.term == e.term) {
                        self.found(id, index, e.term);
                    }
                }
                let commit = self.cc(id).commit;
                self.with(id, |r, _, fx| r.asked(m, mine.map(|e| e.term), commit, fx));
            }
            Verb::Repaired { index, batch, .. } => {
                let got = self.with(id, |r, _, fx| r.repaired(m, fx));
                match got {
                    Taken::Keep(mark) => {
                        self.reach.repaired += 1;
                        let what = self.batches.get(batch).map(|&(_, bid)| bid);
                        self.c(id).kept.push((mark, what));
                        self.note(format!("{id} keeps {index}:{}", mark.term));
                    }
                    Taken::Term => self.reach.term += 1,
                    Taken::Checksum => self.reach.checksum += 1,
                    Taken::Doubled => self.reach.doubled += 1,
                    Taken::Late => self.reach.late += 1,
                    Taken::Other => {}
                }
            }
            _ => {}
        }
    }

    /// Time goes on; each copy that may not stand and is due takes its
    /// look, as Node's tick reads them.
    fn tick(&mut self, ms: u64) {
        self.now += ms;
        let now = self.now;
        for id in 1..=len64(&self.copies) {
            let r = &self.cc(id).repair;
            if self.cc(id).up && !r.stands() && r.due() <= now {
                self.with(id, |r, f, fx| r.look(now, f, fx));
            }
        }
    }

    /// The properties that hold at every step.
    fn check(&mut self) {
        // 4: a mark gone only once its batch is good on disk or replaced.
        for id in 1..=len64(&self.copies) {
            let c = self.cc(id);
            if !c.up {
                continue;
            }
            let held: BTreeSet<(u64, u64)> = c.repair.marks().map(|m| (m.index, m.term)).collect();
            let gone: Vec<(u64, u64)> = c.told.difference(&held).copied().collect();
            for (i, t) in gone {
                let c = self.cc(id);
                let replaced = at(&c.log, i).is_none_or(|e| e.term != t) && at(&c.disk, i).is_none_or(|e| e.term != t);
                let good = at(&c.disk, i).is_some_and(|e| e.term == t && !e.bad);
                if !(replaced || good) {
                    self.fail(Prop::Cleared, format!("{id} cleared {i}:{t} with its disk's batch bad"));
                    return;
                }
                if good {
                    self.reach.cleared += 1;
                }
                self.c(id).told.remove(&(i, t));
            }
        }
        // 2: the disks' entries of one index and term are one batch, and
        // so is every entry before them.
        for a in 0..self.copies.len() {
            for b in (a + 1)..self.copies.len() {
                let (x, y) = (&self.copies[a].disk, &self.copies[b].disk);
                let top = x.iter().zip(y).rposition(|(p, q)| p.term == q.term);
                if let Some(top) = top {
                    if x[..=top].iter().zip(&y[..=top]).any(|(p, q)| (p.term, p.id) != (q.term, q.id)) {
                        let (ia, ib) = (self.copies[a].id, self.copies[b].id);
                        self.fail(Prop::Mixed, format!("{ia} and {ib} hold two histories up to {}", top + 1));
                        return;
                    }
                }
            }
        }
        // 1: a leader holds every committed entry.
        if let Some(l) = self.leader() {
            let c = self.cc(l);
            for (i, &g) in self.ghost.iter().enumerate() {
                if c.log.get(i).map(|e| (e.term, e.id)) != Some(g) {
                    let why = format!("leader {l} lacks the committed {}:{:?}", i + 1, g);
                    self.fail(Prop::Lost, why);
                    return;
                }
            }
        }
    }

    /// One drawn step.
    fn step(&mut self) {
        let roll = self.below(100);
        match roll {
            0..=19 => {
                let ms = self.below(E / 2) + 1;
                self.tick(ms);
            }
            20..=31 => self.write(false),
            32..=53 => {
                if let Some(l) = self.leader() {
                    let f = self.pick();
                    if self.below(3) == 0 {
                        self.heartbeat(l, f);
                    } else {
                        self.sync(l, f);
                    }
                }
            }
            54..=67 => {
                let id = self.pick();
                self.flush(id);
            }
            68..=79 => self.deliver(true),
            80..=82 => {
                let id = self.pick();
                self.note(format!("{id} times out"));
                self.elect(id, false);
            }
            83..=85 => {
                if self.faults[1] < CRASHES {
                    self.faults[1] += 1;
                    let id = self.pick();
                    self.crash(id);
                }
            }
            86..=89 => {
                let id = self.pick();
                self.boot(id);
            }
            90..=93 => {
                if self.faults[0] < ROTS {
                    self.rot();
                }
            }
            94..=97 => {
                let id = self.pick();
                self.read_back(id);
            }
            _ => {
                for id in 1..=len64(&self.copies) {
                    self.apply(id);
                }
            }
        }
    }

    /// The calm part: no fault, every copy up, a round each `election.ms`,
    /// each append whole.
    fn calm(&mut self) {
        self.shorts = false;
        for id in 1..=len64(&self.copies) {
            self.boot(id);
        }
        for round in 0..CALM {
            self.tick(E);
            while !self.bag.is_empty() && self.broke.is_none() {
                self.deliver(false);
            }
            if self.leader().is_none() {
                let mut order: Vec<u64> = VOTERS.to_vec();
                order.sort_by_key(|&v| core::cmp::Reverse(last(&self.cc(v).log)));
                for v in order {
                    self.elect(v, false);
                    if self.leader().is_some() {
                        break;
                    }
                }
            }
            if let Some(l) = self.leader() {
                let mine = len(&self.cc(l).log);
                let longer = self.copies.iter().any(|c| c.id != l && len(&c.log) >= mine);
                let wrote = self.cc(l).log.iter().any(|e| self.calm_writes.contains(&(e.term, e.id)));
                if round < 3 || longer || !wrote {
                    self.write(true);
                }
                for f in 1..=len64(&self.copies) {
                    self.sync(l, f);
                }
            }
            for id in 1..=len64(&self.copies) {
                self.flush(id);
            }
            if let Some(l) = self.leader() {
                for f in 1..=len64(&self.copies) {
                    self.sync(l, f);
                }
            }
            for id in 1..=len64(&self.copies) {
                self.apply(id);
            }
            self.check();
            if self.broke.is_some() {
                return;
            }
        }
        self.end();
    }

    /// The calm part's end: repaired, unless at the edge.
    fn end(&mut self) {
        // 1: each committed batch is held good on a disk.
        for (i, &(t, b)) in self.ghost.iter().enumerate() {
            let held = self.copies.iter().any(|c| c.disk.get(i).is_some_and(|e| (e.term, e.id) == (t, b) && !e.bad));
            if !held {
                self.fail(Prop::Lost, format!("no copy holds the committed {}:{t} good", i + 1));
                return;
            }
        }
        let free = len64(
            &VOTERS
                .iter()
                .filter(|&&v| self.cc(v).repair.marks().next().is_none() && !self.cc(v).repair.unsure())
                .collect::<Vec<_>>(),
        );
        let lost_mark = VOTERS.iter().any(|&v| {
            self.cc(v)
                .repair
                .marks()
                .any(|m| !self.copies.iter().any(|o| at(&o.disk, m.index).is_some_and(|e| e.term == m.term && !e.bad)))
        });
        let unsure = VOTERS.iter().any(|&v| self.cc(v).repair.unsure());
        if free < MAJORITY && lost_mark {
            self.reach.edge += 1;
            return;
        }
        let uncommitted = !self.opts.by_term
            && VOTERS.iter().any(|&v| {
                self.cc(v).repair.marks().any(|m| {
                    self.copies
                        .iter()
                        .filter(|o| at(&o.disk, m.index).is_some_and(|e| e.term == m.term && !e.bad))
                        .all(|o| o.commit < m.index)
                })
            });
        if free < MAJORITY && uncommitted {
            self.reach.edge_commit += 1;
            return;
        }
        if free < MAJORITY && unsure && self.leader().is_none() {
            self.reach.edge_unsure += 1;
            return;
        }
        let Some(l) = self.leader() else {
            self.fail(Prop::Stuck, format!("no leader at the calm part's end, {free} voters free"));
            return;
        };
        for id in 1..=len64(&self.copies) {
            let c = self.cc(id);
            if c.repair.marks().next().is_some() || c.repair.unsure() {
                let why = format!(
                    "{id} still holds {:?}, unsure {}, at the calm part's end, {l} leading",
                    c.repair.marks().collect::<Vec<_>>(),
                    c.repair.unsure()
                );
                self.fail(Prop::Stuck, why);
                return;
            }
        }
        let c = self.cc(l);
        let wrote = c.log.iter().any(|e| self.calm_writes.contains(&(e.term, e.id)));
        if !wrote || c.commit != len(&c.log) {
            let why = format!(
                "{l} leads with its log to {} and its commit at {}, a calm write in it {wrote}",
                len(&c.log),
                c.commit
            );
            self.fail(Prop::Stuck, why);
            return;
        }
        self.reach.calm += 1;
    }
}

/// A batch's bytes made bad in place.
fn garble(b: &mut [u8]) {
    let k = b.len() / 2;
    if let Some(x) = b.get_mut(k) {
        *x ^= 0x40;
    }
}

fn len64<T>(v: &[T]) -> u64 {
    u64::try_from(v.len()).unwrap()
}

/// One drawn run of `steps` steps and its calm part, each property checked
/// after each step. Stops at the first property broken.
pub fn run(seed: u64, steps: u64) -> World {
    let mut w = World::new(seed);
    for _ in 0..steps {
        w.step();
        w.check();
        if w.broke.is_some() {
            return w;
        }
    }
    w.calm();
    w
}

/// The review's case (HEAL 2.12 item 1, fixed at G13's review): leader 1
/// commits index 3 on copies 1 and 3; copy 3 crashes and its flushed end
/// row, index 3, goes bad, so boot cuts it and the copy is unsure; leader
/// 1's heartbeat carries its commit held to its stale match for copy 3 (3)
/// and to copy 3's last index (2), which lands on entry 2, of the leader's
/// term; leader 1 goes down, and copy 3 stands for copy 2's vote. Copy 2
/// never had index 3. Gives the world after the stand and a calm part.
pub fn unsure_after_a_heartbeat_below_its_cut() -> World {
    let mut w = World::three(5);
    w.write(false);
    w.write(false);
    w.sync(1, 3);
    w.flush(3);
    w.flush(1);
    w.sync(1, 3);
    w.flush(1);
    if (w.cc(1).commit, len(&w.cc(2).log)) != (3, 1) {
        w.fail(Prop::Script, "3 is not committed on 1 and 3 alone".into());
        return w;
    }
    w.crash(3);
    w.c(3).disk[2].bad = true;
    w.boot(3);
    if !w.cc(3).repair.unsure() {
        w.fail(Prop::Script, "3 boots sure".into());
        return w;
    }
    w.heartbeat(1, 3);
    w.flush(3);
    w.note(format!("3 unsure after the heartbeat: {}", w.cc(3).repair.unsure()));
    w.crash(1);
    w.elect(3, false);
    w.check();
    if w.broke.is_none() {
        w.calm();
    }
    w
}

/// The flushed batch at `index` goes bad on `id`, in its log as on its
/// disk, and `id` reads it.
fn spoil(w: &mut World, id: u64, index: u64) {
    let c = w.c(id);
    c.disk[slot(index)].bad = true;
    c.log[slot(index)].bad = true;
    let term = c.disk[slot(index)].term;
    w.note(format!("{index}:{term} goes bad on {id}"));
    w.found(id, index, term);
}

/// Takes from the bag the messages to `to` and gives them to it.
fn hand_to(w: &mut World, to: u64) {
    let mine: Vec<Vec<u8>> = w.bag.iter().filter(|(t, _)| *t == to).map(|(_, b)| b.clone()).collect();
    w.bag.retain(|(t, _)| *t != to);
    for bytes in mine {
        w.take(to, &read(&bytes));
    }
}

/// An answer of another term (HEAL 2.12 item 2), which the drawn runs do
/// not bring: copy 2 leads at term 2 and its new batch, index 2, reaches
/// the learner only; it goes bad there, the learner asks, and copy 2's
/// answer for (2, 2) stays in flight. Copy 3 leads at term 3 with copy 1's
/// vote, and its own new batch at index 2 replaces the learner's; that one
/// goes bad on the learner too, which marks (2, 3). Then copy 2's old
/// answer comes. A peer answers before its commit covers the entry here
/// (`by_term`): with it off no peer answers for an entry a later leader
/// can replace. Gives the world after the answer, the learner's repair and
/// a calm part.
pub fn a_late_answer_after_a_replacement() -> World {
    let mut w = World::four(9, Opts { by_term: true, ..Opts::new(E) });
    w.elect(2, false);
    w.sync(2, LEARNER);
    w.flush(2);
    w.flush(LEARNER);
    spoil(&mut w, LEARNER, 2);
    hand_to(&mut w, 2);
    let Some(at) = w.bag.iter().position(|(to, _)| *to == LEARNER) else {
        w.fail(Prop::Script, "2 does not answer the learner".into());
        return w;
    };
    let (_, late) = w.bag.remove(at);
    hand_to(&mut w, 1);
    hand_to(&mut w, 3);
    w.elect(3, false);
    if w.leader() != Some(3) {
        w.fail(Prop::Script, "3 does not lead at 3".into());
        return w;
    }
    w.flush(3);
    w.sync(3, LEARNER);
    w.flush(LEARNER);
    w.check();
    spoil(&mut w, LEARNER, 2);
    let marks: Vec<Mark> = w.cc(LEARNER).repair.marks().collect();
    if marks != [Mark { index: 2, term: 3 }] {
        w.fail(Prop::Script, format!("the learner holds {marks:?}, not the new batch's mark"));
        return w;
    }
    w.note(format!("2's answer for 2:2 comes to {LEARNER}"));
    w.take(LEARNER, &read(&late));
    w.flush(LEARNER);
    w.check();
    if w.broke.is_none() {
        w.calm();
    }
    w
}

/// A kept batch whose entry a leader's append replaced before its repair
/// row's flush (HEAL 2.12, "What Node and `io` do"): copy 2 leads at term
/// 2 and its new batch, index 2, reaches the learner only; it goes bad
/// there, and the learner keeps copy 2's answer, its repair row not yet
/// flushed. Copy 3 leads at term 3 with copy 1's vote, commits its own
/// batch at index 2 on copies 1 and 3, and its append replaces the
/// learner's index 2 and carries its commit there before the learner's
/// flush. The flush's cut drops the mark, and `flushed` gives false, so the
/// kept batch, another history's, is not applied. Needs the seam on, as
/// [`a_late_answer_after_a_replacement`] does. Gives the world after the
/// flush and a calm part.
pub fn a_keep_replaced_before_its_flush() -> World {
    let mut w = World::four(11, Opts { by_term: true, ..Opts::new(E) });
    w.elect(2, false);
    w.sync(2, LEARNER);
    w.flush(2);
    w.flush(LEARNER);
    spoil(&mut w, LEARNER, 2);
    for id in [2, 1, 3, LEARNER] {
        hand_to(&mut w, id);
    }
    if w.cc(LEARNER).kept.len() != 1 {
        w.fail(Prop::Script, "the learner keeps no batch".into());
        return w;
    }
    w.elect(3, false);
    w.flush(3);
    w.sync(3, 1);
    w.flush(1);
    w.sync(3, 1);
    if (w.leader(), w.cc(3).commit) != (Some(3), 2) {
        w.fail(Prop::Script, "3 does not lead and commit its batch at 2".into());
        return w;
    }
    w.sync(3, LEARNER);
    w.flush(LEARNER);
    w.check();
    if w.broke.is_none() {
        w.calm();
    }
    w
}

/// HEAL 7.2 item 14, the review's case, on the plain Raft stand-in: copy 2
/// leads at term 2 with copy 3's vote while copy 1, its leader at term 1,
/// does not hear it, and still leads. With `lost`, copy 3's vote row, the
/// last row of its journal, goes bad: boot cuts it, so copy 3 comes back
/// unsure at term 1, its vote for copy 2 gone; without, it comes back at
/// term 2. Copy 1 writes a batch at term 1 and sends it to copy 3, then
/// copy 2 sends its own. With the row kept, copy 3 refuses copy
/// 1's term and copy 1 steps down; with it lost, copy 3 takes copy 1's
/// batch, copy 1 commits it on copies 1 and 3, and copy 2's append of its
/// own new batch then replaces it on copy 3 and commits there: a committed
/// batch lost. Copy 3's log ends at term 1, so `takes` does not stop it: no
/// guard of the copy's own bounds the term it lost. Gives the world after
/// copy 2's commit, and a calm part if nothing broke.
pub fn a_vote_row_lost_at_the_journals_end(lost: bool) -> World {
    let mut w = World::three(13);
    w.c(1).up = false;
    w.elect(2, false);
    w.c(1).up = true;
    if (w.cc(1).lead, w.cc(2).lead, w.cc(3).voted) != (1, 2, 2) {
        w.fail(Prop::Script, "2 does not lead at 2 with 3's vote beside 1".into());
        return w;
    }
    w.flush(2);
    w.crash(3);
    if lost {
        let c = w.c(3);
        c.term = 1;
        c.voted = 1;
        c.unsure_file = true;
        w.note("3's vote row goes bad at its journal's end".into());
    }
    w.boot(3);
    w.write(false);
    w.sync(1, 3);
    w.flush(3);
    w.flush(1);
    w.sync(1, 3);
    w.check();
    w.sync(2, 3);
    w.flush(3);
    w.sync(2, 3);
    w.check();
    if w.broke.is_none() {
        w.calm();
    }
    w
}
