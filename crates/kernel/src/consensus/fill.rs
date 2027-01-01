//! A copy far behind is given its leader's saved rows (spec/DISK.md 2.15):
//! when it is, and what whole ones bring it.
//!
//! The rows are `io`'s alone: it sends the file, and hands Node the head of
//! one that came whole. Raft sends no snapshot of its own (`verbs.rs`), so a
//! leader keeps its voter's progress as it stands until the voter answers,
//! from its new place.

use raft::raftpb as pb;
use rule::rule;
use wire::num::ix;
use wire::raft::Head;
use wire::tape::Group;

use super::{Copy, Drive, Key, ELECTION_TICK};

/// What `io` does with a group's saved rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// The newest go to the member on `link`, in `SNAPSHOT`s under `head`.
    Send {
        /// The member's link.
        link: u32,
        /// The common fields of each.
        head: Head,
    },
    /// Those that came for `group` are dropped, and their sender told so: they
    /// bring its copy nothing, or it is not here now, as in a restore.
    Drop {
        /// The group.
        group: Group,
    },
    /// Those that came for `group` are its newest from now on, with its
    /// copy's Raft term and vote. The restore this step asks begins there.
    Take {
        /// The group.
        group: Group,
        /// The index they are saved at.
        index: u64,
        /// The term, and the vote in it.
        hard: (u64, u64),
    },
}

/// Saved rows on their way to a voter.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sending {
    /// The voter's next index as they went: they came once that moves.
    next: u64,
    /// The copy's count of Raft ticks when the voter was last seen recently
    /// active, or when it is known that they did not come.
    heard: u64,
    /// Whether that is known.
    over: bool,
}

impl Sending {
    /// The voter was recently active at `ticks`.
    pub(super) fn heard(&mut self, ticks: u64) {
        if !self.over {
            self.heard = ticks;
        }
    }
}

impl Copy {
    /// Whether saved rows go to the voter `id`, whose next index is `next`:
    /// what it lacks is as much as the group logs between two saves, and none
    /// are on their way.
    pub(super) fn sends(&mut self, id: u64, next: u64) -> bool {
        let s = Sending { next, heard: self.ticks, over: false };
        !self.sending.contains_key(&id) && self.sending.insert(id, s).is_none()
    }

    /// The voter `id`, its next index `next`, seen at a floor: its saved rows
    /// are not on their way once they came, or an election timeout after it
    /// was last heard, or they are known not to have come.
    pub(super) fn sees(&mut self, id: u64, next: u64, active: bool) {
        let Some(s) = self.sending.get_mut(&id) else { return };
        if active {
            s.heard(self.ticks);
        }
        if s.next != next || self.ticks - s.heard > ELECTION_TICK {
            self.sending.remove(&id);
        }
    }
}

impl Drive {
    /// The group's save at the entry of this index and term is its newest:
    /// `io` named it.
    pub(crate) fn saved(&mut self, key: Key, at: (u64, u64)) {
        let Some(c) = self.copies.get_mut(&key) else { return };
        c.saves = (c.saves.1, at);
        c.stir(key, &mut self.stirred);
    }

    /// The saved rows on their way to the peer `id` for group `key` did not
    /// come.
    pub(crate) fn unsent(&mut self, key: Key, id: u64) {
        let Some(c) = self.copies.get_mut(&key) else { return };
        let ticks = c.ticks;
        if let Some(s) = c.sending.get_mut(&id) {
            (s.heard, s.over) = (ticks, true);
        }
    }

    /// No saved rows on their way to server `n` came: its link ended.
    pub(crate) fn unsent_to(&mut self, n: u32) {
        let Some(&id) = self.peers.get(ix(n)) else { return };
        let keys: alloc::vec::Vec<Key> = self.copies.keys().copied().collect();
        keys.into_iter().for_each(|key| self.unsent(key, id));
    }

    /// Saved rows came whole under `head`: those of its group as of the
    /// entry of `index` and `term`. Where they bring its copy nothing, it
    /// answers its leader, as Raft does to a snapshot, and there is no more to
    /// do. Else they replace the copy, which keeps its term and its vote,
    /// given; once it stands there, it answers ([`Drive::owes`]).
    pub(crate) fn fill(&mut self, head: &Head, index: u64, term: u64) -> Option<(u64, u64)> {
        let key = (head.group.resource, head.group.group);
        let c = self.copies.get(&key)?;
        let hard = c.node.basic_status().hard_state;
        // A leader of an older term finds out by its other messages.
        if head.term < hard.get_term() {
            return None;
        }
        let m = self.stands_at((head.from, head.term), (index, term));
        let past = rule!("raft-snapshot.7", index <= hard.get_commit(), off = false);
        let holds = raft::Storage::term(&c.log, index).is_ok_and(|t| t == term);
        if past || rule!("raft-snapshot.9", holds, off = false) {
            self.step(key, m);
            return None;
        }
        self.after.insert(key, m);
        Some((hard.get_term(), hard.get_vote()))
    }

    /// The copies here of `resource` close. An answer one owes its leader may
    /// go with it, and the leader would wait for it for ever, so each that
    /// follows answers where it stands once it is made again in this life.
    pub(super) fn owes(&mut self, resource: [u8; 16]) {
        for key in [(resource, 0), (resource, 1)] {
            let Some(c) = self.copies.get(&key).filter(|_| !self.after.contains_key(&key)) else { continue };
            let st = c.node.basic_status();
            let (leader, commit) = (st.soft_state.lead, st.hard_state.get_commit());
            let Some(term) = raft::Storage::term(&c.log, commit).ok().filter(|_| commit > 0) else { continue };
            if leader != 0 && leader != self.id() {
                let m = self.stands_at((leader, st.hard_state.get_term()), (commit, term));
                self.after.insert(key, m);
            }
        }
    }

    /// The snapshot with nothing in it that the leader `from`, in its term,
    /// has a copy here stand at the entry of this index and term with: a copy
    /// that does answers so.
    fn stands_at(&self, (from, term): (u64, u64), at: (u64, u64)) -> pb::Message {
        // Raft reads no more of a config here than that this copy is in it.
        let conf_state = Some(pb::ConfState { voters: alloc::vec![self.id()], ..Default::default() });
        let metadata = pb::SnapshotMetadata { conf_state, index: Some(at.0), term: Some(at.1) };
        pb::Message {
            r#type: Some(pb::MsgSnap),
            from: Some(from),
            to: Some(self.id()),
            term: Some(term),
            snapshot: Some(pb::Snapshot { data: None, metadata: Some(metadata) }),
            ..Default::default()
        }
    }
}
