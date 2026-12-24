//! Drawn runs of a few machines and groups through stops (HEAL 2.7): one
//! or two stoppers, each a drain or a leave at any time with its own
//! `leave.ms`, links cut and back, crashes (a stopper's among them, which
//! comes back as a new life that stops no more, as a drained server does
//! once it exits), machines down for good, writes, and calls running at a
//! stopping leader. Each group's leader is a `Heal` fed the world's
//! answers, each leaver's group a `Going` (its held copy takes no entry
//! past its log's end), and each stopper's `Stop` takes
//! its threads' report from the world's own truth. The world holds the
//! page's properties on every run, read from that truth, never from what
//! the kernel says:
//! - every group is led, at rest, by a machine not stopping, once one can
//!   lead it, and a stopping leader hands no group over while its calls
//!   run;
//! - no group loses its majority to a leave: a removal never takes a group
//!   below a majority of live voters, a yes comes only while the voters
//!   but the leaver that answered within `answer.ms` are a majority, and
//!   the leaver goes leading no group, the voters but it and the leavers
//!   gone before it a majority of each (the model's `ExitSafe`);
//! - the leaver goes only as `clean-stop.2` says: the voters but it that
//!   hold every entry it holds are a majority of the voters;
//! - a drained server leads nothing at rest that another voter could lead;
//! - after the calm, every stopper still up has exited (the model's
//!   `NoStuck`), but for a stop before its due time that may still wait on
//!   a group (a drain on any, a leave on one with a voter dead or gone for
//!   good, whose removal waits for `leave.ms`, or on one it alone votes in
//!   with every other machine so), and for the case the page names: two
//!   leavers among one group's voters hold each other while no spare takes
//!   their places (2.7, the builder's pick).
//!
//! With a fix of HEAL 2.7's leave left out by hand, it turns red for two:
//! a voter that says retiring counted for the yes, and a placed spare
//! counted though it cannot be reached. Their rows catch those and two
//! it misses in its 800 runs: a kept ask that outlives its leaver's
//! leave, and a non-voter's waiting ask that holds the place.

use alloc::collections::BTreeMap;

use kernel::heal::Heal;
use kernel::members::{DRAINED, DRAINING, RETIRING};
use kernel::stop::{self, Exit, Going, Kind, Report, Stop};

use super::{DIALS, LEAVE};
use crate::heals::{healthy, peer, peers, updated, Built, Draw, Got, St, ANSWER, M, NOW, OPTS, UP, W};

/// The most machines.
const MOST: u8 = 5;
/// The steps of a run, and of those the last ones, the calm: no fault, no
/// write, every machine but the dead and the exited up.
const STEPS: u64 = 320;
const CALM: u64 = 140;

struct Group {
    voters: Vec<u8>,
    learners: Vec<u8>,
    placement: Vec<u8>,
    placed_at: u64,
    leader: Option<u8>,
    heal: Heal,
    /// Whether calls run at its leader, read only while it stops.
    calls: bool,
    /// Each machine's log end.
    log: [u64; MOST as usize],
    commit: u64,
    /// The own-log index of the last config entry.
    cfg: u64,
}

/// A server asked to stop.
struct Stopper {
    m: u8,
    kind: Kind,
    /// The step it is asked at, and its `leave.ms`.
    start: u64,
    leave_ms: u64,
    stop: Option<Stop>,
    /// Its part in each group.
    going: Vec<Going>,
    exited: bool,
    /// It crashed and came back as a new life, which stops no more.
    reborn: bool,
}

impl Stopper {
    fn stopping(&self) -> bool {
        self.stop.is_some() && !self.exited
    }
}

struct World {
    n: u8,
    up: [bool; MOST as usize],
    /// A crashed machine silent past `evict.after`.
    gone: [bool; MOST as usize],
    /// A machine down for good.
    dead: [bool; MOST as usize],
    /// When each machine last went down.
    down_at: [u64; MOST as usize],
    cut: [[bool; MOST as usize]; MOST as usize],
    /// What the others last heard each machine's pings say.
    heard: [u8; MOST as usize],
    groups: Vec<Group>,
    stoppers: Vec<Stopper>,
    t: u64,
}

impl World {
    fn reach(&self, a: u8, b: u8) -> bool {
        let (x, y) = (usize::from(a), usize::from(b));
        self.up[x] && self.up[y] && !self.cut[x][y] && !self.cut[y][x]
    }

    /// The stopper that machine `m` is, while it stops.
    fn stopping(&self, m: u8) -> Option<&Stopper> {
        self.stoppers.iter().find(|s| s.m == m && s.stopping())
    }

    /// Whether machine `m` left for good: a leave that exited. A drained
    /// server comes back, as a new life that stops no more.
    fn left(&self, m: u8) -> bool {
        self.stoppers.iter().any(|s| s.m == m && s.exited && s.kind == Kind::Leave)
    }

    fn now(&self) -> u64 {
        NOW + self.t
    }

    /// The tables machine `me` holds for group `g`, as a world in words.
    fn view(&self, me: u8, g: usize) -> W {
        let grp = &self.groups[g];
        let mut w = W {
            me,
            voters: grp.voters.clone(),
            learners: grp.learners.clone(),
            placement: grp.placement.clone(),
            record: Some(updated(&grp.voters, &grp.learners, &grp.placement, grp.cfg)),
            machines: BTreeMap::new(),
            answers: BTreeMap::new(),
            config_at: grp.cfg,
            placed_at: grp.placed_at,
            applied: grp.commit.max(grp.cfg),
            commit: grp.commit.max(grp.cfg),
            ..healthy()
        };
        for m in (0..self.n).filter(|&m| m != me) {
            let st = if self.gone[usize::from(m)] {
                St::Gone
            } else if !self.reach(me, m) {
                St::Down(10)
            } else {
                St::Up(0)
            };
            w = w.with(m, M { st, says: self.heard[usize::from(m)], ..UP });
        }
        w
    }

    /// Group `g`'s commit from its voters' logs: the highest index a
    /// majority holds.
    fn commit_of(&self, g: usize) -> u64 {
        let grp = &self.groups[g];
        let mut held: Vec<u64> = grp.voters.iter().map(|&v| grp.log[usize::from(v)]).collect();
        held.sort_unstable_by(|a, b| b.cmp(a));
        held[grp.voters.len() / 2]
    }

    fn live_majority(&self, voters: &[u8], without: Option<u8>) -> bool {
        let live = voters.iter().filter(|&&v| Some(v) != without && self.up[usize::from(v)]).count();
        live * 2 > voters.len()
    }

    /// Whether the voters but `without` that are up, or went down within
    /// `answer.ms`, are a majority of the voters.
    fn lately_majority(&self, voters: &[u8], without: u8) -> bool {
        let live = voters
            .iter()
            .filter(|&&v| {
                let i = usize::from(v);
                v != without && (self.up[i] || self.t <= self.down_at[i] + ANSWER)
            })
            .count();
        live * 2 > voters.len()
    }

    /// Machine `m`'s flags, as its pings say them.
    fn flags(&self, m: u8) -> u8 {
        self.stopping(m).and_then(|s| s.stop.as_ref()).map_or(0, Stop::flags)
    }

    /// A new leader `l` of group `g`, told of its stop if it stops.
    fn lead(&mut self, g: usize, l: u8) {
        let kind = self.stopping(l).map(|s| s.kind);
        let grp = &mut self.groups[g];
        grp.leader = Some(l);
        grp.heal = Heal::new(OPTS);
        grp.heal.lead(grp.log[usize::from(l)]);
        grp.calls = false;
        if kind.is_some() {
            grp.heal.stopping(kind);
            grp.heal.calls(false);
        }
    }
}

/// One drawn run; `Err` names the first property it breaks.
#[allow(clippy::too_many_lines)]
fn run(seed: u64) -> Result<(), String> {
    let mut d = Draw(seed);
    let n = 3 + u8::try_from(d.below(u64::from(MOST - 2))).unwrap();
    let groups = 1 + d.below(3);
    let mut w = World {
        n,
        up: [true; MOST as usize],
        gone: [false; MOST as usize],
        dead: [false; MOST as usize],
        down_at: [0; MOST as usize],
        cut: [[false; MOST as usize]; MOST as usize],
        heard: [0; MOST as usize],
        groups: Vec::new(),
        stoppers: Vec::new(),
        t: 0,
    };
    let all: Vec<u8> = (0..n).collect();
    for _ in 0..groups {
        let mut voters = d.some(&all, 3, 3);
        voters.sort_unstable();
        let leader = voters[usize::try_from(d.below(3)).unwrap()];
        let mut heal = Heal::new(OPTS);
        heal.lead(10);
        w.groups.push(Group {
            placement: voters.clone(),
            voters,
            learners: Vec::new(),
            placed_at: 9,
            leader: Some(leader),
            heal,
            calls: false,
            log: [10; MOST as usize],
            commit: 10,
            cfg: 10,
        });
    }
    let first = u8::try_from(d.below(u64::from(n))).unwrap();
    let mut who = vec![first];
    if d.one_in(2) {
        who.push((first + 1 + u8::try_from(d.below(u64::from(n - 1))).unwrap()) % n);
    }
    for m in who {
        w.stoppers.push(Stopper {
            m,
            kind: if d.one_in(3) { Kind::Drain } else { Kind::Leave },
            start: 1 + d.below(60),
            leave_ms: if d.one_in(2) { LEAVE } else { 3 * LEAVE },
            stop: None,
            going: (0..groups).map(|_| Going::new()).collect(),
            exited: false,
            reborn: false,
        });
    }
    for k in 0..STEPS {
        w.t += d.below(400);
        let calm = k >= STEPS - CALM;
        let now = w.now();
        // A stopper asked to stop, if it has not crashed since the run
        // began; calls may run at the groups it leads.
        for i in 0..w.stoppers.len() {
            let (m, kind, ms) = (w.stoppers[i].m, w.stoppers[i].kind, w.stoppers[i].leave_ms);
            if w.stoppers[i].start != k || w.stoppers[i].reborn || !w.up[usize::from(m)] {
                continue;
            }
            w.stoppers[i].stop = Some(Stop::new(kind, now, ms, 1));
            for grp in &mut w.groups {
                if grp.leader == Some(m) {
                    grp.calls = d.one_in(2);
                    grp.heal.stopping(Some(kind));
                    grp.heal.calls(grp.calls);
                }
            }
        }
        // Pings: each machine's flags heard, now and then (they lag).
        for m in 0..n {
            if w.up[usize::from(m)] && (calm || d.one_in(3)) {
                w.heard[usize::from(m)] = w.flags(m);
                for s in w.stoppers.iter_mut().filter(|s| s.m == m && s.stopping()) {
                    s.stop.as_mut().unwrap().said();
                }
            }
        }
        // Links cut and back, crashes and restarts, a machine down for
        // good, but not in the calm.
        if !calm {
            if d.one_in(8) {
                let (a, b) =
                    (usize::try_from(d.below(u64::from(n))).unwrap(), usize::try_from(d.below(u64::from(n))).unwrap());
                w.cut[a][b] = !w.cut[a][b];
            }
            if d.one_in(25) {
                let m = u8::try_from(d.below(u64::from(n))).unwrap();
                let i = usize::from(m);
                // A stopper's crash, a third as often as another's.
                let spared = w.stoppers.iter().any(|s| s.m == m && !s.exited && !s.reborn) && !d.one_in(3);
                if !w.left(m) && !w.dead[i] && !spared {
                    if w.up[i] {
                        w.up[i] = false;
                        w.down_at[i] = w.t;
                        w.gone[i] = d.one_in(3);
                        let stops = w.stoppers.iter().any(|s| s.m == m);
                        if !stops && !w.dead.iter().any(|&x| x) && d.one_in(3) {
                            w.dead[i] = true;
                            w.gone[i] = true;
                        }
                        // A stopper's crash: it comes back as a new life
                        // that says nothing and stops no more.
                        for s in w.stoppers.iter_mut().filter(|s| s.m == m) {
                            s.stop = None;
                            s.reborn = true;
                        }
                    } else {
                        w.up[i] = true;
                        w.gone[i] = false;
                    }
                }
            }
        } else {
            w.cut = [[false; MOST as usize]; MOST as usize];
            for m in 0..n {
                let i = usize::from(m);
                if !w.left(m) && !w.dead[i] {
                    w.up[i] = true;
                    w.gone[i] = false;
                }
            }
        }
        // Calls at a stopping leader end now and then, and all at the due
        // time, when Node ends them `unknown` (`Stop::late`).
        for g in 0..w.groups.len() {
            let Some(l) = w.groups[g].leader else { continue };
            let late = w.stopping(l).and_then(|s| s.stop.as_ref()).is_some_and(|s| s.late(now));
            if w.groups[g].calls && (late || d.one_in(4)) {
                w.groups[g].calls = false;
                w.groups[g].heal.calls(false);
            }
        }
        for g in 0..w.groups.len() {
            // An election where the leader is down or cut from a majority.
            let lost = w.groups[g].leader.is_none_or(|l| !w.up[usize::from(l)]);
            if lost && (calm || d.one_in(3)) {
                let voters = w.groups[g].voters.clone();
                let live: Vec<u8> = voters.iter().copied().filter(|&v| w.up[usize::from(v)]).collect();
                if live.len() * 2 > voters.len() {
                    let best = live.iter().map(|&v| w.groups[g].log[usize::from(v)]).max().unwrap();
                    let fit: Vec<u8> = live.into_iter().filter(|&v| w.groups[g].log[usize::from(v)] == best).collect();
                    let l = fit[usize::try_from(d.below(u64::try_from(fit.len()).unwrap())).unwrap()];
                    w.lead(g, l);
                }
            }
            let Some(l) = w.groups[g].leader.filter(|&l| w.up[usize::from(l)]) else { continue };
            // A write, refused by a leader that appended its own removal.
            if !calm && d.one_in(3) && stop::writes(peer(l), &peers(&w.groups[g].voters)) {
                let li = usize::from(l);
                w.groups[g].log[li] += 1;
            }
            // Appends reach the followers the leader reaches; a leaver's
            // held copy takes no entry past its log's end (HEAL 2.7).
            let members: Vec<u8> = w.groups[g].voters.iter().chain(&w.groups[g].learners).copied().collect();
            let commit = w.groups[g].commit;
            for &m in &members {
                if m != l && w.reach(l, m) && (calm || !d.one_in(4)) {
                    let top = w.groups[g].log[usize::from(l)];
                    let past = top > w.groups[g].log[usize::from(m)];
                    let held = past
                        && w.stoppers
                            .iter_mut()
                            .find(|s| s.m == m && s.stopping())
                            .is_some_and(|s| !s.going[g].takes(now, crate::heals::AGAIN, commit, top));
                    if !held {
                        w.groups[g].log[usize::from(m)] = top;
                    }
                }
            }
            w.groups[g].commit = w.commit_of(g).max(w.groups[g].commit);
            // Each leaver's ask; the leader keeps one at a time.
            for i in 0..w.stoppers.len() {
                let s = w.stoppers[i].m;
                let goes = w.stoppers[i].stopping()
                    && w.stoppers[i].kind == Kind::Leave
                    && w.stoppers[i].stop.as_ref().is_some_and(Stop::goes);
                if goes
                    && members.contains(&s)
                    && s != l
                    && w.reach(s, l)
                    && w.stoppers[i].going[g].ask(now, crate::heals::AGAIN)
                {
                    w.groups[g].heal.leave(peer(s), now, &DIALS);
                }
            }
            // The leader's step on the world's facts.
            let view = w.view(l, g);
            let mut b: Built = view.build();
            core::mem::swap(&mut b.heal, &mut w.groups[g].heal);
            for &m in &members {
                if m != l && w.reach(l, m) {
                    b.heal.answer(peer(m), w.groups[g].log[usize::from(m)], false, now);
                }
            }
            let got = b.step(now);
            let yes = b.heal.yes();
            core::mem::swap(&mut b.heal, &mut w.groups[g].heal);
            if let Some((p, index)) = yes {
                let Some(i) = w.stoppers.iter().position(|s| peer(s.m) == p) else {
                    return Err(format!("a yes for group {g} to {p}, which never stopped"));
                };
                let s = w.stoppers[i].m;
                // A yes only while the voters but the leaver that answered
                // within `answer.ms` are a majority (`clean-stop.2`, can
                // commit without it).
                if !w.lately_majority(&w.groups[g].voters, s) {
                    return Err(format!(
                        "a yes for group {g} without a live majority but the leaver: voters {:?} leader {l} up {:?} cut {:?} t {} index {index}",
                        w.groups[g].voters, w.up, w.cut, w.t
                    ));
                }
                if w.stoppers[i].stopping() && w.reach(s, l) {
                    let last = w.groups[g].log[usize::from(s)];
                    w.stoppers[i].going[g].yes(index, last);
                }
            }
            if matches!(got, Got::Transfer(..)) && w.stopping(l).is_some() && w.groups[g].calls {
                return Err(format!("stopping leader {l} handed group {g} over while its calls ran"));
            }
            apply(&mut w, g, l, got)?;
        }
        // Each stopper's report and its exit.
        for i in 0..w.stoppers.len() {
            let m = w.stoppers[i].m;
            if !w.stoppers[i].stopping() || !w.up[usize::from(m)] {
                continue;
            }
            let r = report(&mut w, i);
            let s = w.stoppers[i].stop.as_mut().unwrap();
            s.told(0, r);
            match s.exit(now) {
                Exit::Wait => {}
                Exit::Clean => {
                    exits_clean(&w, i)?;
                    w.stoppers[i].exited = true;
                    w.up[usize::from(m)] = false;
                    w.down_at[usize::from(m)] = w.t;
                }
                Exit::Due => {
                    w.stoppers[i].exited = true;
                    w.up[usize::from(m)] = false;
                    w.down_at[usize::from(m)] = w.t;
                }
            }
        }
    }
    at_rest(&w)?;
    no_stuck(&w)
}

/// The world's own report of stopper `i`'s groups.
fn report(w: &mut World, i: usize) -> Report {
    let (s, kind) = (w.stoppers[i].m, w.stoppers[i].kind);
    let mut r = Report::default();
    let me = w.view(s, 0).build();
    for g in 0..w.groups.len() {
        let grp = &w.groups[g];
        if grp.leader == Some(s) && grp.calls {
            r.calls += 1;
        }
        let member = grp.voters.contains(&s) || grp.learners.contains(&s);
        if !member && kind == Kind::Drain {
            continue;
        }
        let held = match kind {
            Kind::Drain if grp.leader == Some(s) => grp
                .voters
                .iter()
                .any(|&v| v != s && !w.gone[usize::from(v)] && w.heard[usize::from(v)] & (DRAINING | RETIRING) == 0),
            Kind::Drain => {
                let leader = grp.leader.map_or(0, peer);
                let view = w.view(s, g).build();
                let free = stop::free(peer(s), leader, &peers(&grp.voters), &view.machines);
                let at = |l: u8| view.machines.server(peer(l)).unwrap_or(u32::MAX);
                let rows: Vec<u32> = grp.voters.iter().map(|&v| at(v)).collect();
                assert_eq!(free, stop::free_rows(grp.leader.map(at), &rows, &view.machines), "free by rows");
                !free
            }
            // A group it leads is held until handed over, as a group it is
            // in is until its yes holds (the model's `Exit`).
            Kind::Leave => {
                let last = grp.log[usize::from(s)];
                member && (grp.leader == Some(s) || !w.stoppers[i].going[g].kept(last))
            }
        };
        if held {
            r.held += 1;
            let keeps = stop::keeps(peer(s), &peers(&w.groups[g].voters), &me.machines);
            let rows: Vec<u32> =
                w.groups[g].voters.iter().map(|&v| me.machines.server(peer(v)).unwrap_or(u32::MAX)).collect();
            assert_eq!(keeps, stop::keeps_rows(&rows, &me.machines), "keeps by rows");
            if keeps {
                r.carried += 1;
            }
        }
    }
    r
}

/// A step's change, applied to the world at once.
fn apply(w: &mut World, g: usize, l: u8, got: Got) -> Result<(), String> {
    let before = w.live_majority(&w.groups[g].voters, None);
    let was = format!(
        "voters {:?} learners {:?} leader {l} up {:?} gone {:?} leaver {:?} stoppers {:?}",
        w.groups[g].voters,
        w.groups[g].learners,
        w.up,
        w.gone,
        w.groups[g].heal.leaver(),
        w.stoppers.iter().map(|s| (s.m, s.kind, s.exited, s.reborn)).collect::<Vec<_>>(),
    );
    let what = format!("{got:?}");
    let grp = &mut w.groups[g];
    let next = grp.cfg.max(grp.commit) + 1;
    match got {
        Got::Place(p) => {
            grp.placement = p;
            grp.placed_at = next;
        }
        Got::Learner(x) => {
            grp.learners.push(x);
            grp.learners.sort_unstable();
            grp.log[usize::from(x)] = 0;
        }
        Got::Promote(x) => {
            grp.learners.retain(|&y| y != x);
            grp.voters.push(x);
            grp.voters.sort_unstable();
        }
        Got::Demote(x) => {
            grp.voters.retain(|&y| y != x);
            grp.learners.push(x);
            grp.learners.sort_unstable();
        }
        Got::Remove(x) => {
            grp.voters.retain(|&y| y != x);
            grp.learners.retain(|&y| y != x);
        }
        Got::Transfer(to, _) => {
            let caught = grp.log[usize::from(to)] == grp.log[usize::from(l)];
            if caught && w.reach(l, to) {
                w.lead(g, to);
            }
            return Ok(());
        }
        _ => return Ok(()),
    }
    let grp = &mut w.groups[g];
    grp.heal.proposed(next);
    grp.cfg = next;
    let top = grp.log[usize::from(l)].max(next);
    grp.log[usize::from(l)] = top;
    grp.commit = grp.commit.max(next);
    for &v in &grp.voters.clone() {
        if w.reach(l, v) || v == l {
            w.groups[g].log[usize::from(v)] = top;
        }
    }
    if before && !w.live_majority(&w.groups[g].voters, None) {
        return Err(format!("{what} left group {g} without a live majority: {was}"));
    }
    Ok(())
}

/// Stopper `i`'s clean exit: a leaver's (`clean-stop.2`, the model's
/// `ExitSafe`), each group it is a voter of led by another, the voters but
/// it and the leavers gone before it a majority, and the voters but it
/// that hold every entry it holds a majority too.
fn exits_clean(w: &World, i: usize) -> Result<(), String> {
    let s = w.stoppers[i].m;
    if w.stoppers[i].kind == Kind::Drain {
        return Ok(());
    }
    for (g, grp) in w.groups.iter().enumerate() {
        if !grp.voters.contains(&s) {
            continue;
        }
        if grp.leader == Some(s) {
            return Err(format!("the leaver went still leading group {g}"));
        }
        let left = grp.voters.iter().filter(|&&v| v != s && !w.left(v)).count();
        if left * 2 <= grp.voters.len() {
            return Err(format!(
                "leaver {s} went from group {g} with the voters left no majority: {:?}, stoppers {:?}, leader {:?}, logs {:?}",
                grp.voters,
                w.stoppers.iter().map(|s| (s.m, s.kind, s.exited, s.reborn)).collect::<Vec<_>>(),
                grp.leader,
                grp.log
            ));
        }
        let mine = grp.log[usize::from(s)];
        let behind: Vec<u8> =
            grp.voters.iter().copied().filter(|&v| v != s && grp.log[usize::from(v)] < mine).collect();
        let holders = grp.voters.len() - 1 - behind.len();
        if holders * 2 <= grp.voters.len() {
            return Err(format!("leaver {s} went from group {g} holding {mine}, past voters {behind:?}"));
        }
    }
    Ok(())
}

/// At the run's end, after the calm: every group led by a machine not
/// stopping once one can lead it; a drained server leads nothing another
/// voter could lead.
fn at_rest(w: &World) -> Result<(), String> {
    for st in w.stoppers.iter().filter(|s| s.stopping()) {
        let s = st.m;
        for (g, grp) in w.groups.iter().enumerate() {
            if grp.leader != Some(s) {
                continue;
            }
            let other = grp
                .voters
                .iter()
                .any(|&v| v != s && w.up[usize::from(v)] && w.heard[usize::from(v)] & (DRAINING | RETIRING) == 0);
            if other {
                let drained = st.stop.as_ref().is_some_and(|x| x.flags() & DRAINED != 0);
                let logs: Vec<u64> = grp.voters.iter().map(|&v| grp.log[usize::from(v)]).collect();
                return Err(format!(
                    "at rest the stopping server {s} ({:?}, drained {drained}) still leads group {g}, which another voter could lead: voters {:?} logs {logs:?} heard {:?} up {:?} t {}",
                    st.kind, grp.voters, w.heard, w.up, w.t
                ));
            }
        }
    }
    Ok(())
}

/// The clean-stop model's `NoStuck`, after the calm: every stopper still
/// up has exited, but for the case the page names, read from the world's
/// truth: another leaver still stopping among the voters of a group it is
/// a voter of.
fn no_stuck(w: &World) -> Result<(), String> {
    for st in w.stoppers.iter().filter(|s| s.stopping()) {
        let s = st.m;
        // Before its due time a stop may wait on a group that needs it: a
        // drain on any; a leave on one with a voter dead or gone for good,
        // whose removal waits for `leave.ms`, or on one it alone votes in
        // while every other machine is, which nothing can take until the
        // due time stops the leave as a crash (`clean-stop.3`).
        if !st.stop.as_ref().is_some_and(|x| x.late(w.now())) {
            let lost = |m: u8| w.dead[usize::from(m)] || w.left(m);
            let waits = st.kind == Kind::Drain
                || w.groups.iter().any(|grp| {
                    let alone = grp.voters == [s] && (0..w.n).all(|m| m == s || lost(m));
                    (grp.voters.contains(&s) || grp.learners.contains(&s))
                        && (alone || grp.voters.iter().any(|&v| v != s && lost(v)))
                });
            if waits {
                continue;
            }
        }
        if st.kind == Kind::Leave {
            let excused = w.groups.iter().any(|grp| {
                grp.voters.contains(&s)
                    && grp.voters.iter().any(|&v| v != s && w.stopping(v).is_some_and(|o| o.kind == Kind::Leave))
            });
            if excused {
                continue;
            }
        }
        let held: Vec<String> = w
            .groups
            .iter()
            .enumerate()
            .map(|(g, grp)| {
                format!(
                    "{g}: voters {:?} learners {:?} placement {:?} leader {:?} logs {:?} commit {} asked {:?} going {:?}",
                    grp.voters,
                    grp.learners,
                    grp.placement,
                    grp.leader,
                    grp.log,
                    grp.commit,
                    grp.heal.leaver(),
                    st.going[g]
                )
            })
            .collect();
        return Err(format!(
            "stopper {s} ({:?}) never exited: groups {held:?} stoppers {:?} up {:?} dead {:?} heard {:?} t {}",
            st.kind,
            w.stoppers.iter().map(|s| (s.m, s.kind, s.start, s.exited, s.reborn)).collect::<Vec<_>>(),
            w.up,
            w.dead,
            w.heard,
            w.t
        ));
    }
    Ok(())
}

/// The page's properties on 800 drawn runs.
pub fn drawn_runs_keep_the_pages_stop_properties() -> Result<(), String> {
    for seed in 1..=800 {
        run(seed).map_err(|why| format!("seed {seed}: {why}"))?;
    }
    Ok(())
}
