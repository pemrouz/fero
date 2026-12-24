//! The preferred member's ask for its group's leadership (spec/HEAL.md
//! 2.6, "The preferred member's ask"): one [`Pull`] for each copy of a
//! group, led or not, on the thread that holds the copy. Once the copy has
//! been live and caught up for `settle.ms`, it asks the front for a place
//! ([`super::Cap`]), and with it the leader for the leadership.
//!
//! It is pure state: facts and the time go in, an output comes out, so a
//! step replays from its inputs alone.

use rule::rule;

/// What the preferred member's ask reads (HEAL 2.6, "The preferred
/// member's ask"): one copy's facts, as its thread holds them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PullFacts {
    /// The time, in milliseconds of the steady clock.
    pub now: u64,
    /// This server's peer id.
    pub me: u64,
    /// The group's preferred member, as this thread's home table names it;
    /// 0 for none.
    pub preferred: u64,
    /// Whether this copy is a voter of the group.
    pub voter: bool,
    /// The leader this copy knows; 0 for none.
    pub leader: u64,
    /// This copy's applied index.
    pub applied: u64,
    /// The commit index this copy knows.
    pub commit: u64,
    /// Whether this server says it is draining or retiring, or that its
    /// disk is full (HEAL 2.11); `planner-hints.6`'s marker reads it.
    pub leaving: bool,
    /// Whether this server's main thread is stalled, as the front's
    /// verdict has reached this thread (`watch.rs`).
    pub stalled: bool,
}

/// What the preferred member's ask gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullOut {
    /// An ask of the front for a place (kind 23 form 15, a draft), with
    /// the copy's recent writes.
    Ask {
        /// The copy's recent writes.
        writes: u64,
    },
    /// A `TRANSFER` to this machine, the leader the copy knows (HEAL 3.3).
    Transfer {
        /// The leader.
        to: u64,
    },
    /// The place given back to the front (kind 23 form 17, a draft).
    Return,
    /// The ask withdrawn from the front, its copy closed while it waited
    /// (kind 23 form 18, a draft).
    Withdraw,
}

/// Where the preferred member's ask stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullState {
    /// It does not want the leadership, or has not looked yet.
    Idle,
    /// It has wanted the leadership at every step since this time.
    Settling {
        /// When it started to want it.
        since: u64,
    },
    /// It asked the front for a place and waits for its grant.
    Waiting,
    /// It holds a place, granted at this time, and asked the leader.
    Holding {
        /// When the place was granted.
        since: u64,
    },
}

/// One copy's ask for its group's leadership, while this server is the
/// group's preferred member (HEAL 2.6, "The preferred member's ask").
/// Pure state: Node steps it at each fact it reads and when it falls due,
/// and hands its outputs to the front and to the leader.
#[derive(Clone, Debug)]
pub struct Pull {
    settle_ms: u64,
    won_ms: u64,
    state: PullState,
    /// When it next needs a step with no new fact; `u64::MAX` for never.
    due: u64,
    /// Its recent writes, as of `epoch`, the time shifted right by 10.
    writes: u64,
    epoch: u64,
}

impl Pull {
    /// A copy's ask, idle. `settle_ms` is `settle.ms`: how long the copy
    /// must want the leadership at every step before it asks for it
    /// (`handback.1`; 30 s by default). `won_ms` is `won`: `election.ms`
    /// plus the most of Raft's jitter, how long it holds a place since its
    /// grant before it returns it (`handback.4`).
    #[must_use]
    pub fn new(settle_ms: u64, won_ms: u64) -> Pull {
        Pull { settle_ms, won_ms, state: PullState::Idle, due: u64::MAX, writes: 0, epoch: 0 }
    }

    /// The ask's step, at a fact it reads or when [`Pull::due`]: at most
    /// one output. A step that does not want the leadership makes a
    /// settling copy idle and gives back a place held; a waiting copy waits
    /// on for its grant. A copy that has wanted it at every step for
    /// `settle.ms` asks the front for a place.
    pub fn step(&mut self, f: &PullFacts) -> Option<PullOut> {
        let wants = wants(f);
        match self.state {
            PullState::Idle => {
                if wants {
                    self.settle(f.now);
                }
                None
            }
            PullState::Settling { since } => {
                if !wants {
                    self.idle();
                    return None;
                }
                // `handback.1`: it asks once it has wanted the leadership
                // for `settle.ms`. Off, at its next step.
                if !rule!("handback.1", f.now >= since.saturating_add(self.settle_ms), off = true) {
                    return None;
                }
                self.to(PullState::Waiting);
                Some(PullOut::Ask { writes: self.writes(f.now) })
            }
            PullState::Waiting => None,
            PullState::Holding { since } => {
                // `handback.4`: a place not won within `won` is given
                // back. Off, it is held on.
                let late = rule!("handback.4", f.now >= since.saturating_add(self.won_ms), off = false);
                if wants && !late {
                    return None;
                }
                self.back(wants, f.now);
                Some(PullOut::Return)
            }
        }
    }

    /// The front granted a place: the `TRANSFER` to send, to the leader
    /// this copy knows, if it waits and still wants the leadership; else
    /// the place given back at once.
    pub fn granted(&mut self, f: &PullFacts) -> PullOut {
        if self.state != PullState::Waiting {
            return PullOut::Return;
        }
        if !wants(f) {
            self.idle();
            return PullOut::Return;
        }
        self.to(PullState::Holding { since: f.now });
        PullOut::Transfer { to: f.leader }
    }

    /// Whether a `TIMEOUT-NOW` that reaches this copy is stepped into its
    /// Raft: `hand_back` is its bit, `leaving` and `stalled` this server's
    /// state now. The two fixes of the elections model are here.
    #[inline]
    #[must_use]
    pub fn takes(&self, hand_back: bool, leaving: bool, stalled: bool) -> bool {
        // `planner-hints.6`: a copy that says draining or retiring drops
        // every one, so a drain that starts while it is on its way does
        // not win the group (the first fix). Off, it takes it.
        if rule!("planner-hints.6", leaving, off = false) {
            return false;
        }
        // `watchdog.2`: so does a stalled one. Off, it takes it.
        if rule!("watchdog.2", stalled, off = false) {
            return false;
        }
        // `handback.3`: a hand-back's only while the copy holds a place,
        // so a late one, or one a crashed life asked for, cannot pull past
        // the cap (the second fix). Off, whatever it holds.
        !hand_back || rule!("handback.3", matches!(self.state, PullState::Holding { .. }), off = true)
    }

    /// The copy applied `n` writes at `now`. A write at a time before the
    /// last one's counts as at the last's.
    #[inline]
    pub fn wrote(&mut self, n: u64, now: u64) {
        let epoch = now >> 10;
        if epoch > self.epoch {
            self.writes = halved(self.writes, epoch - self.epoch);
            self.epoch = epoch;
        }
        self.writes = self.writes.saturating_add(n);
    }

    /// The copy's recent writes at `now`: each write counts one, and the
    /// count halves each 1,024 ms.
    #[must_use]
    pub fn writes(&self, now: u64) -> u64 {
        halved(self.writes, (now >> 10).saturating_sub(self.epoch))
    }

    /// When the ask next needs a step with no new fact: a settle's end or
    /// a give-up's time; `u64::MAX` for never, while idle or waiting. Node
    /// compares it with the time at a tick, one field read.
    #[inline]
    #[must_use]
    pub fn due(&self) -> u64 {
        self.due
    }

    /// Where the ask stands.
    #[must_use]
    pub fn state(&self) -> PullState {
        self.state
    }

    /// The copy goes, its group closed or its copy removed: what Node
    /// sends the front for it. A place it holds is given back; an ask that
    /// waits is withdrawn, so its grant costs no round trip and holds no
    /// live ask back. A grant already on its way comes to a thread with no
    /// copy, which gives it back at once.
    pub fn close(&mut self) -> Option<PullOut> {
        let out = match self.state {
            PullState::Holding { .. } => Some(PullOut::Return),
            PullState::Waiting => Some(PullOut::Withdraw),
            PullState::Idle | PullState::Settling { .. } => None,
        };
        self.idle();
        out
    }

    fn settle(&mut self, now: u64) {
        self.to(PullState::Settling { since: now });
    }

    fn idle(&mut self) {
        self.to(PullState::Idle);
    }

    /// The ask moves to `state`, and its due with it: the one place
    /// either changes, so a due never stands for a state left behind.
    fn to(&mut self, state: PullState) {
        self.state = state;
        self.due = match state {
            PullState::Idle | PullState::Waiting => u64::MAX,
            PullState::Settling { since } => since.saturating_add(self.settle_ms),
            PullState::Holding { since } => since.saturating_add(self.won_ms),
        };
    }

    /// After a return: it settles again from the start while it wants the
    /// leadership.
    fn back(&mut self, wants: bool, now: u64) {
        if wants {
            self.settle(now);
        } else {
            self.idle();
        }
    }
}

/// Whether a copy with facts `f` wants its group's leadership (HEAL 2.6):
/// it is the preferred member, a voter, not the leader, knows a leader,
/// has applied all it knows committed, and says neither draining nor
/// retiring nor is stalled.
fn wants(f: &PullFacts) -> bool {
    f.preferred == f.me
        && f.me != 0
        // `handback.2`: only a voter pulls the leadership back. Off, a
        // learner too.
        && rule!("handback.2", f.voter, off = true)
        && f.leader != f.me
        && f.leader != 0
        && f.applied >= f.commit
        // `planner-hints.6`: never while this server says draining or
        // retiring. Off, then too.
        && !rule!("planner-hints.6", f.leaving, off = false)
        // `watchdog.2`: never while its main thread is stalled. Off, then
        // too.
        && !rule!("watchdog.2", f.stalled, off = false)
}

/// `n` halved `times` times.
fn halved(n: u64, times: u64) -> u64 {
    if times >= 64 {
        0
    } else {
        n >> times
    }
}
