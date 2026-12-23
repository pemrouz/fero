//! The apply's run (spec/SURFACE.md 5.14), through the door: a run of
//! field sets one text step deep on one row in one entry, a merge's shape,
//! is folded in one pass, and since one notice a row (5.15, pick 4)
//! whether or not something listens, and gives every row, version, saved
//! copy, read-again item, log-end fact and bytes flag that the fold of
//! each record in turn gives, and the notices that fold gives, one a row
//! (5.15, pick 1; `common::fold`).
//!
//! - P1: seeded differentials against a plain model that folds each record
//!   alone with `wire`'s `set_at` and `remove_at`, as the apply did before
//!   the step, and works out each notice and whether bytes may sit in each
//!   row (`Place::bytes_applied`, which the judge's `shape-rule.3` reads):
//!   entries made as bytes, applied by a follower; and entries the judge
//!   made from asks, applied by the leader from its tail rows and by a
//!   follower from their bytes. A listener comes and goes between takes.
//!   A run's records come from up to three writers' streams, each with a
//!   floor that moves. What each record notes beside its row, its slot's
//!   sequence, its stream's mark and its kept answer, is held to a twin
//!   copy that folds each record alone, by the kernel's switch for tests
//!   (`Group::fold_runs`, with the tally). With the tally, each copy is
//!   seen to fold runs in one pass, some while something listens: the
//!   leader those of a batch a merge was judged into, a follower those of
//!   an entry with two records in a row on one key.
//! - P2: named cases the draw meets seldom, and a follower that gains after
//!   a run whose later sets wrote bytes, its judge refusing a write below
//!   them `bad-shape`.

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};

use kernel::{Chunks, Effects, Entry, Group, GroupOpts, Input, Notice, Reply, TableItem};
use wire::ask::{put_ask_more_write, put_ask_op_write, put_ask_write, AskParts, Guard, Item};
use wire::batch::{begin, read, seal, Head};
use wire::change::{put_change, put_steps, Type};
use wire::edit::{remove_at, set_at, Edit, Leaf, Step};
use wire::op::Op;
use wire::record::{put_change_record, Body, Numbers};
use wire::value::{by_value, put_value, Value, NAN};
use wire::{Keys, Reader, Version};

mod common;
use common::fold::one_a_row;
use common::group;

const RES: [u8; 16] = [3; 16];
const OPTS: GroupOpts = GroupOpts { resource: RES, group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// The rows: `[p, name]`.
const ROWS: [&str; 4] = ["a", "b", "c", "d"];

fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

fn v(seq: u64) -> Version {
    Version::new(0, seq).unwrap()
}

/// Row `k`'s key's bytes, as the index and a place hold them.
fn key(k: usize) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, &[Step::Text("p"), Step::Text(ROWS[k])]);
    out
}

/// One step of a field path, owned.
#[derive(Clone, Debug)]
enum S {
    T(String),
    N(u64),
}

fn steps(path: &[S]) -> Vec<Step<'_>> {
    path.iter()
        .map(|s| match s {
            S::T(t) => Step::Text(t),
            S::N(n) => Step::Number(*n),
        })
        .collect()
}

/// One record: an update (a whole-row set when its path is empty) or a
/// remove (a whole row's when its path is empty), on the row of key `key`.
#[derive(Clone, Debug)]
struct Rec {
    key: Vec<u8>,
    path: Vec<S>,
    value: Option<Vec<u8>>,
}

fn set(k: usize, path: &[&str], value: &Value) -> Rec {
    Rec { key: key(k), path: path.iter().map(|s| S::T(s.to_string())).collect(), value: Some(enc(value)) }
}

fn remove(k: usize, path: &[&str]) -> Rec {
    Rec { key: key(k), path: path.iter().map(|s| S::T(s.to_string())).collect(), value: None }
}

/// A notice as a test reads it: its flags, row, version and bytes, and with
/// bit 2 its row's bytes before, empty for no row.
type Noted = (u8, u32, Version, Option<Vec<u8>>, Option<Vec<u8>>);

/// A row a take gives to read again: its number, and its version and bytes
/// as the take before left it, or none.
type Reread = (u32, Option<(Version, Vec<u8>)>);

/// What a take gave.
#[derive(Debug, Default, PartialEq, Eq)]
struct Took {
    notices: Vec<Noted>,
    listened: bool,
    again: Vec<Reread>,
}

/// A row as the model keeps it: its number, version and bytes, none once
/// removed.
type Kept = (u32, Version, Option<Vec<u8>>);

/// The plain model: each record folded alone, as the apply did before the
/// step, with the notices it makes, each row's bytes flag, and the rows as
/// of the last take.
#[derive(Default)]
struct Model {
    rows: BTreeMap<Vec<u8>, Kept>,
    /// Whether bytes may sit in each row as applied, by key
    /// (`Place::bytes_applied`, which the judge's `shape-rule.3` reads).
    bytes: BTreeMap<Vec<u8>, bool>,
    made: u32,
    taken: BTreeMap<Vec<u8>, Kept>,
    window: Vec<Noted>,
    noticed: BTreeSet<u32>,
    listening: bool,
    next: Option<bool>,
    off: bool,
}

impl Model {
    /// Applies each record of an entry's bytes `data`, in turn.
    fn entry(&mut self, data: &[u8]) {
        for (rec, v, holds) in changes(data) {
            self.apply(&rec, v, holds);
        }
    }

    /// Applies one record at version `v`, whose value holds bytes if
    /// `holds`, and works out its notice.
    fn apply(&mut self, rec: &Rec, v: Version, holds: bool) {
        let whole = rec.path.is_empty();
        let ty = if rec.value.is_some() { Type::Update } else { Type::Remove };
        let (row, old) = match self.rows.get(&rec.key) {
            Some(&(row, _, ref b)) => (row, b.clone()),
            None if whole && rec.value.is_some() => {
                self.made += 1;
                (self.made - 1, None)
            }
            None => return,
        };
        // A row with a place: a whole set's or a whole remove's bytes say
        // alone whether bytes may sit in it, and a field record's add to
        // what was, whatever its edit does, even refused or on a row gone.
        let was = self.bytes.get(&rec.key).is_some_and(|&b| b);
        self.bytes.insert(rec.key.clone(), if whole { holds } else { holds || was });
        let (new, same) = match (&old, &rec.value) {
            (old, Some(value)) if whole => {
                // As `data` 5's lane reads a whole set: only a value held by
                // value can be the row as it was.
                let same =
                    old.as_ref().is_some_and(|o| by_value(value) && o.len() == value.len() && Leaf::Value(o).is(value));
                (Some(value.clone()), same)
            }
            (Some(_), None) if whole => (None, false),
            (None, _) => return,
            (Some(b), value) => {
                let path = steps(&rec.path);
                let mut out = Vec::new();
                let edit = match value {
                    Some(value) => set_at(b, &path[..], value, &mut out),
                    None => remove_at(b, &path[..], &mut out),
                };
                match edit {
                    // A refused edit changes nothing, not even the version.
                    Err(_) => return,
                    Ok(Edit::Same) => (Some(b.clone()), true),
                    Ok(Edit::Changed) => (Some(out), false),
                }
            }
        };
        let gone = new.is_none();
        let first = self.noticed.insert(row);
        let before =
            (self.listening && first).then(|| self.taken.get(&rec.key).and_then(|t| t.2.clone()).unwrap_or_default());
        let flags = ty.code()
            | if same { Notice::SAME } else { 0 }
            | if gone { Notice::GONE } else { 0 }
            | if before.is_some() { Notice::BEFORE } else { 0 };
        let bytes = (self.listening && !same && !gone).then(|| new.clone().unwrap());
        self.window.push((flags, row, v, bytes, before));
        self.rows.insert(rec.key.clone(), (row, v, new));
    }

    fn listen(&mut self, on: bool) {
        self.next = Some(on);
        self.off |= !on;
    }

    fn take(&mut self) -> Took {
        let listened = self.listening;
        let window = core::mem::take(&mut self.window);
        let t = if self.next.unwrap_or(self.listening) && (self.off || !self.listening) {
            let named: BTreeSet<u32> = window.iter().map(|n| n.1).collect();
            let then = |row: u32| self.taken.values().find(|t| t.0 == row).and_then(|t| t.2.clone().map(|b| (t.1, b)));
            Took { notices: vec![], listened, again: named.into_iter().map(|row| (row, then(row))).collect() }
        } else {
            // One notice a row (spec/SURFACE.md 5.15, pick 1).
            let made: Vec<_> = window.iter().map(|n| (n.0, n.1, n.2)).collect();
            let by_row = |rows: &BTreeMap<Vec<u8>, Kept>| {
                rows.values().filter_map(|(row, _, b)| b.clone().map(|b| (*row, b))).collect()
            };
            let notices = one_a_row(&made, &by_row(&self.taken), &by_row(&self.rows), listened);
            Took { notices, listened, again: vec![] }
        };
        if let Some(on) = self.next.take() {
            self.listening = on;
        }
        self.off = false;
        self.noticed.clear();
        self.taken = self.rows.clone();
        t
    }

    /// Each row there, applied: its key, version and bytes, in key order.
    fn here(&self) -> Vec<(Vec<u8>, Version, Vec<u8>)> {
        self.rows.iter().filter_map(|(k, (_, v, b))| b.clone().map(|b| (k.clone(), *v, b))).collect()
    }

    /// Each row's log-end facts on a follower, which are its applied ones:
    /// its key, version and presence, in key order.
    fn ends(&self) -> Vec<(Vec<u8>, Version, bool)> {
        self.rows.iter().map(|(k, (_, v, b))| (k.clone(), *v, b.is_some())).collect()
    }
}

/// One group on one copy.
struct Copy {
    g: Group,
    c: Chunks,
    fx: Effects,
}

impl Copy {
    fn new() -> Copy {
        Copy { g: group(&OPTS), c: Chunks::new(), fx: Effects::new() }
    }

    /// Applies the committed entry `index` of bytes `data`: the notices made.
    fn apply(&mut self, index: u64, data: &[u8]) -> u32 {
        self.g.step(&mut self.c, Input::Apply(Entry { index, term: 1, data }), &mut self.fx);
        self.fx.made
    }

    fn listen(&mut self, on: bool) {
        self.g.step(&mut self.c, Input::Listen(on), &mut self.fx);
    }

    /// A take: each notice's flags, row, version, bytes and bytes before,
    /// whether something listened, and the rows to read again.
    fn take(&mut self) -> Took {
        self.g.step(&mut self.c, Input::Take, &mut self.fx);
        let fx = &self.fx;
        let cut =
            |s: kernel::Span| fx.arena[usize::try_from(s.at).unwrap()..][..usize::try_from(s.len).unwrap()].to_vec();
        let mut before = fx.before.iter();
        let notices = fx
            .notices
            .iter()
            .map(|n| (n.flags, n.row, n.version, n.bytes.map(cut), n.before().then(|| cut(*before.next().unwrap()))))
            .collect();
        assert!(before.next().is_none(), "one span before a notice with bit 2");
        let again = fx.again.iter().map(|a| (a.row, a.before.map(|(v, s)| (v, cut(s))))).collect();
        Took { notices, listened: fx.listened, again }
    }

    /// Each row there, applied, in key order.
    fn here(&self) -> Vec<(Vec<u8>, Version, Vec<u8>)> {
        let mut out = Vec::new();
        self.g.rows(&self.c, &mut |k, v, b| out.push((k.to_vec(), v, b.to_vec())));
        out.sort();
        out
    }

    /// Each place's log-end facts, in key order.
    fn ends(&self) -> Vec<(Vec<u8>, Version, bool)> {
        let mut out = Vec::new();
        self.g.log_end(&self.c, &mut |e| {
            if let kernel::EndItem::Row { key, version, here, overlay: false } = e {
                out.push((key.to_vec(), version, here));
            }
        });
        out.sort();
        out
    }

    /// A copy that folds each record alone, by the kernel's switch for
    /// tests (`Group::fold_runs`, built with the tally; spec/SURFACE.md
    /// 5.15, pick 4), and listens from its start. Without the tally the
    /// twin folds runs as the copy does, so only a build with the tally
    /// holds the copy to the fold of each record alone here.
    fn twin() -> Copy {
        let mut twin = Copy::new();
        #[cfg(feature = "tally")]
        twin.g.fold_runs(false);
        twin.listen(true);
        twin.take();
        twin
    }

    /// The applied tables, each slot's sequence, each stream's mark and
    /// each kept answer, in order.
    fn table(&self) -> Vec<TableItem> {
        let mut out = Vec::new();
        self.g.table(&mut |t| out.push(t));
        out.sort_unstable();
        out
    }

    /// Row `key`'s version and bytes as of the last take.
    fn read(&self, key: &[u8]) -> Option<(Version, Vec<u8>)> {
        let mut out = Vec::new();
        self.g.read(&self.c, key, &mut out).map(|(v, b)| (v, b.to_vec()))
    }
}

/// An entry's bytes: `recs`, the first of sequence `base`, of term 1, all
/// in stream 1.
fn entry(base: u64, recs: &[Rec]) -> Vec<u8> {
    entry_in(base, recs, 0)
}

/// An entry's bytes: `recs`, the first of sequence `base`, of term 1. Its
/// records' streams: with `spread` 0 all stream 1; else streams 1 to 3 in
/// turn, `spread` records each, so a run's records may sit in several
/// streams. A record's number is its sequence, and its floor a little
/// below it, by an amount that moves from record to record.
fn entry_in(base: u64, recs: &[Rec], spread: u64) -> Vec<u8> {
    let mut out = Vec::new();
    begin(&mut out);
    for (seq, r) in (base..).zip(recs) {
        let mut bytes = Vec::new();
        let mut keys = Keys::new();
        let ty = if r.value.is_some() { Type::Update } else { Type::Remove };
        let mut rows = Reader::new(&r.key);
        let rows: Vec<Step<'_>> = rows.steps().unwrap().collect();
        put_change(&mut bytes, &rows, &steps(&r.path), None, r.value.as_deref());
        let change = Reader::new(&bytes).change(ty, false, &mut keys).unwrap();
        let stream = seq.checked_div(spread).map_or(1, |n| 1 + n % 3);
        let numbers = Numbers { stream, number: seq, floor: seq.saturating_sub(1 + seq * 7 % 6) };
        put_change_record(&mut out, seq, &numbers, &change);
    }
    let head = Head { resource: RES, group: OPTS.group, term: 1, base, time: 0 };
    seal(&mut out, &head, u32::try_from(recs.len()).unwrap()).unwrap();
    out
}

/// The changes of an entry's bytes, each with its version and whether its
/// value holds bytes, as the model folds them.
fn changes(data: &[u8]) -> Vec<(Rec, Version, bool)> {
    let mut keys = Keys::new();
    let batch = read(data, &mut keys).unwrap();
    let mut out = Vec::new();
    for rec in batch.records() {
        let Body::Change { change, .. } = rec.body else { continue };
        let path = change
            .path()
            .map(|s| match s {
                Step::Text(t) => S::T(t.to_string()),
                Step::Number(n) => S::N(n),
            })
            .collect();
        let r = Rec { key: change.rows().bytes().to_vec(), path, value: change.value().map(<[u8]>::to_vec) };
        out.push((r, v(rec.seq), change.holds(wire::value::BYTES)));
    }
    out
}

/// The model and each copy agree: what each copy holds applied and at its
/// log end, whether bytes may sit in each row as applied, and its reads as
/// of the last take.
fn agree(at: &str, m: &Model, copies: &[(&str, &Copy, bool)]) {
    for &(name, copy, follower) in copies {
        assert_eq!(copy.here(), m.here(), "{at}: the {name}'s rows as applied");
        for (k, &(row, ..)) in &m.rows {
            let want = m.bytes.get(k).is_some_and(|&b| b);
            assert_eq!(copy.c.place(row).bytes_applied(), want, "{at}: the {name}'s bytes flag of row {row}");
        }
        if follower {
            assert_eq!(copy.ends(), m.ends(), "{at}: the {name}'s log end");
        }
        for k in 0..ROWS.len() {
            let want = m.taken.get(&key(k)).and_then(|(_, v, b)| b.clone().map(|b| (*v, b)));
            assert_eq!(copy.read(&key(k)), want, "{at}: the {name}'s read of row {k} as of the last take");
        }
    }
}

/// A small seeded source of numbers.
struct Seeded(u64);

impl Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[usize::try_from(self.below(u64::try_from(from.len()).unwrap())).unwrap()]
    }
}

/// Names a run sets: short ones, ones the rows of many fields hold, ones
/// that share their first 8 bytes, a name of digits, and names every value
/// inherits, which `set_at` refuses.
const NAMES: [&str; 18] = [
    "a",
    "b",
    "x",
    "f0",
    "f1",
    "f126",
    "f16380",
    "fieldnam",
    "fieldname",
    "fieldname1",
    "fieldname2",
    "fieldnamf",
    "12",
    "\u{e9}t\u{e9}",
    "toString",
    "__proto__",
    "constructor",
    "hasOwnProperty",
];

/// A value that nests `d` deep: `d` arrays, one inside the other.
fn nested(d: u32) -> Value {
    (0..d).fold(Value::Int(1), |v, _| Value::Array(vec![v]))
}

/// A value a set writes: small ones that often meet what a field holds,
/// the one NaN and -0, undefined, an object, and values nested 58 to 60
/// deep, around what `set_at` takes one step into a row (a change holds no
/// value nested deeper).
fn value(s: &mut Seeded) -> Value {
    match s.below(16) {
        0..=5 => Value::Int(i32::try_from(s.below(3)).unwrap()),
        6 => Value::Text("s".into()),
        7 => Value::Float(NAN),
        8 => Value::Float(1 << 63),
        9 | 10 => Value::Undefined,
        11 => Value::Object(vec![("a".into(), Value::Int(1))]),
        12 => Value::Bytes(vec![1, 2]),
        13 => nested(58 + u32::try_from(s.below(3)).unwrap()),
        _ => Value::Text("t".repeat(usize::try_from(s.below(40)).unwrap())),
    }
}

/// A row of `n` fields, `f0` to `f{n-1}`, then four that share their first
/// 8 bytes.
fn wide(n: u32) -> Value {
    let mut fields: Vec<(String, Value)> = (0..n).map(|k| (format!("f{k}"), Value::Int(1))).collect();
    for name in ["fieldname", "fieldname1", "fieldnamf", "fieldnamz"] {
        fields.push((name.into(), Value::Int(0)));
    }
    Value::Object(fields)
}

/// A whole row: a small object, a row of fields just short of 128 (so a
/// run's new fields carry the count across a varint's byte), in some seeds
/// one just short of 16,384 in place of a number, a number or an array.
fn whole(s: &mut Seeded, big: bool) -> Value {
    match s.below(8) {
        0..=2 => Value::Object(vec![("a".into(), Value::Int(1)), ("b".into(), Value::Text("s".into()))]),
        3 | 4 => wide(120 + u32::try_from(s.below(4)).unwrap()),
        5 | 6 if big => wide(16_376 + u32::try_from(s.below(4)).unwrap()),
        5 | 6 => Value::Int(7),
        _ => Value::Array(vec![Value::Int(1)]),
    }
}

/// A run's length: 2 to 40, and one in fifty 150 to 400.
fn run_len(s: &mut Seeded) -> u64 {
    if s.below(50) == 0 {
        150 + s.below(251)
    } else {
        2 + s.below(39)
    }
}

/// A seeded entry's records: runs of field sets one text step deep on one
/// row, lone sets, sets two steps deep and at a number step, field and
/// whole removes, and whole sets, on four rows.
fn seeded_recs(s: &mut Seeded, big: bool) -> Vec<Rec> {
    let mut recs = Vec::new();
    for _ in 0..1 + s.below(5) {
        let k = usize::try_from(s.below(4)).unwrap();
        match s.below(12) {
            0..=4 => {
                for _ in 0..run_len(s) {
                    let name = if s.below(6) == 0 { format!("n{}", s.below(30)) } else { (*s.pick(&NAMES)).into() };
                    recs.push(set(k, &[&name], &value(s)));
                }
            }
            5 => recs.push(set(k, &[s.pick(&NAMES)], &value(s))),
            6 => recs.push(set(k, &[s.pick(&NAMES), "y"], &value(s))),
            7 => recs.push(Rec { key: key(k), path: vec![S::N(s.below(3))], value: Some(enc(&value(s))) }),
            8 => recs.push(remove(k, &[s.pick(&NAMES)])),
            9 => recs.push(remove(k, &[])),
            _ => recs.push(set(k, &[], &whole(s, big))),
        }
    }
    recs
}

/// How many fields row `b` holds, if it is an object.
fn fields(b: &[u8]) -> Option<u64> {
    let mut r = Reader::new(b);
    (r.u8().ok()? == wire::value::OBJECT).then(|| r.varint().ok()).flatten()
}

/// How many of the model's rows an entry took across `at` fields: below
/// before it, at or past after it.
fn crossed(before: &BTreeMap<Vec<u8>, Kept>, after: &BTreeMap<Vec<u8>, Kept>, at: u64) -> usize {
    let n = |rows: &BTreeMap<Vec<u8>, Kept>, k: &Vec<u8>| rows.get(k).and_then(|r| r.2.as_deref()).and_then(fields);
    after.keys().filter(|k| n(before, k).is_some_and(|f| f < at) && n(after, k).is_some_and(|f| f >= at)).count()
}

/// P1, from bytes: on seeded runs of entries, takes and a listener that
/// comes and goes, a follower applies each entry as the model folds each
/// record alone: its rows as applied, its log end, its notices made, and
/// after each take its notices, their bytes and bytes before, and its rows
/// to read again, and its reads as of the take; and its applied tables as
/// a twin's that folds each record alone.
#[test]
fn p1_runs_from_bytes_fold_as_each_record_alone() {
    let (mut runs, mut long, mut listened, mut past127, mut past16383) = (0, 0, 0, 0, 0);
    #[cfg(feature = "tally")]
    let (mut folded, mut folded_listened) = (0, 0);
    for seed in 1..=40 {
        let mut s = Seeded(seed);
        let mut writers = Seeded(seed * 104_729);
        let big = seed % 5 == 0;
        let mut copy = Copy::new();
        let mut twin = Copy::twin();
        let mut m = Model::default();
        let (mut index, mut next) = (0, 1);
        for step in 0..if big { 30 } else { 60 } {
            let at = format!("seed {seed}, step {step}");
            match s.below(6) {
                0 => {
                    let got = copy.take();
                    assert_eq!(got, m.take(), "{at}: the take");
                }
                1 => {
                    let on = s.below(2) == 0;
                    copy.listen(on);
                    m.listen(on);
                }
                _ => {
                    let recs = seeded_recs(&mut s, big);
                    // Streams drawn apart, so the rest of the draw stays as
                    // it was.
                    let data = entry_in(next, &recs, writers.below(4));
                    index += 1;
                    next += u64::try_from(recs.len()).unwrap();
                    let (before, rows) = (m.window.len(), m.rows.clone());
                    m.entry(&data);
                    past127 += crossed(&rows, &m.rows, 128);
                    past16383 += crossed(&rows, &m.rows, 16_384);
                    #[cfg(feature = "tally")]
                    let ran = copy.g.tally().apply_runs;
                    let made = copy.apply(index, &data);
                    #[cfg(feature = "tally")]
                    if m.listening {
                        folded_listened += copy.g.tally().apply_runs - ran;
                    }
                    assert_eq!(usize::try_from(made).unwrap(), m.window.len() - before, "{at}: the records folded");
                    twin.apply(index, &data);
                    assert_eq!(copy.table(), twin.table(), "{at}: the applied tables, as a twin's");
                    runs += recs.windows(2).filter(|w| w[0].key == w[1].key && w[1].path.len() == 1).count();
                    long += usize::from(recs.len() > 150);
                    listened += usize::from(m.listening);
                }
            }
            agree(&at, &m, &[("follower", &copy, true)]);
        }
        #[cfg(feature = "tally")]
        {
            folded += copy.g.tally().apply_runs;
        }
    }
    // Runs were folded in one pass, as the tally counts them, not each
    // record alone.
    #[cfg(feature = "tally")]
    assert!(folded > 400, "{folded} runs folded in one pass");
    // Some of them while something listened (spec/SURFACE.md 5.15, pick 4).
    #[cfg(feature = "tally")]
    assert!(folded_listened > 0, "{folded_listened} runs folded in one pass while something listened");
    assert!(
        runs > 20_000 && long > 10 && listened > 200 && past127 > 20 && past16383 > 2,
        "{runs} records in runs, {long} long entries, {listened} listened, rows taken past 127 fields {past127} \
         and past 16,383 {past16383}"
    );
}

/// What one write of an ask does, on row `[p, ROWS[k]]`.
#[derive(Clone, Debug)]
enum Do {
    /// A set of the value at the path; a remove with none.
    Plain(Vec<String>, Option<Value>),
    /// `op.merge` of the operand.
    Merge(Value),
    /// `op.add` of the number at the path.
    Add(Vec<String>, i32),
    /// A whole set of the value with a ttl of this many milliseconds
    /// (since slice 4's ttl, spec/SURFACE.md 5.13).
    Ttl(Value, u64),
}

/// A leader judging asks, with a follower beside it fed the same entries,
/// and the twin of each, which listens from its start.
struct Lead {
    lead: Copy,
    follow: Copy,
    twins: [Copy; 2],
    keys: Keys,
    /// How many asks were given, and the last number of each of the
    /// writers' three streams.
    asked: u64,
    numbers: [u64; 3],
    index: u64,
}

impl Lead {
    fn new() -> Lead {
        let gained = |mut c: Copy| {
            c.g.step(&mut c.c, Input::Gained { term: 1, tail: &[] }, &mut c.fx);
            c
        };
        let twins = [gained(Copy::twin()), Copy::twin()];
        let (keys, numbers) = (Keys::new(), [0; 3]);
        Lead { lead: gained(Copy::new()), follow: Copy::new(), twins, keys, asked: 0, numbers, index: 1 }
    }

    /// Gives one ask of the write `what` on row `k`, in stream 10 with
    /// floor 0, as [`Lead::ask_in`] gives it.
    fn ask(&mut self, k: usize, what: &Do) {
        self.ask_in(k, what, 0, 0);
    }

    /// Gives one ask of the write `what` on row `k`, judged, unless its
    /// bytes do not read strictly (a value nested too deep in a merge's
    /// operand), which a client refuses at issue. It is in stream `10 +
    /// stream`, of that stream's next number, with a floor `back` below
    /// that number.
    fn ask_in(&mut self, k: usize, what: &Do, stream: usize, back: u64) {
        let rows = [Step::Text("p"), Step::Text(ROWS[k])];
        let mut w = Vec::new();
        match what {
            Do::Plain(path, value) => {
                let path: Vec<Step<'_>> = path.iter().map(|s| Step::Text(s)).collect();
                let value = value.as_ref().map(enc);
                let ty = if value.is_some() { Type::Update } else { Type::Remove };
                put_ask_write(&mut w, ty, &rows, &path, None, value.as_deref(), Guard::None);
            }
            Do::Merge(operand) => put_ask_op_write(&mut w, false, &rows, &[], &enc(operand), Guard::None, Op::Merge),
            Do::Add(path, n) => {
                let path: Vec<Step<'_>> = path.iter().map(|s| Step::Text(s)).collect();
                put_ask_op_write(&mut w, false, &rows, &path, &enc(&Value::Int(*n)), Guard::None, Op::Add);
            }
            Do::Ttl(value, ttl) => {
                let value = enc(value);
                put_ask_more_write(
                    &mut w,
                    false,
                    Type::Update,
                    &rows,
                    &[],
                    None,
                    Some(&value),
                    Guard::None,
                    *ttl,
                    None,
                );
            }
        }
        let Ok(w) = Reader::new(&w).ask_write(&mut self.keys) else { return };
        self.asked += 1;
        self.numbers[stream] += 1;
        let number = self.numbers[stream];
        let (stream, floor) = (10 + u64::try_from(stream).unwrap(), number.saturating_sub(back));
        let parts = AskParts { stream, number, floor, copy: 0, before: 0, count: 1, item: Item::Write(w) };
        let ask = kernel::Ask { reply: Reply { link: 3, tag: 4, ask: self.asked, session: 1 }, parts };
        for l in [&mut self.lead, &mut self.twins[0]] {
            l.g.step(&mut l.c, Input::Asks(&[ask]), &mut l.fx);
        }
    }

    /// Seals the open batch, commits it and applies its entry on the
    /// leader, from its tail rows, and on the follower, from its bytes, and
    /// so on their twins: the entry's bytes and the notices each made;
    /// none when the batch holds no record.
    fn through(&mut self) -> Option<(Vec<u8>, u32, u32)> {
        if self.lead.g.open().1 == 0 {
            return None;
        }
        let index = self.index;
        self.index += 1;
        let lead = |l: &mut Copy| {
            l.g.step(&mut l.c, Input::Seal { clock: 5 }, &mut l.fx);
            let data = core::mem::take(&mut l.fx.batch);
            l.g.step(&mut l.c, Input::Appended { index, term: 1 }, &mut l.fx);
            l.g.step(&mut l.c, Input::Committed { index }, &mut l.fx);
            #[cfg(feature = "tally")]
            let rows = l.g.tally().from_parts;
            let made = l.apply(index, &data);
            #[cfg(feature = "tally")]
            assert_eq!(l.g.tally().from_parts, rows + 1, "the leader applies from its tail rows");
            (data, made)
        };
        let (data, made) = lead(&mut self.lead);
        let (twin, _) = lead(&mut self.twins[0]);
        assert_eq!(twin, data, "the twin leader seals the same entry");
        let followed = self.follow.apply(index, &data);
        self.twins[1].apply(index, &data);
        for (name, copy, twin) in [("leader", &self.lead, &self.twins[0]), ("follower", &self.follow, &self.twins[1])] {
            assert_eq!(copy.table(), twin.table(), "the {name}'s applied tables, as its twin's");
        }
        Some((data, made, followed))
    }

    fn listen(&mut self, on: bool) {
        self.lead.listen(on);
        self.follow.listen(on);
    }
}

/// A seeded write: a merge of a run's names and values, a plain set one
/// step deep (several in one batch are a run too, which the leader folds
/// in one pass only beside a merge), a set two steps deep, an `op.add` of
/// a field, a field or whole remove, a whole set.
fn seeded_do(s: &mut Seeded, big: bool) -> Do {
    let name = |s: &mut Seeded| if s.below(6) == 0 { format!("n{}", s.below(30)) } else { s.pick(&NAMES).to_string() };
    match s.below(10) {
        0..=3 => {
            let mut fields: Vec<(String, Value)> = Vec::new();
            for _ in 0..run_len(s) {
                let (k, v) = (name(s), value(s));
                if fields.iter().all(|f| f.0 != k) {
                    fields.push((k, v));
                }
            }
            Do::Merge(Value::Object(fields))
        }
        4 | 5 => Do::Plain(vec![name(s)], Some(value(s))),
        6 => Do::Plain(vec![name(s), "y".into()], Some(value(s))),
        7 => Do::Add(vec![name(s)], 1),
        8 => Do::Plain(if s.below(2) == 0 { vec![name(s)] } else { vec![] }, None),
        _ => Do::Plain(vec![], Some(whole(s, big))),
    }
}

/// P1, from asks: on seeded runs of asks, each batch of one to five,
/// sealed, committed and applied by the leader from its tail rows and by a
/// follower from its bytes, with takes and a listener that comes and goes,
/// each copy applies each entry as the model folds each of the entry's
/// records alone: its rows as applied, its notices made, and after each
/// take what it gave, and its reads as of the take; and the follower's log
/// end.
#[test]
fn p1_runs_from_asks_fold_as_each_record_alone() {
    let (mut merges, mut entries) = (0, 0);
    #[cfg(feature = "tally")]
    let (mut folded, mut folded_listened) = ([0; 2], [0; 2]);
    for seed in 1..=30 {
        let mut s = Seeded(seed * 7919);
        let mut writers = Seeded(seed * 104_729);
        let big = seed % 10 == 0;
        let mut l = Lead::new();
        let mut m = Model::default();
        for step in 0..if big { 25 } else { 50 } {
            let at = format!("seed {seed}, step {step}");
            match s.below(6) {
                0 => {
                    let want = m.take();
                    assert_eq!(l.lead.take(), want, "{at}: the leader's take");
                    assert_eq!(l.follow.take(), want, "{at}: the follower's take");
                }
                1 => {
                    let on = s.below(2) == 0;
                    l.listen(on);
                    m.listen(on);
                }
                _ => {
                    // In one batch in three every ask is on one row, so a
                    // run often holds the records of asks of several
                    // writers.
                    let hot = (writers.below(3) == 0).then(|| usize::try_from(writers.below(4)).unwrap());
                    for _ in 0..1 + s.below(5) {
                        let k = hot.unwrap_or(usize::try_from(s.below(4)).unwrap());
                        let what = seeded_do(&mut s, big);
                        merges += usize::from(matches!(what, Do::Merge(_)));
                        // Three writers' streams, and floors a little below
                        // each number, drawn apart so the rest of the draw
                        // stays as it was.
                        let stream = usize::try_from(writers.below(3)).unwrap();
                        l.ask_in(k, &what, stream, writers.below(4));
                    }
                    let before = m.window.len();
                    #[cfg(feature = "tally")]
                    let ran = [l.lead.g.tally().apply_runs, l.follow.g.tally().apply_runs];
                    let through = l.through();
                    #[cfg(feature = "tally")]
                    if m.listening {
                        folded_listened[0] += l.lead.g.tally().apply_runs - ran[0];
                        folded_listened[1] += l.follow.g.tally().apply_runs - ran[1];
                    }
                    if let Some((data, made, followed)) = through {
                        m.entry(&data);
                        let want = usize::try_from(made).unwrap();
                        assert_eq!(want, m.window.len() - before, "{at}: the leader's records folded");
                        assert_eq!(followed, made, "{at}: the follower's records folded");
                        entries += 1;
                    }
                }
            }
            agree(&at, &m, &[("leader", &l.lead, false), ("follower", &l.follow, true)]);
        }
        #[cfg(feature = "tally")]
        {
            folded[0] += l.lead.g.tally().apply_runs;
            folded[1] += l.follow.g.tally().apply_runs;
        }
    }
    // The leader folds in one pass the runs of a batch a merge was judged
    // into, a follower those of an entry with two records in a row on one
    // key: each folded runs so, as the tally counts them.
    #[cfg(feature = "tally")]
    assert!(folded[0] > 20 && folded[1] > 20, "runs folded in one pass: {folded:?}, the leader's and the follower's");
    // Some of them while something listened (spec/SURFACE.md 5.15, pick 4).
    #[cfg(feature = "tally")]
    assert!(
        folded_listened[0] > 0 && folded_listened[1] > 0,
        "runs folded in one pass while something listened: {folded_listened:?}, the leader's and the follower's"
    );
    assert!(merges > 1_000 && entries > 500, "{merges} merges, {entries} entries");
}

/// P2: a merge's run followed in one entry by a whole-row set, an `op.add`
/// of a field the merge set, a field remove and a set two steps deep, each
/// on the merged row: each record applies after the run as after the fold
/// of each set alone, its version its own.
#[test]
fn p2_a_merge_and_the_records_after_it_in_one_entry() {
    let obj =
        |fields: &[(&str, i32)]| Value::Object(fields.iter().map(|(k, n)| (k.to_string(), Value::Int(*n))).collect());
    for listen in [false, true] {
        let mut l = Lead::new();
        let mut m = Model::default();
        if listen {
            l.listen(true);
            m.listen(true);
        }
        let mut first = obj(&[("a", 1), ("b", 2)]);
        if let Value::Object(fields) = &mut first {
            fields.push(("o".into(), Value::Object(vec![])));
        }
        l.ask(0, &Do::Plain(vec![], Some(first)));
        l.ask(1, &Do::Plain(vec![], Some(obj(&[("a", 1)]))));
        let (data, ..) = l.through().unwrap();
        m.entry(&data);
        let want = m.take();
        assert_eq!(l.lead.take(), want, "the leader's first take");
        assert_eq!(l.follow.take(), want, "the follower's first take");
        // The merge's run on row a, then a whole set of row b between two of
        // row a's: the record after the run, on another row, applies.
        l.ask(0, &Do::Merge(obj(&[("c", 3), ("a", 4), ("d", 5), ("b", 2)])));
        l.ask(1, &Do::Plain(vec![], Some(obj(&[("z", 9)]))));
        l.ask(0, &Do::Add(vec!["c".into()], 10));
        l.ask(0, &Do::Merge(obj(&[("e", 1), ("f", 2)])));
        l.ask(0, &Do::Plain(vec!["d".into()], None));
        l.ask(0, &Do::Plain(vec!["o".into(), "y".into()], Some(Value::Int(6))));
        l.ask(0, &Do::Merge(obj(&[("g", 1), ("h", 2)])));
        l.ask(0, &Do::Plain(vec![], Some(obj(&[("w", 0)]))));
        let (data, made, followed) = l.through().unwrap();
        let before = m.window.len();
        m.entry(&data);
        assert_eq!((made, followed), (13, 13));
        assert_eq!(m.window.len() - before, 13);
        let at = format!("listening {listen}");
        agree(&at, &m, &[("leader", &l.lead, false), ("follower", &l.follow, true)]);
        let want = m.take();
        assert_eq!(l.lead.take(), want, "{at}: the leader's take");
        assert_eq!(l.follow.take(), want, "{at}: the follower's take");
        // One notice a row (spec/SURFACE.md 5.15): row 0 (a) first, at its
        // last record's version, 15, and row 1 (b) at its one record's, 7.
        // Each record moved its own version, which the rows hold (`agree`).
        let versions: Vec<(u32, Version)> = want.notices.iter().map(|n| (n.1, n.2)).collect();
        assert_eq!(versions, [(0, v(15)), (1, v(7))], "{at}");
        let c = obj(&[("w", 0)]);
        assert_eq!(l.lead.here()[0].2, enc(&c), "{at}: the whole set after the runs is the row");
    }
}

/// P2, from bytes: a run every set of which leaves the row as it was, its
/// row's one notice with bit 3 and its version still moving, record by
/// record (spec/SURFACE.md 5.15); a run with an inherited name and a value
/// 60 deep among its sets, which move no version; a run on
/// a row the entry removed before it, which changes nothing; and a run on a
/// row that is a number, whose first set makes it an object.
#[test]
fn p2_runs_as_they_were_refused_on_a_removed_row_and_on_a_number() {
    let (u, same) = (Type::Update.code(), Notice::SAME);
    let mut copy = Copy::new();
    let mut m = Model::default();
    let mut next = 1;
    let mut index = 0;
    let mut go = |copy: &mut Copy, m: &mut Model, recs: &[Rec]| {
        let data = entry(next, recs);
        index += 1;
        next += u64::try_from(recs.len()).unwrap();
        let before = m.window.len();
        m.entry(&data);
        let made = copy.apply(index, &data);
        assert_eq!(usize::try_from(made).unwrap(), m.window.len() - before);
        agree("p2", m, &[("follower", copy, true)]);
        made
    };
    let row = Value::Object(vec![("a".into(), Value::Int(1)), ("b".into(), Value::Undefined)]);
    go(&mut copy, &mut m, &[set(0, &[], &row), set(1, &[], &Value::Int(5)), set(2, &[], &row)]);
    copy.take();
    m.take();
    // As it was: a held, b held as undefined, c missing set to undefined, a
    // again.
    let quiet = [
        set(0, &["a"], &Value::Int(1)),
        set(0, &["b"], &Value::Undefined),
        set(0, &["c"], &Value::Undefined),
        set(0, &["a"], &Value::Int(1)),
    ];
    assert_eq!(go(&mut copy, &mut m, &quiet), 4);
    let t = copy.take();
    assert_eq!(t, m.take());
    let flags: Vec<(u8, Version)> = t.notices.iter().map(|n| (n.0, n.2)).collect();
    assert_eq!(flags, [(u | same, v(7))], "four records, each moving the version");
    // Refused sets among a run: no version moved by either, the others'
    // folded into the row's notice, at the last version.
    let refused = [
        set(0, &["a"], &Value::Int(2)),
        set(0, &["toString"], &Value::Int(2)),
        set(0, &["x"], &nested(60)),
        set(0, &["x"], &nested(59)),
        set(0, &["a"], &Value::Int(2)),
    ];
    assert_eq!(go(&mut copy, &mut m, &refused), 3);
    let t = copy.take();
    assert_eq!(t, m.take());
    let flags: Vec<(u8, Version)> = t.notices.iter().map(|n| (n.0, n.2)).collect();
    assert_eq!(flags, [(u, v(12))]);
    // A run on row c after the entry removed it: nothing. A run on row b,
    // a number: the first set makes it an object, and the rest set it.
    let gone = [
        remove(2, &[]),
        set(2, &["a"], &Value::Int(3)),
        set(2, &["b"], &Value::Int(3)),
        set(1, &["a"], &Value::Int(3)),
        set(1, &["b"], &Value::Int(4)),
        set(1, &["a"], &Value::Int(5)),
    ];
    assert_eq!(go(&mut copy, &mut m, &gone), 4);
    let want = Value::Object(vec![("a".into(), Value::Int(5)), ("b".into(), Value::Int(4))]);
    assert_eq!(m.here()[1].2, enc(&want));
    copy.listen(true);
    m.listen(true);
    assert_eq!(copy.take(), m.take());
}

/// P2, what a run's bytes flag is for: a follower applies from bytes runs
/// whose later sets write bytes into a field, folded in one pass while
/// nothing listens, and, while something listens, with the tally each
/// record alone by the kernel's switch for tests (`Group::fold_runs`;
/// spec/SURFACE.md 5.15, pick 4), without it in one pass again. Then it
/// gains, and its judge reads the flag for
/// `shape-rule.3`: a write below a field that holds bytes, by a name that
/// is not an index or `length`, is refused `bad-shape` the same either
/// way, and one below a field that holds an object is taken.
#[test]
fn p2_a_run_s_bytes_as_the_judge_reads_them() {
    let mut answers = Vec::new();
    for listen in [false, true] {
        let mut copy = Copy::new();
        if listen {
            #[cfg(feature = "tally")]
            copy.g.fold_runs(false);
            copy.listen(true);
            copy.take();
        }
        let row = Value::Object(vec![("a".into(), Value::Int(1))]);
        copy.apply(1, &entry(1, &[set(0, &[], &row), set(1, &[], &row)]));
        // On row a the run's second set writes bytes, on row b its first.
        let recs = [
            set(0, &["a"], &Value::Int(2)),
            set(0, &["b"], &Value::Bytes(vec![1, 2])),
            set(0, &["c"], &Value::Object(vec![])),
            set(1, &["b"], &Value::Bytes(vec![1])),
            set(1, &["c"], &Value::Object(vec![])),
        ];
        copy.apply(2, &entry(3, &recs));
        copy.g.step(&mut copy.c, Input::Gained { term: 2, tail: &[] }, &mut copy.fx);
        let mut keys = Keys::new();
        let mut said = Vec::new();
        for (number, (k, name)) in (1..).zip([(0, "b"), (0, "c"), (1, "b"), (1, "c")]) {
            let mut w = Vec::new();
            let rows = [Step::Text("p"), Step::Text(ROWS[k])];
            let path = [Step::Text(name), Step::Text("y")];
            put_ask_write(&mut w, Type::Update, &rows, &path, None, Some(&enc(&Value::Int(1))), Guard::None);
            let w = Reader::new(&w).ask_write(&mut keys).unwrap();
            // A stream of its own, past the entries' marks, so its refusal
            // waits on no record taken before it.
            let parts =
                AskParts { stream: 8 + number, number, floor: 0, copy: 0, before: 0, count: 1, item: Item::Write(w) };
            let ask = kernel::Ask { reply: Reply { link: 3, tag: 4, ask: number, session: 1 }, parts };
            copy.g.step(&mut copy.c, Input::Asks(&[ask]), &mut copy.fx);
            // Its answer, at once or waiting on the record taken before it.
            let mut code = copy.fx.answers.iter().find(|a| a.reply.ask == number).map(|a| a.code);
            copy.g.waiting(&mut |a| code = code.or((a.reply.ask == number).then_some(a.code)));
            said.push(code);
        }
        let bad = Some(kernel::judge::BAD_SHAPE);
        assert_eq!(said, [bad, Some(0), bad, Some(0)], "listening {listen}: below b refused, below c taken");
        answers.push(said);
    }
    assert_eq!(answers[0], answers[1], "folded in one pass as each record alone");
}

/// Since slice 4's ttl (spec/SURFACE.md 5.13 and 5.14): a row with an end
/// folds a merge's run a record at a time, since each field record moves
/// the row's end at the log end (`expiry.applied`), which the run's pass
/// does not mirror; a row with none folds it in one pass. On the leader,
/// from its tail rows, and on the follower, from bytes, each as its twin,
/// which folds each record alone.
#[test]
fn p2_a_row_with_an_end_folds_a_run_a_record_at_a_time() {
    let obj =
        |fields: &[(&str, i32)]| Value::Object(fields.iter().map(|(k, n)| (k.to_string(), Value::Int(*n))).collect());
    let mut l = Lead::new();
    // A ttl is taken only once the term has sealed a batch (5.13 pick 1).
    l.ask(1, &Do::Plain(vec![], Some(obj(&[("a", 1)]))));
    l.through().unwrap();
    l.ask(0, &Do::Ttl(obj(&[("a", 1)]), 3_600_000));
    assert_eq!(l.through().unwrap().1, 1, "the set with a ttl is taken");
    #[cfg(feature = "tally")]
    let before = [l.lead.g.tally().apply_runs, l.follow.g.tally().apply_runs];
    l.ask(0, &Do::Merge(obj(&[("b", 2), ("c", 3), ("d", 4)])));
    l.ask(1, &Do::Merge(obj(&[("b", 2), ("c", 3), ("d", 4)])));
    let (_, made, followed) = l.through().unwrap();
    assert_eq!((made, followed), (6, 6), "a notice a record on each copy");
    assert_eq!(l.lead.here(), l.follow.here(), "the leader's rows, as the follower's");
    #[cfg(feature = "tally")]
    {
        let after = [l.lead.g.tally().apply_runs, l.follow.g.tally().apply_runs];
        assert_eq!(
            [after[0] - before[0], after[1] - before[1]],
            [1, 1],
            "one run folded in one pass on each copy, row b's: row a has an end"
        );
    }
}
