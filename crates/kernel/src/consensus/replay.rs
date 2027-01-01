//! A restore's rows replayed (spec/SHELL.md 2.6; tape kind 6): the pieces
//! the journal's reader gives become each copy's log, its hard state and
//! the entries its group applies.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use raft::raftpb as pb;
use wire::num::ix;
use wire::snapshot::ReadHead;
use wire::tape::{Ends, Group};

use super::config::{self, Config};
use super::log::Log;
use super::peers::Gate;
use super::rows::{Row, RowBody};
use super::{CopyView, Drive, Key, Owned, Said};
use crate::node::IN;

/// A restore under way: its resource, whether a close dropped it, its
/// pieces still taken and passed over, the last chain number it reads,
/// the next chain number a piece must start at (none before the first),
/// and each group's state so far.
#[derive(Debug, Default)]
pub(super) struct Restoring {
    pub(super) resource: [u8; 16],
    pub(super) dropped: bool,
    pub(super) last: u64,
    pub(super) next: Option<u64>,
    pub(super) groups: [Replay; 2],
    /// Which groups this Node holds: both under `Threads::One`, one under
    /// `Threads::Group` (spec/SHELL.md 2.15).
    pub(super) held: [bool; 2],
    /// Under `Threads::Group`, the group restored: `last` is then an own
    /// number, and each piece holds that group's rows alone.
    pub(super) group: Option<u16>,
    /// Whether the home copy is gated ([`Gate`]).
    pub(super) gate: bool,
    /// Which groups were made while it ran, each made at its last piece
    /// ([`Drive::bootstrap`]).
    pub(super) made: [bool; 2],
    /// The last entry each group applied before its table was lost (`lost.rs`),
    /// 0 for one opened anew: none up to it is applied again.
    pub(super) floor: [u64; 2],
}

impl Restoring {
    /// Whether it restores `key`'s group.
    fn is(&self, key: Key) -> bool {
        self.resource == key.0 && self.held[ix(u32::from(key.1))]
    }
}

/// One group's state as its rows replay: the hard state, the highest any row
/// gave, the last entry applied and its term, and the
/// entries above it.
#[derive(Debug, Default)]
pub(super) struct Replay {
    term: u64,
    vote: u64,
    commit: u64,
    applied: u64,
    applied_term: u64,
    tail: VecDeque<Owned>,
    /// Whether an entry applied held a batch.
    batch: bool,
    /// The index of the save it began at, 0 for none: no entry up to it is
    /// taken again.
    saved: u64,
    /// The index the rows skip, 0 for none. A save's rows start at the mark
    /// taken as it began, among entries a later cut drops where the save
    /// stands before them: they are passed over until that cut.
    skipped: u64,
    /// The config the applied entries left, and each config entry held.
    config: Config,
    members: Vec<(u64, wire::rows::Conf)>,
}

impl Replay {
    /// Every entry held up to the commit is applied, in order: the config
    /// takes its change, and `apply` takes each past `floor`.
    fn advance(&mut self, floor: u64, mut apply: impl FnMut(Owned)) {
        while self.tail.front().is_some_and(|e| e.index <= self.commit) {
            let Some(e) = self.tail.pop_front() else { break };
            if let Some(&(_, m)) = self.members.iter().find(|m| m.0 == e.index) {
                self.config.take(m, e.index);
            }
            self.batch |= e.data.is_some();
            self.applied = e.index;
            self.applied_term = e.term;
            if e.index > floor {
                apply(e);
            }
        }
    }
}

impl Drive {
    /// Whether a restore of resource `id` is under way.
    pub(crate) fn restores(&self, id: &[u8; 16]) -> bool {
        self.restoring.iter().any(|r| r.resource == *id && !r.dropped)
    }

    /// The copy `key` as far as its restore came.
    pub(super) fn replayed(&self, key: Key) -> Option<CopyView> {
        let r = self.restoring.iter().find(|r| r.is(key) && !r.dropped)?;
        let g = &r.groups[ix(u32::from(key.1))];
        let (term, commit, applied) = (g.term, g.commit, g.applied);
        Some(CopyView { term, leader: None, leads: false, commit, applied, told: (term, None) })
    }

    /// Whether a run of a save of `key`'s group is loaded: it is of the
    /// restore asked first, as a piece is, and is passed over once a close
    /// dropped that one.
    ///
    /// # Panics
    /// The caller's fault: a run after a piece of its restore.
    pub(crate) fn loads(&self, key: Key) -> bool {
        let r = self.restoring.iter().find(|r| r.is(key)).filter(|r| !r.dropped);
        r.inspect(|r| assert!(r.next.is_none(), "kernel: a save loads before its restore's first piece")).is_some()
    }

    /// `key`'s group begins at the save whose head is `h` (spec/HEAL.md
    /// 2.10, "A take loads a save").
    pub(crate) fn begins_at(&mut self, key: Key, h: &ReadHead<'_>) {
        let r = self.restoring.iter_mut().find(|r| r.is(key)).expect(IN);
        let g = &mut r.groups[ix(u32::from(key.1))];
        *g = Replay {
            term: h.own.term,
            vote: h.own.vote,
            commit: h.index,
            applied: h.index,
            applied_term: h.term,
            saved: h.index,
            // A record is a batch's.
            batch: h.offset != 0,
            config: Config {
                voters: h.voters.iter().collect(),
                learners: h.learners.iter().collect(),
                outgoing: Vec::new(),
                at: h.config_at,
            },
            ..Replay::default()
        };
    }

    /// One piece of the rows of `of`'s restore (tape kind 6): every row from
    /// chain `first` to `last`, and what comes after it. Node takes the rows of
    /// the groups the restore is for and passes over the rest: the term, the vote in it and the
    /// commit are the highest any hard state's row gave; a cut drops the entries
    /// from its index on; an entry is added, but one the save loaded before them
    /// stands past. Each entry up to the commit known so far is applied, and only
    /// those above it are kept; one the group applied before its table was lost
    /// is passed over. A piece that has all there was tells each group its
    /// commit, so its rows are served from then on, by a server that waits
    /// for the table (spec/DISK.md 2.13). At the last piece each copy starts with its hard state,
    /// applied at the last entry applied, its storage from just after it; then
    /// its group hears the leader known (the hard state's term, none) and the
    /// commit.
    ///
    /// # Panics
    /// The caller's fault: a piece no restore of its group waits for, one that
    /// does not start where the last ended, a last piece that does not end at
    /// the restore's last chain number, and rows no copy could have handed
    /// out (an entry that does not follow, a cut at or below the commit).
    pub(crate) fn boot(&mut self, of: Group, first: u64, last: u64, end: Ends, rows: &[Row]) {
        // Of the restores of that group, the one asked first.
        let k = self
            .restoring
            .iter()
            .position(|r| r.is((of.resource, of.group)))
            .expect("kernel: a restore's piece no restore waits for is the caller's fault (spec/SHELL.md 2.6)");
        let r = &mut self.restoring[k];
        // Under `Threads::Group` the restore's last is a group's own count,
        // and a take's rows are numbered from 1 (`held`; spec/DISK.md 2.3):
        // no piece's chain number is held to it.
        let ends = r.group.is_some() || self.dials.held || (last <= r.last && (end != Ends::Last || last == r.last));
        assert!(
            r.next.is_none_or(|n| n == first) && ends,
            "kernel: a restore's piece from {first} to {last} that does not follow the last, or ends past or short of \
             its last chain number {}, is the caller's fault (spec/SHELL.md 2.6)",
            r.last
        );
        r.next = Some(last + 1);
        let (resource, held) = (r.resource, r.held);
        let ours = |g: &Group| !r.dropped && g.resource == resource && g.group < 2 && held[ix(u32::from(g.group))];
        for row in rows.iter().filter(|row| ours(&row.group)) {
            let key = (row.group.resource, row.group.group);
            let g = &mut r.groups[ix(u32::from(row.group.group))];
            match &row.body {
                RowBody::Hard { term, vote, commit } => {
                    // The highest it wrote: a save's may be later than the
                    // rows above its mark.
                    (g.term, g.vote) = (g.term, g.vote).max((*term, *vote));
                    g.commit = g.commit.max(*commit);
                }
                RowBody::Cut { from } => {
                    assert!(
                        *from > g.commit || *from <= g.saved,
                        "kernel: a cut row at {from}, at or below the commit, is the journal's fault"
                    );
                    g.tail.retain(|e| e.index < *from);
                    if *from <= g.skipped {
                        g.skipped = 0;
                    }
                }
                _ if g.skipped != 0 => {}
                RowBody::Entry { index, .. } | RowBody::Member { index, .. } if *index <= g.saved => {}
                RowBody::Entry { index, term, .. } | RowBody::Member { index, term, .. } => {
                    let at = g.tail.back().map_or(g.applied, |e| e.index);
                    if g.saved != 0 && g.applied == g.saved && g.tail.is_empty() && *index > at + 1 {
                        g.skipped = at + 1;
                        continue;
                    }
                    assert_eq!(*index, at + 1, "kernel: a restore's entry rows follow each other, after a cut");
                    let data = match &row.body {
                        RowBody::Entry { batch, .. } => (!batch.is_empty()).then(|| pb::Data::from(batch.clone())),
                        _ => None,
                    };
                    if let RowBody::Member { change, .. } = row.body {
                        g.members.push((*index, change));
                    }
                    g.tail.push_back(Owned { index: *index, term: *term, data });
                }
            }
            if let RowBody::Cut { from } = row.body {
                g.members.retain(|m| m.0 < from);
            }
            g.advance(r.floor[ix(u32::from(row.group.group))], |e| self.said.push((key, Said::Apply(e))));
        }
        if end == Ends::Now && !r.dropped {
            let commits = (0u16..).zip(&r.groups).filter(|(g, _)| r.held[ix(u32::from(*g))]);
            self.said.extend(commits.map(|(g, at)| ((resource, g), Said::Committed { index: at.commit })));
        }
        if end != Ends::Last {
            return;
        }
        let Some(r) = self.restoring.remove(k).filter(|r| !r.dropped) else { return };
        for (group, mut g) in (0u16..).zip(r.groups).filter(|(g, _)| r.held[ix(u32::from(*g))]) {
            let key = (resource, group);
            // What the group applied before was committed, whatever the last
            // hard state's row says. A log that ends below it is another
            // table's in the folder of one deleted: no copy starts on it.
            let floor = r.floor[ix(u32::from(group))];
            assert_eq!(g.skipped, 0, "kernel: a restore whose rows skip an entry no cut dropped");
            g.commit = g.commit.max(floor);
            g.advance(floor, |e| self.said.push((key, Said::Apply(e))));
            if g.applied < floor {
                continue;
            }
            let member = |i: u64| g.members.iter().find(|m| m.0 == i).map(|m| m.1);
            let tail: Vec<pb::Entry> = g
                .tail
                .iter()
                .map(|e| match member(e.index) {
                    Some(m) => config::entry(e.index, e.term, m),
                    None => pb::Entry { term: Some(e.term), index: Some(e.index), r#type: None, data: e.data.clone() },
                })
                .collect();
            let hard = pb::HardState { term: Some(g.term), vote: Some(g.vote), commit: Some(g.commit) };
            let config = if self.dials.members_vote { Config::of(&self.voters) } else { g.config };
            let log = Log::restored(config.conf_state(), (g.applied, g.applied_term), hard, &tail);
            // Restored rows are flushed: a log that applied a batch or holds
            // one may stand.
            let gate = if r.gate && group == 0 && !g.batch && log.bytes() == 0 { Gate::Shut } else { Gate::Open };
            self.start(key, log, (g.applied, config), gate);
            let me = self.id();
            if let Some(c) = self.copies.get_mut(&key) {
                c.batched = g.batch;
                c.confs = g.members;
                c.alone(me, self.durable);
            }
            self.said.push((key, Said::Leader { term: g.term, leader: None }));
            self.said.push((key, Said::Committed { index: g.commit }));
            if self.founding.contains(&key) || r.made[ix(u32::from(group))] {
                self.bootstrap(key);
            }
            self.drain(key);
        }
    }
}
