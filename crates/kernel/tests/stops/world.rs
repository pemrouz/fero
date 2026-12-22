//! Drawn runs of a few machines and groups through a stop (HEAL 2.7): a
//! drain or a leave at any time, links cut and back, crashes, writes. Each
//! group's leader is a `Heal` fed the world's answers, each leaver's group
//! a `Going`, and the stopping server's `Stop` takes its threads' report
//! from the world's own truth. The world holds the page's properties on
//! every run, read from that truth, never from what the kernel says:
//! - every group is led, at rest, by a machine not stopping, once one can
//!   lead it;
//! - no group loses its majority to a leave: a removal never takes a group
//!   below a majority of live voters, a yes comes only while the voters
//!   but the leaver that answered within `answer.ms` are a majority, and
//!   the leaver goes leading no group, the voters but it a majority of
//!   each (the model's `ExitSafe`);
//! - the leaver goes only as `clean-stop.2` says: every voter left holds
//!   every entry it holds;
//! - a drained server leads nothing at rest that another voter could lead.

use alloc::collections::BTreeMap;

use kernel::heal::Heal;
use kernel::members::{DRAINED, DRAINING, RETIRING};
use kernel::stop::{self, Exit, Going, Kind, Report, Stop};

use super::{dials, LEAVE};
use crate::heals::{healthy, peer, peers, updated, Built, Draw, Got, St, ANSWER, M, NOW, OPTS, UP, W};

/// The most machines.
const MOST: u8 = 5;

struct Group {
    voters: Vec<u8>,
    learners: Vec<u8>,
    placement: Vec<u8>,
    placed_at: u64,
    leader: Option<u8>,
    heal: Heal,
    /// Each machine's log end.
    log: [u64; MOST as usize],
    commit: u64,
    /// The own-log index of the last config entry.
    cfg: u64,
}

struct World {
    n: u8,
    up: [bool; MOST as usize],
    /// A crashed machine silent past `evict.after`.
    gone: [bool; MOST as usize],
    /// When each machine last went down.
    down_at: [u64; MOST as usize],
    cut: [[bool; MOST as usize]; MOST as usize],
    /// What the others last heard each machine's pings say.
    heard: [u8; MOST as usize],
    groups: Vec<Group>,
    /// The stopping server, its kind and its stop once asked.
    stopper: u8,
    kind: Kind,
    stop: Option<Stop>,
    going: Vec<Going>,
    exited: bool,
    t: u64,
}

impl World {
    fn reach(&self, a: u8, b: u8) -> bool {
        let (x, y) = (usize::from(a), usize::from(b));
        self.up[x] && self.up[y] && !self.cut[x][y] && !self.cut[y][x]
    }

    fn stopping(&self, m: u8) -> bool {
        m == self.stopper && self.stop.is_some()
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
        if m == self.stopper {
            self.stop.as_ref().map_or(0, Stop::flags)
        } else {
            0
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
        down_at: [0; MOST as usize],
        cut: [[false; MOST as usize]; MOST as usize],
        heard: [0; MOST as usize],
        groups: Vec::new(),
        stopper: u8::try_from(d.below(u64::from(n))).unwrap(),
        kind: if d.one_in(2) { Kind::Drain } else { Kind::Leave },
        stop: None,
        going: Vec::new(),
        exited: false,
        t: 0,
    };
    let all: Vec<u8> = (0..n).collect();
    for _ in 0..groups {
        let mut voters = d.some(&all, 3, 3);
        voters.sort_unstable();
        let leader = voters[usize::try_from(d.below(3)).unwrap()];
        let mut heal = Heal::new(OPTS);
        heal.lead(10);
        heal.stop_dials(dials(false));
        w.groups.push(Group {
            placement: voters.clone(),
            voters,
            learners: Vec::new(),
            placed_at: 9,
            leader: Some(leader),
            heal,
            log: [10; MOST as usize],
            commit: 10,
            cfg: 10,
        });
        w.going.push(Going::new());
    }
    let start = 1 + d.below(40);
    let steps = 200;
    for k in 0..steps {
        w.t += d.below(400);
        let calm = k >= steps - 60;
        if k == start {
            w.stop = Some(Stop::new(w.kind, w.now(), LEAVE, 1));
            for grp in &mut w.groups {
                if grp.leader == Some(w.stopper) {
                    grp.heal.stopping(Some(w.kind));
                    grp.heal.calls(false);
                }
            }
        }
        // Pings: each machine's flags heard, now and then (they lag).
        for m in 0..n {
            if w.up[usize::from(m)] && (calm || d.one_in(3)) {
                w.heard[usize::from(m)] = w.flags(m);
                if m == w.stopper {
                    if let Some(s) = w.stop.as_mut() {
                        s.said();
                    }
                }
            }
        }
        // Links cut and back, crashes and restarts, but not in the calm.
        if !calm {
            if d.one_in(8) {
                let (a, b) =
                    (usize::try_from(d.below(u64::from(n))).unwrap(), usize::try_from(d.below(u64::from(n))).unwrap());
                w.cut[a][b] = !w.cut[a][b];
            }
            if d.one_in(25) {
                let m = u8::try_from(d.below(u64::from(n))).unwrap();
                if m != w.stopper || w.exited {
                    let i = usize::from(m);
                    if w.up[i] {
                        w.up[i] = false;
                        w.down_at[i] = w.t;
                        w.gone[i] = d.one_in(3);
                    } else if !(m == w.stopper && w.exited) {
                        w.up[i] = true;
                        w.gone[i] = false;
                    }
                }
            }
        } else {
            w.cut = [[false; MOST as usize]; MOST as usize];
            for m in 0..n {
                if !(m == w.stopper && w.exited) {
                    w.up[usize::from(m)] = true;
                    w.gone[usize::from(m)] = false;
                }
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
                    let grp = &mut w.groups[g];
                    grp.leader = Some(l);
                    grp.heal = Heal::new(OPTS);
                    grp.heal.lead(grp.log[usize::from(l)]);
                    grp.heal.stop_dials(dials(false));
                    if w.stop.is_some() && l == w.stopper {
                        grp.heal.stopping(Some(w.kind));
                        grp.heal.calls(false);
                    }
                }
            }
            let Some(l) = w.groups[g].leader.filter(|&l| w.up[usize::from(l)]) else { continue };
            // A write, refused by a leader that appended its own removal.
            if !calm && d.one_in(3) && stop::writes(peer(l), &peers(&w.groups[g].voters)) {
                let li = usize::from(l);
                w.groups[g].log[li] += 1;
            }
            // Appends reach the followers the leader reaches.
            let members: Vec<u8> = w.groups[g].voters.iter().chain(&w.groups[g].learners).copied().collect();
            for &m in &members {
                if m != l && w.reach(l, m) && (calm || !d.one_in(4)) {
                    let top = w.groups[g].log[usize::from(l)];
                    w.groups[g].log[usize::from(m)] = top;
                }
            }
            w.groups[g].commit = w.commit_of(g).max(w.groups[g].commit);
            // The leaver's ask and the leader's yes.
            if w.kind == Kind::Leave && w.stop.as_ref().is_some_and(Stop::goes) && !w.exited {
                let s = w.stopper;
                let now = w.now();
                if members.contains(&s) && s != l && w.reach(s, l) && w.going[g].ask(now, crate::heals::AGAIN) {
                    w.groups[g].heal.leave(peer(s), now);
                }
            }
            // The leader's step on the world's facts.
            let view = w.view(l, g);
            let mut b: Built = view.build();
            core::mem::swap(&mut b.heal, &mut w.groups[g].heal);
            for &m in &members {
                if m != l && w.reach(l, m) {
                    b.heal.answer(peer(m), w.groups[g].log[usize::from(m)], false, w.now());
                }
            }
            let got = b.step(w.now());
            let yes = b.heal.yes();
            core::mem::swap(&mut b.heal, &mut w.groups[g].heal);
            if let Some((p, index)) = yes {
                let s = w.stopper;
                // A yes only while the voters but the leaver that answered
                // within `answer.ms` are a majority (`clean-stop.2`, can
                // commit without it).
                if !w.lately_majority(&w.groups[g].voters, s) {
                    return Err(format!(
                        "a yes for group {g} without a live majority but the leaver: voters {:?} leader {l} up {:?} cut {:?} t {} index {index}",
                        w.groups[g].voters, w.up, w.cut, w.t
                    ));
                }
                if peer(s) == p && w.reach(s, l) {
                    let last = w.groups[g].log[usize::from(s)];
                    w.going[g].yes(index, last);
                }
            }
            apply(&mut w, g, l, got)?;
        }
        // The stopping server's report and its exit.
        if !w.exited && w.up[usize::from(w.stopper)] {
            if let Some(r) = report(&mut w) {
                let now = w.now();
                let s = w.stop.as_mut().unwrap();
                s.told(0, r);
                match s.exit(now) {
                    Exit::Wait => {}
                    Exit::Clean => {
                        exits_clean(&w)?;
                        w.exited = true;
                        w.up[usize::from(w.stopper)] = false;
                    }
                    Exit::Due => {
                        w.exited = true;
                        w.up[usize::from(w.stopper)] = false;
                    }
                }
            }
        }
    }
    at_rest(&w)
}

/// The world's own report of the stopping server's groups.
fn report(w: &mut World) -> Option<Report> {
    w.stop.as_ref()?;
    let s = w.stopper;
    let mut r = Report::default();
    let me = w.view(s, 0).build();
    for g in 0..w.groups.len() {
        let grp = &w.groups[g];
        let member = grp.voters.contains(&s) || grp.learners.contains(&s);
        if !member && w.kind == Kind::Drain {
            continue;
        }
        let held = match w.kind {
            Kind::Drain if grp.leader == Some(s) => grp
                .voters
                .iter()
                .any(|&v| v != s && !w.gone[usize::from(v)] && w.heard[usize::from(v)] & (DRAINING | RETIRING) == 0),
            Kind::Drain => {
                let leader = grp.leader.map_or(0, peer);
                let view = w.view(s, g).build();
                !stop::free(peer(s), leader, &peers(&grp.voters), &view.machines)
            }
            // A group it leads is held until handed over, as a group it is
            // in is until its yes holds (the model's `Exit`).
            Kind::Leave => {
                let last = grp.log[usize::from(s)];
                member && (grp.leader == Some(s) || !w.going[g].kept(last))
            }
        };
        if held {
            r.held += 1;
            if stop::carried(peer(s), &peers(&w.groups[g].voters), &me.machines) {
                r.carried += 1;
            }
        }
    }
    Some(r)
}

/// A step's change, applied to the world at once.
fn apply(w: &mut World, g: usize, l: u8, got: Got) -> Result<(), String> {
    let before = w.live_majority(&w.groups[g].voters, None);
    let was = format!(
        "voters {:?} learners {:?} leader {l} up {:?} gone {:?} leaver {:?} stopper {} {:?}",
        w.groups[g].voters,
        w.groups[g].learners,
        w.up,
        w.gone,
        w.groups[g].heal.leaver(),
        w.stopper,
        w.kind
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
                let grp = &mut w.groups[g];
                grp.leader = Some(to);
                grp.heal = Heal::new(OPTS);
                grp.heal.lead(grp.log[usize::from(to)]);
                grp.heal.stop_dials(dials(false));
                if w.stop.is_some() && to == w.stopper {
                    grp.heal.stopping(Some(w.kind));
                    grp.heal.calls(false);
                }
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

/// The leaver's clean exit (`clean-stop.2`) and the drain's.
fn exits_clean(w: &World) -> Result<(), String> {
    let s = w.stopper;
    for (g, grp) in w.groups.iter().enumerate() {
        if !grp.voters.contains(&s) {
            continue;
        }
        if w.kind == Kind::Drain {
            continue;
        }
        if grp.leader == Some(s) {
            return Err(format!("the leaver went still leading group {g}"));
        }
        let left = grp.voters.iter().filter(|&&v| v != s).count();
        if left * 2 <= grp.voters.len() {
            return Err(format!("the leaver went from group {g} with the voters left no majority: {:?}", grp.voters));
        }
        let mine = grp.log[usize::from(s)];
        for &v in grp.voters.iter().filter(|&&v| v != s) {
            if grp.log[usize::from(v)] < mine {
                return Err(format!(
                    "the leaver went from group {g} holding {mine}, past voter {v}'s {}",
                    grp.log[usize::from(v)]
                ));
            }
        }
    }
    Ok(())
}

/// At the run's end, after the calm: every group led by a machine not
/// stopping once one can lead it; a drained server leads nothing another
/// voter could lead.
fn at_rest(w: &World) -> Result<(), String> {
    if w.stop.is_none() || w.exited {
        return Ok(());
    }
    let s = w.stopper;
    for (g, grp) in w.groups.iter().enumerate() {
        if grp.leader != Some(s) {
            continue;
        }
        let other = grp
            .voters
            .iter()
            .any(|&v| v != s && w.up[usize::from(v)] && w.heard[usize::from(v)] & (DRAINING | RETIRING) == 0);
        if other {
            let drained = w.stop.as_ref().is_some_and(|x| x.flags() & DRAINED != 0);
            let logs: Vec<u64> = grp.voters.iter().map(|&v| grp.log[usize::from(v)]).collect();
            return Err(format!(
                "at rest the stopping server {s} ({:?}, drained {drained}) still leads group {g}, which another voter could lead: voters {:?} logs {logs:?} heard {:?} up {:?} t {}",
                w.kind, grp.voters, w.heard, w.up, w.t
            ));
        }
    }
    Ok(())
}

/// The page's properties on 600 drawn runs.
pub fn drawn_runs_keep_the_pages_stop_properties() -> Result<(), String> {
    for seed in 1..=600 {
        run(seed).map_err(|why| format!("seed {seed}: {why}"))?;
    }
    Ok(())
}
