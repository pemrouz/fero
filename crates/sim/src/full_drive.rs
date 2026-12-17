//! The Raft drive of the full-stack world (server/DESIGN.md 2.1, as built
//! at S4a): one `raft::RawNode` for each group of each resource a server
//! opened in its life, and the facts each hands Node (SHAPES 10.4's kind
//! 18, `kernel::Fact`), in Node's own order.
//!
//! It is copied from the leader-path world's drive (`lead.rs`), not shared
//! with it: that drive hands each fact to a path and checks it at once
//! against the plain model, with a seeded apply lag, all pinned by the
//! model's gates; Node needs facts with journal chain numbers, Raft's word
//! of who leads (fact 8), and facts at a copy's start. Raft moves into Node
//! in 1b, and this file goes then.
//!
//! The drive names the facts in its own types ([`RaftFact`]); the world
//! turns each into Node's input. Each ready gives, in this order: `Lost`;
//! `Gained`, with the tail past the applied index; fact 8, when the leader
//! or the term moved; the hard state saved; the entries: a `Cut` when the
//! first is at or below the disk's last, each batch put in the journal, the
//! entries saved, and `Appended` once Node's own batch shows; the messages;
//! `Committed`, when the commit index moved; each committed entry as
//! `Apply`, at once and in order; then `advance`.

use crate::full_journal::Journal;
use crate::rng::mix;
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::sync::atomic::{AtomicU64, Ordering};
use raft::raftpb as pb;
use raft::{is_empty_hard_state, is_empty_snap, Error, MemoryStorage, Rand, RawNode, ReadOnlyOption};
use raft::{StateType, Storage};

/// The leader-path world's settings (`lead.rs`): an election after 10 to 19
/// ticks, a heartbeat each tick.
const ELECTION_TICK: i64 = 10;
const HEARTBEAT_TICK: i64 = 1;
const MAX_SIZE_PER_MSG: u64 = 1 << 20;
const MAX_INFLIGHT_MSGS: i64 = 256;

/// What a copy has persisted: its hard state and its log. The world keeps
/// it across crashes, one for each server, resource and group.
#[derive(Clone, Debug)]
pub struct Disk(Rc<RefCell<MemoryStorage>>);

impl Disk {
    /// A new disk of a group whose voters are servers `0..voters`, by
    /// their Raft ids, each its server's number plus 1.
    #[must_use]
    pub fn new(voters: u32) -> Disk {
        let mut ms = MemoryStorage::new();
        let ids: Vec<u64> = (1..=u64::from(voters)).collect();
        let conf_state = pb::ConfState { voters: ids, ..Default::default() };
        let metadata = pb::SnapshotMetadata { conf_state: Some(conf_state), index: None, term: None };
        ms.apply_snapshot(pb::Snapshot { data: None, metadata: Some(metadata) }).expect("the first snapshot applies");
        Disk(Rc::new(RefCell::new(ms)))
    }

    /// The last index saved.
    #[must_use]
    pub fn last(&self) -> u64 {
        self.0.borrow().last_index().expect("the disk reads")
    }

    /// The hard state saved: its term and its commit index.
    #[must_use]
    pub fn hard(&self) -> (u64, u64) {
        let (hs, _) = self.0.borrow().initial_state().expect("the disk reads");
        hs.map_or((0, 0), |h| (h.get_term(), h.get_commit()))
    }

    /// The entries from `from` to the last.
    #[must_use]
    pub fn entries_from(&self, from: u64) -> Vec<TailEntry> {
        let last = self.last();
        if from > last {
            return Vec::new();
        }
        let es = self.0.borrow().entries(from, last + 1, u64::MAX).expect("the disk reads");
        es.iter().map(tail_entry).collect()
    }

    /// The entry at `index`, if the disk holds it.
    #[must_use]
    pub fn entry(&self, index: u64) -> Option<TailEntry> {
        if index == 0 || index > self.last() {
            return None;
        }
        let es = self.0.borrow().entries(index, index + 1, u64::MAX).ok()?;
        es.first().map(tail_entry)
    }
}

impl Storage for Disk {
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
        self.0.borrow().snapshot()
    }
}

/// One entry of a log, owned: its index, its term and its bytes, empty for
/// Raft's own entry at a new term.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TailEntry {
    pub index: u64,
    pub term: u64,
    pub data: Vec<u8>,
}

fn tail_entry(e: &pb::Entry) -> TailEntry {
    TailEntry { index: e.get_index(), term: e.get_term(), data: e.data.clone().unwrap_or_default() }
}

/// A fact a copy hands Node, in the drive's own types (`kernel::Fact`'s
/// twin).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RaftFact {
    Appended {
        index: u64,
        term: u64,
    },
    Committed {
        index: u64,
    },
    Apply {
        entry: TailEntry,
        first: u64,
    },
    Gained {
        term: u64,
        tail: Vec<TailEntry>,
        first: u64,
    },
    Lost,
    Dropped {
        target: Option<u32>,
        tail: Vec<TailEntry>,
        first: u64,
    },
    Cut {
        from: u64,
    },
    /// Fact 8: the leader Raft knows, by its server number, and the term.
    Leader {
        term: u64,
        leader: Option<u32>,
    },
    /// Fact 9: a read index Raft gave, and the fresh point it answers
    /// (server/DESIGN.md 2.13, as built at S5c).
    Read {
        index: u64,
        point: u64,
    },
}

/// The election jitter of one copy: its own seeded stream.
#[derive(Debug)]
struct Jitter(AtomicU64);

impl Rand for Jitter {
    fn intn(&self, n: i64) -> i64 {
        let x = self.0.load(Ordering::Relaxed).wrapping_add(0x9e37_79b9_7f4a_7c15);
        self.0.store(x, Ordering::Relaxed);
        let n = u64::try_from(n).expect("intn needs n > 0");
        i64::try_from(mix(x) % n).expect("smaller than n")
    }
}

/// Where a drain puts what it made: the facts for Node, in order, and the
/// Raft messages to send, each with the server it goes to.
#[derive(Debug, Default)]
pub struct Made {
    pub facts: Vec<RaftFact>,
    pub sends: Vec<(u32, pb::Message)>,
    /// Read states dropped as another life's (S5c's review): a leader's
    /// answer to a read index asked before this server's crash.
    pub stale: u64,
}

/// One copy of one group on one server, in one life.
pub struct Copy {
    server: u32,
    /// The server's life, which each read index's context carries.
    life: u32,
    resource: [u8; 16],
    group: u16,
    node: RawNode<Disk>,
    disk: Disk,
    /// The term this copy leads in, as Node was told; none while it does
    /// not lead.
    lt: Option<u64>,
    /// The term and the leader fact 8 last gave.
    known: (u64, Option<u32>),
    /// The commit index `Committed` last gave.
    commit: u64,
    /// The index of the last entry given as `Apply`.
    applied: u64,
    /// The batch Node proposed that has not shown in the log yet.
    proposed: Option<Vec<u8>>,
}

impl core::fmt::Debug for Copy {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Copy")
            .field("server", &self.server)
            .field("group", &self.group)
            .field("lt", &self.lt)
            .field("applied", &self.applied)
            .finish_non_exhaustive()
    }
}

impl Copy {
    /// A copy starts, right after its server's Node opened the resource:
    /// a new `RawNode` on the disk, with `applied` 0, so it replays from
    /// index 1. Node is told the disk's term with no leader, since a new
    /// `RawNode` knows none, then the disk's commit index (fact 8, then
    /// `Committed`); then what the first readies give. The replay's
    /// `Apply`s name their rows in the server's journal, which a start
    /// reads and never writes: a new `RawNode`'s first ready holds only
    /// committed entries, saved before.
    ///
    /// # Panics
    /// If the start saved an entry.
    pub fn start(
        (server, life): (u32, u32),
        (resource, group): ([u8; 16], u16),
        disk: &Disk,
        jitter: u64,
        journal: &mut Journal,
        made: &mut Made,
    ) -> Copy {
        let config = raft::Config {
            id: u64::from(server) + 1,
            election_tick: ELECTION_TICK,
            heartbeat_tick: HEARTBEAT_TICK,
            storage: disk.clone(),
            applied: 0,
            async_storage_writes: false,
            max_size_per_msg: MAX_SIZE_PER_MSG,
            max_committed_size_per_ready: 0,
            max_uncommitted_entries_size: 0,
            max_inflight_msgs: MAX_INFLIGHT_MSGS,
            max_inflight_bytes: 0,
            check_quorum: true,
            pre_vote: true,
            read_only_option: ReadOnlyOption::ReadOnlySafe,
            logger: None,
            rand: Arc::new(Jitter(AtomicU64::new(jitter))),
            // Off, or a write a follower forwards would be appended without
            // the judge seeing it.
            disable_proposal_forwarding: true,
            disable_conf_change_validation: false,
            step_down_on_removal: false,
        };
        let node = RawNode::new(config).expect("the config is valid");
        let (term, commit) = disk.hard();
        made.facts.push(RaftFact::Leader { term, leader: None });
        made.facts.push(RaftFact::Committed { index: commit });
        let mut c = Copy {
            server,
            life,
            resource,
            group,
            node,
            disk: disk.clone(),
            lt: None,
            known: (term, None),
            commit,
            applied: 0,
            proposed: None,
        };
        let rows = journal.len();
        c.drain_into(made, journal);
        assert!(journal.len() == rows, "a copy's start saved an entry");
        c
    }

    /// The group's resource id and number.
    #[must_use]
    pub fn group(&self) -> ([u8; 16], u16) {
        (self.resource, self.group)
    }

    /// True while this copy leads, as Node was told.
    #[must_use]
    pub fn leads(&self) -> bool {
        self.lt.is_some()
    }

    /// The index of the last entry given as `Apply`.
    #[must_use]
    pub fn applied(&self) -> u64 {
        self.applied
    }

    /// What this copy's Raft knows now: its hard state's term and its soft
    /// state's leader, by server number (the `leader` monitor's).
    #[must_use]
    pub fn raft_word(&self) -> (u64, Option<u32>) {
        let st = self.node.basic_status();
        let lead = st.soft_state.lead;
        (st.hard_state.get_term(), (lead != 0).then(|| u32::try_from(lead - 1).expect("a server")))
    }

    /// The copy's state in words, for a seed that does not settle.
    #[must_use]
    pub fn describe(&self) -> alloc::string::String {
        let st = self.node.basic_status();
        alloc::format!(
            "group {} leads {:?} raft {:?} lead {} term {} commit {} applied {} last {} proposed {}",
            self.group,
            self.lt,
            st.soft_state.raft_state,
            st.soft_state.lead,
            st.hard_state.get_term(),
            st.hard_state.get_commit(),
            self.applied,
            self.disk.last(),
            self.proposed.is_some()
        )
    }

    /// One tick of the copy's clock.
    pub fn tick(&mut self, journal: &mut Journal, made: &mut Made) {
        self.node.tick();
        self.drain_into(made, journal);
    }

    /// A Raft message from another copy. A step may refuse one; etcd's
    /// loop drops it.
    pub fn step(&mut self, m: pb::Message, journal: &mut Journal, made: &mut Made) {
        let _ = self.node.step(m);
        self.drain_into(made, journal);
    }

    /// A read index for fresh point `point`: Raft's `ReadIndex`, with the
    /// server's life and the point, 8 bytes each, low byte first, as its
    /// context. Its read state comes in a later ready, or none when Raft
    /// drops it. Points are numbered from 1 in each life and the network
    /// carries a leader's answer across a crash, so the life is what tells
    /// this life's answer from the last one's: Raft takes any answer its
    /// copy is sent, and its context must be unique.
    pub fn read_index(&mut self, point: u64, journal: &mut Journal, made: &mut Made) {
        let mut ctx = Vec::with_capacity(16);
        ctx.extend_from_slice(&u64::from(self.life).to_le_bytes());
        ctx.extend_from_slice(&point.to_le_bytes());
        self.node.read_index(Some(ctx));
        self.drain_into(made, journal);
    }

    /// A batch Node sealed. Raft takes it, and it shows in the log in the
    /// drain, or drops it: `Dropped`, with Raft's transfer target and the
    /// tail past the applied index.
    pub fn propose(&mut self, batch: Vec<u8>, journal: &mut Journal, made: &mut Made) {
        self.proposed = Some(batch.clone());
        match self.node.propose(Some(batch)) {
            Ok(()) => {}
            Err(Error::ProposalDropped) => {
                self.proposed = None;
                let t = self.node.basic_status().lead_transferee;
                let target = (t != 0).then(|| u32::try_from(t - 1).expect("a server"));
                let (tail, first) = self.tail(journal);
                made.facts.push(RaftFact::Dropped { target, tail, first });
            }
            Err(e) => panic!("a proposal failed: {e:?}"),
        }
        self.drain_into(made, journal);
    }

    /// The log past the applied index, its batches put in the journal
    /// again side by side, and the first one's chain number (0 when it
    /// holds none).
    fn tail(&self, journal: &mut Journal) -> (Vec<TailEntry>, u64) {
        let tail = self.disk.entries_from(self.applied + 1);
        let mut first = 0;
        for e in tail.iter().filter(|e| !e.data.is_empty()) {
            let chain = journal.put(self.resource, self.group, (e.index, e.term), &e.data);
            if first == 0 {
                first = chain;
            }
        }
        (tail, first)
    }

    /// Every ready, in Node's order. Each batch saved goes in the server's
    /// journal first, and each fact names its batches' rows there.
    fn drain_into(&mut self, made: &mut Made, journal: &mut Journal) {
        while self.node.has_ready() {
            let mut rd = self.node.ready();
            let st = self.node.basic_status();
            let term = st.hard_state.get_term();
            let leads = st.soft_state.raft_state == StateType::StateLeader;
            if self.lt.is_some() && (!leads || self.lt != Some(term)) {
                self.lt = None;
                self.proposed = None;
                made.facts.push(RaftFact::Lost);
            }
            if leads && self.lt.is_none() {
                let (tail, first) = self.tail(journal);
                made.facts.push(RaftFact::Gained { term, tail, first });
                self.lt = Some(term);
            }
            let lead = st.soft_state.lead;
            let leader = (lead != 0).then(|| u32::try_from(lead - 1).expect("a server"));
            if (term, leader) != self.known {
                self.known = (term, leader);
                made.facts.push(RaftFact::Leader { term, leader });
            }
            if !is_empty_hard_state(rd.hard_state.as_ref()) {
                let hs = rd.hard_state.clone().unwrap_or_default();
                self.disk.0.borrow_mut().set_hard_state(Some(hs)).expect("the hard state is saved");
            }
            assert!(is_empty_snap(rd.snapshot.as_ref()), "this world takes no snapshot");
            if !rd.entries.is_empty() {
                let first = rd.entries[0].get_index();
                if first <= self.disk.last() {
                    made.facts.push(RaftFact::Cut { from: first });
                }
                for e in &rd.entries {
                    if let Some(d) = e.data.as_deref().filter(|d| !d.is_empty()) {
                        let _ = journal.put(self.resource, self.group, (e.get_index(), e.get_term()), d);
                    }
                }
                self.disk.0.borrow_mut().append(&rd.entries).expect("the entries are saved");
                if let Some(b) = self.proposed.as_ref() {
                    if let Some(e) = rd.entries.iter().find(|e| e.data.as_deref() == Some(b.as_slice())) {
                        made.facts.push(RaftFact::Appended { index: e.get_index(), term: e.get_term() });
                        self.proposed = None;
                    }
                }
            }
            for m in core::mem::take(&mut rd.messages) {
                let to = m.get_to();
                let to = u32::try_from(to.checked_sub(1).expect("a message to a server")).expect("a server number");
                made.sends.push((to, m));
            }
            let commit = st.hard_state.get_commit();
            if commit > self.commit {
                self.commit = commit;
                made.facts.push(RaftFact::Committed { index: commit });
            }
            for e in &rd.committed_entries {
                assert!(e.get_type() == pb::EntryNormal, "this world proposes no membership change");
                let entry = tail_entry(e);
                assert_eq!(entry.index, self.applied + 1, "committed entries come in order");
                let first =
                    if entry.data.is_empty() { 0 } else { journal.chain_of(self.resource, self.group, entry.index) };
                self.applied = entry.index;
                made.facts.push(RaftFact::Apply { entry, first });
            }
            // Read states after the entries applied, so one already applied
            // is reached at once (S5c, pick 4); one of another life is
            // dropped (S5c's review).
            for rs in &rd.read_states {
                let ctx: [u8; 16] =
                    rs.request_ctx.as_slice().try_into().expect("a read index's context is a life and a point");
                let (life, point) = ctx.split_at(8);
                let word = |b: &[u8]| u64::from_le_bytes(b.try_into().expect("8 bytes"));
                if word(life) != u64::from(self.life) {
                    made.stale += 1;
                    continue;
                }
                made.facts.push(RaftFact::Read { index: rs.index, point: word(point) });
            }
            self.node.advance(rd);
        }
    }
}

/// The jitter seed of one copy in one life.
#[must_use]
pub fn jitter_seed(life_seed: u64, resource: &[u8; 16], group: u16) -> u64 {
    let mut x = life_seed;
    for half in resource.chunks(8) {
        let mut b = [0u8; 8];
        b.copy_from_slice(half);
        x = mix(x ^ u64::from_le_bytes(b));
    }
    mix(x ^ u64::from(group))
}

/// A Raft message's digest for the trace: its group, then its fields in
/// the order of `raft.proto`.
#[must_use]
pub fn digest_raft(resource: &[u8; 16], group: u16, m: &pb::Message) -> u64 {
    let mut t = crate::trace::Trace::new();
    t.bytes(resource);
    t.varint(u64::from(group));
    t.varint(u64::from(m.get_type().0.unsigned_abs()));
    for n in [m.get_to(), m.get_from(), m.get_term(), m.get_log_term(), m.get_index()] {
        t.varint(n);
    }
    t.varint(crate::num::len64(&m.entries));
    for e in &m.entries {
        t.varint(e.get_term());
        t.varint(e.get_index());
        t.bytes(e.data.as_deref().unwrap_or(&[]));
    }
    t.varint(m.get_commit());
    t.u8(u8::from(m.get_reject()));
    t.varint(m.get_reject_hint());
    t.value()
}

/// The disks of one seed, by resource, group and server: kept across
/// crashes, made at a copy's first start.
#[derive(Debug, Default)]
pub struct Disks {
    disks: BTreeMap<([u8; 16], u16, u32), Disk>,
}

impl Disks {
    /// Forgets every disk, for a new seed.
    pub fn clear(&mut self) {
        self.disks.clear();
    }

    /// The disk of a server's copy of a group, made if new, in a cluster of
    /// `servers` voters.
    pub fn of(&mut self, servers: u32, server: u32, resource: [u8; 16], group: u16) -> Disk {
        self.disks.entry((resource, group, server)).or_insert_with(|| Disk::new(servers)).clone()
    }

    /// The disk of a server's copy of a group, if one was made.
    #[must_use]
    pub fn get(&self, server: u32, resource: [u8; 16], group: u16) -> Option<&Disk> {
        self.disks.get(&(resource, group, server))
    }
}
