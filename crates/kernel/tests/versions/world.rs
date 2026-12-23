//! Drawn runs of a group's copies through raises (HEAL 2.14): three
//! copies, each on a build drawn with what it can run, going down and
//! coming back, now and then on another build, old code among them; raises
//! of the resource and fold versions asked at any time, the write gate
//! altered, writes asked, and each copy applying the group's log through
//! its `Gate`. The world holds the page's properties on every run, read
//! from its own truth:
//! - no version is raised past what a copy in the config can run, and no
//!   copy whose build cannot speak or run what its logs name stands;
//! - no version is ever lowered, in the home table or a group's take-up;
//! - no copy folds an entry under another version than the one in force
//!   at its index, nor under one its build does not run;
//! - every write is refused while the gate is read-only.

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
    // The home table holds the group's record, its voters the three copies.
    let mut home: Home = tables.home.clone();
    home.apply(100, &settings(1, &HASH, None)).expect("settings");
    home.apply(101, &version_record(1)).expect("a version");
    let mut index = 102;
    let mut copies: Vec<Copy> = (0..3)
        .map(|_| Copy {
            build: Build::new(1, 1, &[(1, 1)]),
            up: true,
            own: Own::new(1),
            gate: Gate::new(),
            held: 0,
            applied: 0,
            stuck: false,
        })
        .collect();
    let mut log: Vec<Entry> = Vec::new();
    let mut leader = 0usize;
    let mut last_version = home.version();
    let say = |t: &mut Built, k: usize, b: &Build, up: bool| {
        let n = if k == 0 { 0 } else { t.machines.server(crate::heals::peer(COPIES[k])).unwrap() };
        if up {
            let (lo, hi) = b.range();
            t.codes.spoke(n, lo, hi, b.folds());
        } else {
            t.codes.down(n);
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
                if v <= 3 && version::raise(v, &home, &tables.machines, &tables.codes).goes() {
                    for (k, c) in copies.iter().enumerate() {
                        if !c.build.speaks(v) {
                            return Err(format!("version {v} raised past copy {k}'s build"));
                        }
                    }
                    home.apply(index, &version_record(v)).expect("a version");
                    index += 1;
                }
            }
            // The write gate altered.
            2 => {
                let s = home.settings().map_or(1, |s| s.version) + 1;
                let why = if d.one_in(2) { Some("a move") } else { None };
                home.apply(index, &settings(s, &HASH, why)).expect("settings");
                index += 1;
            }
            // A leader that stands: a take-up, a fold raise or due, a write.
            _ => {
                let up_standing: Vec<usize> = (0..3).filter(|&k| copies[k].up && copies[k].gate.stands()).collect();
                if !copies[leader].up || !copies[leader].gate.stands() {
                    let Some(&k) = up_standing.first() else { continue };
                    // A new leader holds the whole log.
                    leader = k;
                    copies[k].held = log.len();
                }
                let c = &copies[leader];
                let held = held_of(&log, c.held);
                let v = peers(&COPIES);
                let entry = if let Some(t) =
                    version::take(&home, &c.own, &c.build, &v, &[], &tables.machines, &tables.codes)
                {
                    match t {
                        Take::Settings(s) => Some(Entry::Record(settings_taken(s), None)),
                        Take::Version(x) => Some(Entry::Record(version_taken(x), None)),
                    }
                } else if let Some(p) = version::fold_due(held, &c.build, &v, &[], &tables.machines, &tables.codes) {
                    Some(Entry::Record(fold(p), Some(p)))
                } else if let Some(&p) = c.build.folds().iter().max().filter(|&&p| held.fold.is_some_and(|f| p > f)) {
                    version::fold_raise(p, &v, &[], &tables.machines, &tables.codes)
                        .then(|| Entry::Record(fold(p), Some(p)))
                } else {
                    let mut g = c.gate;
                    g.read(&home, &c.own, &c.build, held);
                    if g.writes() == 0 {
                        if home.settings().is_some_and(|s| s.read_only) {
                            return Err("a write taken while the gate is read-only".into());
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
        // Appends reach the copies that are up; each applies what it holds.
        let len = log.len();
        for (k, c) in copies.iter_mut().enumerate() {
            if !c.up {
                continue;
            }
            c.held = len;
            while c.applied < c.held && !c.stuck {
                let at = u64::try_from(c.applied).unwrap() + 10;
                match &log[c.applied] {
                    Entry::Record(bytes, _) => {
                        c.own.apply(at, bytes).expect("a group record");
                    }
                    Entry::Write => {
                        c.gate.read(&home, &c.own, &c.build, held_of(&log, c.held));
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
            c.gate.read(&home, &c.own, &c.build, held_of(&log, c.held));
            let named = held_of(&log, c.held);
            let fits = c.build.speaks(home.version())
                && c.build.speaks(named.version)
                && named.fold.is_none_or(|p| c.build.runs(p));
            if c.gate.stands() && !fits {
                return Err(format!("copy {k} stands on a build that cannot run what its logs name"));
            }
        }
        if home.version() < last_version {
            return Err("the home table's version lowered".into());
        }
        last_version = home.version();
    }
    Ok(())
}

/// The page's properties on 1,000 drawn runs.
pub fn drawn_runs_keep_the_pages_version_properties() -> Result<(), String> {
    for seed in 1..=1_000 {
        run(seed).map_err(|why| format!("seed {seed}: {why}"))?;
    }
    Ok(())
}
