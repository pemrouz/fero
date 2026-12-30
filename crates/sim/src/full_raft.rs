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
    use crate::full_monitor::Monitor;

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

    /// A step of `server` whose copy of group `g` of resource 7 is seen,
    /// after it, at `applied` and leading in `term` or not, its log
    /// holding `data` at each index.
    fn seen(m: &mut Monitor, server: u32, g: u16, (applied, term, leads): (u64, u64, bool), data: &[u8]) {
        let v = kernel::CopyView { term, leader: None, leads, commit: applied, applied, told: (term, None) };
        let entry = |_: ([u8; 16], u16), _: u64| Some((1, data));
        let _ = m.copies(server, &[(([7; 16], g), v)], &entry, &[], &[], &|_| u64::MAX);
    }

    /// `raft`: copies of a group that apply other entries at one index fail
    /// the seed, at the apply that differs from the first, as read from
    /// Node's view of its copies and its log as written.
    #[test]
    #[should_panic(expected = "monitor: raft: group 0, server 2 applied a different entry at index 1")]
    fn raft_fails_two_copies_that_apply_other_entries_at_one_index() {
        let mut m = Monitor::default();
        seen(&mut m, 0, 0, (1, 1, false), b"a");
        seen(&mut m, 1, 0, (1, 1, false), b"a");
        seen(&mut m, 2, 0, (1, 1, false), b"b");
    }

    /// A copy's view as `one-leader` reads it, forged: its term and role.
    fn view(term: u64, leads: bool) -> kernel::CopyView {
        kernel::CopyView { term, leader: None, leads, commit: 0, applied: 0, told: (term, None) }
    }

    /// An entry row of group 1, forged.
    fn row(chain: u64, index: u64, term: u64, batch: &[u8]) -> kernel::Row {
        let group = wire::tape::Group { resource: [7; 16], group: 1 };
        kernel::Row { chain, group, body: kernel::RowBody::Entry { index, term, batch: batch.to_vec() } }
    }

    /// `one-leader` (spec/SHELL.md 5.1): its bite, on forged views, before
    /// `raft` reads them.
    #[test]
    #[should_panic(expected = "monitor: one-leader: group 1 has two leaders in term 3: servers 0 and 1")]
    fn one_leader_fails_two_copies_that_lead_one_group_in_one_term() {
        let mut m = Monitor::default();
        m.one_leader(0, &[(([7; 16], 1), view(3, true))], &[]);
        m.one_leader(1, &[(([7; 16], 1), view(2, false))], &[]);
        m.one_leader(2, &[(([7; 16], 1), view(4, true))], &[]);
        m.one_leader(1, &[(([7; 16], 1), view(3, true))], &[]);
    }

    #[test]
    #[should_panic(
        expected = "monitor: one-leader: server 2 wrote index 5 of group 1 in term 3 with a batch another row"
    )]
    fn one_leader_fails_two_rows_of_one_index_and_term_with_other_batches() {
        let mut m = Monitor::default();
        m.one_leader(0, &[], &[row(1, 5, 3, b"a"), row(2, 5, 4, b"b")]);
        m.one_leader(1, &[], &[row(1, 5, 3, b"a")]);
        m.one_leader(2, &[], &[row(9, 5, 3, b"c")]);
    }
}
