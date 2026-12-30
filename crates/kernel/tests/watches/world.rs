//! Servers drawn at random (spec/HEAL.md 2.8): each server a front with its
//! judge (`Watch`), a main thread that takes or pauses, and two kernel
//! threads, each with its verdict (`Told`), told by hand-offs that come
//! late by drawn lags; four groups of three voters, a group on one thread
//! of each server, each copy a plain Raft stand-in (pre-vote, the leader's
//! lease, transfers by `TIMEOUT-NOW`) with its `Heal` beside it, wired as
//! the page says Node will wire them:
//! - the front is handed each take and each wait (an apply's notices, a
//!   call handed up) and ticks every step; each verdict change goes to each
//!   thread as a hand-off, and at a change each copy's heal is told;
//! - a copy a thread follows ticks only while `Told::stands`, else as by
//!   `tick_quiesced`, its count moving and no stand; a `TIMEOUT-NOW` is
//!   stepped in only when `Pull::takes`, given the verdict, says so;
//! - each `APPENDED` is written by `wire::raft::put_appended` with
//!   `Told::unhealthy` as its bit 5, read back by the leader, and fed
//!   to its heal; a leader's heal ticks every step, and its transfer is
//!   Raft's: writes refused, the target caught up, its `TIMEOUT-NOW`, an
//!   abort after `election.ms`;
//! - a call that reaches a leader is answered `busy` while `Told::busy`,
//!   else handed up to the main thread.
//!
//! Faults, drawn: main-thread pauses, shorter than W or longer, and in
//! one run in four only shorter; crashes, each a new life with a new
//! front, threads and main thread; messages lost or late; writes and
//! calls. Each run ends in a calm part of 15 s: every server up, no loss,
//! short lags, no writes, and each main thread either stalled for the
//! whole part or healthy.
//!
//! The properties are read from the world's own truth: the verdict each
//! thread was handed (`truth`), the main thread's real waits and takes,
//! the logs; never from what a `Told` says. P0, the judge follows its
//! plain model and counts each change it gave (`Watch::flips`); P1, at the calm part's end no stalled server leads a group
//! with a healthy follower that holds every entry; P2, no copy stands, by
//! its own timer or a `TIMEOUT-NOW`, while its thread is told stalled; P3,
//! no transfer goes to a follower whose last answer was sent while its
//! thread was told stalled; P4, at the end every group has a leader, some
//! elected on a stalled server's vote; P5, in a run whose pauses are all
//! shorter than W no verdict is stalled and nothing is handed away, and in
//! any run every transfer is given while its leader's thread is told
//! stalled; P6, a call to a leader is answered `busy` exactly while its
//! thread is told stalled.

use alloc::collections::VecDeque;

use kernel::heal::{Facts, Fx, Heal, Out, Pull};
use kernel::watch::{Told, Verdict, Watch};
use wire::line::call::TAKE;
use wire::raft::{self, Appended, Head, Kind, Raft};
use wire::tape::Group;

use super::{hold, WAIT};
use crate::heals::{self, peer, Built, Draw, NOW, OPTS, SETTLE, WON};

/// The world's step, in milliseconds.
pub const TICK: u64 = 10;
/// `election.ms`: a timeout is drawn in [`ELECTION`, 2 x [`ELECTION`]).
pub const ELECTION: u64 = 500;
/// The leader's heartbeat interval.
pub const BEAT: u64 = 100;
/// Servers, groups and kernel threads a server; group `g` is on thread
/// `g % THREADS` of every server.
pub const SERVERS: usize = 3;
pub const GROUPS: usize = 4;
pub const THREADS: usize = 2;
/// Every copy's log at the start: this many entries of term 1, committed.
const BASE: u64 = 12;
/// The chaos part's length and the calm part's.
pub const CHAOS: u64 = 30_000;
pub const CALM: u64 = 15_000;
/// Drawn runs for each property's row.
pub const SEEDS: u64 = 120;

/// The properties, by number.
pub const P0: usize = 0;
pub const P1: usize = 1;
pub const P2: usize = 2;
pub const P3: usize = 3;
pub const P4: usize = 4;
pub const P5: usize = 5;
pub const P6: usize = 6;
/// The world itself: an output the stand-in does not expect.
pub const WORLD: usize = 7;

/// A copy's Raft role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Follower,
    PreCandidate,
    Candidate,
    Leader,
}

/// A message between two copies of one group.
#[derive(Clone, Debug)]
enum Msg {
    Vote {
        term: u64,
        last: u64,
        last_term: u64,
        pre: bool,
        force: bool,
    },
    Voted {
        term: u64,
        granted: bool,
        pre: bool,
    },
    Append {
        term: u64,
        prev: u64,
        prev_term: u64,
        entries: Vec<u64>,
        commit: u64,
    },
    /// `APPENDED`'s bytes as `wire` writes them, and the sender's truth:
    /// whether its thread had been handed a stalled verdict.
    Appended {
        bytes: Vec<u8>,
        truth: bool,
    },
    TimeoutNow {
        term: u64,
    },
}

/// One copy of one group.
pub struct Copy {
    pub term: u64,
    /// The server it voted for in its term, plus 1; 0 for none.
    voted: usize,
    /// Each entry's term; entry `i` is `log[i - 1]`.
    pub log: Vec<u64>,
    pub commit: u64,
    pub role: Role,
    pub lead: Option<usize>,
    pub elapsed: u64,
    pub timeout: u64,
    votes: [bool; SERVERS],
    /// Whether each grant came from a server whose thread was told stalled.
    stalled_votes: [bool; SERVERS],
    next: [u64; SERVERS],
    matched: [u64; SERVERS],
    heard: [u64; SERVERS],
    /// The truth each follower's last answer carried.
    said: [bool; SERVERS],
    beat: u64,
    quorum_at: u64,
    transfer: Option<(usize, u64)>,
    pub heal: Heal,
    pull: Pull,
}

impl Copy {
    fn new() -> Copy {
        Copy {
            term: 1,
            voted: 0,
            log: vec![1; usize::try_from(BASE).unwrap()],
            commit: BASE,
            role: Role::Follower,
            lead: None,
            elapsed: 0,
            timeout: ELECTION,
            votes: [false; SERVERS],
            stalled_votes: [false; SERVERS],
            next: [BASE + 1; SERVERS],
            matched: [0; SERVERS],
            heard: [0; SERVERS],
            said: [false; SERVERS],
            beat: 0,
            quorum_at: 0,
            transfer: None,
            heal: Heal::new(OPTS),
            pull: Pull::new(SETTLE, WON),
        }
    }

    pub fn last(&self) -> u64 {
        u64::try_from(self.log.len()).unwrap()
    }

    fn term_at(&self, i: u64) -> u64 {
        if i == 0 {
            0
        } else {
            self.log.get(usize::try_from(i - 1).unwrap()).copied().unwrap_or(0)
        }
    }
}

/// A kernel thread: its verdict, the verdict the world handed it, and the
/// hand-offs on their way.
pub struct Thread {
    pub told: Told,
    pub truth: bool,
    /// A scripted lag for every hand-off to it.
    pub lag: Option<u64>,
    inbox: VecDeque<(u64, Verdict)>,
}

impl Thread {
    fn new() -> Thread {
        Thread { told: Told::new(), truth: false, lag: None, inbox: VecDeque::new() }
    }
}

/// The main thread: paused until a time, and the first wait since its last
/// take.
pub struct Main {
    pub until: u64,
    pub since: Option<u64>,
    idle: u64,
}

/// One server.
pub struct Server {
    pub up: bool,
    back: u64,
    pub watch: Watch,
    /// The judge's plain model: the verdict it must have given.
    model: bool,
    /// The verdict changes this life's judge gave, which it must count.
    changes: u64,
    pub threads: Vec<Thread>,
    pub main: Main,
    built: Built,
    pub copies: Vec<Copy>,
}

/// What a run reached, so a row does not hold on runs that never met its
/// case.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reach {
    pub stalls: u64,
    pub transfers: u64,
    pub stalled_leaders: u64,
    pub gap_wins: u64,
    pub stalled_vote_wins: u64,
    pub busy: u64,
    pub handed_up: u64,
    pub stalled_stands_held: u64,
    pub calm_stalled: u64,
}

/// The world.
pub struct World {
    pub now: u64,
    d: Draw,
    pub servers: Vec<Server>,
    net: Vec<(u64, u64, usize, usize, usize, Msg)>,
    seq: u64,
    /// No drawn fault: the scripted row moves it by hand.
    script: bool,
    pub calm: bool,
    /// Every pause shorter than W.
    pub short: bool,
    pub broke: [Option<String>; 8],
    pub reach: Reach,
    /// Each win: its time, server, group, and whether its server's front
    /// said stalled while its thread was not told.
    pub wins: Vec<(u64, usize, usize, bool)>,
    /// Each transfer a heal gave: its time, server, group and target.
    pub transfers: Vec<(u64, usize, usize, usize)>,
}

/// The server with peer id `p`.
fn index_of(p: u64) -> Option<usize> {
    (0..SERVERS).find(|&s| peer(letter(s)) == p)
}

fn letter(s: usize) -> u8 {
    u8::try_from(s).unwrap()
}

impl World {
    /// A world of `seed`; scripted, no fault is drawn.
    #[must_use]
    pub fn new(seed: u64, script: bool) -> World {
        let mut d = Draw(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x5eed);
        let short = !script && d.one_in(4);
        let preferred = match d.below(3) {
            0 => None,
            k => Some(u8::try_from(k).unwrap()),
        };
        let mut servers = Vec::new();
        for s in 0..SERVERS {
            let w = heals::W { me: letter(s), preferred, ..heals::healthy() };
            let mut copies: Vec<Copy> = (0..GROUPS).map(|_| Copy::new()).collect();
            for c in &mut copies {
                c.timeout = ELECTION + d.below(ELECTION);
            }
            servers.push(Server {
                up: true,
                back: 0,
                watch: Watch::new(WAIT),
                model: false,
                changes: 0,
                threads: (0..THREADS).map(|_| Thread::new()).collect(),
                main: Main { until: 0, since: None, idle: NOW },
                built: w.build(),
                copies,
            });
        }
        let mut world = World {
            now: NOW,
            d,
            servers,
            net: Vec::new(),
            seq: 0,
            script,
            calm: false,
            short,
            broke: Default::default(),
            reach: Reach::default(),
            wins: Vec::new(),
            transfers: Vec::new(),
        };
        // Group g starts led by server g % 3, every follower holding it.
        for g in 0..GROUPS {
            let s = g % SERVERS;
            world.lead(s, g);
            let log = world.servers[s].copies[g].log.clone();
            for f in 0..SERVERS {
                world.servers[s].copies[g].matched[f] = BASE + 1;
                world.servers[s].copies[g].next[f] = BASE + 2;
                world.servers[f].copies[g].log.clone_from(&log);
                world.servers[f].copies[g].lead = Some(s);
            }
        }
        world.wins.clear();
        world
    }

    fn broke(&mut self, p: usize, why: String) {
        if self.broke[p].is_none() {
            self.broke[p] = Some(format!("at {} ms: {why}", self.now - NOW));
        }
    }

    /// A run: the chaos part, then the calm part, then the checks at its
    /// end.
    #[must_use]
    pub fn run(seed: u64) -> World {
        let mut w = World::new(seed, false);
        let end = NOW + CHAOS;
        while w.now < end {
            w.step();
        }
        w.calm();
        let end = w.now + CALM;
        while w.now < end {
            w.step();
        }
        w.check_at_rest();
        w
    }

    /// One step of [`TICK`].
    pub fn step(&mut self) {
        self.deliver();
        for s in 0..SERVERS {
            if self.servers[s].up {
                self.main(s);
                self.front(s);
                self.hand_offs(s);
            }
        }
        for s in 0..SERVERS {
            if self.servers[s].up {
                for g in 0..GROUPS {
                    self.tick(s, g);
                }
            }
        }
        if !self.script {
            self.faults();
        }
        self.now += TICK;
    }

    // The front, the main thread and the hand-offs.

    /// A wait at server `s`: something is there for its main thread.
    pub fn need(&mut self, s: usize) {
        let now = self.now;
        let sv = &mut self.servers[s];
        if sv.main.since.is_none() {
            sv.main.since = Some(now);
        }
        sv.watch.woke(now);
    }

    fn main(&mut self, s: usize) {
        let now = self.now;
        if self.servers[s].main.until > now {
            return;
        }
        let waiting = self.servers[s].main.since.is_some_and(|t| t < now);
        if waiting || now >= self.servers[s].main.idle {
            let v = self.servers[s].watch.called(TAKE, now);
            let sv = &mut self.servers[s];
            sv.main.since = None;
            sv.model = false;
            sv.main.idle = now + 100 + self.d.below(400);
            if let Some(v) = v {
                self.verdict(s, v);
            }
        }
        if self.d.one_in(10) {
            let call = [1, 3, 4, 6, 7, 9][usize::try_from(self.d.below(6)).unwrap()];
            if let Some(v) = self.servers[s].watch.called(call, now) {
                self.broke(P0, format!("server {s}'s call {call} gave {v:?}"));
            }
        }
    }

    fn front(&mut self, s: usize) {
        let now = self.now;
        let v = self.servers[s].watch.tick(now);
        let sv = &mut self.servers[s];
        if sv.main.since.is_some_and(|t| now >= t + WAIT) {
            sv.model = true;
        }
        let (model, stalled) = (sv.model, sv.watch.stalled());
        if let Some(v) = v {
            self.verdict(s, v);
        }
        if model != stalled {
            self.broke(P0, format!("server {s}'s judge says stalled {stalled}, its model {model}"));
        }
        let (flips, changes) = (self.servers[s].watch.flips(), self.servers[s].changes);
        if flips != changes {
            self.broke(P0, format!("server {s}'s judge counts {flips} changes, and gave {changes}"));
        }
    }

    /// A verdict change at server `s`'s front: a hand-off to each thread.
    fn verdict(&mut self, s: usize, v: Verdict) {
        self.servers[s].changes += 1;
        if v == Verdict::Stalled {
            self.reach.stalls += 1;
            if self.short {
                self.broke(P5, format!("server {s} judged stalled in a run of short pauses"));
            }
        }
        for k in 0..THREADS {
            let lag = match self.servers[s].threads[k].lag {
                Some(l) => l,
                None if self.calm || self.script => self.d.below(20),
                None if self.d.one_in(8) => 200 + self.d.below(1_300),
                None => self.d.below(30),
            };
            let t = &mut self.servers[s].threads[k];
            let at = (self.now + lag).max(t.inbox.back().map_or(0, |&(a, _)| a));
            t.inbox.push_back((at, v));
        }
    }

    fn hand_offs(&mut self, s: usize) {
        for k in 0..THREADS {
            while let Some(&(at, v)) = self.servers[s].threads[k].inbox.front() {
                if at > self.now {
                    break;
                }
                let sv = &mut self.servers[s];
                let t = &mut sv.threads[k];
                t.inbox.pop_front();
                t.truth = v == Verdict::Stalled;
                if t.told.told(v) {
                    let away = t.told.hands_away();
                    for g in (k..GROUPS).step_by(THREADS) {
                        sv.copies[g].heal.stalled(away);
                    }
                }
            }
        }
    }

    // The network.

    fn send(&mut self, from: usize, to: usize, g: usize, m: Msg) {
        if !self.script && !self.calm && self.d.one_in(30) {
            return;
        }
        let delay = 2 + self.d.below(if self.calm || self.script { 15 } else { 40 });
        self.seq += 1;
        self.net.push((self.now + delay, self.seq, from, to, g, m));
    }

    fn deliver(&mut self) {
        let now = self.now;
        let mut due: Vec<_> = Vec::new();
        let mut k = 0;
        while k < self.net.len() {
            if self.net[k].0 <= now {
                due.push(self.net.swap_remove(k));
            } else {
                k += 1;
            }
        }
        due.sort_by_key(|m| (m.0, m.1));
        for (_, _, from, to, g, m) in due {
            if self.servers[to].up {
                self.receive(from, to, g, m);
            }
        }
    }

    // Raft.

    fn reset(&mut self, s: usize, g: usize) {
        let t = ELECTION + self.d.below(ELECTION);
        let c = &mut self.servers[s].copies[g];
        c.elapsed = 0;
        c.timeout = t;
    }

    fn follow(&mut self, s: usize, g: usize, term: u64, lead: Option<usize>) {
        let c = &mut self.servers[s].copies[g];
        if term > c.term {
            c.term = term;
            c.voted = 0;
        }
        c.role = Role::Follower;
        c.lead = lead;
        c.transfer = None;
        self.reset(s, g);
    }

    fn lead(&mut self, s: usize, g: usize) {
        let now = self.now;
        let front = self.servers[s].watch.stalled();
        let k = g % THREADS;
        let truth = self.servers[s].threads[k].truth;
        let c = &mut self.servers[s].copies[g];
        c.role = Role::Leader;
        c.lead = Some(s);
        c.log.push(c.term);
        let last = c.last();
        c.next = [last; SERVERS];
        c.matched = [0; SERVERS];
        c.matched[s] = last;
        c.heard = [now; SERVERS];
        c.said = [false; SERVERS];
        c.beat = now;
        c.quorum_at = now;
        c.transfer = None;
        c.heal.lead(last);
        let stalled_vote = (0..SERVERS).any(|f| f != s && c.votes[f] && c.stalled_votes[f]);
        if stalled_vote {
            self.reach.stalled_vote_wins += 1;
        }
        let gap = front && !truth;
        if gap {
            self.reach.gap_wins += 1;
        }
        self.wins.push((now, s, g, gap));
    }

    /// A stand: a pre-vote, or with `force` (a `TIMEOUT-NOW`) a vote at
    /// once.
    fn stand(&mut self, s: usize, g: usize, force: bool) {
        let k = g % THREADS;
        if self.servers[s].threads[k].truth {
            self.broke(P2, format!("server {s} stood for group {g} while its thread was told stalled"));
        }
        self.reset(s, g);
        let pre = !force;
        let c = &mut self.servers[s].copies[g];
        if pre {
            c.role = Role::PreCandidate;
        } else {
            c.term += 1;
            c.voted = s + 1;
            c.role = Role::Candidate;
        }
        c.lead = None;
        c.votes = [false; SERVERS];
        c.stalled_votes = [false; SERVERS];
        c.votes[s] = true;
        let term = if pre { c.term + 1 } else { c.term };
        let (last, last_term) = (c.last(), c.term_at(c.last()));
        for f in (0..SERVERS).filter(|&f| f != s) {
            self.send(s, f, g, Msg::Vote { term, last, last_term, pre, force });
        }
    }

    fn receive(&mut self, from: usize, to: usize, g: usize, m: Msg) {
        match m {
            Msg::Vote { term, last, last_term, pre, force } => {
                self.vote(from, to, g, term, last, last_term, pre, force)
            }
            Msg::Voted { term, granted, pre } => self.voted(from, to, g, term, granted, pre),
            Msg::Append { term, prev, prev_term, entries, commit } => {
                self.append(from, to, g, term, prev, prev_term, &entries, commit);
            }
            Msg::Appended { bytes, truth } => self.appended(from, to, g, &bytes, truth),
            Msg::TimeoutNow { term } => {
                let k = g % THREADS;
                let c = &self.servers[to].copies[g];
                if term != c.term || c.role != Role::Follower {
                    return;
                }
                let stalled = self.servers[to].threads[k].told.stalled();
                if c.pull.takes(false, false, stalled) {
                    self.stand(to, g, true);
                } else {
                    self.reach.stalled_stands_held += 1;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
    fn vote(&mut self, from: usize, to: usize, g: usize, term: u64, last: u64, last_term: u64, pre: bool, force: bool) {
        let truth = self.servers[to].threads[g % THREADS].truth;
        let c = &self.servers[to].copies[g];
        if term > c.term && !force && c.lead.is_some() && c.elapsed < ELECTION {
            return;
        }
        if term < c.term {
            let t = c.term;
            self.send(to, from, g, Msg::Voted { term: t, granted: false, pre });
            return;
        }
        let fresh = last_term > c.term_at(c.last()) || (last_term == c.term_at(c.last()) && last >= c.last());
        if pre {
            let can = c.voted == from + 1 || (c.voted == 0 && c.lead.is_none()) || term > c.term;
            let granted = can && fresh;
            let t = if granted { term } else { c.term };
            self.send(to, from, g, Msg::Voted { term: t, granted, pre: true });
            return;
        }
        if term > c.term {
            self.follow(to, g, term, None);
        }
        let c = &mut self.servers[to].copies[g];
        let granted = (c.voted == from + 1 || (c.voted == 0 && c.lead.is_none())) && fresh;
        if granted {
            c.voted = from + 1;
        }
        let t = c.term;
        if granted {
            self.reset(to, g);
        }
        // The grant carries its sender's truth for the reach count only.
        self.send(to, from, g, Msg::Voted { term: t, granted, pre: false });
        if granted && truth {
            // Counted at the candidate when it wins.
            self.servers[from].copies[g].stalled_votes[to] = true;
        }
    }

    fn voted(&mut self, from: usize, to: usize, g: usize, term: u64, granted: bool, pre: bool) {
        let c = &self.servers[to].copies[g];
        if !(pre && granted) && term > c.term {
            self.follow(to, g, term, None);
            return;
        }
        let c = &mut self.servers[to].copies[g];
        let majority = |v: &[bool; SERVERS]| v.iter().filter(|&&x| x).count() * 2 > SERVERS;
        if pre && granted && c.role == Role::PreCandidate && term == c.term + 1 {
            c.votes[from] = true;
            if majority(&c.votes) {
                self.stand_after_pre_vote(to, g);
            }
        } else if !pre && granted && c.role == Role::Candidate && term == c.term {
            c.votes[from] = true;
            if majority(&c.votes) {
                self.lead(to, g);
            }
        }
    }

    /// The real election after a pre-vote won: the thread was let stand at
    /// the pre-vote, so it is not checked again (the gap's own reading).
    fn stand_after_pre_vote(&mut self, s: usize, g: usize) {
        self.reset(s, g);
        let c = &mut self.servers[s].copies[g];
        c.term += 1;
        c.voted = s + 1;
        c.role = Role::Candidate;
        c.lead = None;
        c.votes = [false; SERVERS];
        c.stalled_votes = [false; SERVERS];
        c.votes[s] = true;
        let (term, last, last_term) = (c.term, c.last(), c.term_at(c.last()));
        for f in (0..SERVERS).filter(|&f| f != s) {
            self.send(s, f, g, Msg::Vote { term, last, last_term, pre: false, force: false });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn append(
        &mut self,
        from: usize,
        to: usize,
        g: usize,
        term: u64,
        prev: u64,
        prev_term: u64,
        entries: &[u64],
        commit: u64,
    ) {
        let c = &self.servers[to].copies[g];
        if term < c.term {
            let (t, last) = (c.term, c.last());
            self.answer(to, from, g, t, false, last);
            return;
        }
        if term > c.term || c.role != Role::Follower || c.lead != Some(from) {
            self.follow(to, g, term, Some(from));
        } else {
            self.servers[to].copies[g].elapsed = 0;
        }
        let c = &mut self.servers[to].copies[g];
        if prev > c.last() || c.term_at(prev) != prev_term {
            let hint = c.last().min(prev.saturating_sub(1));
            let t = c.term;
            self.answer(to, from, g, t, false, hint);
            return;
        }
        for (i, &e) in (prev + 1..).zip(entries) {
            if i <= c.last() && c.term_at(i) != e {
                c.log.truncate(usize::try_from(i - 1).unwrap());
            }
            if i > c.last() {
                c.log.push(e);
            }
        }
        let matched = prev + u64::try_from(entries.len()).unwrap();
        let new = c.commit.max(commit.min(matched));
        let moved = new > c.commit;
        c.commit = new;
        let t = c.term;
        if moved {
            self.need(to);
        }
        self.answer(to, from, g, t, true, matched);
    }

    /// An `APPENDED` from `s` to `to`, written as Node writes it.
    fn answer(&mut self, s: usize, to: usize, g: usize, term: u64, ok: bool, index: u64) {
        let t = &self.servers[s].threads[g % THREADS];
        let (unhealthy, truth) = (t.told.unhealthy(), t.truth);
        let a = Appended {
            head: Head {
                group: Group { resource: [7; 16], group: u16::try_from(g).unwrap() },
                incarnation: 0,
                from: peer(letter(s)),
                to: peer(letter(to)),
                term,
            },
            index: if ok { index } else { 0 },
            hint_index: if ok { 0 } else { index },
            hint_term: 0,
            kind: Kind::Entries,
            refused: !ok,
            context: None,
            unhealthy,
        };
        let mut bytes = Vec::new();
        raft::put_appended(&mut bytes, &a).expect("an APPENDED written");
        self.send(s, to, g, Msg::Appended { bytes, truth });
    }

    fn appended(&mut self, from: usize, to: usize, g: usize, bytes: &[u8], truth: bool) {
        let read = raft::read(bytes[0], bytes[1], &bytes[6..], raft::MOST).expect("an APPENDED read");
        let Raft::Appended(a) = read else {
            self.broke(WORLD, "an APPENDED read as another message".into());
            return;
        };
        let now = self.now;
        let c = &self.servers[to].copies[g];
        if a.head.term > c.term {
            self.follow(to, g, a.head.term, None);
            return;
        }
        if c.role != Role::Leader || a.head.term != c.term {
            return;
        }
        let p = peer(letter(from));
        let c = &mut self.servers[to].copies[g];
        c.heard[from] = now;
        c.said[from] = truth;
        if a.refused {
            c.next[from] = c.next[from].saturating_sub(1).min(a.hint_index + 1).max(1);
            c.heal.refused(p, a.unhealthy, now);
            return;
        }
        c.matched[from] = c.matched[from].max(a.index);
        c.next[from] = c.matched[from] + 1;
        c.heal.answer(p, a.index, a.unhealthy, now);
        let mut m = c.matched;
        m[to] = c.last();
        m.sort_unstable();
        let at = m[SERVERS / 2];
        let mut moved = false;
        if at > c.commit && c.term_at(at) == c.term {
            c.commit = at;
            moved = true;
        }
        let send_now = c.transfer.is_some_and(|(x, _)| x == from) && c.matched[from] == c.last();
        let term = c.term;
        if moved {
            self.need(to);
        }
        if send_now {
            self.send(to, from, g, Msg::TimeoutNow { term });
        }
    }

    fn tick(&mut self, s: usize, g: usize) {
        let k = g % THREADS;
        if self.servers[s].copies[g].role == Role::Leader {
            self.tick_leader(s, g);
            return;
        }
        let stands = self.servers[s].threads[k].told.stands();
        let c = &mut self.servers[s].copies[g];
        c.elapsed += TICK;
        if stands && c.elapsed >= c.timeout {
            self.stand(s, g, false);
        }
    }

    fn tick_leader(&mut self, s: usize, g: usize) {
        let now = self.now;
        let c = &mut self.servers[s].copies[g];
        // The lease: step down once no majority answered since the last
        // check, an `election.ms` ago.
        if now >= c.quorum_at + ELECTION {
            let heard = (0..SERVERS).filter(|&f| f == s || c.heard[f] >= c.quorum_at).count();
            c.quorum_at = now;
            if heard * 2 <= SERVERS {
                let term = c.term;
                self.follow(s, g, term, None);
                return;
            }
        }
        let c = &mut self.servers[s].copies[g];
        if c.transfer.is_some_and(|(_, at)| now >= at + ELECTION) {
            c.transfer = None;
        }
        if now >= c.beat {
            c.beat = now + BEAT;
            let (term, commit) = (c.term, c.commit);
            let mut sends = Vec::new();
            for f in (0..SERVERS).filter(|&f| f != s) {
                let prev = c.next[f] - 1;
                let from = usize::try_from(prev).unwrap();
                let to = c.log.len().min(from + 8);
                sends.push((f, prev, c.term_at(prev), c.log[from..to].to_vec()));
            }
            for (f, prev, prev_term, entries) in sends {
                self.send(s, f, g, Msg::Append { term, prev, prev_term, entries, commit });
            }
        }
        self.heal(s, g);
    }

    fn heal(&mut self, s: usize, g: usize) {
        let now = self.now;
        let truth = self.servers[s].threads[g % THREADS].truth;
        if truth {
            self.reach.stalled_leaders += 1;
        }
        let out = {
            let sv = &mut self.servers[s];
            let b = &sv.built;
            let c = &mut sv.copies[g];
            let f = Facts {
                now,
                voters: &b.voters,
                learners: &b.learners,
                joint: false,
                config_at: b.config_at,
                applied: c.commit,
                commit: c.commit,
                machines: &b.machines,
                words: &b.words,
                home: &b.home,
                own: &b.own,
            };
            let mut fx = Fx::new();
            c.heal.tick(&f, &mut fx)
        };
        match out {
            None => {}
            Some(Out::Transfer { to, .. }) => {
                let Some(x) = index_of(to) else {
                    self.broke(WORLD, format!("a transfer to an unknown machine {to}"));
                    return;
                };
                let c = &mut self.servers[s].copies[g];
                let said = c.said[x];
                c.transfer = Some((x, now));
                let send_now = c.matched[x] == c.last();
                let term = c.term;
                self.reach.transfers += 1;
                self.transfers.push((now, s, g, x));
                if said {
                    self.broke(
                        P3,
                        format!("server {s} handed group {g} to server {x}, whose last answer was sent stalled"),
                    );
                }
                if !truth {
                    self.broke(P5, format!("server {s} handed group {g} away while its thread was told healthy"));
                }
                if send_now {
                    self.send(s, x, g, Msg::TimeoutNow { term });
                }
            }
            Some(other) => self.broke(WORLD, format!("server {s}'s heal of group {g} gave {other:?}")),
        }
    }

    // Writes, calls and faults.

    /// A write to group `g` at its leader, if one is up and not handing
    /// over.
    fn write(&mut self, g: usize) {
        for s in 0..SERVERS {
            let up = self.servers[s].up;
            let c = &mut self.servers[s].copies[g];
            if up && c.role == Role::Leader && c.transfer.is_none() {
                let t = c.term;
                c.log.push(t);
                let last = c.last();
                c.matched[s] = last;
                return;
            }
        }
    }

    /// A call to group `g` at a leader: `busy` while its thread says so,
    /// else handed up to the main thread.
    pub fn call(&mut self, g: usize) {
        let k = g % THREADS;
        for s in 0..SERVERS {
            if !self.servers[s].up || self.servers[s].copies[g].role != Role::Leader {
                continue;
            }
            let t = &self.servers[s].threads[k];
            let (busy, truth) = (t.told.busy(), t.truth);
            if busy != truth {
                self.broke(
                    P6,
                    format!("a call at server {s} for group {g}: busy {busy}, its thread told stalled {truth}"),
                );
            }
            if busy {
                self.reach.busy += 1;
            } else {
                self.reach.handed_up += 1;
                self.need(s);
            }
            return;
        }
    }

    /// A crash of server `s`, back at `back`: a new life, its front,
    /// threads and main thread new, its Raft's term, vote and log kept.
    pub fn crash(&mut self, s: usize, back: u64) {
        let now = self.now;
        let sv = &mut self.servers[s];
        sv.up = false;
        sv.back = back;
        sv.watch = Watch::new(WAIT);
        sv.model = false;
        sv.changes = 0;
        for t in &mut sv.threads {
            let lag = t.lag;
            *t = Thread::new();
            t.lag = lag;
        }
        sv.main = Main { until: 0, since: None, idle: now };
        for c in &mut sv.copies {
            c.role = Role::Follower;
            c.lead = None;
            c.transfer = None;
            c.elapsed = 0;
            c.heal = Heal::new(OPTS);
        }
    }

    fn faults(&mut self) {
        let now = self.now;
        for s in 0..SERVERS {
            if !self.servers[s].up {
                if now >= self.servers[s].back {
                    self.servers[s].up = true;
                }
                continue;
            }
            if self.calm {
                continue;
            }
            if self.servers[s].main.until <= now && self.d.one_in(400) {
                let len = if self.short || self.d.one_in(2) {
                    100 + self.d.below(WAIT - 200)
                } else {
                    WAIT + 500 + self.d.below(5_500)
                };
                self.servers[s].main.until = now + len;
            }
            if self.d.one_in(1_500) {
                let back = now + 300 + self.d.below(2_700);
                self.crash(s, back);
            }
        }
        for g in 0..GROUPS {
            if !self.calm && self.d.one_in(5) {
                self.write(g);
            }
            if self.d.one_in(20) {
                self.call(g);
            }
        }
    }

    /// The calm part: every server up, and each main thread stalled for the
    /// whole part (one in three, never in a run of short pauses) or
    /// healthy; in one run in three a server's crash at its start, so that
    /// its groups elect again.
    fn calm(&mut self) {
        self.calm = true;
        let now = self.now;
        for s in 0..SERVERS {
            self.servers[s].up = true;
            let stalled = !self.short && self.d.one_in(3);
            if stalled {
                self.servers[s].main.until = u64::MAX;
                self.need(s);
                self.reach.calm_stalled += 1;
            } else {
                self.servers[s].main.until = now;
            }
        }
        if self.d.one_in(3) {
            let s = usize::try_from(self.d.below(3)).unwrap();
            let until = self.servers[s].main.until;
            self.crash(s, now + 300);
            self.servers[s].main.until = until;
            if until == u64::MAX {
                self.need(s);
            }
        }
    }

    /// The checks at the calm part's end: P1 and P4.
    fn check_at_rest(&mut self) {
        for g in 0..GROUPS {
            let k = g % THREADS;
            let leader = (0..SERVERS)
                .filter(|&s| self.servers[s].up && self.servers[s].copies[g].role == Role::Leader)
                .max_by_key(|&s| self.servers[s].copies[g].term);
            let Some(l) = leader else {
                // A healthy server whose log is as fresh as every other
                // copy's can win, on stalled servers' votes if need be.
                let last = |s: usize| {
                    let c = &self.servers[s].copies[g];
                    (c.term_at(c.last()), c.last())
                };
                let winner = (0..SERVERS)
                    .find(|&h| !self.servers[h].threads[k].truth && (0..SERVERS).all(|f| last(h) >= last(f)));
                if let Some(h) = winner {
                    self.broke(P4, format!("group {g} has no leader at rest, and healthy server {h} could win it"));
                }
                continue;
            };
            if !self.servers[l].threads[k].truth {
                continue;
            }
            let log = self.servers[l].copies[g].log.clone();
            for f in (0..SERVERS).filter(|&f| f != l) {
                let ok = self.servers[f].up
                    && !self.servers[f].threads[k].truth
                    && self.servers[f].copies[g].log.starts_with(&log);
                if ok {
                    self.broke(
                        P1,
                        format!("stalled server {l} leads group {g} at rest, and healthy server {f} holds every entry"),
                    );
                }
            }
        }
    }
}

/// Runs [`SEEDS`] drawn worlds; `Err` names the first that broke property
/// `p`, or the world itself, and the reach summed.
fn runs(p: usize) -> Result<Reach, String> {
    let mut all = Reach::default();
    for seed in 1..=SEEDS {
        let w = World::run(seed);
        if let Some(why) = &w.broke[WORLD] {
            return Err(format!("seed {seed}: the world: {why}"));
        }
        if let Some(why) = &w.broke[p] {
            return Err(format!("seed {seed}: {why}"));
        }
        let r = w.reach;
        all.stalls += r.stalls;
        all.transfers += r.transfers;
        all.stalled_leaders += r.stalled_leaders;
        all.gap_wins += r.gap_wins;
        all.stalled_vote_wins += r.stalled_vote_wins;
        all.busy += r.busy;
        all.handed_up += r.handed_up;
        all.stalled_stands_held += r.stalled_stands_held;
        all.calm_stalled += r.calm_stalled;
    }
    Ok(all)
}

/// P0: the front's judge gives the verdict its plain model gives, at every
/// tick of every run: stalled once a wait is W old with no take since.
pub fn the_judge_follows_its_plain_model() -> Result<(), String> {
    let r = runs(P0)?;
    hold(r.stalls > 0, "no run stalled a main thread")
}

/// P1 (`watchdog.1`): at rest no stalled server leads a group that has a
/// healthy follower holding every entry.
pub fn at_rest_no_stalled_server_leads_a_group_a_healthy_follower_could_lead() -> Result<(), String> {
    let r = runs(P1)?;
    hold(r.transfers > 0 && r.calm_stalled > 0, "no run handed a group away at rest")
}

/// P2 (`watchdog.2`): no copy stands while its thread is told stalled.
pub fn no_copy_stands_while_its_thread_is_told_stalled() -> Result<(), String> {
    let r = runs(P2)?;
    hold(r.stalls > 0, "no run stalled a main thread")
}

/// P3 (`watchdog.3`): no transfer goes to a follower whose last answer was
/// sent while its thread was told stalled.
pub fn no_transfer_goes_to_a_follower_whose_answer_said_stalled() -> Result<(), String> {
    let r = runs(P3)?;
    hold(r.transfers > 0, "no run gave a transfer")
}

/// P4: at rest every group with a healthy server up has a leader, and some
/// leaders won on a stalled server's vote: a stalled server still votes.
pub fn every_group_elects_at_rest_on_stalled_votes() -> Result<(), String> {
    let r = runs(P4)?;
    hold(r.stalled_vote_wins > 0, "no win took a stalled server's vote")
}

/// P5: a pause shorter than W never hands anything away; no transfer goes
/// but while its leader's thread is told stalled.
pub fn a_pause_shorter_than_w_never_hands_anything_away() -> Result<(), String> {
    let r = runs(P5)?;
    hold(r.transfers > 0, "no run gave a transfer")
}

/// P6 (`error-shape.4`): a call to a leader is answered `busy` exactly
/// while its thread is told stalled.
pub fn a_call_is_answered_busy_exactly_while_told_stalled() -> Result<(), String> {
    let r = runs(P6)?;
    hold(r.busy > 0 && r.handed_up > 0, "no run answered a call busy, or none handed one up")
}

/// The gap (HEAL 2.8; 7.2 item 11): server `B`'s main thread stalls and its
/// front says so, but the hand-off to its threads is 5 s late. Group 0's
/// leader, `A`, crashes; `B`, not told, stands first and wins with `C`'s
/// vote. Once told, its next step hands the group to `C`, healthy and
/// holding every entry, and `C` leads it. `B` gives no transfer before it
/// is told.
pub fn a_thread_not_told_stands_and_wins_then_hands_the_group_away() -> Result<(), String> {
    const LAG: u64 = 5_000;
    let mut w = World::new(1, true);
    for t in &mut w.servers[1].threads {
        t.lag = Some(LAG);
    }
    let run = |w: &mut World, ms: u64| {
        let end = w.now + ms;
        while w.now < end {
            w.step();
        }
    };
    run(&mut w, 1_000);
    // B's main thread pauses with a wait there for it.
    w.servers[1].main.until = u64::MAX;
    w.need(1);
    let need = w.now;
    run(&mut w, WAIT + 100);
    hold(w.servers[1].watch.stalled(), "B's front says stalled after W")?;
    hold(!w.servers[1].threads[0].truth, "B's thread is not told yet")?;
    // A, group 0's leader, crashes; B times out first.
    hold(w.servers[0].copies[0].role == Role::Leader, "A leads group 0")?;
    w.crash(0, u64::MAX);
    w.servers[1].copies[0].timeout = ELECTION + 200;
    w.servers[2].copies[0].timeout = 2 * ELECTION - TICK;
    let told_at = need + WAIT + LAG;
    let ms = told_at - w.now - 200;
    run(&mut w, ms);
    let won = w.wins.iter().find(|&&(_, s, g, _)| s == 1 && g == 0).copied();
    hold(
        matches!(won, Some((_, _, _, true))),
        "B won group 0 while its front said stalled and its thread was not told",
    )?;
    hold(w.servers[1].copies[0].role == Role::Leader, "B still leads group 0 before it is told")?;
    hold(!w.transfers.iter().any(|&(_, s, g, _)| s == 1 && g == 0), "B handed nothing away before it was told")?;
    run(&mut w, 1_500);
    let handed = w.transfers.iter().find(|&&(_, s, g, _)| s == 1 && g == 0).copied();
    let Some((at, _, _, to)) = handed else {
        return Err("B never handed group 0 away once told".into());
    };
    hold(to == 2, "B handed group 0 to C")?;
    hold(at >= told_at && at <= told_at + 3 * TICK, "B handed group 0 away within its first steps after it was told")?;
    hold(w.servers[2].copies[0].role == Role::Leader, "C leads group 0")?;
    hold(w.servers[1].copies[0].role != Role::Leader, "B leads group 0 no more")?;
    for p in [P2, P3, P5, P6, WORLD] {
        if let Some(why) = &w.broke[p] {
            return Err(format!("property {p}: {why}"));
        }
    }
    Ok(())
}
