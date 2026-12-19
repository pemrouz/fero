//! A gain, a loss, a dropped proposal and a cut (DESIGN 2.6, 2.7; the
//! leader-path page's E5, E8, E9 and E10), as step B7 builds them, through
//! the door:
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

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use kernel::judge::CONFLICT;
use kernel::{Answer, Chunks, Effects, EndItem, Entry, Group, GroupOpts, Input, Reply, TableItem};
use wire::ask::{put_ask_write, Guard};
use wire::batch::read;
use wire::change::{Step, Type};
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Version};

mod common;
use common::group;

const OPTS: GroupOpts =
    GroupOpts { resource: [5; 16], group: 3, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// SHAPES 11.7's codes a gain, a loss and a drop give.
const UNKNOWN: u8 = 91;
const NO_LEADER: u8 = 140;
const MOVED: u8 = 141;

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

/// One ask: its row key's steps, its field path, the value set or none for
/// a remove, its version guard's sequence, its stream and numbers, and its
/// copy.
#[derive(Clone, Debug)]
struct A {
    rows: Vec<String>,
    path: Vec<String>,
    value: Option<Value>,
    guard: Option<u64>,
    stream: u64,
    number: u64,
    before: u64,
    floor: u64,
    copy: u64,
    /// A deriver's bare mark to this output slot in place of the write.
    bare: Option<u16>,
}

/// A write of `value` to the row `["p", row]` at `path`, numbered `number`
/// in stream 1 right after `number - 1`.
fn set(row: &str, path: &[&str], value: Value, number: u64) -> A {
    A {
        rows: vec!["p".to_string(), row.to_string()],
        path: path.iter().map(|s| (*s).to_string()).collect(),
        value: Some(value),
        guard: None,
        stream: 1,
        number,
        before: number - 1,
        floor: 0,
        copy: 0,
        bare: None,
    }
}

/// A deriver reader's stream: bit 63, a name part, source slot 7.
const DERIVER: u64 = wire::record::MARK_STREAM | (0x3_9cf6_1f15_2e4a << 12) | 7;

/// A deriver's bare mark to output slot `slot`, numbered `number` in
/// [`DERIVER`] right after `before`.
fn bare(slot: u16, number: u64, before: u64) -> A {
    A { bare: Some(slot), stream: DERIVER, before, ..set("x", &[], Value::Null, number) }
}

/// A remove of the row `["p", row]` at `path`, numbered `number`.
fn remove(row: &str, path: &[&str], number: u64) -> A {
    A { value: None, ..set(row, path, Value::Null, number) }
}

impl A {
    fn part(self, part: &str) -> A {
        let row = self.rows[1].clone();
        A { rows: vec![part.to_string(), row], ..self }
    }
    fn stream(self, stream: u64) -> A {
        A { stream, ..self }
    }
    fn guard(self, seq: u64) -> A {
        A { guard: Some(seq), ..self }
    }
    fn copy(self, copy: u64) -> A {
        A { copy, ..self }
    }
    fn before(self, before: u64) -> A {
        A { before, ..self }
    }

    /// The write's bytes (SHAPES 7.5 fields 14 and 15).
    fn write(&self) -> Vec<u8> {
        let rows: Vec<Step<'_>> = self.rows.iter().map(|s| Step::Text(s)).collect();
        let path: Vec<Step<'_>> = self.path.iter().map(|s| Step::Text(s)).collect();
        let value = self.value.as_ref().map(enc);
        let ty = if self.value.is_some() { Type::Update } else { Type::Remove };
        let guard = self.guard.map_or(Guard::None, |s| Guard::Version(v(s)));
        let mut out = Vec::new();
        put_ask_write(&mut out, ty, &rows, &path, None, value.as_deref(), guard);
        out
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

/// An answer refused by `code` with no version: `unknown`, `moved` or
/// `no-leader`.
fn refused(w: Said, code: u8) -> Said {
    (w.0, w.1, code, None, None, false)
}

/// One group on one copy, and every entry it appended or was given.
struct T {
    g: Group,
    c: Chunks,
    fx: Effects,
    /// The term it leads in, if any.
    term: Option<u64>,
    /// Each entry in the log: its index, term and bytes.
    log: Vec<(u64, u64, Vec<u8>)>,
    /// The batch sealed last and not yet appended, if any: the door gives
    /// it as index 0 (DESIGN 2.5).
    sealed: Option<Vec<u8>>,
}

impl T {
    /// A new copy that leads in no term.
    fn follower(o: &GroupOpts) -> T {
        T { g: group(o), c: Chunks::new(), fx: Effects::new(), term: None, log: Vec::new(), sealed: None }
    }

    /// A new copy that leads in `term`, with nothing to fold.
    fn new(o: &GroupOpts, term: u64) -> T {
        let mut t = T::follower(o);
        t.gain(term, &[]);
        t
    }

    fn step(&mut self, i: Input<'_>) {
        self.g.step(&mut self.c, i, &mut self.fx);
    }

    /// Gives `asks` through the door in one step.
    fn judge(&mut self, asks: &[A]) {
        let bytes: Vec<Vec<u8>> = asks.iter().map(A::write).collect();
        let mut keys = Keys::new();
        let list: Vec<kernel::Ask<'_>> = asks
            .iter()
            .zip(&bytes)
            .map(|(a, b)| {
                let item = match a.bare {
                    Some(slot) => wire::ask::Item::Mark(slot),
                    None => wire::ask::Item::Write(
                        Reader::new(b).ask_write(&mut keys).expect("a test's write reads strictly"),
                    ),
                };
                let parts = wire::ask::AskParts {
                    stream: a.stream,
                    number: a.number,
                    floor: a.floor,
                    copy: a.copy,
                    before: a.before,
                    count: 1,
                    item,
                };
                kernel::Ask { reply: Reply { link: 3, tag: 4, ask: a.number, session: 1 }, parts }
            })
            .collect();
        // Every batch this copy holds, through the door: the entries of
        // its log and the batch sealed and not yet appended.
        let mut held: Vec<(u64, &[u8])> = self.log.iter().map(|e| (e.0, &e.2[..])).collect();
        if let Some(s) = &self.sealed {
            held.push((0, s));
        }
        self.g.step_held(&mut self.c, Input::Asks(&list), &held, &mut self.fx);
    }

    /// The answers the last step gave at once.
    fn now(&self) -> Vec<Said> {
        self.fx.answers.iter().map(said).collect()
    }

    /// Every answer waiting.
    fn waiting(&self) -> Vec<Said> {
        let mut out = Vec::new();
        self.g.waiting(&mut |a| out.push(said(&a)));
        out
    }

    /// The open batch sealed with writer time from `clock`: its bytes, or
    /// none when it held no record.
    fn seal(&mut self, clock: u64) -> Vec<u8> {
        self.step(Input::Seal { clock });
        let data = core::mem::take(&mut self.fx.batch);
        if !data.is_empty() {
            self.sealed = Some(data.clone());
        }
        data
    }

    /// The batch just sealed appended as entry `index` of this term.
    fn append(&mut self, index: u64, data: Vec<u8>) {
        let term = self.term.expect("a copy that appends leads");
        self.step(Input::Appended { index, term });
        self.sealed = None;
        self.log.push((index, term, data));
    }

    /// The open batch sealed with writer time `clock` and appended as the
    /// next entry.
    fn seal_append(&mut self, clock: u64) {
        let data = self.seal(clock);
        assert!(!data.is_empty(), "a test seals a batch that holds records");
        let index = self.log.last().map_or(1, |e| e.0 + 1);
        self.append(index, data);
    }

    /// Entries up to `index` committed: the answers that go.
    fn commit(&mut self, index: u64) -> Vec<Said> {
        self.step(Input::Committed { index });
        self.now()
    }

    /// The entry at `index` of its log applied: the notices it made.
    fn apply(&mut self, index: u64) -> u32 {
        let (i, term, data) = self.log.iter().find(|e| e.0 == index).expect("a test applies an entry it holds").clone();
        self.step(Input::Apply(Entry { index: i, term, data: &data }));
        self.fx.made
    }

    /// This copy leads in `term`, with `tail` past what it applied.
    fn gain(&mut self, term: u64, tail: &[(u64, u64, Vec<u8>)]) {
        let tail: Vec<Entry<'_>> = tail.iter().map(|e| Entry { index: e.0, term: e.1, data: &e.2 }).collect();
        self.g.step(&mut self.c, Input::Gained { term, tail: &tail }, &mut self.fx);
        self.term = Some(term);
    }

    /// This copy leads no more: the answers that go.
    fn lose(&mut self) -> Vec<Said> {
        self.step(Input::Lost);
        self.term = None;
        self.now()
    }

    /// Raft dropped the batch just sealed, with `target` named by a
    /// transfer: the answers that go. The tail is every entry of the log
    /// past what was applied.
    fn drop_batch(&mut self, target: Option<u32>) -> Vec<Said> {
        let applied = self.g.applied();
        let tail: Vec<Entry<'_>> =
            self.log.iter().filter(|e| e.0 > applied).map(|e| Entry { index: e.0, term: e.1, data: &e.2 }).collect();
        self.g.step(&mut self.c, Input::Dropped { target, tail: &tail }, &mut self.fx);
        self.sealed = None;
        self.now()
    }

    /// The entries past what this copy applied.
    fn tail(&self) -> Vec<(u64, u64, Vec<u8>)> {
        let applied = self.g.applied();
        self.log.iter().filter(|e| e.0 > applied).cloned().collect()
    }
}

/// A copy's log end, as a set: sorted, since each copy lists a stream where
/// it first found it.
fn end(t: &T) -> Vec<String> {
    let mut out = Vec::new();
    t.g.log_end(&t.c, &mut |e| out.push(format!("{e:?}")));
    out.sort_unstable();
    out
}

/// A copy's log end of rows alone, as it lists them: what a follower's
/// apply writes too.
fn end_rows(t: &T) -> Vec<String> {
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
fn end_tables(t: &T) -> Vec<TableItem> {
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

/// Every row there: its key, its version's sequence and its value's bytes.
fn rows(t: &T) -> Vec<(Vec<u8>, u64, Vec<u8>)> {
    let mut out = Vec::new();
    t.g.rows(&t.c, &mut |k, v, b| out.push((k.to_vec(), v.seq(), b.to_vec())));
    out
}

/// The applied tables as a set.
fn table(t: &T) -> Vec<TableItem> {
    let mut out = Vec::new();
    t.g.table(&mut |i| out.push(i));
    out.sort_unstable();
    out
}

/// The message a closure panicked with, or none if it returned.
fn panic_text(f: impl FnOnce()) -> Option<String> {
    let err = catch_unwind(AssertUnwindSafe(f)).err()?;
    if let Some(s) = err.downcast_ref::<String>() {
        return Some(s.clone());
    }
    Some(err.downcast_ref::<&str>().map_or_else(String::new, |s| (*s).to_string()))
}

/// A small seeded source of numbers: a linear congruential step, so a
/// seed replays the same steps.
struct Seeded(u64);

impl Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }

    fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[usize::try_from(self.below(u64::try_from(of.len()).unwrap())).unwrap()]
    }
}

/// One step's seeded asks, numbered on from `number`: whole sets, some
/// past a place's 88 bytes, field writes and removes, whole removes,
/// stale guards first sent and resent, and repeats.
fn seeded_asks(r: &mut Seeded, number: &mut u64) -> Vec<A> {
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
        asks.push(a.part(r.pick(&["p", "q"])));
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
        let mut lead = T::new(&OPTS, 3);
        let (mut number, mut committed, mut applied, mut clock) = (0u64, 0u64, 0u64, 0u64);
        for _ in 0..30 {
            lead.judge(&seeded_asks(&mut r, &mut number));
            clock = clock + 5 - r.below(8).min(clock + 5);
            if r.below(2) == 0 && lead.g.open().1 > 0 {
                lead.seal_append(clock);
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
        if lead.g.open().1 > 0 {
            lead.seal_append(clock);
        }
        let mut f = T::follower(&OPTS);
        f.commit(committed);
        f.log.clone_from(&lead.log);
        for i in 1..=applied {
            f.apply(i);
        }
        let tail = lead.tail();
        f.gain(4, &tail);
        assert_eq!(end(&f), end(&lead), "seed {seed}: the log end the gain built");
        for step in 0..8 {
            let asks = seeded_asks(&mut r, &mut number);
            lead.judge(&asks);
            f.judge(&asks);
            assert_eq!(f.now(), lead.now(), "seed {seed}, step {step}: the answers that go at once");
        }
        let (a, b) = (lead.seal(clock), f.seal(clock));
        assert_eq!(a.is_empty(), b.is_empty(), "seed {seed}: both seal records, or neither");
        if !a.is_empty() {
            let (a, b) = (read(&a, &mut Keys::new()).unwrap(), read(&b, &mut Keys::new()).unwrap());
            let (ha, hb) = (a.head(), b.head());
            assert_eq!((ha.term, hb.term), (3, 4));
            assert_eq!((hb.base, hb.time, b.count()), (ha.base, ha.time, a.count()), "seed {seed}: the head");
            assert_eq!(b.records_bytes(), a.records_bytes(), "seed {seed}: the records");
        }
        assert_eq!(end(&f), end(&lead), "seed {seed}: the log end after the same asks");
    }
}

/// A bare mark in the tail folds at a gain as any record does (the
/// deriver's design, 2.9): the new leader's log end is the old one's, a
/// copy of the bare mark waits on its kept answer, the next batch starts
/// past it, and both entries applied leave the tables a follower's apply
/// from bytes leaves.
#[test]
fn a_gain_folds_a_bare_mark_in_the_tail() {
    let mut lead = T::new(&OPTS, 3);
    lead.judge(&[set("a", &[], Value::Int(1), 1), bare(1, 255, 0), set("b", &[], Value::Int(2), 2)]);
    lead.seal_append(7);
    let mut f = T::follower(&OPTS);
    f.log.clone_from(&lead.log);
    f.gain(4, &lead.tail());
    assert_eq!(end(&f), end(&lead), "the log end the gain built");
    f.judge(&[bare(1, 255, 0).copy(1), bare(1, 2 * 256 + 255, 255)]);
    assert!(f.now().is_empty(), "the copy waits on its kept answer");
    assert_eq!(f.waiting(), [(255, 1, 0, None, None, false), (2 * 256 + 255, 0, 0, None, None, false)]);
    let data = f.seal(9);
    assert_eq!(read(&data, &mut Keys::new()).unwrap().head().base, 4, "past the three records folded");
    f.append(2, data);
    assert_eq!(f.commit(2).len(), 2, "both answers go at the commit");
    f.apply(1);
    f.apply(2);
    let mut g = T::follower(&OPTS);
    g.log.clone_from(&f.log);
    g.commit(2);
    g.apply(1);
    g.apply(2);
    assert_eq!(table(&f), table(&g), "from rows as from bytes");
    assert!(table(&f).contains(&TableItem::Mark { slot: 1, stream: DERIVER, mark: 2 * 256 + 255 }));
}

/// A drop after an appended batch that holds a bare mark folds it again
/// from the tail: the next batch sealed starts past it, and the appended
/// entry applies from the rows the fold gave, as a follower's from bytes.
#[test]
fn a_drop_folds_a_bare_mark_appended_before_it() {
    let mut lead = T::new(&OPTS, 3);
    lead.judge(&[bare(0, 255, 0), set("a", &[], Value::Int(1), 1)]);
    lead.seal_append(7);
    lead.judge(&[set("b", &[], Value::Int(2), 2)]);
    let dropped = lead.seal(8);
    assert!(!dropped.is_empty());
    assert_eq!(lead.drop_batch(None), [(2, 0, NO_LEADER, None, None, false)]);
    lead.judge(&[set("b", &[], Value::Int(2), 2).copy(1), bare(0, 2 * 256 + 255, 255)]);
    let data = lead.seal(9);
    assert_eq!(read(&data, &mut Keys::new()).unwrap().head().base, 3, "past the two records appended");
    lead.append(2, data);
    lead.commit(2);
    lead.apply(1);
    lead.apply(2);
    let mut g = T::follower(&OPTS);
    g.log.clone_from(&lead.log);
    g.commit(2);
    g.apply(1);
    g.apply(2);
    assert_eq!(table(&lead), table(&g), "from rows as from bytes");
    assert!(table(&g).contains(&TableItem::Mark { slot: 0, stream: DERIVER, mark: 2 * 256 + 255 }));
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
    let mut old = T::new(&OPTS, 1);
    old.judge(&[set("x", &[], obj(&[("a", Value::Int(1))]), 1)]);
    old.seal_append(1);
    old.judge(&[set("x", &["a"], Value::Int(2), 2)]);
    old.seal_append(2);
    let mut t = T::follower(&OPTS);
    t.gain(2, &old.log);
    t.log.clone_from(&old.log);
    let x = |t: &T| -> Vec<(u64, bool, bool)> {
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
    t.judge(&[set("x", &["b"], Value::Int(3), 3).guard(2)]);
    assert_eq!(t.waiting(), [done(3, 0, 3)]);
    t.seal_append(3);
    assert_eq!(t.commit(3), [done(3, 0, 3)]);
    assert_eq!(t.apply(1), 1);
    assert_eq!(x(&t), [(3, true, false)], "the place took the overlay's log end, the judge's");
    assert_eq!(t.apply(2), 1);
    assert_eq!(x(&t), [(3, true, false)], "an apply below the log end leaves it");
    assert_eq!(t.apply(3), 1);
    assert_eq!(x(&t), [(3, true, false)]);
    let mut f = T::follower(&OPTS);
    f.log.clone_from(&t.log);
    f.commit(3);
    for i in 1..=3 {
        f.apply(i);
    }
    let want = enc(&obj(&[("a", Value::Int(2)), ("b", Value::Int(3))]));
    let got = rows(&t);
    assert_eq!((got.len(), got[0].1, &got[0].2), (1, 3, &want));
    assert_eq!(got, rows(&f));
    assert_eq!(table(&t), table(&f));
}

/// E9: every answer waiting goes as `unknown`, in the order judged: a
/// record's in a batch appended, a rest on that batch, a record's in the
/// open batch and a repeat's. The log end is then the applied state: its
/// rows a follower's that applied what this copy applied, and its slots,
/// streams and time the applied tables. The overlay's keys left the key
/// index, the open batch is empty, and a seal panics, since the term went.
#[test]
fn a_loss_answers_every_answer_waiting_unknown_in_the_order_judged() {
    let mut t = T::new(&OPTS, 1);
    t.judge(&[set("x", &[], obj(&[("a", Value::Int(1))]), 1), set("y", &[], Value::Int(2), 2)]);
    t.seal_append(1);
    assert_eq!(t.commit(1), [done(1, 0, 1), done(2, 0, 2)]);
    assert_eq!(t.apply(1), 2);
    t.judge(&[set("x", &["a"], Value::Int(3), 3)]);
    t.seal_append(2);
    t.judge(&[set("y", &[], Value::Int(4), 1).stream(2).before(0).guard(9)]);
    t.judge(&[set("z", &[], Value::Int(5), 4)]);
    t.judge(&[set("x", &[], Value::Int(0), 3).copy(1).before(0)]);
    let waiting = t.waiting();
    assert_eq!(waiting.len(), 4);
    assert_eq!(waiting[0], done(3, 0, 3));
    assert_eq!((waiting[1].0, waiting[1].2), (1, CONFLICT));
    assert_eq!((waiting[2], waiting[3]), (done(4, 0, 4), done(3, 1, 3)));
    let want: Vec<Said> = waiting.iter().map(|w| refused(*w, UNKNOWN)).collect();
    assert_eq!(t.lose(), want);
    assert_eq!(t.waiting(), []);
    assert_eq!(t.g.open().1, 0, "the open batch's records went");
    assert_eq!(t.g.key_index().len(), 2, "the overlay's key left the key index");
    let mut f = T::follower(&OPTS);
    f.log.clone_from(&t.log);
    f.commit(1);
    f.apply(1);
    assert_eq!(end_rows(&t), end_rows(&f), "the log end of rows is the applied state");
    assert_eq!(end_tables(&t), table(&t), "the log end of slots, streams and time is the applied tables");
    // The mark at the log end is the applied one again, 2.
    t.judge(&[set("w", &[], Value::Int(6), 3)]);
    assert_eq!(t.waiting(), [done(3, 0, 3)]);
    let text = panic_text(|| t.g.step(&mut t.c, Input::Seal { clock: 9 }, &mut t.fx));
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
    let mut old = T::new(&OPTS, 1);
    old.judge(&[set("x", &[], obj(&[("a", Value::Int(1))]), 1)]);
    old.seal_append(1);
    old.commit(1);
    old.apply(1);
    old.judge(&[set("x", &["a"], Value::Int(2), 2), set("y", &[], Value::Int(3), 3)]);
    old.seal_append(2);
    old.lose();
    let mut new = T::follower(&OPTS);
    new.log.push(old.log[0].clone());
    new.commit(1);
    new.apply(1);
    new.gain(2, &[]);
    new.judge(&[set("w", &[], Value::Int(9), 1).stream(3).before(0)]);
    new.seal_append(2);
    new.commit(2);
    new.apply(2);
    old.log[1] = new.log[1].clone();
    old.commit(2);
    assert_eq!(old.apply(2), 1);
    assert_eq!(rows(&old), rows(&new));
    assert_eq!(table(&old), table(&new));
}

/// `row-store.9`'s site at the loss: every tail row and batch row goes, so
/// an apply between the loss and the next gain finds no row of the term
/// lost, even for an entry this copy appended, and pops none. With the
/// `tally` feature the apply touches no tail row and no batch row. It runs
/// with every rule on, so it pins the site's code, not its marker: a loss
/// that kept the rows of the batches appended turns no event table red,
/// since the apply's own check of the term still applies such an entry
/// from its bytes, and this count is the one test that sees the apply pop
/// them. The marker bites in the runner's test of step B7's markers, where
/// E9's and E10's tables go red only through it (DESIGN 4.1, gate 10).
#[cfg(feature = "tally")]
#[test]
fn a_loss_leaves_no_row_for_an_apply_before_the_next_gain() {
    let mut t = T::new(&OPTS, 1);
    t.judge(&[set("x", &[], Value::Int(1), 1), set("y", &[], Value::Int(2), 2)]);
    t.seal_append(1);
    t.judge(&[set("x", &[], Value::Int(3), 3)]);
    t.seal_append(2);
    t.lose();
    t.commit(2);
    let before = t.g.tally();
    assert_eq!((t.apply(1), t.apply(2)), (2, 1));
    let after = t.g.tally();
    let touched = (after.touched.tail - before.touched.tail, after.touched.batches - before.touched.batches);
    assert_eq!(touched, (0, 0), "the apply after a loss pops no tail row and no batch row");
    assert_eq!(after.from_parts, before.from_parts, "and applies both entries from their bytes");
}

/// Set in the copy of this test binary that
/// `row_store_9_switched_off_bites_on_an_entry_after_a_new_leaders_empty_one`
/// runs.
#[cfg(feature = "switch")]
const COPY: &str = "KERNEL_LEAD_TEST_COPY";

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
    let mut old = T::new(&OPTS, 1);
    old.judge(&[set("x", &[], obj(&[("a", Value::Int(1))]), 1)]);
    old.seal_append(1);
    old.commit(1);
    old.apply(1);
    old.judge(&[set("x", &["a"], Value::Int(2), 2)]);
    old.seal_append(2);
    old.judge(&[set("y", &[], Value::Int(3), 3)]);
    old.seal_append(3);
    // Made before the switch, since making a group switches every rule on.
    let mut new = T::follower(&OPTS);
    #[cfg(feature = "switch")]
    if std::env::var_os(COPY).is_some() {
        rule::switch_off("row-store.9");
    }
    old.lose();
    new.log.push(old.log[0].clone());
    new.commit(1);
    new.apply(1);
    new.gain(2, &[]);
    new.log.push((2, 2, Vec::new()));
    new.judge(&[set("w", &[], Value::Int(9), 1).stream(3).before(0)]);
    new.seal_append(3);
    new.commit(3);
    new.apply(2);
    new.apply(3);
    old.log[1] = new.log[1].clone();
    old.log[2] = new.log[2].clone();
    old.commit(3);
    old.apply(2);
    assert_eq!(old.apply(3), 1);
    assert_eq!(rows(&old), rows(&new));
    assert_eq!(table(&old), table(&new));
}

#[cfg(feature = "switch")]
#[test]
fn row_store_9_switched_off_bites_on_an_entry_after_a_new_leaders_empty_one() {
    // The test above, run in a copy of this binary with `row-store.9` off,
    // must go red: the regression test of the apply letting the tail go at
    // an empty entry (DESIGN 7.2, "T4 under its bar at stage B").
    if std::env::var_os(COPY).is_some() {
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "an_entry_after_a_new_leaders_empty_one_applies_from_its_bytes", "--test-threads", "1"])
        .env(COPY, "1")
        .env_remove("RULE_OFF")
        .env_remove("RULE_HIT_FILE")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(!out.status.success() && text.contains(" 1 failed;"), "the copy with row-store.9 off:\n{text}");
}

/// E9 then E8: a copy that lost and gains again builds the log end a new
/// copy builds from the same applied state and tail.
#[test]
fn a_copy_that_lost_gains_again_as_a_new_copy_does() {
    let mut t = T::new(&OPTS, 1);
    t.judge(&[set("x", &[], obj(&[("a", Value::Int(1))]), 1), set("y", &[], Value::Int(2), 2)]);
    t.seal_append(1);
    t.commit(1);
    t.apply(1);
    t.judge(&[set("x", &["a"], Value::Int(3), 3), set("z", &[], Value::Int(4), 4)]);
    t.seal_append(2);
    t.judge(&[set("x", &["b"], Value::Int(5), 5)]);
    t.seal_append(3);
    t.judge(&[set("y", &[], Value::Int(6), 6)]);
    t.lose();
    t.commit(2);
    let tail = t.tail();
    t.gain(2, &tail);
    let mut f = T::follower(&OPTS);
    f.log.clone_from(&t.log);
    f.commit(2);
    f.apply(1);
    f.gain(2, &tail);
    assert_eq!(end(&t), end(&f));
    // The kept answers name entries 2 and 3, and the next batch starts
    // after their records.
    t.judge(&[set("w", &[], Value::Int(7), 6)]);
    let data = t.seal(9);
    let b = read(&data, &mut Keys::new()).unwrap();
    assert_eq!(b.head().base, 6);
}

/// What a loss or a drop reached, as PK7 counts it: the places read and
/// the places written, each counted inside the one way to it, whoever
/// reaches it (`Chunks::reads`, `Chunks::writes`); the streams the stream
/// table handed out and the slots whose sequences were read or written,
/// each counted inside its table; and the tail rows the reset walked.
#[cfg(feature = "tally")]
fn reached(t: &T) -> [u64; 5] {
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
    let mut t = T::new(&GroupOpts { slots: 64, held: (0, 64), ..OPTS }, 1);
    let keys: Vec<String> = (0..300).map(|i| format!("k{i}")).collect();
    let asks: Vec<A> = keys.iter().zip(10u64..).map(|(k, s)| set(k, &[], Value::Int(1), 1).stream(s)).collect();
    t.judge(&asks);
    t.seal_append(1);
    t.commit(1);
    t.apply(1);
    t.judge(&[set("k1", &[], Value::Int(2), 1), set("new", &[], Value::Int(3), 2)]);
    t.seal_append(2);
    t.judge(&[set("k2", &[], Value::Int(4), 3), set("other", &[], Value::Int(5), 4)]);
    let was = reached(&t);
    t.lose();
    let what = "a loss: no place read, places k1 and k2 written, and the stream and slot of each of four tail rows";
    assert_eq!(since(was, reached(&t)), [0, 2, 4, 4, 4], "{what}");
    // A drop puts back what its tail names, then folds the tail again.
    let tail = t.tail();
    t.gain(2, &tail);
    t.judge(&[set("k3", &[], Value::Int(6), 3)]);
    t.seal(9);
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
        let mut t = T::new(&OPTS, 1);
        t.judge(&[set("x", &[], obj(&[("a", Value::Int(1))]), 1)]);
        t.seal_append(1);
        t.judge(&[set("y", &[], Value::Int(2), 2)]);
        t.seal_append(2);
        t.judge(&[set("x", &["a"], Value::Int(3), 3), set("z", &[], Value::Int(4), 4)]);
        let dropped = t.seal(3);
        assert!(!dropped.is_empty());
        t.judge(&[set("x", &[], Value::Int(0), 2).copy(1).before(0)]);
        t.judge(&[set("y", &[], Value::Int(5), 1).stream(2).before(0).guard(9)]);
        t.judge(&[set("w", &[], Value::Int(6), 5)]);
        let waiting = t.waiting();
        assert_eq!(waiting.len(), 7);
        let code = if target.is_some() { MOVED } else { NO_LEADER };
        let gone = t.drop_batch(target);
        let want: Vec<Said> = [2, 3, 5, 6].iter().map(|&i| refused(waiting[i], code)).collect();
        assert_eq!(gone, want, "target {target:?}");
        assert!(t.fx.answers.iter().all(|a| a.server == target), "each names the transfer's target");
        assert_eq!(t.waiting(), [waiting[0], waiting[1], waiting[4]], "the answers on entries 1 and 2 wait on");
        assert_eq!(t.g.open().1, 0, "the record judged after the seal went with the batch");
        assert_eq!(t.commit(1), [done(1, 0, 1)]);
        assert_eq!(t.commit(2), [done(2, 0, 2), done(2, 1, 2)]);
        let mut f = T::follower(&OPTS);
        f.log.clone_from(&t.log);
        f.commit(2);
        let tail = f.tail();
        f.gain(1, &tail);
        assert_eq!(end(&t), end(&f), "target {target:?}: the log end a gain builds");
        t.judge(&[set("w", &[], Value::Int(6), 3)]);
        let data = t.seal(4);
        let b = read(&data, &mut Keys::new()).unwrap();
        assert_eq!((b.head().base, b.count()), (3, 1), "the next batch starts after entries 1 and 2");
        // Entries 1 and 2 are of the term the copy leads in: it applies
        // them from the rows the fold gave, which make a follower's rows.
        for i in [1, 2] {
            assert_eq!(t.apply(i), f.apply(i), "target {target:?}: entry {i}'s notices");
        }
        assert_eq!(rows(&t), rows(&f), "target {target:?}: the rows applied");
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
    let mut t = T::new(&OPTS, 1);
    t.judge(&[set("x", &[], Value::Int(1), 1)]);
    t.seal_append(1);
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
    let mut old = T::new(&OPTS, 1);
    old.judge(&[set("x", &[], Value::Int(1), 1), set("y", &[], Value::Int(2), 2)]);
    old.seal_append(1);
    old.judge(&[set("x", &[], Value::Int(3), 3)]);
    old.seal_append(2);
    let mut f = T::follower(&OPTS);
    f.log.clone_from(&old.log);
    f.commit(1);
    f.apply(1);
    let was = (rows(&f), table(&f), end(&f));
    f.step(Input::Cut { from: 2 });
    assert_eq!((rows(&f), table(&f), end(&f)), was);
    assert_eq!(f.now(), []);
}

#[test]
fn a_gain_on_a_leader_a_gain_with_answers_waiting_and_a_loss_on_a_follower_panic() {
    let mut t = T::new(&OPTS, 1);
    let text = panic_text(|| t.g.step(&mut t.c, Input::Gained { term: 2, tail: &[] }, &mut t.fx));
    let want = "kernel: a gain of term 2 on a copy that leads in term Some(1); Input::Lost comes first";
    assert_eq!(text.as_deref(), Some(want));
    let mut t = T::follower(&OPTS);
    let text = panic_text(|| t.g.step(&mut t.c, Input::Lost, &mut t.fx));
    let want = "kernel: a loss on a copy that leads in no term; Input::Gained comes first";
    assert_eq!(text.as_deref(), Some(want));
    // The judge runs on any copy; a gain must not drop what it left.
    let mut t = T::follower(&OPTS);
    t.judge(&[set("x", &[], Value::Int(1), 1)]);
    let text = panic_text(|| t.g.step(&mut t.c, Input::Gained { term: 1, tail: &[] }, &mut t.fx));
    let want = "kernel: a gain of term 1 while answers wait on records judged before it; a copy judges in the term \
                it leads in";
    assert_eq!(text.as_deref(), Some(want));
}
