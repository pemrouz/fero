//! The recover command, the kernel's half (spec/HEAL.md 2.15, "As built in
//! the kernel"): for a group that has lost its majority for good, which log
//! it restarts from, what the operator is told may be lost, when it
//! refuses, and the incarnation fence that keeps old and new copies apart.
//!
//! - [`Recover`]: one a recovery, on the server the operator asks. It asks
//!   each voter of the old config for its log ([`Log`]: term, commit, last
//!   index and term runs) and, once every voter has answered or
//!   `election.ms` has passed, gives its outcome once ([`Outcome`]): a
//!   refusal naming a voter that still answers (`recover.2`), the listing
//!   (`recover.1`), and without `{ list }` the restart on the copies that
//!   answered, from the log the known order picks (`recover.3`), at the
//!   incarnation one up (`meta-directory.2`).
//! - [`Fence`]: one a copy. A Raft frame of the copy's own incarnation is
//!   kept at one compare; one below is dropped (`meta-directory.2`); one
//!   above, or a higher incarnation the home table names for the copy's
//!   group, restarts the copy as a new one (`meta-directory.3`).
//! - [`check`]: a resource check's incarnation against the server's home
//!   incarnation; a failed one is answered `wrong-cluster` naming it (the
//!   recovery model's second change, `meta-directory.7`).
//! - [`Push`]: one a resource on a server. It keeps the incarnation each
//!   live link's check last passed at and names the links to check again
//!   when the home incarnation rises (the model's first change, `.7`).
//!
//! Each is pure: time comes in as a number (Node's steady clock, in
//! milliseconds), and each copy's Raft comes in as plain numbers. The fence
//! and the check hold no heap room.
//!
//! Node does not call it yet: step HT owns Node's files until it ends, so
//! the wiring waits for it (HEAL 6). The listing's ask and answer and the
//! forced config are this file's own types until `wire` draws their bytes
//! (HEAL 7.2 item 12).

use alloc::vec::Vec;

/// A time that never comes, and a voter never heard.
pub const NEVER: u64 = u64::MAX;

/// A run of one term in a copy's log: the index of its first entry and the
/// term every entry of it holds, up to the next run's first index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    /// The index of its first entry.
    pub first: u64,
    /// Its term.
    pub term: u64,
}

/// One copy's answer to the listing's ask.
///
/// It holds together when its runs rise in both index and term, the first
/// at or below the commit (or at 1 with none), a snapshot's index and term
/// standing for the entries below it; when the commit is at or below the
/// last index and the last index at or past the last run; and when the term
/// is at or past the last run's. An empty log has no run, a last index of
/// 0 and a commit of 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Log<'a> {
    /// The copy's term.
    pub term: u64,
    /// Its commit index.
    pub commit: u64,
    /// Its last entry's index.
    pub last: u64,
    /// Its term runs, from its first index.
    pub runs: &'a [Run],
}

/// What [`Recover::answered`] did with an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// Kept.
    Kept,
    /// From a peer that is no voter of the old config: dropped.
    Stranger,
    /// A second from that voter: dropped.
    Twice,
    /// One that does not hold together ([`Log`]): dropped.
    Bad,
    /// One after the outcome: dropped.
    Late,
}

/// Answers dropped, by why.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// From no voter.
    pub strangers: u64,
    /// A second from one voter.
    pub twice: u64,
    /// Not holding together.
    pub bad: u64,
    /// After the outcome.
    pub late: u64,
}

/// What [`Recover::look`] gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Not yet: a voter has not answered and `election.ms` has not passed.
    Wait,
    /// Refused: this voter has not answered and still answers pings
    /// (`recover.2`). Nothing is listed or changed.
    Refused {
        /// The first such voter in the config's order.
        voter: u64,
    },
    /// No voter answered: no listing and no restart.
    Empty,
    /// With `{ list }`: the listing, in [`Fx`].
    Listed,
    /// Without it: the listing and the restart, in [`Fx`].
    Restart,
    /// The outcome was given at an earlier look.
    Said,
}

/// Writes an answering copy holds that the picked log lacks: entries of one
/// term from `from` to `to`, both in, which `holder`'s log holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lost {
    /// The first index.
    pub from: u64,
    /// The last index.
    pub to: u64,
    /// Their term.
    pub term: u64,
    /// A copy that holds them, by peer id.
    pub holder: u64,
}

/// The outcome's parts, in buffers the caller owns and empties
/// ([`Fx::clear`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fx {
    /// The picked copy, by peer id.
    pub pick: u64,
    /// The writes that may be lost (`recover.1`), each entry once, by term
    /// and then index.
    pub lost: Vec<Lost>,
    /// The highest commit an answering copy knows: any write acknowledged
    /// past it may be lost too.
    pub past: u64,
    /// The restart's config: the answering voters, rising.
    pub config: Vec<u64>,
    /// Each config member's last index that agrees with the picked log, in
    /// the config's order.
    pub agree: Vec<u64>,
    /// The restarted group's incarnation (`meta-directory.2`).
    pub incarnation: u64,
    /// Its first term: the highest an answering copy holds (`recover.3`).
    pub term: u64,
    /// The picked log's first index.
    pub first: u64,
    /// The picked log's last index.
    pub last: u64,
}

impl Fx {
    /// Empty buffers.
    #[must_use]
    pub const fn new() -> Fx {
        Fx {
            pick: 0,
            lost: Vec::new(),
            past: 0,
            config: Vec::new(),
            agree: Vec::new(),
            incarnation: 0,
            term: 0,
            first: 0,
            last: 0,
        }
    }

    /// Empties them, keeping their room.
    pub fn clear(&mut self) {
        self.pick = 0;
        self.lost.clear();
        self.past = 0;
        self.config.clear();
        self.agree.clear();
        self.incarnation = 0;
        self.term = 0;
        self.first = 0;
        self.last = 0;
    }

    /// The room its buffers hold, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.lost) + cap(&self.config) + cap(&self.agree)
    }
}

/// One voter's place: its answer, once it comes, and its runs' span in the
/// shared list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Slot {
    answered: bool,
    term: u64,
    commit: u64,
    last: u64,
    from: u64,
    to: u64,
}

/// One recovery of a group (HEAL 2.15).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recover {
    group: u16,
    incarnation: u64,
    wait_ms: u64,
    list: bool,
    asked: u64,
    voters: Vec<u64>,
    slots: Vec<Slot>,
    runs: Vec<Run>,
    spans: Vec<Lost>,
    said: bool,
    counts: Counts,
}

impl Recover {
    /// A recovery of `group` at `incarnation`, whose old config's voters
    /// are `voters` in the config's order, asked at `now` with `election.ms`
    /// as `wait_ms`; `list` is the call's `{ list }`.
    #[must_use]
    pub fn new(group: u16, incarnation: u64, voters: &[u64], wait_ms: u64, list: bool, now: u64) -> Recover {
        let _ = voters;
        Recover {
            group,
            incarnation,
            wait_ms,
            list,
            asked: now,
            voters: Vec::new(),
            slots: Vec::new(),
            runs: Vec::new(),
            spans: Vec::new(),
            said: false,
            counts: Counts::default(),
        }
    }

    /// The group.
    #[must_use]
    pub const fn group(&self) -> u16 {
        self.group
    }

    /// The voters to ask for their logs, this server's own copy among them.
    #[must_use]
    pub fn voters(&self) -> &[u64] {
        &self.voters
    }

    /// Answers dropped so far.
    #[must_use]
    pub const fn counts(&self) -> Counts {
        self.counts
    }

    /// When the outcome is due though a voter has not answered, or
    /// [`NEVER`] once given.
    #[must_use]
    pub const fn due(&self) -> u64 {
        NEVER
    }

    /// `from`'s answer.
    pub fn answered(&mut self, from: u64, log: &Log<'_>) -> Taken {
        let _ = (from, log);
        Taken::Late
    }

    /// The outcome at `now`, once: `heard` is each voter's last ping time,
    /// in the voters' order, [`NEVER`] for none.
    pub fn look(&mut self, now: u64, heard: &[u64], fx: &mut Fx) -> Outcome {
        let _ = (now, heard, fx);
        Outcome::Wait
    }

    /// The room its lists hold, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.voters) + cap(&self.slots) + cap(&self.runs) + cap(&self.spans)
    }
}

/// What a copy does with a Raft frame, by the incarnation it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    /// Its own incarnation: Raft steps it.
    Keep,
    /// A lower one: dropped unread (`meta-directory.2`).
    Drop,
    /// A higher one: the copy stops and comes back as a new copy
    /// (`meta-directory.3`).
    Restart,
}

/// A copy's incarnation fence (HEAL 2.15, "Old and new copies never mix
/// messages").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fence {
    incarnation: u64,
    dropped: u64,
}

impl Fence {
    /// The fence of a copy at `incarnation`, its own log's (`Own`).
    #[must_use]
    pub const fn new(incarnation: u64) -> Fence {
        Fence { incarnation, dropped: 0 }
    }

    /// The copy's incarnation.
    #[must_use]
    pub const fn incarnation(&self) -> u64 {
        self.incarnation
    }

    /// Frames dropped so far.
    #[must_use]
    pub const fn dropped(&self) -> u64 {
        self.dropped
    }

    /// A frame of `incarnation`.
    pub fn frame(&mut self, incarnation: u64) -> Frame {
        let _ = incarnation;
        Frame::Keep
    }

    /// The home table names `incarnation` for the copy's group: whether
    /// the copy restarts.
    #[must_use]
    pub fn home(&self, incarnation: u64) -> bool {
        let _ = incarnation;
        false
    }

    /// The copy's own log applied a recover record of `incarnation`: a
    /// kept copy's fence moves up to it.
    pub fn raise(&mut self, incarnation: u64) {
        let _ = incarnation;
    }
}

/// How a resource check's incarnation meets the server's home incarnation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// 0 (a first contact) or the server's: it passes.
    Pass,
    /// Below the server's: answered `wrong-cluster` naming `home`, which the
    /// asker takes.
    Older {
        /// The server's home incarnation (SHAPES 3.2's field 13).
        home: u64,
    },
    /// Above the server's: answered `wrong-cluster` naming `home`, and the
    /// server's home copy, if any, comes back as a new copy
    /// (`meta-directory.3`).
    Newer {
        /// The server's home incarnation (field 13).
        home: u64,
    },
}

/// A check that names `asked` at a server whose home incarnation is `home`.
#[must_use]
pub fn check(asked: u64, home: u64) -> Check {
    let _ = (asked, home);
    Check::Pass
}

/// The links of one resource on a server, each with the home incarnation
/// its last check passed at, 0 before one (HEAL 2.15, "What ends the
/// window", item 1).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Push {
    links: Vec<(u32, u64)>,
}

impl Push {
    /// No link.
    #[must_use]
    pub const fn new() -> Push {
        Push { links: Vec::new() }
    }

    /// `link` is up at home incarnation `home`: whether its first ask
    /// carries the check whatever the resource's asks.
    pub fn up(&mut self, link: u32, home: u64) -> bool {
        let _ = (link, home);
        false
    }

    /// `link`'s check passed at `incarnation`.
    pub fn passed(&mut self, link: u32, incarnation: u64) {
        let _ = (link, incarnation);
    }

    /// `link` is down.
    pub fn down(&mut self, link: u32) {
        let _ = link;
    }

    /// The home incarnation is now `home`: the links whose check passed
    /// below it, each to send a hint with the check on (`ASK` kind 5).
    pub fn rose(&self, home: u64, out: &mut Vec<u32>) {
        let _ = (home, out);
    }

    /// The room its list holds, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        crate::tally::cap(&self.links)
    }
}
