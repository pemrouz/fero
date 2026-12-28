//! The drive's servers and voters, by Raft id: each server a row of Node's
//! table of machines, numbered by its place there, and each copy's voters
//! the hosts' peer ids, none until each is known (spec/HEAL.md 2.1).

use alloc::vec::Vec;

use raft::raftpb as pb;
use rule::rule;
use wire::num::{ix, len32};

use super::Drive;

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
        let Drive { peers, numbers, voters, hush, me, copies, stirred, gated, .. } = self;
        let id = peers[ix(*me)];
        let server = |p: u64| number(numbers, peers, p).expect("kernel: a voter's Raft id is a server's (HEAL 2.1)");
        hush.voters(voters.iter().filter(|&&p| p != id).map(|&p| (server(p), p)));
        // Each copy's progress moves, which its floor reads: it is stirred.
        // A gated copy takes them when its gate opens.
        for (&key, c) in copies.iter_mut().filter(|(k, _)| !gated.contains(k)) {
            take_voters(c, voters);
            hush.give(&mut c.quiet);
            c.stir(key, stirred);
        }
    }

    /// The gate of copy `key` opens: its log holds a batch, so it takes the
    /// voters once they are known (HEAL 2.3, "The first entry").
    pub(crate) fn ungate(&mut self, key: super::Key) {
        let Some(i) = self.gated.iter().position(|k| *k == key) else { return };
        self.gated.swap_remove(i);
        if self.voters.is_empty() {
            return;
        }
        let Drive { voters, hush, copies, stirred, .. } = self;
        if let Some(c) = copies.get_mut(&key) {
            take_voters(c, voters);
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
fn take_voters(c: &mut super::Copy, voters: &[u64]) {
    let mut conf_state = pb::ConfState::default();
    for &v in voters {
        let add = pb::ConfChange { r#type: Some(pb::ConfChangeAddNode), node_id: Some(v), ..Default::default() };
        conf_state = c.node.apply_conf_change(&add);
    }
    c.log.config(conf_state);
}

/// The number of the server whose Raft id is `id`, by the table's map,
/// if it is one of `peers`, the rows the drive holds.
pub(super) fn number(numbers: &crate::members::Numbers, peers: &[u64], id: u64) -> Option<u32> {
    numbers.get(id).filter(|&n| ix(n) < peers.len())
}
