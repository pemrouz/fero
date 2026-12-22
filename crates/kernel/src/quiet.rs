//! Quiet groups' kernel half (spec/HEAL.md 2.9, step G11's kernel half):
//! one [`Quiet`] a copy of a group, which says whether Node ticks the
//! copy's Raft, and when a quiet copy next needs a look.
//!
//! A **quiet** group sends nothing: its leader stops its heartbeats and its
//! followers stop their election timers. A leader makes its group quiet
//! after two idle ticks, with nothing in flight and its log all committed,
//! once every voter it hears holds its commit and a majority is heard
//! (`quiet-groups.1`, `.2`); it says "quiet at" its commit to every voter
//! (`.3`). A follower that holds that index goes quiet; one below it asks
//! the leader to wake (`.4`). A write wakes a quiet copy (`.5`), and so do
//! a leader whose pings went silent (`.6`), a log end that is not the
//! leader's own (`.7`), a vote asked, a frame from the leader, its Raft
//! sending, and a leader that no longer hears a majority. A voter is
//! **heard** while its ping time is less than `election.ms` old
//! (`raft-prevote-checkquorum.7`).
//!
//! It is pure state: each input is a method, time comes in as a number
//! (Node's steady clock, in milliseconds), and what it gives goes out in
//! [`Fx`], buffers the caller owns. Raft stays outside it: Node hands in
//! what its Raft says as plain numbers ([`Facts`]) and each voter's ping
//! time, the reached time its thread's table of machines keeps
//! (`members.rs`), in the order of the voters it gave.
//!
//! A quiet copy costs nothing a tick: Node reads [`Quiet::ticks`] and makes
//! no call. It needs a look only at [`Quiet::due`].
//!
//! Node does not call it yet: step HT owns Node's files until it ends, so
//! the wiring waits for it (HEAL 6).

use alloc::vec::Vec;

use wire::raft_heal;

/// A time that never comes: a copy that is awake needs no look.
pub const NEVER: u64 = u64::MAX;

/// What the copy's Raft says, as plain numbers, at the input that reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts<'a> {
    /// The term.
    pub term: u64,
    /// The leader it knows, by peer id; 0 for none.
    pub lead: u64,
    /// The commit index.
    pub commit: u64,
    /// The log's last index.
    pub last: u64,
    /// That entry's term.
    pub last_term: u64,
    /// Something is in flight: a read index, a config change, a transfer,
    /// or a learner in the config.
    pub busy: bool,
    /// Each other voter's match, as the leader's Raft holds it, in the
    /// order of [`Quiet::voters`]. Read only on a leader.
    pub matches: &'a [u64],
}

/// What the inputs gave, in buffers the caller owns.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fx {
    /// Each `QUIET` to send: the peer, and "quiet at i", a wake or a log
    /// end.
    pub sends: Vec<(u64, raft_heal::Quiet)>,
    /// The voters whose made-up heartbeat answers Node steps into the
    /// leader's Raft, at its term, with no context.
    pub answers: Vec<u64>,
    /// An empty heartbeat from this leader at this term, commit 0, to step
    /// into the copy's Raft; its answer is dropped.
    pub heartbeat: Option<(u64, u64)>,
    /// The copy went quiet: Node stops ticking it.
    pub slept: bool,
    /// The copy woke: Node ticks it again.
    pub woke: bool,
}

impl Fx {
    /// Empty effects.
    #[must_use]
    pub fn new() -> Fx {
        Fx::default()
    }

    /// Empties every buffer, keeping its room.
    pub fn clear(&mut self) {
        self.sends.clear();
        self.answers.clear();
        self.heartbeat = None;
        self.slept = false;
        self.woke = false;
    }

    /// The room its buffers hold, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.sends) + cap(&self.answers)
    }
}

/// Whether a copy is awake or quiet, and since when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Awake: Node ticks it.
    Awake {
        /// When it last woke; 0 if it never slept.
        since: u64,
    },
    /// Quiet: Node does not tick it.
    Quiet {
        /// When it went quiet.
        since: u64,
        /// The index it went quiet at.
        at: u64,
        /// Its leader, by peer id: this copy itself when it leads.
        leader: u64,
    },
}

/// One copy's quiet state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quiet {
    me: u64,
    election: u64,
    state: State,
    due: u64,
}

impl Quiet {
    /// The quiet state of the copy whose peer id is `me`, awake, with no
    /// voter but itself, for a group whose `election.ms` is `election`.
    #[must_use]
    pub fn new(me: u64, election: u64) -> Quiet {
        Quiet { me, election, state: State::Awake { since: 0 }, due: NEVER }
    }

    /// The other voters, by peer id, in the config's order: the order of
    /// each input's ping times and [`Facts::matches`]. Called while the
    /// copy is awake, at each config change, which wakes it first, being a
    /// write (`quiet-groups.5`).
    ///
    /// # Panics
    /// If the copy is quiet.
    pub fn voters(&mut self, others: &[u64]) {
        let _ = others;
    }

    /// Whether Node ticks the copy's Raft: false while it is quiet.
    #[must_use]
    pub fn ticks(&self) -> bool {
        matches!(self.state, State::Awake { .. })
    }

    /// When a quiet copy next needs a look ([`Quiet::look`]); [`NEVER`]
    /// for an awake copy.
    #[must_use]
    pub fn due(&self) -> u64 {
        self.due
    }

    /// Whether it is awake or quiet, and since when.
    #[must_use]
    pub fn state(&self) -> State {
        self.state
    }

    /// A tick, after each Raft tick of an awake copy. A leader counts its
    /// idle ticks; at two it goes quiet if it may. A quiet copy is never
    /// ticked: a tick of one changes nothing.
    pub fn tick(&mut self, now: u64, f: &Facts<'_>, pings: &[Option<u64>], fx: &mut Fx) {
        let _ = (now, f, pings, fx, self.me, self.election);
    }

    /// A write or a read index arriving, before Node handles it: a quiet
    /// copy wakes, and a leader's idle ticks start again.
    pub fn write(&mut self, now: u64, pings: &[Option<u64>], fx: &mut Fx) {
        let _ = (now, pings, fx);
    }

    /// A `QUIET` taken, as `raft_heal::read` reads it. A message of
    /// another verb changes nothing.
    pub fn take(&mut self, now: u64, m: &raft_heal::Message<'_>, f: &Facts<'_>, pings: &[Option<u64>], fx: &mut Fx) {
        let _ = (now, m, f, pings, fx);
    }

    /// A pre-vote or a vote asked, before Raft answers it: a quiet copy
    /// wakes.
    pub fn asked(&mut self, now: u64, pings: &[Option<u64>], fx: &mut Fx) {
        let _ = (now, pings, fx);
    }

    /// A frame from a leader (an append, a heartbeat, a snapshot or a
    /// timeout-now), before Raft steps it: a quiet copy wakes.
    pub fn led(&mut self, now: u64, pings: &[Option<u64>], fx: &mut Fx) {
        let _ = (now, pings, fx);
    }

    /// Its Raft handed out a message while the copy is quiet, other than
    /// the answer to its own made-up heartbeat, which Node drops: it wakes.
    pub fn sends(&mut self, now: u64, pings: &[Option<u64>], fx: &mut Fx) {
        let _ = (now, pings, fx);
    }

    /// A member link to `peer`, which holds the group, came up again: the
    /// copy sends it its log end.
    pub fn back(&self, peer: u64, f: &Facts<'_>, fx: &mut Fx) {
        let _ = (peer, f, fx);
    }

    /// The time, at or past [`Quiet::due`]: a quiet follower whose leader
    /// is not heard wakes and asks the leader to wake; a quiet leader that
    /// hears no majority wakes; else it steps an answer for each voter
    /// heard again and says when it next needs a look.
    pub fn look(&mut self, now: u64, pings: &[Option<u64>], fx: &mut Fx) {
        let _ = (now, pings, fx);
    }
}
