//! A clean stop, a drain and a leave, the kernel's half (spec/HEAL.md 2.7,
//! "As built in the kernel").
//!
//! - [`Stop`]: one a process, on the front thread, which sends the pings:
//!   the stop's kind, its due time (`leave.ms` after it was asked), whether
//!   a ping has said it, and each kernel thread's last [`Report`]. It gives
//!   the ping's flags, whether the threads' parts may start, whether the
//!   server takes a new ask, and the exit.
//! - Each group's part, on the thread that holds it: [`free`], whether a
//!   draining follower may go; [`carried`], whether a hand-over can still
//!   finish a leave's group, and [`keeps`], whether the group keeps a
//!   leave waiting past `leave.ms`, each also by the voters' row numbers
//!   ([`free_rows`], [`carried_rows`], [`keeps_rows`]), which look up no
//!   peer id; [`Going`], a leaver's ask of the group's leader, the yes
//!   it takes and its copy's hold; and in `heal.rs`, the stopping leader's
//!   hand-over and the leader's side of a leave, at the reads of this
//!   file's functions, so every marker sits here.
//!
//! It is pure state: the time and every fact come in as numbers, so a life
//! replays from its inputs. Node does not call it yet (HEAL 6, "Owed to
//! Node and the front"), nor sends kind 23's forms 22 and 23.

use alloc::vec::Vec;

use rule::rule;
use wire::num::{ix, len64};

use crate::members::{Machine, Machines, DRAINED, DRAINING, RETIRING};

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

/// The dials of a leave at a group's leader, from Node: one copy a
/// thread, handed in with each `LEAVE` ask (`Heal::leave`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dials {
    /// `leave.ms`: from a leave's first ask, how long its leader waits
    /// before it removes a dead voter for it (`clean-stop.5`).
    pub leave_ms: u64,
}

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
    /// Of `held`, those that keep a leave waiting past `leave.ms`
    /// ([`keeps`]).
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
    /// `moved`, naming by peer id the server to go to: the hand-over's
    /// target, or else the group's leader.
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
        Stop {
            kind,
            due: now.saturating_add(leave_ms),
            said: false,
            reports: alloc::vec![None; ix(threads)],
            sum: Report::default(),
            unheard: threads,
        }
    }

    /// Its kind.
    #[must_use]
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// A ping with [`Stop::flags`] has gone out.
    pub fn said(&mut self) {
        self.said = true;
    }

    /// The flags each ping says of this server: draining for a drain,
    /// retiring for a leave, and drained once a ping has said it and no
    /// thread has an ask out or a call running (HEAL 2.7, "A whole project
    /// stops at once").
    #[must_use]
    pub fn flags(&self) -> u8 {
        let flag = match self.kind {
            Kind::Drain => DRAINING,
            Kind::Leave => RETIRING,
        };
        let quiet = self.said && self.unheard == 0 && self.sum.asks == 0 && self.sum.calls == 0;
        if quiet {
            flag | DRAINED
        } else {
            flag
        }
    }

    /// Whether the threads' parts may start: `meta-members.1`, a leaving
    /// server says retiring first, in its pings, before anything else.
    /// Off, they start at once.
    #[must_use]
    pub fn goes(&self) -> bool {
        rule!("meta-members.1", self.said, off = true)
    }

    /// Whether the server takes a new ask from a client: not once a ping
    /// has said it stops (HEAL 2.7, "Calls are not cut off").
    #[must_use]
    pub fn takes(&self) -> bool {
        !self.said
    }

    /// Thread `thread` reports `r`: its last report is replaced, and the
    /// sum moved by the difference, so a report costs the same however
    /// many threads there are.
    pub fn told(&mut self, thread: u32, r: Report) {
        let Some(slot) = self.reports.get_mut(ix(thread)) else { return };
        let old = slot.replace(r);
        match old {
            Some(o) => {
                self.sum.asks = self.sum.asks - o.asks + r.asks;
                self.sum.calls = self.sum.calls - o.calls + r.calls;
                self.sum.held = self.sum.held - o.held + r.held;
                self.sum.carried = self.sum.carried - o.carried + r.carried;
            }
            None => {
                self.unheard -= 1;
                self.sum.asks += r.asks;
                self.sum.calls += r.calls;
                self.sum.held += r.held;
                self.sum.carried += r.carried;
            }
        }
    }

    /// The sum of the threads' last reports (health).
    #[must_use]
    pub fn waits(&self) -> Report {
        self.sum
    }

    /// Whether the due time has come at `now`: from then on a call still
    /// out ends `unknown` (HEAL 2.7, "Calls are not cut off"), so a leave
    /// that waits on waits on its groups alone.
    #[must_use]
    pub fn late(&self, now: u64) -> bool {
        now >= self.due
    }

    /// Whether to exit at `now`.
    #[must_use]
    pub fn exit(&self, now: u64) -> Exit {
        let r = self.sum;
        if self.unheard == 0 && r.asks == 0 && r.calls == 0 && r.held == 0 {
            return Exit::Clean;
        }
        if now < self.due {
            return Exit::Wait;
        }
        match self.kind {
            Kind::Drain => Exit::Due,
            // `clean-stop.3`, the clean-stop model's `CrashStop`: at
            // `leave.ms`, a leaver stops as a crash would once one group
            // it holds cannot be carried; it waits on only while every
            // group it holds keeps it ([`keeps`]). Off, it stops at
            // `leave.ms` whatever it holds.
            Kind::Leave if r.held > 0 && rule!("clean-stop.3", r.carried == r.held, off = false) => Exit::Wait,
            Kind::Leave => Exit::Due,
        }
    }
}

/// The answer to a new ask at a stopping server `me`, for a group whose
/// leader is `leader` and whose hand-over goes to `target` (0 for none).
#[must_use]
pub fn refusal(me: u64, leader: u64, target: u64) -> Refusal {
    if target != 0 {
        Refusal::Moved(target)
    } else if leader != 0 && leader != me {
        Refusal::Moved(leader)
    } else {
        Refusal::NoLeader
    }
}

/// Whether this server, `me`, following a group led by `leader` (0 for
/// none known) with voters `voters`, may go in a drain (`clean-stop.7`).
#[must_use]
pub fn free(me: u64, leader: u64, voters: &[u64], machines: &Machines) -> bool {
    if leader == 0 || leader == me {
        return true;
    }
    // The leader's row, found once, is read again for its own place in the
    // count.
    let lm = row(machines, leader);
    let others = voters.iter().filter(|&&v| v != me).map(|&v| if v == leader { lm } else { row(machines, v) });
    free_of(lm, len64(voters), others)
}

/// [`free`] with the group's leader and voters by their numbers in the
/// table of machines, as Node keeps them at each config change (a row's
/// number never changes), so it looks up no peer id: row 0 is this server,
/// `leader` is `None` while none is known, and a voter with no row is
/// given as `u32::MAX`, past any row.
#[must_use]
pub fn free_rows(leader: Option<u32>, voters: &[u32], machines: &Machines) -> bool {
    match leader {
        None | Some(0) => true,
        Some(l) => {
            free_of(machines.get(l), len64(voters), voters.iter().filter(|&&n| n != 0).map(|&n| machines.get(n)))
        }
    }
}

/// [`free`]'s count, over the leader's row and those of the voters but
/// this server, of `n` voters.
#[inline]
fn free_of<'a>(lm: Option<&Machine>, n: u64, others: impl Iterator<Item = Option<&'a Machine>>) -> bool {
    let Some(lm) = lm else { return true };
    if lm.says & DRAINED != 0 || lm.link.is_none() || lm.gone {
        return true;
    }
    // `clean-stop.7`: a draining follower stays while its leader may still
    // need it to commit, unless the voters other than it that neither say
    // draining nor are gone are a majority without it (the clean-stop
    // model's `keepmajority`). It waits on any leader, heard draining or
    // not, since pings lag. Off, it goes at once.
    rule!(
        "clean-stop.7",
        {
            let stay = others.filter(|m| m.is_some_and(|m| !m.gone && m.says & DRAINING == 0)).fold(0u64, |k, _| k + 1);
            stay * 2 > n
        },
        off = true
    )
}

/// Whether a hand-over can still finish a group with voters `voters` that
/// leaver `me` is in (the clean-stop model's `Carry`, `clean-stop.3`): the
/// voters it hears, itself among them only if it is one, are a majority,
/// and one of those it hears does not say retiring.
#[must_use]
pub fn carried(me: u64, voters: &[u64], machines: &Machines) -> bool {
    carried_of(len64(voters), voters.iter().map(|&v| if v == me { None } else { Some(row(machines, v)) }))
}

/// [`carried`] with the voters by their row numbers, as [`free_rows`].
#[must_use]
pub fn carried_rows(voters: &[u32], machines: &Machines) -> bool {
    carried_of(len64(voters), voters.iter().map(|&n| if n == 0 { None } else { Some(machines.get(n)) }))
}

/// [`carried`]'s count over `n` voters, each `None` for the leaver and
/// otherwise its row.
#[inline]
fn carried_of<'a>(n: u64, voters: impl Iterator<Item = Option<Option<&'a Machine>>>) -> bool {
    let (mut heard, mut stays) = (0u64, false);
    for v in voters {
        match v {
            None => heard += 1,
            Some(Some(m)) if m.link.is_some() && !m.gone => {
                heard += 1;
                stays |= m.says & RETIRING == 0;
            }
            Some(_) => {}
        }
    }
    stays && heard * 2 > n
}

/// Whether a group with voters `voters` that leaver `me` still holds keeps
/// it waiting past `leave.ms` (`clean-stop.3`): while it is [`carried`],
/// or while `me` is none of its voters, since nothing of the group then
/// waits on it and the clean-stop model's `CrashStop` reads only a group
/// the leaver is a voter of. A thread counts these in its report.
#[must_use]
pub fn keeps(me: u64, voters: &[u64], machines: &Machines) -> bool {
    !voters.contains(&me) || carried(me, voters, machines)
}

/// [`keeps`] with the voters by their row numbers, as [`free_rows`].
#[must_use]
pub fn keeps_rows(voters: &[u32], machines: &Machines) -> bool {
    !voters.contains(&0) || carried_rows(voters, machines)
}

/// Whether a leader `me` whose last appended config has voters `voters`
/// takes a write (`clean-stop.6`).
#[must_use]
pub fn writes(me: u64, voters: &[u64]) -> bool {
    // `clean-stop.6`: a leader that has appended its own removal takes no
    // new write. Off, it takes one.
    rule!("clean-stop.6", voters.contains(&me), off = true)
}

/// A leaver's part in one group: its ask of the group's leader, the yes
/// it takes, and its copy's hold.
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
    /// Whether its copy holds: from the first dropped yes it takes no
    /// entry past its log's end (HEAL 2.7).
    holds: bool,
    /// The commit index the held copy's appends last named.
    commit: u64,
    /// Since when an append has offered an entry past that commit index.
    since: Option<u64>,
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
        if self.done || self.asked.is_some_and(|at| now < at.saturating_add(again_ms)) {
            return false;
        }
        self.asked = Some(now);
        true
    }

    /// The leader's yes naming `index`, while this copy's log ends at
    /// `last`: whether the group is done (`clean-stop.2`).
    pub fn yes(&mut self, index: u64, last: u64) -> bool {
        self.index = index;
        self.done = true;
        self.kept(last)
    }

    /// At each report, while this copy's log ends at `last`: whether the
    /// group is still done. A done group whose log has grown past the yes's
    /// index drops the yes and asks again at once (`clean-stop.2`).
    pub fn kept(&mut self, last: u64) -> bool {
        // `clean-stop.2`, the clean-stop model's `goindex`: the leaver goes
        // only while its own copy holds no more than the index the yes
        // names, the least the voters left hold; a write it took after the
        // yes would leave with it. Off, any yes ends the group.
        if self.done && !rule!("clean-stop.2", last <= self.index, off = true) {
            self.done = false;
            self.asked = None;
            self.dropped += 1;
            self.holds = true;
            self.since = None;
        }
        self.done
    }

    /// Whether this copy takes the entries past its own log's end of an
    /// append from the leader at `now` that names the commit index
    /// `commit` and ends at `last` (HEAL 2.7). Node steps in each append
    /// that offers such entries and drops the append when told no, as a
    /// message lost. A copy that holds takes none, a yes taken or not,
    /// until the group cannot commit without it: the commit index has
    /// stood still for `again_ms` while an append offered an entry past
    /// it. It then takes them, and holds again at its next dropped yes.
    pub fn takes(&mut self, now: u64, again_ms: u64, commit: u64, last: u64) -> bool {
        if !self.holds {
            return true;
        }
        if commit != self.commit {
            self.commit = commit;
            self.since = None;
        }
        if last > commit {
            let since = self.since.unwrap_or(now);
            self.since = Some(since);
            if now >= since.saturating_add(again_ms) {
                self.holds = false;
                self.since = None;
                return true;
            }
        }
        // `clean-stop.2`, the clean-stop model's third reading: a held
        // copy takes no entry past its log's end, so under writes that
        // never stop the next yes names an index at or past it. Off, it
        // takes every append, and drops every yes.
        rule!("clean-stop.2", false, off = true)
    }

    /// Whether its copy holds.
    #[must_use]
    pub fn holds(&self) -> bool {
        self.holds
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

/// A machine's row by its peer id; none for no row.
fn row(machines: &Machines, peer: u64) -> Option<&Machine> {
    machines.server(peer).and_then(|n| machines.get(n))
}

/// What a leader's heal reads of a stop (HEAL 2.7), each at its marker.
pub(crate) mod sites {
    use rule::rule;

    use super::Kind;

    /// `clean-stop.7`: whether a stopping leader hands its group away now:
    /// once the group's calls at it have ended. Off, it never does.
    #[inline]
    pub(crate) fn hands_over(kind: Option<Kind>, calls: bool) -> bool {
        kind.is_some() && rule!("clean-stop.7", !calls, off = false)
    }

    /// `clean-stop.4`: whether a leaving only voter promotes a learner
    /// before it hands over. Off, it does not.
    #[inline]
    pub(crate) fn promotes_first(kind: Option<Kind>, voters: u64) -> bool {
        kind == Some(Kind::Leave) && voters == 1 && rule!("clean-stop.4", true, off = false)
    }

    /// `clean-stop.4`'s last part: whether a retiring leaver is removed
    /// from two voters. Off, it stays.
    #[inline]
    pub(crate) fn removes_from_two(voters: u64) -> bool {
        voters == 2 && rule!("clean-stop.4", true, off = false)
    }

    /// `clean-stop.1`: a retiring voter that no spare can replace stays in
    /// the config, absent. Off, it is removed.
    #[inline]
    pub(crate) fn stays() -> bool {
        rule!("clean-stop.1", true, off = false)
    }

    /// `clean-stop.5`: whether a dead voter is removed for a leave whose
    /// ask has waited unanswered past `leave.ms`. Off, never.
    #[inline]
    pub(crate) fn removes_dead(due: bool) -> bool {
        rule!("clean-stop.5", due, off = false)
    }

    /// `clean-stop.2` at the leader: whether every voter left that counts
    /// holds the commit index. Off, a yes is given without it.
    #[inline]
    pub(crate) fn holds(all: bool) -> bool {
        rule!("clean-stop.2", all, off = true)
    }
}
