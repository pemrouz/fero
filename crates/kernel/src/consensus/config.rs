//! A copy's config (spec/HEAL.md 2.4, "The config"): Raft's simple
//! changes, entries of type 2, and growth's joint change and Raft's leave
//! of it, type 3, each in force once applied; a founding copy's first
//! config entry naming itself; a born copy's empty config.

use alloc::vec::Vec;

use raft::raftpb as pb;
use raft::{Error, Peer, StateType};
use wire::rows::{Change, Conf, MemberChange};

use super::{Drive, In, Key, Row, RowBody, Said};

/// A copy's config as its last applied config entry left it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// The voters, by Raft id, rising.
    pub voters: Vec<u64>,
    /// The learners, by Raft id, rising.
    pub learners: Vec<u64>,
    /// The voters a joint config leaves, by Raft id, rising: growth's joint
    /// change applied, Raft's leave of it not yet; none at any other time.
    pub outgoing: Vec<u64>,
    /// The index of the entry that made it, 0 for none.
    pub at: u64,
}

impl Config {
    /// Every one of `voters` a voter, as slice 1's Raft took the members.
    pub(crate) fn of(voters: &[u64]) -> Config {
        let mut voters = voters.to_vec();
        voters.sort_unstable();
        Config { voters, ..Config::default() }
    }

    /// Takes one config change made at `at`, as etcd's changer does: a
    /// simple change makes a peer a voter, a learner or neither; growth's
    /// joint change makes two learners voters, keeping the voters it
    /// leaves until Raft's leave.
    pub(crate) fn take(&mut self, c: Conf, at: u64) {
        self.at = at;
        match c {
            Conf::Simple(m) => self.put(m),
            Conf::Enter(two) => {
                self.outgoing.clone_from(&self.voters);
                for peer in two {
                    self.put(MemberChange { change: Change::Voter, peer });
                }
            }
            Conf::Leave => self.outgoing.clear(),
        }
    }

    /// Whether it is joint: growth's joint change applied, Raft's leave of
    /// it not yet.
    #[must_use]
    pub fn joint(&self) -> bool {
        !self.outgoing.is_empty()
    }

    /// One simple change: the peer a voter, a learner or neither.
    fn put(&mut self, m: MemberChange) {
        self.voters.retain(|&p| p != m.peer);
        self.learners.retain(|&p| p != m.peer);
        let list = match m.change {
            Change::Voter => &mut self.voters,
            Change::Learner => &mut self.learners,
            Change::Remove => return,
        };
        list.insert(list.partition_point(|&p| p < m.peer), m.peer);
    }

    /// Whether it names `peer`, a voter or a learner, or a voter a joint
    /// config leaves: a copy it names answers a `VOTE`
    /// (`crate::found::votes`).
    #[must_use]
    pub fn names(&self, peer: u64) -> bool {
        crate::found::votes(&self.voters, &self.learners, peer) || self.outgoing.contains(&peer)
    }

    /// Raft's form of it: a joint one Raft leaves by itself.
    pub(crate) fn conf_state(&self) -> pb::ConfState {
        pb::ConfState {
            voters: self.voters.clone(),
            learners: self.learners.clone(),
            voters_outgoing: self.outgoing.clone(),
            auto_leave: self.joint().then_some(true),
            ..Default::default()
        }
    }
}

/// Whether two of Raft's configs are one, a set for a set: the kernel's
/// own, of [`Config::conf_state`], is Raft's after each config entry
/// applies (spec/HEAL.md 2.4), the leave to come with it while joint.
pub(crate) fn same(a: &pb::ConfState, b: &pb::ConfState) -> bool {
    let set = |x: &[u64], y: &[u64]| x.len() == y.len() && x.iter().all(|p| y.contains(p));
    set(&a.voters, &b.voters)
        && set(&a.learners, &b.learners)
        && set(&a.voters_outgoing, &b.voters_outgoing)
        && set(&a.learners_next, &b.learners_next)
        && a.auto_leave.unwrap_or(false) == b.auto_leave.unwrap_or(false)
}

/// A member change's Raft form: etcd's simple change.
pub(crate) fn conf_change(m: MemberChange) -> pb::ConfChange {
    let t = match m.change {
        Change::Voter => pb::ConfChangeAddNode,
        Change::Remove => pb::ConfChangeRemoveNode,
        Change::Learner => pb::ConfChangeAddLearnerNode,
    };
    pb::ConfChange { r#type: Some(t), node_id: Some(m.peer), ..Default::default() }
}

/// A change's Raft form, etcd's second (spec/HEAL.md 2.4): a joint
/// change's two voters added, left by Raft itself; the leave, with no
/// change; and a simple change as Raft applies one. A simple change is
/// proposed in its own form ([`conf_change`]).
pub(crate) fn joint_change(c: Conf) -> pb::ConfChangeV2 {
    let add = |peer| pb::ConfChangeSingle { r#type: Some(pb::ConfChangeAddNode), node_id: Some(peer) };
    match c {
        Conf::Simple(m) => pb::ConfChangeI::as_v2(&conf_change(m)),
        Conf::Enter([p, q]) => pb::ConfChangeV2 { changes: alloc::vec![add(p), add(q)], ..Default::default() },
        Conf::Leave => pb::ConfChangeV2::default(),
    }
}

/// The change a config entry holds; none for any other entry.
///
/// # Panics
/// A config entry that is neither one simple change, nor growth's joint
/// change, nor Raft's leave of it: Node proposes no other.
pub(crate) fn change_of(e: &pb::Entry) -> Option<Conf> {
    match e.get_type() {
        pb::EntryConfChange => {
            let cc = pb::ConfChange::unmarshal(e.get_data()).expect("kernel: a config entry reads (HEAL 2.4)");
            let code = u8::try_from(cc.get_type().0).ok().and_then(Change::of);
            let change = code.expect("kernel: a config entry is a simple change (HEAL 2.4)");
            Some(Conf::Simple(MemberChange { change, peer: cc.get_node_id() }))
        }
        pb::EntryConfChangeV2 => {
            let cc = pb::ConfChangeV2::unmarshal(e.get_data()).expect("kernel: a joint entry reads (HEAL 2.4)");
            if cc.leave_joint() {
                return Some(Conf::Leave);
            }
            let voter = |s: &pb::ConfChangeSingle| (s.get_type() == pb::ConfChangeAddNode).then(|| s.get_node_id());
            let two = match (cc.enter_joint(), cc.get_changes()) {
                ((true, true), [a, b]) => voter(a).zip(voter(b)),
                _ => None,
            };
            let (p, q) = two.expect("kernel: a joint change makes two learners voters (HEAL 2.4)");
            Some(Conf::Enter([p, q]))
        }
        _ => None,
    }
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

/// A config entry at `index` and `term` holding `c`: Raft's leave holds
/// no bytes, as Raft makes it.
pub(crate) fn entry(index: u64, term: u64, c: Conf) -> pb::Entry {
    let (ty, data) = match c {
        Conf::Simple(m) => (pb::EntryConfChange, Some(conf_change(m).marshal())),
        Conf::Enter(_) => (pb::EntryConfChangeV2, Some(joint_change(c).marshal())),
        Conf::Leave => (pb::EntryConfChangeV2, None),
    };
    pb::Entry { r#type: Some(ty), term: Some(term), index: Some(index), data: data.map(pb::Data::from) }
}

/// The entry a journal row holds, as Raft takes it.
pub(super) fn of_row(row: &Row) -> Option<pb::Entry> {
    if let RowBody::Member { index, term, change } = row.body {
        return Some(entry(index, term, change));
    }
    let (index, term, batch) = row.entry()?;
    let data = (!batch.is_empty()).then(|| pb::Data::from(batch.to_vec()));
    Some(pb::Entry { term: Some(term), index: Some(index), r#type: None, data })
}

impl super::Copy {
    /// Whether its config is in flight for quiet's busy fact (spec/HEAL.md
    /// 2.9, `Facts`): a change proposed or logged and not applied, a
    /// learner in the config, so a leader goes quiet with no learner left
    /// behind, or a joint config, until Raft leaves it.
    pub(super) fn config_busy(&self) -> bool {
        self.changing
            || !self.config.learners.is_empty()
            || self.config.joint()
            || self.confs.last().is_some_and(|&at| at > self.config.at)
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

    /// Whether this server is the only voter of `key`'s group, which has no
    /// learner.
    pub(crate) fn lone(&self, key: Key) -> bool {
        self.config(key).is_some_and(|c| c.voters[..] == [self.id()] && c.learners.is_empty())
    }

    /// A copy whose log is empty, and its config too, starts its log with
    /// one config entry naming this server a voter, Raft's bootstrap
    /// (HEAL 2.4, "The config"): a group's founding copy.
    pub(crate) fn bootstrap(&mut self, key: Key) {
        let me = self.id();
        // A copy whose restore runs is made at its last piece: under `group`
        // the home entry that makes it may come first.
        let at = wire::num::ix(u32::from(key.1));
        self.restoring.iter_mut().filter(|r| r.resource == key.0 && !r.dropped).for_each(|r| r.made[at] = true);
        let Some(c) = self.copies.get_mut(&key) else { return };
        if self.dials.members_vote || c.log.last() > 0 || !c.config.voters.is_empty() || !c.config.learners.is_empty() {
            return;
        }
        c.node.bootstrap(&[Peer { id: me, context: None }]).expect("kernel: an empty log takes a bootstrap");
        self.drain(key);
    }

    /// Proposes `c` on the copy of `key`, which leads: a simple change, or
    /// growth's joint change (Raft's leave of it is Raft's own). Node hears
    /// `Said::Changed` with its entry's index, or `Said::Unchanged` when
    /// Raft drops it or takes it as an empty entry, as it does while a
    /// change is in flight.
    pub(crate) fn change(&mut self, key: Key, c: Conf) {
        self.feed(key, In::Write);
        let Some(copy) = self.copies.get_mut(&key) else { return };
        let proposed = match c {
            Conf::Simple(m) => copy.node.propose_conf_change(&conf_change(m)),
            Conf::Enter(_) | Conf::Leave => copy.node.propose_conf_change(&joint_change(c)),
        };
        match proposed {
            Ok(()) => copy.changing = true,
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
