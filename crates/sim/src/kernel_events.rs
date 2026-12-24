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
//! The tables are in a file each for writes, takes, calls, hand-ins,
//! `retry` and a deriver's marks; `bench.rs` holds what they share.

use alloc::string::String;

mod bench;
mod calls;
mod hands;
mod marks;
mod retry;
mod takes;
mod writes;

pub use bench::Bench;

/// One event table: a name, the page's event it holds, and the run, which
/// gives what went wrong.
#[derive(Debug)]
pub struct Table {
    pub name: &'static str,
    pub event: &'static str,
    pub run: fn(&mut Bench) -> Result<(), String>,
}

/// Every table, in the page's order of events, then the deriver's
/// design's kernel rows.
pub const TABLES: [Table; 37] = [
    Table { name: "asks", event: "E2", run: writes::asks },
    Table { name: "call", event: "E2", run: calls::call_table },
    Table { name: "call-copy", event: "E2", run: calls::call_copy_table },
    Table { name: "call-gap", event: "E2", run: calls::call_gap_table },
    Table { name: "retry", event: "E2", run: retry::retry_table },
    Table { name: "retry-part", event: "E2", run: retry::retry_part_table },
    Table { name: "hand", event: "E3", run: hands::hand_table },
    Table { name: "hand-end", event: "E3", run: hands::hand_end_table },
    Table { name: "hand-threw", event: "E3", run: hands::hand_threw_table },
    Table { name: "hand-late", event: "E3", run: hands::hand_late_table },
    Table { name: "judge", event: "E4", run: writes::judge_table },
    Table { name: "seal", event: "E5", run: writes::seal_table },
    Table { name: "drop", event: "E5", run: writes::drop_table },
    Table { name: "call-drop", event: "E5", run: calls::call_drop_table },
    Table { name: "hand-drop", event: "E5", run: hands::hand_drop_table },
    Table { name: "retry-drop", event: "E5", run: retry::retry_drop_table },
    Table { name: "commit", event: "E6", run: writes::commit_table },
    Table { name: "apply-bytes", event: "E7", run: writes::apply_bytes },
    Table { name: "apply-rows", event: "E7", run: writes::apply_rows },
    Table { name: "gain", event: "E8", run: writes::gain_table },
    Table { name: "loss", event: "E9", run: writes::loss_table },
    Table { name: "call-loss", event: "E9", run: calls::call_loss_table },
    Table { name: "hand-loss", event: "E9", run: hands::hand_loss_table },
    Table { name: "retry-loss", event: "E9", run: retry::retry_loss_table },
    Table { name: "cut", event: "E10", run: writes::cut_table },
    Table { name: "follower", event: "E11", run: writes::follower },
    Table { name: "new-copy", event: "E12", run: writes::new_copy },
    Table { name: "take", event: "E13", run: takes::take_table },
    Table { name: "listen", event: "E13", run: takes::listen_table },
    Table { name: "reads", event: "E13", run: takes::reads_table },
    Table { name: "mark-write", event: "KM1", run: marks::mark_write },
    Table { name: "mark-repeat", event: "KM2", run: marks::mark_repeat },
    Table { name: "mark-refused", event: "KM3", run: marks::mark_refused },
    Table { name: "mark-bare", event: "KM4", run: marks::mark_bare },
    Table { name: "mark-left-out", event: "KM5", run: marks::mark_left_out },
    Table { name: "marks-of", event: "KM6", run: marks::marks_of },
    Table { name: "mark-new-leader", event: "KM7", run: marks::mark_new_leader },
];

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

#[cfg(test)]
mod tests {
    use super::bench::want;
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
        // The deriver's design's kernel rows (its 5.4), named apart from
        // the leader-path page's planted mistakes M1 to M7.
        let events = [&events[..], &["KM1", "KM2", "KM3", "KM4", "KM5", "KM6", "KM7"]].concat();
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
