//! Small groups drawn at random, to check the page's properties over many
//! pasts (spec/HEAL.md 2.15, "Which log"). Each draw runs a group of three
//! to five voters, five in half the draws, and in the even draws a learner,
//! under a plain Raft stand-in, as the terms model does: elections at a new
//! term won by a majority of voters whose logs the candidate's is at least
//! as up to date as; appends to a follower or the learner at or below the
//! leader's term, its log cut where it parts and filled to a drawn index,
//! its commit raised to the leader's up to that index; and a leader's
//! commit at a majority of voters' match on an entry of its own term, each
//! such write acknowledged. Then copies are lost for good, the rest answer,
//! and the recovery runs. The terms model leaves learners out; here a
//! learner's answer counts as a voter's (HEAL 2.15, "The command").
//!
//! The checks are written apart from `recover.rs`: they read the logs
//! entry by entry, not by runs.

use kernel::recover::{Fx, Log, Outcome, Recover, Run, NEVER};

use super::{same, E, GROUP, INC, T0};

/// Pasts drawn.
const DRAWS: u64 = 1_500;
/// Rounds a past runs; after each, the recovery is checked from every set
/// of one or two answering copies, and at the end from every set.
const ROUNDS: u64 = 12;

struct Draw(u64);

impl Draw {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }

    fn at(&mut self, n: usize) -> usize {
        usize::try_from(self.below(n as u64)).unwrap()
    }

    fn shuffle<T>(&mut self, v: &mut [T]) {
        for k in (1..v.len()).rev() {
            v.swap(k, self.at(k + 1));
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Copy {
    term: u64,
    commit: u64,
    /// The term of each entry, index 1 first.
    log: Vec<u64>,
}

impl Copy {
    fn last(&self) -> u64 {
        self.log.len() as u64
    }

    fn last_term(&self) -> u64 {
        self.log.last().copied().unwrap_or(0)
    }

    fn at(&self, i: u64) -> Option<u64> {
        if i == 0 {
            return None;
        }
        self.log.get(usize::try_from(i - 1).unwrap()).copied()
    }
}

/// One draw's group after a round (its voters, then its learner if any),
/// the copies that answer, and the writes acknowledged.
#[derive(Clone)]
pub struct Past {
    copies: Vec<Copy>,
    voters: usize,
    alive: Vec<usize>,
    acked: Vec<(u64, u64)>,
}

fn common(a: &[u64], b: &[u64]) -> u64 {
    a.iter().zip(b).take_while(|(x, y)| x == y).count() as u64
}

fn peer(k: usize) -> u64 {
    11 * (k as u64 + 1)
}

impl Past {
    /// One drawn past, as it stands after each round. A round is an
    /// election at a new term; when a bare majority of voters whose logs are
    /// no more up to date than the candidate's grant it, the leader appends
    /// one or two entries and sends each other copy up to two appends, in a
    /// drawn order, each of which may not come.
    fn draw(seed: u64) -> Vec<Past> {
        let mut d = Draw(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let n = if d.below(2) == 0 { 5 } else { 3 + usize::try_from(d.below(2)).unwrap() };
        let all = n + usize::from(seed.is_multiple_of(2));
        let majority = n / 2 + 1;
        let mut copies = vec![Copy::default(); all];
        let mut acked: Vec<(u64, u64)> = Vec::new();
        let mut states = Vec::new();
        for _ in 0..ROUNDS {
            let x = d.at(n);
            let term = copies.iter().map(|c| c.term).max().unwrap_or(0) + 1;
            copies[x].term = term;
            let key = |c: &Copy| (c.last_term(), c.last());
            let mut up: Vec<usize> = (0..n).filter(|&v| v != x && key(&copies[v]) <= key(&copies[x])).collect();
            d.shuffle(&mut up);
            if up.len() + 1 >= majority {
                for &v in &up[..majority - 1] {
                    copies[v].term = term;
                }
                for _ in 0..=d.below(2) {
                    copies[x].log.push(term);
                }
                let mut matched = vec![0; all];
                matched[x] = copies[x].last();
                let mut sends: Vec<usize> = (0..all).filter(|&f| f != x).flat_map(|f| [f, f]).collect();
                sends.retain(|_| d.below(5) < 2);
                d.shuffle(&mut sends);
                for f in sends {
                    if copies[f].term > term {
                        continue;
                    }
                    let lead = copies[x].clone();
                    let prev = common(&copies[f].log, &lead.log);
                    let to = prev + d.below(lead.last() - prev + 1);
                    let c = &mut copies[f];
                    c.term = term;
                    if to > prev {
                        c.log = lead.log[..usize::try_from(to).unwrap()].to_vec();
                    }
                    c.commit = c.commit.max(lead.commit.min(to));
                    matched[f] = matched[f].max(to);
                    let mut ms = matched[..n].to_vec();
                    ms.sort_unstable();
                    let n_at = ms[n - majority];
                    if n_at > lead.commit && lead.at(n_at) == Some(term) {
                        for i in lead.commit + 1..=n_at {
                            acked.push((i, lead.at(i).unwrap()));
                        }
                        copies[x].commit = n_at;
                    }
                }
            }
            states.push(Past { copies: copies.clone(), voters: n, alive: Vec::new(), acked: acked.clone() });
        }
        states
    }

    /// The same past with the copies in `set`, a bit a copy, answering.
    fn of(&self, set: u32) -> Past {
        let alive = (0..self.copies.len()).filter(|&k| set >> k & 1 == 1).collect();
        Past { alive, ..self.clone() }
    }

    fn answering(&self) -> Vec<u64> {
        self.alive.iter().map(|&k| peer(k)).collect()
    }

    /// The answering voters, rising, or learners.
    fn alive(&self, voters: bool) -> Vec<usize> {
        let mut alive: Vec<usize> = self.alive.iter().copied().filter(|&k| (k < self.voters) == voters).collect();
        alive.sort_unstable();
        alive
    }

    /// The recovery over the copies that answer: its outcome and parts.
    fn recover(&self) -> (Outcome, Fx) {
        let voters: Vec<u64> = (0..self.voters).map(peer).collect();
        let learners: Vec<u64> = (self.voters..self.copies.len()).map(peer).collect();
        let mut r = Recover::new(GROUP, INC, &voters, &learners, E, false, T0);
        for &k in &self.alive {
            let c = &self.copies[k];
            let mut runs: Vec<Run> = Vec::new();
            for (i, &t) in c.log.iter().enumerate() {
                if runs.last().is_none_or(|r| r.term != t) {
                    runs.push(Run { first: i as u64 + 1, term: t });
                }
            }
            r.answered(peer(k), &Log { term: c.term, commit: c.commit, last: c.last(), runs: &runs });
        }
        let mut fx = Fx::new();
        let out = r.look(T0 + E, &vec![NEVER; voters.len()], &mut fx);
        (out, fx)
    }

    /// Whether Raft's own order over the answering copies picks a log that
    /// lacks an entry one of them knows is committed: Raft's Figure 8.
    fn figure_8(&self) -> bool {
        let key = |k: usize| (self.copies[k].last_term(), self.copies[k].last(), core::cmp::Reverse(k));
        let Some(raft) = self.alive.iter().copied().max_by_key(|&k| key(k)) else {
            return false;
        };
        let pick = &self.copies[raft];
        self.alive.iter().any(|&k| (1..=self.copies[k].commit).any(|i| pick.at(i) != self.copies[k].at(i)))
    }

    fn copy_of(&self, p: u64) -> &Copy {
        &self.copies[usize::try_from(p / 11 - 1).unwrap()]
    }
}

/// The sets of copies that answer a drawn past, a bit a copy: after the
/// last round every set, else each of one or two copies.
fn sets(drawn: &Past, end: bool) -> impl Iterator<Item = u32> {
    (1..1u32 << drawn.copies.len()).filter(move |s| end || s.count_ones() <= 2)
}

/// Runs `check` over every draw's past and each set of copies that may
/// answer, naming the first it fails on.
fn each(check: impl Fn(&Past, &Fx) -> Result<(), String>) -> Result<(), String> {
    for seed in 1..=DRAWS {
        let states = Past::draw(seed);
        for (round, drawn) in states.iter().enumerate() {
            let end = round + 1 == states.len();
            for set in sets(drawn, end) {
                let past = drawn.of(set);
                let (out, fx) = past.recover();
                // Learners alone make no config.
                let want = if past.alive(true).is_empty() { Outcome::Empty } else { Outcome::Restart };
                same(&format!("draw {seed}'s outcome"), out, want)?;
                if out == Outcome::Restart {
                    check(&past, &fx).map_err(|why| {
                        format!("draw {seed}, round {round}, answering {:?}: {why}", past.answering())
                    })?;
                }
            }
        }
    }
    Ok(())
}

/// The draws reach Raft's Figure 8 (HEAL 2.15, "Which log"): in some drawn
/// past Raft's own order over the answering copies would lose an entry
/// one of them knows is committed, the case the known order is for.
///
/// About one draw in a hundred does (16 of these 1,500). Lossier sends
/// reach it no more often, and five voters in more of the draws would
/// draw fewer groups of three and four.
pub fn the_draws_reach_rafts_figure_8() -> Result<(), String> {
    for seed in 1..=DRAWS {
        let states = Past::draw(seed);
        for (round, drawn) in states.iter().enumerate() {
            if sets(drawn, round + 1 == states.len()).any(|set| drawn.of(set).figure_8()) {
                return Ok(());
            }
        }
    }
    Err(format!("no draw of {DRAWS} reaches it"))
}

/// The picked log holds every entry an answering copy knows is committed.
pub fn no_drawn_recovery_loses_an_entry_an_answering_copy_knows_is_committed() -> Result<(), String> {
    each(|past, fx| {
        let pick = past.copy_of(fx.pick);
        for &k in &past.alive {
            let c = &past.copies[k];
            for i in 1..=c.commit {
                if pick.at(i) != c.at(i) {
                    return Err(format!(
                        "copy {} knows index {i} committed and the pick {} lacks it",
                        peer(k),
                        fx.pick
                    ));
                }
            }
        }
        Ok(())
    })
}

/// Where the answering voters meet every majority of the old config, the
/// pick is Raft's own over the answering copies, the learner among them:
/// the last entry's term, then the length, then the lower peer id.
pub fn drawn_recoveries_pick_rafts_order_where_the_answers_meet_every_majority() -> Result<(), String> {
    each(|past, fx| {
        if past.alive(true).len() < past.voters.div_ceil(2) {
            return Ok(());
        }
        let raft = past
            .alive
            .iter()
            .map(|&k| (past.copies[k].last_term(), past.copies[k].last(), core::cmp::Reverse(peer(k))))
            .max()
            .unwrap();
        same("the pick", fx.pick, raft.2 .0)
    })
}

/// The listing names exactly the entries an answering copy holds that the
/// picked log lacks, each once, by term then index, each span held whole
/// by its holder.
pub fn each_drawn_listing_names_exactly_the_writes_the_pick_lacks() -> Result<(), String> {
    each(|past, fx| {
        let pick = past.copy_of(fx.pick);
        let mut lacks: Vec<(u64, u64)> = Vec::new();
        for &k in &past.alive {
            let c = &past.copies[k];
            for i in 1..=c.last() {
                let t = c.at(i).unwrap();
                if pick.at(i) != Some(t) && !lacks.contains(&(t, i)) {
                    lacks.push((t, i));
                }
            }
        }
        lacks.sort_unstable();
        let mut listed: Vec<(u64, u64)> = Vec::new();
        for l in &fx.lost {
            let holder = past.copy_of(l.holder);
            for i in l.from..=l.to {
                if holder.at(i) != Some(l.term) {
                    return Err(format!("{l:?} names index {i}, which its holder does not hold at that term"));
                }
                listed.push((l.term, i));
            }
        }
        same("the order of the listing", listed.windows(2).all(|w| w[0] < w[1]), true)?;
        same("the entries listed", listed, lacks)
    })
}

/// Every acknowledged write is in the picked log, listed, or past the
/// highest known commit, as the listing's mark says.
pub fn each_drawn_acknowledged_write_is_kept_listed_or_past_the_known_commit() -> Result<(), String> {
    each(|past, fx| {
        let pick = past.copy_of(fx.pick);
        let known = past.alive.iter().map(|&k| past.copies[k].commit).max().unwrap_or(0);
        same("the highest known commit", fx.past, known)?;
        for &(i, t) in &past.acked {
            let listed = fx.lost.iter().any(|l| l.term == t && l.from <= i && i <= l.to);
            if pick.at(i) != Some(t) && !listed && i <= known {
                return Err(format!("the write at index {i} of term {t} was acknowledged and is lost unlisted"));
            }
        }
        Ok(())
    })
}

/// The restart's config is the answering voters, rising, and its learners
/// the answering learners; each agreement, the config's then the
/// learners', is where the copy's log parts from the pick's; the
/// incarnation is one up and the first term the highest an answering copy
/// holds.
pub fn each_drawn_restart_holds_its_config_agreements_and_term() -> Result<(), String> {
    each(|past, fx| {
        let pick = past.copy_of(fx.pick);
        let (voters, learners) = (past.alive(true), past.alive(false));
        let peers = |ks: &[usize]| ks.iter().map(|&k| peer(k)).collect::<Vec<_>>();
        same("the config", fx.config.clone(), peers(&voters))?;
        same("the learners", fx.learners.clone(), peers(&learners))?;
        let kept: Vec<usize> = voters.iter().chain(&learners).copied().collect();
        let agree: Vec<u64> = kept.iter().map(|&k| common(&past.copies[k].log, &pick.log)).collect();
        same("each agreement", fx.agree.clone(), agree)?;
        same("the incarnation", fx.incarnation, INC + 1)?;
        same("the first term", fx.term, kept.iter().map(|&k| past.copies[k].term).max().unwrap())?;
        same("the picked log's range", (fx.first, fx.last), (1, pick.last()))
    })
}
