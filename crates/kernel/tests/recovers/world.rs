//! Small groups drawn at random, to check the page's properties over many
//! pasts (spec/HEAL.md 2.15, "Which log"). Each draw runs a group of three
//! to five voters under a plain Raft stand-in, as the terms model does:
//! elections at a new term won by a majority whose logs the candidate's is
//! at least as up to date as, appends by any leader still at its term,
//! replication to a follower at or below that term (its log cut where it
//! parts and filled to a drawn index, its commit raised to the leader's,
//! up to that index), and a leader's commit at a majority's match on an
//! entry of its own term, each such write acknowledged. Then copies are
//! lost for good, the rest answer, and the recovery runs.
//!
//! The checks are written apart from `recover.rs`: they read the logs
//! entry by entry, not by runs.

use kernel::recover::{Fx, Log, Outcome, Recover, Run, NEVER};

use super::{same, E, GROUP, INC, T0};

/// Draws a recovery checks.
const DRAWS: u64 = 3_000;
/// Steps a draw runs before its copies are lost.
const STEPS: u64 = 40;

struct Draw(u64);

impl Draw {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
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

/// A leader: its copy, its term and each copy's match.
struct Lead {
    who: usize,
    term: u64,
    matched: Vec<u64>,
}

/// One draw's group after its steps, the voters that answer, and the
/// writes acknowledged.
pub struct Past {
    copies: Vec<Copy>,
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
    fn draw(seed: u64) -> Past {
        let mut d = Draw(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let n = 3 + usize::try_from(d.below(3)).unwrap();
        let majority = n / 2 + 1;
        let mut copies = vec![Copy::default(); n];
        let mut leads: Vec<Lead> = Vec::new();
        let mut acked: Vec<(u64, u64)> = Vec::new();
        for _ in 0..STEPS {
            match d.below(4) {
                0 => {
                    let x = usize::try_from(d.below(n as u64)).unwrap();
                    let term = copies.iter().map(|c| c.term).max().unwrap_or(0) + 1;
                    let me = (copies[x].last_term(), copies[x].last());
                    let voters: Vec<usize> = (0..n)
                        .filter(|&v| v == x || (d.below(3) > 0 && (copies[v].last_term(), copies[v].last()) <= me))
                        .collect();
                    copies[x].term = term;
                    if voters.len() >= majority {
                        for &v in &voters {
                            copies[v].term = term;
                        }
                        let mut matched = vec![0; n];
                        matched[x] = copies[x].last();
                        leads.push(Lead { who: x, term, matched });
                    }
                }
                1 => {
                    let live: Vec<usize> =
                        (0..leads.len()).filter(|&l| copies[leads[l].who].term == leads[l].term).collect();
                    if let Some(&l) = live.get(usize::try_from(d.below(live.len().max(1) as u64)).unwrap()) {
                        let (who, term) = (leads[l].who, leads[l].term);
                        for _ in 0..=d.below(2) {
                            copies[who].log.push(term);
                        }
                        leads[l].matched[who] = copies[who].last();
                    }
                }
                _ => {
                    let live: Vec<usize> =
                        (0..leads.len()).filter(|&l| copies[leads[l].who].term == leads[l].term).collect();
                    let Some(&l) = live.get(usize::try_from(d.below(live.len().max(1) as u64)).unwrap()) else {
                        continue;
                    };
                    let (who, term) = (leads[l].who, leads[l].term);
                    let f = usize::try_from(d.below(n as u64)).unwrap();
                    if f == who || copies[f].term > term {
                        continue;
                    }
                    let lead = copies[who].clone();
                    let prev = common(&copies[f].log, &lead.log);
                    let to = prev + d.below(lead.last() - prev + 1);
                    let c = &mut copies[f];
                    c.term = term;
                    if to > prev {
                        c.log = lead.log[..usize::try_from(to).unwrap()].to_vec();
                    }
                    c.commit = c.commit.max(lead.commit.min(to));
                    let m = &mut leads[l].matched;
                    m[f] = m[f].max(to);
                    let mut ms = m.clone();
                    ms.sort_unstable();
                    let n_at = ms[n - majority];
                    if n_at > lead.commit && lead.at(n_at) == Some(term) {
                        for i in lead.commit + 1..=n_at {
                            acked.push((i, lead.at(i).unwrap()));
                        }
                        copies[who].commit = n_at;
                    }
                }
            }
        }
        let mut alive: Vec<usize> = (0..n).filter(|_| d.below(2) == 0).collect();
        if alive.is_empty() {
            alive.push(usize::try_from(d.below(n as u64)).unwrap());
        }
        Past { copies, alive, acked }
    }

    fn voters(&self) -> Vec<u64> {
        (0..self.copies.len()).map(peer).collect()
    }

    /// The recovery over the copies that answer: its outcome and parts.
    fn recover(&self) -> (Outcome, Fx) {
        let voters = self.voters();
        let mut r = Recover::new(GROUP, INC, &voters, E, false, T0);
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

    fn copy_of(&self, p: u64) -> &Copy {
        &self.copies[usize::try_from(p / 11 - 1).unwrap()]
    }
}

/// Runs `check` over every draw's past and its recovery, naming the first
/// draw it fails on.
fn each(check: impl Fn(&Past, &Fx) -> Result<(), String>) -> Result<(), String> {
    for seed in 1..=DRAWS {
        let past = Past::draw(seed);
        let (out, fx) = past.recover();
        same(&format!("draw {seed}'s outcome"), out, Outcome::Restart)?;
        check(&past, &fx).map_err(|why| format!("draw {seed}: {why}"))?;
    }
    Ok(())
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

/// Where the answering copies meet every majority of the old config, the
/// pick is Raft's own: the last entry's term, then the length, then the
/// lower peer id.
pub fn drawn_recoveries_pick_rafts_order_where_the_answers_meet_every_majority() -> Result<(), String> {
    each(|past, fx| {
        let n = past.copies.len();
        if past.alive.len() < n.div_ceil(2) {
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

/// The restart's config is the answering voters, rising; each agreement is
/// where the copy's log parts from the pick's; the incarnation is one up
/// and the first term the highest an answering copy holds.
pub fn each_drawn_restart_holds_its_config_agreements_and_term() -> Result<(), String> {
    each(|past, fx| {
        let pick = past.copy_of(fx.pick);
        let mut alive = past.alive.clone();
        alive.sort_unstable();
        same("the config", fx.config.clone(), alive.iter().map(|&k| peer(k)).collect::<Vec<_>>())?;
        let agree: Vec<u64> = alive.iter().map(|&k| common(&past.copies[k].log, &pick.log)).collect();
        same("each agreement", fx.agree.clone(), agree)?;
        same("the incarnation", fx.incarnation, INC + 1)?;
        same("the first term", fx.term, alive.iter().map(|&k| past.copies[k].term).max().unwrap())?;
        same("the picked log's range", (fx.first, fx.last), (1, pick.last()))
    })
}
