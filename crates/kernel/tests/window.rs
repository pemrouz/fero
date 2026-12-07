//! The take, listen and the reads as of the last take (DESIGN 2.2, 2.3,
//! 2.4; ROWSTORE part 2; the leader-path page's E13), as step B8 builds
//! them, through the door:
//!
//! - a take hands on the window's notices, each with its flags, row and
//!   version, and with its row's bytes while something listens; a listener
//!   comes or goes at the next take (`row-store.4`);
//! - a read between takes, by key, by row number or as a full pass, shows
//!   each row as the last take left it, not as the apply has made it since
//!   (`row-store.3`), long rows and rows made or removed since included;
//! - a seeded run against a plain model of rows, which keeps a copy of its
//!   rows at each take and works out each notice;
//! - with the `tally` feature, a copy is saved once a row a window.

extern crate alloc;

use alloc::collections::BTreeMap;

use kernel::{Chunks, Effects, Entry, Group, GroupOpts, Input, Notice};
use wire::batch::{begin, seal, Head};
use wire::change::{put_change, put_steps, Type};
use wire::edit::{remove_at, set_at, Edit, Step};
use wire::record::{put_change_record, Numbers};
use wire::value::{put_value, Value, NAN};
use wire::{Keys, Reader, Version};

mod common;
use common::group;

const RES: [u8; 16] = [5; 16];
const OPTS: GroupOpts = GroupOpts { resource: RES, group: 1, slots: 16, held: (0, 16) };

fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

fn v(seq: u64) -> Version {
    Version::new(0, seq).unwrap()
}

/// The row key of key `k`: two steps, a partition and the key's name.
fn rows(k: u32) -> [Step<'static>; 2] {
    let names = ["k0", "k1", "k2", "k3", "k4", "k5"];
    [Step::Text("p"), Step::Text(names[usize::try_from(k).unwrap()])]
}

/// A row key's bytes as the index and a place hold them (SHAPES 5.1).
fn key_bytes(k: u32) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, &rows(k));
    out
}

/// A notice as a test reads it: its flags, row, version and bytes.
type Noted = (u8, u32, Version, Option<Vec<u8>>);

/// One record: an update (a whole-row set when its path is empty) or a
/// remove (a whole row's when its path is empty), on key `k`.
#[derive(Clone, Debug)]
struct Rec {
    k: u32,
    path: Vec<&'static str>,
    value: Option<Vec<u8>>,
}

fn set(k: u32, path: &[&'static str], value: &Value) -> Rec {
    Rec { k, path: path.to_vec(), value: Some(enc(value)) }
}

fn remove(k: u32, path: &[&'static str]) -> Rec {
    Rec { k, path: path.to_vec(), value: None }
}

fn row(a: i32, b: &str) -> Value {
    Value::Object(vec![("a".into(), Value::Int(a)), ("b".into(), Value::Text(b.into()))])
}

/// One group on one copy, fed committed entries in order as a follower.
struct Run {
    g: Group,
    c: Chunks,
    fx: Effects,
    index: u64,
    next: u64,
    seq: u64,
}

impl Run {
    fn new() -> Run {
        Run { g: group(&OPTS), c: Chunks::new(), fx: Effects::new(), index: 0, next: 1, seq: 0 }
    }

    /// Applies one entry of `recs`, each stamped with the next sequence,
    /// and gives the notices it made.
    fn apply(&mut self, recs: &[Rec]) -> u32 {
        let mut out = Vec::new();
        begin(&mut out);
        for r in recs {
            self.seq += 1;
            let mut bytes = Vec::new();
            let mut keys = Keys::new();
            let path: Vec<Step<'_>> = r.path.iter().map(|s| Step::Text(s)).collect();
            let ty = if r.value.is_some() { Type::Update } else { Type::Remove };
            put_change(&mut bytes, &rows(r.k), &path, None, r.value.as_deref());
            let change = Reader::new(&bytes).change(ty, false, &mut keys).unwrap();
            let numbers = Numbers { stream: 1, number: self.seq, floor: self.seq.saturating_sub(4) };
            put_change_record(&mut out, self.seq, &numbers, &change);
        }
        let head = Head { resource: RES, group: OPTS.group, term: 1, base: self.next, time: 0 };
        seal(&mut out, &head, u32::try_from(recs.len()).unwrap()).unwrap();
        self.index += 1;
        self.next += u64::try_from(recs.len()).unwrap();
        self.g.step(&mut self.c, Input::Apply(Entry { index: self.index, term: 1, data: &out }), &mut self.fx);
        self.fx.made
    }

    /// A take: each notice's flags, row, version and bytes, and whether
    /// something listened.
    fn take(&mut self) -> (Vec<Noted>, bool) {
        self.g.step(&mut self.c, Input::Take, &mut self.fx);
        let arena = &self.fx.arena;
        let span = |at: u32, len: u32| usize::try_from(at).unwrap()..usize::try_from(at + len).unwrap();
        let bytes = |n: &Notice| n.bytes.map(|s| arena[span(s.at, s.len)].to_vec());
        let notices = self.fx.notices.iter().map(|n| (n.flags, n.row, n.version, bytes(n))).collect();
        (notices, self.fx.listened)
    }

    fn listen(&mut self, on: bool) {
        self.g.step(&mut self.c, Input::Listen(on), &mut self.fx);
    }

    /// Key `k`'s row as of the last take.
    fn read(&self, k: u32) -> Option<(Version, Vec<u8>)> {
        let mut out = Vec::new();
        self.g.read(&self.c, &key_bytes(k), &mut out).map(|(v, b)| (v, b.to_vec()))
    }

    /// Row `row`'s key as of the last take.
    fn key_at(&self, row: u32) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        self.g.key_at(&self.c, row, &mut out).map(<[u8]>::to_vec)
    }

    /// Every row there as of the last take: its number, key, version and
    /// value's bytes.
    fn pass(&self) -> Vec<(u32, Vec<u8>, Version, Vec<u8>)> {
        let mut out = Vec::new();
        self.g.read_pass(&self.c, &mut |r, k, v, b| out.push((r, k.to_vec(), v, b.to_vec())));
        out
    }
}

/// Between takes the reads show the rows as the last take left them: a
/// row edited since, long or inline, shows its old version and bytes; a
/// row made since is not there and its row number names no key; a row
/// removed since is still there; a row removed before the take and set
/// again since is not. The next take shows them as applied.
#[test]
fn a_read_between_takes_shows_the_rows_as_of_the_last_take() {
    let mut r = Run::new();
    let long = "x".repeat(120);
    r.apply(&[set(0, &[], &row(1, "a")), set(1, &[], &row(1, &long)), set(2, &[], &row(1, "c")), remove(2, &[])]);
    assert_eq!((r.read(0), r.key_at(0), r.pass()), (None, None, vec![]), "nothing taken yet");
    r.take();
    assert_eq!(r.g.taken(), 1);
    let at_take = r.pass();
    let one = enc(&row(1, "a"));
    let long1 = enc(&row(1, &long));
    assert_eq!(at_take, vec![(0, key_bytes(0), v(1), one.clone()), (1, key_bytes(1), v(2), long1.clone())]);
    // Edits after the take: a field write of row 0, two of the long row,
    // which grows, row 2 set again, a new row 3, and row 0 removed.
    r.apply(&[
        set(0, &["a"], &Value::Int(2)),
        set(1, &["b"], &Value::Text("y".repeat(200))),
        set(1, &["a"], &Value::Int(3)),
    ]);
    r.apply(&[set(2, &[], &row(2, "c")), set(3, &[], &row(1, "d")), remove(0, &[])]);
    assert_eq!(r.read(0), Some((v(1), one.clone())), "removed since, so still there");
    assert_eq!(r.read(1), Some((v(2), long1.clone())), "the long row as it was");
    assert_eq!(r.read(2), None, "removed before the take, set again since");
    assert_eq!((r.read(3), r.key_at(3)), (None, None), "made since");
    assert_eq!((r.key_at(0), r.key_at(2), r.key_at(9)), (Some(key_bytes(0)), Some(key_bytes(2)), None));
    assert_eq!(r.pass(), at_take);
    #[cfg(feature = "tally")]
    assert_eq!(r.g.tally().touched.saved, 3, "one copy a row edited in the window: rows 0, 1 and 2");
    let (notices, listened) = r.take();
    assert_eq!((notices.len(), listened), (6, false));
    assert_eq!(r.g.taken(), 3);
    assert_eq!(r.read(0), None);
    let long3 = set_field(&set_field(&long1, "b", &Value::Text("y".repeat(200))), "a", &Value::Int(3));
    assert_eq!(r.read(1), Some((v(7), long3)));
    assert_eq!(r.read(2), Some((v(8), enc(&row(2, "c")))));
    assert_eq!((r.read(3), r.key_at(3)), (Some((v(9), enc(&row(1, "d")))), Some(key_bytes(3))));
}

/// `value` with field `name` set to `to`, by `wire`'s edit.
fn set_field(value: &[u8], name: &str, to: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    match set_at(value, &[Step::Text(name)][..], &enc(to), &mut out).unwrap() {
        Edit::Changed => out,
        Edit::Same => value.to_vec(),
    }
}

/// A take hands on the window; a listener's switch waits for the next
/// take, and from then each notice of a record that changed its row and
/// left it there carries the row's bytes (`row-store.4`).
#[test]
fn a_listener_comes_and_goes_at_the_next_take() {
    let mut r = Run::new();
    let (u, rm, same, gone) = (Type::Update.code(), Type::Remove.code(), Notice::SAME, Notice::GONE);
    r.listen(true);
    r.apply(&[set(0, &[], &row(1, "a"))]);
    let (n, listened) = r.take();
    assert_eq!((n, listened), (vec![(u, 0, v(1), None)], false), "the switch waits for the take");
    r.apply(&[set(0, &["a"], &Value::Int(1)), set(0, &["a"], &Value::Int(2)), remove(0, &["b"]), remove(0, &[])]);
    r.listen(false);
    r.apply(&[set(0, &[], &row(5, "e"))]);
    let (n, listened) = r.take();
    let two = set_field(&enc(&row(1, "a")), "a", &Value::Int(2));
    let mut no_b = Vec::new();
    assert_eq!(remove_at(&two, &[Step::Text("b")][..], &mut no_b), Ok(Edit::Changed));
    let want = vec![
        (u | same, 0, v(2), None),
        (u, 0, v(3), Some(two)),
        (rm, 0, v(4), Some(no_b)),
        (rm | gone, 0, v(5), None),
        (u, 0, v(6), Some(enc(&row(5, "e")))),
    ];
    assert_eq!((n, listened), (want, true));
    r.apply(&[set(0, &["a"], &Value::Int(7))]);
    let (n, listened) = r.take();
    assert_eq!((n, listened), (vec![(u, 0, v(7), None)], false), "the listener left at the take");
    let (n, listened) = r.take();
    assert_eq!((n, listened), (vec![], false), "an empty window");
}

/// The float in its one form (SHAPES 4): a NaN written over a NaN leaves
/// the leaf, or the whole row, as it was (bit 3), and -0 written over 0, or
/// 0 over -0, changes it, as `Object.is` reads them (SHAPES 10.6). The
/// kernel holds no float: it compares the bytes, which one form makes
/// `Object.is` (step B11).
#[test]
fn a_nan_over_a_nan_is_as_it_was_and_minus_zero_is_not_zero() {
    let mut r = Run::new();
    let (u, same) = (Type::Update.code(), Notice::SAME);
    let (nan, minus_zero, zero) = (Value::Float(NAN), Value::Float(1 << 63), Value::Int(0));
    let x = |v: &Value| Value::Object(vec![("x".into(), v.clone())]);
    r.apply(&[
        set(0, &[], &x(&nan)),
        set(0, &["x"], &nan),
        set(0, &["x"], &minus_zero),
        set(0, &["x"], &minus_zero),
        set(0, &["x"], &zero),
        set(0, &["x"], &minus_zero),
    ]);
    r.apply(&[set(1, &[], &nan), set(1, &[], &nan), set(1, &[], &minus_zero), set(1, &[], &zero), set(1, &[], &zero)]);
    let (n, _) = r.take();
    let flags: Vec<u8> = n.iter().map(|w| w.0).collect();
    assert_eq!(flags, [u, u | same, u, u | same, u, u, u, u | same, u, u, u | same]);
    assert_eq!(r.read(0).map(|(_, b)| b), Some(enc(&x(&minus_zero))));
    assert_eq!(r.read(1).map(|(_, b)| b), Some(enc(&zero)));
}

/// A small seeded source of numbers.
struct Seeded(u64);

impl Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

/// A plain model of one group's rows: each key's row number, version and
/// bytes (none once removed), the rows as of the last take, the notices of
/// the open window, and the listener.
#[derive(Default)]
struct Model {
    rows: BTreeMap<u32, (u32, Version, Option<Vec<u8>>)>,
    made: u32,
    taken: BTreeMap<u32, (u32, Version, Option<Vec<u8>>)>,
    window: Vec<Noted>,
    listening: bool,
    next: Option<bool>,
    seq: u64,
}

impl Model {
    /// Applies one record at version `v`, and works out its notice.
    fn apply(&mut self, rec: &Rec, v: Version) {
        let ty = if rec.value.is_some() { Type::Update } else { Type::Remove };
        let whole = rec.path.is_empty();
        let (row, old) = match self.rows.get(&rec.k) {
            Some(&(row, _, ref b)) => (row, b.clone()),
            None if whole && rec.value.is_some() => {
                self.made += 1;
                (self.made - 1, None)
            }
            None => return,
        };
        let (new, same) = match (&old, &rec.value) {
            (_, Some(value)) if whole => (Some(value.clone()), false),
            (Some(_), None) if whole => (None, false),
            (None, _) => return,
            (Some(b), value) => {
                let path: Vec<Step<'_>> = rec.path.iter().map(|s| Step::Text(s)).collect();
                let mut out = Vec::new();
                let edit = match value {
                    Some(value) => set_at(b, &path[..], value, &mut out),
                    None => remove_at(b, &path[..], &mut out),
                };
                match edit.unwrap() {
                    Edit::Same => (Some(b.clone()), true),
                    Edit::Changed => (Some(out), false),
                }
            }
        };
        let gone = new.is_none();
        let flags = ty.code() | if same { Notice::SAME } else { 0 } | if gone { Notice::GONE } else { 0 };
        let bytes = (self.listening && !same && !gone).then(|| new.clone().unwrap());
        self.window.push((flags, row, v, bytes));
        self.rows.insert(rec.k, (row, v, new));
    }

    fn take(&mut self) -> (Vec<Noted>, bool) {
        let listened = self.listening;
        if let Some(on) = self.next.take() {
            self.listening = on;
        }
        self.taken = self.rows.clone();
        (core::mem::take(&mut self.window), listened)
    }
}

/// A random record on one of six keys: whole sets, some long, field writes
/// of `a` (some writing what is there; ints, floats, bytes and arrays),
/// field removes of `b`, and whole
/// removes. Records on a row not there change nothing.
fn seeded_rec(r: &mut Seeded) -> Rec {
    let k = u32::try_from(r.below(6)).unwrap();
    let n = i32::try_from(r.below(4)).unwrap();
    match r.below(10) {
        0..=3 => {
            let b = if r.below(3) == 0 { "l".repeat(100) } else { "s".into() };
            set(k, &[], &row(n, &b))
        }
        4..=6 => {
            // Since step B11 a field may hold a float, an array or bytes:
            // the one NaN and -0 among them, so a write of what is there
            // compares as `Object.is` does.
            let a = match r.below(6) {
                0 | 1 => Value::Int(n),
                2 => Value::Float(NAN),
                3 => Value::Float(1 << 63),
                4 => Value::Bytes(vec![u8::try_from(n).unwrap()]),
                _ => Value::Array(vec![Value::Int(n), Value::Bytes(vec![])]),
            };
            set(k, &["a"], &a)
        }
        7 => remove(k, &["b"]),
        _ => remove(k, &[]),
    }
}

/// On seeded runs of entries, takes and listener switches, after every
/// step the reads by key, by row number and the full pass show the rows
/// as the model kept them at the last take, and every take hands on the
/// notices the model worked out, with the bytes it worked out.
#[test]
fn seeded_reads_and_takes_agree_with_a_plain_model() {
    for seed in 1..=60 {
        let mut s = Seeded(seed);
        let mut r = Run::new();
        let mut m = Model::default();
        for step in 0..80 {
            let at = format!("seed {seed}, step {step}");
            match s.below(6) {
                0 => {
                    let got = r.take();
                    assert_eq!(got, m.take(), "{at}: the take");
                    assert_eq!(r.g.taken(), r.g.applied(), "{at}");
                }
                1 => {
                    let on = s.below(2) == 0;
                    r.listen(on);
                    m.next = Some(on);
                }
                _ => {
                    let recs: Vec<Rec> = (0..1 + s.below(4)).map(|_| seeded_rec(&mut s)).collect();
                    let before = m.window.len();
                    for rec in &recs {
                        m.seq += 1;
                        m.apply(rec, v(m.seq));
                    }
                    let made = r.apply(&recs);
                    assert_eq!(usize::try_from(made).unwrap(), m.window.len() - before, "{at}: the notices made");
                }
            }
            for k in 0..6 {
                let want = m.taken.get(&k).and_then(|(_, v, b)| b.clone().map(|b| (*v, b)));
                assert_eq!(r.read(k), want, "{at}: key {k}");
            }
            for row in 0..8 {
                let want = m.taken.iter().find(|(_, t)| t.0 == row).map(|(&k, _)| key_bytes(k));
                assert_eq!(r.key_at(row), want, "{at}: row {row}");
            }
            let mut want: Vec<_> =
                m.taken.iter().filter_map(|(&k, (row, v, b))| b.clone().map(|b| (*row, key_bytes(k), *v, b))).collect();
            want.sort();
            let mut got = r.pass();
            got.sort();
            assert_eq!(got, want, "{at}: the full pass");
        }
    }
}
