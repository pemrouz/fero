//! Node's storage type for one copy's Raft log (spec/SHELL.md 2.6): the
//! port's memory storage, shared by the copy's `RawNode` and Node as etcd
//! shares it, by a reference-counted cell (no atomic, no lock). It never
//! gives a snapshot: slice 1 has none, so its answer is "not yet", and the
//! port waits and sends none.

use alloc::collections::VecDeque;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Ref, RefCell};

use raft::raftpb as pb;
use raft::{Error, MemoryStorage, Storage};
use wire::num::{ix64, len64};

/// One copy's log, in memory, and the bytes of each batch it holds whole,
/// from its first index on, with their sum: what the memory cap reads; and
/// a handle to each batch's data, which the judge reads through the door
/// (DESIGN 2.5).
#[derive(Clone, Debug)]
pub(crate) struct Log(Rc<RefCell<MemoryStorage>>, Rc<RefCell<Sizes>>);

/// The bytes of each entry held whole, in index order, and their sum; and
/// beside each, its data's handle: a count on the entry's shared bytes, no
/// byte copied (spec/SHELL.md 2.6).
#[derive(Debug, Default)]
struct Sizes {
    each: VecDeque<u64>,
    data: VecDeque<Option<pb::Data>>,
    sum: u64,
}

impl Sizes {
    fn push(&mut self, e: &pb::Entry) {
        let n = e.data.as_ref().map_or(0, |d| len64(d));
        self.each.push_back(n);
        self.data.push_back(e.data.clone());
        self.sum += n;
    }

    /// Keeps the first `n`.
    fn keep(&mut self, n: u64) {
        while len64_deque(&self.each) > n {
            self.sum -= self.each.pop_back().unwrap_or(0);
            self.data.pop_back();
        }
    }

    /// Lets the first `n` go.
    fn drop_front(&mut self, n: u64) {
        for _ in 0..n {
            self.sum -= self.each.pop_front().unwrap_or(0);
            self.data.pop_front();
        }
    }
}

/// The batches a copy's log holds whole, as the door gives them to the
/// judge ([`crate::input::Held`]): the entry at an index from its first
/// index held whole on. Its floor never rises past the applied index, so
/// every entry sealed and not yet applied is there, but those Node keeps
/// for a lapse (`handoff.rs`), which Raft counts as applied; index 0 is
/// never one (Node places a batch in the step that seals it).
pub(crate) struct View<'a> {
    first: u64,
    sizes: Ref<'a, Sizes>,
}

impl crate::input::Held for View<'_> {
    fn batch(&self, index: u64) -> Option<&[u8]> {
        let k = index.checked_sub(self.first)?;
        self.sizes.data.get(ix64(k))?.as_deref()
    }
}

fn len64_deque(d: &VecDeque<u64>) -> u64 {
    u64::try_from(d.len()).expect("kernel: a length fits 64 bits")
}

/// A memory storage whose stored config is `conf_state`, its floor at
/// `floor`, an index and its term, its hard state `hard`, and above the
/// floor `entries`, in index order.
fn storage(
    conf_state: pb::ConfState,
    floor: (u64, u64),
    hard: Option<pb::HardState>,
    entries: &[&[pb::Entry]],
) -> MemoryStorage {
    let mut ms = MemoryStorage::new();
    let metadata = pb::SnapshotMetadata { conf_state: Some(conf_state), index: Some(floor.0), term: Some(floor.1) };
    ms.apply_snapshot(pb::Snapshot { data: None, metadata: Some(metadata) }).expect("kernel: a floor is taken");
    ms.set_hard_state(hard).expect("kernel: a hard state is taken");
    for e in entries {
        ms.append(e).expect("kernel: a log's entries follow its floor, in order");
    }
    ms
}

impl Log {
    /// An empty log of a group whose voters are `voters`, by Raft id.
    pub(crate) fn new(voters: &[u64]) -> Log {
        let conf_state = pb::ConfState { voters: voters.to_vec(), ..Default::default() };
        Log(Rc::new(RefCell::new(storage(conf_state, (0, 0), None, &[]))), Rc::new(RefCell::new(Sizes::default())))
    }

    /// A log restored from the journal (spec/SHELL.md 2.6): its floor at
    /// `floor`, an index and its term, the hard state `hard`, and the
    /// entries above the floor.
    pub(crate) fn restored(voters: &[u64], floor: (u64, u64), hard: pb::HardState, entries: &[pb::Entry]) -> Log {
        let conf_state = pb::ConfState { voters: voters.to_vec(), ..Default::default() };
        let ms = storage(conf_state, floor, Some(hard), &[entries]);
        let mut sizes = Sizes::default();
        for e in entries {
            sizes.push(e);
        }
        Log(Rc::new(RefCell::new(ms)), Rc::new(RefCell::new(sizes)))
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

    /// The first index held whole; the one before it is the floor, whose
    /// term alone is kept.
    pub(crate) fn first(&self) -> u64 {
        self.0.borrow().first_index().unwrap_or(1)
    }

    /// The bytes of the batches held whole.
    pub(crate) fn bytes(&self) -> u64 {
        self.1.borrow().sum
    }

    /// The bytes of the batch at `index`, held whole; 0 for one not held.
    pub(crate) fn bytes_at(&self, index: u64) -> u64 {
        let first = self.first();
        let s = self.1.borrow();
        index.checked_sub(first).and_then(|k| s.each.get(ix64(k)).copied()).unwrap_or(0)
    }

    /// The floor rises to `floor`: each entry at or below it leaves
    /// memory, the term of the one at the floor kept. A floor at or below
    /// the present one, or past the last index, changes nothing.
    pub(crate) fn raise(&self, floor: u64) {
        let first = self.first();
        if floor >= first && floor <= self.last() {
            self.0.borrow_mut().compact(floor).expect("kernel: a floor inside the log is taken");
            self.1.borrow_mut().drop_front(floor + 1 - first);
        }
    }

    /// A read-back's entries go in below the floor: `first`'s term alone,
    /// as the new floor, then the rest, which reach the present floor or
    /// past it. Entries already held are kept as they are.
    pub(crate) fn below(&self, first: (u64, u64), entries: &[pb::Entry]) {
        let floor = self.first() - 1;
        let held = self.from(floor + 1);
        let (hard, conf_state) = self.0.borrow().initial_state().expect("kernel: a log's state reads");
        let lower: Vec<pb::Entry> =
            entries.iter().filter(|e| e.get_index() > first.0 && e.get_index() <= floor).cloned().collect();
        *self.0.borrow_mut() = storage(conf_state, first, hard, &[&lower, &held]);
        let mut sizes = Sizes::default();
        for e in lower.iter().chain(&held) {
            sizes.push(e);
        }
        *self.1.borrow_mut() = sizes;
    }

    /// The stored config becomes `conf_state`, as a copy's voters given
    /// late make it (HEAL 2.1, "The table's rows"): the floor, its term,
    /// the hard state and the entries held stay as they are.
    pub(crate) fn config(&self, conf_state: pb::ConfState) {
        let floor = self.first() - 1;
        let held = self.from(floor + 1);
        let ms = self.0.borrow();
        let term = ms.term(floor).expect("kernel: a log's floor has a term");
        let (hard, _) = ms.initial_state().expect("kernel: a log's state reads");
        drop(ms);
        *self.0.borrow_mut() = storage(conf_state, (floor, term), hard, &[&held]);
    }

    /// Takes a storage append's entries, a tail they replace cut first.
    pub(crate) fn append(&self, entries: &[pb::Entry]) {
        let Some(at) = entries.first().map(pb::Entry::get_index) else { return };
        let first = self.first();
        self.0.borrow_mut().append(entries).expect("kernel: Raft hands its log entries it can hold");
        let mut s = self.1.borrow_mut();
        s.keep(at.saturating_sub(first));
        for e in entries.iter().filter(|e| e.get_index() >= first) {
            s.push(e);
        }
    }

    /// Takes a storage append's hard state.
    pub(crate) fn hard(&self, hs: pb::HardState) {
        self.0.borrow_mut().set_hard_state(Some(hs)).expect("kernel: a hard state is taken");
    }

    /// The batches held whole, for the judge, through the door.
    pub(crate) fn view(&self) -> View<'_> {
        View { first: self.first(), sizes: self.1.borrow() }
    }

    /// The room of the lists of batch sizes and handles, for CP1's check
    /// through Raft.
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        let s = self.1.borrow();
        crate::tally::cap(&s.each) + crate::tally::cap(&s.data)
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
