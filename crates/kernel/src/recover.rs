//! The recover command, the kernel's half (spec/HEAL.md 2.15, "As built in
//! the kernel"): for a group that has lost its majority for good, which log
//! it restarts from, what the operator is told may be lost, when it
//! refuses, and the incarnation fence that keeps old and new copies apart.
//!
//! - [`Recover`]: one a recovery, on the server the operator asks. It asks
//!   each copy of the old config, voters and learners, for its log
//!   ([`Log`]: term, commit, last index and term runs) and, once every copy
//!   has answered or `election.ms` has passed, gives its outcome once
//!   ([`Outcome`]): a refusal naming a voter that still answers
//!   (`recover.2`), the listing (`recover.1`), and without `{ list }` the
//!   restart on the copies that answered, from the log the known order
//!   picks (`recover.3`), at the incarnation one up (`meta-directory.2`).
//! - [`Fence`]: one a copy. A Raft frame of the copy's own incarnation is
//!   kept at one compare; one below is dropped (`meta-directory.2`); one
//!   above, or a higher incarnation the home table names for the copy's
//!   group, restarts the copy as a new one (`meta-directory.3`). From the
//!   copy's answer to a recovery's outcome it holds, and Raft steps none
//!   of its own frames; its forced config raises it.
//! - [`check`]: a resource check's incarnation against the server's home
//!   incarnation ([`home_incarnation`]: its home copy's, else its home
//!   table's); a failed one is answered `wrong-cluster` naming it (the
//!   recovery model's second change, `meta-directory.7`).
//! - [`Push`]: one a resource on a server. It keeps the incarnation each
//!   live link's check last passed at and names the links to send a hint
//!   with the check on: a new one at once, and each passed below the home
//!   incarnation when it rises (the model's first change, `.7`).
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
use core::cmp::Reverse;

use rule::rule;
use wire::num::{ix64, len64};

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
    /// From a peer the recovery did not ask: dropped.
    Stranger,
    /// A second from that copy: dropped.
    Twice,
    /// One that does not hold together ([`Log`]): dropped.
    Bad,
    /// One after the outcome: dropped.
    Late,
}

/// Answers dropped, by why.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// From a peer not asked.
    pub strangers: u64,
    /// A second from one copy.
    pub twice: u64,
    /// Not holding together.
    pub bad: u64,
    /// After the outcome.
    pub late: u64,
}

/// What [`Recover::look`] gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Not yet: a copy asked has not answered and `election.ms` has not
    /// passed.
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
    /// Its learners: the answering learners, rising. A learner's answer
    /// counts as a voter's in the pick and the listing.
    pub learners: Vec<u64>,
    /// Each kept copy's last index that agrees with the picked log: the
    /// config's in its order, then the learners'.
    pub agree: Vec<u64>,
    /// The restarted group's incarnation (`meta-directory.2`).
    pub incarnation: u64,
    /// Its first term: the highest an answering copy holds (`recover.3`).
    pub term: u64,
    /// The picked log's first index: its snapshot's, or 1 with none.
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
            learners: Vec::new(),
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
        self.learners.clear();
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
        cap(&self.lost) + cap(&self.config) + cap(&self.learners) + cap(&self.agree)
    }
}

/// One copy's place: its answer, once it comes, its runs' span in the
/// shared list, and the listing's next run of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Slot {
    answered: bool,
    term: u64,
    commit: u64,
    last: u64,
    from: u64,
    to: u64,
    next: u64,
}

/// One recovery of a group (HEAL 2.15).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recover {
    group: u16,
    incarnation: u64,
    wait_ms: u64,
    list: bool,
    asked: u64,
    /// The copies asked: the voters in the config's order, then the
    /// learners.
    peers: Vec<u64>,
    /// How many of `peers` are voters.
    voters: u64,
    slots: Vec<Slot>,
    runs: Vec<Run>,
    agrees: Vec<u64>,
    said: bool,
    counts: Counts,
}

impl Recover {
    /// A recovery of `group` at `incarnation`, whose old config's voters
    /// are `voters` in the config's order, asked at `now` with `election.ms`
    /// as `wait_ms`; `list` is the call's `{ list }`. Its `learners` are
    /// asked too (HEAL 2.15, "The command").
    #[must_use]
    pub fn new(
        group: u16,
        incarnation: u64,
        voters: &[u64],
        learners: &[u64],
        wait_ms: u64,
        list: bool,
        now: u64,
    ) -> Recover {
        let learners: &[u64] = rule!("recover.3", learners, off = &[]);
        let mut peers = voters.to_vec();
        peers.extend_from_slice(learners);
        let mut slots = Vec::new();
        slots.resize(peers.len(), Slot::default());
        Recover {
            group,
            incarnation,
            wait_ms,
            list,
            asked: now,
            peers,
            voters: len64(voters),
            slots,
            runs: Vec::new(),
            agrees: Vec::new(),
            said: false,
            counts: Counts::default(),
        }
    }

    /// The group.
    #[must_use]
    pub const fn group(&self) -> u16 {
        self.group
    }

    /// The copies to ask for their logs, this server's own among them if
    /// it holds one: the voters in the config's order, then the learners.
    #[must_use]
    pub fn asked(&self) -> &[u64] {
        &self.peers
    }

    /// Answers dropped so far.
    #[must_use]
    pub const fn counts(&self) -> Counts {
        self.counts
    }

    /// When the outcome is due though a copy has not answered, or
    /// [`NEVER`] once given.
    #[must_use]
    pub const fn due(&self) -> u64 {
        if self.said {
            NEVER
        } else {
            self.asked.saturating_add(self.wait_ms)
        }
    }

    /// `from`'s answer, kept once if `from` was asked and it holds
    /// together.
    pub fn answered(&mut self, from: u64, log: &Log<'_>) -> Taken {
        let Some(k) = self.peers.iter().position(|&v| v == from) else {
            self.counts.strangers += 1;
            return Taken::Stranger;
        };
        let taken = if self.said {
            Taken::Late
        } else if self.slots[k].answered {
            Taken::Twice
        } else if !holds(log) {
            Taken::Bad
        } else {
            let at = len64(&self.runs);
            self.runs.extend_from_slice(log.runs);
            let to = len64(&self.runs);
            self.slots[k] =
                Slot { answered: true, term: log.term, commit: log.commit, last: log.last, from: at, to, next: to };
            return Taken::Kept;
        };
        let c = &mut self.counts;
        *match taken {
            Taken::Late => &mut c.late,
            Taken::Twice => &mut c.twice,
            _ => &mut c.bad,
        } += 1;
        taken
    }

    /// The outcome at `now`, once: `heard` is each voter's last ping time,
    /// in the voters' order, [`NEVER`] for none. A time missing from it
    /// counts as `now`, the stricter side; Node gives `now` for its own
    /// copy, which has no ping time (HEAL 2.15, "The refusal").
    pub fn look(&mut self, now: u64, heard: &[u64], fx: &mut Fx) -> Outcome {
        if self.said {
            return Outcome::Said;
        }
        if now < self.due() && self.slots.iter().any(|s| !s.answered) {
            return Outcome::Wait;
        }
        self.said = true;
        fx.clear();
        for (k, s) in self.slots[..ix64(self.voters)].iter().enumerate() {
            let at = heard.get(k).copied().unwrap_or(now);
            // HEAL 2.15: a voter heard within `election.ms` still answers.
            if !s.answered && rule!("recover.2", at != NEVER && now.saturating_sub(at) < self.wait_ms, off = false) {
                return Outcome::Refused { voter: self.peers[k] };
            }
        }
        // Learners alone make no config.
        if !self.slots[..ix64(self.voters)].iter().any(|s| s.answered) {
            return Outcome::Empty;
        }
        let Some((p, past)) = self.pick() else {
            return Outcome::Empty;
        };
        fx.pick = self.peers[ix64(p)];
        fx.past = past;
        self.agrees.clear();
        for k in 0..len64(&self.slots) {
            let a = self.agree(k, p);
            self.agrees.push(a);
        }
        rule!("recover.1", {
            self.list(p, fx);
        });
        if self.list {
            return Outcome::Listed;
        }
        let pick = self.slots[ix64(p)];
        for (k, (s, &v)) in self.slots.iter().zip(&self.peers).enumerate() {
            if s.answered && k < ix64(self.voters) {
                fx.config.push(v);
            } else if s.answered {
                fx.learners.push(v);
            }
        }
        fx.config.sort_unstable();
        fx.learners.sort_unstable();
        for v in fx.config.iter().chain(&fx.learners) {
            let k = self.peers.iter().position(|w| w == v).unwrap_or_default();
            fx.agree.push(self.agrees[k]);
        }
        fx.incarnation = rule!("meta-directory.2", self.incarnation + 1, off = self.incarnation);
        let top = self.slots.iter().filter(|s| s.answered).map(|s| s.term).max().unwrap_or(pick.term);
        fx.term = rule!("recover.3", top, off = pick.term);
        fx.first = first(self.runs_of(p));
        fx.last = pick.last;
        Outcome::Restart
    }

    fn runs_of(&self, k: u64) -> &[Run] {
        let s = &self.slots[ix64(k)];
        &self.runs[ix64(s.from)..ix64(s.to)]
    }

    /// The known order's pick (HEAL 2.15, "Which log"), by its place in
    /// the copies asked, with the highest commit an answering copy knows;
    /// none with no answer.
    fn pick(&self) -> Option<(u64, u64)> {
        let mut known: Option<(u64, u64)> = None;
        for k in 0..len64(&self.slots) {
            let s = &self.slots[ix64(k)];
            if s.answered && known.is_none_or(|(c, _)| s.commit > c) {
                known = Some((s.commit, k));
            }
        }
        let (commit, knower) = known?;
        let at = if commit == 0 { 0 } else { term_at(self.runs_of(knower), commit) };
        let mut best: Option<((u64, u64), u64, u64)> = None;
        for k in 0..len64(&self.slots) {
            let s = &self.slots[ix64(k)];
            let runs = self.runs_of(k);
            // Log matching: a log whose entry at the highest known commit
            // has the knower's term holds every entry known committed.
            if !s.answered
                || !rule!("recover.3", commit == 0 || (s.last >= commit && term_at(runs, commit) == at), off = true)
            {
                continue;
            }
            let key = rule!("recover.3", (runs.last().map_or(0, |r| r.term), s.last), off = (0, s.last));
            let peer = self.peers[ix64(k)];
            if best.is_none_or(|(b, bp, _)| key > b || (key == b && peer < bp)) {
                best = Some((key, peer, k));
            }
        }
        best.map(|(_, _, k)| (k, commit))
    }

    /// Copy `x`'s last index that agrees with the pick `p`. Agreement is a
    /// prefix (log matching), so it is a search over the indices both logs
    /// show; below either's first index, `x` agrees up to its own commit,
    /// which the pick holds.
    fn agree(&self, x: u64, p: u64) -> u64 {
        let (sx, sp) = (&self.slots[ix64(x)], &self.slots[ix64(p)]);
        if x == p || !sx.answered {
            return if x == p { sp.last } else { 0 };
        }
        let (rx, rp) = (self.runs_of(x), self.runs_of(p));
        let top = sx.last.min(sp.last);
        let low = sx.commit.min(top);
        let start = low.max(first(rx)).max(first(rp));
        if start > top {
            return low;
        }
        let same = |i: u64| term_at(rx, i) == term_at(rp, i);
        if !same(start) {
            return if start > low { low } else { start - 1 };
        }
        let (mut a, mut b) = (start, top);
        while a < b {
            let mid = a + (b - a).div_ceil(2);
            if same(mid) {
                a = mid;
            } else {
                b = mid - 1;
            }
        }
        a
    }

    /// The listing's writes (`recover.1`): each answering copy's entries
    /// past its agreement, each entry once, by term and then index, each
    /// span held whole by its holder. Each copy's runs rise in term, so the
    /// spans come from them merged, the least first, with no list sorted.
    fn list(&mut self, p: u64, fx: &mut Fx) {
        for k in 0..len64(&self.slots) {
            let a = self.agrees[ix64(k)];
            let s = &mut self.slots[ix64(k)];
            s.next = if k == p || !s.answered || a >= s.last {
                s.to
            } else {
                let runs = &self.runs[ix64(s.from)..ix64(s.to)];
                s.from + len64(&runs[..runs.partition_point(|r| r.first <= a + 1)]).saturating_sub(1)
            };
        }
        let (mut term, mut end) = (0, 0);
        loop {
            let mut least: Option<(Lost, u64)> = None;
            for k in 0..len64(&self.slots) {
                let Some(l) = self.span(k) else { continue };
                if least.is_none_or(|(b, _)| (l.term, l.from, Reverse(l.to)) < (b.term, b.from, Reverse(b.to))) {
                    least = Some((l, k));
                }
            }
            let Some((l, k)) = least else { break };
            self.slots[ix64(k)].next += 1;
            if l.term != term {
                (term, end) = (l.term, 0);
            }
            if l.to > end {
                fx.lost.push(Lost { from: l.from.max(end + 1), ..l });
                end = l.to;
            }
        }
    }

    /// Copy `k`'s next span past its agreement, if any.
    fn span(&self, k: u64) -> Option<Lost> {
        let s = &self.slots[ix64(k)];
        if s.next >= s.to {
            return None;
        }
        let r = self.runs[ix64(s.next)];
        let to = if s.next + 1 < s.to { self.runs[ix64(s.next + 1)].first - 1 } else { s.last };
        let from = r.first.max(self.agrees[ix64(k)] + 1);
        Some(Lost { from, to, term: r.term, holder: self.peers[ix64(k)] })
    }

    /// The room its lists hold, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.peers) + cap(&self.slots) + cap(&self.runs) + cap(&self.agrees)
    }
}

/// Whether an answer holds together ([`Log`]).
fn holds(log: &Log<'_>) -> bool {
    let (Some(head), Some(tail)) = (log.runs.first(), log.runs.last()) else {
        return log.last == 0 && log.commit == 0;
    };
    let rising = log.runs.windows(2).all(|w| w[0].first < w[1].first && w[0].term < w[1].term);
    rising
        && head.first >= 1
        && head.first <= log.commit.max(1)
        && log.commit <= log.last
        && tail.first <= log.last
        && tail.term <= log.term
}

/// A log's first index, 1 for an empty one.
fn first(runs: &[Run]) -> u64 {
    runs.first().map_or(1, |r| r.first)
}

/// The term of entry `i`, which the runs show.
fn term_at(runs: &[Run], i: u64) -> u64 {
    let at = runs.partition_point(|r| r.first <= i);
    runs[at - 1].term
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
    /// Its own incarnation while the copy holds for a recovery's outcome:
    /// not stepped, so the copy's answer stays true (HEAL 2.15).
    Hold,
}

/// A copy's incarnation fence (HEAL 2.15, "Old and new copies never mix
/// messages").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fence {
    /// The incarnation a frame must name for Raft to step it at one
    /// compare: the copy's own, or [`NEVER`] while it holds, so that its
    /// own frames take the cold path too. No incarnation reaches `NEVER`:
    /// each recovery raises it by one.
    keep: u64,
    incarnation: u64,
    dropped: u64,
}

impl Fence {
    /// The fence of a copy at `incarnation`: at its open, its last recover
    /// record's, applied or not.
    #[must_use]
    pub const fn new(incarnation: u64) -> Fence {
        Fence { keep: incarnation, incarnation, dropped: 0 }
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

    /// A frame of `incarnation`: one compare when it is the copy's own and
    /// the copy does not hold.
    #[inline]
    pub fn frame(&mut self, incarnation: u64) -> Frame {
        if incarnation == self.keep {
            Frame::Keep
        } else {
            self.other(incarnation)
        }
    }

    #[cold]
    fn other(&mut self, incarnation: u64) -> Frame {
        if rule!("meta-directory.2", incarnation < self.incarnation, off = false) {
            self.dropped += 1;
            return Frame::Drop;
        }
        if self.home(incarnation) {
            return Frame::Restart;
        }
        if incarnation == self.incarnation {
            Frame::Hold
        } else {
            Frame::Keep
        }
    }

    /// The home table names `incarnation` for the copy's group: whether
    /// the copy restarts.
    #[must_use]
    pub fn home(&self, incarnation: u64) -> bool {
        rule!("meta-directory.3", incarnation > self.incarnation, off = false)
    }

    /// The copy answered a recovery's ask: it holds until the outcome,
    /// stepping none of its own frames and proposing nothing, so an old
    /// leader cannot make its answer, the listing and its agreement stale
    /// (HEAL 2.15).
    pub fn hold(&mut self) {
        self.keep = rule!("recover.3", NEVER, off = self.incarnation);
    }

    /// Whether the copy holds: Node proposes nothing for it.
    #[must_use]
    pub const fn held(&self) -> bool {
        self.keep != self.incarnation
    }

    /// The recovery's outcome does not keep the copy: the hold ends.
    pub fn release(&mut self) {
        self.keep = self.incarnation;
    }

    /// A recovery's restart at `incarnation` keeps the copy: whether its
    /// forced config is taken. Only a held copy takes one, above its own
    /// incarnation, since a log that moved after its answer is not the one
    /// the agreement read. The fence then rises to it and the hold ends,
    /// before the copy steps any frame: its recover record need not be
    /// committed, so the record's apply would come too late, as an old
    /// leader's frame stepped first could replace it.
    pub fn kept(&mut self, incarnation: u64) -> bool {
        if !self.held() || incarnation <= self.incarnation {
            return false;
        }
        self.incarnation = incarnation;
        self.keep = incarnation;
        true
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

/// The home incarnation a server says on a check and pushes: its home
/// copy's fence's, or with no home copy its home table's record of the home
/// group (SHAPES 7.5 field 13; the model's `Hinc`). With 0 there, its checks
/// would be first contacts, which pass at every old copy.
#[must_use]
pub fn home_incarnation(copy: Option<&Fence>, table: u64) -> u64 {
    copy.map_or(rule!("meta-directory.7", table, off = 0), Fence::incarnation)
}

/// A check that names `asked` at a server whose home incarnation is `home`.
#[must_use]
pub fn check(asked: u64, home: u64) -> Check {
    if asked == 0 || asked == home {
        return Check::Pass;
    }
    // The model's second change: the answer names the server's (field 13).
    let named = rule!("meta-directory.7", home, off = 0);
    if asked < home {
        Check::Older { home: named }
    } else if rule!("meta-directory.3", asked > home, off = false) {
        Check::Newer { home: named }
    } else {
        Check::Pass
    }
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

    /// `link` is up at home incarnation `home`: its check has passed at 0,
    /// so while `home` is above 0 it is named in `out` at once, to send a
    /// hint with the check on, as [`Push::rose`] names a link. Waiting for
    /// a resource's first ask, an old copy on a link no resource asks on
    /// would never be told (the model's `PushNow`).
    pub fn up(&mut self, link: u32, home: u64, out: &mut Vec<u32>) {
        match self.links.binary_search_by_key(&link, |l| l.0) {
            Ok(at) => self.links[at].1 = 0,
            Err(at) => self.links.insert(at, (link, 0)),
        }
        if rule!("meta-directory.7", home > 0, off = false) {
            out.push(link);
        }
    }

    /// `link`'s check passed at `incarnation`.
    pub fn passed(&mut self, link: u32, incarnation: u64) {
        if let Ok(at) = self.links.binary_search_by_key(&link, |l| l.0) {
            self.links[at].1 = incarnation;
        }
    }

    /// `link` is down.
    pub fn down(&mut self, link: u32) {
        if let Ok(at) = self.links.binary_search_by_key(&link, |l| l.0) {
            self.links.remove(at);
        }
    }

    /// The home incarnation is now `home`: the links whose check passed
    /// below it, rising, each to send a hint with the check on (`ASK` kind
    /// 5).
    pub fn rose(&self, home: u64, out: &mut Vec<u32>) {
        rule!("meta-directory.7", {
            for &(link, at) in &self.links {
                if at < home {
                    out.push(link);
                }
            }
        });
    }

    /// The room its list holds, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        crate::tally::cap(&self.links)
    }
}
