//! A gain, a loss, a dropped proposal and a cut (DESIGN 2.6, 2.7; the
//! leader-path page's E5, E8, E9 and E10) through the door:
//!
//! - a gain: on seeded steps, a copy that applied what an old leader
//!   applied and gains with the rest of the log builds the old leader's
//!   log end, then judges the next asks as the old leader does and seals
//!   the same records at the same offset; a leader's log end holds through
//!   an apply of the entries it folded, and a key folded into the overlay
//!   moves to its place at its first whole set applied;
//! - a loss: every answer waiting goes as `unknown`, in the order judged;
//!   the log end goes back to the applied state where the tail names it,
//!   the overlay goes with its key index entries, and the open batch and
//!   the term go; an entry a new leader wrote at an index this copy had
//!   judged for applies from its own bytes; with the `tally` feature,
//!   PK7: a loss puts back one place, one stream and one slot a tail row
//!   at most, and reads or writes no other;
//! - a drop: each answer resting on the batch dropped, or judged after its
//!   seal, goes as `moved` naming the transfer's target, or `no-leader`;
//!   each other answer waiting goes at its entry's commit; the log end is
//!   the one a gain builds from the tail;
//! - a bare mark (stage M) folds at a gain and at a drop as a record does:
//!   its slot's sequence and its stream's mark at the log end, and a tail
//!   row, so a copy of it is a repeat, the next batch starts past it, and
//!   an entry the copy leads in applies it from its row;
//! - a cut changes nothing;
//! - a gain on a leader, a gain with answers waiting, a loss on a copy that
//!   leads in no term and a drop with no batch waiting for its place panic.

use kernel::judge::CONFLICT;
use kernel::{EndItem, Input, TableItem};
#[cfg(feature = "switch")]
use rule::copy::bites;
use wire::batch::read;
use wire::code::{MOVED, NO_LEADER, UNKNOWN};
use wire::value::Value;
use wire::Keys;

mod common;
use common::ask::{ask, enc, obj, Ask, What, DERIVER};
use common::bench::{done, Bench, Said};
use common::draw::Seeded;
use common::panic_text;

/// A set of `value` at `path` of the row `["p", row]`, numbered `number` in
/// stream 1 right after `number - 1`.
fn set(row: &str, path: &[&str], value: Value, number: u64) -> Ask {
    ask(row, path, What::Set(value)).numbered(number)
}

/// A remove at `path` of the row `["p", row]`, numbered `number`.
fn remove(row: &str, path: &[&str], number: u64) -> Ask {
    ask(row, path, What::Remove).numbered(number)
}

/// A deriver's bare mark to output slot `slot`, numbered `number` in
/// [`DERIVER`] right after `before`.
fn bare(slot: u16, number: u64, before: u64) -> Ask {
    ask("x", &[], What::Mark(slot)).stream(DERIVER).numbered(number).before(before)
}

/// The answer to the ask `w` answers, refused by `code` with no version:
/// `unknown`, `moved` or `no-leader`.
fn refused(w: &Said, code: u8) -> Said {
    common::bench::refused(w.ask, code).copy(w.copy)
}

/// A copy's log end of rows alone, as it lists them: what a follower's
/// apply writes too.
fn end_rows(t: &Bench) -> Vec<String> {
    let mut out = Vec::new();
    t.g.log_end(&t.c, &mut |e| {
        if matches!(e, EndItem::Row { .. }) {
            out.push(format!("{e:?}"));
        }
    });
    out
}

/// A copy's log end of slots, streams and time, as the applied tables'
/// items, as a set.
fn end_tables(t: &Bench) -> Vec<TableItem> {
    let mut out = Vec::new();
    t.g.log_end(&t.c, &mut |e| match e {
        EndItem::Seq { slot, seq } => out.push(TableItem::Seq { slot, seq }),
        EndItem::Mark { slot, stream, mark } => out.push(TableItem::Mark { slot, stream, mark }),
        EndItem::Kept { slot, stream, number, code, version, current, index } => {
            out.push(TableItem::Kept { slot, stream, number, code, version, current, index });
        }
        EndItem::Time(x) => out.push(TableItem::Time(x)),
        EndItem::Row { .. } => {}
    });
    out.sort_unstable();
    out
}

/// One step's seeded asks, numbered on from `number`: whole sets, some
/// past a place's 88 bytes, field writes and removes, whole removes,
/// stale guards first sent and resent, and repeats.
fn seeded_asks(r: &mut Seeded, number: &mut u64) -> Vec<Ask> {
    let mut asks = Vec::new();
    for _ in 0..1 + r.below(4) {
        if *number > 0 && r.below(8) == 0 {
            asks.push(set("k0", &[], Value::Int(0), 1 + r.below(*number)).copy(1).before(0));
            continue;
        }
        *number += 1;
        let n = *number;
        let row = r.pick(&["k0", "k1", "k2", "k3", "k4"]);
        let field = r.pick(&["a", "b"]);
        let a = match r.below(10) {
            0..=2 => {
                let long = r.below(3) == 0;
                let filler =
                    if long { "a value long enough to put the row past its place's eighty-eight bytes" } else { "s" };
                set(row, &[], obj(&[("a", Value::Int(1)), ("f", Value::Text(filler.to_string()))]), n)
            }
            3..=4 => set(row, &[field], Value::Int(i32::try_from(r.below(100)).unwrap()), n),
            5 => remove(row, &[field], n),
            6 => remove(row, &[], n),
            7 => set(row, &[], Value::Int(7), n).guard(1 + r.below(3)).copy(r.below(2)),
            _ => set(row, &[field], Value::Int(8), n).guard(r.below(40)),
        };
        asks.push(a.part(*r.pick(&["p", "q"])));
    }
    asks
}

/// E8, on seeded steps: a copy that applied what an old leader applied,
/// given the same commit, gains with the rest of the log and so builds the
/// log end the old leader judged at, its rows, overlay, slots, streams,
/// kept answers and time. Then both judge the same asks: the same answers
/// go at once, and the batches they seal hold the same records from the
/// same offset with the same time.
#[test]
fn a_gain_builds_the_log_end_its_old_leader_judged_at() {
    for seed in 1..=40 {
        let mut r = Seeded(seed);
        let mut lead = Bench::lead(3);
        let (mut number, mut committed, mut applied, mut clock) = (0u64, 0u64, 0u64, 0u64);
        for _ in 0..30 {
            lead.asks(&seeded_asks(&mut r, &mut number));
            clock = clock + 5 - r.below(8).min(clock + 5);
            if r.below(2) == 0 && lead.count() > 0 {
                lead.at(clock).append();
            }
            let index = lead.log.last().map_or(0, |e| e.0);
            if r.below(2) == 0 && committed < index {
                committed += 1 + r.below(index - committed);
                lead.commit(committed);
            }
            while applied < committed && r.below(3) != 0 {
                applied += 1;
                lead.apply(applied);
            }
        }
        if lead.count() > 0 {
            lead.at(clock).append();
        }
        let mut f = Bench::follower();
        f.commit(committed);
        f.log.clone_from(&lead.log);
        for i in 1..=applied {
            f.apply(i);
        }
        f.gain(4);
        assert_eq!(f.end(), lead.end(), "seed {seed}: the log end the gain built");
        for step in 0..8 {
            let asks = seeded_asks(&mut r, &mut number);
            lead.asks(&asks);
            f.asks(&asks);
            assert_eq!(f.now(), lead.now(), "seed {seed}, step {step}: the answers that go at once");
        }
        let (a, b) = (lead.at(clock).seal(), f.at(clock).seal());
        assert_eq!(a.is_empty(), b.is_empty(), "seed {seed}: both seal records, or neither");
        if !a.is_empty() {
            let (a, b) = (read(&a, &mut Keys::new()).unwrap(), read(&b, &mut Keys::new()).unwrap());
            let (ha, hb) = (a.head(), b.head());
            assert_eq!((ha.term, hb.term), (3, 4));
            assert_eq!((hb.base, hb.time, b.count()), (ha.base, ha.time, a.count()), "seed {seed}: the head");
            assert_eq!(b.records_bytes(), a.records_bytes(), "seed {seed}: the records");
        }
        assert_eq!(f.end(), lead.end(), "seed {seed}: the log end after the same asks");
    }
}

/// A bare mark in the tail folds at a gain as any record does (the
/// deriver's design, 2.9): the new leader's log end is the old one's, a
/// copy of the bare mark waits on its kept answer, the next batch starts
/// past it, and both entries applied leave the tables a follower's apply
/// from bytes leaves.
#[test]
fn a_gain_folds_a_bare_mark_in_the_tail() {
    let mut lead = Bench::lead(3);
    lead.asks(&[set("a", &[], Value::Int(1), 1), bare(1, 255, 0), set("b", &[], Value::Int(2), 2)]);
    lead.at(7).append();
    let mut f = Bench::follower();
    f.log.clone_from(&lead.log);
    f.gain(4);
    assert_eq!(f.end(), lead.end(), "the log end the gain built");
    f.asks(&[bare(1, 255, 0).copy(1), bare(1, 2 * 256 + 255, 255)]);
    assert!(f.now().is_empty(), "the copy waits on its kept answer");
    let marked = |number| Said { version: None, ..done(number, 0) };
    assert_eq!(f.waiting(), [marked(255).copy(1), marked(2 * 256 + 255)]);
    let data = f.at(9).seal();
    assert_eq!(read(&data, &mut Keys::new()).unwrap().head().base, 4, "past the three records folded");
    f.place();
    assert_eq!(f.commit(2).len(), 2, "both answers go at the commit");
    f.apply(1);
    f.apply(2);
    let mut g = Bench::follower();
    g.log.clone_from(&f.log);
    g.commit(2);
    g.apply(1);
    g.apply(2);
    assert_eq!(f.table(), g.table(), "from rows as from bytes");
    assert!(f.table().contains(&TableItem::Mark { slot: 1, stream: DERIVER, mark: 2 * 256 + 255 }));
}

/// A drop after an appended batch that holds a bare mark folds it again
/// from the tail: the next batch sealed starts past it, and the appended
/// entry applies from the rows the fold gave, as a follower's from bytes.
#[test]
fn a_drop_folds_a_bare_mark_appended_before_it() {
    let mut lead = Bench::lead(3);
    lead.asks(&[bare(0, 255, 0), set("a", &[], Value::Int(1), 1)]);
    lead.at(7).append();
    lead.asks(&[set("b", &[], Value::Int(2), 2)]);
    let dropped = lead.at(8).seal();
    assert!(!dropped.is_empty());
    assert_eq!(lead.drop_batch(None), [common::bench::refused(2, NO_LEADER)]);
    lead.asks(&[set("b", &[], Value::Int(2), 2).copy(1), bare(0, 2 * 256 + 255, 255)]);
    let data = lead.at(9).seal();
    assert_eq!(read(&data, &mut Keys::new()).unwrap().head().base, 3, "past the two records appended");
    lead.place();
    lead.commit(2);
    lead.apply(1);
    lead.apply(2);
    let mut g = Bench::follower();
    g.log.clone_from(&lead.log);
    g.commit(2);
    g.apply(1);
    g.apply(2);
    assert_eq!(lead.table(), g.table(), "from rows as from bytes");
    assert!(g.table().contains(&TableItem::Mark { slot: 0, stream: DERIVER, mark: 2 * 256 + 255 }));
}

/// The apply keeps a leader's log end where it judged past a record
/// (DESIGN 2.6, B7's row): a copy gains with two entries of an old leader
/// not yet applied, which put a new key in its overlay, and judges a third
/// write on that key at the log end. Applying the old entries moves the
/// key to its place with the log end the judge left, and leaves it there;
/// the new entry then applies from its tail rows. The rows are a
/// follower's that applied all three.
#[test]
fn a_leaders_log_end_holds_through_an_apply_after_a_gain() {
    let mut old = Bench::lead(1);
    old.asks(&[set("x", &[], obj(&[("a", Value::Int(1))]), 1)]);
    old.at(1).append();
    old.asks(&[set("x", &["a"], Value::Int(2), 2)]);
    old.at(2).append();
    let mut t = Bench::follower();
    t.log.clone_from(&old.log);
    t.gain(2);
    let x = |t: &Bench| -> Vec<(u64, bool, bool)> {
        let mut out = Vec::new();
        t.g.log_end(&t.c, &mut |e| {
            if let EndItem::Row { version, here, overlay, .. } = e {
                out.push((version.seq(), here, overlay));
            }
        });
        out
    };
    assert_eq!(x(&t), [(2, true, true)], "folded, the key is in the overlay at the log end");
    // A guard on the log end's version passes.
    t.asks(&[set("x", &["b"], Value::Int(3), 3).guard(2)]);
    assert_eq!(t.waiting(), [done(3, 3)]);
    t.at(3).append();
    assert_eq!(t.commit(3), [done(3, 3)]);
    assert_eq!(t.apply(1), 1);
    assert_eq!(x(&t), [(3, true, false)], "the place took the overlay's log end, the judge's");
    assert_eq!(t.apply(2), 1);
    assert_eq!(x(&t), [(3, true, false)], "an apply below the log end leaves it");
    assert_eq!(t.apply(3), 1);
    assert_eq!(x(&t), [(3, true, false)]);
    let mut f = Bench::follower();
    f.log.clone_from(&t.log);
    f.commit(3);
    for i in 1..=3 {
        f.apply(i);
    }
    let want = enc(&obj(&[("a", Value::Int(2)), ("b", Value::Int(3))]));
    let got = t.rows();
    assert_eq!((got.len(), got[0].1, &got[0].2), (1, 3, &want));
    assert_eq!(got, f.rows());
    assert_eq!(t.table(), f.table());
}

/// E9: every answer waiting goes as `unknown`, in the order judged: a
/// record's in a batch appended, a rest on that batch, a record's in the
/// open batch and a repeat's. The log end is then the applied state: its
/// rows a follower's that applied what this copy applied, and its slots,
/// streams and time the applied tables. The overlay's keys left the key
/// index, the open batch is empty, and a seal panics, since the term went.
#[test]
fn a_loss_answers_every_answer_waiting_unknown_in_the_order_judged() {
    let mut t = Bench::lead(1);
    t.asks(&[set("x", &[], obj(&[("a", Value::Int(1))]), 1), set("y", &[], Value::Int(2), 2)]);
    t.at(1).append();
    assert_eq!(t.commit(1), [done(1, 1), done(2, 2)]);
    assert_eq!(t.apply(1), 2);
    t.asks(&[set("x", &["a"], Value::Int(3), 3)]);
    t.at(2).append();
    t.asks(&[set("y", &[], Value::Int(4), 1).stream(2).before(0).guard(9)]);
    t.asks(&[set("z", &[], Value::Int(5), 4)]);
    t.asks(&[set("x", &[], Value::Int(0), 3).copy(1).before(0)]);
    let waiting = t.waiting();
    assert_eq!(waiting.len(), 4);
    assert_eq!(waiting[0], done(3, 3));
    assert_eq!((waiting[1].ask, waiting[1].code), (1, CONFLICT));
    assert_eq!(waiting[2..], [done(4, 4), done(3, 3).copy(1)]);
    let want: Vec<Said> = waiting.iter().map(|w| refused(w, UNKNOWN)).collect();
    assert_eq!(t.lose(), want);
    assert_eq!(t.waiting(), []);
    assert_eq!(t.count(), 0, "the open batch's records went");
    assert_eq!(t.g.key_index().len(), 2, "the overlay's key left the key index");
    let mut f = Bench::follower();
    f.log.clone_from(&t.log);
    f.commit(1);
    f.apply(1);
    assert_eq!(end_rows(&t), end_rows(&f), "the log end of rows is the applied state");
    assert_eq!(end_tables(&t), t.table(), "the log end of slots, streams and time is the applied tables");
    // The mark at the log end is the applied one again, 2.
    t.asks(&[set("w", &[], Value::Int(6), 3)]);
    assert_eq!(t.waiting(), [done(3, 3)]);
    let text = panic_text(|| t.step(Input::Seal { clock: 9 }));
    assert_eq!(
        text.as_deref(),
        Some("kernel: a seal on a copy that leads in no term; Input::Gained gives the term first")
    );
}

/// `row-store.9`: rows judged in one term never apply in another. A leader
/// judged a write at entry 2 and lost before it committed; a new leader,
/// which never saw that entry, wrote another at index 2. The old leader
/// applies the new entry from its own bytes, so its rows are the new
/// leader's.
#[test]
fn an_entry_a_new_leader_wrote_at_an_index_judged_here_applies_from_its_bytes() {
    let mut old = Bench::lead(1);
    old.asks(&[set("x", &[], obj(&[("a", Value::Int(1))]), 1)]);
    old.at(1).append();
    old.commit(1);
    old.apply(1);
    old.asks(&[set("x", &["a"], Value::Int(2), 2), set("y", &[], Value::Int(3), 3)]);
    old.at(2).append();
    old.lose();
    let mut new = Bench::follower();
    new.log.push(old.log[0].clone());
    new.commit(1);
    new.apply(1);
    new.gain(2);
    new.asks(&[set("w", &[], Value::Int(9), 1).stream(3).before(0)]);
    new.at(2).append();
    new.commit(2);
    new.apply(2);
    old.log[1] = new.log[1].clone();
    old.commit(2);
    assert_eq!(old.apply(2), 1);
    assert_eq!(old.rows(), new.rows());
    assert_eq!(old.table(), new.table());
}

/// `row-store.9`'s site at the loss: every tail row and batch row goes, so
/// an apply between the loss and the next gain finds no row of the term
/// lost, even for an entry this copy appended, and pops none. With the
/// `tally` feature the apply touches no tail row and no batch row. It runs
/// with every rule on, so it pins the site's code, not its marker: a loss
/// that kept the rows of the batches appended turns no event table red,
/// since the apply's own check of the term still applies such an entry
/// from its bytes, and this count is the one test that sees the apply pop
/// them. The marker bites in the runner's test, where
/// E9's and E10's tables go red only through it (DESIGN 4.1, gate 10).
#[cfg(feature = "tally")]
#[test]
fn a_loss_leaves_no_row_for_an_apply_before_the_next_gain() {
    let mut t = Bench::lead(1);
    t.asks(&[set("x", &[], Value::Int(1), 1), set("y", &[], Value::Int(2), 2)]);
    t.at(1).append();
    t.asks(&[set("x", &[], Value::Int(3), 3)]);
    t.at(2).append();
    t.lose();
    t.commit(2);
    let before = t.g.tally();
    assert_eq!((t.apply(1), t.apply(2)), (2, 1));
    let after = t.g.tally();
    let touched = (after.touched.tail - before.touched.tail, after.touched.batches - before.touched.batches);
    assert_eq!(touched, (0, 0), "the apply after a loss pops no tail row and no batch row");
    assert_eq!(after.from_parts, before.from_parts, "and applies both entries from their bytes");
}

/// `row-store.9`, the shape of the script `cut-and-replace`: an old leader
/// appended entries 2 and 3 and lost before either committed; the next
/// leader wrote Raft's empty entry at index 2 and its own write at index
/// 3. The apply lets the tail go at the empty entry as at any other, so
/// the old leader's row for index 2 goes there, and entry 3 applies from
/// its own bytes: the old leader's rows end as the new leader's. With
/// every rule on the loss has already let the tail go. In the copy of this
/// binary that the test below runs, `row-store.9` is off, so the loss
/// keeps the tail and the apply matches tail rows by index alone: then the
/// old leader's row for index 3 is the tail's oldest at entry 3, and the
/// switched-off rule bites there. Before the owner's answer on T4 (DESIGN
/// 7.2) the apply returned at an empty entry before the tail went, so the
/// old row for index 2 stayed oldest, entry 3 matched nothing, and the copy
/// stayed green.
#[test]
fn an_entry_after_a_new_leaders_empty_one_applies_from_its_bytes() {
    let mut old = Bench::lead(1);
    old.asks(&[set("x", &[], obj(&[("a", Value::Int(1))]), 1)]);
    old.at(1).append();
    old.commit(1);
    old.apply(1);
    old.asks(&[set("x", &["a"], Value::Int(2), 2)]);
    old.at(2).append();
    old.asks(&[set("y", &[], Value::Int(3), 3)]);
    old.at(3).append();
    let mut new = Bench::follower();
    old.lose();
    new.log.push(old.log[0].clone());
    new.commit(1);
    new.apply(1);
    new.gain(2);
    new.log.push((2, 2, Vec::new()));
    new.asks(&[set("w", &[], Value::Int(9), 1).stream(3).before(0)]);
    new.at(3).append();
    new.commit(3);
    new.apply(2);
    new.apply(3);
    old.log[1] = new.log[1].clone();
    old.log[2] = new.log[2].clone();
    old.commit(3);
    old.apply(2);
    assert_eq!(old.apply(3), 1);
    assert_eq!(old.rows(), new.rows());
    assert_eq!(old.table(), new.table());
}

/// Off, the loss keeps the old leader's rows and the apply matches them by
/// index alone. It bites because the apply lets the tail go at an empty
/// entry as at any other (DESIGN 7.2).
#[cfg(feature = "switch")]
#[test]
fn row_store_9_switched_off_bites() {
    bites("row-store.9", "an_entry_after_a_new_leaders_empty_one_applies_from_its_bytes");
}

/// E9 then E8: a copy that lost and gains again builds the log end a new
/// copy builds from the same applied state and tail.
#[test]
fn a_copy_that_lost_gains_again_as_a_new_copy_does() {
    let mut t = Bench::lead(1);
    t.asks(&[set("x", &[], obj(&[("a", Value::Int(1))]), 1), set("y", &[], Value::Int(2), 2)]);
    t.at(1).append();
    t.commit(1);
    t.apply(1);
    t.asks(&[set("x", &["a"], Value::Int(3), 3), set("z", &[], Value::Int(4), 4)]);
    t.at(2).append();
    t.asks(&[set("x", &["b"], Value::Int(5), 5)]);
    t.at(3).append();
    t.asks(&[set("y", &[], Value::Int(6), 6)]);
    t.lose();
    t.commit(2);
    t.gain(2);
    let mut f = Bench::follower();
    f.log.clone_from(&t.log);
    f.commit(2);
    f.apply(1);
    f.gain(2);
    assert_eq!(t.end(), f.end());
    // The kept answers name entries 2 and 3, and the next batch starts
    // after their records.
    t.asks(&[set("w", &[], Value::Int(7), 6)]);
    let data = t.at(9).seal();
    let b = read(&data, &mut Keys::new()).unwrap();
    assert_eq!(b.head().base, 6);
}

/// What a loss or a drop reached, as PK7 counts it: the places read and
/// the places written, each counted inside the one way to it, whoever
/// reaches it (`Chunks::reads`, `Chunks::writes`); the streams the stream
/// table handed out and the slots whose sequences were read or written,
/// each counted inside its table; and the tail rows the reset walked.
#[cfg(feature = "tally")]
fn reached(t: &Bench) -> [u64; 5] {
    let g = t.g.tally();
    [t.c.reads(), t.c.writes(), g.streams_reached, g.slots_reached, g.reset_rows]
}

/// What a step reached: the counts after it less the counts before.
#[cfg(feature = "tally")]
fn since(was: [u64; 5], now: [u64; 5]) -> [u64; 5] {
    [0, 1, 2, 3, 4].map(|i| now[i] - was[i])
}

/// With the `tally` feature, PK7 (DESIGN 5.5): a loss and a drop put back
/// one place, one stream and one slot a tail row at most, never a walk of
/// every place, stream or slot: here 300 places applied, 301 streams and
/// 64 slots, and a tail of four rows, two of them on places, all in one
/// stream and one slot. Each is counted inside the only ways to it, to read
/// it and to write it, and read around the loss and the drop alone, so a
/// walk of every place, stream or slot shows wherever it is made, whether
/// it reads each one or writes it.
#[cfg(feature = "tally")]
#[test]
fn pk7_a_reset_puts_back_one_place_a_tail_row_at_most() {
    let mut t = Bench::of(&kernel::GroupOpts { slots: 64, held: (0, 64), ..common::bench::OPTS });
    t.gain(1);
    let keys: Vec<String> = (0..300).map(|i| format!("k{i}")).collect();
    let asks: Vec<Ask> = keys.iter().zip(10u64..).map(|(k, s)| set(k, &[], Value::Int(1), 1).stream(s)).collect();
    t.asks(&asks);
    t.at(1).append();
    t.commit(1);
    t.apply(1);
    t.asks(&[set("k1", &[], Value::Int(2), 1), set("new", &[], Value::Int(3), 2)]);
    t.at(2).append();
    t.asks(&[set("k2", &[], Value::Int(4), 3), set("other", &[], Value::Int(5), 4)]);
    let was = reached(&t);
    t.lose();
    let what = "a loss: no place read, places k1 and k2 written, and the stream and slot of each of four tail rows";
    assert_eq!(since(was, reached(&t)), [0, 2, 4, 4, 4], "{what}");
    // A drop puts back what its tail names, then folds the tail again.
    t.gain(2);
    t.asks(&[set("k3", &[], Value::Int(6), 3)]);
    t.at(9).seal();
    let was = reached(&t);
    t.drop_batch(None);
    let what = "a drop: the reset writes places k1 and k3, and the stream and slot of each of three tail rows; the \
                fold reads k1's place three times, its key and its two log-end facts, and writes it once, and for each \
                of its two records gets its stream once and reads and sets its slot's sequence";
    assert_eq!(since(was, reached(&t)), [3, 3, 3 + 2, 3 + 4, 3], "{what}");
}

/// E5 and `writer-judging.11`: Raft dropped the newest batch sealed. Each
/// answer resting on it goes now, `moved` naming the transfer's target or
/// `no-leader`: its records', a record's judged after its seal into the
/// open batch, and a first send's refusal judged after the seal, which
/// rests on the sealed batch (DESIGN 2.5's middle case). Each other answer
/// waiting keeps waiting, on its entry, in the order judged. The log end is
/// the one a copy gaining with the same tail builds, and the next batch
/// starts where the entries appended end.
#[test]
fn a_drop_answers_what_rests_on_its_batch_and_builds_the_log_end_again() {
    for target in [Some(2), None] {
        let mut t = Bench::lead(1);
        t.asks(&[set("x", &[], obj(&[("a", Value::Int(1))]), 1)]);
        t.at(1).append();
        t.asks(&[set("y", &[], Value::Int(2), 2)]);
        t.at(2).append();
        t.asks(&[set("x", &["a"], Value::Int(3), 3), set("z", &[], Value::Int(4), 4)]);
        let dropped = t.at(3).seal();
        assert!(!dropped.is_empty());
        t.asks(&[set("x", &[], Value::Int(0), 2).copy(1).before(0)]);
        t.asks(&[set("y", &[], Value::Int(5), 1).stream(2).before(0).guard(9)]);
        t.asks(&[set("w", &[], Value::Int(6), 5)]);
        let waiting = t.waiting();
        assert_eq!(waiting.len(), 7);
        let code = if target.is_some() { MOVED } else { NO_LEADER };
        let gone = t.drop_batch(target);
        let want = [2, 3, 5, 6].map(|i: usize| Said { server: target, ..refused(&waiting[i], code) });
        assert_eq!(gone, want, "target {target:?}, which each names");
        assert_eq!(t.waiting(), [0, 1, 4].map(|i: usize| waiting[i].clone()), "the answers on entries 1 and 2 wait on");
        assert_eq!(t.count(), 0, "the record judged after the seal went with the batch");
        assert_eq!(t.commit(1), [done(1, 1)]);
        assert_eq!(t.commit(2), [done(2, 2), done(2, 2).copy(1)]);
        let mut f = Bench::follower();
        f.log.clone_from(&t.log);
        f.commit(2);
        f.gain(1);
        assert_eq!(t.end(), f.end(), "target {target:?}: the log end a gain builds");
        t.asks(&[set("w", &[], Value::Int(6), 3)]);
        let data = t.at(4).seal();
        let b = read(&data, &mut Keys::new()).unwrap();
        assert_eq!((b.head().base, b.count()), (3, 1), "the next batch starts after entries 1 and 2");
        // Entries 1 and 2 are of the term the copy leads in: it applies
        // them from the rows the fold gave, which make a follower's rows.
        for i in [1, 2] {
            assert_eq!(t.apply(i), f.apply(i), "target {target:?}: entry {i}'s notices");
        }
        assert_eq!(t.rows(), f.rows(), "target {target:?}: the rows applied");
        #[cfg(feature = "tally")]
        assert_eq!(
            (t.g.tally().from_parts, f.g.tally().from_parts),
            (2, 0),
            "target {target:?}: the leader's own entries apply from rows, a gain's from bytes"
        );
    }
}

#[test]
fn a_drop_with_no_batch_waiting_for_its_place_panics() {
    let mut t = Bench::lead(1);
    t.asks(&[set("x", &[], Value::Int(1), 1)]);
    t.at(1).append();
    let text = panic_text(|| {
        t.drop_batch(Some(1));
    });
    let want = "kernel: a proposal is dropped, and no batch sealed here waits for its place in the log";
    assert_eq!(text.as_deref(), Some(want));
}

/// E10: a cut reaches a follower, which holds nothing past its applied
/// state but the log: its rows, tables and log end stay.
#[test]
fn a_cut_changes_nothing() {
    let mut old = Bench::lead(1);
    old.asks(&[set("x", &[], Value::Int(1), 1), set("y", &[], Value::Int(2), 2)]);
    old.at(1).append();
    old.asks(&[set("x", &[], Value::Int(3), 3)]);
    old.at(2).append();
    let mut f = Bench::follower();
    f.log.clone_from(&old.log);
    f.commit(1);
    f.apply(1);
    let was = (f.rows(), f.table(), f.end());
    f.step(Input::Cut { from: 2 });
    assert_eq!((f.rows(), f.table(), f.end()), was);
    assert_eq!(f.now(), []);
}

#[test]
fn a_gain_on_a_leader_a_gain_with_answers_waiting_and_a_loss_on_a_follower_panic() {
    let mut t = Bench::lead(1);
    let text = panic_text(|| t.step(Input::Gained { term: 2, tail: &[] }));
    let want = "kernel: a gain of term 2 on a copy that leads in term Some(1); Input::Lost comes first";
    assert_eq!(text.as_deref(), Some(want));
    let mut t = Bench::follower();
    let text = panic_text(|| t.step(Input::Lost));
    let want = "kernel: a loss on a copy that leads in no term; Input::Gained comes first";
    assert_eq!(text.as_deref(), Some(want));
    // The judge runs on any copy; a gain must not drop what it left.
    let mut t = Bench::follower();
    t.asks(&[set("x", &[], Value::Int(1), 1)]);
    let text = panic_text(|| t.step(Input::Gained { term: 1, tail: &[] }));
    let want = "kernel: a gain of term 1 while answers wait on records judged before it; a copy judges in the term \
                it leads in";
    assert_eq!(text.as_deref(), Some(want));
}
