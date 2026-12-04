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
//! At step B1 the door is built and no input's function is, so the first
//! table is E12's: a restart's new copy holds nothing, which needs no
//! input. Each later step adds its events' tables as it builds them. Step
//! B4 adds E7's apply from the log's bytes and E11's follower, whose
//! batches are written here by hand with `wire`'s writers.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::lead::SLOTS;
use kernel::chunks::CHUNK;
use kernel::{Chunks, Effects, EndItem, Entry, Group, GroupOpts, Input, TableItem};
use wire::batch::{begin, seal, Head};
use wire::change::{put_change, put_steps, Step, Type};
use wire::record::{put_change_record, put_outcome_record, Numbers, Outcome};
use wire::value::{put_value, Value};
use wire::{Keys, Reader};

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
pub const TABLES: [Table; 3] = [
    Table { name: "apply-bytes", event: "E7", run: apply_bytes },
    Table { name: "follower", event: "E11", run: follower },
    Table { name: "new-copy", event: "E12", run: new_copy },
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

/// `Ok` when `good`, else what was wanted.
fn want(good: bool, what: &str) -> Result<(), String> {
    if good {
        Ok(())
    } else {
        Err(String::from(what))
    }
}

/// One record of a table's batch, on the row `["p", row]`.
enum Rec<'a> {
    /// A write of `value` at the field path `path`; a whole-row set when
    /// the path is empty.
    Set(&'a str, &'a [&'a str], Value),
    /// A remove at `path`; the whole row's when it is empty.
    Remove(&'a str, &'a [&'a str]),
    /// An outcome that changes no row: a remove of nothing.
    Nothing(&'a str),
}

/// The text steps of `names`.
fn steps<'a>(names: &[&'a str]) -> Vec<Step<'a>> {
    names.iter().map(|s| Step::Text(s)).collect()
}

/// A row key's bytes, as a place holds them: SHAPES 5.1's row-key list.
fn key(row: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, &steps(&["p", row]));
    out
}

/// A value's bytes (SHAPES 4).
fn bytes(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

/// An object of int fields.
fn obj(fields: &[(&str, i32)]) -> Value {
    Value::Object(fields.iter().map(|&(k, n)| (String::from(k), Value::Int(n))).collect())
}

/// A batch of `recs` as a leader of `term` seals it, its first record at
/// offset `base`. Each record's sequence is its offset, so a row's version
/// after a record is (0, that offset).
fn batch(term: u64, base: u64, recs: &[Rec<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    begin(&mut out);
    let mut keys = Keys::new();
    for (seq, r) in (base..).zip(recs) {
        let n = Numbers { stream: 1, number: seq, floor: 0 };
        let mut change = Vec::new();
        let (ty, row, path, value) = match r {
            Rec::Set(row, path, v) => (Type::Update, row, path, Some(bytes(v))),
            Rec::Remove(row, path) => (Type::Remove, row, path, None),
            Rec::Nothing(row) => {
                put_steps(&mut change, &steps(&["p", row]));
                let rows = Reader::new(&change).steps().expect("a row key reads back");
                put_outcome_record(&mut out, seq, &n, &rows, Outcome::Nothing);
                continue;
            }
        };
        put_change(&mut change, &steps(&["p", row]), &steps(path), None, value.as_deref());
        let c = Reader::new(&change).change(ty, false, &mut keys).expect("a change reads back");
        put_change_record(&mut out, seq, &n, &c);
    }
    let head = Head { resource: [0; 16], group: 0, term, base, time: 0 };
    let count = u32::try_from(recs.len()).expect("a table's batch is short");
    seal(&mut out, &head, count).expect("a table's batch seals");
    out
}

/// Applies `data` as entry `index` of `term`.
fn apply(b: &mut Bench, index: u64, term: u64, data: &[u8]) {
    b.step(Input::Apply(Entry { index, term, data }));
}

/// `Ok` when the applied rows are `rows`, each a row's name, the sequence
/// of its version and its value, as a set; else what was wanted, and what
/// the group holds.
fn want_rows(b: &Bench, rows: &[(&str, u64, Value)], what: &str) -> Result<(), String> {
    let mut held = Vec::new();
    b.g.rows(&b.chunks, &mut |k, v, val| held.push((k.to_vec(), v.epoch(), v.seq(), val.to_vec())));
    held.sort();
    let mut wanted: Vec<_> = rows.iter().map(|(r, seq, v)| (key(r), 0, *seq, bytes(v))).collect();
    wanted.sort();
    want(held == wanted, &format!("{what}: the rows are {held:?}"))
}

/// `Ok` when every place's log end is its applied version and presence: a
/// follower keeps no log-end facts apart from the applied ones.
fn want_end_applied(b: &Bench, what: &str) -> Result<(), String> {
    for k in 0..b.chunks.count() {
        for at in 0..CHUNK {
            let row = Chunks::row(k, at);
            let p = b.chunks.place(row);
            if (p.end(), p.here_at_end()) != (p.applied(), p.here_applied()) {
                let (end, here) = (p.end(), p.here_at_end());
                return Err(format!("{what}: row {row}'s log end is {end:?} {here}, not its applied state"));
            }
        }
    }
    Ok(())
}

/// E7 from the log's bytes: a new key takes a place at its first
/// whole-row set, and a later whole-row set finds that place through the
/// key index (`row-store.1`); a field write and a field remove apply to
/// the row's bytes (`fold-all.1`); the version moves even when the value
/// does not (`row-version.1`); and each record that moved a version makes
/// a notice. A record on a row that is not there changes nothing, and nor
/// does a refused edit; a removed row's place keeps its remove's version.
/// A long row takes a write in place and one of another length. As a
/// follower, each place's log end stays its applied state.
fn apply_bytes(b: &mut Bench) -> Result<(), String> {
    let one = obj(&[("a", 1)]);
    let recs = [Rec::Set("x", &[], one), Rec::Set("x", &["a"], Value::Int(2)), Rec::Set("x", &["a"], Value::Int(2))];
    apply(b, 1, 1, &batch(1, 1, &recs));
    want(b.g.applied() == 1, "entry 1 is applied")?;
    want(b.fx.made == 3, &format!("each of entry 1's three records made a notice, not {}", b.fx.made))?;
    let what = "after entry 1, the field write is in the row, and its version moved at the write of the same value";
    want_rows(b, &[("x", 3, obj(&[("a", 2)]))], what)?;
    want_end_applied(b, "after entry 1")?;
    let recs = [Rec::Set("x", &[], obj(&[("a", 3), ("b", 4)])), Rec::Remove("x", &["b"]), Rec::Remove("y", &[])];
    apply(b, 2, 1, &batch(1, 4, &recs));
    want(b.fx.made == 2, &format!("entry 2's set and field remove made a notice each, not {}", b.fx.made))?;
    let what = "after entry 2, the second set found the row's place, the field remove applied, and the remove of a row not there changed nothing";
    want_rows(b, &[("x", 5, obj(&[("a", 3)]))], what)?;
    want_end_applied(b, "after entry 2")?;
    // A long row: a leaf written in place, one of another length, and a
    // refused edit, which makes no notice and keeps the version.
    let recs = [
        Rec::Set("x", &[], wide(Value::Int(1), Value::Int(2))),
        Rec::Set("x", &["a"], Value::Int(9)),
        Rec::Set("x", &["b"], Value::Text(String::from("longer"))),
        Rec::Set("x", &["toString"], Value::Int(1)),
    ];
    apply(b, 3, 1, &batch(1, 7, &recs));
    want(
        b.fx.made == 3,
        &format!("entry 3's two writes and set made a notice each, the refused edit none, not {}", b.fx.made),
    )?;
    let after = wide(Value::Int(9), Value::Text(String::from("longer")));
    want_rows(
        b,
        &[("x", 9, after)],
        "after entry 3, the long row took both writes and kept its version at the refused edit",
    )?;
    let p = b.chunks.place(0);
    want(!p.is_inline() && p.value_len() > 88, "the long row's value is held past its place")?;
    want_end_applied(b, "after entry 3")?;
    // A whole remove, then records on the row not there.
    let recs = [Rec::Remove("x", &[]), Rec::Remove("x", &[]), Rec::Set("x", &["a"], Value::Int(1))];
    apply(b, 4, 1, &batch(1, 11, &recs));
    want(b.fx.made == 1, &format!("entry 4's first remove made a notice, the rest none, not {}", b.fx.made))?;
    want_rows(b, &[], "after entry 4, the row is gone")?;
    let p = b.chunks.place(0);
    let kept = (p.applied().seq(), p.here_applied());
    want(kept == (11, false), &format!("the removed row's place keeps the version of its remove, not {kept:?}"))?;
    want_end_applied(b, "after entry 4")
}

/// A row past a place's 88 bytes: `a` and `b`, then 24 int fields more.
fn wide(a: Value, b: Value) -> Value {
    let mut fields = vec![(String::from("a"), a), (String::from("b"), b)];
    fields.extend((0..24).map(|k| (format!("f{k}"), Value::Int(k))));
    Value::Object(fields)
}

/// E11, a follower applies: E7 from the log's bytes, each entry once and
/// in order, across a new leader's own empty entry and a new term. An
/// outcome record takes an offset and changes no row, and so do a refused
/// edit and records on a removed row. Each place's log end stays its
/// applied state, the removed row's too.
fn follower(b: &mut Bench) -> Result<(), String> {
    apply(b, 1, 1, &[]);
    want(b.g.applied() == 1 && b.fx.made == 0, "a new leader's empty entry is applied and makes no notice")?;
    let recs = [Rec::Set("x", &[], obj(&[])), Rec::Nothing("z"), Rec::Set("y", &[], Value::Int(7))];
    apply(b, 2, 1, &batch(1, 1, &recs));
    want(b.fx.made == 2, &format!("entry 2's two sets made a notice each, not {}", b.fx.made))?;
    want_rows(b, &[("x", 1, obj(&[])), ("y", 3, Value::Int(7))], "after entry 2")?;
    want_end_applied(b, "after entry 2")?;
    let recs = [Rec::Set("x", &["k"], Value::Int(1)), Rec::Remove("y", &[])];
    apply(b, 3, 2, &batch(2, 4, &recs));
    want(b.g.applied() == 3, "entry 3 is applied")?;
    want(b.fx.made == 2, &format!("entry 3's field write and remove made a notice each, not {}", b.fx.made))?;
    let what = "after entry 3, of term 2, the field write is in the row and the removed row is gone";
    want_rows(b, &[("x", 4, obj(&[("k", 1)]))], what)?;
    want_end_applied(b, "after entry 3")?;
    // A refused edit, and records on the removed row: no notice, and each
    // row keeps its version.
    let recs = [Rec::Remove("x", &["toString"]), Rec::Set("y", &["k"], Value::Int(1)), Rec::Remove("y", &[])];
    apply(b, 4, 2, &batch(2, 6, &recs));
    want(b.fx.made == 0, &format!("entry 4 made no notice, not {}", b.fx.made))?;
    want_rows(b, &[("x", 4, obj(&[("k", 1)]))], "after entry 4, the refused edit kept the row and its version")?;
    let p = b.chunks.place(1);
    let kept = (p.applied().seq(), p.here_applied());
    want(kept == (5, false), &format!("the removed row's place keeps the version of its remove, not {kept:?}"))?;
    want_end_applied(b, "after entry 4")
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
