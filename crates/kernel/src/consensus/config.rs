//! A copy's config (spec/HEAL.md 2.4, "The config"): Raft's simple
//! changes, entries of type 2 in force once applied; a founding copy's
//! first config entry naming itself; a born copy's empty config.

use alloc::vec::Vec;

use raft::raftpb as pb;
use raft::{Error, Peer, StateType};
use wire::rows::{Change, MemberChange};

use super::{Drive, In, Key, Said};

/// A copy's config as its last applied config entry left it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// The voters, by Raft id, rising.
    pub voters: Vec<u64>,
    /// The learners, by Raft id, rising.
    pub learners: Vec<u64>,
    /// The index of the entry that made it, 0 for none.
    pub at: u64,
}

impl Config {
    /// Every one of `voters` a voter, as slice 1's Raft took the members.
    pub(crate) fn of(voters: &[u64]) -> Config {
        let mut voters = voters.to_vec();
        voters.sort_unstable();
        Config { voters, learners: Vec::new(), at: 0 }
    }

    /// Takes one simple change made at `at`, as etcd's changer does: a
    /// peer is a voter, a learner or neither.
    pub(crate) fn take(&mut self, m: MemberChange, at: u64) {
        self.at = at;
        self.voters.retain(|&p| p != m.peer);
        self.learners.retain(|&p| p != m.peer);
        let list = match m.change {
            Change::Voter => &mut self.voters,
            Change::Learner => &mut self.learners,
            Change::Remove => return,
        };
        list.insert(list.partition_point(|&p| p < m.peer), m.peer);
    }

    /// Whether it names `peer`, a voter or a learner: a copy it names
    /// answers a `VOTE` (`crate::found::votes`).
    #[must_use]
    pub fn names(&self, peer: u64) -> bool {
        crate::found::votes(&self.voters, &self.learners, peer)
    }

    /// Raft's form of it.
    pub(crate) fn conf_state(&self) -> pb::ConfState {
        pb::ConfState { voters: self.voters.clone(), learners: self.learners.clone(), ..Default::default() }
    }
}

/// A member change's Raft form.
pub(crate) fn conf_change(m: MemberChange) -> pb::ConfChange {
    let t = match m.change {
        Change::Voter => pb::ConfChangeAddNode,
        Change::Remove => pb::ConfChangeRemoveNode,
        Change::Learner => pb::ConfChangeAddLearnerNode,
    };
    pb::ConfChange { r#type: Some(t), node_id: Some(m.peer), ..Default::default() }
}

/// The member change a config entry holds; none for any other entry.
///
/// # Panics
/// A config entry that is not one simple change: Node proposes no other.
pub(crate) fn change_of(e: &pb::Entry) -> Option<MemberChange> {
    if e.get_type() != pb::EntryConfChange {
        return None;
    }
    let cc = pb::ConfChange::unmarshal(e.get_data()).expect("kernel: a config entry reads (HEAL 2.4)");
    let code = u8::try_from(cc.get_type().0).ok().and_then(Change::of);
    let change = code.expect("kernel: a config entry is a simple change (HEAL 2.4)");
    Some(MemberChange { change, peer: cc.get_node_id() })
}

/// What a message answers of a leader's append (HEAL 2.4, "Answering
/// now"): the follower's peer id, and the index it matched for an append
/// it took; none for a message of another kind, or of a term other than
/// the copy's `term`, since a restarted leader steps answers to its last
/// life's appends, and they matched another log.
#[inline]
pub(crate) fn answers(m: &pb::Message, term: u64) -> Option<(u64, Option<u64>)> {
    match m.get_type() {
        pb::MsgAppResp if m.get_term() == term && !m.get_reject() => Some((m.get_from(), Some(m.get_index()))),
        pb::MsgAppResp | pb::MsgHeartbeatResp if m.get_term() == term => Some((m.get_from(), None)),
        _ => None,
    }
}

/// A config entry at `index` and `term` holding `m`.
pub(crate) fn entry(index: u64, term: u64, m: MemberChange) -> pb::Entry {
    pb::Entry {
        r#type: Some(pb::EntryConfChange),
        term: Some(term),
        index: Some(index),
        data: Some(pb::Data::from(conf_change(m).marshal())),
    }
}

impl super::Copy {
    /// Whether its config is in flight for quiet's busy fact (spec/HEAL.md
    /// 2.9, `Facts`): a change proposed or logged and not applied, or a
    /// learner in the config, so a leader goes quiet with no learner left
    /// behind.
    pub(super) fn config_busy(&self) -> bool {
        self.changing
            || !self.config.learners.is_empty()
            || self.confs.last().is_some_and(|&(at, _)| at > self.config.at)
    }

    /// A copy whose applied config names this server, `me`, its only
    /// voter stands at once, not an election timeout later: its own vote
    /// is the majority, and the votes are still Raft's (HEAL 2.4, "The
    /// config"). Only a follower that may stand does, so no election
    /// begins again.
    pub(super) fn alone(&mut self, me: u64, durable: u64) {
        let lone = self.lt.is_none() && self.config.voters[..] == [me] && self.stands(durable);
        if lone && self.node.basic_status().soft_state.raft_state == StateType::StateFollower {
            let _ = self.node.campaign();
        }
    }
}

impl Drive {
    /// A copy's config, as its last applied config entry left it.
    pub(crate) fn config(&self, key: Key) -> Option<&Config> {
        self.copies.get(&key).map(|c| &c.config)
    }

    /// A copy whose log is empty, and its config too, starts its log with
    /// one config entry naming this server a voter, Raft's bootstrap
    /// (HEAL 2.4, "The config"): a group's founding copy.
    pub(crate) fn bootstrap(&mut self, key: Key) {
        let me = self.id();
        let Some(c) = self.copies.get_mut(&key) else { return };
        if self.dials.members_vote || c.log.last() > 0 || !c.config.voters.is_empty() || !c.config.learners.is_empty() {
            return;
        }
        c.node.bootstrap(&[Peer { id: me, context: None }]).expect("kernel: an empty log takes a bootstrap");
        self.drain(key);
    }

    /// Proposes `m` on the copy of `key`, which leads: Node hears
    /// `Said::Changed` with its entry's index, or `Said::Unchanged` when
    /// Raft drops it or takes it as an empty entry, as it does while a
    /// change is in flight.
    pub(crate) fn change(&mut self, key: Key, m: MemberChange) {
        self.feed(key, In::Write);
        let Some(c) = self.copies.get_mut(&key) else { return };
        match c.node.propose_conf_change(&conf_change(m)) {
            Ok(()) => c.changing = true,
            Err(Error::ProposalDropped) => self.said.push((key, Said::Unchanged)),
            Err(e) => panic!("kernel: a config change failed: {e:?}"),
        }
        self.drain(key);
    }

    /// Whether a `VOTE` from a peer reaches the copy of `key`: a copy
    /// whose config does not name it answers none (HEAL 2.3, 2.4).
    pub(super) fn votes(&self, key: Key, m: &pb::Message) -> bool {
        let asks = matches!(m.get_type(), pb::MsgVote | pb::MsgPreVote);
        let named = self.copies.get(&key).is_none_or(|c| c.config.names(self.id()));
        !asks || self.dials.members_vote || named
    }
}
