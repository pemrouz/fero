//! The full-stack world's `raft` monitor: what Raft itself promises, held on
//! what the copies of a group applied and on who led them.

use crate::num::{ix64, len64};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

/// `raft`, per group: every copy applies the same entry at each index,
/// and a term has one leader at most.
#[derive(Debug, Default)]
pub struct RaftMonitor {
    /// The digest of the entry first applied at each index; position 0 is
    /// index 1.
    applied: Vec<u64>,
    /// The leader of each term.
    leaders: BTreeMap<u64, u64>,
}

impl RaftMonitor {
    /// A copy applies an entry.
    pub fn applies(&mut self, group: u32, server: u32, index: u64, digest: u64) {
        let seen = len64(&self.applied);
        if index == seen + 1 {
            self.applied.push(digest);
            return;
        }
        assert!(
            index >= 1 && index <= seen,
            "monitor: raft: group {group}, server {server} applied index {index} but only {seen} are known"
        );
        let first = self.applied[ix64(index - 1)];
        assert!(
            first == digest,
            "monitor: raft: group {group}, server {server} applied a different entry at index {index}"
        );
    }

    /// A copy leads in a term.
    pub fn leads(&mut self, group: u32, term: u64, id: u64) {
        let first = *self.leaders.entry(term).or_insert(id);
        assert!(first == id, "monitor: raft: group {group} has two leaders in term {term}: {first} and {id}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `raft`: a copy that applies an index past the next any copy applied
    /// fails the seed. The world feeds a copy's applies in order, so the
    /// model's check is read on its own.
    #[test]
    #[should_panic(expected = "monitor: raft: group 0, server 0 applied index 2 but only 0 are known")]
    fn raft_fails_an_apply_past_the_next_index() {
        RaftMonitor::default().applies(0, 0, 2, 1);
    }

    /// `raft`: two copies leading one group in one term fail the seed. In
    /// the world `one-leader` names them first, from the same views, so
    /// the model's check is read on its own.
    #[test]
    #[should_panic(expected = "monitor: raft: group 1 has two leaders in term 3: 1 and 2")]
    fn raft_fails_two_leaders_in_one_term() {
        let mut r = RaftMonitor::default();
        r.leads(1, 3, 1);
        r.leads(1, 3, 2);
    }
}
