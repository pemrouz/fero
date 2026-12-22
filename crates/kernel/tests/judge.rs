//! The judge (DESIGN 2.5; the leader-path page's E4), as step B5 builds
//! it, through the door:
//!
//! - the stream: a write at the mark and below it is a repeat, answered
//!   from its kept answer once that has committed, or `skipped` once the
//!   writer's floor has dropped it;
//!   one whose number before is above the mark is refused `gap` at once;
//! - a final refusal: a stale guard's `conflict`, a field write's
//!   `absent-row`, and since V5-50 a field write below bytes by a name that
//!   is not an index or `length`, `bad-shape`; a first send's resting on
//!   the log end with no record, a resend's logged as a record;
//! - a remove of nothing: a record with no change, answered with the row's
//!   version;
//! - since AV (spec/SURFACE.md 5.5), a whole row's `absent` and
//!   `present`, judged on the row's presence at the log end;
//! - what slice 1 leaves out, refused at once by the internal code and
//!   changing nothing: a count above 1, a mark, the guards past `version`
//!   but a whole row's `absent` and `present`, an insert, an order step, a
//!   name every JavaScript value inherits, and a write that would nest
//!   past 60;
//! - floats, arrays and bytes taken at any depth (step B11);
//! - a new key's facts in the overlay until its first record applies, when
//!   it moves to a place of its own;
//! - with the `tally` feature, the judgements and two counted pins: CP2,
//!   each record written once and its change copied once, and CP3, one
//!   probe of the key index and one of the stream table for each ask;
//! - asks given in one step judged as if given one at a time.
//!
//! Each test's group leads in term 1, given by a gain with nothing to fold.
//! An answer that rests on a record not yet committed waits in the group
//! (`Group::waiting`). A test that applies seals the judge's records with
//! the kernel's own seal, appends, commits and applies them (step B6);
//! `apply_part` alone seals part of the open batch by hand, as another
//! copy's batch, to apply it from its bytes. The seal, the commit and the
//! apply from tail rows have their own tests (`tests/tail.rs`).

extern crate alloc;

use alloc::collections::BTreeMap;
use kernel::judge::{ABSENT_ROW, BAD_KEY, BAD_SHAPE, CONFLICT, GAP, LEFT_OUT, SPARSE_HOLE};
use kernel::{Answer, Chunks, Effects, EndItem, Entry, Group, GroupOpts, Input, Reply, TableItem};
use wire::ask::{put_ask_write, AskParts, Guard, Item};
use wire::change::{put_steps, Step, Type};
use wire::record::{Body, Outcome, HAS_MARK, MARK_STREAM};
use wire::slot::slot_of;
use wire::value::{put_value, Value, DEPTH_MAX};
use wire::{Keys, Reader, Refused, Version};

mod common;
use common::group;

const RES: [u8; 16] = [5; 16];
/// Two slots, as the simulator's world has.
const OPTS: GroupOpts = GroupOpts { resource: RES, group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

fn v(seq: u64) -> Version {
    Version::new(0, seq).unwrap()
}

fn enc(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, value);
    out
}

fn obj(fields: &[(&str, Value)]) -> Value {
    Value::Object(fields.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}

/// A value of objects `deep` inside one another, an int at the bottom.
fn nested(deep: u32) -> Value {
    (0..deep).fold(Value::Int(1), |inner, _| obj(&[("a", inner)]))
}

/// What an ask writes, beyond a plain write with a version guard.
#[derive(Clone, Copy, Debug, Default)]
enum Odd {
    #[default]
    None,
    /// A guard of another kind (SHAPES 7.5 field 15): 2 to 6.
    Guard(u8),
    /// An insert.
    Insert,
    /// An order step.
    At,
    /// A mark.
    Mark,
    /// A deriver's bare mark in place of the write, for this output slot:
    /// no key, no change, no guard.
    Bare(u16),
}

/// One ask on the row `["p", row]` in stream 1, with its numbers.
#[derive(Clone, Debug)]
struct A {
    row: &'static str,
    path: Vec<&'static str>,
    /// The value set; `None` for a remove.
    value: Option<Value>,
    /// The version guard's sequence, under epoch 0.
    guard: Option<u64>,
    number: u64,
    before: u64,
    floor: u64,
    copy: u64,
    count: u64,
    odd: Odd,
    stream: u64,
}

/// A write of `value` to `row` at the field path `path`, numbered `number`
/// right after `number - 1`.
fn set(row: &'static str, path: &[&'static str], value: Value, number: u64) -> A {
    A {
        row,
        path: path.to_vec(),
        value: Some(value),
        guard: None,
        number,
        before: number - 1,
        floor: 0,
        copy: 0,
        count: 1,
        odd: Odd::None,
        stream: 1,
    }
}

/// A remove of `row` at `path`, numbered `number`.
fn remove(row: &'static str, path: &[&'static str], number: u64) -> A {
    A { value: None, ..set(row, path, Value::Null, number) }
}

impl A {
    fn guard(self, seq: u64) -> A {
        A { guard: Some(seq), ..self }
    }
    fn copy(self, copy: u64) -> A {
        A { copy, ..self }
    }
    fn before(self, before: u64) -> A {
        A { before, ..self }
    }
    fn floor(self, floor: u64) -> A {
        A { floor, ..self }
    }
    fn count(self, count: u64) -> A {
        A { count, ..self }
    }
    fn stream(self, stream: u64) -> A {
        A { stream, ..self }
    }
    fn odd(self, odd: Odd) -> A {
        A { odd, ..self }
    }
    /// Guarded by `absent` (guard kind 3).
    fn absent(self) -> A {
        self.odd(Odd::Guard(3))
    }
    /// Guarded by `present` (guard kind 4).
    fn present(self) -> A {
        self.odd(Odd::Guard(4))
    }

    /// The write's bytes, SHAPES 7.5 fields 14 and 15, and a mark.
    fn write(&self) -> Vec<u8> {
        let rows = [Step::Text("p"), Step::Text(self.row)];
        let path: Vec<Step<'_>> = self.path.iter().map(|s| Step::Text(s)).collect();
        let value = self.value.as_ref().map(enc);
        let ty = match (self.odd, &self.value) {
            (Odd::Insert, _) => Type::Insert,
            (_, Some(_)) => Type::Update,
            (_, None) => Type::Remove,
        };
        let at = matches!(self.odd, Odd::At).then_some(Step::Number(0));
        let equal = enc(&Value::Int(1));
        let guard = match (self.odd, self.guard) {
            (Odd::Guard(2), _) => Guard::Equals(&equal),
            (Odd::Guard(3), _) => Guard::Absent,
            (Odd::Guard(4), _) => Guard::Present,
            (Odd::Guard(5), _) => Guard::Lock("me", v(1)),
            (Odd::Guard(6), _) => Guard::Expired,
            (_, Some(seq)) => Guard::Version(v(seq)),
            (_, None) => Guard::None,
        };
        let mut out = Vec::new();
        put_ask_write(&mut out, ty, &rows, &path, at, value.as_deref(), guard);
        if matches!(self.odd, Odd::Mark) {
            // A marked write (SHAPES 7.5 field 14): bit 6 of its kind byte,
            // a deriver's write, judged as any write since stage M's M2.
            out[0] |= HAS_MARK;
        }
        out
    }
}

/// Set in the copy of this binary that runs with `shape-rule.2` off.
#[cfg(feature = "switch")]
const SHAPE_OFF: &str = "KERNEL_JUDGE_SHAPE_OFF";

/// Set in the copy of this binary that runs with `judged-writes.1` off.
#[cfg(feature = "switch")]
const GUARD_OFF: &str = "KERNEL_JUDGE_GUARD_OFF";

/// One group on one copy, judging asks.
struct J {
    g: Group,
    c: Chunks,
    fx: Effects,
    /// Each batch sealed, by its entry's index.
    entries: Vec<(u64, Vec<u8>)>,
    /// The batch sealed and not yet given its place in the log, if any:
    /// the door gives it as index 0 (DESIGN 2.5).
    waits: Option<Vec<u8>>,
    /// Whether the door gives the batches held: off, a step gives none, as
    /// `Group::step` does.
    door: bool,
}

impl J {
    fn new() -> J {
        J::with(&OPTS)
    }

    /// A group made with `o`, leading in term 1.
    fn with(o: &GroupOpts) -> J {
        let mut j =
            J { g: group(o), c: Chunks::new(), fx: Effects::new(), entries: Vec::new(), waits: None, door: true };
        // In the copy of this binary that the bite below runs, with
        // `shape-rule.2` off.
        #[cfg(feature = "switch")]
        if std::env::var_os(SHAPE_OFF).is_some() {
            rule::switch_off("shape-rule.2");
        }
        // In the copy that the row conditions' bite runs, with
        // `judged-writes.1` off.
        #[cfg(feature = "switch")]
        if std::env::var_os(GUARD_OFF).is_some() {
            rule::switch_off("judged-writes.1");
        }
        j.g.step(&mut j.c, Input::Gained { term: 1, tail: &[] }, &mut j.fx);
        j
    }

    /// Gives `asks` through the door in one step.
    fn judge(&mut self, asks: &[A]) {
        let bytes: Vec<Vec<u8>> = asks.iter().map(A::write).collect();
        let mut keys = Keys::new();
        let list: Vec<kernel::Ask<'_>> = asks
            .iter()
            .zip(&bytes)
            .map(|(a, b)| {
                let item = match a.odd {
                    Odd::Bare(slot) => Item::Mark(slot),
                    _ => Item::Write(Reader::new(b).ask_write(&mut keys).expect("a test's write reads strictly")),
                };
                let parts = AskParts {
                    stream: a.stream,
                    number: a.number,
                    floor: a.floor,
                    copy: a.copy,
                    before: a.before,
                    count: a.count,
                    item,
                };
                kernel::Ask { reply: Reply { link: 3, tag: 4, ask: a.number, session: 1 }, parts }
            })
            .collect();
        // The entries of the log past what was applied, and the batch
        // that waits for its place, through the door (DESIGN 2.5).
        if !self.door {
            self.g.step(&mut self.c, Input::Asks(&list), &mut self.fx);
            return;
        }
        let mut held: Vec<(u64, &[u8])> = self.entries.iter().map(|e| (e.0, &e.1[..])).collect();
        if let Some(b) = &self.waits {
            held.push((0, b));
        }
        self.g.step_held(&mut self.c, Input::Asks(&list), &held, &mut self.fx);
    }

    /// The open batch sealed with writer time from `clock`, left to wait
    /// for its place in the log (index 0 at the door).
    fn seal_waits(&mut self, clock: u64) {
        self.g.step(&mut self.c, Input::Seal { clock }, &mut self.fx);
        self.waits = Some(core::mem::take(&mut self.fx.batch));
    }

    /// The batch that waits given its place as entry `index` of term 1.
    fn place(&mut self, index: u64) {
        self.g.step(&mut self.c, Input::Appended { index, term: 1 }, &mut self.fx);
        let data = self.waits.take().expect("a batch waits");
        self.entries.push((index, data));
    }

    /// The answers the last step gave at once.
    fn now(&self) -> Vec<Said> {
        self.fx.answers.iter().map(said).collect()
    }

    /// Every answer waiting on a record not yet committed.
    fn waiting(&self) -> Vec<Said> {
        let mut out = Vec::new();
        self.g.waiting(&mut |a| out.push(said(&a)));
        out
    }

    /// How many records the open batch holds.
    fn records(&self) -> u32 {
        self.g.open().1
    }

    /// The log end, each item as text.
    fn end(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.g.log_end(&self.c, &mut |e| out.push(format!("{e:?}")));
        out
    }

    /// The log-end facts of row `["p", row]`: its version's sequence,
    /// whether it is there, and whether only the overlay holds it.
    fn row(&self, row: &str) -> Option<(u64, bool, bool)> {
        let want = key(row);
        let mut found = None;
        self.g.log_end(&self.c, &mut |e| {
            if let EndItem::Row { key, version, here, overlay } = e {
                if key == want.as_slice() {
                    found = Some((version.seq(), here, overlay));
                }
            }
        });
        found
    }

    /// The mark of stream 1 at the log end, if the judge has noted it.
    fn mark(&self) -> Option<u64> {
        let mut found = None;
        self.g.log_end(&self.c, &mut |e| {
            if let EndItem::Mark { stream: 1, mark, .. } = e {
                found = Some(mark);
            }
        });
        found
    }

    /// The open batch sealed with writer time from `clock`, and appended as
    /// entry `index` of term 1.
    fn seal(&mut self, index: u64, clock: u64) {
        self.g.step(&mut self.c, Input::Seal { clock }, &mut self.fx);
        let data = core::mem::take(&mut self.fx.batch);
        self.g.step(&mut self.c, Input::Appended { index, term: 1 }, &mut self.fx);
        self.entries.push((index, data));
    }

    /// Entries up to `index` committed: the answers that go.
    fn commit(&mut self, index: u64) -> Vec<Said> {
        self.g.step(&mut self.c, Input::Committed { index }, &mut self.fx);
        self.now()
    }

    /// The entry at `index`, sealed here, applied.
    fn apply(&mut self, index: u64) {
        let k = self.entries.iter().position(|e| e.0 == index).expect("a test applies an entry it sealed");
        let (_, data) = self.entries.remove(k);
        self.g.step(&mut self.c, Input::Apply(Entry { index, term: 1, data: &data }), &mut self.fx);
    }

    /// The open batch sealed with writer time `time` as entry `index`,
    /// committed and applied: the answers the commit gave.
    fn seal_and_apply(&mut self, index: u64, time: u64) -> Vec<Said> {
        self.seal(index, time);
        let sent = self.commit(index);
        self.apply(index);
        sent
    }

    #[cfg(feature = "tally")]
    fn verdicts(&self) -> Vec<kernel::Verdict> {
        self.fx.judged.iter().map(|j| j.verdict).collect()
    }
}

/// An answer, as a test reads it: the ask's number, its copy, its code,
/// the sequences of its version and current, and whether it is skipped.
type Said = (u64, u64, u8, Option<u64>, Option<u64>, bool);

fn said(a: &Answer) -> Said {
    (a.reply.ask, a.copy, a.code, a.version.map(|v| v.seq()), a.current.map(|v| v.seq()), a.skipped)
}

fn done(number: u64, copy: u64, seq: u64) -> Said {
    (number, copy, 0, Some(seq), None, false)
}

/// A first send's final refusal judged while the open batch holds records:
/// it rests on that batch, so it goes with the batch's commit, not at once
/// (DESIGN 2.5).
fn rests(j: &J, refused: Said) {
    assert!(!j.now().contains(&refused), "{refused:?} went at once");
    assert!(j.waiting().contains(&refused), "{refused:?} does not wait on the open batch");
}

fn key(row: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, &[Step::Text("p"), Step::Text(row)]);
    out
}

#[test]
fn a_write_at_the_mark_is_a_repeat_that_waits_on_its_kept_answer() {
    let mut j = J::new();
    j.judge(&[set("x", &[], Value::Int(1), 1)]);
    assert_eq!(j.now(), []);
    assert_eq!(j.waiting(), [done(1, 0, 1)], "the take waits on its record");
    assert_eq!((j.records(), j.mark()), (1, Some(1)));
    // Its copy, at the mark: never judged again. Its kept answer is in the
    // open batch, so the repeat waits on it too.
    j.judge(&[set("x", &[], Value::Int(1), 1).copy(1)]);
    assert_eq!(j.now(), []);
    assert_eq!(j.waiting(), [done(1, 0, 1), done(1, 1, 1)]);
    assert_eq!(j.records(), 1, "a repeat writes no record");
    #[cfg(feature = "tally")]
    {
        assert_eq!(j.verdicts(), [kernel::Verdict::Repeat]);
        assert_eq!(j.fx.judged[0].mark, 1);
        assert_eq!((j.g.tally().repeats, j.g.tally().repeats_tail), (1, 1));
    }
}

/// A repeat whose kept answer has not committed waits on it, and goes when
/// the commit reaches its record's entry; a repeat after that gets its kept
/// answer at once. The kept answer names its batch on the log end until
/// the batch is appended, and its entry from then on, as the applied layer
/// does (DESIGN 2.6; step B6).
#[test]
fn a_repeat_waits_until_its_kept_answer_commits() {
    let mut j = J::new();
    let kept = |j: &J| {
        let (mut applied, mut end) = (Vec::new(), Vec::new());
        j.g.table(&mut |t| {
            if let TableItem::Kept { number, index, .. } = t {
                applied.push((number, index));
            }
        });
        j.g.log_end(&j.c, &mut |e| {
            if let EndItem::Kept { number, index, .. } = e {
                end.push((number, index));
            }
        });
        (applied, end)
    };
    j.judge(&[set("x", &[], Value::Int(1), 1)]);
    j.judge(&[set("x", &[], Value::Int(1), 1).copy(1)]);
    assert_eq!(j.now(), [], "the repeat does not go at once");
    assert_eq!(j.waiting(), [done(1, 0, 1), done(1, 1, 1)]);
    assert_eq!(kept(&j), (vec![], vec![(1, 0)]), "in the open batch: no entry yet");
    j.seal(1, 0);
    assert_eq!(kept(&j), (vec![], vec![(1, 1)]), "appended: entry 1");
    assert_eq!(j.commit(1), [done(1, 0, 1), done(1, 1, 1)], "both go, in the order judged");
    assert_eq!(j.waiting(), []);
    j.judge(&[set("x", &[], Value::Int(1), 1).copy(2)]);
    assert_eq!(j.now(), [done(1, 2, 1)], "committed: at once");
    j.apply(1);
    assert_eq!(kept(&j), (vec![(1, 1)], vec![(1, 1)]), "both layers name entry 1");
    // With nothing open and every batch committed, a first send's refusal
    // rests on nothing and goes at once.
    j.judge(&[set("x", &[], Value::Int(2), 2).guard(0)]);
    assert_eq!(j.now(), [(2, 0, CONFLICT, None, Some(1), false)]);
}

#[test]
fn a_number_before_above_the_mark_is_refused_gap_at_once_and_changes_nothing() {
    let mut j = J::new();
    j.judge(&[set("x", &[], Value::Int(1), 1)]);
    let end = j.end();
    // Number 3 says 2 came before it, but the mark is 1.
    j.judge(&[set("x", &[], Value::Int(3), 3)]);
    assert_eq!(j.now(), [(3, 0, GAP, None, None, false)], "gap goes at once, even with records open");
    assert_eq!(j.waiting(), [done(1, 0, 1)]);
    assert_eq!((j.records(), j.end()), (1, end), "nothing changes");
    // The same number with no gap is taken.
    j.judge(&[set("x", &[], Value::Int(3), 3).before(1)]);
    assert_eq!(j.waiting(), [done(1, 0, 1), done(3, 0, 2)]);
    assert_eq!(j.mark(), Some(3));
    #[cfg(feature = "tally")]
    assert_eq!(j.g.tally().gaps, 1);
}

#[test]
fn a_write_to_a_slot_the_log_does_not_hold_open_is_moved_at_once_and_changes_nothing() {
    // `slot-table.1`, held without a switch (DESIGN 4.3). Of two slots the
    // group holds only the one partition "p" does not hash to.
    let mine = u32::from(slot_of(b"p", 1));
    let mut j = J::with(&GroupOpts { held: (1 - mine, 1), ..OPTS });
    let end = j.end();
    let asks = [set("x", &[], Value::Int(1), 1), set("y", &[], Value::Int(2), 2).copy(1)];
    j.judge(&asks);
    let moved = |number, copy| (number, copy, 141, None, None, false);
    assert_eq!(j.now(), [moved(1, 0), moved(2, 1)], "moved goes at once, on every copy");
    assert!(j.fx.answers.iter().all(|a| a.server.is_none()), "the group names no server");
    assert_eq!((j.records(), j.end(), j.mark(), j.waiting()), (0, end, None, vec![]), "nothing changes");
    #[cfg(feature = "tally")]
    assert_eq!(j.verdicts(), [kernel::Verdict::Moved, kernel::Verdict::Moved]);
    // A group that holds the slot takes the same writes.
    let mut k = J::with(&GroupOpts { held: (mine, 1), ..OPTS });
    k.judge(&asks);
    assert_eq!((k.now(), k.waiting()), (vec![], vec![done(1, 0, 1), done(2, 1, 2)]));
}

#[test]
fn a_group_holds_a_run_of_one_slot_or_more_inside_its_slots() {
    for held in [(0, 0), (2, 1), (1, 2), (0, 3), (u32::MAX, 2)] {
        let made = std::panic::catch_unwind(|| group(&GroupOpts { held, ..OPTS }));
        assert!(made.is_err(), "{held:?} made a group");
    }
    for held in [(0, 1), (1, 1), (0, 2)] {
        let _ = group(&GroupOpts { held, ..OPTS });
    }
}

#[test]
fn a_repeat_gets_its_kept_answer_until_the_floor_drops_it_then_skipped() {
    let mut j = J::new();
    j.judge(&[set("x", &[], Value::Int(1), 1), set("y", &[], Value::Int(2), 2), set("z", &[], Value::Int(3), 3)]);
    // The writer's floor is 2: it no longer sends 1, so 1's answer goes.
    j.judge(&[set("w", &[], Value::Int(4), 4).floor(2)]);
    let mut kept = Vec::new();
    j.g.log_end(&j.c, &mut |e| {
        if let EndItem::Kept { number, version, index, .. } = e {
            kept.push((number, version.map(|v| v.seq()), index));
        }
    });
    assert_eq!(kept, [(2, Some(2), 0), (3, Some(3), 0), (4, Some(4), 0)], "kept from the floor, still open");
    j.judge(&[set("y", &[], Value::Int(2), 2).copy(1), set("x", &[], Value::Int(1), 1).copy(1)]);
    let w = j.waiting();
    assert_eq!(w[4..], [done(2, 1, 2), (1, 1, 0, None, None, true)], "2 kept, 1 skipped; both rest on the open batch");
    assert_eq!(j.records(), 4);
}

#[test]
fn a_stale_guard_first_sent_rests_with_no_record_and_resent_is_logged() {
    let mut j = J::new();
    // With no record open, a first send's refusal rests on nothing and goes
    // at once: a guard of (0, 5) on a key never written.
    j.judge(&[set("x", &[], Value::Int(1), 1).guard(5)]);
    assert_eq!(j.now(), [(1, 0, CONFLICT, None, Some(0), false)]);
    assert_eq!((j.records(), j.mark()), (0, None), "no record and no mark");
    // A guard of (0, 0) on a key never written passes.
    j.judge(&[set("x", &[], Value::Int(1), 1).guard(0)]);
    assert_eq!(j.waiting(), [done(1, 0, 1)]);
    // A stale guard, first sent: refused with the version the row holds at
    // the log end, resting on the open batch.
    j.judge(&[set("x", &[], Value::Int(2), 2).guard(0)]);
    assert_eq!(j.now(), []);
    assert_eq!(j.waiting()[1], (2, 0, CONFLICT, None, Some(1), false));
    assert_eq!((j.records(), j.mark()), (1, Some(1)));
    // Resent: logged as an outcome record, kept and raising the mark.
    j.judge(&[set("x", &[], Value::Int(2), 2).guard(0).copy(1)]);
    assert_eq!(j.waiting()[2], (2, 1, CONFLICT, None, Some(1), false));
    assert_eq!((j.records(), j.mark()), (2, Some(2)));
    // Sent once more: a repeat, given the kept refusal.
    j.judge(&[set("x", &[], Value::Int(2), 2).guard(0).copy(2)]);
    assert_eq!(j.waiting()[3], (2, 2, CONFLICT, None, Some(1), false));
    assert_eq!(j.records(), 2);
    assert_eq!(j.row("x"), Some((1, true, true)), "the refusals changed no row");
    #[cfg(feature = "tally")]
    assert_eq!((j.g.tally().conflicts, j.g.tally().never_written), (3, 1));
}

#[test]
fn a_field_write_to_a_row_not_there_is_refused_absent_row() {
    let mut j = J::new();
    j.judge(&[set("x", &["a"], Value::Int(1), 1)]);
    assert_eq!(j.now(), [(1, 0, ABSENT_ROW, None, None, false)]);
    assert_eq!((j.records(), j.row("x")), (0, None));
    // A field remove of a row not there is no refusal: a remove of nothing.
    j.judge(&[remove("x", &["a"], 1)]);
    assert_eq!(j.waiting(), [done(1, 0, 0)]);
    // Once the row is there, the field write is taken.
    j.judge(&[set("x", &[], obj(&[]), 2), set("x", &["a"], Value::Int(1), 3)]);
    assert_eq!(j.waiting()[1..], [done(2, 0, 2), done(3, 0, 3)]);
    // Resent after a whole remove, the refusal is logged.
    j.judge(&[remove("x", &[], 4), set("x", &["a"], Value::Int(1), 5).copy(1)]);
    assert_eq!(j.waiting()[4], (5, 1, ABSENT_ROW, None, None, false));
    assert_eq!(j.records(), 5);
    #[cfg(feature = "tally")]
    assert_eq!(j.g.tally().absent, 2);
}

#[test]
fn a_remove_of_nothing_logs_a_record_answered_with_the_rows_version() {
    let mut j = J::new();
    j.judge(&[remove("x", &[], 1)]);
    assert_eq!(j.waiting(), [done(1, 0, 0)], "never written: (0, 0)");
    assert_eq!((j.records(), j.mark(), j.row("x")), (1, Some(1), None), "a record, the mark, no row");
    j.judge(&[set("x", &[], Value::Int(1), 2), remove("x", &[], 3), remove("x", &[], 4)]);
    assert_eq!(j.waiting()[1..], [done(2, 0, 2), done(3, 0, 3), done(4, 0, 3)], "the second: the remove's version");
    assert_eq!(j.row("x"), Some((3, false, true)));
    assert_eq!(j.records(), 4);
    #[cfg(feature = "tally")]
    {
        assert_eq!(j.g.tally().nothing, 2);
        let nothing = kernel::Verdict::Nothing(v(3));
        assert_eq!(j.verdicts(), [kernel::Verdict::Taken(v(2)), kernel::Verdict::Taken(v(3)), nothing]);
        assert_eq!(j.fx.judged[2].stamped, Some(v(4)), "its record has its own sequence");
    }
}

/// Each ask slice 1 leaves out is refused at once by the internal code,
/// and changes nothing: no record, no mark, no log-end fact.
fn left_out(asks: &[A]) {
    let mut j = J::new();
    j.judge(&[set("x", &[], obj(&[("b", Value::Int(1))]), 1)]);
    let end = j.end();
    for a in asks {
        j.judge(core::slice::from_ref(a));
        assert_eq!(j.now(), [(a.number, a.copy, LEFT_OUT, None, None, false)], "{a:?}");
        assert_eq!((j.records(), j.end()), (1, end.clone()), "{a:?} changed nothing");
        #[cfg(feature = "tally")]
        assert_eq!(j.verdicts(), [kernel::Verdict::Refused(LEFT_OUT)], "{a:?}");
    }
    assert_eq!(j.waiting(), [done(1, 0, 1)]);
}

#[test]
fn a_count_above_1_and_a_mark_are_left_out() {
    left_out(&[set("x", &[], Value::Int(2), 2).count(2), set("x", &[], Value::Int(2), 2).odd(Odd::Mark)]);
    // A count of 0 is no ask's either.
    left_out(&[set("x", &[], Value::Int(2), 2).count(0)]);
}

/// A deriver reader's stream: bit 63, a name part, source slot 7.
const DERIVER: u64 = MARK_STREAM | (0x3_9cf6_1f15_2e4a << 12) | 7;

/// Since stage M's M2 a deriver's write is judged as any write: marked as
/// the law asks, bit 6 on a bit-63 stream, it is taken, and its record
/// carries bit 6 and the reader's stream. One whose bit 6 does not match
/// its stream's bit 63 is left out, as the whole ask's read refuses it
/// (`check_mark`): the record writers set bit 6 from the stream, so an
/// unmarked write on a deriver's stream would make a record with bit 6
/// (the deriver's design, 2.9). A marked write on a plain stream is left
/// out above.
#[test]
fn a_deriver_s_marked_write_is_taken_and_an_unmarked_one_left_out() {
    left_out(&[set("x", &[], Value::Int(2), 1).stream(DERIVER)]);
    let mut j = J::new();
    let number = 5 * 256 + 1;
    j.judge(&[set("x", &[], Value::Int(2), number).stream(DERIVER).odd(Odd::Mark).before(0)]);
    assert_eq!(j.waiting(), [done(number, 0, 1)], "taken, its answer waits for the commit");
    let (bytes, count) = j.g.open();
    let rec = Reader::new(bytes).record(&mut Keys::new()).expect("the record reads strictly");
    assert_eq!((count, rec.bytes[1] & HAS_MARK), (1, HAS_MARK), "one record, with bit 6");
    let Body::Change { numbers, .. } = rec.body else { panic!("a change record: {:?}", rec.body) };
    assert_eq!((numbers.stream, numbers.number), (DERIVER, number));
    // A copy at the mark is a repeat: its kept answer, no second record.
    j.judge(&[set("x", &[], Value::Int(2), number).stream(DERIVER).odd(Odd::Mark).before(0).copy(1)]);
    assert_eq!((j.records(), j.waiting()[1]), (1, done(number, 1, 1)));
}

/// A bare mark has no key: the warming hashes, gives room to, finds and
/// touches only the asks with one, so a bare mark makes one stream-table
/// probe and no key index probe (CP3), and asks with and without bare
/// marks among them, one a step or all in one, give the same answers,
/// records and log end (the deriver's design, 2.9).
#[test]
fn a_bare_mark_is_judged_with_no_key_and_one_stream_probe() {
    let slot = 1;
    let bare = |number: u64, before: u64| {
        set("x", &[], Value::Null, number).stream(DERIVER).odd(Odd::Bare(slot)).before(before)
    };
    let asks = [
        set("x", &[], obj(&[]), 1),
        bare(256 + 255, 0),
        set("y", &[], Value::Int(2), 2),
        bare(2 * 256 + 255, 256 + 255),
        set("x", &["a"], Value::Int(3), 3),
        bare(2 * 256 + 255, 256 + 255).copy(1),
    ];
    let mut all = J::new();
    all.judge(&asks);
    let mut one = J::new();
    let mut at_once = Vec::new();
    for a in &asks {
        one.judge(core::slice::from_ref(a));
        at_once.extend(one.now());
    }
    assert_eq!((at_once, one.waiting(), one.g.open(), one.end()), (all.now(), all.waiting(), all.g.open(), all.end()));
    assert_eq!(all.records(), 5, "three writes and two bare marks; the copy is a repeat");
    let w = all.waiting();
    assert_eq!(w[1], (256 + 255, 0, 0, None, None, false), "a bare mark is done with no version");
    assert_eq!(w[5], (2 * 256 + 255, 1, 0, None, None, false), "its copy waits on its kept answer");
    #[cfg(feature = "tally")]
    {
        let t = all.g.tally();
        assert_eq!((t.index_finds, t.hashes, t.stream_finds), (3, 3, 6), "keys found for the writes alone");
    }
}

/// A bare mark to a slot the group's resource does not have is left out
/// before the stream table, so it makes no stream, no record and no mark;
/// and one on a plain stream, or two items in one ask, is left out as a
/// write's would be (the deriver's design, 2.9). None panics.
#[test]
fn a_bare_mark_to_a_slot_past_the_count_or_on_a_plain_stream_is_left_out() {
    let bare = |slot: u16| set("x", &[], Value::Null, 255).stream(DERIVER).odd(Odd::Bare(slot)).before(0);
    let slot = 1;
    left_out(&[bare(2), bare(4095), bare(u16::MAX), bare(slot).stream(1), bare(slot).count(2)]);
    let mut j = J::new();
    j.judge(&[bare(2)]);
    let mut streams = 0;
    j.g.log_end(&j.c, &mut |e| streams += u32::from(matches!(e, EndItem::Mark { .. })));
    assert_eq!(streams, 0, "no stream made for a slot past the count");
    #[cfg(feature = "tally")]
    assert_eq!(j.g.tally().stream_finds, 0);
}

/// `slot-table.1` holds for a bare mark as for a write (since `v5`'s step
/// S3b came into stage M): a bare mark to a slot inside the group's slots
/// but outside the run its log holds open is `moved` at once, on every
/// copy, before its stream is found, so it makes no record, no stream and
/// no mark, and names no server. A group that holds the slot takes it.
#[test]
fn a_bare_mark_to_a_slot_the_log_does_not_hold_open_is_moved_at_once() {
    let bare = |slot: u16| set("x", &[], Value::Null, 255).stream(DERIVER).odd(Odd::Bare(slot)).before(0);
    let mut j = J::with(&GroupOpts { held: (0, 1), ..OPTS });
    let end = j.end();
    j.judge(&[bare(1), bare(1).copy(1)]);
    let moved = |copy| (255, copy, 141, None, None, false);
    assert_eq!(j.now(), [moved(0), moved(1)], "moved goes at once, on every copy");
    assert!(j.fx.answers.iter().all(|a| a.server.is_none()), "the group names no server");
    let mut streams = 0;
    j.g.log_end(&j.c, &mut |e| streams += u32::from(matches!(e, EndItem::Mark { .. })));
    assert_eq!((j.records(), j.end(), streams, j.waiting()), (0, end, 0, vec![]), "nothing changes");
    #[cfg(feature = "tally")]
    {
        assert_eq!(j.verdicts(), [kernel::Verdict::Moved, kernel::Verdict::Moved]);
        assert_eq!(j.g.tally().stream_finds, 0, "no stream found");
    }
    let mut k = J::with(&GroupOpts { held: (1, 1), ..OPTS });
    k.judge(&[bare(1)]);
    assert_eq!((k.now(), k.waiting()), (vec![], vec![(255, 0, 0, None, None, false)]));
}

/// A deriver's marked write below bytes is refused `bad-shape`, a refusal
/// on the row since V5-50, so it is logged on every copy, its first send
/// too, with bit 6, and raises the mark, as `conflict` and `absent-row` are
/// (`srchi-marks.6`; the deriver's design, 2.6 and 2.9). A session's first
/// send leaves no record (the test above it).
#[test]
fn a_marked_write_below_bytes_is_refused_bad_shape_and_logged_on_its_first_send() {
    let mut j = J::new();
    j.judge(&[set("x", &[], obj(&[("b", Value::Bytes(vec![1, 2]))]), 1)]);
    j.seal_and_apply(1, 9);
    let number = 5 * 256 + 1;
    j.judge(&[set("x", &["b", "c"], Value::Int(1), number).stream(DERIVER).odd(Odd::Mark).before(0)]);
    assert_eq!(j.now(), [], "its refusal waits on its record");
    let (bytes, count) = j.g.open();
    let rec = Reader::new(bytes).record(&mut Keys::new()).expect("the record reads strictly");
    assert_eq!((count, rec.bytes[1] & HAS_MARK), (1, HAS_MARK), "one record, with bit 6");
    let Body::Outcome { numbers, outcome, .. } = rec.body else { panic!("an outcome record: {:?}", rec.body) };
    assert_eq!((numbers.stream, numbers.number, outcome), (DERIVER, number, Outcome::Refusal(BAD_SHAPE)));
    let sent = j.seal_and_apply(2, 9);
    assert_eq!(sent, [(number, 0, BAD_SHAPE, None, None, false)], "refused once its record commits");
}

/// A bare mark's slot is bounded by the 4,096 slots `wire` reads too, not
/// by the group's count alone: in a group of 8,192 slots a bare mark to
/// slot 4,096 or past it is left out before its stream is found, so it
/// puts no record that no copy can read (`BadSlot`); one to slot 4,095 is
/// taken, and its sealed batch applies on a follower from its bytes (the
/// deriver's design, 2.9, call 2, since stage M's review).
#[test]
fn a_bare_mark_past_the_slots_wire_reads_is_left_out_in_a_wide_group() {
    let wide = GroupOpts { slots: 8192, held: (0, 8192), ..OPTS };
    let bare = |slot: u16| set("x", &[], Value::Null, 255).stream(DERIVER).odd(Odd::Bare(slot)).before(0);
    let mut j = J::with(&wide);
    for slot in [4096, 4097, 8191] {
        j.judge(&[bare(slot)]);
        assert_eq!(j.now(), [(255, 0, LEFT_OUT, None, None, false)], "slot {slot}");
    }
    let mut streams = 0;
    j.g.log_end(&j.c, &mut |e| streams += u32::from(matches!(e, EndItem::Mark { .. })));
    assert_eq!((j.records(), streams), (0, 0), "no record and no stream");
    j.judge(&[bare(4095)]);
    assert_eq!(j.waiting(), [(255, 0, 0, None, None, false)], "the last slot `wire` reads is taken");
    j.seal(1, 0);
    let mut f = group(&wide);
    let (mut c, mut fx) = (Chunks::new(), Effects::new());
    f.step(&mut c, Input::Apply(Entry { index: 1, term: 1, data: &j.entries[0].1 }), &mut fx);
    let mut marks = Vec::new();
    f.table(&mut |t| {
        if let TableItem::Mark { slot, stream, mark } = t {
            marks.push((slot, stream, mark));
        }
    });
    assert_eq!(marks, [(4095, DERIVER, 255)], "a follower applies it from its bytes");
}

/// A deriver's marks are its applied log's alone (`marks`; the deriver's
/// design, 2.9, call 8): a leader whose judge made streams for a marked
/// write left out and for a `gap`, neither of which put a record, gives
/// the marks a follower of the same log gives, and no stream at mark 0.
#[test]
fn a_leaders_marks_are_a_followers_after_a_left_out_write_and_a_gap() {
    let name = 0x3_9cf6_1f15_2e4a;
    let ours = |source: u64| MARK_STREAM | (name << 12) | source;
    let marked = |row: &'static str, number: u64, source: u64| {
        set(row, &[], Value::Int(1), number).stream(ours(source)).odd(Odd::Mark).before(0)
    };
    let mut j = J::new();
    j.judge(&[marked("x", 256, 7), marked("y", 256, 8).count(2), marked("z", 512, 9).before(256)]);
    let at_once = [(256, 0, LEFT_OUT, None, None, false), (512, 0, GAP, None, None, false)];
    assert_eq!((j.now(), j.records()), (at_once.to_vec(), 1), "one taken, one left out, one a gap");
    j.seal(1, 0);
    let data = j.entries[0].1.clone();
    assert_eq!(j.commit(1), [done(256, 0, 1)]);
    j.apply(1);
    let mut f = group(&OPTS);
    let (mut c, mut fx) = (Chunks::new(), Effects::new());
    f.step(&mut c, Input::Apply(Entry { index: 1, term: 1, data: &data }), &mut fx);
    let marks = |g: &Group| {
        let mut out = Vec::new();
        g.marks(name, &mut |slot, stream, mark| out.push((slot, stream, mark)));
        out
    };
    let slot = slot_of(b"p", 1);
    assert_eq!(marks(&f), [(slot, ours(7), 256)], "the follower's");
    assert_eq!(marks(&j.g), marks(&f), "the leader's, as the follower's");
}

/// The warming counts each key of a step once when a bare mark stands
/// among its asks: the room it gives the key index reads each keyed ask's
/// key by its place among the asks with a key (`keyed`, through the
/// warming's map of those places). Four keys there, then a step of a bare
/// mark, four new keys of the same table and the first of them again: one
/// an ask that is nine, so the table's room is counted key by key, and
/// eight keys grow it once, to 16 slots. A key read by its place among all
/// the asks would make the bare mark's empty key one more, and the table
/// would grow twice.
#[test]
fn a_bare_mark_in_a_step_that_grows_a_table_leaves_each_key_counted_once() {
    let t = kernel::index::hash(&OPTS.key, &key("g0")) >> 26;
    let rows: Vec<&'static str> = (0..)
        .map(|i| &*String::leak(format!("g{i}")))
        .filter(|r| kernel::index::hash(&OPTS.key, &key(r)) >> 26 == t)
        .take(8)
        .collect();
    let mut j = J::new();
    let first: Vec<A> = rows[..4].iter().zip(1..).map(|(r, n)| set(r, &[], Value::Int(1), n)).collect();
    j.judge(&first);
    assert_eq!(j.g.key_index().table(t), (4, 8), "four keys, at most half full");
    let mut step = vec![set("x", &[], Value::Null, 256 + 255).stream(DERIVER).odd(Odd::Bare(1)).before(0)];
    step.extend(rows[4..].iter().zip(5..).map(|(r, n)| set(r, &[], Value::Int(1), n)));
    step.push(set(rows[4], &["a"], Value::Int(2), 9));
    j.judge(&step);
    assert_eq!(j.g.key_index().table(t), (8, 16), "room for eight keys: grown once");
    assert_eq!(j.waiting().len(), 10, "every ask taken");
}

/// K4 (spec/SURFACE.md 5.5): `lock` stays left out on a whole row and on
/// a field, until A3's fences. Before AV every guard past `version` was
/// left out on a whole row too; until A2, `absent` and `present` on a field
/// (`field-guards.1`, judged since in `tests/values.rs`, V1 and V2); until
/// A2's last step (SURFACE 5.11), `equals` on both (judged since in
/// `tests/values.rs`, Q1 to Q4); until A3's first part (5.13 pick 13),
/// `expired` on both (judged since in `tests/ttl.rs`, L9).
#[test]
fn lock_an_insert_and_an_order_step_are_left_out() {
    let mut asks: Vec<A> = vec![set("x", &[], Value::Int(2), 2).odd(Odd::Guard(5))];
    asks.push(set("x", &["b"], Value::Int(2), 2).odd(Odd::Guard(5)));
    asks.push(remove("x", &["b"], 2).odd(Odd::Guard(5)));
    asks.push(set("x", &[], Value::Int(2), 2).odd(Odd::Insert));
    asks.push(set("x", &["b"], Value::Int(2), 2).odd(Odd::At));
    left_out(&asks);
}

/// The answer to copy `copy` of ask `number`: given at once in the last
/// step, or the latest one waiting on a record not yet committed.
fn answer_to(j: &J, number: u64, copy: u64) -> Said {
    j.now()
        .into_iter()
        .chain(j.waiting())
        .rfind(|a| a.0 == number && a.1 == copy)
        .unwrap_or_else(|| panic!("no answer to ask {number}, copy {copy}"))
}

/// A refusal `conflict` of copy 0 of ask `number`, naming the sequence
/// `current` the row holds at the log end.
fn conflict(number: u64, current: u64) -> Said {
    (number, 0, CONFLICT, None, Some(current), false)
}

/// K1 (spec/SURFACE.md 5.5): a whole row's `absent` and `present` read
/// the row's presence at the log end, with no version guard anywhere: a
/// row never written, written in the open batch, in a batch sealed and not
/// yet applied, applied, removed in the open batch, and removed and
/// applied. Each refusal is `conflict` with the version the row holds
/// there. A refused first send leaves no record, so its number goes again.
#[test]
fn absent_and_present_read_a_whole_rows_presence_at_the_log_end() {
    let mut j = J::new();
    // Never written: `present` is refused with (0, 0), at once, since
    // nothing is open; `absent` is taken.
    j.judge(&[set("a", &[], Value::Int(1), 1).present()]);
    assert_eq!(answer_to(&j, 1, 0), conflict(1, 0));
    j.judge(&[set("a", &[], Value::Int(1), 1).absent()]);
    assert_eq!(answer_to(&j, 1, 0), done(1, 0, 1));
    // Written in the open batch, not sealed: there.
    j.judge(&[set("a", &[], Value::Int(2), 2).absent()]);
    assert_eq!(answer_to(&j, 2, 0), conflict(2, 1));
    j.judge(&[set("a", &[], Value::Int(2), 2).present()]);
    assert_eq!(answer_to(&j, 2, 0), done(2, 0, 2));
    // Sealed and not yet applied, nor committed: there.
    j.seal(1, 10);
    j.judge(&[set("a", &[], Value::Int(3), 3).absent()]);
    assert_eq!(answer_to(&j, 3, 0), conflict(3, 2));
    j.judge(&[set("a", &[], Value::Int(3), 3).present()]);
    assert_eq!(answer_to(&j, 3, 0), done(3, 0, 3));
    // Applied: there.
    j.seal(2, 11);
    j.commit(2);
    j.apply(1);
    j.apply(2);
    assert_eq!(j.row("a"), Some((3, true, false)), "applied");
    j.judge(&[set("a", &[], Value::Int(4), 4).absent()]);
    assert_eq!(j.now(), [conflict(4, 3)], "nothing open: at once");
    j.judge(&[set("a", &[], Value::Int(4), 4).present()]);
    assert_eq!(answer_to(&j, 4, 0), done(4, 0, 4));
    // Removed in the open batch, by a remove guarded by `present`: not
    // there, though its version is the remove's, not (0, 0).
    j.judge(&[remove("a", &[], 5).present()]);
    assert_eq!(answer_to(&j, 5, 0), done(5, 0, 5));
    j.judge(&[set("a", &[], Value::Int(6), 6).present()]);
    assert_eq!(answer_to(&j, 6, 0), conflict(6, 5));
    j.judge(&[set("a", &[], Value::Int(6), 6).absent()]);
    assert_eq!(answer_to(&j, 6, 0), done(6, 0, 6));
    // Removed and applied.
    j.judge(&[remove("a", &[], 7).present()]);
    assert_eq!(answer_to(&j, 7, 0), done(7, 0, 7));
    j.seal_and_apply(3, 12);
    assert_eq!(j.row("a"), Some((7, false, false)), "removed, applied");
    j.judge(&[set("a", &[], Value::Int(8), 8).present()]);
    assert_eq!(j.now(), [conflict(8, 7)]);
    j.judge(&[set("a", &[], Value::Int(8), 8).absent()]);
    assert_eq!(answer_to(&j, 8, 0), done(8, 0, 8));
    // A remove of a row not there: guarded by `present`, refused; by
    // `absent`, a remove of nothing, answered with the row's version.
    j.judge(&[remove("b", &[], 9).present()]);
    assert_eq!(answer_to(&j, 9, 0), conflict(9, 0));
    j.judge(&[remove("b", &[], 9).absent()]);
    assert_eq!(answer_to(&j, 9, 0), done(9, 0, 0));
    j.judge(&[remove("a", &[], 10).absent()]);
    assert_eq!(answer_to(&j, 10, 0), conflict(10, 8), "a is there again");
}

/// K2 (spec/SURFACE.md 5.5): a failed `absent` or `present` is a final
/// refusal, as a stale version guard is (`client-sessions.7`): a first
/// send rests on the open batch, or goes at once with nothing open, with
/// no record and no mark; a resend is logged and raises the mark; a copy
/// after that is a repeat, answered with the kept refusal.
#[test]
fn a_failed_absent_or_present_is_a_final_refusal() {
    let mut j = J::new();
    j.judge(&[set("x", &[], Value::Int(1), 1)]);
    j.judge(&[set("x", &[], Value::Int(2), 2).absent()]);
    rests(&j, conflict(2, 1));
    assert_eq!((j.records(), j.mark()), (1, Some(1)), "no record and no mark");
    j.judge(&[set("x", &[], Value::Int(2), 2).absent().copy(1)]);
    assert_eq!(answer_to(&j, 2, 1), (2, 1, CONFLICT, None, Some(1), false));
    assert_eq!((j.records(), j.mark()), (2, Some(2)), "the resend is logged");
    j.judge(&[set("x", &[], Value::Int(2), 2).absent().copy(2)]);
    assert_eq!(answer_to(&j, 2, 2), (2, 2, CONFLICT, None, Some(1), false));
    assert_eq!(j.records(), 2, "a repeat writes no record");
    j.seal_and_apply(1, 10);
    // `present` on a row not there, first sent with nothing open: at once.
    j.judge(&[set("y", &[], Value::Int(1), 3).present()]);
    assert_eq!(j.now(), [conflict(3, 0)]);
    assert_eq!((j.records(), j.mark()), (0, Some(2)));
    j.judge(&[set("y", &[], Value::Int(1), 3).present().copy(1)]);
    assert_eq!(answer_to(&j, 3, 1), (3, 1, CONFLICT, None, Some(0), false));
    assert_eq!((j.records(), j.mark()), (1, Some(3)));
    assert_eq!(j.row("x"), Some((1, true, false)), "the refusals changed no row");
}

/// K3 (spec/SURFACE.md 5.5, pick 7): a removed row's version is the
/// remove's, not (0, 0), so `if: { version }` with (0, 0), "never
/// written", is refused on it, while `absent`, "not there now", passes.
#[test]
fn a_removed_rows_version_is_not_never_written_but_absent_passes() {
    let mut j = J::new();
    j.judge(&[set("y", &[], Value::Int(1), 1), remove("y", &[], 2)]);
    j.seal_and_apply(1, 10);
    j.judge(&[set("y", &[], Value::Int(3), 3).guard(0)]);
    assert_eq!(j.now(), [conflict(3, 2)], "never written: refused, naming the remove's version");
    j.judge(&[set("y", &[], Value::Int(3), 3).absent()]);
    assert_eq!(answer_to(&j, 3, 0), done(3, 0, 3));
}

/// K5 (spec/SURFACE.md 5.5; DESIGN 5.4 gate 10): `judged-writes.1`'s
/// second site bites. K1 and K2 read no version guard, so with the id off
/// only the site of `absent` and `present` can turn them red: run in a
/// copy of this binary with the id off, both must fail.
#[cfg(feature = "switch")]
#[test]
fn judged_writes_1_switched_off_bites_on_a_rows_absent_and_present() {
    if std::env::var_os(GUARD_OFF).is_some() {
        return;
    }
    let tests = [
        "absent_and_present_read_a_whole_rows_presence_at_the_log_end",
        "a_failed_absent_or_present_is_a_final_refusal",
    ];
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--test-threads", "1"])
        .args(tests)
        .env(GUARD_OFF, "1")
        .env_remove("RULE_OFF")
        .env_remove("RULE_HIT_FILE")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(!out.status.success() && text.contains(" 2 failed;"), "the copy with judged-writes.1 off:\n{text}");
}

#[test]
fn a_name_every_value_inherits_is_left_out_on_any_step() {
    left_out(&[
        set("x", &["toString"], Value::Int(2), 2),
        set("x", &["b", "valueOf"], Value::Int(2), 2),
        remove("x", &["constructor"], 2),
    ]);
}

/// A left-out ask stays left out whatever its path (DESIGN 2.5,
/// `shape-rule.2`'s frame, as corrected at SR2b's review): `bad-key` is
/// read after the left-out checks that read no name of the path, so an ask
/// left out by its count, its bit 6, its guard, an insert, an order step
/// or its depth is left out with a path that names `__proto__` too, on a
/// first send and on a resend, and changes nothing, not even the mark.
/// Before the fix, `bad-key` came first: such an ask was refused and
/// logged, and a marked one raised its stream's mark.
#[test]
fn a_left_out_ask_stays_left_out_whatever_its_path() {
    let paths: [&[&'static str]; 3] = [&["__proto__"], &["toString", "__proto__"], &["b", "__proto__"]];
    for path in paths {
        let mut asks = vec![
            set("x", path, Value::Int(2), 2).odd(Odd::Mark),
            set("x", path, Value::Int(2), 2).odd(Odd::Mark).copy(1),
            remove("x", path, 2).odd(Odd::Mark),
            set("x", path, Value::Int(2), 1).stream(DERIVER),
            set("x", path, Value::Int(2), 2).count(2),
            set("x", path, Value::Int(2), 2).count(0).copy(1),
            set("x", path, Value::Int(2), 2).odd(Odd::Insert),
            set("x", path, Value::Int(2), 2).odd(Odd::At),
            set("x", path, nested(DEPTH_MAX), 2),
        ];
        // The guard still left out, `lock`: `absent`, `present` and
        // `equals` are judged on a field too since A2, and `expired` since
        // A3's first part, so `bad-key` wins over them.
        asks.push(set("x", path, Value::Int(2), 2).odd(Odd::Guard(5)));
        left_out(&asks);
    }
}

/// Since step B11 the judge takes floats, arrays and bytes at any depth,
/// and the apply stores them as written.
#[test]
fn floats_arrays_and_bytes_are_taken_at_any_depth() {
    let arr = Value::Array(vec![Value::Int(1), Value::Float(wire::value::NAN)]);
    let bytes = Value::Bytes(vec![1, 2]);
    let minus_zero = Value::Float(1 << 63);
    let mut j = J::new();
    j.judge(&[
        set("x", &[], arr.clone(), 1),
        set("y", &[], obj(&[("a", obj(&[("b", arr.clone())]))]), 2),
        set("y", &["c"], obj(&[("d", minus_zero.clone())]), 3),
        set("y", &["b"], bytes.clone(), 4),
        set("z", &[], minus_zero.clone(), 5),
    ]);
    assert_eq!(j.now(), []);
    let sent = j.seal_and_apply(1, 9);
    assert_eq!(sent, (1..=5).map(|n| done(n, 0, n)).collect::<Vec<_>>());
    let mut held = Vec::new();
    j.g.rows(&j.c, &mut |k, _, b| held.push((k.to_vec(), b.to_vec())));
    let y = obj(&[("a", obj(&[("b", arr.clone())])), ("c", obj(&[("d", minus_zero.clone())])), ("b", bytes)]);
    assert_eq!(held, [(key("x"), enc(&arr)), (key("y"), enc(&y)), (key("z"), enc(&minus_zero))]);
}

/// A field write that steps below bytes by a name that is not an index or
/// `length` is refused `bad-shape` (since V5-50; it was left out before):
/// `wire`'s edits refuse it (`Inherited`) where `data` 5 spreads the bytes
/// into keys (the kernel's design, 3.6, 7.2).
/// Since the owner's answer V5-48 the judge refuses exactly what the log
/// end refuses (DESIGN 2.5): settled, it reads the applied value; with
/// records of the key judged and not yet applied, it reads them through
/// the bytes log, so a write beside bytes, or below bytes a later record
/// replaced, is taken.
#[test]
fn a_field_write_below_bytes_by_a_name_is_refused() {
    let bytes = || Value::Bytes(vec![1, 2]);
    let mut j = J::new();
    j.judge(&[set("x", &[], obj(&[("b", bytes())]), 1), set("y", &[], obj(&[]), 2)]);
    j.seal_and_apply(1, 9);
    // Settled: the applied value is read. Below the bytes by a name,
    // refused; beside them, over them, or by `length`, taken.
    let end = j.end();
    for (n, path) in [(3, &["b", "c"][..]), (3, &["b", "c", "d"][..])] {
        j.judge(&[set("x", path, Value::Int(1), n)]);
        assert_eq!(j.now(), [(n, 0, BAD_SHAPE, None, None, false)], "{path:?}");
        assert_eq!((j.records(), j.end()), (0, end.clone()), "{path:?} changed nothing");
    }
    j.judge(&[set("x", &["b", "length"], Value::Int(1), 3)]);
    j.judge(&[set("x", &["a"], Value::Int(1), 4)]);
    assert_eq!(j.now(), []);
    // Bytes judged into y and not yet applied: a write beside them is
    // taken, one below them by a name refused, and so is one below
    // bytes inside an array.
    j.judge(&[set("y", &["b"], bytes(), 5), set("y", &["c"], Value::Int(1), 6)]);
    assert_eq!(j.now(), []);
    j.judge(&[set("y", &["b", "c"], Value::Int(1), 7)]);
    rests(&j, (7, 0, BAD_SHAPE, None, None, false));
    j.judge(&[set("y", &["d"], Value::Array(vec![bytes()]), 7), set("y", &["d", "0", "e"], Value::Int(1), 8)]);
    rests(&j, (8, 0, BAD_SHAPE, None, None, false));
    assert_eq!(j.records(), 5);
    j.seal_and_apply(2, 9);
    // Applied, the bytes sit in y's applied value. A record judged past it
    // that puts an object in their place makes a write below it legal at
    // the log end: taken.
    j.judge(&[set("y", &["b"], obj(&[]), 8), set("y", &["b", "c"], Value::Int(1), 9)]);
    assert_eq!(j.now(), []);
    // A key only the overlay holds, whose record holds bytes: a write
    // beside them taken, one below them refused. One whose record holds
    // none: taken.
    j.judge(&[
        set("z", &[], obj(&[("b", bytes())]), 10),
        set("w", &[], obj(&[]), 11),
        set("z", &["a"], Value::Int(1), 12),
        set("w", &["a", "b"], Value::Int(1), 13),
        set("z", &["b", "c"], Value::Int(1), 14),
    ]);
    rests(&j, (14, 0, BAD_SHAPE, None, None, false));
    assert_eq!(j.records(), 6);
    j.seal_and_apply(3, 9);
    // A whole-row set with no bytes, applied, clears the applied value's
    // flag; a remove below bytes is no write, and is taken.
    j.judge(&[set("x", &[], obj(&[("b", obj(&[]))]), 14), remove("z", &["b", "c"], 15)]);
    j.seal_and_apply(4, 9);
    j.judge(&[set("x", &["b", "c"], Value::Int(1), 16)]);
    assert_eq!(j.now(), []);
    j.seal_and_apply(5, 9);
}

/// The owner's answer V5-50 (card 0012): a field write below bytes by a
/// name is refused `bad-shape` (5, `shape-rule.3`), a final refusal placed
/// by `client-sessions.7` as `conflict` and `absent-row` are (DESIGN 2.5):
/// a first send's leaves no record; a resend's is logged and answered once
/// its record commits, so a late earlier copy, judged after the row has
/// changed, gets the kept refusal and is not taken. Until V5-50 the judge
/// answered its internal code, 255, on every copy and logged none, so that
/// late copy was taken: two copies of one ask, two answers.
#[test]
fn a_write_below_bytes_is_refused_bad_shape_and_logged_on_a_resend() {
    let mut j = J::new();
    j.judge(&[set("x", &[], obj(&[("b", Value::Bytes(vec![1, 2]))]), 1)]);
    j.seal_and_apply(1, 9);
    let below = set("x", &["b", "c"], Value::Int(1), 2);
    // A first send: refused at once, with no record, the mark left.
    j.judge(core::slice::from_ref(&below));
    assert_eq!(j.now(), [(2, 0, BAD_SHAPE, None, None, false)], "a first send's refusal goes at once");
    assert_eq!((j.records(), j.mark()), (0, Some(1)), "a first send's refusal logs nothing");
    // A resend: a record with no change, the mark raised, its answer
    // waiting on that record.
    j.judge(&[below.clone().copy(1)]);
    assert_eq!(j.now(), [], "a resend's refusal waits on its record");
    assert_eq!((j.records(), j.mark()), (1, Some(2)), "a resend's refusal is logged");
    assert_eq!(j.waiting(), [(2, 1, BAD_SHAPE, None, None, false)]);
    // Another writer puts an object over the bytes, so a write below
    // them is legal at the log end now.
    j.judge(&[set("x", &["b"], obj(&[]), 1).stream(20)]);
    assert_eq!(j.records(), 2);
    // The late earlier copy is a repeat: it gets the kept refusal.
    j.judge(&[below.copy(0)]);
    assert_eq!(j.records(), 2, "the late copy is not taken");
    let sent = j.seal_and_apply(2, 9);
    assert_eq!(
        sent,
        [(2, 1, BAD_SHAPE, None, None, false), done(1, 0, 3), (2, 0, BAD_SHAPE, None, None, false)],
        "both copies refused bad-shape, once the refusal's record commits"
    );
    let mut held = Vec::new();
    j.g.rows(&j.c, &mut |k, _, b| held.push((k.to_vec(), b.to_vec())));
    assert_eq!(held, [(key("x"), enc(&obj(&[("b", obj(&[]))])))], "nothing below b was written");
}

/// The shape check comes before the version guard (`writer-judging.7`;
/// DESIGN 2.5, steps 6 and 7): a field write below bytes by a name with a
/// stale guard is refused `bad-shape`, with no current version, not
/// `conflict`. Moving `shape-rule.3`'s check after the guard passed every
/// other test (B11c's review, plant P9).
#[test]
fn a_write_below_bytes_with_a_stale_guard_is_refused_bad_shape_not_conflict() {
    let mut j = J::new();
    j.judge(&[set("x", &[], obj(&[("b", Value::Bytes(vec![1, 2]))]), 1)]);
    j.seal_and_apply(1, 9);
    // The row stands at (0, 1); the guards name (0, 5) and (0, 0), and
    // then (0, 1), which holds. Each ask is a first send in a stream of
    // its own.
    for (s, g) in [(10, 5), (11, 0), (12, 1)] {
        j.judge(&[set("x", &["b", "c"], Value::Int(1), 1).stream(s).guard(g)]);
        assert_eq!(j.now(), [(1, 0, BAD_SHAPE, None, None, false)], "guard (0, {g})");
    }
    assert_eq!(j.records(), 0, "a first send's refusal logs nothing");
}

/// The owner's answer V5-48: a legal field write beside bytes judged and
/// not yet applied goes through, where step B11's judge left it out, and
/// so does one below where bytes were, once a record judged past them
/// replaced them (DESIGN 2.5, 7.3 item 14).
#[test]
fn a_write_beside_bytes_not_yet_applied_is_taken() {
    let mut j = J::new();
    j.judge(&[set("x", &[], obj(&[("a", Value::Int(1))]), 1)]);
    j.seal_and_apply(1, 9);
    j.judge(&[set("x", &["b"], Value::Bytes(vec![1]), 2), set("x", &["c"], Value::Int(1), 3)]);
    assert_eq!((j.now(), j.records()), (vec![], 2), "a write beside bytes not yet applied is taken");
    j.seal_and_apply(2, 9);
    j.judge(&[set("x", &["b"], obj(&[]), 4), set("x", &["b", "c"], Value::Int(1), 5)]);
    assert_eq!((j.now(), j.records()), (vec![], 2), "a write below bytes a later record replaced is taken");
}

/// A copy that gains a term folds the tail's records into its log end, and
/// logs those of a key with bytes as the judge's own would, so it refuses
/// exactly what the log end refuses (DESIGN 2.5, 2.6).
#[test]
fn a_gain_folds_bytes_judged_in_the_tail() {
    let mut j = J::new();
    j.judge(&[set("x", &[], obj(&[]), 1), set("y", &[], obj(&[]), 2)]);
    j.seal_and_apply(1, 9);
    j.judge(&[set("x", &["b"], Value::Bytes(vec![1]), 3), set("y", &["b"], obj(&[]), 4)]);
    j.seal(2, 9);
    let data = j.entries.last().unwrap().1.clone();
    let tail = [Entry { index: 2, term: 1, data: &data }];
    j.g.step(&mut j.c, Input::Lost, &mut j.fx);
    j.g.step(&mut j.c, Input::Gained { term: 3, tail: &tail }, &mut j.fx);
    j.judge(&[
        set("x", &["c"], Value::Int(1), 5),
        set("y", &["c"], Value::Int(1), 6),
        set("x", &["b", "c"], Value::Int(1), 7),
        set("y", &["b", "c"], Value::Int(1), 7),
    ]);
    rests(&j, (7, 0, BAD_SHAPE, None, None, false));
    assert_eq!(j.records(), 3);
}

/// Seals the open batch with no place in the log yet, and drops it, with
/// `tail` the entries past the applied state (DESIGN 2.7).
fn seal_and_drop(j: &mut J, tail: &[Entry<'_>]) {
    j.g.step(&mut j.c, Input::Seal { clock: 9 }, &mut j.fx);
    let _ = core::mem::take(&mut j.fx.batch);
    j.g.step(&mut j.c, Input::Dropped { target: None, tail }, &mut j.fx);
}

/// A drop lets the dropped batch's records leave the bytes log, and its
/// fold of the tail logs the rest again (DESIGN 2.5, 2.7; found at B11b's
/// review): a record of the dropped batch that stayed would make the judge
/// read bytes the log end no longer holds, and leave out a legal write.
#[test]
fn a_drop_lets_the_dropped_batchs_bytes_go() {
    let mut j = J::new();
    j.judge(&[set("x", &[], obj(&[]), 1)]);
    j.seal_and_apply(1, 9);
    j.judge(&[set("x", &["b"], Value::Bytes(vec![1]), 2)]);
    assert_eq!(j.records(), 1);
    seal_and_drop(&mut j, &[]);
    // x is `{}` at the log end. A logged record of x makes the judge read
    // the log; a write below where the dropped bytes were is taken.
    j.judge(&[set("x", &["d"], Value::Bytes(vec![2]), 1).stream(20)]);
    j.judge(&[set("x", &["b", "c"], Value::Int(1), 1).stream(21)]);
    assert_eq!((j.now(), j.records()), (vec![], 2), "x has no b at the log end: a write below it is taken");
    // A key only the dropped batch held leaves the overlay, and its id
    // may name another key next: that key must not read the dropped
    // bytes as its own.
    j.judge(&[set("q", &[], obj(&[("b", Value::Bytes(vec![1]))]), 1).stream(30)]);
    seal_and_drop(&mut j, &[]);
    j.judge(&[set("r", &[], obj(&[]), 1).stream(31), set("r", &["d"], Value::Bytes(vec![1]), 1).stream(32)]);
    j.judge(&[set("r", &["b", "c"], Value::Int(1), 1).stream(33)]);
    assert_eq!((j.now(), j.records()), (vec![], 3), "r has no b at the log end: taken");
}

/// A drop with a tail: the batch still in the log is folded and logged
/// again, the dropped one is gone (DESIGN 2.5, 2.7).
#[test]
fn a_drop_with_a_tail_logs_the_tails_bytes_again() {
    let mut j = J::new();
    j.judge(&[set("x", &[], obj(&[]), 1)]);
    j.seal_and_apply(1, 9);
    j.judge(&[set("x", &["b"], Value::Bytes(vec![1]), 2)]);
    j.seal(2, 9);
    j.judge(&[set("x", &["b"], obj(&[]), 3), set("x", &["e"], Value::Bytes(vec![1]), 4)]);
    let data = j.entries.last().unwrap().1.clone();
    seal_and_drop(&mut j, &[Entry { index: 2, term: 1, data: &data }]);
    // At the log end x is `{b: bytes}`: entry 2 stays, the batch that put
    // `{}` over the bytes and the bytes at e is gone.
    j.judge(&[
        set("x", &["c"], Value::Int(1), 1).stream(20),
        set("x", &["e", "f"], Value::Int(1), 1).stream(21),
        set("x", &["b", "c"], Value::Int(1), 1).stream(22),
    ]);
    rests(&j, (1, 0, BAD_SHAPE, None, None, false));
    assert_eq!(j.records(), 2, "beside them, and below e, which the drop took away, taken");
}

/// A loss empties the bytes log, and a gain with no tail starts with it
/// empty (DESIGN 2.5): a record of the lost term that stayed would make
/// the new term's judge read bytes no log end holds.
#[test]
fn a_loss_then_a_gain_with_no_tail_forgets_the_lost_bytes() {
    let mut j = J::new();
    j.judge(&[set("x", &[], obj(&[]), 1)]);
    j.seal_and_apply(1, 9);
    j.judge(&[set("x", &["b"], Value::Bytes(vec![1]), 2)]);
    seal_with_no_place(&mut j);
    j.g.step(&mut j.c, Input::Lost, &mut j.fx);
    j.g.step(&mut j.c, Input::Gained { term: 3, tail: &[] }, &mut j.fx);
    j.judge(&[set("x", &["d"], Value::Bytes(vec![2]), 1).stream(20)]);
    j.judge(&[set("x", &["b", "c"], Value::Int(1), 1).stream(21)]);
    assert_eq!((j.now(), j.records()), (vec![], 2), "x has no b at the log end: taken");
}

/// Seals the open batch and leaves it with no place in the log, as a
/// leader that loses its term before the append.
fn seal_with_no_place(j: &mut J) {
    j.g.step(&mut j.c, Input::Seal { clock: 9 }, &mut j.fx);
    let _ = core::mem::take(&mut j.fx.batch);
}

#[test]
fn a_write_that_would_nest_past_60_is_left_out() {
    // A whole row 60 deep is taken; a field write adds an object for each
    // step of its path.
    left_out(&[set("x", &["b"], nested(DEPTH_MAX), 2), set("x", &["b", "c"], nested(DEPTH_MAX - 1), 2)]);
    let mut j = J::new();
    j.judge(&[set("x", &[], nested(DEPTH_MAX), 1), set("x", &["b"], nested(DEPTH_MAX - 1), 2)]);
    assert_eq!(j.waiting(), [done(1, 0, 1), done(2, 0, 2)], "60 deep, both taken");
}

#[test]
fn a_new_key_lives_in_the_overlay_until_its_first_record_applies() {
    let mut j = J::new();
    j.judge(&[
        set("x", &[], obj(&[]), 1),
        set("x", &["a"], Value::Int(1), 2),
        set("y", &[], Value::Int(5), 3),
        remove("y", &[], 4),
        remove("y", &[], 5),
    ]);
    assert_eq!(j.row("x"), Some((2, true, true)), "the field write found the overlay's facts");
    assert_eq!(j.row("y"), Some((4, false, true)), "the remove of nothing read the overlay's presence");
    assert_eq!(j.waiting()[4], done(5, 0, 4));
    let mut rows = 0;
    j.g.rows(&j.c, &mut |_, _, _| rows += 1);
    assert_eq!(rows, 0, "nothing is applied");
    // Applied, each key moves to a place of its own at its first whole-row
    // set, and the overlay is left empty.
    assert_eq!(j.seal_and_apply(1, 9).len(), 5, "the commit sends the five answers");
    let mut held = Vec::new();
    j.g.rows(&j.c, &mut |k, v, b| held.push((k.to_vec(), v.seq(), b.to_vec())));
    assert_eq!(held, [(key("x"), 2, enc(&obj(&[("a", Value::Int(1))])))]);
    assert_eq!(j.row("x"), Some((2, true, false)));
    assert_eq!(j.row("y"), Some((4, false, false)), "a place, though removed");
    assert!(j.end().iter().all(|e| !e.contains("overlay: true")), "the overlay is empty: {:?}", j.end());
    // Each key is found at its place: a write guarded by its version is
    // taken.
    j.judge(&[set("x", &["a"], Value::Int(2), 6).guard(2)]);
    assert_eq!(j.waiting(), [done(6, 0, 6)]);
    assert_eq!(j.row("x"), Some((6, true, false)));
}

/// A copy that has judged past what it applied keeps its log end through
/// the apply: a key leaving the overlay takes the overlay's facts, and a
/// place keeps a log end past its record (DESIGN 2.6). Each guard below
/// names the true log end and is taken. Each entry is the kernel's own
/// batch, applied from its tail rows; the field write of `x` is judged
/// before `x`'s first whole set is applied, so its tail row names the
/// overlay entry `x` leaves, and folds into the place `x` left it for.
#[test]
fn a_partial_apply_keeps_the_log_end_the_judge_moved_past() {
    let mut j = J::new();
    j.judge(&[set("x", &[], obj(&[]), 1)]);
    j.seal(1, 0);
    j.judge(&[set("x", &["a"], Value::Int(1), 2)]);
    j.seal(2, 0);
    assert_eq!(j.row("x"), Some((2, true, true)));
    // The first entry alone: x moves to its place with its log end at 2.
    assert_eq!(j.commit(1), [done(1, 0, 1)]);
    j.apply(1);
    assert_eq!(j.row("x"), Some((2, true, false)), "the place took the overlay's log end");
    j.judge(&[set("x", &["a"], Value::Int(2), 3).guard(2)]);
    assert_eq!(j.waiting(), [done(2, 0, 2), done(3, 0, 3)], "a guard of the log end's version is taken");
    j.seal(3, 0);
    // The second entry alone: the field write lands in x's place, which
    // keeps the third's log end.
    assert_eq!(j.commit(2), [done(2, 0, 2)]);
    j.apply(2);
    assert_eq!(j.row("x"), Some((3, true, false)), "a place keeps a log end past its record");
    let mut held = Vec::new();
    j.g.rows(&j.c, &mut |k, v, b| held.push((k.to_vec(), v.seq(), b.to_vec())));
    assert_eq!(held, [(key("x"), 2, enc(&obj(&[("a", Value::Int(1))])))], "the field write is applied");
    j.judge(&[remove("x", &[], 4).guard(3)]);
    j.seal(4, 0);
    // The third entry alone: x stays gone at the log end, so a field write
    // is refused there, though x is there as applied. Its first send rests
    // on the newest batch, not yet committed (DESIGN 2.5).
    assert_eq!(j.commit(3), [done(3, 0, 3)]);
    j.apply(3);
    assert_eq!(j.row("x"), Some((4, false, false)), "the presence is kept too");
    j.judge(&[set("x", &["a"], Value::Int(3), 5)]);
    assert_eq!(j.now(), []);
    assert_eq!(j.waiting(), [done(4, 0, 4), (5, 0, ABSENT_ROW, None, None, false)]);
    // The last entry: the refusal goes with its commit, and the log end and
    // the applied state meet.
    assert_eq!(j.commit(4), [done(4, 0, 4), (5, 0, ABSENT_ROW, None, None, false)]);
    j.apply(4);
    assert_eq!(j.row("x"), Some((4, false, false)));
    let mut rows = 0;
    j.g.rows(&j.c, &mut |_, _, _| rows += 1);
    assert_eq!(rows, 0, "x was removed as applied too");
}

#[test]
fn an_applied_entry_notes_its_numbers_sequences_and_time() {
    let mut j = J::new();
    j.judge(&[set("x", &[], Value::Int(1), 1), set("x", &[], Value::Int(2), 2).guard(9).copy(1), remove("y", &[], 3)]);
    let slot = u32::from(slot_of(b"p", 1));
    j.seal_and_apply(1, 7);
    let mut table = Vec::new();
    j.g.table(&mut |t| table.push(t));
    let kept = |number, code, version: Option<u64>, current: Option<u64>| TableItem::Kept {
        slot,
        stream: 1,
        number,
        code,
        version: version.map(v),
        current: current.map(v),
        index: 1,
    };
    let mut want = vec![TableItem::Seq { slot: 0, seq: 0 }, TableItem::Seq { slot: 1, seq: 0 }];
    want[usize::try_from(slot).unwrap()] = TableItem::Seq { slot, seq: 3 };
    want.extend([
        TableItem::Mark { slot, stream: 1, mark: 3 },
        kept(1, 0, Some(1), None),
        kept(2, CONFLICT, None, Some(1)),
        kept(3, 0, Some(0), None),
        TableItem::Time(7),
    ]);
    assert_eq!(table, want);
}

#[test]
fn asks_in_one_step_are_judged_as_if_one_at_a_time() {
    let asks = [
        set("a", &[], obj(&[]), 1),
        set("b", &[], Value::Int(2), 2),
        // The same new key twice in one step: the warming's hole for it is
        // stale by the time this ask is judged.
        set("a", &["f"], Value::Int(3), 3),
        set("b", &[], Value::Int(2), 2).copy(1),
        set("c", &[], Value::Int(9), 9).before(8),
        set("b", &[], Value::Int(4), 4).guard(1),
        remove("d", &[], 4),
    ];
    let mut all = J::new();
    all.judge(&asks);
    let mut one = J::new();
    let mut now = Vec::new();
    for a in &asks {
        one.judge(core::slice::from_ref(a));
        now.extend(one.now());
    }
    assert_eq!(all.now(), now);
    assert_eq!(all.now(), [(9, 0, GAP, None, None, false)]);
    assert_eq!(all.waiting(), one.waiting());
    assert_eq!(all.g.open(), one.g.open());
    assert_eq!(all.end(), one.end());
    assert_eq!(all.records(), 4);
}

/// DESIGN 2.2, "The key index's hash, keyed": a group's key index hashes
/// by the key its options hand in. 64 keys picked to share one table under the
/// tests' key fill that table in a group made with it, and spread over the
/// tables of a group made with another key (64 keys over 64 tables are 1
/// a table on average; 10 or more in any one comes about once in 140,000
/// such draws); both groups answer every ask alike.
#[test]
fn a_groups_key_index_hashes_by_the_key_its_options_hand_in() {
    let picked: Vec<&'static str> = (0..)
        .map(|i| &*String::leak(format!("k{i}")))
        .filter(|r| kernel::index::hash(&kernel::index::Key::FIXED, &key(r)) >> 26 == 0)
        .take(64)
        .collect();
    let asks: Vec<A> = picked.iter().zip(1..).map(|(r, n)| set(r, &[], Value::Int(1), n)).collect();
    let mut j = J::with(&GroupOpts { key: kernel::index::Key::FIXED, ..OPTS });
    j.judge(&asks);
    assert_eq!(j.g.key_index().table(0).0, 64, "the tests' key: one table holds them all");
    let mut k = J::with(&GroupOpts { key: kernel::index::Key::new([0x3c; 16]), ..OPTS });
    k.judge(&asks);
    let most = (0..kernel::index::TABLES).map(|t| k.g.key_index().table(t).0).max().unwrap();
    assert!(most < 10, "another key leaves {most} of the picked keys in one table");
    assert_eq!(k.waiting(), j.waiting(), "the same answers");
}

/// DESIGN 2.2, "The stream table's start, keyed": a group's stream table
/// starts its probes by the key its options hand in. 64 streams picked to
/// share a start under the tests' key make probes of 1 to 64 slots, 2,080
/// in all, in a group made with it, and few in a group made with another
/// key; both groups answer every ask alike. The slots read are counted
/// with the tally, inside the table's find (CP3).
#[cfg(feature = "tally")]
#[test]
fn a_groups_stream_table_starts_by_the_key_its_options_hand_in() {
    let picked: Vec<u64> = (1u64..)
        .filter(|&s| kernel::index::stream_hash(&kernel::index::Key::FIXED, s, 0) & 127 == 0)
        .take(64)
        .collect();
    let asks: Vec<A> = picked.iter().map(|&stream| A { stream, ..set("x", &[], Value::Int(1), 1) }).collect();
    let one = GroupOpts { slots: 1, held: (0, 1), ..OPTS };
    let mut j = J::with(&GroupOpts { key: kernel::index::Key::FIXED, ..one });
    j.judge(&asks);
    assert_eq!(j.g.tally().stream_slots, 64 * 65 / 2, "the tests' key: each new stream walks every one before it");
    let mut k = J::with(&GroupOpts { key: kernel::index::Key::new([0x3c; 16]), ..one });
    k.judge(&asks);
    let read = k.g.tally().stream_slots;
    assert!(read < 2 * 64, "another key: {read} slots read for 64 new streams");
    assert_eq!(k.waiting(), j.waiting(), "the same answers");
}

#[test]
fn a_hot_key_grows_no_table() {
    // One key judged, then steps of 8, 272 and 4,096 asks of it alone. The
    // room a step takes in the key index counts each key of the step once,
    // so the key's table keeps the 8 slots it started with: 1 key, and
    // room for 1 more, at most half full. Counting each ask, it grew to
    // 32, 1,024 and 16,384 slots, and a table never shrinks.
    let mut j = J::new();
    j.judge(&[set("hot", &[], Value::Int(0), 1)]);
    let t = kernel::index::hash(&OPTS.key, &key("hot")) >> (32 - kernel::index::TABLE_BITS);
    assert_eq!(j.g.key_index().table(t), (1, 8));
    let mut n = 1;
    for size in [8, 272, 4096] {
        let asks: Vec<A> = (0..size)
            .map(|_| {
                n += 1;
                set("hot", &[], Value::Int(1), n)
            })
            .collect();
        j.judge(&asks);
        assert_eq!(j.waiting().len(), usize::try_from(n).unwrap(), "every ask taken");
        assert_eq!(j.g.key_index().table(t), (1, 8), "after a step of {size} asks of one key");
    }
}

#[cfg(feature = "tally")]
mod counted {
    use super::*;
    use wire::batch::{begin, seal, Head};
    use wire::record::Body;

    /// CP2: each record's bytes are written into the batch once, and the
    /// change is copied from the ask once. The test holds the tally to
    /// what it reads itself, never to the lengths the judge adds as it
    /// writes: the asks' changes read from the asks' own bytes, and the
    /// open batch sealed by hand and read strictly, which must hold just
    /// the records the judge counts, each take's change the ask's byte for
    /// byte, and no byte over.
    #[test]
    fn cp2_each_record_written_once_its_change_copied_once() {
        let mut j = J::new();
        let asks = [
            set("x", &[], obj(&[("a", Value::Int(1))]), 1),
            set("x", &["a"], Value::Int(2), 2),
            remove("y", &[], 3),
            set("x", &[], Value::Int(3), 4).guard(1).copy(1),
        ];
        j.judge(&asks);
        let t = j.g.tally();
        let (records, count) = j.g.open();
        assert_eq!((t.records, count), (4, 4), "two takes, a remove of nothing and a resend's refusal");
        // Each ask's change, as its own bytes hold it: the write less its
        // kind byte and its guard.
        let changes: Vec<Vec<u8>> = asks
            .iter()
            .map(|a| {
                let w = a.write();
                let mut keys = Keys::new();
                Reader::new(&w).ask_write(&mut keys).unwrap().change.bytes().to_vec()
            })
            .collect();
        // The batch, sealed by hand, reads strictly: its count of records,
        // its checksum, and no byte past its last record.
        let mut data = Vec::new();
        begin(&mut data);
        data.extend_from_slice(records);
        seal(&mut data, &Head { resource: RES, group: 1, term: 1, base: 1, time: 0 }, count).unwrap();
        let mut keys = Keys::new();
        let batch = wire::batch::read(&data, &mut keys).expect("the open batch holds its records and no byte more");
        assert_eq!(batch.count(), 4);
        // Read one record at a time: the takes hold the asks' changes.
        let mut r = Reader::new(records);
        let (mut lengths, mut taken) = (0, Vec::new());
        for _ in 0..count {
            let rec = r.record(&mut keys).expect("each record reads strictly");
            lengths += rec.bytes.len();
            if let Body::Change { change, .. } = rec.body {
                taken.push(change.bytes().to_vec());
            }
        }
        assert!(r.is_done(), "no byte past the fourth record");
        assert_eq!(taken, changes[..2], "each take holds its ask's change, byte for byte");
        assert_eq!(t.batch_bytes, u64::try_from(lengths).unwrap(), "the batch holds each record once");
        let copied = changes[0].len() + changes[1].len();
        assert_eq!(t.change_bytes, u64::try_from(copied).unwrap(), "each take's change copied once");
    }

    /// CP3: a judged record makes one find of the key index, the
    /// warming's, and one of the stream table, each counted inside the
    /// find. A key the warming found no entry for goes on from its hole
    /// when it is judged, with no find from its start again: a new key
    /// judged again in the same step, two new keys in one table, a burst
    /// of new keys that would grow their tables, and two keys sharing one
    /// 32-bit hash. Going on reads on from where the warming stopped, so
    /// the slots the finds read are counted too: a probe walked again from
    /// its start makes no find more, but reads more slots.
    #[test]
    fn cp3_one_index_probe_and_one_stream_probe_an_ask() {
        let rows = ["arow", "brow", "crow", "drow", "erow"];
        let table = |row: &str| kernel::index::hash(&OPTS.key, &key(row)) >> 26;
        let mut tables: Vec<u32> = rows.iter().map(|r| table(r)).collect();
        tables.sort_unstable();
        tables.dedup();
        assert_eq!(tables.len(), 5, "five keys in five tables of the index");
        let mut j = J::new();
        let asks: Vec<A> =
            (1..=40).map(|n| set(rows[usize::try_from(n % 5).unwrap()], &[], Value::Int(1), n)).collect();
        // Five new keys, then each again in the same step, after its own
        // put filled its hole.
        j.judge(&asks[..10]);
        let t = j.g.tally();
        assert_eq!((t.index_finds, t.stream_finds), (10, 10));
        // Each table is empty, so the warming reads one slot for each ask,
        // the hole at its start, and each ask going on reads that slot
        // again: empty for the first five, its own key's for the others.
        assert_eq!(t.index_slots, 20);
        // Keys the overlay holds: the first slot read holds the key.
        j.judge(&asks[10..]);
        let t = j.g.tally();
        assert_eq!((t.index_finds, t.stream_finds, t.records), (40, 40, 40));
        assert_eq!(t.index_slots, 50);
        // Two new keys in one table, the second found by a search.
        let bb = (0..).map(|i| &*String::leak(format!("b{i}"))).find(|r| table(r) == table("ab")).unwrap();
        let mut j = J::new();
        j.judge(&[set("ab", &[], Value::Int(1), 1), set(bb, &[], Value::Int(1), 2)]);
        assert_eq!(j.g.tally().index_finds, 2);
        // A burst of 256 new keys crowding 8 tables, each of 8 slots, found
        // by a search, then the first 16 again: in one step.
        let names: Vec<&'static str> =
            (0..).map(|i| &*String::leak(format!("u{i}"))).filter(|r| table(r) < 8).take(256).collect();
        let mut burst: Vec<A> = names.iter().zip(1..).map(|(r, n)| set(r, &[], Value::Int(1), n)).collect();
        burst.extend(names[..16].iter().zip(257..).map(|(r, n)| set(r, &[], Value::Int(2), n)));
        let mut j = J::new();
        j.judge(&burst);
        let t = j.g.tally();
        assert_eq!((t.index_finds, t.stream_finds, t.records), (272, 272, 272));
        assert_eq!(j.waiting().len(), 272, "every ask taken");
        // Two keys of one 32-bit hash under the tests' key (found by a
        // search of `c{i}`): the second goes on past the first's entry.
        let h = kernel::index::hash(&OPTS.key, &key("c103255"));
        assert_eq!(h, kernel::index::hash(&OPTS.key, &key("c121607")));
        let mut j = J::new();
        j.judge(&[set("c103255", &[], obj(&[]), 1)]);
        assert_eq!(j.g.tally().index_slots, 2, "the hole at the hash's start, read again going on");
        j.judge(&[set("c121607", &[], Value::Int(2), 2), set("c103255", &["a"], Value::Int(3), 3).guard(9)]);
        assert_eq!(j.g.tally().index_finds, 3);
        // The step reads the first key's slot once for each ask; the new key
        // goes on past it to the next slot, empty, and puts its key there.
        // A walk from the hash's start would read the first key's slot again.
        assert_eq!(j.g.tally().index_slots, 5, "no slot read twice but a hole");
        assert_eq!(j.waiting()[1], done(2, 0, 2), "the second key is new");
        assert_eq!(j.waiting()[2], (3, 0, CONFLICT, None, Some(1), false), "the first key is found");
        // The burst's 256 keys hold one entry each.
        let mut j = J::new();
        j.judge(&burst);
        assert_eq!(j.g.key_index().len(), 256, "no key put twice");
    }

    /// CP3 and the step's room: two new keys of one whole hash in one step
    /// are two keys, so the warming makes room for both. Counted by hash
    /// alone, their table would grow at the second's put, during the step,
    /// and an ask after it would find its key again from the start.
    #[test]
    fn cp3_two_new_keys_of_one_hash_take_room_for_two() {
        let h = kernel::index::hash(&OPTS.key, &key("c103255"));
        assert_eq!(h, kernel::index::hash(&OPTS.key, &key("c121607")));
        let t = h >> 26;
        // Three keys of the same table with other hashes, found by a search.
        let others: Vec<&'static str> = (0..)
            .map(|i| &*String::leak(format!("f{i}")))
            .filter(|r| {
                kernel::index::hash(&OPTS.key, &key(r)) >> 26 == t && kernel::index::hash(&OPTS.key, &key(r)) != h
            })
            .take(3)
            .collect();
        let mut j = J::new();
        let first: Vec<A> = others.iter().zip(1..).map(|(r, n)| set(r, &[], Value::Int(1), n)).collect();
        j.judge(&first);
        assert_eq!(j.g.key_index().table(t), (3, 8), "room for one key more at most half full");
        let finds = j.g.tally().index_finds;
        j.judge(&[
            set("c103255", &[], Value::Int(1), 4),
            set("c121607", &[], Value::Int(2), 5),
            set("c103255", &[], Value::Int(3), 6),
        ]);
        assert_eq!(j.g.tally().index_finds - finds, 3, "one find an ask");
        assert_eq!(j.g.key_index().table(t), (5, 16), "two keys put, in a table grown before the step");
        assert_eq!(j.waiting().len(), 6, "every ask taken");
    }

    /// The walk's memory is bounded (DESIGN 2.5, as the bytes log's was
    /// since B11b's review, the bytes log gone at SR2b): while one record
    /// of a key with bytes always waits unapplied, the walk's index is
    /// made again at each apply in the room it had, and its kept folds'
    /// buffers are used again. So its room stays flat over a long run.
    #[test]
    fn the_walks_room_stays_flat_while_a_record_always_waits() {
        let mut j = J::new();
        j.judge(&[set("x", &[], obj(&[]), 1)]);
        j.seal_and_apply(1, 9);
        let mut index = 1;
        let mut rooms = Vec::new();
        for i in 0..4000_u64 {
            j.judge(&[set("x", &["b"], Value::Bytes(vec![7; 1000]), 1).stream(100 + i)]);
            assert_eq!(j.records(), 1, "taken");
            index += 1;
            j.seal(index, 9);
            j.commit(index);
            // The entry before goes; this one waits.
            if index > 2 {
                j.apply(index - 1);
            }
            if i % 1000 == 999 {
                rooms.push(j.g.room().ends);
            }
        }
        // The fold buffers, as many as the walk's table of 64 holds keys
        // before it grows (32), and the second one, each of the one room
        // they share, 1,024 bytes for a row of about 1,000 (DESIGN 2.5),
        // and the index: the same at each reading.
        assert!(rooms.iter().all(|&r| r == rooms[0]), "the walk's room moves: {rooms:?}");
        assert!(rooms[0] < 33 * 1024 + 4_096, "the walk's room passes its buffers and index: {rooms:?}");
    }

    /// The bound on a check's cost on a key with bytes (DESIGN 2.5, "the
    /// bound"; found at B11b's review, held by the walk since SR2b): the
    /// walk keeps each read key's folded value, so n field writes to one
    /// key with bytes, judged before an apply, fold each record once, not
    /// each record again at every check (about n x n / 2 folds, each a
    /// copy of the row), and each tail row is indexed once. After an apply
    /// the kept values go, and a key is folded in full once more.
    #[test]
    fn a_check_on_a_key_with_bytes_folds_each_record_once() {
        let n = 400_u64;
        let mut j = J::new();
        let big = || Value::Bytes(vec![7; 1024]);
        j.judge(&[set("x", &[], obj(&[("b", big())]), 1), set("y", &[], obj(&[("b", big())]), 2)]);
        j.seal_and_apply(1, 9);
        let t = j.g.tally();
        for i in 0..n {
            let row = if i % 2 == 0 { "x" } else { "y" };
            j.judge(&[set(row, &["c"], Value::Int(i32::try_from(i).unwrap()), 1).stream(100 + i)]);
        }
        assert_eq!(u64::from(j.records()), n, "every write beside the bytes taken");
        let (walked, folded) = (j.g.tally().ends_indexed - t.ends_indexed, j.g.tally().ends_folded - t.ends_folded);
        assert!(folded < n, "{folded} folds for {n} writes: a record folded more than once");
        assert!(walked < 2 * n, "{walked} tail rows indexed for {n} writes");
        // Sealed and applied in part: what stays is folded in full once,
        // then once a record again.
        j.seal(2, 9);
        j.commit(2);
        j.apply(2);
        for i in 0..n {
            j.judge(&[set("x", &["d"], Value::Int(1), 1).stream(1000 + i)]);
        }
        let folded = j.g.tally().ends_folded - t.ends_folded;
        assert!(folded < 3 * n, "{folded} folds in all: the kept value is folded once a record");
        j.judge(&[set("x", &["b", "c"], Value::Int(1), 1).stream(5000)]);
        rests(&j, (1, 0, BAD_SHAPE, None, None, false));
    }

    /// The walk's work under apply lag (DESIGN 2.5, "The walk's work under
    /// apply lag"; SR2b's review): with the apply `lag` batches of 100
    /// field writes behind the judge, each write walking its key past its
    /// applied version, the index puts each tail row in once and lets it
    /// go once, its cursor passes each batch once, and each record is
    /// folded once, whatever the lag. Counted, not timed. Made again at
    /// each apply, as SR2b built it, the index and the folds cost a row
    /// about half the lag in batches.
    #[test]
    fn the_walk_costs_each_tail_row_the_same_whatever_the_apply_lag() {
        const KEYS: u64 = 100;
        let rows: Vec<&'static str> = (0..KEYS).map(|k| &*String::leak(format!("k{k}"))).collect();
        for lag in [10_u64, 50, 100] {
            let mut j = J::new();
            let whole: Vec<A> =
                rows.iter().zip(1..).map(|(r, n)| set(r, &[], obj(&[("a", Value::Int(0))]), 1).stream(n)).collect();
            j.judge(&whole);
            j.seal_and_apply(1, 1);
            let t = j.g.tally();
            let (mut index, mut stream) = (1_u64, 1_000_u64);
            let (mut pushed, mut popped, mut sealed) = (0_u64, 0_u64, 0_u64);
            let mut waiting = alloc::collections::VecDeque::new();
            for round in 0..3 * lag {
                let asks: Vec<A> = rows
                    .iter()
                    .map(|r| {
                        stream += 1;
                        set(r, &["a"], Value::Int(i32::try_from(round).unwrap()), 1).stream(stream)
                    })
                    .collect();
                j.judge(&asks);
                assert_eq!(u64::from(j.records()), KEYS, "lag {lag}, round {round}: every write taken");
                pushed += KEYS;
                index += 1;
                j.seal(index, round + 2);
                sealed += 1;
                waiting.push_back(index);
                if waiting.len() > usize::try_from(lag).unwrap() {
                    let oldest = waiting.pop_front().unwrap();
                    j.commit(oldest);
                    j.apply(oldest);
                    popped += KEYS;
                }
            }
            let u = j.g.tally();
            let (indexed, dropped, folded) =
                (u.ends_indexed - t.ends_indexed, u.ends_dropped - t.ends_dropped, u.ends_folded - t.ends_folded);
            let said = format!(
                "lag {lag}: {pushed} rows, {sealed} batches, {popped} let go; indexed {indexed}, dropped {dropped}, \
                 folded {folded}"
            );
            assert!(indexed <= pushed + sealed, "{said}: an index step more than once a row or a batch");
            assert!(dropped <= popped, "{said}: a drop more than once a row let go");
            assert!(folded <= pushed, "{said}: a fold more than once a row");
            // In all, 3.05 a row at most: one index step, one drop and one
            // fold a row, and one cursor step a batch of 100.
            assert!((indexed + dropped + folded) * 100 <= pushed * 305, "{said}: more than 3.05 a row");
        }
    }
}

/// The code the log end refuses a field write (or, with `rm`, a field
/// remove) at `path` with, of the four the judge reads from the path and
/// the value there (DESIGN 2.5), by `wire`'s own reads: `bad-key` for
/// `__proto__`, left out for another inherited name, `bad-shape` below
/// bytes by a name (`shape-rule.3`), then `shape-rule.2`'s kinds. `None`
/// when none of them refuses it, or the row is not there (`cur`), where
/// other rules answer.
fn shape_code(cur: Option<&[u8]>, path: &[Step<'_>], rm: bool) -> Option<u8> {
    use wire::edit::{leaf_at, names_inherited, names_proto, shape_at, Shape};
    if names_proto(path) {
        return Some(BAD_KEY);
    }
    if names_inherited(path) {
        return Some(LEFT_OUT);
    }
    let cur = cur?;
    if !rm && matches!(leaf_at(cur, path), Err(Refused::Inherited)) {
        return Some(BAD_SHAPE);
    }
    match shape_at(cur, path, rm).expect("a row the fold wrote reads") {
        Shape::Fits => None,
        Shape::BadShape => Some(BAD_SHAPE),
        Shape::SparseHole => Some(SPARSE_HOLE),
    }
}

/// The values a seeded run writes: ints, the one NaN and -0, bytes, arrays
/// that hold bytes or an int, and objects with or without bytes inside.
fn drawn(pick: u64) -> Value {
    match pick {
        0 => Value::Int(1),
        1 => Value::Float(wire::value::NAN),
        2 => Value::Float(1 << 63),
        3 => Value::Bytes(vec![1, 2]),
        4 => obj(&[("b", Value::Bytes(vec![7]))]),
        5 => Value::Array(vec![Value::Bytes(vec![3]), Value::Int(1)]),
        6 => Value::Array(vec![Value::Int(2)]),
        7 => obj(&[]),
        _ => obj(&[("a", Value::Int(1)), ("b", Value::Array(vec![]))]),
    }
}

/// The below-bytes refusal is exact, over seeded runs (DESIGN 2.3's `ba`
/// and `bp`, 2.5; added at B11's review): the judge never takes a write
/// that the log end would refuse. Each run writes to three rows, with paths
/// of up to three names among `a`, `b`, `c`, `0`, `1` and `length`, values
/// with floats, arrays and bytes, and seals, commits and applies at random
/// points, so a key's records are judged while others that may hold bytes
/// wait unapplied. Beside it, the test keeps the log end the plain way:
/// each taken write folded into its row with `wire`'s edits. A write the
/// judge takes must be one those edits take there (since V5-59 with no
/// exception: the judge refuses a remove of an array's item or `length`,
/// which the fold refused on both sides alike, as STATUS's builder's line
/// of 2026-12-04 said), and once every batch has applied, the rows the
/// kernel holds are the rows of the fold. Since the owner's answer V5-48
/// it holds the judge the other way too: a write refused must be one the
/// log end refuses, a field write below bytes by a name there, refused
/// `bad-shape` since V5-50, or a path with a name every value inherits,
/// left out, never one it takes (DESIGN 2.5); since V5-59 with the three
/// codes of `shape-rule.2` too, read by `wire::edit::shape_at` on the
/// fold (`shape_code`), the judge's answer the fold's for each of the
/// four. `JUDGE_SEEDS` sets the runs, 300 in the gates.
#[test]
fn seeded_judge_refuses_exactly_what_the_log_end_refuses() {
    use wire::edit::{remove_at, set_at, Edit};
    let seeds: u64 = std::env::var("JUDGE_SEEDS").ok().map_or(300, |s| s.parse().expect("JUDGE_SEEDS is a number"));
    let (mut taken, mut refused_rightly) = (0_u64, 0_u64);
    for seed in 1..=seeds {
        let mut s = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut rnd = move |n: u64| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s % n
        };
        let mut j = J::new();
        let rows = ["x", "y", "z"];
        let names = ["a", "b", "c", "0", "1", "length"];
        // The log end, folded the plain way: each row's value, if there.
        let mut fold: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
        let mut sealed: Vec<u64> = Vec::new();
        let (mut index, mut stream) = (0_u64, 10_u64);
        for _ in 0..200 {
            match rnd(10) {
                0..=6 => {
                    let row = rows[usize::try_from(rnd(3)).unwrap()];
                    let path: Vec<&'static str> =
                        (0..rnd(4)).map(|_| names[usize::try_from(rnd(6)).unwrap()]).collect();
                    let value = drawn(rnd(9));
                    let rm = rnd(8) == 0;
                    stream += 1;
                    let ask = if rm { remove(row, &path, 1) } else { set(row, &path, value.clone(), 1) };
                    let (before, waited) = (j.records(), j.waiting().len());
                    j.judge(&[ask.stream(stream)]);
                    let steps: Vec<Step<'_>> = path.iter().map(|p| Step::Text(p)).collect();
                    let cur = fold.get(row).cloned();
                    if j.records() > before {
                        taken += 1;
                        let next = if path.is_empty() {
                            (!rm).then(|| enc(&value))
                        } else if rm && cur.is_none() {
                            None
                        } else {
                            let cur = cur.expect("a field write is taken only on a row there at the log end");
                            let mut out = Vec::new();
                            let r = if rm {
                                remove_at(&cur, &steps[..], &mut out)
                            } else {
                                set_at(&cur, &steps[..], &enc(&value), &mut out)
                            };
                            assert_eq!(
                                shape_code(Some(&cur), &steps[..], rm),
                                None,
                                "seed {seed}: taken {row} {path:?}, which the log end refuses"
                            );
                            match r {
                                Ok(Edit::Same) => Some(cur),
                                Ok(Edit::Changed) => Some(out),
                                // Since V5-59 the judge refuses a remove of
                                // an array's item or `length` (`sparse-hole`)
                                // where the fold refused it on both sides.
                                Err(why) => {
                                    panic!("seed {seed}: taken {row} {path:?}, which the log end refuses: {why:?}")
                                }
                            }
                        };
                        match next {
                            Some(b) => fold.insert(row, b),
                            None => fold.remove(row),
                        };
                    } else {
                        // A name every value inherits is left out from the
                        // path alone, `__proto__` refused `bad-key`; a
                        // write below bytes by a name is refused
                        // `bad-shape` (V5-50); and since V5-59 the kinds on
                        // the path refuse `bad-shape` or `sparse-hole`.
                        let code = j
                            .now()
                            .iter()
                            .chain(j.waiting().get(waited..).unwrap_or_default())
                            .map(|w| w.2)
                            .find(|&c| [LEFT_OUT, BAD_SHAPE, BAD_KEY, SPARSE_HOLE].contains(&c));
                        let want = if path.is_empty() { None } else { shape_code(cur.as_deref(), &steps[..], rm) };
                        assert_eq!(
                            code, want,
                            "seed {seed}: refused {row} {path:?}, where the log end gives another answer"
                        );
                        refused_rightly += u64::from(code.is_some());
                    }
                }
                7 | 8 => {
                    if j.records() > 0 {
                        index += 1;
                        j.seal(index, index);
                        sealed.push(index);
                    }
                }
                _ => {
                    let k = usize::try_from(rnd(u64::try_from(sealed.len()).unwrap() + 1)).unwrap();
                    for ix in sealed.drain(..k) {
                        j.commit(ix);
                        j.apply(ix);
                    }
                }
            }
        }
        if j.records() > 0 {
            index += 1;
            j.seal(index, index);
            sealed.push(index);
        }
        for ix in sealed.drain(..) {
            j.commit(ix);
            j.apply(ix);
        }
        let mut held = BTreeMap::new();
        j.g.rows(&j.c, &mut |k, _, b| {
            held.insert(k.to_vec(), b.to_vec());
        });
        let want: BTreeMap<Vec<u8>, Vec<u8>> = fold.iter().map(|(r, b)| (key(r), b.clone())).collect();
        assert_eq!(held, want, "seed {seed}: the rows are the fold's");
    }
    // The runs reach both sides: writes taken, and writes the log end
    // refuses refused.
    assert!(taken > seeds * 20 && refused_rightly > seeds, "taken {taken}, refused rightly {refused_rightly}");
}

/// Where bytes sit at the log end is read on the log end's own value
/// (DESIGN 2.5, "A correction found while building", SR2b): an array
/// applied, made an object by a record with no bytes, then given bytes at
/// an index and a field past where the array ended. The bytes log folded
/// from the applied value, kept the array, made it a clean object at the
/// index past its end and lost the bytes, so the write below them was
/// taken; the walk folds every record and refuses it.
#[test]
fn bytes_put_where_an_array_was_are_read_at_the_log_end() {
    let mut j = J::new();
    j.judge(&[set("x", &[], obj(&[("p", Value::Array(vec![Value::Int(1)]))]), 1)]);
    j.seal_and_apply(1, 9);
    j.judge(&[
        set("x", &["p"], obj(&[]), 2),
        set("x", &["p", "0"], Value::Bytes(vec![1]), 3),
        set("x", &["p", "3"], Value::Int(1), 4),
    ]);
    assert_eq!((j.now(), j.records()), (vec![], 3));
    j.judge(&[set("x", &["p", "0", "x"], Value::Int(1), 5)]);
    assert_eq!(j.records(), 3, "below bytes at the log end");
    rests(&j, (5, 0, BAD_SHAPE, None, None, false));
}

/// Where a parent's record sits when a field write below it is judged
/// (DESIGN 2.5, "The test that reads it"): in the open batch, in a batch
/// sealed and waiting for its place (index 0 at the door), in an entry
/// appended and not applied, or applied.
#[derive(Clone, Copy, Debug)]
enum Sits {
    Open,
    Waits,
    Appended,
    Applied,
}

const SITS: [Sits; 4] = [Sits::Open, Sits::Waits, Sits::Appended, Sits::Applied];

/// A row `x` applied as `{}`, then `x.p` set to `parent` and left where
/// `sits` says, then `ask`, numbered 7, judged: its refusal's code, or
/// none when it was taken.
fn below(parent: &Value, sits: Sits, ask: A, door: bool) -> (Option<u8>, J) {
    let mut j = J::new();
    j.judge(&[set("x", &[], obj(&[]), 1)]);
    j.seal_and_apply(1, 9);
    j.judge(&[set("x", &["p"], parent.clone(), 1).stream(2)]);
    match sits {
        Sits::Open => {}
        Sits::Waits => j.seal_waits(9),
        Sits::Appended => j.seal(2, 9),
        Sits::Applied => {
            j.seal_and_apply(2, 9);
        }
    }
    j.door = door;
    let before = j.records();
    j.judge(&[ask.stream(3).before(0)]);
    if j.records() > before {
        return (None, j);
    }
    let code = j.now().iter().chain(&j.waiting()).find(|w| w.0 == 7).map(|w| w.2);
    (Some(code.expect("an answer to the write")), j)
}

/// Every batch of a run of `below` that took its write applied, in
/// order: then the row `x` holds.
fn settle(j: &mut J, sits: Sits) -> Vec<u8> {
    match sits {
        Sits::Open => {
            j.seal_and_apply(2, 9);
        }
        Sits::Waits | Sits::Appended => {
            if j.waits.is_some() {
                j.place(2);
            }
            j.seal(3, 9);
            j.commit(3);
            j.apply(2);
            j.apply(3);
        }
        Sits::Applied => {
            j.seal_and_apply(3, 9);
        }
    }
    let mut x = None;
    j.g.rows(&j.c, &mut |k, _, b| {
        if k == key("x").as_slice() {
            x = Some(b.to_vec());
        }
    });
    x.expect("x is there")
}

/// Whether a walk of `ask`'s path, with the parent's record where `sits`
/// says, needs a batch the door holds: a field write or remove on the row
/// `x`, past its applied version, with a held batch's row (DESIGN 2.5,
/// "When the judge walks"). `__proto__` and another inherited name are
/// read from the path alone, before any walk.
fn needs_door(sits: Sits, ask: &A) -> bool {
    use wire::edit::names_inherited;
    let steps: Vec<Step<'_>> = ask.path.iter().map(|p| Step::Text(p)).collect();
    matches!(sits, Sits::Waits | Sits::Appended) && ask.row == "x" && !names_inherited(&steps[..])
}

/// The panic text of `f`, if it panics.
fn panics(f: impl FnOnce()) -> Option<String> {
    let e = std::panic::catch_unwind(core::panic::AssertUnwindSafe(f)).err()?;
    Some(
        e.downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_string()))
            .unwrap_or_default(),
    )
}

/// `shape-rule.2` reads each parent's kind at the log end, wherever the
/// record that made it sits (DESIGN 2.5; V5-59): a write below a text, a
/// number or null is refused `bad-shape`, and below an array by a name,
/// by `length` or by an index past its end; a remove of an array's item
/// or of its `length` is refused `sparse-hole`; any other remove below
/// them is taken, as is a write below a boolean or a field not there.
/// Each row with the door and without it: without, a walk that needs a
/// held batch panics naming the rule, and every other answer is the same.
#[test]
fn shape_rule_2_reads_each_parents_kind_at_the_log_end() {
    let arr = Value::Array(vec![Value::Int(1), Value::Int(2)]);
    let cases: [(Value, A, Option<u8>); 15] = [
        (arr.clone(), set("x", &["p", "a"], Value::Int(5), 7), Some(BAD_SHAPE)),
        (arr.clone(), set("x", &["p", "length"], Value::Int(5), 7), Some(BAD_SHAPE)),
        (arr.clone(), set("x", &["p", "5"], Value::Int(5), 7), Some(BAD_SHAPE)),
        (arr.clone(), set("x", &["p", "0", "a"], Value::Int(5), 7), Some(BAD_SHAPE)),
        (Value::Text("ab".into()), set("x", &["p", "a"], Value::Int(5), 7), Some(BAD_SHAPE)),
        (Value::Text("ab".into()), set("x", &["p", "0"], Value::Int(5), 7), Some(BAD_SHAPE)),
        (Value::Int(5), set("x", &["p", "a"], Value::Int(5), 7), Some(BAD_SHAPE)),
        (Value::Null, set("x", &["p", "a"], Value::Int(5), 7), Some(BAD_SHAPE)),
        (arr.clone(), remove("x", &["p", "0"], 7), Some(SPARSE_HOLE)),
        (arr.clone(), remove("x", &["p", "length"], 7), Some(SPARSE_HOLE)),
        (arr.clone(), remove("x", &["p", "a"], 7), None),
        (arr.clone(), remove("x", &["p", "5"], 7), None),
        (Value::Int(5), remove("x", &["p", "a", "b"], 7), None),
        (Value::Bool(true), set("x", &["p", "a"], Value::Int(5), 7), None),
        (obj(&[]), set("x", &["p", "a", "b"], Value::Int(5), 7), None),
    ];
    for (parent, ask, want) in &cases {
        for sits in SITS {
            let (got, _) = below(parent, sits, ask.clone(), true);
            assert_eq!(got, *want, "{parent:?} {sits:?} {ask:?}");
            let text = panics(|| assert_eq!(below(parent, sits, ask.clone(), false).0, *want, "{sits:?} {ask:?}"));
            if needs_door(sits, ask) {
                let text = text.unwrap_or_default();
                assert!(text.starts_with("shape-rule.2: "), "{parent:?} {sits:?} {ask:?}: {text}");
            } else {
                assert_eq!(text, None, "{parent:?} {sits:?} {ask:?}: no batch held is read");
            }
        }
    }
}

/// An index inside an array and an append at its length are taken, and
/// the apply keeps the array (V5-59; `wire::edit`, 3.6), wherever the
/// array's record sits when the write is judged.
#[test]
fn an_index_inside_an_array_and_an_append_keep_it() {
    let arr = Value::Array(vec![Value::Int(1), Value::Int(2)]);
    for sits in SITS {
        let (got, mut j) = below(&arr, sits, set("x", &["p", "0"], Value::Int(9), 7), true);
        assert_eq!(got, None, "{sits:?}: an index inside the array is taken");
        let want = obj(&[("p", Value::Array(vec![Value::Int(9), Value::Int(2)]))]);
        assert_eq!(settle(&mut j, sits), enc(&want), "{sits:?}: the array kept, its item set");
        let (got, mut j) = below(&arr, sits, set("x", &["p", "2"], Value::Int(9), 7), true);
        assert_eq!(got, None, "{sits:?}: an append at the array's length is taken");
        let want = obj(&[("p", Value::Array(vec![Value::Int(1), Value::Int(2), Value::Int(9)]))]);
        assert_eq!(settle(&mut j, sits), enc(&want), "{sits:?}: the array kept, one item longer");
    }
}

/// An append at an array's length after an append sealed and not yet
/// applied reads the length the sealed append left, through the door:
/// taken, and the array kept, where the applied length would refuse it
/// (DESIGN 2.5, "The test that reads it").
#[test]
fn an_append_after_a_sealed_append_reads_its_length() {
    for sits in [Sits::Waits, Sits::Appended] {
        let mut j = J::new();
        j.judge(&[set("x", &[], obj(&[("p", Value::Array(vec![Value::Int(1)]))]), 1)]);
        j.seal_and_apply(1, 9);
        j.judge(&[set("x", &["p", "1"], Value::Int(2), 1).stream(2)]);
        match sits {
            Sits::Waits => j.seal_waits(9),
            _ => j.seal(2, 9),
        }
        let before = j.records();
        j.judge(&[set("x", &["p", "2"], Value::Int(3), 1).stream(3)]);
        assert_eq!(j.records(), before + 1, "{sits:?}: the append at the log end's length is taken");
        j.judge(&[set("x", &["p", "4"], Value::Int(3), 1).stream(4)]);
        assert_eq!(j.records(), before + 1, "{sits:?}: an index past the log end's length is not");
        let want = obj(&[("p", Value::Array(vec![Value::Int(1), Value::Int(2), Value::Int(3)]))]);
        assert_eq!(settle(&mut j, sits), enc(&want), "{sits:?}: the array kept, two items longer");
    }
}

/// `__proto__` is refused `bad-key` from the path alone, alone or beside
/// another name every value inherits, before the left-out asks, on a row
/// there or not; a path with another such name only is left out, as
/// before (V5-59; DESIGN 2.5).
#[test]
fn proto_is_refused_bad_key_and_the_other_inherited_names_left_out() {
    let asks = [
        (set("x", &["__proto__"], Value::Int(5), 7), BAD_KEY),
        (set("x", &["p", "__proto__"], Value::Int(5), 7), BAD_KEY),
        (set("x", &["toString", "__proto__"], Value::Int(5), 7), BAD_KEY),
        (remove("x", &["__proto__"], 7), BAD_KEY),
        (set("y", &["__proto__"], Value::Int(5), 7), BAD_KEY),
        (set("x", &["p", "toString"], Value::Int(5), 7), LEFT_OUT),
        (remove("x", &["valueOf"], 7), LEFT_OUT),
    ];
    for (ask, want) in &asks {
        for (sits, door) in SITS.into_iter().flat_map(|s| [(s, true), (s, false)]) {
            let (got, _) = below(&obj(&[]), sits, ask.clone(), door);
            assert_eq!(got, Some(*want), "{sits:?} {door} {ask:?}: read from the path alone");
        }
    }
}

/// A walk that needs a batch the door does not give panics, naming the
/// rule and the index: the caller's fault, as an apply of the wrong entry
/// is (DESIGN 2.5). A record in the open batch or applied needs none.
#[test]
fn a_walk_that_needs_a_batch_the_door_does_not_give_panics() {
    let arr = Value::Array(vec![Value::Int(1)]);
    for (sits, index) in [(Sits::Waits, 0), (Sits::Appended, 2)] {
        let text = panics(|| {
            below(&arr, sits, set("x", &["p", "a"], Value::Int(5), 7), false);
        })
        .unwrap_or_default();
        assert!(
            text.starts_with(&format!("shape-rule.2: the judge reads the batch at index {index} ")),
            "{sits:?}: {text}"
        );
    }
    for sits in [Sits::Open, Sits::Applied] {
        let (got, _) = below(&arr, sits, set("x", &["p", "a"], Value::Int(5), 7), false);
        assert_eq!(got, Some(BAD_SHAPE), "{sits:?}: no batch held is read");
    }
}

/// A key in the overlay keeps its rows in the walk's index when the apply
/// moves it to a place while later rows of it are still in the tail (DESIGN
/// 2.5, "The walk's work under apply lag"): the index keys it by the place
/// from then on, so a walk at the place reads the rows judged when it had
/// none. Row `y` is made in batch 1; in batch 2 its field `a` is set to a
/// number and its field `c` written, a walk that indexes both rows by the
/// overlay id. Once batch 1 applies, `y` has its place, and a write below
/// the number is refused; once batch 2 applies too, still. (The review of
/// SR2b found no kernel row for such a move: keyed by the overlay id alone,
/// the walk read the applied value and took the write.)
#[test]
fn an_overlay_key_moved_to_its_place_keeps_its_later_rows() {
    let mut j = J::new();
    j.judge(&[set("y", &[], obj(&[("a", obj(&[]))]), 1).stream(21)]);
    j.seal(1, 1);
    j.judge(&[set("y", &["a"], Value::Int(5), 1).stream(22)]);
    j.judge(&[set("y", &["c"], Value::Int(1), 1).stream(23)]);
    assert_eq!(j.records(), 2);
    j.seal(2, 2);
    j.commit(2);
    j.apply(1);
    assert_eq!(j.row("y").map(|r| r.2), Some(false), "y has its place");
    let below = |stream| set("y", &["a", "b"], Value::Int(1), 1).stream(stream);
    j.judge(&[below(24)]);
    assert_eq!(j.now(), [(1, 0, BAD_SHAPE, None, None, false)], "below the number batch 2 set");
    j.judge(&[set("y", &["d"], Value::Int(1), 1).stream(25)]);
    assert_eq!(j.records(), 1, "a write beside it is taken");
    j.seal(3, 3);
    j.commit(3);
    j.apply(2);
    j.judge(&[below(26)]);
    assert_eq!(j.now(), [(1, 0, BAD_SHAPE, None, None, false)], "every batch committed: at once");
}

/// What the log end answers a write or remove at `path` of a row whose
/// log-end value is `row`, read by the seeded test's own walk of the value
/// as a tree (DESIGN 2.5, `shape-rule.2`'s frame and `shape-rule.3`): the
/// code it is refused with, or `None` when it is taken. A first step whose
/// parent refuses decides.
fn model_answer(row: Option<&Value>, path: &[&str], rm: bool) -> Option<u8> {
    const INHERITED: [&str; 12] = [
        "constructor",
        "__defineGetter__",
        "__defineSetter__",
        "hasOwnProperty",
        "__lookupGetter__",
        "__lookupSetter__",
        "isPrototypeOf",
        "propertyIsEnumerable",
        "toString",
        "valueOf",
        "__proto__",
        "toLocaleString",
    ];
    if path.contains(&"__proto__") {
        return Some(BAD_KEY);
    }
    if path.iter().any(|p| INHERITED.contains(p)) {
        return Some(LEFT_OUT);
    }
    if path.is_empty() {
        return None;
    }
    let Some(mut cur) = row else {
        // A field remove of a row not there is a remove of nothing.
        return (!rm).then_some(ABSENT_ROW);
    };
    // The index a name gives: its digits, with no leading 0 but `0`.
    let index = |name: &str| -> Option<usize> {
        (!name.is_empty() && name.bytes().all(|d| d.is_ascii_digit()) && (name == "0" || !name.starts_with('0')))
            .then(|| name.parse().ok())
            .flatten()
    };
    let refuse = |code: u8| (!rm).then_some(code);
    for (i, name) in path.iter().enumerate() {
        let last = i + 1 == path.len();
        cur = match cur {
            Value::Object(fields) => &fields.iter().find(|f| f.0 == *name)?.1,
            Value::Undefined | Value::Bool(_) => return None,
            Value::Null | Value::Int(_) | Value::Float(_) | Value::Text(_) => return refuse(BAD_SHAPE),
            Value::Array(items) => match index(name) {
                Some(k) if k < items.len() => {
                    if rm && last {
                        return Some(SPARSE_HOLE);
                    }
                    &items[k]
                }
                Some(k) if k == items.len() && !rm => return None,
                _ if rm => return (last && *name == "length").then_some(SPARSE_HOLE),
                _ => return Some(BAD_SHAPE),
            },
            Value::Bytes(b) => {
                let number = match index(name) {
                    Some(k) => k < b.len(),
                    None if *name == "length" => true,
                    // `shape-rule.3`: a name below bytes.
                    None => return refuse(BAD_SHAPE),
                };
                return if number && !last { refuse(BAD_SHAPE) } else { None };
            }
        };
    }
    None
}

/// The values the kinds test writes, `deep` levels down at most: texts,
/// numbers, null, booleans, arrays, objects and bytes, any of them inside
/// an array or an object.
fn kind_value(rnd: &mut impl FnMut(u64) -> u64, deep: u32) -> Value {
    let names = ["a", "b", "0", "1", "length"];
    let pick = if deep == 0 { rnd(7) } else { rnd(12) };
    match pick {
        0 => Value::Text("ab".into()),
        1 => Value::Int(3),
        2 => Value::Float(1 << 63),
        3 => Value::Null,
        4 => Value::Bytes(vec![1, 2]),
        5 => Value::Bool(true),
        6 => Value::Undefined,
        7..=9 => Value::Array((0..rnd(3)).map(|_| kind_value(rnd, deep - 1)).collect()),
        _ => {
            let mut fields: Vec<(String, Value)> = Vec::new();
            for _ in 0..rnd(3) {
                let name = names[usize::try_from(rnd(5)).unwrap()];
                if fields.iter().all(|f| f.0 != name) {
                    fields.push((name.to_string(), kind_value(rnd, deep - 1)));
                }
            }
            Value::Object(fields)
        }
    }
}

/// `shape-rule.2` is exact at the log end, over seeded runs (DESIGN 2.5,
/// "The test that reads it"; SR2b). Each run writes to three rows, with
/// texts, numbers, null, booleans, arrays, objects and bytes as values at
/// any depth, and field writes and field removes of up to three steps
/// among `a`, `b`, `0`, `1`, `2`, `length`, `__proto__` and `toString`;
/// it seals, places, appends, commits and applies at random points, so a
/// key's records sit in the open batch, in a batch sealed and waiting for
/// its place, and in batches appended and not applied, all read through
/// the door. Since SR2b's review it also draws a drop of the batch that
/// waits and a loss with a gain in the next term, which folds the entries
/// appended (the review's extension, folded in here), so the index is made
/// again at cuts as well as let go one row at a time at applies. Beside it
/// the test keeps each batch's records and the rows applied, and folds the
/// full log-end value of each row from them, every record taken folded by
/// `wire::edit` in order; it answers each ask by its own walk of that
/// value as a tree (`model_answer`): every answer the judge gives must be
/// the model's, a take or the refusal's code. Once every batch has
/// applied, the rows the kernel holds are the model's. `JUDGE_SEEDS` sets
/// the runs, 300 in the gates.
#[test]
fn seeded_judge_reads_kinds_at_the_log_end_through_the_door() {
    use wire::edit::{remove_at, set_at, Edit};
    /// A record taken: its row, its field path, and its value, none for a
    /// remove.
    type Rec = (&'static str, Vec<&'static str>, Option<Vec<u8>>);
    /// Folds a record taken into `rows`, as the apply does.
    fn fold_into(rows: &mut BTreeMap<&'static str, Vec<u8>>, (row, path, value): &Rec) {
        if path.is_empty() {
            match value {
                Some(v) => rows.insert(row, v.clone()),
                None => rows.remove(row),
            };
            return;
        }
        // A field change on a row not there changes nothing.
        let Some(cur) = rows.get(row) else { return };
        let steps: Vec<Step<'_>> = path.iter().map(|p| Step::Text(p)).collect();
        let mut out = Vec::new();
        let r = match value {
            Some(v) => set_at(cur, &steps[..], v, &mut out),
            None => remove_at(cur, &steps[..], &mut out),
        };
        if r.expect("the log end takes what the model takes") == Edit::Changed {
            rows.insert(row, out);
        }
    }
    let seeds: u64 = std::env::var("JUDGE_SEEDS").ok().map_or(300, |s| s.parse().expect("JUDGE_SEEDS is a number"));
    let mut seen: BTreeMap<u8, u64> = BTreeMap::new();
    let (mut taken, mut through_waits, mut through_appended, mut drops, mut gains) = (0_u64, 0_u64, 0_u64, 0, 0);
    for seed in 1..=seeds {
        let mut s = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x5bd1_e995 | 1;
        let mut rnd = move |n: u64| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s % n
        };
        let mut j = J::new();
        let rows = ["x", "y", "z"];
        let names = ["a", "b", "0", "1", "2", "length", "0", "1", "__proto__", "toString"];
        // The rows applied; the entries appended and not applied, each its
        // index, its term, its records and its bytes; the records of the
        // batch that waits for its place, whose bytes `j` holds; and the
        // open batch's records.
        let mut applied: BTreeMap<&'static str, Vec<u8>> = BTreeMap::new();
        let mut appended: Vec<(u64, u64, Vec<Rec>, Vec<u8>)> = Vec::new();
        let mut waits: Option<Vec<Rec>> = None;
        let mut open: Vec<Rec> = Vec::new();
        let (mut index, mut term, mut stream, mut clock) = (0_u64, 1_u64, 10_u64, 0_u64);
        for _ in 0..300 {
            match rnd(16) {
                0..=8 => {
                    let mut end = applied.clone();
                    appended.iter().flat_map(|a| &a.2).chain(waits.iter().flatten()).chain(&open).for_each(|r| {
                        fold_into(&mut end, r);
                    });
                    let row = rows[usize::try_from(rnd(3)).unwrap()];
                    let path: Vec<&'static str> =
                        (0..rnd(4)).map(|_| names[usize::try_from(rnd(10)).unwrap()]).collect();
                    let value = kind_value(&mut rnd, 2);
                    let rm = rnd(3) == 0;
                    stream += 1;
                    let ask = if rm { remove(row, &path, 1) } else { set(row, &path, value.clone(), 1) };
                    let tree = end.get(row).map(|b| Reader::new(b).value_tree().expect("the fold reads"));
                    let want = model_answer(tree.as_ref(), &path, rm);
                    let (before, waited) = (j.records(), j.waiting().len());
                    through_waits += u64::from(j.waits.is_some());
                    through_appended += u64::from(!appended.is_empty());
                    // The entries appended and not applied, and the batch
                    // that waits for its place, through the door.
                    j.entries = appended.iter().map(|a| (a.0, a.3.clone())).collect();
                    j.judge(&[ask.stream(stream)]);
                    let code = j.now().iter().chain(j.waiting().get(waited..).unwrap_or_default()).map(|w| w.2).next();
                    let got = (j.records() == before).then(|| code.expect("a refusal is answered"));
                    assert_eq!(got, want, "seed {seed}: {row} {path:?} rm {rm} on {tree:?}");
                    *seen.entry(got.unwrap_or(0)).or_default() += 1;
                    if got.is_none() {
                        taken += 1;
                        open.push((row, path, (!rm).then(|| enc(&value))));
                    }
                }
                9 => {
                    if j.waits.is_none() && j.records() > 0 {
                        clock += 1;
                        j.seal_waits(clock);
                        waits = Some(core::mem::take(&mut open));
                    }
                }
                10 | 11 => {
                    if j.waits.is_none() && j.records() > 0 {
                        clock += 1;
                        j.seal_waits(clock);
                        waits = Some(core::mem::take(&mut open));
                    }
                    if let (Some(data), Some(recs)) = (j.waits.take(), waits.take()) {
                        index += 1;
                        j.g.step(&mut j.c, Input::Appended { index, term }, &mut j.fx);
                        appended.push((index, term, recs, data));
                    }
                }
                12 | 13 => {
                    let k = usize::try_from(rnd(u64::try_from(appended.len()).unwrap() + 1)).unwrap();
                    for (ix, t, recs, data) in appended.drain(..k) {
                        j.g.step(&mut j.c, Input::Committed { index: ix }, &mut j.fx);
                        j.g.step(&mut j.c, Input::Apply(Entry { index: ix, term: t, data: &data }), &mut j.fx);
                        recs.iter().for_each(|r| fold_into(&mut applied, r));
                    }
                }
                14 => {
                    // Raft drops the batch that waits: it and the open
                    // batch leave the log end.
                    if j.waits.take().is_some() {
                        drops += 1;
                        (waits, open) = (None, Vec::new());
                        let tail: Vec<Entry<'_>> =
                            appended.iter().map(|a| Entry { index: a.0, term: a.1, data: &a.3 }).collect();
                        j.g.step(&mut j.c, Input::Dropped { target: None, tail: &tail }, &mut j.fx);
                    }
                }
                _ => {
                    // A loss, then a gain in the next term, which folds the
                    // entries appended: the batch that waits and the open
                    // batch go.
                    gains += 1;
                    j.g.step(&mut j.c, Input::Lost, &mut j.fx);
                    (j.waits, waits, open) = (None, None, Vec::new());
                    term += 1;
                    let tail: Vec<Entry<'_>> =
                        appended.iter().map(|a| Entry { index: a.0, term: a.1, data: &a.3 }).collect();
                    j.g.step(&mut j.c, Input::Gained { term, tail: &tail }, &mut j.fx);
                }
            }
        }
        // Everything left placed, committed and applied.
        if j.waits.is_none() && j.records() > 0 {
            clock += 1;
            j.seal_waits(clock);
            waits = Some(core::mem::take(&mut open));
        }
        if let (Some(data), Some(recs)) = (j.waits.take(), waits.take()) {
            index += 1;
            j.g.step(&mut j.c, Input::Appended { index, term }, &mut j.fx);
            appended.push((index, term, recs, data));
        }
        for (ix, t, recs, data) in appended.drain(..) {
            j.g.step(&mut j.c, Input::Committed { index: ix }, &mut j.fx);
            j.g.step(&mut j.c, Input::Apply(Entry { index: ix, term: t, data: &data }), &mut j.fx);
            recs.iter().for_each(|r| fold_into(&mut applied, r));
        }
        let mut held = BTreeMap::new();
        j.g.rows(&j.c, &mut |k, _, b| {
            held.insert(k.to_vec(), b.to_vec());
        });
        let want: BTreeMap<Vec<u8>, Vec<u8>> = applied.iter().map(|(r, b)| (key(r), b.clone())).collect();
        assert_eq!(held, want, "seed {seed}: the rows are the model's");
    }
    // The runs reach every answer, records read through the door both
    // while a batch waits for its place and while entries wait to apply,
    // and drops and gains.
    for code in [0, BAD_KEY, LEFT_OUT, BAD_SHAPE, SPARSE_HOLE, ABSENT_ROW] {
        assert!(seen.get(&code).copied().unwrap_or(0) > seeds / 4, "code {code}: {seen:?}");
    }
    assert!(taken > seeds * 40, "taken {taken}");
    assert!(through_waits > seeds * 5 && through_appended > seeds * 20, "{through_waits} {through_appended}");
    assert!(drops > seeds && gains > seeds, "drops {drops}, gains {gains}");
}

/// `shape-rule.2` bites (DESIGN 2.5, its frame: off, the write or remove
/// is taken): the rows above and the seeded kinds test, run in a copy of
/// this binary with the id off, must each go red.
#[cfg(feature = "switch")]
#[test]
fn shape_rule_2_switched_off_bites_on_the_kinds_rows_and_the_seeded_test() {
    if std::env::var_os(SHAPE_OFF).is_some() {
        return;
    }
    let tests = [
        "shape_rule_2_reads_each_parents_kind_at_the_log_end",
        "proto_is_refused_bad_key_and_the_other_inherited_names_left_out",
        "seeded_judge_reads_kinds_at_the_log_end_through_the_door",
    ];
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--test-threads", "1"])
        .args(tests)
        .env(SHAPE_OFF, "1")
        .env("JUDGE_SEEDS", "20")
        .env_remove("RULE_OFF")
        .env_remove("RULE_HIT_FILE")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(!out.status.success() && text.contains(" 3 failed;"), "the copy with shape-rule.2 off:\n{text}");
}
