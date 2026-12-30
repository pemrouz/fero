//! Quiet copies in the drive (spec/HEAL.md 2.9, "What Node does"): each
//! copy's [`Quiet`] fed at the drive's own sites, and what it gives carried
//! out: the turns, the dues, the made-up messages stepped into Raft, and
//! the `QUIET`s sent after the step's Raft messages.
//!
//! The drive runs quiet copies only while `2 × ping_ms ≤ election.ms`, so a
//! `PING`'s jitter alone wakes no group. Each input reads the copy's facts
//! from its Raft's basic status, its log and the floors' matches, and its
//! voters' ping times in the order of the cluster's other servers (slice
//! 1's config). Made-up messages wait in a queue that [`Drive::made`]
//! empties at a step's end, each stepped with its drain, so no output is
//! stepped inside another copy's; a copy's turn moves there too, after the
//! turns' walk.

use alloc::boxed::Box;
use alloc::collections::{BinaryHeap, VecDeque};
use alloc::vec::Vec;
use core::cmp::Reverse;

use raft::raftpb as pb;
use raft::{StateType, Storage};
use wire::num::{ix, len64};
use wire::raft_heal::{self, Head, Message, Verb};
use wire::tape::Group;

use super::{Drive, Key, ELECTION_TICK, TURN_FILL};
use crate::quiet::{Facts, Fx, Quiet, State, NEVER};

/// The drive's part of quiet copies, shared by its copies.
#[derive(Debug)]
pub(crate) struct Hush {
    /// Whether the drive runs quiet copies.
    on: bool,
    /// `election.ms`.
    election: u64,
    /// The steady time of the step.
    now: u64,
    /// Each server's ping time, by number: when the thread last took a
    /// frame on its member link.
    heard: Vec<Option<u64>>,
    /// The other voters, in number order: their peer ids, and their
    /// numbers.
    others: Vec<u64>,
    numbers: Vec<u32>,
    /// What one input lends a copy's `Quiet`: the ping times and the
    /// matches, in the voters' order, and the effects.
    pings: Vec<Option<u64>>,
    matches: Vec<u64>,
    fx: Fx,
    /// Each quiet copy's due, the earliest first; an entry that is no
    /// longer its copy's due is passed over when taken.
    dues: BinaryHeap<Reverse<(u64, Key)>>,
    /// The made-up messages to step, in order, each with whether it is a
    /// heartbeat, whose answer is dropped.
    made: VecDeque<(Key, pb::Message, bool)>,
    /// The copies that went quiet or woke: their turns move at the step's
    /// end.
    moved: Vec<Key>,
    /// The copy whose made-up heartbeat Raft is taking.
    beat: Option<Key>,
    /// The `QUIET`s to send: each its server number and its length, its
    /// bytes in `sent` one after another.
    pub(crate) sends: Vec<(u32, u32)>,
    pub(crate) sent: Vec<u8>,
}

/// One input to a copy's `Quiet`.
pub(crate) enum In<'a> {
    /// The count of Raft ticks the copy took in its turn.
    Tick(u64),
    Write,
    Take(&'a Message<'a>),
    Asked,
    Led(u64),
    Sends,
    Back(u64),
    Look,
}

impl Hush {
    /// Under `dials`, its voters given later ([`Hush::voters`]); boxed, so
    /// the drive, moved out of Node and back at each settle, stays as small
    /// as it was.
    pub(crate) fn new(dials: &super::Dials) -> Box<Hush> {
        let election = dials.tick_ms.saturating_mul(ELECTION_TICK);
        Box::new(Hush {
            on: dials.ping_ms.saturating_mul(2) <= election,
            election,
            now: 0,
            heard: Vec::new(),
            others: Vec::new(),
            numbers: Vec::new(),
            pings: Vec::new(),
            matches: Vec::new(),
            fx: Fx::new(),
            dues: BinaryHeap::new(),
            made: VecDeque::new(),
            moved: Vec::new(),
            beat: None,
            sends: Vec::new(),
            sent: Vec::new(),
        })
    }

    /// A copy's `Quiet`, awake, its voters the other servers ([`Hush::give`]).
    pub(crate) fn quiet(&self, me: u64) -> Quiet {
        let mut q = Quiet::new(me, self.election);
        self.give(&mut q);
        q
    }

    /// A copy's `Quiet` takes the other voters; none while the drive runs
    /// no quiet copy, so it holds no heap.
    pub(crate) fn give(&self, q: &mut Quiet) {
        if self.on {
            q.voters(&self.others);
        }
    }

    /// The other voters, each its server number and its Raft id.
    pub(crate) fn voters(&mut self, others: impl Iterator<Item = (u32, u64)>) {
        (self.numbers, self.others) = others.unzip();
        let most = self.numbers.iter().map(|&n| ix(n) + 1).max().unwrap_or(0);
        if most > self.heard.len() {
            self.heard.resize(most, None);
        }
    }

    /// The thread took a frame on server `n`'s member link at `now`.
    pub(crate) fn heard(&mut self, n: u32, now: u64) {
        if ix(n) >= self.heard.len() {
            self.heard.resize(ix(n) + 1, None);
        }
        self.heard[ix(n)] = Some(now);
    }
}

impl Drive {
    /// A copy's quiet state; none while the drive runs none.
    pub(crate) fn quiet_state(&self, key: Key) -> Option<State> {
        if !self.hush.on {
            return None;
        }
        Some(self.copies.get(&key)?.quiet.state())
    }

    /// The steady time of the input being stepped.
    pub(crate) fn quiet_now(&mut self, now: u64) {
        self.hush.now = now;
    }

    /// One input to `key`'s `Quiet`, its effects carried out or queued.
    /// Only the inputs that read the copy's facts build them.
    pub(crate) fn feed(&mut self, key: Key, input: In<'_>) {
        if !self.hush.on {
            return;
        }
        let me = self.id();
        let Some(c) = self.copies.get_mut(&key) else { return };
        let h = &mut self.hush;
        h.pings.clear();
        h.pings.extend(h.numbers.iter().map(|&n| h.heard[ix(n)]));
        h.matches.clear();
        let mut f = Facts::default();
        let reads = matches!(input, In::Tick(_) | In::Take(_) | In::Led(_) | In::Back(_));
        if reads {
            let st = c.node.basic_status();
            let last = c.log.last();
            if st.soft_state.lead == me {
                h.matches.extend(h.others.iter().map(|id| c.matches.get(id).copied().unwrap_or(0)));
            }
            f = Facts {
                term: st.hard_state.get_term(),
                lead: st.soft_state.lead,
                commit: st.hard_state.get_commit(),
                last,
                last_term: c.log.term(last).unwrap_or(0),
                busy: c.reading > 0 || st.lead_transferee != 0 || c.config_busy(),
                matches: &h.matches,
            };
        }
        let (now, q, fx) = (h.now, &mut c.quiet, &mut h.fx);
        fx.clear();
        match input {
            // The facts hold through the turn's ticks, and a copy that went
            // quiet takes no more.
            In::Tick(n) => {
                for _ in 0..n {
                    q.tick(now, &f, &h.pings, fx);
                    if !q.ticks() {
                        break;
                    }
                }
            }
            In::Write => q.write(now, &h.pings, fx),
            In::Take(m) => q.take(now, m, &f, &h.pings, fx),
            In::Asked => q.asked(now, &h.pings, fx),
            In::Led(t) => q.led(now, t, &f, &h.pings, fx),
            In::Sends => q.sends(now, &h.pings, fx),
            In::Back(peer) => q.back(peer, &f, fx),
            In::Look => q.look(now, &h.pings, fx),
        }
        // A `QUIET`'s head holds the term, which an input that reads no
        // facts reads only when it sends.
        let term = if reads || fx.sends.is_empty() { f.term } else { c.node.basic_status().hard_state.get_term() };
        let group = Group { resource: key.0, group: key.1 };
        for &(peer, said) in &fx.sends {
            let Some(at) = h.others.iter().position(|&p| p == peer) else { continue };
            let start = h.sent.len();
            let head = Head { group, incarnation: 0, from: me, to: peer, term };
            raft_heal::put(&mut h.sent, &Message { head, verb: Verb::Quiet(said) })
                .expect("kernel: a QUIET is shorter than 4 GiB");
            let len = u32::try_from(h.sent.len() - start).expect("kernel: a QUIET is shorter than 4 GiB");
            h.sends.push((h.numbers[at], len));
        }
        if let Some((from, term)) = fx.heartbeat {
            let m = pb::Message {
                r#type: Some(pb::MsgHeartbeat),
                from: Some(from),
                to: Some(me),
                term: Some(term),
                commit: Some(0),
                ..Default::default()
            };
            h.made.push_back((key, m, true));
        }
        for &voter in &fx.answers {
            let m = pb::Message {
                r#type: Some(pb::MsgHeartbeatResp),
                from: Some(voter),
                to: Some(me),
                ..Default::default()
            };
            h.made.push_back((key, m, false));
        }
        if fx.slept || fx.woke {
            h.moved.push(key);
        }
        if fx.woke {
            c.due = NEVER;
        }
        let due = q.due();
        if !q.ticks() && due != c.due {
            c.due = due;
            h.dues.push(Reverse((due, key)));
        }
    }

    /// A message Raft hands out for a peer: whether it goes. While `key`
    /// is quiet, the answer to its made-up heartbeat is dropped, an
    /// append's answer goes as it is, with no look at the copy (an append
    /// at its term or above woke it first, so the answer is the rebuff of
    /// an older leader's, or one the durable mark held from before it
    /// went quiet), and any other wakes it first.
    pub(crate) fn quiet_sends(&mut self, key: Key, m: &pb::Message) -> bool {
        let t = m.get_type();
        if !self.hush.on || t == pb::MsgAppResp || self.copies.get(&key).is_none_or(|c| c.quiet.ticks()) {
            return true;
        }
        if t == pb::MsgHeartbeatResp && self.hush.beat == Some(key) {
            return false;
        }
        self.feed(key, In::Sends);
        true
    }

    /// A peer's Raft message about to be stepped into `key`'s copy: a vote
    /// asked, or a leader's frame with its term.
    pub(crate) fn quiet_steps(&mut self, key: Key, m: &pb::Message) {
        match m.get_type() {
            pb::MsgVote | pb::MsgPreVote => self.feed(key, In::Asked),
            pb::MsgApp | pb::MsgHeartbeat | pb::MsgSnap | pb::MsgTimeoutNow => {
                self.feed(key, In::Led(m.get_term()));
            }
            _ => {}
        }
    }

    /// A member's `QUIET`, its bytes read whole by the link's read.
    pub(crate) fn quiet_take(&mut self, flags: u8, body: &[u8]) {
        let m = raft_heal::read(wire::frame::QUIET, flags, body, super::verbs::bound())
            .expect("kernel: a QUIET the link's read took reads again");
        let key = (m.head.group.resource, m.head.group.group);
        self.feed(key, In::Take(&m));
    }

    /// Server `n`'s member link came up: each copy sends it its log end.
    pub(crate) fn quiet_back(&mut self, n: u32) {
        let Some(&peer) = self.peers.get(ix(n)).filter(|_| self.hush.on && n != self.me) else { return };
        let keys: Vec<Key> = self.copies.keys().copied().collect();
        for key in keys {
            self.feed(key, In::Back(peer));
        }
    }

    /// At a tick, before the turns: each quiet copy whose due has passed
    /// takes its look.
    pub(crate) fn looks(&mut self) {
        let now = self.hush.now;
        while let Some(&Reverse((due, key))) = self.hush.dues.peek() {
            if due > now {
                return;
            }
            self.hush.dues.pop();
            if self.copies.get(&key).is_some_and(|c| !c.quiet.ticks() && c.quiet.due() == due && c.due == due) {
                self.feed(key, In::Look);
            }
        }
    }

    /// The step's end of quiet copies: each made-up message stepped, in
    /// order, with its drain (a made-up answer only while its copy leads,
    /// at its term), and then each copy that went quiet leaves its turn and
    /// each that woke takes one.
    pub(crate) fn made(&mut self) {
        if self.hush.made.is_empty() && self.hush.moved.is_empty() {
            return;
        }
        while let Some((key, mut m, beat)) = self.hush.made.pop_front() {
            let Some(c) = self.copies.get_mut(&key) else { continue };
            if !beat {
                let st = c.node.basic_status();
                if st.soft_state.raft_state != StateType::StateLeader {
                    continue;
                }
                m.term = Some(st.hard_state.get_term());
            }
            self.hush.beat = beat.then_some(key);
            let _ = c.node.step(m);
            self.drain(key);
            self.hush.beat = None;
        }
        let mut moved = core::mem::take(&mut self.hush.moved);
        for &key in &moved {
            match self.copies.get(&key).map(|c| (c.quiet.ticks(), c.turn.is_some())) {
                Some((true, false)) => self.take_turn(key),
                Some((false, true)) => self.leave_turn(key),
                _ => {}
            }
        }
        moved.clear();
        self.hush.moved = moved;
    }

    /// `key` takes a turn: the first that holds fewer than [`TURN_FILL`];
    /// with none, the one that holds the fewest, the lowest at a tie.
    pub(crate) fn take_turn(&mut self, key: Key) {
        let turn = self.turns.iter().position(|t| len64(t) < TURN_FILL).or_else(|| {
            let fewest = (0..).zip(&self.turns).min_by_key(|&(n, t)| (t.len(), n));
            fewest.map(|(n, _)| n)
        });
        let turn = turn.expect("kernel: a Raft tick has a turn or more");
        let t = &mut self.turns[turn];
        let at = t.binary_search(&key).unwrap_or_else(|at| at);
        t.insert(at, key);
        if let Some(c) = self.copies.get_mut(&key) {
            c.turn = u32::try_from(turn).ok();
        }
    }

    /// `key` leaves its turn.
    fn leave_turn(&mut self, key: Key) {
        let Some(turn) = self.copies.get_mut(&key).and_then(|c| c.turn.take()) else { return };
        let t = &mut self.turns[ix(turn)];
        if let Ok(at) = t.binary_search(&key) {
            t.remove(at);
        }
    }

    /// When the thread next needs a `Tick` for its copies, as steady
    /// milliseconds, [`NEVER`] for no time: none while a copy is in a turn,
    /// one is stirred, a made-up message waits or a restore runs, or while
    /// the drive runs no quiet copy. An entry no longer current may make it
    /// early, never late.
    pub(crate) fn idle_until(&self) -> Option<u64> {
        let busy = self.turns.iter().any(|t| !t.is_empty())
            || !self.stirred.is_empty()
            || !self.hush.made.is_empty()
            || !self.restoring.is_empty();
        if !self.hush.on || busy {
            return None;
        }
        Some(self.hush.dues.peek().map_or(NEVER, |&Reverse((due, _))| due))
    }

    /// Drops what quiet copies of `resource` still owe: it closed.
    pub(crate) fn quiet_close(&mut self, resource: [u8; 16]) {
        self.hush.made.retain(|(k, _, _)| k.0 != resource);
        self.hush.moved.retain(|k| k.0 != resource);
    }
}
