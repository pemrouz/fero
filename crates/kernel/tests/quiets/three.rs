//! One group of three voters, each a plain Raft stand-in with its `Quiet`
//! beside it, wired as HEAL 2.9's pick says Node will wire them once HT
//! ends: ticks, cut links, crashes with the disk kept, restarts and writes,
//! and the model's properties read after each step (models/quiet).
//!
//! The Raft stand-in is the model's, cut down the same way: pre-vote and
//! check-quorum, the lease, a randomized timeout in `[E, 2E)`, one
//! heartbeat a tick, an exchange (a heartbeat or an append and its answer,
//! an election's pre-vote and vote) taken in one step, and a follower that
//! takes the leader's whole log. It is not the port: it is what the quiet
//! state must work beside. Each `QUIET` goes as bytes, written by `wire`'s
//! writer and read back by its reader, and is lost on a cut link or at a
//! machine that is down; every frame sent in a step is taken before the
//! next tick, as in the model.
//!
//! What Node does, here as `World`'s methods: it skips a quiet copy's Raft
//! tick and calls `look` once its `due` has passed; it calls `write` before
//! a write, `asked` before a vote, `led` before a leader's frame, `sends`
//! when a quiet copy's Raft hands out a message (but its answer to an older
//! leader's frame), `back` when a link comes back; it steps the made-up
//! heartbeat into a follower's Raft and drops its answer, and steps each
//! made-up heartbeat answer into a leader's.
//!
//! In a run's faults a follower may also store an append and crash before
//! it answers (`lossy`), so its leader's view of it stays behind and it is
//! sent entries when it is back, while the group may be quiet: fix 5's
//! case. Fixes 2 and 4 are not caught here, and no small change makes
//! them so. A leader heartbeats at every tick and goes quiet only at its
//! tick, after that tick's heartbeat on the same link, taken in order: so a
//! follower that takes "quiet at" has just heard its leader and its count
//! is 0 with or without fix 4, and a leader woken that goes quiet after one
//! heartbeat (fix 2 off) leaves every follower just heard too. Letting a
//! leader go quiet with no heartbeat first (a look before its tick, one
//! leader tick in eight) turned fix 2 off red on 9 seeds of 20,000, none
//! among a row's 300, and fix 4 off on none; that is not how Node runs, so
//! it is not kept, and their unit rows catch them.

use alloc::collections::VecDeque;

use kernel::quiet::{Facts, Fx, Quiet};
use wire::num::{ix64, len64};
use wire::raft_heal::{self, Head, Message, Quiet as Said, Verb};

use super::GROUP;

/// The milliseconds of one tick.
pub const TICK: u64 = 10;
/// `election.ms`, in ticks.
pub const E: u64 = 4;
/// The steady clock at the start.
pub const START: u64 = 1_000_000;
/// The voters' peer ids, by machine.
pub const PEERS: [u64; 3] = [101, 202, 303];

/// A copy's Raft role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Follower,
    /// A pre-candidate: it stood and lost.
    Pre,
    Leader,
}

/// One machine: its disk, its memory and its copy's quiet state.
#[derive(Clone, Debug)]
pub struct Machine {
    pub up: bool,
    // The disk.
    pub term: u64,
    pub vote: u64,
    /// Each entry's term.
    pub log: Vec<u64>,
    pub commit: u64,
    // The memory: a crash puts it back to a boot's.
    pub role: Role,
    /// The leader known, by machine number, or none.
    pub lead: Option<usize>,
    pub elapsed: u64,
    pub timeout: u64,
    /// A leader's view of each voter's match and whether it answered since
    /// the last quorum check.
    pub matches: [u64; 3],
    pub active: [bool; 3],
    pub q: Quiet,
    pub fx: Fx,
    /// When a frame of each machine last came (its table of machines).
    pub pings: [Option<u64>; 3],
    /// Writes waiting here.
    pub pend: u64,
}

/// The two other machines, in peer id order.
pub fn others(i: usize) -> [usize; 2] {
    match i {
        0 => [1, 2],
        1 => [0, 2],
        _ => [0, 1],
    }
}

/// A machine's number from its peer id.
pub fn number(peer: u64) -> usize {
    PEERS.iter().position(|&p| p == peer).expect("a peer of the group")
}

/// The world of one group of three voters.
#[derive(Clone, Debug)]
pub struct World {
    pub m: Vec<Machine>,
    pub link: [[bool; 3]; 3],
    pub now: u64,
    pub ticks: u64,
    draw: u64,
    frames: VecDeque<(usize, usize, Vec<u8>)>,
    /// Ticks since the last fault: a cut, a link back, a crash, a restart.
    pub calm: u64,
    /// Ticks each machine has led while it reached no voter.
    pub deaf: [u64; 3],
    /// The most `deaf` came to.
    pub deafest: u64,
    /// Frames sent: Raft's exchanges, tried, and `QUIET`s.
    pub sent: u64,
    /// Stands, pre-vote or vote.
    pub stands: u64,
    /// Each stand made while the group was settled (NoFalseElection).
    pub stood: Vec<String>,
    /// Each tick two copies led one term (OneLeader).
    pub two: Vec<String>,
    /// Each write forwarded round a loop of copies that name each other as
    /// leader, past `FORWARDS` hops, and dropped.
    pub looped: Vec<String>,
    /// In a run's faults: a follower may store an append and crash before
    /// it answers, one append in four.
    pub lossy: bool,
}

/// The most hops a write is forwarded: from a follower to the leader it
/// knows, and once more if that copy no longer leads.
pub const FORWARDS: u32 = 2;

impl World {
    /// Machine 0 leads at term 1, every copy holds the one entry, awake,
    /// every link up and every ping answered.
    pub fn new(seed: u64) -> World {
        let mut w = World {
            m: Vec::new(),
            link: [[true; 3]; 3],
            now: START,
            ticks: 0,
            draw: seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1,
            frames: VecDeque::new(),
            calm: 0,
            deaf: [0; 3],
            deafest: 0,
            sent: 0,
            stands: 0,
            stood: Vec::new(),
            two: Vec::new(),
            looped: Vec::new(),
            lossy: false,
        };
        for (i, &peer) in PEERS.iter().enumerate() {
            let timeout = w.timeout();
            let mut q = Quiet::new(peer, E * TICK);
            q.voters(&others(i).map(|o| PEERS[o]));
            w.m.push(Machine {
                up: true,
                term: 1,
                vote: 1,
                log: vec![1],
                commit: 1,
                role: if i == 0 { Role::Leader } else { Role::Follower },
                lead: Some(0),
                elapsed: 0,
                timeout,
                matches: if i == 0 { [1; 3] } else { [0; 3] },
                active: if i == 0 { [false, true, true] } else { [false; 3] },
                q,
                fx: Fx::new(),
                pings: [Some(START); 3],
                pend: 0,
            });
        }
        w
    }

    /// A drawn number below `n`.
    pub fn below(&mut self, n: u64) -> u64 {
        self.draw ^= self.draw << 13;
        self.draw ^= self.draw >> 7;
        self.draw ^= self.draw << 17;
        self.draw % n
    }

    fn timeout(&mut self) -> u64 {
        E + self.below(E)
    }

    /// Whether a frame from `a` reaches `b` now.
    pub fn reach(&self, a: usize, b: usize) -> bool {
        a != b && self.m[a].up && self.m[b].up && self.link[a][b]
    }

    fn pings(&self, i: usize) -> [Option<u64>; 2] {
        others(i).map(|o| self.m[i].pings[o])
    }

    fn matches(&self, i: usize) -> [u64; 2] {
        others(i).map(|o| self.m[i].matches[o])
    }

    fn facts<'a>(&self, i: usize, matches: &'a [u64; 2]) -> Facts<'a> {
        let c = &self.m[i];
        Facts {
            term: c.term,
            lead: c.lead.map_or(0, |l| PEERS[l]),
            commit: c.commit,
            last: len64(&c.log),
            last_term: c.log.last().copied().unwrap_or(0),
            busy: c.pend > 0,
            matches,
        }
    }

    // Node's side.

    /// Takes what machine `i`'s quiet state gave.
    fn after(&mut self, i: usize) {
        let fx = core::mem::take(&mut self.m[i].fx);
        if let Some((leader, term)) = fx.heartbeat {
            // The made-up heartbeat: Raft hears its leader, at its term,
            // commit 0; its answer is dropped.
            let c = &mut self.m[i];
            if term == c.term {
                c.role = Role::Follower;
                c.lead = Some(number(leader));
                c.elapsed = 0;
            }
        }
        for &v in &fx.answers {
            if self.m[i].role == Role::Leader {
                let v = number(v);
                self.m[i].active[v] = true;
                if self.m[i].matches[v] < len64(&self.m[i].log) {
                    self.send_append(i, v);
                }
            }
        }
        for &(peer, said) in &fx.sends {
            self.put_quiet(i, number(peer), said);
        }
    }

    /// Machine `i`'s Raft hands out a message: a quiet copy hears of it.
    fn raft_sends(&mut self, i: usize) {
        self.sent += 1;
        if !self.m[i].q.ticks() {
            let pings = self.pings(i);
            let now = self.now;
            let c = &mut self.m[i];
            c.q.sends(now, &pings, &mut c.fx);
            self.after(i);
        }
    }

    fn put_quiet(&mut self, from: usize, to: usize, said: Said) {
        let mut out = Vec::new();
        let head = Head { group: GROUP, incarnation: 1, from: PEERS[from], to: PEERS[to], term: self.m[from].term };
        raft_heal::put(&mut out, &Message { head, verb: Verb::Quiet(said) }).expect("a QUIET is written");
        self.frames.push_back((from, to, out));
        self.sent += 1;
    }

    /// Takes every frame in flight: each `QUIET`, read by `wire`'s reader.
    pub fn deliver(&mut self) {
        while let Some((from, to, bytes)) = self.frames.pop_front() {
            if !self.reach(from, to) {
                continue;
            }
            let m = raft_heal::read(bytes[0], bytes[1], &bytes[6..], wire::raft::MOST).expect("a QUIET reads");
            assert_eq!(m.head.to, PEERS[to], "a QUIET goes to its peer");
            let matches = self.matches(to);
            let f = self.facts(to, &matches);
            let pings = self.pings(to);
            let now = self.now;
            let c = &mut self.m[to];
            c.q.take(now, &m, &f, &pings, &mut c.fx);
            self.after(to);
        }
    }

    // Raft's side.

    fn step_down(&mut self, i: usize, term: u64) {
        let timeout = self.timeout();
        let c = &mut self.m[i];
        if term > c.term {
            c.term = term;
            c.vote = 0;
        }
        c.role = Role::Follower;
        c.lead = None;
        c.elapsed = 0;
        c.timeout = timeout;
        c.matches = [0; 3];
        c.active = [false; 3];
    }

    /// A leader's frame reaches `f`: Node tells `f`'s quiet state before
    /// Raft steps it, which wakes a quiet copy if the frame's term is its
    /// own or above. False if `f`'s term is higher: Raft answers with it,
    /// and `l` steps down. That answer goes, but a quiet copy's answer to
    /// an older leader does not wake it (the model's `Rebuff`), so Node
    /// does not call `sends` for it.
    fn frame_from_leader(&mut self, l: usize, f: usize) -> bool {
        let matches = self.matches(f);
        let facts = self.facts(f, &matches);
        let pings = self.pings(f);
        let (now, term) = (self.now, self.m[l].term);
        let c = &mut self.m[f];
        c.q.led(now, term, &facts, &pings, &mut c.fx);
        self.after(f);
        if self.m[f].term > self.m[l].term {
            let term = self.m[f].term;
            self.sent += 1;
            self.step_down(l, term);
            return false;
        }
        let term = self.m[l].term;
        let c = &mut self.m[f];
        if term > c.term {
            c.term = term;
            c.vote = 0;
        }
        c.role = Role::Follower;
        c.lead = Some(l);
        c.elapsed = 0;
        true
    }

    fn send_append(&mut self, l: usize, f: usize) {
        self.raft_sends(l);
        if !self.reach(l, f) || !self.frame_from_leader(l, f) {
            return;
        }
        let (log, commit) = (self.m[l].log.clone(), self.m[l].commit);
        let c = &mut self.m[f];
        c.log = log;
        c.commit = c.commit.max(commit).min(len64(&c.log));
        // A drawn fault: the follower stores the append and crashes before
        // it answers, so the leader's view of it stays behind.
        if self.lossy && self.below(4) == 0 {
            self.crash(f);
            return;
        }
        self.raft_sends(f);
        let len = len64(&self.m[l].log);
        self.m[l].matches[f] = len;
        self.m[l].active[f] = true;
        self.advance(l);
    }

    /// After a link back or a restart: each leader that reaches a voter
    /// starts its count of how long it led cut off again, as the model's
    /// does at any step that leaves it a voter in reach, though a crash may
    /// cut it off again before the tick ends.
    fn in_reach(&mut self) {
        for l in 0..3 {
            if self.m[l].up && self.m[l].role == Role::Leader && others(l).iter().any(|&v| self.reach(l, v)) {
                self.deaf[l] = 0;
            }
        }
    }

    fn send_heartbeat(&mut self, l: usize, f: usize) {
        self.raft_sends(l);
        if !self.reach(l, f) || !self.frame_from_leader(l, f) {
            return;
        }
        let commit = self.m[l].commit.min(self.m[l].matches[f]);
        let c = &mut self.m[f];
        c.commit = c.commit.max(commit).min(len64(&c.log));
        self.raft_sends(f);
        self.m[l].active[f] = true;
        if self.m[l].matches[f] < len64(&self.m[l].log) {
            self.send_append(l, f);
        }
    }

    fn advance(&mut self, l: usize) {
        let c = &mut self.m[l];
        let len = len64(&c.log);
        c.matches[l] = len;
        for i in (c.commit + 1..=len).rev() {
            let held = c.matches.iter().filter(|&&m| m >= i).count();
            if c.log[ix64(i - 1)] == c.term && held * 2 > 3 {
                c.commit = i;
                break;
            }
        }
    }

    fn in_lease(&self, v: usize) -> bool {
        self.m[v].lead.is_some() && self.m[v].elapsed < E
    }

    fn log_ok(&self, c: usize, v: usize) -> bool {
        let (a, b) = (&self.m[c], &self.m[v]);
        let (ta, tb) = (a.log.last().copied().unwrap_or(0), b.log.last().copied().unwrap_or(0));
        ta > tb || ta == tb && a.log.len() >= b.log.len()
    }

    /// Whether every machine and link is up, has been for `2E` ticks, and
    /// a leader is known to every other copy at its term.
    pub fn settled(&self) -> bool {
        self.m.iter().all(|c| c.up)
            && (0..3).all(|a| (0..3).all(|b| a == b || self.link[a][b]))
            && self.calm >= 2 * E
            && (0..3).any(|l| {
                self.m[l].role == Role::Leader
                    && others(l).iter().all(|&o| self.m[o].lead == Some(l) && self.m[o].term == self.m[l].term)
            })
    }

    fn stand(&mut self, c: usize) {
        self.stands += 1;
        if self.settled() {
            self.stood.push(format!("tick {}: machine {c} stood with its leader up and known", self.ticks));
        }
        let mut granted = Vec::new();
        for v in others(c) {
            if !self.reach(c, v) {
                continue;
            }
            let pings = self.pings(v);
            let now = self.now;
            let m = &mut self.m[v];
            m.q.asked(now, &pings, &mut m.fx);
            self.after(v);
            if !self.in_lease(v) && self.m[v].term <= self.m[c].term && self.log_ok(c, v) {
                granted.push(v);
            }
        }
        let timeout = self.timeout();
        if (granted.len() + 1) * 2 > 3 {
            let term = self.m[c].term + 1;
            for &v in &granted {
                let m = &mut self.m[v];
                m.term = term;
                m.vote = PEERS[c];
                m.role = Role::Follower;
                m.lead = None;
                m.elapsed = 0;
            }
            let m = &mut self.m[c];
            m.term = term;
            m.vote = PEERS[c];
            m.role = Role::Leader;
            m.lead = Some(c);
            m.elapsed = 0;
            m.log.push(term);
            m.matches = [0; 3];
            m.active = [false; 3];
            self.advance(c);
            for v in others(c) {
                self.send_append(c, v);
            }
        } else {
            let m = &mut self.m[c];
            m.role = Role::Pre;
            m.lead = None;
            m.elapsed = 0;
            m.timeout = timeout;
        }
    }

    fn raft_tick(&mut self, i: usize) {
        if self.m[i].role == Role::Leader {
            self.m[i].elapsed += 1;
            if self.m[i].elapsed >= E {
                self.m[i].elapsed = 0;
                let heard = self.m[i].active.iter().filter(|&&a| a).count();
                self.m[i].active = [false; 3];
                if (heard + 1) * 2 <= 3 {
                    let term = self.m[i].term;
                    self.step_down(i, term);
                    return;
                }
            }
            for v in others(i) {
                if self.m[i].role == Role::Leader {
                    self.send_heartbeat(i, v);
                }
            }
        } else {
            self.m[i].elapsed += 1;
            if self.m[i].elapsed >= self.m[i].timeout {
                self.stand(i);
            }
        }
    }

    /// Hands on machine `i`'s writes: Node wakes a quiet copy first.
    fn writes(&mut self, i: usize) {
        self.forward(i, 0);
    }

    /// Hands on machine `i`'s writes, which came `hops` forwards: a copy
    /// that leads appends them, and one that follows forwards them to the
    /// leader it knows. A write forwarded past `FORWARDS` hops went round
    /// copies that name each other as leader: it is dropped and named in
    /// `looped`, so a run fails on it and the process goes on.
    fn forward(&mut self, i: usize, hops: u32) {
        while self.m[i].up && self.m[i].pend > 0 {
            let pings = self.pings(i);
            let now = self.now;
            let c = &mut self.m[i];
            c.q.write(now, &pings, &mut c.fx);
            self.after(i);
            if self.m[i].role == Role::Leader {
                self.m[i].pend -= 1;
                let term = self.m[i].term;
                self.m[i].log.push(term);
                self.advance(i);
                for v in others(i) {
                    self.send_append(i, v);
                }
            } else if let Some(l) = self.m[i].lead.filter(|&l| l != i && self.reach(i, l)) {
                self.m[i].pend -= 1;
                if hops >= FORWARDS {
                    self.looped
                        .push(format!("tick {}: a write forwarded past {FORWARDS} hops at machine {i}", self.ticks));
                    continue;
                }
                self.sent += 1;
                self.m[l].pend += 1;
                self.forward(l, hops + 1);
            } else {
                break;
            }
        }
    }

    // The world's steps.

    /// One tick: pings on every live link, then each machine in turn: an
    /// awake copy's Raft tick and its quiet tick, or a quiet copy's look
    /// once due; its waiting writes; every frame taken.
    pub fn tick(&mut self) {
        self.now += TICK;
        self.ticks += 1;
        for a in 0..3 {
            for b in 0..3 {
                if self.reach(a, b) {
                    self.m[a].pings[b] = Some(self.now);
                }
            }
        }
        for i in 0..3 {
            if !self.m[i].up {
                continue;
            }
            if self.m[i].q.ticks() {
                self.raft_tick(i);
                if self.m[i].q.ticks() {
                    let matches = self.matches(i);
                    let f = self.facts(i, &matches);
                    let pings = self.pings(i);
                    let now = self.now;
                    let c = &mut self.m[i];
                    c.q.tick(now, &f, &pings, &mut c.fx);
                    self.after(i);
                }
            } else if self.now >= self.m[i].q.due() {
                let pings = self.pings(i);
                let now = self.now;
                let c = &mut self.m[i];
                c.q.look(now, &pings, &mut c.fx);
                self.after(i);
            }
            self.writes(i);
            self.deliver();
        }
        self.calm += 1;
        for i in 0..3 {
            let cut_off =
                self.m[i].up && self.m[i].role == Role::Leader && !others(i).iter().any(|&o| self.reach(i, o));
            self.deaf[i] = if cut_off { self.deaf[i] + 1 } else { 0 };
            self.deafest = self.deafest.max(self.deaf[i]);
        }
        for a in 0..3 {
            for b in a + 1..3 {
                let (x, y) = (&self.m[a], &self.m[b]);
                if x.role == Role::Leader && y.role == Role::Leader && x.term == y.term {
                    self.two.push(format!("tick {}: machines {a} and {b} both lead term {}", self.ticks, x.term));
                }
            }
        }
    }

    /// A link back: each side sends its log end.
    fn back(&mut self, a: usize, b: usize) {
        for (x, y) in [(a, b), (b, a)] {
            if !self.reach(x, y) {
                continue;
            }
            let matches = self.matches(x);
            let f = self.facts(x, &matches);
            let c = &mut self.m[x];
            c.q.back(PEERS[y], &f, &mut c.fx);
            self.after(x);
        }
        self.deliver();
    }

    pub fn cut(&mut self, a: usize, b: usize) {
        self.link[a][b] = false;
        self.link[b][a] = false;
        self.calm = 0;
    }

    pub fn restore(&mut self, a: usize, b: usize) {
        if self.link[a][b] {
            return;
        }
        self.link[a][b] = true;
        self.link[b][a] = true;
        self.calm = 0;
        self.in_reach();
        self.back(a, b);
    }

    pub fn isolate(&mut self, i: usize) {
        for o in others(i) {
            self.cut(i, o);
        }
    }

    /// A crash: the disk kept, the memory put back to a boot's.
    pub fn crash(&mut self, i: usize) {
        if !self.m[i].up {
            return;
        }
        let timeout = self.timeout();
        let c = &mut self.m[i];
        c.up = false;
        c.role = Role::Follower;
        c.lead = None;
        c.elapsed = 0;
        c.timeout = timeout;
        c.matches = [0; 3];
        c.active = [false; 3];
        c.q = Quiet::new(PEERS[i], E * TICK);
        c.q.voters(&others(i).map(|o| PEERS[o]));
        c.fx = Fx::new();
        c.pings = [None; 3];
        c.pend = 0;
        self.calm = 0;
    }

    pub fn restart(&mut self, i: usize) {
        if self.m[i].up {
            return;
        }
        self.m[i].up = true;
        self.calm = 0;
        self.in_reach();
        for o in others(i) {
            self.back(i, o);
        }
    }

    /// A write arrives at machine `i`.
    pub fn write(&mut self, i: usize) {
        if !self.m[i].up {
            return;
        }
        self.m[i].pend += 1;
        self.writes(i);
        self.deliver();
    }

    /// Every machine and link up again.
    pub fn heal(&mut self) {
        for i in 0..3 {
            self.restart(i);
        }
        for a in 0..3 {
            for b in a + 1..3 {
                self.restore(a, b);
            }
        }
    }

    /// One drawn fault or write.
    pub fn fault(&mut self) {
        let i = ix64(self.below(3));
        let o = others(i)[ix64(self.below(2))];
        match self.below(7) {
            0 => self.cut(i, o),
            1 => self.restore(i, o),
            2 => self.isolate(i),
            3 => self.crash(i),
            4 => self.restart(i),
            _ => self.write(i),
        }
    }

    /// The leader every other copy follows at its term, if one.
    pub fn leader(&self) -> Option<usize> {
        (0..3).find(|&l| {
            self.m[l].role == Role::Leader
                && others(l).iter().all(|&o| self.m[o].role == Role::Follower && self.m[o].term == self.m[l].term)
        })
    }

    /// Whether the group has settled: every machine and link up, one
    /// leader with its log committed, every copy holding that log, every
    /// copy quiet, nothing waiting.
    pub fn done(&self) -> bool {
        let Some(l) = self.leader() else { return false };
        let log = &self.m[l].log;
        self.m.iter().all(|c| c.up && !c.q.ticks() && c.pend == 0 && c.log == *log)
            && (0..3).all(|a| (0..3).all(|b| a == b || self.link[a][b]))
            && self.m[l].commit == len64(log)
    }

    /// The world in one line: each machine, then the cut links.
    pub fn brief(&self) -> String {
        let mut s = format!("tick {}:", self.ticks);
        for (i, c) in self.m.iter().enumerate() {
            s += &format!(
                " [{i} {}{:?} term {} lead {:?} log {} commit {} elapsed {}/{} {:?}]",
                if c.up { "" } else { "down " },
                c.role,
                c.term,
                c.lead,
                c.log.len(),
                c.commit,
                c.elapsed,
                c.timeout,
                c.q.state(),
            );
        }
        for a in 0..3 {
            for b in a + 1..3 {
                if !self.link[a][b] {
                    s += &format!(" cut {a}-{b}");
                }
            }
        }
        s
    }

    /// Whether every two copies' committed entries agree.
    pub fn agree(&self) -> bool {
        (0..3).all(|a| {
            (0..3).all(|b| {
                let n = ix64(self.m[a].commit.min(self.m[b].commit));
                self.m[a].log[..n] == self.m[b].log[..n]
            })
        })
    }
}

/// Ticks a group with nothing going on may take to settle after its last
/// fault: `5E`, 20 ticks. It is not the model's `CalmCap`, which is 9 ticks
/// at the model's `E` of 2, so `4.5E`, 18 at this world's `E`. This world
/// is a stand-in, not the model, so its bound is read from its own runs:
/// the most seen is 14 ticks, on 20,000 drawn seeds of four rounds, and 20,
/// a whole number of `E`, leaves 6 ticks of room above it.
pub const CALM: u64 = 5 * E;
/// The ticks a cut-off leader may lead: `3E - 1`.
pub const DEAF: u64 = 3 * E - 1;

/// A drawn run: rounds of drawn faults and writes, each followed by every
/// machine and link up again and a calm the group must settle in, then
/// stay settled sending nothing. Gives what broke, each with its seed.
pub fn run(seed: u64, rounds: u64) -> Result<World, String> {
    let mut w = World::new(seed);
    for round in 0..rounds {
        w.lossy = true;
        for _ in 0..6 * E {
            if w.below(3) == 0 {
                w.fault();
            }
            w.tick();
        }
        w.lossy = false;
        w.heal();
        let mut settled = None;
        for t in 0..CALM {
            w.tick();
            if w.done() {
                settled = Some(t);
                break;
            }
        }
        if settled.is_none() {
            return Err(format!(
                "seed {seed} round {round}: not settled {CALM} ticks after its last fault: {}",
                w.brief()
            ));
        }
        let sent = w.sent;
        for _ in 0..4 * E {
            w.tick();
            if !w.done() || w.sent != sent {
                return Err(format!("seed {seed} round {round}: left its settled state with no fault: {}", w.brief()));
            }
        }
        if !w.agree() {
            return Err(format!("seed {seed} round {round}: committed entries differ: {}", w.brief()));
        }
        if let Some(l) = w.looped.first() {
            return Err(format!("seed {seed} round {round}: {l}"));
        }
    }
    Ok(w)
}
