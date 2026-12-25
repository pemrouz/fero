//! The drive's servers and voters, by Raft id: each server a row of Node's
//! table of machines, numbered by its place there, and each copy's voters
//! the hosts' peer ids (spec/HEAL.md 2.1).

use wire::num::{ix, len32};

use super::Drive;

impl Drive {
    /// This server's Raft id.
    pub(super) fn id(&self) -> u64 {
        self.peers[ix(self.me)]
    }

    /// A server's number by its Raft id; none for 0 or an id not listed.
    pub(super) fn server(&self, id: u64) -> Option<u32> {
        number(&self.peers, id)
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

    /// Each copy's voters, by Raft id, given once before any copy starts.
    ///
    /// # Panics
    /// When given twice, or when a voter is no server's: the caller's fault.
    pub(crate) fn voters(&mut self, voters: impl Iterator<Item = u64>) {
        assert!(self.voters.is_empty(), "kernel: a drive's voters are given once (HEAL 2.1)");
        self.voters.extend(voters);
        let Drive { peers, voters, hush, me, .. } = self;
        let id = peers[ix(*me)];
        let server = |p: u64| number(peers, p).expect("kernel: a voter's Raft id is a server's (HEAL 2.1)");
        hush.voters(voters.iter().filter(|&&p| p != id).map(|&p| (server(p), p)));
    }

    /// How many servers the drive knows the Raft ids of.
    pub(crate) fn servers(&self) -> u32 {
        len32(&self.peers).expect("kernel: fewer than 2^32 servers, as the table numbers them")
    }

    /// Whether the copies' voters are known, so a copy can start.
    pub(crate) fn has_voters(&self) -> bool {
        !self.voters.is_empty()
    }
}

/// The number of the server whose Raft id is `id` in `peers`; none for 0.
fn number(peers: &[u64], id: u64) -> Option<u32> {
    (0u32..).zip(peers).find(|&(_, &p)| p == id && id != 0).map(|(n, _)| n)
}
