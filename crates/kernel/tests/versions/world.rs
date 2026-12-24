//! Drawn runs of a group's copies through raises (HEAL 2.14): three
//! copies, each on a build drawn with what it can run, going down and
//! coming back, now and then on another build, old code among them; raises
//! of the resource and fold versions asked at any time, the write gate
//! altered, writes asked, the lead moving, and each copy applying the
//! group's log through its `Gate`. Each copy has its own home table, which
//! applies the home log at its own pace, and applies its own log behind
//! what it holds by a drawn amount, so a leader can judge on a table that
//! lags what its group took up and on a log it holds and has not applied.
//! The world holds the page's properties on every run, read from its own
//! truth:
//! - no version is raised past what a copy in the config can run, none is
//!   taken up while a copy of the group is down or on a build that cannot
//!   speak it, and no copy whose build cannot speak or run what its logs
//!   name stands;
//! - no version is ever lowered, in a home table or a group's take-up;
//! - no copy folds an entry under another version than the one in force
//!   at its index, nor under one its build does not run;
//! - no write is taken while the settings in force in the group, its last
//!   take-up before the write, say read-only.

use kernel::home::{Home, Own};
use kernel::version::{self, Build, Gate, Held, Pair, Take};

use super::{fold, settings, settings_taken, version as version_record, version_taken};
use crate::heals::{healthy, peers, Built, Draw, A, B, C, HASH};

const COPIES: [u8; 3] = [A, B, C];

/// An entry of the group's own log: a system record, or a write.
#[derive(Clone)]
enum Entry {
    Record(Vec<u8>, Option<Pair>),
    Write,
}

struct Copy {
    build: Build,
    up: bool,
    /// Its own home table, and how many home log records it applied.
    home: Home,
    seen: usize,
    own: Own,
    gate: Gate,
    /// How many entries it holds, and how many it applied.
    held: usize,
    applied: usize,
    /// It met a fold it cannot run: it applies nothing more.
    stuck: bool,
}

fn drawn_build(d: &mut Draw) -> Build {
    let highest = 1 + u8::try_from(d.below(3)).unwrap();
    let mut folds = vec![(1, 1)];
    if d.one_in(2) {
        folds.push((1, 2));
    }
    if d.one_in(3) {
        folds.push((1, 3));
    }
    Build::new(1, highest, &folds)
}

/// The fold record and the take-ups last in `log`'s first `held` entries.
fn held_of(log: &[Entry], held: usize) -> Held {
    let mut h = Held::default();
    for e in &log[..held] {
        if let Entry::Record(bytes, pair) = e {
            if pair.is_some() {
                h.fold = *pair;
            }
            let (v, s) = taken(bytes);
            h.version = h.version.max(v);
            h.settings = h.settings.max(s);
        }
    }
    h
}

/// The resource and settings versions a take-up record names, 0 for none.
fn taken(bytes: &[u8]) -> (u8, u64) {
    let mut own = Own::new(1);
    if own.apply(1, bytes).is_err() {
        return (0, 0);
    }
    (own.version().map_or(0, |(v, _)| v), own.settings().map_or(0, |(s, _)| s))
}

/// One drawn run; `Err` names the first property it breaks.
#[allow(clippy::too_many_lines)]
fn run(seed: u64) -> Result<(), String> {
    let mut d = Draw(seed);
    let mut tables: Built = healthy().build();
    // The home table holds the group's record, its voters the three copies;
    // the home log's records after it, from index 100, and the table that
    // holds them all, the home group's leader's.
    let mut home: Home = tables.home.clone();
    let mut hlog: Vec<Vec<u8>> = Vec::new();
    append(&mut hlog, &mut home, settings(1, &HASH, None));
    append(&mut hlog, &mut home, version_record(1));
    // Whether each settings version, by its number, is read-only.
    let mut shut = vec![false, false];
    let mut copies: Vec<Copy> = (0..3)
        .map(|_| Copy {
            build: Build::new(1, 1, &[(1, 1)]),
            up: true,
            home: tables.home.clone(),
            seen: 0,
            own: Own::new(1),
            gate: Gate::new(),
            held: 0,
            applied: 0,
            stuck: false,
        })
        .collect();
    let mut log: Vec<Entry> = Vec::new();
    let mut leader = 0usize;
    let mut last_version = [0u8; 4];
    let mut last_taken = [0u8; 3];
    let say = |t: &mut Built, k: usize, b: &Build, up: bool| {
        let n = if k == 0 { 0 } else { t.machines.server(crate::heals::peer(COPIES[k])).unwrap() };
        if up {
            let (lo, hi) = b.range();
            t.words.spoke(n, lo, hi, b.folds());
        } else {
            t.words.down(n);
        }
    };
    for (k, c) in copies.iter().enumerate() {
        say(&mut tables, k, &c.build, true);
    }
    for _ in 0..120 {
        match d.below(9) {
            // A copy goes down, or comes back, now and then on another build.
            0 => {
                let k = usize::try_from(d.below(3)).unwrap();
                if copies[k].up {
                    copies[k].up = false;
                    say(&mut tables, k, &copies[k].build, false);
                } else {
                    if d.one_in(2) {
                        copies[k].build = drawn_build(&mut d);
                    }
                    copies[k].up = true;
                    say(&mut tables, k, &copies[k].build, true);
                }
            }
            // A raise of the resource version.
            1 => {
                let v = home.version() + 1;
                if v <= 3 && version::raise(v, &home, &tables.machines, &tables.words).goes() {
                    for (k, c) in copies.iter().enumerate() {
                        if !c.build.speaks(v) {
                            return Err(format!("version {v} raised past copy {k}'s build"));
                        }
                    }
                    append(&mut hlog, &mut home, version_record(v));
                }
            }
            // The write gate altered.
            2 => {
                let s = home.settings().map_or(1, |s| s.version) + 1;
                let why = if d.one_in(2) { Some("a move") } else { None };
                append(&mut hlog, &mut home, settings(s, &HASH, why));
                shut.push(why.is_some());
            }
            // A leader that stands: a take-up, a fold raise or due, a write.
            _ => {
                let up_standing: Vec<usize> = (0..3).filter(|&k| copies[k].up && copies[k].gate.stands()).collect();
                if !copies[leader].up || !copies[leader].gate.stands() || d.one_in(4) {
                    // The lead moves, now and then while the leader stands.
                    if up_standing.is_empty() {
                        continue;
                    }
                    let k = up_standing[draw_to(&mut d, up_standing.len() - 1)];
                    // A new leader holds the whole log.
                    leader = k;
                    copies[k].held = log.len();
                }
                let c = &copies[leader];
                let held = held_of(&log, c.held);
                let v = peers(&COPIES);
                let entry = if let Some(t) =
                    version::take(&c.home, &c.own, &c.build, &v, &[], &tables.machines, &tables.words)
                {
                    match t {
                        Take::Settings(s) => Some(Entry::Record(settings_taken(s), None)),
                        Take::Version(x) => {
                            // A take-up only once every copy of the group
                            // is up on a build that speaks it.
                            if let Some(k) = (0..3).find(|&k| !copies[k].up || !copies[k].build.speaks(x)) {
                                return Err(format!("version {x} taken up while copy {k} cannot speak it"));
                            }
                            Some(Entry::Record(version_taken(x), None))
                        }
                    }
                } else if let Some(p) = version::fold_due(held, &c.build, &v, &[], &tables.machines, &tables.words) {
                    Some(Entry::Record(fold(p), Some(p)))
                } else if let Some(&p) = c.build.folds().iter().max().filter(|&&p| held.fold.is_some_and(|f| p > f)) {
                    version::fold_raise(p, &v, &[], &tables.machines, &tables.words)
                        .then(|| Entry::Record(fold(p), Some(p)))
                } else {
                    let mut g = c.gate;
                    g.read(&c.home, &c.own, &c.build, held);
                    if g.writes() == 0 {
                        // The settings in force: the group's last take-up.
                        let s = held_of(&log, log.len()).settings;
                        if shut[usize::try_from(s).unwrap()] {
                            return Err(format!("a write taken while settings {s}, in force, say read-only"));
                        }
                        Some(Entry::Write)
                    } else {
                        None
                    }
                };
                if let Some(e) = entry {
                    log.push(e);
                    copies[leader].held = log.len();
                }
            }
        }
        // Appends reach the copies that are up; each applies the home log
        // and what it holds, each to a drawn point.
        let len = log.len();
        for (k, c) in copies.iter_mut().enumerate() {
            if !c.up {
                continue;
            }
            let to = if d.one_in(2) { hlog.len() } else { c.seen + draw_to(&mut d, hlog.len() - c.seen) };
            while c.seen < to {
                c.home.apply(100 + u64::try_from(c.seen).unwrap(), &hlog[c.seen]).expect("a home record");
                c.seen += 1;
            }
            c.held = len;
            let upto = if d.one_in(2) { c.held } else { c.applied + draw_to(&mut d, c.held - c.applied) };
            while c.applied < upto && !c.stuck {
                let at = u64::try_from(c.applied).unwrap() + 10;
                match &log[c.applied] {
                    Entry::Record(bytes, _) => {
                        c.own.apply(at, bytes).expect("a group record");
                    }
                    Entry::Write => {
                        c.gate.read(&c.home, &c.own, &c.build, held_of(&log, c.held));
                        if !c.gate.applies() {
                            c.stuck = true;
                            break;
                        }
                        let truth = held_of(&log, c.applied).fold;
                        if c.gate.fold() != truth {
                            return Err(format!("copy {k} folds entry {at} under {:?}, not {truth:?}", c.gate.fold()));
                        }
                        if truth.is_some_and(|p| !c.build.runs(p)) {
                            return Err(format!("copy {k} folds under {truth:?}, which its build does not run"));
                        }
                    }
                }
                c.applied += 1;
            }
            c.gate.read(&c.home, &c.own, &c.build, held_of(&log, c.held));
            let named = held_of(&log, c.held);
            let fits = c.build.speaks(c.home.version())
                && c.build.speaks(named.version)
                && named.fold.is_none_or(|p| c.build.runs(p));
            if c.gate.stands() && !fits {
                return Err(format!("copy {k} stands on a build that cannot run what its logs name"));
            }
        }
        let now = [home.version(), copies[0].home.version(), copies[1].home.version(), copies[2].home.version()];
        for (t, (&was, &is)) in last_version.iter().zip(&now).enumerate() {
            if is < was {
                return Err(format!("home table {t}'s version lowered"));
            }
        }
        last_version = now;
        for (k, c) in copies.iter().enumerate() {
            let v = c.own.version().map_or(0, |(v, _)| v);
            if v < last_taken[k] {
                return Err(format!("copy {k}'s take-up lowered"));
            }
            last_taken[k] = v;
        }
    }
    Ok(())
}

/// Appends `r` to the home log, at index 100 and on, and applies it to the
/// table that holds the whole log.
fn append(hlog: &mut Vec<Vec<u8>>, home: &mut Home, r: Vec<u8>) {
    home.apply(100 + u64::try_from(hlog.len()).unwrap(), &r).expect("a home record");
    hlog.push(r);
}

/// A count drawn from 0 to `n`.
fn draw_to(d: &mut Draw, n: usize) -> usize {
    usize::try_from(d.below(u64::try_from(n).unwrap() + 1)).unwrap()
}

/// The page's properties on 1,000 drawn runs.
pub fn drawn_runs_keep_the_pages_version_properties() -> Result<(), String> {
    for seed in 1..=1_000 {
        run(seed).map_err(|why| format!("seed {seed}: {why}"))?;
    }
    Ok(())
}
