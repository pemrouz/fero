//! The writers of the leader-path world: clients, and each server life's own
//! session.
//!
//! A **session** numbers its asks per slot, sends each copy to the server it
//! thinks leads the ask's group, and takes only the answer to its latest
//! copy. A write with no answer is sent again in the background after a
//! timeout, with the same number. A copy refused `gap` or `retry` is sent
//! again after one tick, its number before worked out afresh. A call with no
//! definite answer by its deadline is told `unknown` and not sent again; its
//! number becomes a hole (rechain).
//!
//! An ask has one deadline, its timeout counted from when it was made
//! (`error-shape.3`: "no definite answer within its timeout"); a copy sent
//! again never moves it (decision E15). A call past it is told `unknown`,
//! and an ask not yet sent fails `timeout`. A write once sent has no
//! deadline of its own: it is sent again in the background until it has a
//! definite answer (API 7, "Answers").
//!
//! A **writer** is a session's own code, or one handler run whose asks go
//! through the server's session. Under C1 a session sends no later ask to a
//! partition while its own earlier call to that partition is unanswered.
//!
//! A **client** is a process on an endpoint of its own, with one session for
//! its whole life. A **server session** is one server life's session: server
//! code writes through it. An ask of it (or of a run stream on that server)
//! to a group its own server leads goes to that kernel directly and has no
//! deadline: no call timeout, no resend timer and no client-wait deadline
//! (decision E5). Any other ask goes over the network, with a client's
//! deadlines; for a server session the deadline counts from its first copy
//! sent over the network, since before that it had none.

use crate::lead::{slot_of, stream_slot, DONE, GAP, GROUPS, MOVED, NO_LEADER, RETRY, SERVERS, TIMEOUT, UNKNOWN};
use crate::lead::{Answer, Ask, AskBody, Call, CallId, CallMix, Change, ChangeKind, ClientRule, Config, Guard, Key};
use crate::lead::{Method, Plant, Val, Version, Writer};
use crate::num::{ix, len32, len64};
use crate::rng::{mix, Rng};
use crate::trace::Trace;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec;
use alloc::vec::Vec;

/// The deadline of a copy that has none: a server session's ask that went
/// straight to its own kernel (decision E5).
pub const NEVER: u32 = u32::MAX;

/// Where an ask stands at its writer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Made, not sent yet.
    New,
    /// Its latest copy is out. A write with no answer by `deadline` is sent
    /// again (a resend timer, per copy); a call is told `unknown` (the
    /// call's one deadline, the same for every copy). `NEVER` for no
    /// deadline.
    Sent { deadline: u32 },
    /// To be sent again at tick `at`.
    Again { at: u32 },
    /// Its last answer.
    Done { code: u8, version: Option<Version>, skipped: bool },
}

/// One ask at its session.
#[derive(Clone, Debug)]
pub struct AskState {
    /// The group whose leader judges it; for a root call, the group whose
    /// leader it is sent toward.
    pub group: u32,
    /// The slot across groups: the stream's key.
    pub sslot: u32,
    pub body: AskBody,
    /// 0 until its first send; always 0 for a root call.
    pub number: u64,
    /// Copies sent so far. The latest is `copies - 1`.
    pub copies: u32,
    pub status: Status,
    pub made: u32,
    /// Who made it: the session's own code, or one handler run.
    pub writer: Writer,
    /// The call whose handler made it, if one did.
    pub inside: Option<CallId>,
    /// It carries a stale guard on purpose.
    pub stale: bool,
    /// The tick it took its last answer.
    pub done_at: u32,
    /// For a server's own session: the tick its first copy went over the
    /// network, from which its deadline counts (decision E5). None while it
    /// has gone only straight to its own kernel, or not at all.
    pub net: Option<u32>,
}

impl AskState {
    /// A call with no row: it has no slot and no stream.
    #[must_use]
    pub fn root(&self) -> bool {
        matches!(&self.body, AskBody::Call(c) if c.path.is_none())
    }

    /// The partition it is addressed to: its group and partition bytes.
    #[must_use]
    pub fn partition(&self) -> Option<(u32, &[u8])> {
        self.body.key().map(|k| (k.group, k.partition.as_slice()))
    }
}

/// An ask that took its last answer: its link ask number and its code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Final {
    pub link: u32,
    pub code: u8,
    pub skipped: bool,
}

/// What a session counted of the asks it made (the page's coverage minima).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Made {
    pub calls: u64,
    pub roots: u64,
    /// Asks made behind an unanswered call of the same writer to the same
    /// partition, and to another partition of the same slot.
    pub behind_same: u64,
    pub behind_slot: u64,
    /// Calls told `unknown` whose number became a hole.
    pub rechains: u64,
    /// Asks with a stale guard on purpose that were refused conflict.
    pub stale_conflicts: u64,
}

impl Made {
    pub fn add(&mut self, o: &Made) {
        self.calls += o.calls;
        self.roots += o.roots;
        self.behind_same += o.behind_same;
        self.behind_slot += o.behind_slot;
        self.rechains += o.rechains;
        self.stale_conflicts += o.stale_conflicts;
    }
}

/// A session: one writer's asks, numbers and routes.
#[derive(Clone, Debug)]
pub struct Session {
    pub id: u64,
    pub endpoint: u32,
    pub alive: bool,
    /// Every ask, by its link ask number.
    pub asks: Vec<AskState>,
    /// The asks with no last answer yet, in the order made.
    open: Vec<u32>,
    /// Per slot: the last number made.
    last: BTreeMap<u32, u64>,
    /// Per slot: numbers that will never be in the log.
    holes: BTreeMap<u32, BTreeSet<u64>>,
    /// Per slot: numbers a rechain named one too far back skips, though
    /// they are no holes (planted mistake s02).
    far: BTreeMap<u32, BTreeSet<u64>>,
    /// Per group: the server it thinks leads, and the one to try when it
    /// knows none.
    lead: Vec<Option<u32>>,
    guess: Vec<u32>,
    /// Per key: the version of the last answer about it.
    known: BTreeMap<Key, Version>,
    timeout_min: u32,
    timeout_span: u32,
    call_min: u32,
    call_span: u32,
    salt: u64,
    rule: ClientRule,
    plant: Plant,
    /// Asks that took their last answer since the world last looked.
    pub finals: Vec<Final>,
    pub made: Made,
}

impl Session {
    #[must_use]
    pub fn new(id: u64, endpoint: u32, cfg: &Config, seed: u64) -> Session {
        let guess = (0..GROUPS).map(|g| (endpoint + g) % SERVERS).collect();
        Session {
            id,
            endpoint,
            alive: true,
            asks: Vec::new(),
            open: Vec::new(),
            last: BTreeMap::new(),
            holes: BTreeMap::new(),
            far: BTreeMap::new(),
            lead: vec![None; ix(GROUPS)],
            guess,
            known: BTreeMap::new(),
            timeout_min: cfg.timeout_min,
            timeout_span: cfg.timeout_span,
            call_min: cfg.call_timeout_min,
            call_span: cfg.call_timeout_span,
            salt: mix(seed ^ id),
            rule: ClientRule::C0,
            plant: Plant::None,
            finals: Vec::new(),
            made: Made::default(),
        }
    }

    /// The stream option's client rule, and the planted mistake.
    pub fn rules(&mut self, rule: ClientRule, plant: Plant) {
        self.rule = rule;
        self.plant = plant;
    }

    /// Makes an ask of the session's own code. It goes out at the next
    /// `due`. Returns its link ask number.
    pub fn make(&mut self, body: AskBody, now: u32) -> u32 {
        self.make_as(body, now, Writer::Session(self.id), None)
    }

    /// Makes an ask for `writer`, made inside the handler of call `inside`
    /// if any. Returns its link ask number.
    pub fn make_as(&mut self, body: AskBody, now: u32, writer: Writer, inside: Option<CallId>) -> u32 {
        let (group, sslot) = match body.key() {
            Some(k) => (k.group, stream_slot(k)),
            None => (0, 0),
        };
        let i = len32(&self.asks);
        let status = Status::New;
        let a = AskState {
            group,
            sslot,
            body,
            number: 0,
            copies: 0,
            status,
            made: now,
            writer,
            inside,
            stale: false,
            done_at: 0,
            net: None,
        };
        if a.body.is_call() {
            self.made.calls += 1;
            if a.root() {
                self.made.roots += 1;
            }
        }
        // Counted: an ask made behind an unanswered call of the same writer,
        // to the same partition or to another partition of the same slot.
        if let Some((g, p)) = a.partition() {
            let (mut same, mut slot) = (false, false);
            for j in &self.open {
                let b = &self.asks[ix(*j)];
                if b.writer != a.writer || !b.body.is_call() || b.root() {
                    continue;
                }
                match b.partition() {
                    Some((bg, bp)) if bg == g && bp == p => same = true,
                    Some((bg, _)) if bg == g && b.sslot == a.sslot => slot = true,
                    _ => {}
                }
            }
            self.made.behind_same += u64::from(same);
            self.made.behind_slot += u64::from(slot && !same);
        }
        self.open.push(i);
        self.asks.push(a);
        i
    }

    /// Sets the server this session thinks leads a group. For scripts.
    pub fn aim(&mut self, group: u32, server: u32) {
        self.lead[ix(group)] = Some(server);
    }

    /// The version this session last heard for a key.
    #[must_use]
    pub fn known(&self, key: &Key) -> Option<Version> {
        self.known.get(key).copied()
    }

    /// Whether ask `i`, not yet sent, waits behind an earlier call.
    fn held(&self, i: u32) -> bool {
        // @rule new:client.wait: under C1 a writer sends no later ask to a
        // partition while its own earlier call to that partition is
        // unanswered. (Planted mistake s08: no wait.)
        if self.rule != ClientRule::C1 || self.plant == Plant::S08 {
            return false;
        }
        let a = &self.asks[ix(i)];
        let Some(part) = a.partition() else { return false };
        for j in self.open.iter().take_while(|j| **j < i) {
            let b = &self.asks[ix(*j)];
            if !b.body.is_call() || b.partition() != Some(part) {
                continue;
            }
            // Planted mistake s09's exemption: an ask made inside the
            // waiting call's own handler passes.
            if self.plant == Plant::S09 && a.inside == Some((self.id, u64::from(*j))) {
                continue;
            }
            return true;
        }
        false
    }

    /// Ask `i`'s timeout: how long its writer waits for a definite answer,
    /// drawn once per ask, by the seed. The model's call timeout stands for
    /// it, for writes and calls alike (API 7's `timeout`): a write's own
    /// dial is the background resend's (API 7, "Answers").
    fn timeout(&self, i: u32) -> u32 {
        self.call_min + below(mix(self.salt ^ (u64::from(i) << 20)), self.call_span)
    }

    /// The tick by which ask `i` must have a definite answer, if it has a
    /// deadline (decision E15, `error-shape.3`): its timeout counted from
    /// when it was made, never from a copy. A server's own session (`led`
    /// set) has none until a copy goes over the network, and then counts
    /// from that copy (decision E5).
    fn deadline(&self, i: u32, led: Option<&[bool]>) -> Option<u32> {
        let a = &self.asks[ix(i)];
        let from = if led.is_none() { Some(a.made) } else { a.net };
        from.map(|t| t.saturating_add(self.timeout(i)))
    }

    /// A client's copies due now: first sends, sends after a refusal, and
    /// writes whose answer is late. Each is `(server, ask)`. A call whose
    /// answer is late is told `unknown`.
    pub fn due(&mut self, now: u32) -> Vec<(u32, Ask)> {
        self.due_led(now, None)
    }

    /// The copies due now. `led` is set for a server's own session and its
    /// run streams: whether its server leads each group now (decision E5).
    /// None for a client.
    pub fn due_led(&mut self, now: u32, led: Option<&[bool]>) -> Vec<(u32, Ask)> {
        let mut out = Vec::new();
        if !self.alive {
            return out;
        }
        for i in self.open.clone() {
            let (status, call) = (self.asks[ix(i)].status, self.asks[ix(i)].body.is_call());
            // Decision E15: the deadline counts from when the ask was made;
            // no copy moves it.
            let over = self.deadline(i, led).is_some_and(|d| now >= d);
            let go = match status {
                // An ask not yet sent whose deadline has come fails
                // `timeout`: it never left the client and has no number
                // (API 7, "Credit"; `error-shape.3`, outcome refused;
                // models/call-stream, world `part`). Under C1 that is an ask
                // still waiting behind its writer's call. Its deadline is
                // the call timeout, for writes and calls alike: a write's
                // resend dial is far shorter than a call takes, and under it
                // most asks behind a call would fail before the call is
                // answered. A server's own session has no deadline while it
                // waits (decision E5).
                Status::New if over => {
                    self.done(i, TIMEOUT, None, false, false, now);
                    false
                }
                Status::New => !self.held(i),
                // A call with no definite answer by its deadline is told
                // `unknown` and not sent again (`error-shape.3`, outcome
                // unknown: a copy left the client), whether its copy is out
                // or it waits to go again after a refusal (`gap`, `retry`,
                // `no-leader`, `moved`). A copy that went straight to its
                // own server's kernel is not timed (decision E5): its
                // `deadline` is `NEVER`.
                Status::Again { .. } if call && over => {
                    self.done(i, UNKNOWN, None, false, true, now);
                    false
                }
                Status::Again { at } => at <= now,
                Status::Sent { deadline } if call && deadline <= now => {
                    self.done(i, UNKNOWN, None, false, true, now);
                    false
                }
                // A write with no answer is sent again in the background
                // (API 7, "Answers"); a call is not.
                Status::Sent { deadline } => !call && deadline <= now,
                Status::Done { .. } => false,
            };
            if go {
                out.push(self.send(i, now, led));
            }
        }
        out
    }

    /// One copy of ask `i`. `led`: as in `due_led`.
    fn send(&mut self, i: u32, now: u32, led: Option<&[bool]>) -> (u32, Ask) {
        let a = &self.asks[ix(i)];
        let sslot = a.sslot;
        let mut number = a.number;
        let root = a.root();
        if number == 0 && !root {
            // @rule stream-numbers.1: numbers rise in the order made, taken
            // at the first send (under C1, in the order first sent).
            let n = self.last.entry(sslot).or_insert(0);
            *n += 1;
            number = *n;
        }
        let (before, floor) = if root { (0, 0) } else { (self.before(sslot, number), self.floor(sslot, number)) };
        let group = self.asks[ix(i)].group;
        // Decision E5: a server session's ask to a partition its own server
        // leads goes to its own kernel directly, whatever leader the session
        // last heard of, and has no deadline: it cannot be lost, and it ends
        // with its server, which ends the session too. Every other copy goes
        // over the network; a server session's deadline starts at its first
        // such copy.
        let direct = !root && led.is_some_and(|l| l[ix(group)]);
        if !direct && led.is_some() && self.asks[ix(i)].net.is_none() {
            self.asks[ix(i)].net = Some(now);
        }
        // Decision E15: a call's deadline is its one deadline, counted from
        // when it was made, the same for every copy. A write's is its
        // background resend timer, which runs per copy.
        let call_end = self.deadline(i, led).unwrap_or(NEVER);
        let a = &mut self.asks[ix(i)];
        a.number = number;
        let copy = a.copies;
        a.copies += 1;
        let deadline = if direct {
            NEVER
        } else if a.body.is_call() {
            call_end
        } else {
            now.saturating_add(
                self.timeout_min + below(mix(self.salt ^ (u64::from(i) << 20) ^ u64::from(copy)), self.timeout_span),
            )
        };
        a.status = Status::Sent { deadline };
        let to = if direct { self.endpoint } else { self.lead[ix(group)].unwrap_or(self.guess[ix(group)]) };
        let ask = Ask {
            group,
            origin: self.endpoint,
            reply: self.endpoint,
            relayed: false,
            session: self.id,
            link_ask: u64::from(i),
            copy,
            writer: a.writer,
            inside: a.inside,
            stream: self.id,
            number,
            before,
            floor,
            body: a.body.clone(),
        };
        (to, ask)
    }

    /// The number before `n` in its stream: the last number made below it
    /// that is not a hole.
    fn before(&self, sslot: u32, n: u64) -> u64 {
        // @rule stream-numbers.2: each write names the number before it.
        let holes = self.holes.get(&sslot);
        let far = self.far.get(&sslot);
        let mut b = n - 1;
        while b > 0 && (holes.is_some_and(|h| h.contains(&b)) || far.is_some_and(|h| h.contains(&b))) {
            b -= 1;
        }
        b
    }

    /// The writer's lowest unanswered number in the stream, at most `n`.
    fn floor(&self, sslot: u32, n: u64) -> u64 {
        // @rule stream-numbers.9: every copy carries its stream's floor.
        let mut f = n;
        for i in &self.open {
            let a = &self.asks[ix(*i)];
            if a.sslot == sslot && a.number != 0 && a.number < f && !a.root() {
                f = a.number;
            }
        }
        f
    }

    /// Ask `i` takes its last answer.
    fn done(&mut self, i: u32, code: u8, version: Option<Version>, skipped: bool, rechain: bool, now: u32) {
        let a = &mut self.asks[ix(i)];
        a.status = Status::Done { code, version, skipped };
        a.done_at = now;
        let (sslot, number, stale) = (a.sslot, a.number, a.stale);
        if stale && code == crate::lead::CONFLICT {
            self.made.stale_conflicts += 1;
        }
        // @rule stream-numbers.14: a call told `unknown` is not sent again;
        // the writer's next copy of any later ask names the call's own number
        // before, so its number becomes a hole. (Planted mistakes s01: no
        // rechain; s02: the rechain names one number too far back.)
        if rechain && number != 0 && self.plant != Plant::S01 {
            self.made.rechains += 1;
            if self.plant == Plant::S02 {
                let b = self.before(sslot, number);
                if b > 0 {
                    self.far.entry(sslot).or_default().insert(b);
                }
            }
            self.holes.entry(sslot).or_default().insert(number);
        }
        self.open.retain(|j| *j != i);
        self.finals.push(Final { link: i, code, skipped });
    }

    /// An answer came back.
    pub fn on_answer(&mut self, ans: &Answer, now: u32) {
        if !self.alive || ans.session != self.id || ans.link_ask >= len64(&self.asks) {
            return;
        }
        let i = u32::try_from(ans.link_ask).expect("a link ask number");
        let a = &mut self.asks[ix(i)];
        // @rule client-sessions.1: only the answer to the latest copy.
        if ans.copy + 1 != a.copies || matches!(a.status, Status::Done { .. }) {
            return;
        }
        let g = ix(a.group);
        // @rule route-smart.1: no answer here carries a slot's row (every
        // slot stays in its group), so the server an answer names is taken
        // as the leader of the ask's group, as for a moved with no row: a
        // leader's refusal during a transfer (`writer-judging.11`).
        if let Some(l) = ans.leader {
            self.lead[g] = Some(l);
        }
        let call = a.body.is_call();
        a.status = match ans.code {
            // @rule route-smart.2: on no-leader, wait and send the same
            // attempt again; never final.
            NO_LEADER => {
                self.lead[g] = None;
                self.guess[g] = (self.guess[g] + 1) % SERVERS;
                Status::Again { at: now + 2 }
            }
            // @rule route-smart.1: on moved, send the same attempt again to
            // the server named. @rule route-smart.2: on retry, the same: a
            // later ask behind its writer's live call (`stream-numbers.16`),
            // or a relay's answer under planted mistake s17.
            MOVED | RETRY => Status::Again { at: now + 1 },
            // @rule stream-numbers.6: after gap, send again, in order.
            GAP => Status::Again { at: now + 1 },
            // A write that may have committed is sent again in the
            // background, with the same number, until a definite answer.
            UNKNOWN if !call => Status::Again { at: now + 2 },
            code => {
                if let AskBody::Write(c) = &a.body {
                    if let Some(v) = ans.version.or(ans.current) {
                        self.known.insert(c.key.clone(), v);
                    }
                }
                // @rule stream-numbers.2, client-sessions.7: a first send's
                // refusal is left out of the log, so its number is a hole:
                // a later write names the one before it.
                if !call && code != DONE && ans.copy == 0 {
                    let (sslot, number) = (a.sslot, a.number);
                    self.holes.entry(sslot).or_default().insert(number);
                }
                // A call told `unknown`, or `skipped` (read as `unknown`).
                let rechain = call && (code == UNKNOWN || ans.skipped);
                self.done(i, code, ans.version, ans.skipped, rechain, now);
                return;
            }
        };
        // @rule stream-numbers.6: after gap, the writer sends again, in
        // order, from the first lost one: every lower number of the stream
        // still waiting for its answer goes again with it, whether its copy
        // is out or it waits to be sent again later (after `no-leader`,
        // `moved` or `unknown`). Left behind, that one would be missing from
        // the frame, and every number above it refused `gap` again. A call
        // whose copy is out is not sent again: a leader may have taken it.
        if ans.code == GAP {
            let (sslot, n) = (self.asks[ix(i)].sslot, self.asks[ix(i)].number);
            for j in &self.open {
                let b = &mut self.asks[ix(*j)];
                let out = matches!(b.status, Status::Sent { .. }) && !b.body.is_call();
                let waiting = out || matches!(b.status, Status::Again { .. });
                if b.sslot == sslot && b.number != 0 && b.number < n && waiting {
                    b.status = Status::Again { at: now + 1 };
                }
            }
        }
    }

    /// Tests only: ask `i` goes again at tick `at`, as if its last answer
    /// had told the writer to send it again (a relay's `retry`).
    #[cfg(test)]
    pub fn again(&mut self, i: u32, at: u32) {
        self.asks[ix(i)].status = Status::Again { at };
        if !self.open.contains(&i) {
            self.open.push(i);
        }
    }

    /// Whether number `n` of this session's stream in slot `sslot` (across
    /// groups) is a hole: a number that will never be in the log.
    #[must_use]
    pub fn is_hole(&self, sslot: u32, n: u64) -> bool {
        self.holes.get(&sslot).is_some_and(|h| h.contains(&n))
    }

    /// The first ask with no last answer, if the session lives.
    #[must_use]
    pub fn open_ask(&self) -> Option<u64> {
        if !self.alive {
            return None;
        }
        self.open.first().map(|i| u64::from(*i))
    }

    /// The session ends with its server's life. Its asks are left as they
    /// are: nobody waits for them.
    pub fn die(&mut self) {
        self.alive = false;
        self.open.clear();
    }

    /// Hashes where each ask stands.
    pub fn hash_into(&self, t: &mut Trace) {
        t.varint(self.id);
        t.varint(len64(&self.asks));
        for a in &self.asks {
            t.varint(a.number);
            t.varint(u64::from(a.copies));
            match a.status {
                Status::Done { code, version, skipped } => {
                    t.u8(1);
                    t.u8(code);
                    t.varint(version.map_or(0, |v| v.seq + 1));
                    t.u8(u8::from(skipped));
                }
                _ => t.u8(0),
            }
        }
    }
}

/// A number in `[0, n)` from 64 bits. `n` must be above zero.
fn below(x: u64, n: u32) -> u32 {
    u32::try_from(((x >> 32) * u64::from(n)) >> 32).expect("below n")
}

/// The fixed keys of a group: 8 rows at depth 1, and 2 rooms of 2 rows at
/// depth 2. 12 keys in 10 partitions.
#[must_use]
pub fn fixed_keys(group: u32) -> Vec<Key> {
    let mut ks = Vec::new();
    for p in ["a", "b", "c", "d", "e", "f", "g", "h"] {
        ks.push(Key { group, partition: p.as_bytes().to_vec(), row: None });
    }
    for p in ["r", "s"] {
        for r in ["x", "y"] {
            ks.push(Key { group, partition: p.as_bytes().to_vec(), row: Some(r.as_bytes().to_vec()) });
        }
    }
    ks
}

const FIELDS: [&str; 3] = ["f", "g", "h"];
const INNER: [&str; 2] = ["u", "v"];
/// The second steps `shapes` draws (V5-59): `INNER`'s two, indices of an
/// array of up to 2 items, inside, at its length and past it, `length`,
/// and `__proto__`.
const INNER_SHAPES: [&str; 7] = ["u", "v", "0", "1", "2", "length", "__proto__"];
const TEXTS: [&str; 4] = ["t0", "t1", "t2", "t3"];

/// A value from 64 bits. `whole` asks for a whole row: an object most of
/// the time, never a text (`data` 5 spreads a text root's characters into
/// the object a field write makes of it).
fn value(bits: u64, whole: bool, depth: u32) -> Val {
    let b = bits.to_le_bytes();
    let pick = if whole { [12, 13, 14, 15, 0, 1, 2, 4, 12, 13][ix(u32::from(b[0] % 10))] } else { b[0] % 16 };
    match pick {
        0 => Val::Null,
        1 => Val::Undef,
        2 => Val::Bool(false),
        3 => Val::Bool(true),
        4..=7 => Val::Int(i32::from(b[1] % 5) - 1),
        8..=11 => Val::Text(TEXTS[ix(u32::from(b[1] % 4))].as_bytes().to_vec()),
        _ if depth > 0 => Val::Int(i32::from(b[1] % 5)),
        _ => {
            let n = 1 + b[2] % 3;
            let mut fs = Vec::new();
            for k in 0..n {
                let f = FIELDS[ix((u32::from(b[3]) + u32::from(k)) % 3)].as_bytes().to_vec();
                if fs.iter().any(|(g, _): &(Vec<u8>, Val)| *g == f) {
                    continue;
                }
                fs.push((f, value(mix(bits ^ u64::from(k)), false, depth + 1)));
            }
            Val::Obj(fs)
        }
    }
}

/// A bytes value of 1 to 3 bytes from 64 bits: its length from byte 6, its
/// bytes from byte 4 on.
fn bytes(bits: u64) -> Val {
    let b = bits.to_le_bytes();
    Val::Bytes(b[4..5 + ix(u32::from(b[6] % 3))].to_vec())
}

/// An array of 0 to 2 items from 64 bits, its length from byte 5, each
/// item drawn as a value one level down is: null, undefined, a boolean,
/// an int or a text (`shapes`, V5-59).
fn array(bits: u64) -> Val {
    let n = bits.to_le_bytes()[5] % 3;
    Val::Array((0..n).map(|k| value(mix(bits ^ (u64::from(k) + 1) << 40), false, 1)).collect())
}

/// A key of `group`'s fixed keys, other than `k`, in the same slot as `k`:
/// in another partition if `other_part`, else any row but `k`.
fn same_slot(k: &Key, other_part: bool, bits: u64) -> Key {
    let want = slot_of(&k.partition);
    let ks: Vec<Key> = fixed_keys(k.group)
        .into_iter()
        .filter(|x| slot_of(&x.partition) == want && x != k && (!other_part || x.partition != k.partition))
        .collect();
    ks[ix(below(bits, len32(&ks)))].clone()
}

/// A method by the call mix, from a draw below 1,000.
fn method(m: &CallMix, d: u32) -> Option<Method> {
    let ways = [
        (m.sell, Some(Method::Sell)),
        (m.two, Some(Method::Two)),
        (m.nest, Some(Method::Nest)),
        (m.nest2, Some(Method::Nest2)),
        (m.chain, Some(Method::Chain)),
        (m.other, Some(Method::Other)),
        (m.empty, Some(Method::Empty)),
        (m.throw, Some(Method::Throw)),
    ];
    let mut at = 0;
    for (w, x) in ways {
        at += w;
        if d < at {
            return x;
        }
    }
    // The rest are root calls.
    None
}

/// A call on `key` by method `m`, with the second row its handler uses.
#[must_use]
pub fn call_on(m: Method, key: &Key, bits: u64) -> Call {
    let other = match m {
        Method::Two => Some(same_slot(key, false, bits)),
        Method::Nest2 => Some(same_slot(key, true, bits)),
        Method::Other | Method::Chain => {
            let ks = fixed_keys(1 - key.group);
            Some(ks[ix(below(bits, len32(&ks)))].clone())
        }
        _ => None,
    };
    Call { method: m, path: Some(key.clone()), other, pick: u32::from(bits.to_le_bytes()[7]) }
}

/// A root call: no row of its own; its handler writes `key` through its
/// server's session.
fn root_call(key: &Key, bits: u64) -> Call {
    let m = [Method::Sell, Method::Two, Method::Other, Method::Empty, Method::Throw][ix(below(bits, 5))];
    Call { method: m, path: None, other: Some(key.clone()), pick: u32::from(bits.to_le_bytes()[7]) }
}

/// Makes asks by a configuration's mix. Every draw is made whatever the ask
/// turns out to be, so the stream of draws does not depend on the world.
#[derive(Clone, Debug)]
struct Maker {
    rng: Rng,
    /// Who makes the reserve's new keys: a client's or a server's index.
    who: u32,
    /// Per group: the new keys made so far.
    made: Vec<Vec<Key>>,
}

impl Maker {
    fn new(who: u32, seed: u64) -> Maker {
        Maker { rng: Rng::new(seed), who, made: vec![Vec::new(); ix(GROUPS)] }
    }

    fn make(&mut self, s: &mut Session, cfg: &Config, now: u32) {
        let r = &mut self.rng;
        let kind = r.below(1000);
        let group = r.below(GROUPS);
        let pick = r.next_u64();
        let fpick = r.next_u64();
        let vbits = r.next_u64();
        let guard = r.below(1000);
        let stale = r.below(1000);
        let mpick = r.below(1000);
        let cbits = r.next_u64();
        let m = cfg.mix;
        let fixed = fixed_keys(group);
        let made = &mut self.made[ix(group)];
        let key = match made.last() {
            Some(k) if pick.is_multiple_of(8) => k.clone(),
            _ => fixed[ix(below(pick, 12))].clone(),
        };
        let field: Vec<Vec<u8>> = {
            let f = FIELDS[ix(below(fpick, 3))].as_bytes().to_vec();
            if fpick % 10 < 3 {
                // In `shapes`, the second step from seven names by the same
                // byte (V5-59).
                let b = fpick.to_le_bytes()[1];
                let inner = if cfg.shapes { INNER_SHAPES[ix(u32::from(b % 7))] } else { INNER[ix(u32::from(b % 2))] };
                vec![f, inner.as_bytes().to_vec()]
            } else {
                vec![f]
            }
        };
        let writes = m.set + m.field + m.remove + m.new_key;
        // A call's share. Writes-only makes it a whole-row set on the key
        // the call was aimed at (a root call's too), with a guard drawn as
        // for any write; every draw above is made all the same.
        let call = kind >= writes;
        if call && !cfg.writes_only {
            let call = match method(&m.calls, mpick) {
                Some(x) => call_on(x, &key, cbits),
                None => root_call(&key, cbits),
            };
            s.make(AskBody::Call(call), now);
            return;
        }
        let (key, path, kind) = if kind < m.set || call {
            (key, Vec::new(), ChangeKind::Set(value(vbits, true, 0)))
        } else if kind < m.set + m.field {
            // In `bytes`, a field write of one step writes bytes one time in
            // two, by the value draw's top bit (V5-51).
            // In `shapes`, an array one time in two, by the same bit (V5-59).
            let top = field.len() == 1 && vbits >> 63 == 0;
            let v = if cfg.bytes && top {
                bytes(vbits)
            } else if cfg.shapes && top {
                array(vbits)
            } else {
                value(vbits, false, 0)
            };
            (key, field, ChangeKind::Set(v))
        } else if kind < m.set + m.field + m.remove {
            let path = if fpick.is_multiple_of(4) { field } else { Vec::new() };
            (key, path, ChangeKind::Remove)
        } else {
            // A new key, from a reserve no seed has written: a new row at
            // depth 1, or a new row in a room.
            let name = alloc::format!("n{}x{}", self.who, made.len()).into_bytes();
            let k = if pick.is_multiple_of(2) {
                Key { group, partition: name, row: None }
            } else {
                let room = if pick % 4 < 2 { "r" } else { "s" };
                Key { group, partition: room.as_bytes().to_vec(), row: Some(name) }
            };
            made.push(k.clone());
            (k, Vec::new(), ChangeKind::Set(value(vbits, true, 0)))
        };
        let on_purpose = guard < cfg.guard_per_1000 && stale < cfg.stale_per_1000;
        let g = if guard < cfg.guard_per_1000 {
            let v = s.known(&key).unwrap_or_default();
            if on_purpose {
                Guard::Version(Version { epoch: v.epoch, seq: v.seq.wrapping_sub(1) })
            } else {
                Guard::Version(v)
            }
        } else {
            Guard::None
        };
        let i = s.make(AskBody::Write(Change { key, path, kind, guard: g }), now);
        s.asks[ix(i)].stale = on_purpose;
    }

    /// Two calls to one partition, made together: pipelined calls of one
    /// writer.
    fn pair(&mut self, s: &mut Session, cfg: &Config, now: u32) {
        let r = &mut self.rng;
        let group = r.below(GROUPS);
        let pick = r.next_u64();
        let m1 = r.below(1000);
        let m2 = r.below(1000);
        let b1 = r.next_u64();
        let b2 = r.next_u64();
        let key = fixed_keys(group)[ix(below(pick, 12))].clone();
        for (d, bits) in [(m1, b1), (m2, b2)] {
            let x = method(&cfg.mix.calls, d).unwrap_or(Method::Sell);
            s.make(AskBody::Call(call_on(x, &key, bits)), now);
        }
    }
}

/// A client process: one session for its whole life.
#[derive(Clone, Debug)]
pub struct Client {
    pub session: Session,
    maker: Maker,
}

impl Client {
    #[must_use]
    pub fn new(index: u32, session: Session, seed: u64) -> Client {
        Client { session, maker: Maker::new(index, seed) }
    }

    /// One tick: maybe a burst of new asks, then what is due.
    pub fn tick(&mut self, now: u32, cfg: &Config, making: bool) -> Vec<(u32, Ask)> {
        let burst = self.maker.rng.chance(cfg.burst_per_1000);
        let n = 1 + self.maker.rng.below(cfg.burst_max);
        if burst && making {
            for _ in 0..n {
                self.maker.make(&mut self.session, cfg, now);
            }
        }
        self.session.due(now)
    }
}

/// One server life's own session. Server code writes through it, and so do
/// handler runs whose asks have no run stream.
#[derive(Clone, Debug)]
pub struct ServerSession {
    pub server: u32,
    pub session: Session,
    maker: Maker,
}

impl ServerSession {
    #[must_use]
    pub fn new(server: u32, session: Session, seed: u64) -> ServerSession {
        ServerSession { server, session, maker: Maker::new(SERVERS + server, seed) }
    }

    /// Server code's burst, when one is due: 1 to `server_burst_max` asks
    /// by the mix, and in some bursts two calls to one partition as well.
    /// Writes-only turns server code off, as in the heal: it draws its
    /// burst and makes no ask, so it skips the draws of the asks it no
    /// longer makes. They come from server code's own generator, so no
    /// other draw moves.
    pub fn code(&mut self, now: u32, cfg: &Config, making: bool) {
        if cfg.server_code_every > 0 && now.is_multiple_of(cfg.server_code_every) {
            let n = 1 + self.maker.rng.below(cfg.server_burst_max);
            let pair = self.maker.rng.chance(cfg.server_pair_per_1000);
            if making && !cfg.writes_only {
                for _ in 0..n {
                    self.maker.make(&mut self.session, cfg, now);
                }
                if pair {
                    self.maker.pair(&mut self.session, cfg, now);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lead::Config;

    fn answer(s: &Session, link_ask: u64, copy: u32, code: u8) -> Answer {
        Answer {
            origin: s.endpoint,
            session: s.id,
            link_ask,
            copy,
            code,
            version: Some(Version { epoch: 0, seq: 7 }),
            current: None,
            skipped: false,
            leader: Some(2),
            result: None,
        }
    }

    fn write(group: u32, p: &str) -> AskBody {
        let key = Key { group, partition: p.as_bytes().to_vec(), row: None };
        AskBody::Write(Change { key, path: Vec::new(), kind: ChangeKind::Remove, guard: Guard::None })
    }

    #[test]
    fn numbers_rise_per_slot_and_only_the_latest_copy_counts() {
        let mut s = Session::new(9, 4, &Config::BASE, 1);
        s.make(write(0, "a"), 0);
        s.make(write(0, "c"), 0);
        s.make(write(0, "b"), 0);
        let out = s.due(0);
        // "a" and "c" share slot 0; "b" is in slot 1.
        let nums: Vec<(u64, u64)> = out.iter().map(|(_, a)| (a.number, a.before)).collect();
        assert_eq!(nums, [(1, 0), (2, 1), (1, 0)]);
        // No answer: sent again after the timeout, same number, copy 1.
        let again = s.due(100);
        assert_eq!(again.len(), 3);
        assert!(again.iter().all(|(_, a)| a.copy == 1));
        // The answer to copy 0 is late and is not taken.
        s.on_answer(&answer(&s, 0, 0, DONE), 101);
        assert!(s.open_ask() == Some(0));
        s.on_answer(&answer(&s, 0, 1, DONE), 101);
        assert_eq!(s.open_ask(), Some(1));
        assert_eq!(s.known(&Key { group: 0, partition: b"a".to_vec(), row: None }), Some(Version { epoch: 0, seq: 7 }));
    }

    #[test]
    fn refusals_send_the_same_attempt_again() {
        let mut s = Session::new(9, 4, &Config::BASE, 1);
        s.make(write(1, "a"), 0);
        let (to, _) = s.due(0)[0].clone();
        s.on_answer(&answer(&s, 0, 0, NO_LEADER), 1);
        assert!(s.due(2).is_empty(), "no-leader waits");
        let (to2, a) = s.due(3)[0].clone();
        assert_eq!((a.number, a.copy), (1, 1));
        assert_ne!(to, to2, "it tries the next server");
        s.on_answer(&answer(&s, 0, 1, MOVED), 4);
        let (to3, a) = s.due(5)[0].clone();
        assert_eq!((to3, a.number, a.copy), (2, 1, 2), "moved names the server");
    }

    #[test]
    fn after_gap_the_first_lost_one_goes_again_with_it() {
        let mut s = Session::new(9, 4, &Config::BASE, 1);
        for p in ["a", "c", "e"] {
            s.make(write(0, p), 0);
        }
        let out = s.due(0);
        assert_eq!(out.iter().map(|(_, a)| a.number).collect::<Vec<_>>(), [1, 2, 3], "one slot");
        // Number 1 waits two ticks after no-leader; number 3 is refused gap.
        s.on_answer(&answer(&s, 0, 0, NO_LEADER), 1);
        s.on_answer(&answer(&s, 2, 0, GAP), 1);
        // From the first lost one, in order, in one turn: 1 and 3 (2 is
        // waiting too, its copy out, so it goes as well).
        let again: Vec<u64> = s.due(2).iter().map(|(_, a)| a.number).collect();
        assert_eq!(again, [1, 2, 3]);
    }

    fn call(group: u32, p: &str) -> AskBody {
        let key = Key { group, partition: p.as_bytes().to_vec(), row: None };
        AskBody::Call(Call { method: Method::Sell, path: Some(key), other: None, pick: 0 })
    }

    #[test]
    fn a_call_told_unknown_is_not_sent_again_and_its_number_is_a_hole() {
        let mut s = Session::new(9, 4, &Config::BASE, 1);
        s.make(write(0, "a"), 0);
        s.make(call(0, "c"), 0);
        assert_eq!(s.due(0).len(), 2);
        s.on_answer(&answer(&s, 1, 0, UNKNOWN), 1);
        assert!(s.is_hole(0, 2), "the rechain makes the call's number a hole");
        s.make(write(0, "e"), 2);
        let out = s.due(2);
        assert_eq!(out.iter().map(|(_, a)| (a.number, a.before)).collect::<Vec<_>>(), [(3, 1)]);
        assert_eq!(s.made.rechains, 1);
    }

    #[test]
    fn a_call_with_no_answer_is_told_unknown_at_its_timeout() {
        let mut s = Session::new(9, 4, &Config::BASE, 1);
        s.make(call(0, "c"), 0);
        assert_eq!(s.due(0).len(), 1);
        let late = Config::BASE.call_timeout_min + Config::BASE.call_timeout_span;
        assert!(s.due(late).is_empty(), "a call is never sent again on its own");
        assert!(matches!(s.asks[0].status, Status::Done { code: UNKNOWN, .. }));
        assert_eq!(s.finals.len(), 1);
    }

    /// Answers every copy due at each tick from 0 with `code`, as a leader
    /// would at once, until ask 0 has its last answer or tick `until`.
    fn refuse_each_copy(s: &mut Session, code: u8, until: u32) -> u32 {
        let mut t = 0;
        while matches!(s.asks[0].status, Status::New | Status::Sent { .. } | Status::Again { .. }) && t < until {
            for (_, a) in s.due(t) {
                let ans = answer(s, a.link_ask, a.copy, code);
                s.on_answer(&ans, t);
            }
            t += 1;
        }
        t
    }

    #[test]
    fn a_calls_deadline_counts_from_when_it_was_made_not_from_each_copy() {
        // Decision E15 (`error-shape.3`: "no definite answer within its
        // timeout"): a copy refused `retry` or `gap` is sent again, and the
        // call still ends at the one deadline it had when it was made. With
        // a deadline started again at each copy, a call refused at once each
        // time never ends.
        let cfg = Config::BASE;
        let last = cfg.call_timeout_min + cfg.call_timeout_span;
        for code in [RETRY, GAP] {
            let mut s = Session::new(9, 4, &cfg, 1);
            s.make(call(0, "c"), 0);
            refuse_each_copy(&mut s, code, 10 * last);
            let a = &s.asks[0];
            assert!(matches!(a.status, Status::Done { code: UNKNOWN, .. }), "refused {code} each time: {a:?}");
            assert!(a.copies > 10, "it was sent again: {} copies", a.copies);
            assert!(a.done_at >= cfg.call_timeout_min && a.done_at < last, "ended at tick {}", a.done_at);
            assert!(s.is_hole(0, 1), "its number is a hole");
        }
    }

    #[test]
    fn under_c1_a_held_calls_deadline_still_counts_from_when_it_was_made() {
        // Decision E15: under C1 a call that waited behind its writer's
        // earlier call keeps the deadline it had when it was made; its first
        // copy does not start a new one.
        let cfg = Config::BASE;
        let mut s = Session::new(9, 4, &cfg, 1);
        s.rules(ClientRule::C1, Plant::None);
        s.make(call(0, "a"), 0);
        s.make(call(0, "a"), 0);
        assert_eq!(s.due(0).len(), 1, "the second call waits");
        s.on_answer(&answer(&s, 0, 0, DONE), 30);
        let out = s.due(30);
        assert_eq!(out.iter().map(|(_, a)| a.link_ask).collect::<Vec<_>>(), [1], "then it goes");
        let mut t = 31;
        while matches!(s.asks[1].status, Status::Sent { .. }) && t < 300 {
            assert!(s.due(t).is_empty(), "a call is never sent again on its own");
            t += 1;
        }
        let a = &s.asks[1];
        assert!(matches!(a.status, Status::Done { code: UNKNOWN, .. }), "{a:?}");
        assert!(a.done_at < cfg.call_timeout_min + cfg.call_timeout_span, "ended at tick {}", a.done_at);
    }

    #[test]
    fn under_c1_an_ask_waits_behind_its_writers_call_to_its_partition_only() {
        let mut s = Session::new(9, 4, &Config::BASE, 1);
        s.rules(ClientRule::C1, Plant::None);
        s.make(call(0, "a"), 0);
        s.make(write(0, "a"), 0);
        s.make(write(0, "c"), 0);
        let out = s.due(0);
        // "a" and "c" share slot 0: the write to "c" goes, and takes its
        // number at its first send.
        assert_eq!(out.iter().map(|(_, a)| (a.number, a.before)).collect::<Vec<_>>(), [(1, 0), (2, 1)]);
        assert_eq!(s.made.behind_same, 1);
        assert_eq!(s.made.behind_slot, 1);
        s.on_answer(&answer(&s, 0, 0, DONE), 3);
        let out = s.due(3);
        assert_eq!(out.iter().map(|(_, a)| (a.number, a.before)).collect::<Vec<_>>(), [(3, 2)]);
        // With planted mistake s08 the write would not have waited.
        let mut t = Session::new(9, 4, &Config::BASE, 1);
        t.rules(ClientRule::C1, Plant::S08);
        t.make(call(0, "a"), 0);
        t.make(write(0, "a"), 0);
        assert_eq!(t.due(0).len(), 2);
    }

    #[test]
    fn under_c1_a_write_behind_a_call_waits_as_long_as_a_call_may() {
        let cfg = Config::BASE;
        assert!(cfg.timeout_min + cfg.timeout_span < cfg.call_timeout_min, "the resend dial is the shorter");
        let mut s = Session::new(9, 4, &cfg, 1);
        s.rules(ClientRule::C1, Plant::None);
        s.make(call(0, "a"), 0);
        assert_eq!(s.due(0).len(), 1, "the call goes");
        // The write is made after a write's resend dial, so its own
        // deadline, counted from then, comes after the call's (decision
        // E15).
        let dial = cfg.timeout_min + cfg.timeout_span;
        s.make(write(0, "a"), dial);
        assert!(s.due(dial).is_empty(), "the write waits");
        // Past a write's resend dial the write still waits: it fails
        // `timeout` only at the deadline a call has.
        let t = 2 * dial;
        assert!(s.due(t).is_empty());
        assert!(matches!(s.asks[1].status, Status::New), "still waiting at tick {t}");
        // The call is told `unknown` at its timeout, which ends the wait.
        let mut t = t + 1;
        let out = loop {
            let out = s.due(t);
            if !out.is_empty() || t > 1000 {
                break out;
            }
            t += 1;
        };
        assert!(matches!(s.asks[0].status, Status::Done { code: UNKNOWN, .. }));
        assert_eq!(s.asks[0].done_at, t, "at the tick the call ends");
        assert_eq!(out.iter().map(|(_, a)| a.link_ask).collect::<Vec<_>>(), [1], "then the write goes");
    }

    #[test]
    fn a_rechain_one_too_far_back_is_planted_mistake_s02() {
        let mut s = Session::new(9, 4, &Config::BASE, 1);
        s.rules(ClientRule::C0, Plant::S02);
        s.make(write(0, "a"), 0);
        s.make(call(0, "c"), 0);
        let _ = s.due(0);
        s.on_answer(&answer(&s, 1, 0, UNKNOWN), 1);
        s.make(write(0, "e"), 2);
        let out = s.due(2);
        assert_eq!(out.iter().map(|(_, a)| (a.number, a.before)).collect::<Vec<_>>(), [(3, 0)]);
        assert!(!s.is_hole(0, 1), "the number skipped is no hole");
    }

    /// Writes-only: each call drawn becomes a whole-row set on the key the
    /// call was aimed at, with the guard any write with its draws carries;
    /// every other ask, and every draw, is the same.
    #[test]
    fn writes_only_makes_each_drawn_call_a_whole_row_set_and_draws_the_same() {
        // More stale guards than the page's 40 in 1,000, so that some
        // drawn calls carry one.
        let calls = Config { stale_per_1000: 300, ..Config::CALLS };
        let wo = Config { writes_only: true, ..calls };
        let (mut a, mut b) = (Maker::new(0, 7), Maker::new(0, 7));
        let (mut sa, mut sb) = (Session::new(9, 4, &calls, 1), Session::new(9, 4, &wo, 1));
        // Each fixed key has a version the session knows, as after answers.
        for g in 0..GROUPS {
            for (k, seq) in fixed_keys(g).into_iter().zip(1..) {
                let v = Version { epoch: 1 + g, seq };
                sa.known.insert(k.clone(), v);
                sb.known.insert(k, v);
            }
        }
        // The maker's draws, made again in its order: the kind, the group,
        // the key's, the field's and the value's; then the guard's and the
        // stale guard's, kept; then the method's and the call's.
        let mut r = Rng::new(7);
        let mut drawn = Vec::new();
        for t in 0..400 {
            a.make(&mut sa, &calls, t);
            b.make(&mut sb, &wo, t);
            let _ = (r.below(1000), r.below(GROUPS), r.next_u64(), r.next_u64(), r.next_u64());
            drawn.push((r.below(1000), r.below(1000)));
            let _ = (r.below(1000), r.next_u64());
        }
        assert_eq!(r.next_u64(), b.rng.clone().next_u64(), "the draws made again are the maker's");
        assert_eq!(a.rng.next_u64(), b.rng.next_u64(), "the same draws");
        assert_eq!(sa.asks.len(), sb.asks.len());
        assert_eq!(sb.asks.len(), drawn.len(), "one ask for each make");
        let (mut n, mut guarded, mut stale) = (0, 0, 0);
        for ((x, y), &(guard, st)) in sa.asks.iter().zip(&sb.asks).zip(&drawn) {
            match (&x.body, &y.body) {
                (AskBody::Call(c), AskBody::Write(w)) => {
                    n += 1;
                    assert_eq!(Some(&w.key), c.path.as_ref().or(c.other.as_ref()));
                    assert!(w.path.is_empty() && matches!(w.kind, ChangeKind::Set(_)), "{w:?}");
                    // The guard drawn as for any write: none, the key's
                    // known version, or one below it on purpose.
                    let on_purpose = guard < wo.guard_per_1000 && st < wo.stale_per_1000;
                    let v = sb.known(&w.key).unwrap_or_default();
                    let want = if guard >= wo.guard_per_1000 {
                        Guard::None
                    } else if on_purpose {
                        Guard::Version(Version { epoch: v.epoch, seq: v.seq.wrapping_sub(1) })
                    } else {
                        Guard::Version(v)
                    };
                    assert_eq!((&w.guard, y.stale), (&want, on_purpose), "{w:?}");
                    guarded += u32::from(want != Guard::None);
                    stale += u32::from(on_purpose);
                }
                (p, q) => assert_eq!(p, q),
            }
        }
        assert!(n > 50, "only {n} calls drawn");
        assert!(guarded > 10 && guarded < n && stale > 3, "{guarded} of {n} guarded, {stale} on purpose");
        assert_eq!((sa.made.calls, sb.made.calls), (u64::from(n), 0));
    }

    /// Writes-only turns server code off: no ask, and the draws it makes
    /// when it makes nothing, as in the heal.
    #[test]
    fn writes_only_turns_server_code_off_as_in_the_heal() {
        let wo = Config { writes_only: true, ..Config::CALLS };
        let new = |c: &Config| ServerSession::new(1, Session::new(5, 1, c, 1), 3);
        let (mut on, mut off, mut idle) = (new(&Config::CALLS), new(&wo), new(&Config::CALLS));
        for t in 0..200 {
            on.code(t, &Config::CALLS, true);
            off.code(t, &wo, true);
            idle.code(t, &Config::CALLS, false);
        }
        assert!(!on.session.asks.is_empty());
        assert!(off.session.asks.is_empty() && idle.session.asks.is_empty());
        assert_eq!(off.maker.rng.next_u64(), idle.maker.rng.next_u64());
    }

    #[test]
    fn a_dead_session_sends_nothing_and_waits_for_nothing() {
        let mut s = Session::new(9, 1, &Config::BASE, 1);
        s.make(write(0, "a"), 0);
        s.die();
        assert!(s.due(0).is_empty());
        assert_eq!(s.open_ask(), None);
    }
}
