//! A real dir replayed (spec/SHELL.md 2.9, "As built at H7"): each life
//! read back as a trace (`io::tape::Trace`), its Node made from its
//! `node-<E>`, and its tape fed through the world's replay loop
//! (`sim::replay::replay_made`), on its view of the dir's journal.
//!
//! A replay switches every rule on before its first step, for the whole
//! process, so no test that switches a rule off may run beside one.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use ::io::disk::RealDisk;
use ::io::names::Cluster;
use ::io::tape::{Threads, Trace, Traced};
use wire::tape::{Event, Group, Hand};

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

/// The groups a thread's Node held in a life, in the order they first
/// opened, as its tape names them (form 10).
fn opened(project: &str, tape: &[u8]) -> Result<Vec<Group>, String> {
    let mut groups = Vec::new();
    for e in wire::tape::read(tape).map_err(|e| format!("the tape does not read at byte {}: {:?}", e.at, e.why))?.iter()
    {
        if let Event::Hand(Hand::Open { group, name, .. }) = e {
            let g = Group { resource: kernel::resource_id(project, name), group };
            if !groups.contains(&g) {
                groups.push(g);
            }
        }
    }
    Ok(groups)
}

/// Replays one life of a trace.
///
/// # Errors
/// What does not read: the life's settings or its view of the journal; a
/// life whose tape begins past event 0, since the window took its first
/// files (SHELL 2.9, "H7's review fixes", pick 5).
pub fn replay_life(trace: &Trace, life: &Traced) -> Result<Replayed, String> {
    if life.from > 0 {
        return Err(format!("life {}: its tape begins at event {}; it cannot be replayed", life.epoch, life.from));
    }
    if life.tape.is_empty() {
        return Ok(Replayed::Same(0));
    }
    let rows = trace.rows(life.epoch).map_err(|e| format!("life {}: {e}", life.epoch))?;
    let m = &life.made;
    let hosts: Vec<&str> = m.hosts.iter().map(String::as_str).collect();
    let cluster = Cluster::new(&m.project, &hosts, m.me).map_err(|r| format!("life {}: {r}", life.epoch))?;
    let members = cluster.for_node();
    let opened = opened(&m.project, &life.tape)?;
    let made = sim::replay::Made {
        opts: m.opts(cluster.mine().name, &members),
        every: m.every,
        plant: None,
        // Under `group` a group's thread numbers its own rows: its own row
        // n is the n-th row of its group in the life (spec/SHELL.md 2.15,
        // as built at HT2); a shared one's is the n-th of the groups its
        // tape opened (spec/SHARED.md pick 25); the front holds none, the
        // one thread every one.
        own: match (m.holds(), m.threads) {
            (Some((resource, group)), _) => {
                sim::replay::Own::Group { group: Group { resource, group }, first: life.first.unwrap_or(1) }
            }
            (None, Threads::Shared(_)) => sim::replay::Own::Groups { groups: &opened, first: life.first.unwrap_or(1) },
            (None, _) => sim::replay::Own::Chain,
        },
    };
    let n = u32::try_from(life.epoch).map_err(|_| format!("life {}: an epoch past u32", life.epoch))?;
    let mut at = [0u64; 4];
    match catch_unwind(AssertUnwindSafe(|| sim::replay::replay_made(&made, n, &life.tape, &rows, &mut at))) {
        Ok(Ok(inputs)) => Ok(Replayed::Same(inputs)),
        Ok(Err(e)) => Ok(Replayed::Differs(e)),
        Err(p) => {
            let text = p
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            Ok(Replayed::Fault(at[1], text))
        }
    }
}
