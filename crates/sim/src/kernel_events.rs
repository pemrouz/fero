//! The kernel's event tables (the kernel's design, 5.2): for each event of
//! the leader-path page, E2 to E13, inputs through the door and the facts
//! expected after each, written by hand from the page. They drive one
//! `kernel::Group` alone, with no Raft and no world, so they run in
//! milliseconds.
//!
//! `cargo test -p sim` runs every table with every rule on. `sim-run
//! kernel-events --off <id>` runs them with one rule switched off, to see
//! that rule bite (the design's gate 10): a rule held by a table's code
//! turns that table red. A test here never switches a rule off, since the
//! one switch is shared by every thread of a test run.
//!
//! At step B1 the door is built and no input's function is, so the one
//! table is E12's: a restart's new copy holds nothing, which needs no
//! input. Each later step adds its events' tables as it builds them.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::lead::SLOTS;
use kernel::{Chunks, Effects, EndItem, Group, GroupOpts, Input, TableItem};

/// One group, the resource's chunks and the effects of its last step: what
/// a table drives.
#[derive(Debug)]
pub struct Bench {
    pub chunks: Chunks,
    pub g: Group,
    pub fx: Effects,
}

impl Bench {
    /// A new group of the world's shape: the zero resource id, group 0, the
    /// world's two slots.
    #[must_use]
    pub fn new() -> Bench {
        let o = GroupOpts { resource: [0; 16], group: 0, slots: SLOTS };
        Bench { chunks: Chunks::new(), g: Group::new(&o), fx: Effects::new() }
    }

    /// One input through the door.
    pub fn step(&mut self, i: Input<'_>) {
        self.g.step(&mut self.chunks, i, &mut self.fx);
    }
}

impl Default for Bench {
    fn default() -> Bench {
        Bench::new()
    }
}

/// One event table: a name, the page's event it holds, and the run, which
/// gives what went wrong.
#[derive(Debug)]
pub struct Table {
    pub name: &'static str,
    pub event: &'static str,
    pub run: fn(&mut Bench) -> Result<(), String>,
}

/// Every table, in the page's order of events.
pub const TABLES: [Table; 1] = [Table { name: "new-copy", event: "E12", run: new_copy }];

/// Runs one table on a new bench: with every rule on, or with the rule
/// `off` switched off. The switch is left as the run set it.
///
/// # Errors
/// What the table saw go wrong.
///
/// # Panics
/// When an input the table gives is not built yet, as the door's panic
/// names it.
pub fn run(t: &Table, off: Option<&str>) -> Result<(), String> {
    match off {
        Some(id) => rule::switch_off(id),
        None => rule::switch_all_on(),
    }
    (t.run)(&mut Bench::new())
}

/// `Ok` when `good`, else what was wanted.
fn want(good: bool, what: &str) -> Result<(), String> {
    if good {
        Ok(())
    } else {
        Err(String::from(what))
    }
}

/// E12, a restart: memory goes. A new copy has applied nothing and taken
/// nothing; it has no row, applied or at the log end; its slot sequences,
/// stream table and writer time hold only zeros; a read finds nothing; and
/// it has counted nothing.
fn new_copy(b: &mut Bench) -> Result<(), String> {
    want(b.g.applied() == 0, "a new copy has applied nothing")?;
    want(b.g.taken() == 0, "a new copy has taken nothing")?;
    let mut rows = 0u32;
    b.g.rows(&b.chunks, &mut |_, _, _| rows += 1);
    b.g.read_pass(&b.chunks, &mut |_, _, _, _| rows += 1);
    want(rows == 0, "a new copy has no row")?;
    let mut table = Vec::new();
    b.g.table(&mut |t| table.push(t));
    let zero = |t: &TableItem| matches!(t, TableItem::Seq { seq: 0, .. } | TableItem::Time(0));
    want(table.iter().all(zero), &format!("a new copy's applied tables hold only zeros: {table:?}"))?;
    let mut end = Vec::new();
    b.g.log_end(&b.chunks, &mut |e| {
        if !matches!(e, EndItem::Seq { seq: 0, .. } | EndItem::Time(0)) {
            end.push(format!("{e:?}"));
        }
    });
    want(end.is_empty(), &format!("a new copy's log end holds only zeros: {end:?}"))?;
    want(b.g.read(&b.chunks, &[1, 1, 1, b'p']).is_none(), "a new copy's read finds nothing")?;
    want(b.g.key_at(&b.chunks, 0).is_none(), "a new copy has no row number 0")?;
    want(b.g.tally() == kernel::Tally::default(), "a new copy has counted nothing")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_table_passes_with_every_rule_on() {
        for t in &TABLES {
            assert_eq!(run(t, None), Ok(()), "table {} ({})", t.name, t.event);
        }
    }

    #[test]
    fn each_table_names_one_event_of_the_page() {
        let events = ["E2", "E3", "E4", "E5", "E6", "E7", "E8", "E9", "E10", "E11", "E12", "E13"];
        for (k, t) in TABLES.iter().enumerate() {
            assert!(events.contains(&t.event), "table {} names {}", t.name, t.event);
            assert!(TABLES[..k].iter().all(|o| o.name != t.name), "two tables are named {}", t.name);
        }
    }

    #[test]
    fn a_table_that_sees_a_wrong_fact_fails() {
        // A table that wants a fact the group does not hold reports it, so
        // a rule switched off can be seen by a table that holds it.
        fn wrong(b: &mut Bench) -> Result<(), String> {
            want(b.g.applied() == 1, "a new copy has applied entry 1")
        }
        let t = Table { name: "wrong", event: "E12", run: wrong };
        assert_eq!(run(&t, None), Err(String::from("a new copy has applied entry 1")));
    }
}
