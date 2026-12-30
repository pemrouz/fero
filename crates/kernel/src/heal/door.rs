//! The heal step's door (spec/HEAL.md 2.5, "As built in the kernel"):
//! its times ([`Opts`]), what a step reads ([`Facts`]), the one change it
//! gives ([`Out`]) and the placement that change names ([`Fx`]).

use alloc::vec::Vec;

use crate::home::{Home, Own};
use crate::members::Machines;

use super::Words;

/// The leader's step's times, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opts {
    /// `evict.after`: a pick or an add takes only a machine the leader's
    /// own link reached within it (`healing-self.16`).
    pub evict_ms: u64,
    /// How recent a follower's last answer must be for it to answer now:
    /// two heartbeat intervals (HEAL 2.4, "Answering now").
    pub answer_ms: u64,
    /// How long a record ask or a dial waits before it is asked again: a
    /// dial's time.
    pub again_ms: u64,
    /// `won`: `election.ms` plus the most of Raft's jitter, as [`Pull`](super::Pull)
    /// holds a place. A leader keeps a hand-back ask at most half this
    /// long, so a transfer it starts reaches its asker while the place is
    /// held (HEAL 2.6, "Why half of `won`"), and gives no transfer within
    /// it of the last.
    pub won_ms: u64,
}

/// What a step reads: the group's state and the facts Node holds.
#[derive(Clone, Copy, Debug)]
pub struct Facts<'a> {
    /// The time, in milliseconds of the steady clock.
    pub now: u64,
    /// The group's voters, rising by peer id, as its last applied config
    /// entry left them.
    pub voters: &'a [u64],
    /// Its learners, rising by peer id, as that entry left them.
    pub learners: &'a [u64],
    /// Whether that config is joint, Raft's leave of it not yet applied.
    pub joint: bool,
    /// The own-log index of that config entry.
    pub config_at: u64,
    /// The group's applied index.
    pub applied: u64,
    /// Its commit index.
    pub commit: u64,
    /// The table of machines, this server's own row among them
    /// ([`Machines::me`]).
    pub machines: &'a Machines,
    /// What each machine said of itself.
    pub words: &'a Words,
    /// The resource's home table.
    pub home: &'a Home,
    /// The group's own records: its stored placement and its incarnation.
    pub own: &'a Own,
}

impl Facts<'_> {
    /// Whether row `n` is this server's own: the first only when `hosts`
    /// does not name another machine before it (HEAL 2.1, "The table's
    /// rows").
    #[inline]
    pub(super) fn mine(&self, n: u32) -> bool {
        n == self.machines.me()
    }

    /// This server's peer id.
    #[inline]
    pub(super) fn me(&self) -> u64 {
        self.machines.get(self.machines.me()).map_or(0, |m| m.peer)
    }
}

/// The one change a step gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    /// A placement entry for the group's own log (SHAPES 8, code 132):
    /// [`Fx::placement`], in its order.
    Place,
    /// A config entry that adds this peer as a learner.
    Learner(u64),
    /// A config entry that makes this learner a voter.
    Promote(u64),
    /// One joint change that makes these two learners voters (`growth.2`).
    Grow([u64; 2]),
    /// A config entry that makes this voter a learner again (`growth.3`).
    Demote(u64),
    /// A config entry that removes this peer.
    Remove(u64),
    /// A first placement of the group's record for the home group (SHAPES
    /// 8, kind 2): [`Fx::placement`].
    First,
    /// An update of the group's record for the home group (kind 3), its
    /// `at` this own-log index.
    Update {
        /// The own-log index the update reflects.
        at: u64,
    },
    /// A dial of this machine, by its server number (`Machines::reach`).
    Dial(u32),
    /// A transfer of the group's leadership to this voter (HEAL 2.6):
    /// Raft's `transfer_leader`, each `TIMEOUT-NOW` it sends carrying the
    /// hand-back bit when `hand_back` is set (`handback.3`).
    Transfer {
        /// The voter that is to lead.
        to: u64,
        /// Whether it answers the preferred member's ask, not a lead hint.
        hand_back: bool,
    },
    /// A lead hint's record for the home group (SHAPES 8, kind 4), naming
    /// this machine the group's preferred member (`planner-hints.3`).
    Hint(u64),
}

impl Out {
    /// Whether it goes into the group's own log, so it is in flight until
    /// applied.
    pub(super) fn logged(self) -> bool {
        !matches!(self, Out::First | Out::Update { .. } | Out::Dial(_) | Out::Transfer { .. } | Out::Hint(_))
    }
}

/// A step's room: the placement a [`Out::Place`] or an [`Out::First`]
/// names.
#[derive(Clone, Debug, Default)]
pub struct Fx {
    /// The placement, in its order.
    pub placement: Vec<u64>,
}

impl Fx {
    /// A room that holds nothing.
    #[must_use]
    pub fn new() -> Fx {
        Fx::default()
    }

    /// Empties it, keeping its room.
    pub fn clear(&mut self) {
        self.placement.clear();
    }

    /// The room it holds, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        crate::tally::cap(&self.placement)
    }
}
