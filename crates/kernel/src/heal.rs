//! Growth and healing, the kernel's half (spec/HEAL.md 2.4 and 2.5, "As
//! built in the kernel"; steps G5's later part and G8): the step a group's
//! leader takes to keep its group on three live machines.
//!
//! - [`Heal`]: one for each group this copy leads, made when it gains the
//!   leadership ([`Heal::lead`]) and dropped when it loses it. Its step
//!   reads the group's state and the facts Node holds ([`Facts`]) and gives
//!   at most one change ([`Out`]), and none for the group's log while one
//!   is in flight.
//! - [`Codes`]: the code hashes each machine said it can run, by server
//!   number, kept beside the table of machines; a pick and an add take only
//!   a machine that can run one of the resource's allowed hashes.
//!
//! Both are pure state: facts and the time go in, a change comes out, so a
//! step replays from its inputs alone. Each change is a config entry, a
//! placement entry, an ask of the home group or a dial; three rules hold by
//! that structure and have no switch: a promotion, a removal and a surplus
//! removal are each a config entry (`healing-self.5`, `.9`, `.13`).
//!
//! Node does not call it yet: step HT owns Node's files until it ends, so
//! the wiring waits for it (HEAL 6).

use alloc::vec::Vec;

use crate::home::{Home, Own};
use crate::members::Machines;

/// The step's times, in milliseconds.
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
}

/// The code hashes each machine said it can run, by server number: from
/// its `HELLO` and from each directory listing (HEAL 2.13, 2.14).
#[derive(Clone, Debug, Default)]
pub struct Codes {
    rows: Vec<Vec<u8>>,
}

impl Codes {
    /// A table that knows no machine's hashes.
    #[must_use]
    pub fn new() -> Codes {
        Codes::default()
    }

    /// Machine `n` said it can run `hashes`, 16 bytes each, back to back:
    /// they replace what it said before.
    pub fn said(&mut self, n: u32, hashes: &[u8]) {
        let _ = (n, hashes);
    }

    /// Whether machine `n` said it can run one of `allowed`, 16 bytes
    /// each, back to back. False for a machine that said nothing.
    #[must_use]
    pub fn runs(&self, n: u32, allowed: &[u8]) -> bool {
        let _ = (n, allowed, &self.rows);
        false
    }

    /// The room its lists hold, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        0
    }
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
    /// The own-log index of that config entry.
    pub config_at: u64,
    /// The group's applied index.
    pub applied: u64,
    /// Its commit index.
    pub commit: u64,
    /// The table of machines; row 0 is this server.
    pub machines: &'a Machines,
    /// The code hashes each machine said it can run.
    pub codes: &'a Codes,
    /// The resource's home table.
    pub home: &'a Home,
    /// The group's own records: its stored placement and its incarnation.
    pub own: &'a Own,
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

/// One group's growth and healing, while this copy leads it.
#[derive(Clone, Debug)]
pub struct Heal {
    opts: Opts,
}

impl Heal {
    /// A group's heal, before its first gain.
    #[must_use]
    pub fn new(opts: Opts) -> Heal {
        Heal { opts }
    }

    /// This copy gained the group's leadership, its log ending at `last`:
    /// every entry up to it counts as in flight, as Raft's pending config
    /// index does, and what the last term asked or heard is forgotten.
    pub fn lead(&mut self, last: u64) {
        let _ = (last, self.opts);
    }

    /// A follower's answer (an `APPENDED`): `peer` holds the log up to
    /// `matched`, at `now`. Once an answer, on the hot path: no heap call
    /// once its seat is made.
    pub fn answer(&mut self, peer: u64, matched: u64, now: u64) {
        let _ = (peer, matched, now);
    }

    /// The change the last step gave went into the log at `index`.
    pub fn proposed(&mut self, index: u64) {
        let _ = index;
    }

    /// Raft dropped the change the last step gave.
    pub fn dropped(&mut self) {}

    /// A planner's gone hint for machine `peer` (`planner-hints.1`, `.2`).
    pub fn gone_hint(&mut self, peer: u64) {
        let _ = peer;
    }

    /// A planner's place hint: the placement `peers`, in its order
    /// (`planner-hints.5`).
    pub fn place_hint(&mut self, peers: &[u64]) {
        let _ = peers;
    }

    /// The step, every item read (HEAL 2.5, "The order of a step"): at
    /// most one change, its placement in `fx`.
    pub fn step(&mut self, f: &Facts<'_>, fx: &mut Fx) -> Option<Out> {
        let _ = (f, fx);
        None
    }

    /// The step at a tick: nothing at once while at rest, else
    /// [`Heal::step`].
    pub fn tick(&mut self, f: &Facts<'_>, fx: &mut Fx) -> Option<Out> {
        self.step(f, fx)
    }

    /// Whether the last step left it at rest: it gave nothing and waits on
    /// nothing that time or an answer alone can move.
    #[must_use]
    pub fn at_rest(&self) -> bool {
        false
    }

    /// The room its lists hold, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        0
    }
}
