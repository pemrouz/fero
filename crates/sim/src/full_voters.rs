//! The world's config monitors (spec/HEAL.md 5.1), read from each copy's
//! config as its Node applied it ([`kernel::Node::config`]):
//!
//! - `voters` (`growth.1`, `.2`, `.5`; `healing-self.2`, `.5`, `.7`, `.9`,
//!   `.15`): (1) after every step, each voter of a copy's config is the
//!   peer of a machine that has started; (2) at a seed's end, after every
//!   other monitor, each group has three voters, or every live machine
//!   while fewer than three live, none the peer of a machine killed for
//!   good, and no joint config; (3) then each group's config equals its stored placement, with
//!   no learner; (4) no config entry undoes the one before it while no
//!   machine came or went: a start or a crash, a kill among them (the
//!   founding model's `NoChurn`). A copy read applying more than one
//!   change in a step, or growth's joint change or Raft's leave of it,
//!   starts (4) afresh.
//! - `one-change`: a leading copy's log holds at most one config or
//!   placement entry above its commit index, read from the rows its steps
//!   hand out.
//! - `promote-now` (`healing-self.14`, `learners.3`): when a leader's log
//!   takes the entry that makes learner `p` a voter (one of two, for a
//!   joint change), `p`'s machine has
//!   written the leader's commit index of the same term, an `APPENDED`
//!   from `p` that the leader stepped took entries up to it, and the
//!   leader stepped one within two ticks (`answer.ms`, 2.4).
//! - `durable`'s voters: each leader's commit, read after each step, with
//!   its config before the step and after it; an entry is held by a
//!   majority of one of the two.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use kernel::{Config, Row, RowBody};

use crate::full::FullWorld;
use crate::num::{ix, len32, len64};

/// A group: its resource id and number.
type Key = ([u8; 16], u16);

/// A peer's part in a config.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    None,
    Learner,
    Voter,
}

/// What a config makes of `peer`.
fn part(c: &Config, peer: u64) -> Part {
    let parts = [(&c.voters, Part::Voter), (&c.learners, Part::Learner)];
    parts.into_iter().find(|(list, _)| list.contains(&peer)).map_or(Part::None, |(_, p)| p)
}

/// One change of a config: the peer, its part before and after.
pub(crate) type Step = (u64, Part, Part);

/// The one change from `old` to `new`; none when no peer or more than one
/// moved.
pub(crate) fn step_of(old: &Config, new: &Config) -> Option<Step> {
    let mut moved = old.voters.iter().chain(&old.learners).chain(&new.voters).chain(&new.learners).copied();
    let mut one = None;
    for p in moved.by_ref() {
        let (a, b) = (part(old, p), part(new, p));
        if a == b || one.is_some_and(|(q, _, _)| q == p) {
            continue;
        }
        if one.is_some() {
            return None;
        }
        one = Some((p, a, b));
    }
    one
}

/// `voters` (4): whether `next` undoes `last`, taken at the same count of
/// machines come and gone.
pub(crate) fn undoes(last: Option<(Step, u32)>, next: Step, churn: u32) -> bool {
    last.is_some_and(|((p, a, b), at)| at == churn && p == next.0 && b == next.1 && a == next.2)
}

/// What the monitors read of one copy after its last step.
#[derive(Debug, Default)]
struct Seen {
    config: Config,
    /// Its last change and the churn then, for (4).
    last: Option<(Step, u32)>,
    /// `one-change`: the indexes of its config and placement entries above
    /// its commit.
    flight: Vec<u64>,
}

/// A config's voters, and while it is joint the voters it leaves.
type Voters = [Vec<u64>; 2];

/// The config monitors' state for one seed.
#[derive(Debug, Default)]
pub struct Configs {
    /// Each start and each crash of a machine.
    churn: u32,
    /// Each copy read, by server and group.
    seen: BTreeMap<(u32, Key), Seen>,
    /// `promote-now`: the tick each server last stepped an `APPENDED` of
    /// a group from a peer, and the highest index such an answer to
    /// entries took: what the leader knows the peer holds.
    heard: BTreeMap<(u32, Key, u64), (u32, u64)>,
    /// `durable`: each group's commits seen, rising: the highest index,
    /// and the config's voters before and after the step, by their place
    /// in `sets`: its voters, and while joint the voters it leaves.
    commits: BTreeMap<Key, Vec<(u64, u32, u32)>>,
    sets: Vec<Voters>,
}

impl Configs {
    /// A machine started or crashed: its copies are read afresh.
    pub(crate) fn churned(&mut self, server: u32) {
        self.churn += 1;
        self.seen.retain(|k, _| k.0 != server);
        self.heard.retain(|k, _| k.0 != server);
    }

    /// Table `id` begins again, in a new folder (`root-gone`).
    pub(crate) fn forget(&mut self, id: [u8; 16]) {
        self.seen.retain(|k, _| k.1 .0 != id);
        self.commits.retain(|k, _| k.0 != id);
    }

    /// The place of `voters` in `sets`.
    fn set(&mut self, voters: [&[u64]; 2]) -> u32 {
        if let Some(at) = self.sets.iter().position(|s| s[0] == voters[0] && s[1] == voters[1]) {
            return len32(&self.sets[..at]);
        }
        self.sets.push(voters.map(<[u64]>::to_vec));
        len32(&self.sets) - 1
    }

    /// A copy's commit `commit` seen with `before` and `after` its step's
    /// config: kept when it is past every commit seen of its group. A copy
    /// with no voter yet commits nothing: a founding copy's first config
    /// entry is committed by Raft's bootstrap, before it applies it.
    fn committed(&mut self, key: Key, commit: u64, before: [&[u64]; 2], after: [&[u64]; 2]) {
        if after[0].is_empty() || self.commits.get(&key).and_then(|c| c.last()).is_some_and(|l| l.0 >= commit) {
            return;
        }
        let (b, a) = (self.set(before), self.set(after));
        let list = self.commits.entry(key).or_default();
        match list.last_mut() {
            Some(l) if (l.1, l.2) == (b, a) => l.0 = commit,
            _ => list.push((commit, b, a)),
        }
    }

    /// The configs' voters the entry of `key` at `index` was committed
    /// under: before and after the step that first saw it committed.
    pub(crate) fn under(&self, key: Key, index: u64) -> Option<(&Voters, &Voters)> {
        let list = self.commits.get(&key)?;
        let &(_, b, a) = list.get(list.partition_point(|c| c.0 < index))?;
        Some((&self.sets[ix(b)], &self.sets[ix(a)]))
    }
}

/// `one-change`: a copy's rows move its in-flight list; whether the batch
/// of an entry row holds a placement record.
fn flights(flight: &mut Vec<u64>, rows: &[Row], key: Key) {
    for r in rows.iter().filter(|r| (r.group.resource, r.group.group) == key) {
        match &r.body {
            RowBody::Cut { from } => flight.retain(|&i| i < *from),
            RowBody::Entry { index, batch, .. } => {
                flight.retain(|&i| i < *index);
                if places(batch) {
                    flight.push(*index);
                }
            }
            RowBody::Member { index, .. } => {
                flight.retain(|&i| i < *index);
                flight.push(*index);
            }
            RowBody::Hard { .. } => {}
        }
    }
}

/// Whether a batch holds a placement record (SHAPES 8).
fn places(batch: &[u8]) -> bool {
    use wire::record::{Body, KIND_SYSTEM};
    if batch.is_empty() {
        return false;
    }
    let mut keys = wire::value::Keys::default();
    let Ok(b) = wire::batch::read(batch, &mut keys) else { return false };
    b.records().any(|r| {
        matches!(r.body, Body::Skipped { kind: KIND_SYSTEM })
            && wire::num::Reader::new(r.bytes)
                .system_record()
                .is_ok_and(|s| matches!(s.body, wire::system::Body::Placement(_)))
    })
}

/// `voters` (2) and (3) over each live machine's copies that their own
/// configs name: what is wrong, in words. `copies` gives each copy's
/// machine, group, config and stored placement; `live` each live machine
/// and its peer; `killed` each machine killed for good and its peer. A
/// group no live copy of which is named is red (spec/HEAL.md 5.1).
#[must_use]
pub fn calm(
    copies: &[(u32, Key, &Config, Option<&[u64]>)],
    live: &[(u32, u64)],
    killed: &[(u32, u64)],
) -> Option<String> {
    let want = live.len().min(3);
    let named = |&&(k, _, c, _): &&(u32, Key, &Config, Option<&[u64]>)| {
        live.iter().find(|l| l.0 == k).is_some_and(|l| c.voters.contains(&l.1) || c.learners.contains(&l.1))
    };
    if let Some(&(_, (_, g), ..)) = copies.iter().find(|a| !copies.iter().any(|b| b.1 == a.1 && named(&b))) {
        return Some(format!("monitor: voters: at the end no live copy of group {g} is named by its own config"));
    }
    for &(k, (_, g), c, placement) in copies.iter().filter(named) {
        let at = format!("monitor: voters: at the end machine {k}'s copy of group {g}");
        if let Some(&(dead, p)) = killed.iter().find(|d| c.voters.contains(&d.1)) {
            return Some(format!("{at} holds voter {p}, the peer of machine {dead}, killed for good"));
        }
        if c.joint() {
            return Some(format!("{at} is joint, still leaving voters {:?}", c.outgoing));
        }
        if c.voters.len() != want {
            return Some(format!(
                "{at} holds {} voters, with {} machines live: want {want}",
                c.voters.len(),
                live.len()
            ));
        }
        if let Some(&(m, _)) = live.iter().find(|l| want < 3 && !c.voters.contains(&l.1)) {
            return Some(format!("{at}: live machine {m} is not a voter, with fewer than three live"));
        }
        let mut placed = placement.unwrap_or_default().to_vec();
        placed.sort_unstable();
        if placed != c.voters || !c.learners.is_empty() {
            return Some(format!(
                "{at}: its config (voters {:?}, learners {:?}) is not its placement {placed:?}",
                c.voters, c.learners
            ));
        }
    }
    None
}

impl FullWorld {
    /// The config monitors after a step of `server`'s `thread`, before
    /// its rows reach the disk; `frame` the member frame it took, if any.
    ///
    /// # Panics
    /// `monitor: voters`, `one-change` or `promote-now` as the module
    /// says.
    pub(crate) fn configs_step(&mut self, server: u32, thread: u32, frame: Option<&[u8]>) {
        let now = self.now;
        if let Some(f) = frame {
            for m in wire::frame::messages(f).filter(|m| m.verb == wire::frame::APPENDED) {
                if let Ok(wire::raft::Raft::Appended(a)) = wire::raft::read(m.verb, m.flags, m.body, wire::raft::MOST) {
                    let h = a.head;
                    let heard =
                        self.configs.heard.entry((server, (h.group.resource, h.group.group), h.from)).or_default();
                    let took = a.kind == wire::raft::Kind::Entries && !a.refused;
                    *heard = (now, if took { heard.1.max(a.index) } else { heard.1 });
                }
            }
        }
        let t = &self.servers[ix(server)].threads[ix(thread)];
        let (node, rows) = (&t.node, &t.out.rows);
        let churn = self.configs.churn;
        for (key, view) in node.copies() {
            let Some(c) = node.config(key) else { continue };
            if let Some(&v) = c.voters.iter().find(|&&v| !self.machines.started_peer(v)) {
                panic!("monitor: voters: machine {server}'s copy of group {} holds voter {v}, the peer of no machine started", key.1);
            }
            let seen = self.configs.seen.entry((server, key)).or_default();
            if c.at != seen.config.at {
                match step_of(&seen.config, c) {
                    Some(s) if undoes(seen.last, s, churn) => panic!(
                        "monitor: voters: machine {server}'s copy of group {} applied config entry {} that undoes the one \
                         before it ({:?}, then {s:?}), with no machine come or gone",
                        key.1,
                        c.at,
                        seen.last.map(|l| l.0)
                    ),
                    s => seen.last = s.map(|s| (s, churn)),
                }
            }
            flights(&mut seen.flight, rows, key);
            seen.flight.retain(|&i| i > view.commit);
            assert!(
                !view.leads || seen.flight.len() <= 1,
                "monitor: one-change: machine {server}'s copy of group {} leads with config or placement entries {:?} in \
                 flight",
                key.1,
                seen.flight
            );
            let before = core::mem::replace(&mut seen.config, c.clone());
            let (was, now) = ([&before.voters[..], &before.outgoing[..]], [&c.voters[..], &c.outgoing[..]]);
            self.configs.committed(key, view.commit, was, now);
            if view.leads {
                self.promotes(server, key, rows, view.commit);
            }
        }
    }

    /// `promote-now` on the rows a leading copy of `key` on `server` handed
    /// out, its commit index `commit`. A table dropped has no entry to
    /// lose: a server may have freed what its copy held.
    fn promotes(&self, server: u32, key: Key, rows: &[Row], commit: u64) {
        if self.objects.is_gone(&key.0) {
            return;
        }
        for r in rows.iter().filter(|r| (r.group.resource, r.group.group) == key) {
            let RowBody::Member { change, .. } = r.body else { continue };
            let made: &[u64] = match &change {
                wire::rows::Conf::Simple(m) if m.change == wire::rows::Change::Voter => core::slice::from_ref(&m.peer),
                wire::rows::Conf::Enter(two) => two,
                _ => continue,
            };
            for &p in made {
                self.promoted(server, key, p, commit);
            }
        }
    }

    /// `promote-now` on peer `p`, made a voter of `key` by a leading copy
    /// on `server`, its commit index `commit`.
    fn promoted(&self, server: u32, key: Key, p: u64, commit: u64) {
        let term_at = |k: u32| self.store[ix(k)].written.get(&key)?.entries.get(&commit).map(|e| e.0);
        let held = self.machines.machine_of(p).is_some_and(|m| term_at(m).is_some() && term_at(m) == term_at(server));
        let answer = self.configs.heard.get(&(server, key, p));
        let heard = answer.is_some_and(|&(at, _)| self.now.saturating_sub(at) <= 2);
        let known = answer.is_some_and(|&(_, took)| took >= commit);
        assert!(
            held && known && heard,
            "monitor: promote-now: machine {server} made peer {p} a voter of group {} (held commit {commit}: {held}, \
             known to the leader: {known}, answered within two ticks: {heard})",
            key.1
        );
    }

    /// `voters` (2) and (3), a seed's last check: what is wrong, in words.
    #[must_use]
    pub fn voters_calm(&self) -> Option<String> {
        // A shared root is one disk, so each group has one voter.
        if self.root.on {
            return None;
        }
        let m = &self.machines;
        let n = len32(&self.servers);
        let live: Vec<(u32, u64)> =
            (0..n).filter(|&k| m.started(k) && !m.is_gone(k)).map(|k| (k, m.peer_id(k))).collect();
        let killed: Vec<(u32, u64)> = (0..n).filter(|&k| m.is_gone(k)).map(|k| (k, m.peer_id(k))).collect();
        let mut copies = Vec::new();
        for &(k, _) in &live {
            for t in &self.servers[ix(k)].threads {
                for (key, _) in t.node.copies().filter(|c| self.can_open(c.0 .0)) {
                    if let Some(c) = t.node.config(key) {
                        copies.push((k, key, c, t.node.placement(key)));
                    }
                }
            }
        }
        calm(&copies, &live, &killed)
    }

    /// `durable` (spec/SHELL.md 5.1): an entry a copy applied, of group
    /// `key` at `index` in `term`, is flushed on a majority of the voters
    /// of a config it was committed under, each read at its first machine,
    /// which keeps its flush when killed (spec/HEAL.md 5.1). Checked at
    /// each apply, crash and seed's end.
    ///
    /// # Panics
    /// `monitor: durable: ...` when it is not.
    pub(crate) fn durable(&self, key: Key, index: u64, term: u64) {
        // One copy on a shared root: `root` reads its lines.
        if self.root.on {
            return;
        }
        let Some((before, after)) = self.configs.under(key, index) else {
            panic!("monitor: durable: group {} index {index} applied, and no copy was seen to commit it", key.1)
        };
        let held = |p: &u64| {
            let k = self.machines.machine_of(*p);
            k.and_then(|k| self.store[ix(k)].flushed.get(&key)?.entries.get(&index)).is_some_and(|e| e.0 == term)
        };
        let half = |voters: &[u64]| 2 * len64(&voters.iter().filter(|p| held(p)).collect::<Vec<_>>()) > len64(voters);
        // A joint config commits by a majority of each of its two.
        let most = |[voters, leaving]: &Voters| half(voters) && (leaving.is_empty() || half(leaving));
        assert!(
            most(before) || most(after),
            "monitor: durable: group {} index {index} of term {term}, applied, is in the flushed log of no majority of \
             the voters {before:?} or {after:?}",
            key.1,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(voters: &[u64], learners: &[u64], at: u64) -> Config {
        Config { voters: voters.to_vec(), learners: learners.to_vec(), at, ..Config::default() }
    }

    #[test]
    fn a_step_is_one_peer_moved() {
        let (a, b) = (config(&[1], &[], 1), config(&[1], &[2], 2));
        assert_eq!(step_of(&a, &b), Some((2, Part::None, Part::Learner)));
        assert_eq!(step_of(&b, &config(&[1, 2], &[], 3)), Some((2, Part::Learner, Part::Voter)));
        assert_eq!(step_of(&a, &config(&[1], &[2, 3], 3)), None, "two moved");
        assert_eq!(step_of(&a, &a), None);
    }

    #[test]
    fn an_undo_with_no_churn_is_red_and_with_churn_green() {
        let add = (2, Part::None, Part::Learner);
        let drop = (2, Part::Learner, Part::None);
        assert!(undoes(Some((add, 4)), drop, 4));
        assert!(!undoes(Some((add, 4)), drop, 5), "a machine came or went between them");
        assert!(!undoes(Some((add, 4)), (3, Part::Learner, Part::None), 4), "another peer");
        let promote = (2, Part::Learner, Part::Voter);
        assert!(!undoes(Some((add, 4)), promote, 4), "a promotion goes on from an add");
        assert!(undoes(Some((promote, 4)), (2, Part::Voter, Part::Learner), 4), "a step back right after");
    }

    #[test]
    fn the_end_wants_three_voters_none_killed_and_the_placement() {
        let (g0, g1) = (([7; 16], 0), ([7; 16], 1));
        let three = config(&[1, 2, 3], &[], 9);
        let live = [(0, 1), (1, 2), (2, 3)];
        assert_eq!(calm(&[(0, g0, &three, Some(&[3, 1, 2]))], &live, &[]), None);
        let two = config(&[1, 2], &[3], 9);
        let red = calm(&[(0, g0, &two, Some(&[1, 2, 3]))], &live, &[]).expect("two voters of three live");
        assert!(red.contains("holds 2 voters, with 3 machines live: want 3"), "{red}");
        let red = calm(&[(0, g1, &three, Some(&[1, 2]))], &live, &[]).expect("a placement of two");
        assert!(red.contains("is not its placement [1, 2]"), "{red}");
        let red = calm(&[(0, g0, &three, Some(&[1, 2, 3]))], &live[..2], &[(2, 3)]).expect("a killed voter");
        assert!(red.contains("holds voter 3, the peer of machine 2, killed for good"), "{red}");
        let one = config(&[1], &[], 1);
        assert_eq!(calm(&[(0, g0, &one, Some(&[1]))], &live[..1], &[]), None, "one live machine, one voter");
        let red = calm(&[(0, g0, &one, Some(&[1]))], &live[..2], &[]).expect("two live, one voter");
        assert!(red.contains("holds 1 voters, with 2 machines live: want 2"), "{red}");
        let red = calm(&[(0, g0, &config(&[1, 3], &[], 4), Some(&[1, 3]))], &live[..2], &[]).expect("not every live");
        assert!(red.contains("live machine 1 is not a voter"), "{red}");
        // A fourth machine's copy, empty and placed nowhere, is passed over
        // beside the members' copies; a group with no member left is red,
        // and a learner's copy is read.
        let (empty, live4) = (Config::default(), [(0, 1), (1, 2), (2, 3), (3, 4)]);
        let copies = [(0, g0, &three, Some(&[1, 2, 3][..])), (3, g0, &empty, None)];
        assert_eq!(calm(&copies, &live4, &[]), None, "three voters of four live");
        let red = calm(&copies[1..], &live4, &[]).expect("only the empty copy");
        assert!(red.contains("no live copy of group 0 is named"), "{red}");
        let learner = config(&[4], &[2], 3);
        let red = calm(&[(1, g0, &learner, Some(&[4, 2]))], &live[..2], &[(3, 4)]).expect("the voter killed");
        assert!(red.contains("machine 1's copy of group 0 holds voter 4, the peer of machine 3"), "{red}");
    }

    #[test]
    fn a_commit_is_read_under_the_configs_of_its_step() {
        let mut c = Configs::default();
        let k = ([7; 16], 0);
        let (none, one, two, three): (&[u64], &[u64], &[u64], &[u64]) = (&[], &[1], &[1, 2], &[1, 2, 3]);
        c.committed(k, 1, [none, none], [one, none]);
        c.committed(k, 4, [one, none], [one, none]);
        c.committed(k, 3, [two, none], [two, none]);
        c.committed(k, 6, [one, none], [two, none]);
        c.committed(k, 9, [two, none], [three, two]);
        let v = |a: &[u64], b: &[u64]| [a.to_vec(), b.to_vec()];
        assert_eq!(c.under(k, 1), Some((&v(none, none), &v(one, none))));
        assert_eq!(c.under(k, 2), Some((&v(one, none), &v(one, none))));
        assert_eq!(c.under(k, 5), Some((&v(one, none), &v(two, none))));
        assert_eq!(
            c.under(k, 8),
            Some((&v(two, none), &v(three, two))),
            "a joint config, the voters it leaves with it"
        );
        assert_eq!(c.under(k, 10), None);
        assert_eq!(c.commits[&k].len(), 4, "a commit below one seen is not kept");
    }

    #[test]
    fn a_flight_is_the_changes_above_the_commit() {
        let k = ([7; 16], 1);
        let group = wire::tape::Group { resource: k.0, group: k.1 };
        let member = |index| Row {
            chain: index,
            group,
            body: RowBody::Member {
                index,
                term: 2,
                change: wire::rows::Conf::Simple(wire::rows::MemberChange {
                    change: wire::rows::Change::Learner,
                    peer: 5,
                }),
            },
        };
        let mut f = Vec::new();
        flights(&mut f, &[member(3), member(4)], k);
        assert_eq!(f, [3, 4]);
        flights(&mut f, &[Row { chain: 9, group, body: RowBody::Cut { from: 4 } }], k);
        assert_eq!(f, [3]);
        let entry = Row { chain: 10, group, body: RowBody::Entry { index: 3, term: 3, batch: Vec::new() } };
        flights(&mut f, &[entry], k);
        assert!(f.is_empty(), "an entry over it in a later term");
    }
}
