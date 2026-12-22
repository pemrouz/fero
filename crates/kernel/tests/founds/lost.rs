//! A small scripted run of the Raft port (`crates/raft`) with the born
//! check between a leader and a learner's server (spec/HEAL.md 2.3, "The
//! born copy"; 2.5, "How a new copy is born").
//!
//! Server 1 leads a group of one voter and adds server 2 as a learner.
//! Server 2 holds no copy of the group, so it drops every frame for the
//! group but those `found::born` takes, and its first taken frame makes
//! its copy, a port with no config, as Node will make one. Each round the
//! leader ticks once (a heartbeat a tick), and every message goes to its
//! server and is stepped in. The run can lose the leader's first append
//! with entries to server 2: the port stops sending appends to a learner
//! it probes once it has sent it one, and only a heartbeat's answer starts
//! them again, so the copy must be born of a heartbeat.

use alloc::rc::Rc;
use alloc::sync::Arc;
use core::cell::RefCell;

use kernel::found::{born, Frame};
use raft::raftpb as pb;
use raft::raftpb::ConfChangeI;
use raft::{Config, MemoryStorage, Peer, Rand, RawNode, ReadOnlyOption, Storage};

/// A storage the port and the run share: the run writes what each ready
/// gives, and the port reads it back.
#[derive(Clone, Debug, Default)]
struct Shared(Rc<RefCell<MemoryStorage>>);

impl Storage for Shared {
    fn initial_state(&self) -> Result<(Option<pb::HardState>, pb::ConfState), raft::Error> {
        self.0.borrow().initial_state()
    }
    fn entries(&self, lo: u64, hi: u64, max_size: u64) -> Result<Vec<pb::Entry>, raft::Error> {
        self.0.borrow().entries(lo, hi, max_size)
    }
    fn term(&self, i: u64) -> Result<u64, raft::Error> {
        self.0.borrow().term(i)
    }
    fn last_index(&self) -> Result<u64, raft::Error> {
        self.0.borrow().last_index()
    }
    fn first_index(&self) -> Result<u64, raft::Error> {
        self.0.borrow().first_index()
    }
    fn snapshot(&self) -> Result<pb::Snapshot, raft::Error> {
        self.0.borrow().snapshot()
    }
}

/// No jitter: the leader never stands again in so short a run.
#[derive(Debug)]
struct Still;

impl Rand for Still {
    fn intn(&self, _n: i64) -> i64 {
        0
    }
}

/// One server's copy of the group: the port and its storage.
struct Copy {
    node: RawNode<Shared>,
    store: Shared,
}

impl Copy {
    /// A copy of server `id`, a heartbeat every tick.
    fn new(id: u64) -> Copy {
        let store = Shared::default();
        let config = Config {
            id,
            election_tick: 10,
            heartbeat_tick: 1,
            storage: store.clone(),
            applied: 0,
            async_storage_writes: false,
            max_size_per_msg: u64::MAX,
            max_committed_size_per_ready: 0,
            max_uncommitted_entries_size: 0,
            max_inflight_msgs: 256,
            max_inflight_bytes: 0,
            check_quorum: false,
            pre_vote: false,
            read_only_option: ReadOnlyOption::ReadOnlySafe,
            logger: None,
            rand: Arc::new(Still),
            disable_proposal_forwarding: false,
            disable_conf_change_validation: false,
            step_down_on_removal: false,
        };
        Copy { node: RawNode::new(config).expect("a port is made"), store }
    }

    /// Takes every ready: its hard state and entries written, its
    /// committed config changes applied, its messages handed out.
    fn ready(&mut self, out: &mut Vec<pb::Message>) {
        while self.node.has_ready() {
            let rd = self.node.ready();
            {
                let mut st = self.store.0.borrow_mut();
                if let Some(hs) = &rd.hard_state {
                    st.set_hard_state(Some(hs.clone())).expect("a hard state is kept");
                }
                if let Some(snap) = &rd.snapshot {
                    if !raft::is_empty_snap(Some(snap)) {
                        st.apply_snapshot(snap.clone()).expect("a snapshot is kept");
                    }
                }
                st.append(&rd.entries).expect("the entries are kept");
            }
            for e in &rd.committed_entries {
                if e.get_type() == pb::EntryConfChange {
                    let data = e.data.as_ref().expect("a config change has bytes");
                    let cc = pb::ConfChange::unmarshal(data).expect("a config change reads");
                    self.node.apply_conf_change(&cc);
                }
            }
            out.extend(rd.messages.iter().cloned());
            self.node.advance(rd);
        }
    }

    /// The index of the last entry it keeps.
    fn last(&self) -> u64 {
        self.store.last_index().expect("a last index")
    }
}

/// What server 2 reads of a frame, as Node reads its verb and flags.
fn frame(m: &pb::Message) -> Frame {
    match m.get_type() {
        t if t == pb::MsgApp => Frame::Entries,
        t if t == pb::MsgHeartbeat => Frame::Heartbeat,
        t if t == pb::MsgReadIndex => Frame::ReadIndex,
        t if t == pb::MsgSnap => Frame::First,
        _ => Frame::Other,
    }
}

/// What one run gave.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Ran {
    /// The frame that made server 2's copy, and the round it came in.
    pub born: Option<(Frame, u64)>,
    /// Frames server 2 dropped before its copy was born.
    pub dropped: u64,
    /// Whether the leader's first append with entries to server 2 was lost.
    pub lost: bool,
    /// The leader's last index, and server 2's, at the end.
    pub last: (u64, u64),
}

/// Server 1 leads, adds server 2 as a learner, and runs `rounds` rounds;
/// with `lose`, its first append with entries to server 2 is lost.
pub fn run(lose: bool, rounds: u64) -> Ran {
    let mut leader = Copy::new(1);
    leader.node.bootstrap(&[Peer { id: 1, context: None }]).expect("a group of one is made");
    let mut out = Vec::new();
    leader.ready(&mut out);
    leader.node.campaign().expect("the one voter stands");
    leader.ready(&mut out);
    let add = pb::ConfChange { r#type: Some(pb::ConfChangeAddLearnerNode), node_id: Some(2), ..Default::default() };
    leader.node.propose_conf_change(&add as &dyn ConfChangeI).expect("the learner's add is proposed");
    let mut learner: Option<Copy> = None;
    let mut ran = Ran::default();
    for round in 0..rounds {
        leader.ready(&mut out);
        let mut back = Vec::new();
        for m in core::mem::take(&mut out) {
            if m.get_to() != 2 {
                continue;
            }
            if lose && !ran.lost && m.get_type() == pb::MsgApp && !m.entries.is_empty() {
                ran.lost = true;
                continue;
            }
            if learner.is_none() {
                if !born(frame(&m), m.get_term(), true, true) {
                    ran.dropped += 1;
                    continue;
                }
                ran.born = Some((frame(&m), round));
                learner = Some(Copy::new(2));
            }
            let copy = learner.as_mut().expect("the copy is born");
            copy.node.step(m).expect("the copy steps the frame");
            copy.ready(&mut back);
        }
        for m in back {
            leader.node.step(m).expect("the leader steps the answer");
        }
        leader.node.tick();
    }
    leader.ready(&mut out);
    ran.last = (leader.last(), learner.as_ref().map_or(0, Copy::last));
    ran
}
