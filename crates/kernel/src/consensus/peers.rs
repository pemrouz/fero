//! The drive's servers and voters, by Raft id: each server a row of Node's
//! table of machines, numbered by its place there, and each copy's voters
//! the hosts' peer ids, none until each is known (spec/HEAL.md 2.1); and
//! whether a copy may stand.

use alloc::vec::Vec;

use raft::raftpb as pb;
use rule::rule;
use wire::num::{ix, len32};

use super::{Copy, Drive};

/// Whether a copy may stand. A home copy on a server not founding may
/// not until its log holds a batch, flushed, so the founder leads first
/// and its first entry is the log's first batch: it follows and votes by
/// Raft's log rule, but takes `tick_quiesced` and no `TIMEOUT-NOW`
/// (spec/HEAL.md 2.3, "The first entry").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Gate {
    Open,
    /// Its log holds no batch.
    Shut,
    /// Its log holds a batch: it may stand once the durable mark reaches
    /// this chain number, its append's last row.
    At(u64),
}

impl Copy {
    /// Whether it may stand, at durable mark `durable`.
    pub(super) fn stands(&self, durable: u64) -> bool {
        match self.gate {
            Gate::At(chain) => chain <= durable,
            gate => gate == Gate::Open,
        }
    }

    /// At its tick: a copy that heard nothing of its leader for the longest
    /// election timeout knows of none. One that may stand asked for votes by
    /// then; a learner, and one with a shut gate, never does, and its leader
    /// may have closed the group for good (spec/DROP.md 2).
    pub(super) fn leaderless(&mut self) {
        if self.lt.is_none() && self.known.1.is_some() && self.ticks - self.led >= 2 * super::ELECTION_TICK {
            let _ = self.node.forget_leader();
        }
    }
}

impl Drive {
    /// This server's Raft id.
    pub(super) fn id(&self) -> u64 {
        self.peers[ix(self.me)]
    }

    /// A server's number by its Raft id; none for 0 or an id not listed.
    pub(super) fn server(&self, id: u64) -> Option<u32> {
        number(&self.numbers, &self.peers, id)
    }

    /// Server `n`'s Raft id, `n` the next number or one known already.
    ///
    /// # Panics
    /// For a number past the next, or a Raft id of 0: the caller's fault.
    pub(crate) fn peer(&mut self, n: u32, id: u64) {
        assert!(id != 0, "kernel: a peer id of 0 is the caller's fault (2.6)");
        if ix(n) == self.peers.len() {
            self.peers.push(id);
        }
        assert_eq!(self.peers.get(ix(n)), Some(&id), "kernel: server numbers are given in order, once (HEAL 2.1)");
    }

    /// Each copy's voters, by Raft id, given once. A copy that started
    /// before has none, so it follows and votes but never stands; it takes
    /// them now, one at a time, as Raft takes a change of one voter, and
    /// its log's stored config takes them (HEAL 2.1, "The table's rows").
    ///
    /// # Panics
    /// When given twice, or when a voter is no server's: the caller's fault.
    pub(crate) fn voters(&mut self, voters: impl Iterator<Item = u64>) {
        assert!(self.voters.is_empty(), "kernel: a drive's voters are given once (HEAL 2.1)");
        self.voters.extend(voters);
        let Drive { peers, numbers, voters, hush, me, copies, stirred, dials, .. } = self;
        let id = peers[ix(*me)];
        let server = |p: u64| number(numbers, peers, p).expect("kernel: a voter's Raft id is a server's (HEAL 2.1)");
        hush.voters(voters.iter().filter(|&&p| p != id).map(|&p| (server(p), p)));
        // Each copy's progress moves, which its floor reads: it is stirred.
        for (&key, c) in copies.iter_mut() {
            if dials.members_vote {
                take_voters(c, voters);
            }
            hush.give(&mut c.quiet);
            c.stir(key, stirred);
        }
    }

    /// Whether a vote is asked by a peer id that is none of the voters, once
    /// they are known: it is dropped unread. A wiped dir back under a
    /// host's name, a voter in its own copies' eyes alone, so never leads
    /// (`raft-config.15`; HEAL 2.1). Off, Raft's log rule alone decides.
    pub(super) fn unasked(&self, m: &pb::Message) -> bool {
        let asks = matches!(m.get_type(), pb::MsgVote | pb::MsgPreVote) && !self.voters.is_empty();
        rule!("raft-config.15", asks && !self.voters.contains(&m.get_from()), off = false)
    }

    /// How many servers the drive knows the Raft ids of.
    pub(crate) fn servers(&self) -> u32 {
        len32(&self.peers).expect("kernel: fewer than 2^32 servers, as the table numbers them")
    }

    /// Whether the copies' voters are known.
    pub(crate) fn has_voters(&self) -> bool {
        !self.voters.is_empty()
    }

    /// The voters a copy's log holds in its stored config, by Raft id: what
    /// a snapshot made from its storage would name.
    pub(crate) fn stored_voters(&self, key: super::Key) -> Option<Vec<u64>> {
        use raft::Storage;
        self.copies.get(&key).and_then(|c| c.log.initial_state().ok()).map(|(_, cs)| cs.voters)
    }
}

/// A copy that has none takes `voters`, one at a time, as Raft takes a
/// change of one voter, and its log's stored config takes them too, so
/// what is made from its storage names them.
fn take_voters(c: &mut Copy, voters: &[u64]) {
    let mut conf_state = pb::ConfState::default();
    for &v in voters {
        let add = pb::ConfChange { r#type: Some(pb::ConfChangeAddNode), node_id: Some(v), ..Default::default() };
        conf_state = c.node.apply_conf_change(&add);
    }
    c.log.config(conf_state);
    c.config = super::Config::of(voters);
}

/// The number of the server whose Raft id is `id`, by the table's map,
/// if it is one of `peers`, the rows the drive holds.
pub(super) fn number(numbers: &crate::members::Numbers, peers: &[u64], id: u64) -> Option<u32> {
    numbers.get(id).filter(|&n| ix(n) < peers.len())
}
