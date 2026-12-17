//! Node's storage type for one copy's Raft log (spec/SHELL.md 2.6, as built
//! at H4b): the port's memory storage, shared by the copy's `RawNode` and
//! Node as etcd shares it, by a reference-counted cell (no atomic, no
//! lock). It never gives a snapshot: slice 1 has none, so its answer is
//! "not yet", and the port waits and sends none.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;

use raft::raftpb as pb;
use raft::{Error, MemoryStorage, Storage};

/// One copy's log, in memory.
#[derive(Clone, Debug)]
pub(crate) struct Log(Rc<RefCell<MemoryStorage>>);

impl Log {
    /// An empty log of a group whose voters are `voters`, by Raft id.
    pub(crate) fn new(voters: &[u64]) -> Log {
        let mut ms = MemoryStorage::new();
        let conf_state = pb::ConfState { voters: voters.to_vec(), ..Default::default() };
        let metadata = pb::SnapshotMetadata { conf_state: Some(conf_state), index: None, term: None };
        ms.apply_snapshot(pb::Snapshot { data: None, metadata: Some(metadata) })
            .expect("kernel: a new log takes its voters");
        Log(Rc::new(RefCell::new(ms)))
    }

    /// The last index held.
    pub(crate) fn last(&self) -> u64 {
        self.0.borrow().last_index().unwrap_or(0)
    }

    /// The entries from `from` to the last, owned.
    pub(crate) fn from(&self, from: u64) -> Vec<pb::Entry> {
        let last = self.last();
        if from > last || from == 0 {
            return Vec::new();
        }
        self.0.borrow().entries(from, last + 1, u64::MAX).unwrap_or_default()
    }

    /// Takes a storage append's entries, a tail they replace cut first.
    pub(crate) fn append(&self, entries: &[pb::Entry]) {
        self.0.borrow_mut().append(entries).expect("kernel: Raft hands its log entries it can hold");
    }

    /// Takes a storage append's hard state.
    pub(crate) fn hard(&self, hs: pb::HardState) {
        self.0.borrow_mut().set_hard_state(Some(hs)).expect("kernel: a hard state is taken");
    }
}

impl Storage for Log {
    fn initial_state(&self) -> Result<(Option<pb::HardState>, pb::ConfState), Error> {
        self.0.borrow().initial_state()
    }
    fn entries(&self, lo: u64, hi: u64, max_size: u64) -> Result<Vec<pb::Entry>, Error> {
        self.0.borrow().entries(lo, hi, max_size)
    }
    fn term(&self, i: u64) -> Result<u64, Error> {
        self.0.borrow().term(i)
    }
    fn last_index(&self) -> Result<u64, Error> {
        self.0.borrow().last_index()
    }
    fn first_index(&self) -> Result<u64, Error> {
        self.0.borrow().first_index()
    }
    fn snapshot(&self) -> Result<pb::Snapshot, Error> {
        Err(Error::SnapshotTemporarilyUnavailable)
    }
}
