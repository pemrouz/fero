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
//! leader's own (`.7`), a vote asked (which a quiet follower also hands
//! on to its leader, `.6`), a frame from a leader at its term or above,
//! its Raft sending, and a leader that no longer hears a majority. A voter
//! is **heard** while its ping time is less than `election.ms` old
//! (`raft-prevote-checkquorum.7`).
//!
//! It is pure state: each input is a method, time comes in as a number
//! (Node's steady clock, in milliseconds), and what it gives goes out in
//! [`Fx`], buffers the caller owns. Raft stays outside it: Node hands in
//! what its Raft says as plain numbers ([`Facts`]) and each voter's ping
//! time, the reached time its thread's table of machines keeps
//! (`members.rs`), in the order of the voters it gave.
//!
//! The quiet groups model's five fixes (HEAL 2.9) are each a line under
//! the marker of the rule it is a line of: a vote asked wakes a quiet copy
//! (fix 1, `.6`); each wake starts the idle ticks again (fix 2, `.1`); a
//! leader goes quiet only with a majority heard, and a quiet one that hears
//! none wakes (fix 3, `.2` and `raft-prevote-checkquorum.7`); a follower
//! that goes quiet hears its leader once more, so its election count starts
//! again from 0 (fix 4, `.4`); and a quiet copy whose Raft sends wakes (fix
//! 5, `.3`).
//!
//! A quiet copy costs nothing a tick: Node reads [`Quiet::ticks`] and makes
//! no call. It needs a look only at [`Quiet::due`].
//!
//! Node does not call it yet: step HT owns Node's files until it ends, so
//! the wiring waits for it (HEAL 6).

use alloc::vec::Vec;

use rule::rule;
use wire::num::len32;
use wire::raft_heal::{self, Verb};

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
    /// This copy's peer id.
    me: u64,
    /// `election.ms`.
    election: u64,
    /// The other voters, in the config's order.
    voters: Vec<Voter>,
    /// How many other voters make a majority with this copy.
    need: u32,
    /// A leader's idle ticks since the group last woke, up to two.
    idle: u8,
    state: State,
    due: u64,
    /// Inputs that read a list of ping times or matches not one a voter.
    bad_lists: u64,
}

/// What one walk over the voters found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Walk {
    /// The voters heard.
    count: u32,
    /// The newest ping time heard.
    newest: u64,
    /// Each voter heard holds the commit.
    held: bool,
}

/// One other voter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Voter {
    /// Its peer id.
    peer: u64,
    /// A quiet leader heard it at its last look.
    heard: bool,
}

/// Whether a voter whose last ping came at `ping` is heard at `now`: its
/// ping is less than `election` old, and a voter never reached is not
/// heard. Off, every voter is heard, live or dead (HEAL 7.1 item 3's
/// plant).
fn heard(election: u64, now: u64, ping: Option<u64>) -> bool {
    rule!("raft-prevote-checkquorum.7", ping.is_some_and(|t| now.saturating_sub(t) < election), off = true)
}

impl Quiet {
    /// The quiet state of the copy whose peer id is `me`, awake, with no
    /// voter but itself, for a group whose `election.ms` is `election`.
    #[must_use]
    pub fn new(me: u64, election: u64) -> Quiet {
        Quiet {
            me,
            election,
            voters: Vec::new(),
            need: 0,
            idle: 0,
            state: State::Awake { since: 0 },
            due: NEVER,
            bad_lists: 0,
        }
    }

    /// The other voters, by peer id, in the config's order: the order of
    /// each input's ping times and [`Facts::matches`]. Called at each
    /// config change the copy applies. A leader's change is a write, so
    /// its group is awake when it is proposed (`quiet-groups.5`); but a
    /// follower may apply it while quiet, since its apply can lag the
    /// commit its leader's last heartbeat carried. A quiet copy stays
    /// quiet: its majority is worked out again for the new voters, none of
    /// them heard yet, and it needs a look at once, which hears them.
    pub fn voters(&mut self, others: &[u64]) {
        self.voters.clear();
        self.voters.extend(others.iter().map(|&peer| Voter { peer, heard: false }));
        self.need = len32(others).map_or(u32::MAX, |n| n.div_ceil(2));
        if !self.ticks() {
            self.due = 0;
        }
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

    /// How many inputs read a list of ping times, or a leader's matches,
    /// not one a voter: Node's mistake, which hears no voter, so the copy
    /// stays awake or wakes. Health reads it; it stays 0 but for a bug.
    #[must_use]
    pub fn bad_lists(&self) -> u64 {
        self.bad_lists
    }

    /// The room its list of voters holds, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        crate::tally::cap(&self.voters)
    }

    /// A tick, after each Raft tick of an awake copy. A leader counts its
    /// idle ticks; at two it goes quiet if it may. A quiet copy is never
    /// ticked: a tick of one changes nothing.
    pub fn tick(&mut self, now: u64, f: &Facts<'_>, pings: &[Option<u64>], fx: &mut Fx) {
        if !self.ticks() {
            return;
        }
        if f.lead != self.me {
            self.idle = 0;
            return;
        }
        if self.idle < 2 {
            self.idle += 1;
        }
        if !rule!("quiet-groups.1", self.idle >= 2 && !f.busy && f.commit == f.last, off = true) {
            return;
        }
        // Every voter heard holds the commit, and a majority is heard (fix 3).
        if f.matches.len() != self.voters.len() || pings.len() != self.voters.len() {
            self.bad_lists = self.bad_lists.saturating_add(1);
            return;
        }
        let w = self.walk(now, pings, f.commit, f.matches, None);
        if !rule!("quiet-groups.2", w.count >= self.need && w.held, off = true) {
            return;
        }
        let due = self.next(now, pings, w.newest);
        self.state = State::Quiet { since: now, at: f.commit, leader: self.me };
        self.due = due;
        fx.slept = true;
        rule!("quiet-groups.3", {
            for v in &self.voters {
                fx.sends.push((v.peer, raft_heal::Quiet::At(f.commit)));
            }
        });
    }

    /// A write or a read index arriving, before Node handles it: a quiet
    /// copy wakes, and a leader's idle ticks start again.
    pub fn write(&mut self, now: u64, pings: &[Option<u64>], fx: &mut Fx) {
        rule!("quiet-groups.5", {
            self.wake(now, pings, fx);
        });
        rule!("quiet-groups.1", {
            self.idle = 0;
        });
    }

    /// A `QUIET` taken, as `raft_heal::read` reads it. A message of
    /// another verb changes nothing.
    pub fn take(&mut self, now: u64, m: &raft_heal::Message<'_>, f: &Facts<'_>, pings: &[Option<u64>], fx: &mut Fx) {
        let Verb::Quiet(said) = m.verb else { return };
        let (from, term) = (m.head.from, m.head.term);
        match said {
            raft_heal::Quiet::At(at) => {
                // "Quiet at i" counts only from the copy's leader, at its term.
                if from == self.me || from != f.lead || term != f.term {
                    return;
                }
                if rule!("quiet-groups.4", f.last >= at, off = true) {
                    self.state = State::Quiet { since: now, at, leader: from };
                    let p = self.ping(from, pings);
                    self.due =
                        if heard(self.election, now, p) { p.unwrap_or(now).saturating_add(self.election) } else { now };
                    fx.slept = true;
                    // Its election count starts again from 0 (fix 4).
                    rule!("quiet-groups.4", {
                        fx.heartbeat = Some((from, term));
                    });
                } else {
                    fx.sends.push((from, raft_heal::Quiet::Wake));
                }
            }
            raft_heal::Quiet::Wake => {
                if f.lead == self.me {
                    rule!("quiet-groups.4", {
                        self.wake(now, pings, fx);
                    });
                }
            }
            raft_heal::Quiet::End { index, term } => {
                if f.lead == self.me {
                    rule!("quiet-groups.7", {
                        if index != f.last || term != f.last_term {
                            self.wake(now, pings, fx);
                        }
                    });
                }
            }
        }
    }

    /// A pre-vote or a vote asked, before Raft answers it: a quiet copy
    /// wakes, and a quiet follower asks its leader to wake too.
    pub fn asked(&mut self, now: u64, pings: &[Option<u64>], fx: &mut Fx) {
        // A copy that may stand is answered by copies that are awake (fix 1),
        // and its leader is woken with them: a leader cut off from the copy
        // that stands, and from it alone, then heartbeats the others, who
        // stay in its lease, as they would had it never gone quiet.
        rule!("quiet-groups.6", {
            if let State::Quiet { leader, .. } = self.state {
                if leader != self.me {
                    fx.sends.push((leader, raft_heal::Quiet::Wake));
                }
            }
            self.wake(now, pings, fx);
        });
    }

    /// A frame from a leader at `term` (an append, a heartbeat, a snapshot
    /// or a timeout-now), before Raft steps it: a quiet copy wakes if the
    /// frame's term is the copy's or above. One from a leader of an older
    /// term leaves it quiet: Raft answers it with the newer term, and that
    /// leader steps down.
    pub fn led(&mut self, now: u64, term: u64, f: &Facts<'_>, pings: &[Option<u64>], fx: &mut Fx) {
        if term >= f.term {
            self.wake(now, pings, fx);
        }
    }

    /// Its Raft handed out a message while the copy is quiet, other than
    /// the answer to its own made-up heartbeat, which Node drops: it wakes.
    pub fn sends(&mut self, now: u64, pings: &[Option<u64>], fx: &mut Fx) {
        // A leader that sends is not quiet (fix 5).
        rule!("quiet-groups.3", {
            self.wake(now, pings, fx);
        });
    }

    /// A member link to `peer`, which holds the group, came up again: the
    /// copy sends it its log end.
    pub fn back(&self, peer: u64, f: &Facts<'_>, fx: &mut Fx) {
        rule!("quiet-groups.7", {
            fx.sends.push((peer, raft_heal::Quiet::End { index: f.last, term: f.last_term }));
        });
    }

    /// The time, at or past [`Quiet::due`]: a quiet follower whose leader
    /// is not heard wakes and asks the leader to wake; a quiet leader that
    /// hears no majority wakes; else it steps an answer for each voter
    /// heard again and says when it next needs a look.
    pub fn look(&mut self, now: u64, pings: &[Option<u64>], fx: &mut Fx) {
        let State::Quiet { leader, .. } = self.state else { return };
        if leader != self.me {
            let p = self.ping(leader, pings);
            if heard(self.election, now, p) {
                self.due = p.unwrap_or(now).saturating_add(self.election);
            } else {
                rule!("quiet-groups.6", {
                    self.wake(now, pings, fx);
                    fx.sends.push((leader, raft_heal::Quiet::Wake));
                });
            }
            return;
        }
        // No majority heard: it wakes, so Raft's own quorum check runs (fix 3).
        let named = fx.answers.len();
        let w = self.walk(now, pings, 0, &[], Some(fx));
        if rule!("raft-prevote-checkquorum.7", w.count < self.need, off = false) {
            fx.answers.truncate(named);
            self.wake(now, pings, fx);
            return;
        }
        self.due = self.next(now, pings, w.newest);
    }

    /// A quiet copy wakes: a leader gives a made-up answer for each voter
    /// heard, and its idle ticks start again. An awake copy stays as it
    /// is.
    fn wake(&mut self, now: u64, pings: &[Option<u64>], fx: &mut Fx) {
        let State::Quiet { leader, .. } = self.state else { return };
        if leader == self.me {
            if pings.len() == self.voters.len() {
                for (v, &p) in self.voters.iter().zip(pings) {
                    if heard(self.election, now, p) {
                        fx.answers.push(v.peer);
                    }
                }
            } else {
                self.bad_lists = self.bad_lists.saturating_add(1);
            }
        }
        self.state = State::Awake { since: now };
        self.due = NEVER;
        fx.woke = true;
        // The two idle ticks start again, since the group last woke (fix 2).
        rule!("quiet-groups.1", {
            self.idle = 0;
        });
    }

    /// The ping time of the voter `peer`, if it is one and was reached; a
    /// list not one a voter is counted, and hears none.
    fn ping(&mut self, peer: u64, pings: &[Option<u64>]) -> Option<u64> {
        if pings.len() != self.voters.len() {
            self.bad_lists = self.bad_lists.saturating_add(1);
            return None;
        }
        self.voters.iter().zip(pings).find(|(v, _)| v.peer == peer).and_then(|(_, &p)| p)
    }

    /// One walk over the voters at `now`: each voter's mark set to whether
    /// it is heard, and each voter heard that was not at the last walk
    /// named in `fresh`'s answers, if given. Gives how many are heard, the
    /// newest ping time heard, and whether each voter heard holds `commit`
    /// by its match in `matches` (none given: each holds it). Ping times
    /// not one a voter hear no voter.
    fn walk(
        &mut self,
        now: u64,
        pings: &[Option<u64>],
        commit: u64,
        matches: &[u64],
        mut fresh: Option<&mut Fx>,
    ) -> Walk {
        let mut w = Walk { count: 0, newest: 0, held: true };
        if pings.len() != self.voters.len() {
            return w;
        }
        let e = self.election;
        let mut held = matches.iter();
        for (v, &p) in self.voters.iter_mut().zip(pings) {
            let m = held.next().copied().unwrap_or(u64::MAX);
            let now_heard = heard(e, now, p);
            if now_heard {
                w.count += 1;
                w.newest = w.newest.max(p.unwrap_or(now));
                w.held &= m >= commit;
                if !v.heard {
                    if let Some(fx) = fresh.as_mut() {
                        fx.answers.push(v.peer);
                    }
                }
            }
            v.heard = now_heard;
        }
        w
    }

    /// When a quiet leader next needs a look: the ping time of the heard
    /// voter whose silence would leave less than a majority, plus
    /// `election.ms`; [`NEVER`] for a lone voter. `newest` is the newest
    /// ping time heard, the one with a majority of one.
    fn next(&self, now: u64, pings: &[Option<u64>], newest: u64) -> u64 {
        let e = self.election;
        let need = self.need;
        let at = match need {
            0 => return NEVER,
            1 => newest,
            _ => {
                let times = || {
                    self.voters
                        .iter()
                        .zip(pings)
                        .filter(move |&(_, &p)| heard(e, now, p))
                        .map(move |(_, &p)| p.unwrap_or(now))
                };
                times()
                    .find(|&t| {
                        let above = times().filter(|&u| u > t).fold(0u32, |n, _| n + 1);
                        let from = times().filter(|&u| u >= t).fold(0u32, |n, _| n + 1);
                        above < need && from >= need
                    })
                    .unwrap_or(now)
            }
        };
        at.saturating_add(e)
    }
}
