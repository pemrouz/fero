//! The seal, the tail and the apply from tail rows (DESIGN 2.4, 2.5, 2.6;
//! the leader-path page's E5, E6 and E7), as step B6 builds them, through
//! the door:
//!
//! - the seal: no batch from no record; a batch that reads strictly, with
//!   this group's head, the term this copy leads in, the base offset at the
//!   log end and the count, its writer time never back, its checksum one
//!   pass over the rest, and its bytes those `wire`'s own writers give for
//!   the same records; `wire`'s golden `batch-three` written by the judge
//!   and the seal; a seal on a copy that leads in no term panics;
//! - the append: the newest batch takes its entry's index, and a kept
//!   answer names that index from then on; with no batch waiting it panics;
//! - the commit: the answers of the records committed go, then the rests
//!   now due, all in the order judged;
//! - a rest (2.5): on the open batch if it holds records, else on the
//!   newest batch not yet committed, else at once; a repeat waits on its
//!   kept answer's batch;
//! - the apply from tail rows: a key moves out of the overlay to its
//!   place, and a field write judged before the key's first whole set
//!   applied finds that place; on seeded steps, a leader's apply from its
//!   tail rows and a follower's from the same entries' bytes give the same
//!   rows, tables and notices, the tables as sets, since each copy lists a
//!   stream where it first found it;
//! - with the `tally` feature, CP4: the leader's apply of its own entry
//!   hashes no key and reads no record; and CP9: in steady state a record
//!   touches six tables and a batch two more, and writes outside the batch
//!   its value's bytes and a part that grows with nothing; with a take each
//!   step, a record whose row is new to its window also saves a copy of
//!   the row, a seventh table, and nothing more.

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use kernel::judge::CONFLICT;
use kernel::{Answer, Chunks, Effects, EndItem, Entry, Group, GroupOpts, Input, Reply, TableItem};
use wire::ask::{put_ask_write, Guard};
use wire::batch::{begin, read, seal, Head};
use wire::change::{Step, Type};
use wire::crc::crc32;
use wire::record::{put_change_record, Numbers};
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Refused, Version};

mod common;
use common::group;

const OPTS: GroupOpts =
    GroupOpts { resource: [5; 16], group: 3, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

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

fn text(s: &str) -> Value {
    Value::Text(s.to_string())
}

/// One ask: its row key's steps, its field path, the value set or none for
/// a remove, its version guard's sequence, its stream and numbers, and its
/// copy.
#[derive(Clone, Debug)]
struct A {
    rows: Vec<&'static str>,
    path: Vec<&'static str>,
    value: Option<Value>,
    guard: Option<u64>,
    stream: u64,
    number: u64,
    before: u64,
    floor: u64,
    copy: u64,
}

/// A write of `value` to the row `["p", row]` at `path`, numbered `number`
/// in stream 1 right after `number - 1`.
fn set(row: &'static str, path: &[&'static str], value: Value, number: u64) -> A {
    A {
        rows: vec!["p", row],
        path: path.to_vec(),
        value: Some(value),
        guard: None,
        stream: 1,
        number,
        before: number - 1,
        floor: 0,
        copy: 0,
    }
}

/// A remove of the row `["p", row]` at `path`, numbered `number`.
fn remove(row: &'static str, path: &[&'static str], number: u64) -> A {
    A { value: None, ..set(row, path, Value::Null, number) }
}

impl A {
    fn rows(self, rows: &[&'static str]) -> A {
        A { rows: rows.to_vec(), ..self }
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
    fn floor(self, floor: u64) -> A {
        A { floor, ..self }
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

fn conflict(number: u64, copy: u64, current: u64) -> Said {
    (number, copy, CONFLICT, None, Some(current), false)
}

/// One group on one copy, and the entries it sealed.
struct T {
    g: Group,
    c: Chunks,
    fx: Effects,
    term: u64,
    /// Each batch sealed, by its entry's index, until applied.
    entries: Vec<(u64, Vec<u8>)>,
}

impl T {
    /// A group made with `o` that leads in `term`.
    fn new(o: &GroupOpts, term: u64) -> T {
        let mut t = T { g: group(o), c: Chunks::new(), fx: Effects::new(), term, entries: Vec::new() };
        t.g.step(&mut t.c, Input::Gained { term, tail: &[] }, &mut t.fx);
        t
    }

    /// Gives `asks` through the door in one step.
    fn judge(&mut self, asks: &[A]) {
        let bytes: Vec<Vec<u8>> = asks.iter().map(A::write).collect();
        let mut keys = Keys::new();
        let list: Vec<kernel::Ask<'_>> = asks
            .iter()
            .zip(&bytes)
            .map(|(a, b)| {
                let write = Reader::new(b).ask_write(&mut keys).expect("a test's write reads strictly");
                let parts = wire::ask::AskParts {
                    stream: a.stream,
                    number: a.number,
                    floor: a.floor,
                    copy: a.copy,
                    before: a.before,
                    count: 1,
                    item: wire::ask::Item::Write(write),
                };
                kernel::Ask { reply: Reply { link: 3, tag: 4, ask: a.number, session: 1 }, parts }
            })
            .collect();
        self.g.step(&mut self.c, Input::Asks(&list), &mut self.fx);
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
        self.g.step(&mut self.c, Input::Seal { clock }, &mut self.fx);
        core::mem::take(&mut self.fx.batch)
    }

    /// The batch just sealed appended as entry `index` of this term.
    fn append(&mut self, index: u64, data: Vec<u8>) {
        self.g.step(&mut self.c, Input::Appended { index, term: self.term }, &mut self.fx);
        self.entries.push((index, data));
    }

    /// The open batch sealed with writer time `clock` and appended as entry
    /// `index`.
    fn seal_append(&mut self, index: u64, clock: u64) {
        let data = self.seal(clock);
        assert!(!data.is_empty(), "a test seals a batch that holds records");
        self.append(index, data);
    }

    /// Entries up to `index` committed: the answers that go.
    fn commit(&mut self, index: u64) -> Vec<Said> {
        self.g.step(&mut self.c, Input::Committed { index }, &mut self.fx);
        self.now()
    }

    /// The entry at `index`, sealed here, applied: the notices it made.
    fn apply(&mut self, index: u64) -> u32 {
        let k = self.entries.iter().position(|e| e.0 == index).expect("a test applies an entry it sealed");
        let (_, data) = self.entries.remove(k);
        self.g.step(&mut self.c, Input::Apply(Entry { index, term: self.term, data: &data }), &mut self.fx);
        self.fx.made
    }

    /// Each kept answer at the log end: its number and the index it names.
    fn kept(&self) -> Vec<(u64, u64)> {
        let mut out = Vec::new();
        self.g.log_end(&self.c, &mut |e| {
            if let EndItem::Kept { number, index, .. } = e {
                out.push((number, index));
            }
        });
        out
    }
}

/// Every row there: its key, its version's sequence and its value's bytes.
fn rows(g: &Group, c: &Chunks) -> Vec<(Vec<u8>, u64, Vec<u8>)> {
    let mut out = Vec::new();
    g.rows(c, &mut |k, v, b| out.push((k.to_vec(), v.seq(), b.to_vec())));
    out
}

/// The applied tables, in the order the group gives them.
fn table_as_given(g: &Group) -> Vec<TableItem> {
    let mut out = Vec::new();
    g.table(&mut |t| out.push(t));
    out
}

/// The applied tables as a set: sorted, since each stream comes in the
/// order its copy first found it, at the judge on a leader and at the
/// apply on a follower. Each item names its slot and stream, so sorting
/// loses nothing else.
fn table(g: &Group) -> Vec<TableItem> {
    let mut out = table_as_given(g);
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

#[test]
fn a_seal_of_no_record_gives_no_batch_and_moves_no_time() {
    let mut t = T::new(&OPTS, 1);
    assert!(t.seal(500).is_empty());
    let mut time = None;
    t.g.log_end(&t.c, &mut |e| {
        if let EndItem::Time(x) = e {
            time = Some(x);
        }
    });
    assert_eq!(time, Some(0), "a seal of nothing stamps no time");
    // And a step later the next batch still starts at offset 1.
    t.judge(&[set("x", &[], Value::Int(1), 1)]);
    let data = t.seal(600);
    let b = read(&data, &mut Keys::new()).expect("the batch reads strictly");
    assert_eq!((b.head().base, b.count()), (1, 1));
}

#[test]
fn a_seal_on_a_copy_that_leads_in_no_term_panics() {
    let mut g = group(&OPTS);
    let (mut c, mut fx) = (Chunks::new(), Effects::new());
    let a = set("x", &[], Value::Int(1), 1);
    let bytes = a.write();
    let write = Reader::new(&bytes).ask_write(&mut Keys::new()).unwrap();
    let parts = wire::ask::AskParts {
        stream: 1,
        number: 1,
        floor: 0,
        copy: 0,
        before: 0,
        count: 1,
        item: wire::ask::Item::Write(write),
    };
    let ask = kernel::Ask { reply: Reply { link: 1, tag: 1, ask: 1, session: 1 }, parts };
    g.step(&mut c, Input::Asks(&[ask]), &mut fx);
    let text = panic_text(|| g.step(&mut c, Input::Seal { clock: 1 }, &mut fx));
    let want = "kernel: a seal on a copy that leads in no term; Input::Gained gives the term first";
    assert_eq!(text.as_deref(), Some(want));
}

/// The batch's bytes, record by record, as `wire`'s own writers give them
/// for the asks' changes, with the head given.
fn by_wire(asks: &[A], first_seq: u64, head: &Head) -> Vec<u8> {
    let mut out = Vec::new();
    begin(&mut out);
    for (a, seq) in asks.iter().zip(first_seq..) {
        let bytes = a.write();
        let w = Reader::new(&bytes).ask_write(&mut Keys::new()).unwrap();
        let n = Numbers { stream: a.stream, number: a.number, floor: a.floor };
        put_change_record(&mut out, seq, &n, &w.change);
    }
    seal(&mut out, head, u32::try_from(asks.len()).unwrap()).unwrap();
    out
}

#[test]
fn a_sealed_batch_reads_strictly_and_is_what_wires_writers_give() {
    let mut t = T::new(&OPTS, 4);
    let asks = [
        set("x", &[], obj(&[("a", Value::Int(1))]), 1),
        set("y", &[], text("why"), 2).floor(1),
        set("x", &["a"], Value::Int(2), 3),
    ];
    t.judge(&asks);
    let data = t.seal(1_000);
    let head = Head { resource: OPTS.resource, group: OPTS.group, term: 4, base: 1, time: 1_000 };
    assert_eq!(data, by_wire(&asks, 1, &head), "the kernel's batch is the bytes wire's writers give");
    let b = read(&data, &mut Keys::new()).expect("the batch reads strictly");
    assert_eq!((b.head(), b.count()), (head, 3));
    let seqs: Vec<u64> = b.records().map(|r| r.seq).collect();
    assert_eq!(seqs, [1, 2, 3], "one partition, one slot: its sequence counts up");
    // The checksum is one pass over all the bytes before it.
    let (body, crc) = data.split_at(data.len() - 4);
    assert_eq!(crc, crc32(body).to_le_bytes());
    for at in [30, 60, data.len() - 9] {
        let mut bad = data.clone();
        bad[at] ^= 1;
        assert_eq!(read(&bad, &mut Keys::new()).err(), Some(Refused::BadCrc), "byte {at} changed");
    }
    // The next batch starts at the log end; a clock that went back stamps
    // the last time again (`writer-time.3`).
    t.append(1, data);
    let next = [set("z", &[], Value::Int(5), 4)];
    t.judge(&next);
    let data = t.seal(900);
    let head = Head { base: 4, time: 1_000, ..head };
    assert_eq!(data, by_wire(&next, 4, &head), "a clock behind the last time stamps the last time");
    t.append(2, data);
    t.judge(&[set("z", &[], Value::Int(6), 5)]);
    let data = t.seal(1_001);
    assert_eq!(read(&data, &mut Keys::new()).unwrap().head().time, 1_001, "a clock ahead is stamped as given");
}

/// The bytes of one of `wire`'s golden files: each line's hex before its
/// comment, the first line, its meaning, left out.
fn golden(name: &str) -> Vec<u8> {
    let path = format!("{}/../wire/golden/{name}.txt", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(path).unwrap();
    let mut out = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('=')) {
        let hex = line.split('#').next().unwrap();
        out.extend(hex.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()));
    }
    out
}

/// `wire`'s golden `batch-three`, made by hand from SHAPES, is what the
/// judge and the seal write for its three records: a field write, a
/// resend's `conflict` logged as an outcome, and a field remove, on one
/// slot's sequences 5 to 7, sealed by group 1 of the zero resource in term
/// 2 at offset 5.
#[test]
fn the_judge_and_the_seal_write_wires_golden_batch_three() {
    let o = GroupOpts { resource: [0; 16], group: 1, slots: 1, held: (0, 1), key: kernel::index::Key::FIXED };
    let mut t = T::new(&o, 2);
    // Four records first, so the golden's take sequences 5 to 7 and start
    // at offset 5, with stream 9's mark at 2.
    t.judge(&[
        set("", &[], obj(&[("name", text("x"))]), 1).rows(&["u1"]).stream(9),
        set("", &[], obj(&[("x", Value::Int(1))]), 2).rows(&["eu", "u1"]).stream(9),
        set("a", &[], Value::Int(1), 1).stream(8),
        set("b", &[], Value::Int(1), 2).stream(8),
    ]);
    t.seal_append(1, 1);
    t.judge(&[
        set("", &["name"], text("ab"), 3).rows(&["u1"]).stream(9).floor(2),
        set("", &[], Value::Int(0), 4).rows(&["u1"]).stream(9).floor(4).guard(1).copy(1),
        remove("", &["x"], 5).rows(&["eu", "u1"]).stream(9).floor(1),
    ]);
    let data = t.seal(1_700_000_000_000);
    assert_eq!(data, golden("batch-three"));
    // And it commits and applies from the judge's tail rows.
    t.append(2, data);
    let first = [done(1, 0, 1), done(2, 0, 2), done(1, 0, 3), done(2, 0, 4)];
    assert_eq!(t.commit(2), [&first[..], &[done(3, 0, 5), conflict(4, 1, 5), done(5, 0, 7)]].concat());
    assert_eq!((t.apply(1), t.apply(2)), (4, 2));
}

#[test]
fn appended_gives_the_newest_batch_its_index_and_with_none_waiting_panics() {
    let mut t = T::new(&OPTS, 1);
    let text = panic_text(|| t.g.step(&mut t.c, Input::Appended { index: 3, term: 1 }, &mut t.fx));
    let want = "kernel: entry 3 is appended, and no batch sealed here waits for its place in the log";
    assert_eq!(text.as_deref(), Some(want));
    let mut t = T::new(&OPTS, 1);
    t.judge(&[set("x", &[], Value::Int(1), 1)]);
    assert_eq!(t.kept(), [(1, 0)], "in the open batch, a kept answer names no entry");
    let data = t.seal(1);
    assert_eq!(t.kept(), [(1, 0)], "sealed and not appended, none either");
    t.append(7, data);
    assert_eq!(t.kept(), [(1, 7)], "appended, its entry's index");
    let text = panic_text(|| t.g.step(&mut t.c, Input::Appended { index: 8, term: 1 }, &mut t.fx));
    let want = "kernel: entry 8 is appended, and no batch sealed here waits for its place in the log";
    assert_eq!(text.as_deref(), Some(want), "a batch is appended once");
}

#[test]
fn a_commit_sends_its_batches_answers_in_the_order_judged() {
    let mut t = T::new(&OPTS, 1);
    t.judge(&[set("x", &[], Value::Int(1), 1), set("y", &[], Value::Int(2), 2)]);
    t.seal_append(2, 1);
    t.judge(&[set("z", &[], Value::Int(3), 3)]);
    t.seal_append(3, 2);
    t.judge(&[set("w", &[], Value::Int(4), 4)]);
    assert_eq!(t.waiting(), [done(1, 0, 1), done(2, 0, 2), done(3, 0, 3), done(4, 0, 4)]);
    assert_eq!(t.commit(1), [], "a commit below every batch sends nothing");
    assert_eq!(t.commit(2), [done(1, 0, 1), done(2, 0, 2)]);
    assert_eq!(t.waiting(), [done(3, 0, 3), done(4, 0, 4)]);
    assert_eq!(t.commit(2), [], "a commit given again sends nothing again");
    assert_eq!(t.commit(9), [done(3, 0, 3)], "the open batch is never committed");
    assert_eq!(t.waiting(), [done(4, 0, 4)]);
    assert_eq!(t.kept(), [(1, 2), (2, 2), (3, 3), (4, 0)]);
    // A commit given before its batch is appended sends at the append's
    // next commit, not at the append.
    t.seal_append(10, 3);
    assert_eq!(t.now(), []);
    assert_eq!(t.commit(10), [done(4, 0, 4)]);
}

/// 2.5's three cases for an answer with no record of its own, a first
/// send's refusal and a `skipped`: it rests on the open batch if that
/// holds records, else on the newest batch not yet committed, appended or
/// not, else it goes at once. Either way it goes after the answers judged
/// before it.
#[test]
fn a_rest_waits_on_the_open_batch_else_the_newest_batch_not_committed_else_goes_at_once() {
    // Numbers before 0: a first send's refusal leaves the mark where it
    // was, so no ask here is refused `gap`.
    let s = |row, number| set(row, &[], Value::Int(2), number).before(0);
    let mut t = T::new(&OPTS, 1);
    // The open batch holds a record.
    t.judge(&[s("x", 1), s("x", 2).guard(9)]);
    assert_eq!(t.now(), []);
    assert_eq!(t.waiting(), [done(1, 0, 1), conflict(2, 0, 1)]);
    t.seal_append(1, 1);
    // The middle case: nothing open, and the newest batch sealed and not
    // yet appended.
    t.judge(&[s("y", 3)]);
    let data = t.seal(2);
    t.judge(&[s("y", 4).guard(9)]);
    assert_eq!(t.now(), [], "the refusal rests on the sealed batch");
    assert_eq!(t.waiting(), [done(1, 0, 1), conflict(2, 0, 1), done(3, 0, 2), conflict(4, 0, 2)]);
    t.append(2, data);
    // The floor drops number 3's kept answer, so its repeat is `skipped`,
    // and rests on the newest batch, appended and not committed.
    t.judge(&[s("y", 5).floor(4)]);
    t.seal_append(3, 3);
    t.judge(&[s("y", 3).copy(1)]);
    assert_eq!(t.now(), []);
    let skipped = (3, 1, 0, None, None, true);
    // Each commit sends its batch's answers, then the rests on it, and
    // nothing that rests on a later batch.
    assert_eq!(t.commit(1), [done(1, 0, 1), conflict(2, 0, 1)]);
    assert_eq!(t.commit(2), [done(3, 0, 2), conflict(4, 0, 2)]);
    assert_eq!(t.commit(3), [done(5, 0, 3), skipped]);
    // Everything committed: a refusal goes at once.
    t.judge(&[s("y", 6).guard(9)]);
    assert_eq!(t.now(), [conflict(6, 0, 3)]);
    assert_eq!(t.waiting(), []);
}

/// Each batch takes its place in the log before the next is sealed.
#[test]
fn a_seal_while_the_last_batch_has_no_place_in_the_log_panics() {
    let mut t = T::new(&OPTS, 1);
    t.judge(&[set("x", &[], Value::Int(1), 1)]);
    t.seal(1);
    t.judge(&[set("x", &[], Value::Int(2), 2)]);
    let text = panic_text(|| t.g.step(&mut t.c, Input::Seal { clock: 2 }, &mut t.fx));
    let want = "kernel: a seal while the batch sealed before it waits for its place in the log; Input::Appended \
                comes first";
    assert_eq!(text.as_deref(), Some(want));
}

/// A repeat whose kept answer has not committed waits on what that answer
/// names: its batch, then its entry. Once committed, a repeat goes at once.
#[test]
fn a_repeat_waits_on_its_kept_answers_batch() {
    let mut t = T::new(&OPTS, 1);
    t.judge(&[set("x", &[], Value::Int(1), 1)]);
    t.judge(&[set("x", &[], Value::Int(1), 1).copy(1)]);
    assert_eq!(t.waiting(), [done(1, 0, 1), done(1, 1, 1)], "in the open batch");
    t.seal_append(1, 1);
    t.judge(&[set("x", &[], Value::Int(1), 1).copy(2)]);
    assert_eq!(t.now(), []);
    assert_eq!(t.waiting(), [done(1, 0, 1), done(1, 1, 1), done(1, 2, 1)], "appended, not committed");
    assert_eq!(t.commit(1), [done(1, 0, 1), done(1, 1, 1), done(1, 2, 1)]);
    t.judge(&[set("x", &[], Value::Int(1), 1).copy(3)]);
    assert_eq!(t.now(), [done(1, 3, 1)], "committed: at once");
    assert_eq!(t.apply(1), 1);
    t.judge(&[set("x", &[], Value::Int(1), 1).copy(4)]);
    assert_eq!(t.now(), [done(1, 4, 1)], "applied: at once, its answer named by the entry");
}

/// B5's fifth leftover: the apply from tail rows moves a key out of the
/// overlay to a place of its own, with the overlay's log-end facts, and a
/// field write the judge took on the key in the overlay, before the key's
/// first whole set applied, finds that place when it applies. In one batch
/// and across two.
#[test]
fn the_apply_from_tail_rows_moves_a_key_out_of_the_overlay() {
    for one_batch in [false, true] {
        let mut t = T::new(&OPTS, 1);
        t.judge(&[set("x", &[], obj(&[("a", Value::Int(1))]), 1)]);
        if !one_batch {
            t.seal_append(1, 1);
        }
        t.judge(&[set("x", &["a"], Value::Int(2), 2), set("x", &["b"], Value::Int(3), 3)]);
        let mut end = Vec::new();
        t.g.log_end(&t.c, &mut |e| {
            if let EndItem::Row { version, here, overlay, .. } = e {
                end.push((version.seq(), here, overlay));
            }
        });
        assert_eq!(end, [(3, true, true)], "judged, the key is in the overlay");
        if one_batch {
            t.seal_append(1, 1);
            t.commit(1);
            assert_eq!(t.apply(1), 3);
        } else {
            t.seal_append(2, 2);
            t.commit(2);
            assert_eq!(t.apply(1), 1, "the whole set alone");
            let mut end = Vec::new();
            t.g.log_end(&t.c, &mut |e| {
                if let EndItem::Row { version, here, overlay, .. } = e {
                    end.push((version.seq(), here, overlay));
                }
            });
            assert_eq!(end, [(3, true, false)], "the place took the overlay's log-end facts");
            assert_eq!(t.apply(2), 2, "the field writes found the place");
        }
        let want = enc(&obj(&[("a", Value::Int(2)), ("b", Value::Int(3))]));
        let got = rows(&t.g, &t.c);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].1, &got[0].2), (3, &want), "one batch: {one_batch}");
    }
}

/// A stream takes its place in a copy's stream table when that copy first
/// finds it: a leader at the judge, which finds the stream of every ask,
/// one refused with no record too, and a follower at the apply, at the
/// stream's first record. So a leader and a follower can list the same
/// streams in other orders, and their tables are compared as sets.
#[test]
fn a_leader_and_a_follower_can_list_the_same_streams_in_other_orders() {
    let mut lead = T::new(&OPTS, 1);
    // Stream 2's first send is refused with no record, then stream 3
    // writes, then stream 2.
    lead.judge(&[set("x", &[], Value::Int(1), 1).stream(2).before(0).guard(9)]);
    lead.judge(&[set("y", &[], Value::Int(2), 1).stream(3).before(0)]);
    lead.judge(&[set("x", &[], Value::Int(3), 2).stream(2).before(0)]);
    let data = lead.seal(1);
    lead.append(1, data.clone());
    lead.commit(1);
    assert_eq!(lead.apply(1), 2);
    let (mut follow, mut fc, mut ffx) = (group(&OPTS), Chunks::new(), Effects::new());
    follow.step(&mut fc, Input::Apply(Entry { index: 1, term: 1, data: &data }), &mut ffx);
    let marks = |t: &[TableItem]| -> Vec<u64> {
        t.iter().filter_map(|i| if let TableItem::Mark { stream, .. } = i { Some(*stream) } else { None }).collect()
    };
    assert_eq!(marks(&table_as_given(&lead.g)), [2, 3], "the leader found stream 2 first, at the judge");
    assert_eq!(marks(&table_as_given(&follow)), [3, 2], "the follower found stream 3 first, at the apply");
    assert_eq!(table(&lead.g), table(&follow), "as sets, the same tables");
    assert_eq!(rows(&lead.g, &lead.c), rows(&follow, &fc));
}

/// A small seeded source of numbers: a linear congruential step, so a
/// seed replays the same steps.
struct Seeded(u64);

impl Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

/// A seeded ask on one of a few keys in two partitions: whole sets, some
/// past a place's 88 bytes, field writes and removes, whole removes, stale
/// guards first sent and resent, and repeats.
fn seeded_ask(r: &mut Seeded, number: u64) -> A {
    const ROWS: [&str; 5] = ["k0", "k1", "k2", "k3", "k4"];
    const PARTS: [&str; 2] = ["p", "q"];
    let row = ROWS[usize::try_from(r.below(5)).unwrap()];
    let part = PARTS[usize::try_from(r.below(2)).unwrap()];
    let field = ["a", "b"][usize::try_from(r.below(2)).unwrap()];
    let a = match r.below(10) {
        0..=2 => {
            let long = r.below(3) == 0;
            let filler =
                if long { "a value long enough to put the row past its place's eighty-eight bytes" } else { "s" };
            set(row, &[], obj(&[("a", Value::Int(1)), ("f", text(filler))]), number)
        }
        3..=4 => set(row, &[field], Value::Int(i32::try_from(r.below(100)).unwrap()), number),
        5 => remove(row, &[field], number),
        6 => remove(row, &[], number),
        7 => set(row, &[], Value::Int(7), number).guard(1 + r.below(3)).copy(r.below(2)),
        _ => set(row, &[field], Value::Int(8), number).guard(r.below(40)),
    };
    a.rows(&[part, row])
}

/// The finds of the key index and the stream table, and the slots the key
/// index's finds read (CP3).
#[cfg(feature = "tally")]
fn finds(t: &kernel::tally::Tally) -> (u64, u64, u64) {
    (t.index_finds, t.index_slots, t.stream_finds)
}

/// On seeded steps, a leader applies its own entries from its tail rows
/// and a follower, which never led, applies the same entries from their
/// bytes: after every apply both hold the same rows, the same tables and
/// the same notices, and the leader read no entry's records. With the
/// `tally` feature, neither the leader's commit nor its apply looks up a
/// key or a stream (CP3).
#[test]
fn the_apply_from_tail_rows_gives_what_the_apply_from_bytes_gives() {
    for seed in 1..=40 {
        let mut r = Seeded(seed);
        let mut lead = T::new(&OPTS, 3);
        let mut follow = group(&OPTS);
        let (mut fc, mut ffx) = (Chunks::new(), Effects::new());
        let (mut number, mut index, mut committed, mut applied) = (0u64, 0u64, 0u64, 0u64);
        let mut appended = Vec::new();
        for _ in 0..60 {
            let n = 1 + r.below(4);
            let mut asks = Vec::new();
            for _ in 0..n {
                // A repeat now and then, of a number already judged.
                if number > 0 && r.below(8) == 0 {
                    asks.push(set("k0", &[], Value::Int(0), 1 + r.below(number)).copy(1).before(0));
                    continue;
                }
                number += 1;
                asks.push(seeded_ask(&mut r, number));
            }
            lead.judge(&asks);
            if r.below(2) == 0 {
                let data = lead.seal(index);
                if !data.is_empty() {
                    index += 1;
                    appended.push((index, data.clone()));
                    lead.append(index, data);
                }
            }
            if r.below(2) == 0 && committed < index {
                committed += 1 + r.below(index - committed);
                #[cfg(feature = "tally")]
                let before = finds(&lead.g.tally());
                lead.commit(committed);
                // CP3: a commit looks up no key and no stream.
                #[cfg(feature = "tally")]
                assert_eq!(finds(&lead.g.tally()), before, "seed {seed}, commit {committed}: CP3");
            }
            while applied < committed && r.below(3) != 0 {
                applied += 1;
                let at = format!("seed {seed}, entry {applied}");
                #[cfg(feature = "tally")]
                let before = lead.g.tally();
                let made = lead.apply(applied);
                // CP4: the leader applies its own entry from its tail rows,
                // and hashes no key and reads no record there, counted
                // inside the kernel's one hash and its one read of a batch.
                #[cfg(feature = "tally")]
                {
                    let after = lead.g.tally();
                    let got = (
                        after.from_parts - before.from_parts,
                        after.hashes - before.hashes,
                        after.apply_reads - before.apply_reads,
                    );
                    assert_eq!(got, (1, 0, 0), "{at}: CP4");
                    // CP3: the judge's one probe of each table was the
                    // record's last; its apply finds its key and its stream
                    // by the tail row, with no find and no slot read.
                    assert_eq!(finds(&after), finds(&before), "{at}: CP3");
                }
                let data = &appended[usize::try_from(applied - 1).unwrap()].1;
                let e = Entry { index: applied, term: 3, data };
                follow.step(&mut fc, Input::Apply(e), &mut ffx);
                assert_eq!(made, ffx.made, "{at}: the notices made");
                assert_eq!(rows(&lead.g, &lead.c), rows(&follow, &fc), "{at}: the rows");
                assert_eq!(table(&lead.g), table(&follow), "{at}: the tables");
                #[cfg(feature = "tally")]
                assert_eq!(lead.g.window(), follow.window(), "{at}: the window of notices");
            }
        }
        #[cfg(feature = "tally")]
        {
            let (l, f) = (lead.g.tally(), follow.tally());
            assert_eq!((l.from_parts, l.apply_reads), (applied, 0), "seed {seed}: CP4");
            assert_eq!((f.from_parts, f.earlier_from_bytes), (0, 0), "seed {seed}: a follower leads in no term");
            assert!(f.apply_reads >= applied, "seed {seed}: the follower read each entry's records");
        }
    }
}

/// With the `tally` feature: CP4 and CP9.
#[cfg(feature = "tally")]
mod counted {
    use super::*;
    use kernel::tally::Touched;

    /// CP4: the leader's apply of its own entry hashes no key and reads no
    /// record, counted inside the key index's hash and the apply's read of
    /// a batch: the judge's warming hashed each ask's key, and the apply
    /// adds none. Its records' bytes are read only through its tail rows'
    /// spans: an entry whose checksum changed in the log applies as if it
    /// had not, where a follower's read refuses it.
    #[test]
    fn cp4_the_leaders_apply_of_its_own_entry_hashes_no_key_and_reads_no_record() {
        let mut t = T::new(&OPTS, 1);
        t.judge(&[set("x", &[], Value::Int(1), 1), set("y", &[], Value::Int(2), 2), set("x", &[], Value::Int(3), 3)]);
        let mut data = t.seal(1);
        let crc = data.len() - 1;
        data[crc] ^= 0xff;
        t.append(1, data.clone());
        t.commit(1);
        let before = t.g.tally();
        assert_eq!((before.hashes, before.apply_reads), (3, 0), "the warming hashed each ask's key");
        assert_eq!(t.apply(1), 3);
        let tl = t.g.tally();
        assert_eq!((tl.from_parts, tl.hashes - before.hashes, tl.apply_reads), (1, 0, 0));
        assert_eq!(finds(&tl), finds(&before), "CP3: the apply finds no key and no stream");
        let mut follow = group(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        let text = panic_text(|| follow.step(&mut c, Input::Apply(Entry { index: 1, term: 1, data: &data }), &mut fx));
        assert_eq!(text.as_deref(), Some("batch-checksum.1: entry 1 does not read as a batch: BadCrc"));
        data[crc] ^= 0xff;
        let mut follow = group(&OPTS);
        let mut c = Chunks::new();
        follow.step(&mut c, Input::Apply(Entry { index: 1, term: 1, data: &data }), &mut fx);
        let f = follow.tally();
        assert_eq!((f.from_parts, f.hashes, f.apply_reads), (0, 3, 3));
    }

    /// The leader's apply reaches a steady record's place once, to write
    /// it: the fold, the log end's meeting and the notice all work on the
    /// place in hand, and only a record that changed nothing reads its
    /// place for the version before it. Counted inside the two ways to a
    /// place, whoever calls them (PK7's counters).
    #[test]
    fn the_leaders_apply_reaches_a_steady_records_place_once() {
        let mut t = T::new(&OPTS, 1);
        t.judge(&[set("x", &[], Value::Int(1), 1), set("y", &[], Value::Int(2), 2)]);
        t.seal_append(1, 1);
        t.commit(1);
        t.apply(1);
        // Whole sets, a field write and a remove of rows that have places.
        t.judge(&[
            set("x", &[], obj(&[("a", Value::Int(3))]), 3),
            set("y", &[], Value::Int(4), 4),
            set("x", &["a"], Value::Int(5), 5),
            remove("y", &[], 6),
        ]);
        t.seal_append(2, 2);
        t.commit(2);
        let (reads, writes) = (t.c.reads(), t.c.writes());
        assert_eq!(t.apply(2), 4);
        assert_eq!((t.c.reads() - reads, t.c.writes() - writes), (0, 4), "places read and written by four records");
        // A remove of nothing changes no row: it reads its place once, for
        // the version its kept answer names, and writes none.
        t.judge(&[remove("y", &[], 7)]);
        t.seal_append(3, 3);
        t.commit(3);
        let (reads, writes) = (t.c.reads(), t.c.writes());
        assert_eq!(t.apply(3), 0);
        assert_eq!((t.c.reads() - reads, t.c.writes() - writes), (1, 0), "a remove of nothing");
        assert_eq!(rows(&t.g, &t.c).len(), 1);
    }

    /// What a run of steady records counted: the counts after less the
    /// counts before.
    fn less(a: Touched, b: Touched) -> Touched {
        Touched {
            index: a.index - b.index,
            places: a.places - b.places,
            overlay: a.overlay - b.overlay,
            big: a.big - b.big,
            streams: a.streams - b.streams,
            seqs: a.seqs - b.seqs,
            tail: a.tail - b.tail,
            rests: a.rests - b.rests,
            window: a.window - b.window,
            saved: a.saved - b.saved,
            batches: a.batches - b.batches,
            time: a.time - b.time,
            log: a.log - b.log,
            bytes: a.bytes - b.bytes,
        }
    }

    /// The shape of one run of steady records: how many known keys, each
    /// key's length, how many streams already noted, how many batches of
    /// four records, and the length of each value's text.
    struct Run {
        keys: u32,
        key_len: usize,
        streams: u64,
        batches: u64,
        value_len: usize,
    }

    /// The records a batch holds in a steady run.
    const PER: u64 = 4;

    /// The open batch judged, sealed, appended, committed and applied from
    /// its tail rows, as entry `index`; then, in CP9's second frame, taken,
    /// so the next round opens a new window.
    fn round(t: &mut T, asks: &[A], index: u64, take: bool) {
        t.judge(asks);
        t.seal_append(index, index);
        t.commit(index);
        t.apply(index);
        if take {
            t.g.step(&mut t.c, Input::Take, &mut t.fx);
        }
    }

    /// What one run of steady records counted.
    struct Counted {
        /// The touches of its batches: the counts after less the counts
        /// before.
        d: Touched,
        /// The bytes of the values its records set.
        values: u64,
        /// The rows first folded in their window, each of which saves a
        /// copy (DESIGN 2.3).
        copies: u64,
        /// Those rows' values as the last take left them, in bytes.
        old: u64,
    }

    /// One run: its keys made and its streams noted, then its batches of
    /// whole sets and same-length field writes on the known keys, the
    /// writer's floor moving with its numbers; with `take`, a take after
    /// each round, warming included. Keeps each row's value as the test
    /// knows it, so it can say which records save a copy and what the copy
    /// holds.
    fn steady(run: &Run, take: bool) -> Counted {
        let names: Vec<&'static str> =
            (0..run.keys).map(|k| &*Box::leak(format!("{k:0>width$}", width = run.key_len).into_boxed_str())).collect();
        let mut t = T::new(&OPTS, 1);
        let mut numbers = vec![0u64; usize::try_from(run.streams).unwrap()];
        let mut index = 0;
        let mut next = |s: u64| {
            let n = &mut numbers[usize::try_from(s).unwrap()];
            *n += 1;
            *n
        };
        let one = "v".repeat(run.value_len);
        let other = "w".repeat(run.value_len);
        let whole = |s: &str| obj(&[("a", text(s))]);
        // Each row's value, as the last fold left it, encoded. A row holds
        // one field, `a`, so a field write of `a` leaves `{a: value}`.
        let mut rows: Vec<Vec<u8>> = vec![enc(&whole(&one)); names.len()];
        // The warming: each key made, then each stream noted.
        for (k, name) in names.iter().enumerate() {
            let s = u64::try_from(k).unwrap() % run.streams;
            let n = next(s);
            index += 1;
            round(&mut t, &[set(name, &[], whole(&one), n).stream(s + 1)], index, take);
        }
        for s in 0..run.streams {
            let n = next(s);
            index += 1;
            round(&mut t, &[set(names[0], &[], whole(&one), n).stream(s + 1)], index, take);
        }
        let before = t.g.tally().touched;
        let (mut values, mut copies, mut old) = (0u64, 0u64, 0u64);
        let mut k = 0usize;
        for b in 0..run.batches {
            let mut asks = Vec::new();
            // The rows this round's window has folded so far.
            let mut folded: Vec<usize> = Vec::new();
            for j in 0..PER {
                let row = k % names.len();
                let s = u64::try_from(k).unwrap() % run.streams;
                k += 1;
                let n = next(s);
                let (path, value): (&[&'static str], Value) =
                    if (b + j) % 2 == 0 { (&[], whole(&other)) } else { (&["a"], text(&one)) };
                values += u64::try_from(enc(&value).len()).unwrap();
                // With a take each round, every row's last fold was in an
                // earlier window, so its first fold here saves a copy of it.
                // With none, the warming folded every row in the one window.
                if take && !folded.contains(&row) {
                    folded.push(row);
                    copies += 1;
                    old += u64::try_from(rows[row].len()).unwrap();
                }
                rows[row] = if path.is_empty() { enc(&value) } else { enc(&obj(&[("a", value.clone())])) };
                asks.push(set(names[row], path, value, n).stream(s + 1).floor(n.saturating_sub(4)));
            }
            index += 1;
            round(&mut t, &asks, index, take);
        }
        Counted { d: less(t.g.tally().touched, before), values, copies, old }
    }

    /// A saved copy's own bytes beside its value's: `size_of::<Saved>()`,
    /// which `window.rs`'s own test pins (DESIGN 5.5, CP9's second frame).
    const COPY: u64 = 32;

    /// CP9 (DESIGN 5.5), its first frame, with no take: in steady state a
    /// record touches six tables, the key index, the places, the stream
    /// table, the slot sequences, the tail rows and the window, and a batch
    /// two more, the batch rows and writer time; the overlay, the long rows,
    /// the rests and the saved copies not at all, since each key's first
    /// fold in the one window was its warming's. Outside the batch it
    /// writes its value's bytes once and a part that grows with nothing:
    /// not the key, the value, the rows held or the streams. That part's
    /// size is a reading, not a bar (7.2).
    ///
    /// Its second frame, with a take after each step, as the world and the
    /// bench run slice 1a: each record whose row is first folded in its
    /// window saves a copy of the row as the last take left it, so a record
    /// touches at most seven tables, the six and the saved copies, and
    /// writes outside the batch its value once and its row's old value
    /// once, beside the first frame's part and the copy's 32 bytes. The
    /// test wants the two frames' counts to differ by exactly the copies.
    #[test]
    #[allow(clippy::print_stdout)]
    fn cp9_a_steady_record_touches_six_tables_and_writes_its_value_and_a_fixed_part() {
        let runs = [
            Run { keys: 4, key_len: 2, streams: 1, batches: 6, value_len: 8 },
            Run { keys: 40, key_len: 30, streams: 7, batches: 10, value_len: 40 },
            Run { keys: 9, key_len: 12, streams: 3, batches: 3, value_len: 2 },
            // Two keys, so each window folds each row twice: with a take each
            // step, half the records save a copy.
            Run { keys: 2, key_len: 5, streams: 2, batches: 5, value_len: 16 },
        ];
        // A record's share of the bytes beside its value, as a fraction:
        // the bytes over the records, the batch's share counted in, since
        // every batch holds four.
        let mut part: Option<(u64, u64)> = None;
        let mut part_two: Option<(u64, u64)> = None;
        let mut first = None;
        for (k, run) in runs.iter().enumerate() {
            let one = steady(run, false);
            let (d, values) = (one.d, one.values);
            let records = run.batches * PER;
            assert_eq!((d.overlay, d.big, d.rests), (0, 0, 0), "run {k}: no new key, no long row, no rest: {d:?}");
            // The frame holds no take, so each key's first fold in the
            // window was its warming's: steady records save no copy.
            assert_eq!((d.saved, one.copies), (0, 0), "run {k}: no copy saved: {d:?}");
            let each = [d.index, d.places, d.streams, d.seqs, d.tail, d.window];
            assert!(each.iter().all(|&n| n > 0 && n % records == 0), "run {k}: six tables a record: {d:?}");
            let per_batch = [d.batches, d.time];
            assert!(per_batch.iter().all(|&n| n > 0 && n % run.batches == 0), "run {k}: two a batch: {d:?}");
            let touches: Vec<u64> = each.iter().chain(&per_batch).map(|&n| n * PER / records).collect();
            assert_eq!(*first.get_or_insert(touches.clone()), touches, "run {k}: the same touches as run 0");
            let rest = d.bytes - values;
            let (r0, n0) = *part.get_or_insert((rest, records));
            assert_eq!(rest * n0, r0 * records, "run {k}: {rest} bytes beside the values over {records} records");
            // The second frame: the same records with a take each step.
            let two = steady(run, true);
            assert_eq!(two.values, values, "run {k}: the same records");
            // A row first folded in its window saves one copy, and a row
            // folded again in the same window saves none.
            let rows_a_window = u64::from(run.keys).min(PER);
            assert_eq!(two.copies, run.batches * rows_a_window, "run {k}: one copy a row a window");
            let want = Touched { saved: two.copies, bytes: d.bytes + two.copies * COPY + two.old, ..d };
            assert_eq!(two.d, want, "run {k}: a take each step adds the copies and nothing more");
            assert!(
                two.d.saved > 0 && two.d.saved <= records,
                "run {k}: at most a seventh table a record: {:?}",
                two.d
            );
            // Where every record's row is new to its window, the part beside
            // a record's value and its row's old value is a reading too.
            if two.copies == records {
                let rest = two.d.bytes - values - two.old;
                let (r0, n0) = *part_two.get_or_insert((rest, records));
                assert_eq!(rest * n0, r0 * records, "run {k}, a take each step: {rest} bytes over {records} records");
            }
        }
        let (rest, records) = part.unwrap();
        let (rest_two, records_two) = part_two.unwrap();
        println!(
            "cp9 reading: touches of four records (index, places, streams, seqs, tail, window, batches, time) {:?}; {} bytes a record beside its value; with a take each step, {} beside its value and its row's old value",
            first.unwrap(),
            rest / records,
            rest_two / records_two
        );
    }
}
