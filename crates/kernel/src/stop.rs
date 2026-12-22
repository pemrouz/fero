//! A clean stop, a drain and a leave, the kernel's half (spec/HEAL.md 2.7,
//! "As built in the kernel"; step G10's kernel half).
//!
//! - [`Stop`]: one a process, on the front thread, which sends the pings:
//!   the stop's kind, its due time (`leave.ms` after it was asked), whether
//!   a ping has said it, and each kernel thread's last [`Report`]. It gives
//!   the ping's flags, whether the threads' parts may start, whether the
//!   server takes a new ask, and the exit.
//! - Each group's part, on the thread that holds it: [`free`], whether a
//!   draining follower may go; [`carried`], whether a hand-over can still
//!   finish a leave's group; [`Going`], a leaver's ask of the group's
//!   leader and the yes it takes; and in `heal.rs`, the stopping leader's
//!   hand-over and the leader's side of a leave, at the reads of this
//!   file's functions, so every marker sits here.
//!
//! It is pure state: the time and every fact come in as numbers, so a life
//! replays from its inputs. Node does not call it yet: step HT owns Node's
//! files until it ends, so the wiring waits for it (HEAL 6), with kind 23's
//! forms 22 and 23, drafts owed after HT.

use alloc::vec::Vec;

use crate::members::Machines;

/// What kind of stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A stop that will come back (a roll, a restart): the server says
    /// draining, hands every group it leads away and stays a voter
    /// (`clean-stop.7`).
    Drain,
    /// A stop for good: the server says retiring, and every group it is
    /// in heals around it before it goes (`clean-stop.2`).
    Leave,
}

/// The dials of a leave at a group's leader, from Node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dials {
    /// `leave.ms`: from a leave's first ask, how long its leader waits
    /// before it removes a dead voter for it (`clean-stop.5`).
    pub leave_ms: u64,
    /// The owner's seam (HEAL 7.3 item 14): off, `clean-stop.2`'s "hold
    /// every committed entry" is read over every voter left, as written;
    /// on, over the voters left that answer now, a majority.
    pub by_answer: bool,
}

/// No leave's dials given: `leave.ms` never ends, the words as written.
pub const DIALS: Dials = Dials { leave_ms: u64::MAX / 4, by_answer: false };

/// What one kernel thread says of its part in a stop (kind 23's form 23).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Asks it forwarded that have no answer yet.
    pub asks: u32,
    /// Calls it runs, or was forwarded, that have not ended.
    pub calls: u32,
    /// Groups it still holds: one it leads that a voter could take, one it
    /// follows in a drain that is not [`free`], one a leave is not done
    /// with.
    pub held: u32,
    /// Of `held`, those a hand-over can still finish ([`carried`]).
    pub carried: u32,
}

/// What [`Stop::exit`] says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// Not yet.
    Wait,
    /// Every part is done: exit as any clean stop, the lease released.
    Clean,
    /// The due time has come: a drain exits, a call still out ending
    /// `unknown`; a leave stops as a crash would, its groups waiting for
    /// its restart (`clean-stop.3`).
    Due,
}

/// The answer to a new ask at a stopping server (slice 1's codes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// `moved`, naming this server.
    Moved(u64),
    /// `no-leader`.
    NoLeader,
}

/// A server's clean stop, on the front thread.
#[derive(Clone, Debug)]
pub struct Stop {
    kind: Kind,
    due: u64,
    said: bool,
    /// Each thread's last report, none before its first.
    reports: Vec<Option<Report>>,
    /// Their sum.
    sum: Report,
    /// The threads that have not reported yet.
    unheard: u32,
}

impl Stop {
    /// A stop of kind `kind` asked at `now`, due `leave_ms` after, on a
    /// process of `threads` kernel threads.
    #[must_use]
    pub fn new(kind: Kind, now: u64, leave_ms: u64, threads: u32) -> Stop {
        let _ = (now, leave_ms);
        Stop { kind, due: 0, said: false, reports: Vec::new(), sum: Report::default(), unheard: threads }
    }

    /// Its kind.
    #[must_use]
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// A ping with [`Stop::flags`] has gone out.
    pub fn said(&mut self) {}

    /// The flags each ping says of this server.
    #[must_use]
    pub fn flags(&self) -> u8 {
        0
    }

    /// Whether the threads' parts may start (`meta-members.1`).
    #[must_use]
    pub fn goes(&self) -> bool {
        true
    }

    /// Whether the server takes a new ask from a client.
    #[must_use]
    pub fn takes(&self) -> bool {
        true
    }

    /// Thread `thread` reports `r`.
    pub fn told(&mut self, thread: u32, r: Report) {
        let _ = (thread, r);
    }

    /// The sum of the threads' last reports (health).
    #[must_use]
    pub fn waits(&self) -> Report {
        self.sum
    }

    /// Whether to exit at `now`.
    #[must_use]
    pub fn exit(&self, now: u64) -> Exit {
        let _ = now;
        Exit::Wait
    }
}

/// The answer to a new ask at a stopping server `me`, for a group whose
/// leader is `leader` and whose hand-over goes to `target` (0 for none).
#[must_use]
pub fn refusal(me: u64, leader: u64, target: u64) -> Refusal {
    let _ = (me, leader, target);
    Refusal::NoLeader
}

/// Whether this server, `me`, following a group led by `leader` (0 for
/// none known) with voters `voters`, may go in a drain (`clean-stop.7`).
#[must_use]
pub fn free(me: u64, leader: u64, voters: &[u64], machines: &Machines) -> bool {
    let _ = (me, leader, voters, machines);
    true
}

/// Whether a hand-over can still finish a group with voters `voters` that
/// leaver `me` is in (the clean-stop model's `Carry`, `clean-stop.3`).
#[must_use]
pub fn carried(me: u64, voters: &[u64], machines: &Machines) -> bool {
    let _ = (me, voters, machines);
    false
}

/// Whether a leader `me` whose last appended config has voters `voters`
/// takes a write (`clean-stop.6`).
#[must_use]
pub fn writes(me: u64, voters: &[u64]) -> bool {
    let _ = (me, voters);
    true
}

/// A leaver's part in one group: its ask of the group's leader, and the
/// yes it takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Going {
    /// When the last ask went.
    asked: Option<u64>,
    /// Whether a yes was taken: the group is done.
    done: bool,
    /// The index the yes taken named.
    index: u64,
    /// How many yeses were dropped (health).
    dropped: u32,
}

impl Going {
    /// A group not asked yet.
    #[must_use]
    pub fn new() -> Going {
        Going::default()
    }

    /// Whether to send the leader an ask at `now`: none sent yet, or the
    /// last `again_ms` ago with no yes.
    pub fn ask(&mut self, now: u64, again_ms: u64) -> bool {
        let _ = (now, again_ms);
        false
    }

    /// The leader's yes naming `index`, while this copy's log ends at
    /// `last`: whether the group is done (`clean-stop.2`).
    pub fn yes(&mut self, index: u64, last: u64) -> bool {
        let _ = (index, last);
        false
    }

    /// At each report, while this copy's log ends at `last`: whether the
    /// group is still done. A done group whose log has grown past the yes's
    /// index drops the yes and asks again at once (`clean-stop.2`).
    pub fn kept(&mut self, last: u64) -> bool {
        let _ = last;
        self.done
    }

    /// Whether the group is done.
    #[must_use]
    pub fn done(&self) -> bool {
        self.done
    }

    /// How many yeses it dropped, its log past their index.
    #[must_use]
    pub fn dropped(&self) -> u32 {
        self.dropped
    }
}
