//! A real dir replayed (spec/SHELL.md 2.9): each kernel thread of each
//! life read back as a trace (`io::tape::Trace`), its Node made from its
//! `node-<k>`, and its tape fed through the world's replay loop
//! (`sim::replay::replay_made`), on its view of the dir's journal. The
//! example `trace` makes a life's views by this file too.
//!
//! A replay switches every rule on before its first step, for the whole
//! process, so no test that switches a rule off may run beside one.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use ::io::disk::RealDisk;
use ::io::names::Cluster;
use ::io::tape::{Threads, Trace, Traced};
use sim::full_threads::groups_of;
use sim::replay::{Made, Own, Viewed};
use wire::tape::{Event, Hand};

/// How one life replayed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Replayed {
    /// The same, with the inputs replayed.
    Same(u64),
    /// The first difference, in the replay's words.
    Differs(String),
    /// Node faulted at this input (counted from 1), with this text.
    Fault(u64, String),
}

/// Reads the dir at `dir` as a trace and replays each life of it; each
/// life's epoch and how it replayed.
///
/// # Errors
/// What does not read.
pub fn replay_dir(dir: &Path) -> Result<Vec<(u64, Replayed)>, String> {
    let trace = Trace::read(&RealDisk, dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    trace.lives.iter().map(|life| Ok((life.epoch, replay_life(&trace, life)?))).collect()
}

/// Replays one life of a trace.
///
/// # Errors
/// What does not read: the life's settings or its view of the journal; a
/// life whose tape begins past event 0, since the window took its first
/// files (SHELL 2.9).
pub fn replay_life(trace: &Trace, life: &Traced) -> Result<Replayed, String> {
    if life.from > 0 {
        return Err(format!("life {}: {}", life.epoch, begins(life)));
    }
    if life.tape.is_empty() {
        return Ok(Replayed::Same(0));
    }
    let rows = trace.rows(life.epoch).map_err(|e| format!("life {}: {e}", life.epoch))?;
    let mut at = [0u64; 4];
    let r = with_made(trace, life, |made, n| {
        catch_unwind(AssertUnwindSafe(|| sim::replay::replay_made(made, n, &life.tape, &rows, &mut at)))
    });
    match r.map_err(|e| format!("life {}: {e}", life.epoch))? {
        Ok(Ok(inputs)) => Ok(Replayed::Same(inputs)),
        Ok(Err(e)) => Ok(Replayed::Differs(e)),
        Err(p) => Ok(Replayed::Fault(at[1], text(p.as_ref()))),
    }
}

/// Why a tape whose first files the window took has no replay.
pub fn begins(life: &Traced) -> String {
    format!("its tape begins at event {}; it cannot be replayed", life.from)
}

/// What a panic said.
pub fn text(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_default()
}

/// Gives `f` what a thread's Node was made with, by its `node-<k>`,
/// and its life's number. The groups its own row numbers count are the
/// ones its tape opens (spec/SHELL.md 2.15), so a thread that held none,
/// one or several reads the same way; a record that names what its Node
/// held is held to them. One of threads that groups share (`opened`) names
/// none, and its tape never opens both groups of a resource (spec/SHELL.md
/// 2.15).
///
/// # Errors
/// What does not read, and a tape that opens a group its record does not
/// name, or one its setting keeps off the thread.
pub fn with_made<T>(trace: &Trace, life: &Traced, f: impl FnOnce(&Made<'_>, u32) -> T) -> Result<T, String> {
    let m = &life.made;
    let hosts: Vec<&str> = m.hosts.iter().map(String::as_str).collect();
    let cluster = Cluster::new(&m.project, &hosts, m.me).map_err(|r| format!("its names: {r}"))?;
    let groups = groups_of(&life.tape);
    let shares = matches!(m.threads, Threads::Shared(_)) && m.thread > 0;
    if shares != (m.group == "opened") {
        return Err(format!(
            "its node record says `group={}` of thread {} under `threads={}`",
            m.group,
            m.thread,
            m.threads.word()
        ));
    }
    if shares && both(&life.tape) {
        return Err(String::from("its tape opens both groups of a resource on one shared thread"));
    }
    let named = match (m.group.as_str(), m.holds()) {
        ("opened", _) => None,
        ("none" | "all", _) => Some(None),
        (_, held) => held.map(Some),
    };
    if let Some(held) = named {
        if groups.iter().any(|g| held != Some((g.resource, g.group))) {
            return Err(format!("its tape opens a group its node record, `group={}`, does not name", m.group));
        }
    }
    let own = match m.threads {
        Threads::One => Own::Chain,
        Threads::Group | Threads::Shared(_) => Own::Groups { groups: &groups, first: life.first.unwrap_or(1) },
    };
    // The disk id the life ran with: its tape's header names it.
    let disk = wire::Reader::new(&life.tape).tape_header().map_or([0; 16], |h| h.member);
    let members = cluster.for_node(&disk, &m.disks);
    let ids = m.known();
    // Its restores and read-backs number the rows its takes read, then its
    // own (spec/DISK.md 2.3 step 5).
    let taken = trace.taken(life.epoch);
    let made = Made {
        opts: m.opts(cluster.mine().name, disk, &members, &ids),
        every: m.every,
        plant: None,
        own,
        taken: Some(&taken),
    };
    let n = u32::try_from(life.epoch).map_err(|_| String::from("an epoch past u32"))?;
    Ok(f(&made, n))
}

/// Whether a tape opens both groups of one open: `io` gives an open's number
/// to its two groups alone, and never to another name in a life. An open of
/// a name open already hands its groups the same open again (DISK 2.10).
fn both(tape: &[u8]) -> bool {
    let mut opened = std::collections::BTreeMap::new();
    let events = wire::tape::read(tape);
    events.iter().flat_map(|r| r.iter()).any(|e| match e {
        Event::Hand(Hand::Open { resource, group, .. }) => *opened.entry(resource).or_insert(group) != group,
        _ => false,
    })
}

/// One thread replayed, for its sent view and its side of the line's
/// calls; or, in words, why it has none.
pub fn viewed(trace: &Trace, life: &Traced) -> Result<Viewed, String> {
    if life.from > 0 {
        return Err(begins(life));
    }
    let mut seen = Viewed::default();
    if life.tape.is_empty() {
        return Ok(seen);
    }
    let rows = trace.rows(life.epoch).map_err(|e| format!("its view of the journal: {e}"))?;
    let mut at = [0u64; 4];
    let r = with_made(trace, life, |made, n| {
        let replay = || sim::replay::replay_made_views(made, n, &life.tape, &rows, &mut at, &mut seen);
        catch_unwind(AssertUnwindSafe(replay))
    })?;
    match r {
        Ok(Ok(_)) => Ok(seen),
        Ok(Err(e)) => Err(format!("the replay {e}")),
        Err(p) => Err(format!("the replay faults at input {}: {}", at[1], text(p.as_ref()))),
    }
}

/// How a life's groups sat on its threads `of`, as each one's record names
/// it: `one`, `group`, or `shared` and the most threads that share.
///
/// # Errors
/// A life of no thread, and threads whose records name two settings.
pub fn setting(of: &[Traced]) -> Result<String, String> {
    let Some(first) = of.first() else { return Err(String::from("a life of no thread")) };
    let t = first.made.threads;
    if let Some(other) = of.iter().find(|x| x.made.threads != t) {
        return Err(format!(
            "life {}: threads {} and {} were made under two settings",
            first.epoch, first.thread, other.thread
        ));
    }
    Ok(t.most().map_or_else(|| t.word().to_string(), |most| format!("{} {most}", t.word())))
}

/// A life's line view, from its threads `of` and each one's replay, and
/// where it ends early when a tape lost its end; or, in words, why it has
/// none.
pub fn line(of: &[Traced], views: Vec<Option<Viewed>>) -> Result<(Vec<u8>, Option<String>), String> {
    for ((k, t), v) in (0u64..).zip(of).zip(&views) {
        if t.thread != k {
            return Err(format!("thread {k} has no node record"));
        }
        if v.is_none() {
            return Err(format!("thread {k} has no replay"));
        }
    }
    let ids = of.first().map(|t| t.made.known()).unwrap_or_default();
    let most = of.first().and_then(|t| t.made.threads.most());
    let views = views.into_iter().flatten().collect();
    catch_unwind(AssertUnwindSafe(|| sim::replay_hub::line_view(&ids, most, views)))
        .unwrap_or_else(|p| Err(format!("the line's replay faults: {}", text(p.as_ref()))))
}
