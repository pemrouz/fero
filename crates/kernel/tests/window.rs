//! The take, listen and the reads as of the last take (DESIGN 2.2, 2.3,
//! 2.4; ROWSTORE part 2; the leader-path page's E13) through the door:
//!
//! - a take hands on the window's notices, one a row, each with its
//!   flags, row and version, and with its row's bytes while something
//!   listens; a listener comes or goes at the next take (`row-store.4`);
//! - while something listens, every notice in a take carries the row as
//!   the last take left it (bit 2, field 5); a take something listens to
//!   whose window had nothing listening at some moment since the take
//!   before names each row its records moved, once, to read again, in
//!   their place (kind 8); a key removed and added again in one take keeps
//!   its row number; and the count of rows there as of the last take (call
//!   6, form 4);
//! - a read between takes, by key, by row number or as a full pass, shows
//!   each row as the last take left it, not as the apply has made it since
//!   (`row-store.3`), long rows and rows made or removed since included;
//! - a seeded run against a plain model of rows, which keeps a copy of its
//!   rows at each take and works out each notice, folded one a row
//!   (`common::notices`);
//! - with the `tally` feature, a copy is saved once a row a window.

use kernel::{GroupOpts, Notice};
use wire::change::Type;
use wire::edit::{set_at, Edit, Step};
use wire::value::{Value, NAN};
use wire::Version;

mod common;
use common::ask::{enc, key, v, P, S};
use common::bench::OPTS;
use common::draw::Seeded;
use common::notices::{changes, entry, Copy, Model, Rec, Took};

/// The key of row `k`.
fn key_bytes(k: u32) -> Vec<u8> {
    key(P, &format!("k{k}"))
}

fn set(k: u32, path: &[&str], value: &Value) -> Rec {
    Rec { value: Some(enc(value)), ..remove(k, path) }
}

fn remove(k: u32, path: &[&str]) -> Rec {
    Rec { key: key_bytes(k), path: path.iter().map(|&s| S::from(s)).collect(), value: None }
}

fn row(a: i32, b: &str) -> Value {
    Value::Object(vec![("a".into(), Value::Int(a)), ("b".into(), Value::Text(b.into()))])
}

/// A row as a read gives it: its version and bytes.
type Row = (Version, Vec<u8>);

/// One copy, fed entries of records with the sequences in order, as a
/// follower.
struct Run {
    copy: Copy,
    /// The next entry's index, and its first record's sequence.
    index: u64,
    next: u64,
}

impl core::ops::Deref for Run {
    type Target = Copy;
    fn deref(&self) -> &Copy {
        &self.copy
    }
}

impl core::ops::DerefMut for Run {
    fn deref_mut(&mut self) -> &mut Copy {
        &mut self.copy
    }
}

impl Run {
    fn new() -> Run {
        Run { copy: Copy::new(&GroupOpts { slots: 16, held: (0, 16), ..OPTS }), index: 1, next: 1 }
    }

    /// Applies one entry of `recs`, each stamped with the next sequence,
    /// and gives the notices it made.
    fn apply(&mut self, recs: &[Rec]) -> u32 {
        let made = self.copy.apply(self.index, &entry(self.next, recs));
        self.index += 1;
        self.next += u64::try_from(recs.len()).unwrap();
        made
    }

    /// Row `row`'s key and its row as of the last take, as call 6's form 2
    /// reads them.
    fn by_number(&self, row: u32) -> Option<(Vec<u8>, Option<Row>)> {
        let key = self.key_at(row)?;
        let read = self.copy.read(&key);
        Some((key, read))
    }

    /// Key `k`'s row as of the last take.
    fn read(&self, k: u32) -> Option<Row> {
        self.copy.read(&key_bytes(k))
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
    let t = r.take();
    // One notice a row the window's records moved (spec/SURFACE.md 5.15):
    // rows 0, 1, 2 and 3.
    assert_eq!((t.notices.len(), t.listened, t.again.len()), (4, false, 0));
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
/// take, and from then each row's one notice (spec/SURFACE.md 5.15)
/// carries the row's bytes as the take leaves it, unless it is gone or as
/// it was (`row-store.4`), and the row as the last take left it (bit 2).
/// The take that turns listening on gives its window's rows to read again
/// in place of its lean notices.
#[test]
fn a_listener_comes_and_goes_at_the_next_take() {
    let mut r = Run::new();
    let (u, b) = (Type::Update.code(), Notice::BEFORE);
    r.listen(true);
    r.apply(&[set(0, &[], &row(1, "a"))]);
    let want = Took { again: vec![(0, None)], ..Took::default() };
    assert_eq!(r.take(), want, "the switch waits for the take, which gives row 0 to read again: it was not there");
    r.apply(&[set(0, &["a"], &Value::Int(1)), set(0, &["a"], &Value::Int(2)), remove(0, &["b"]), remove(0, &[])]);
    r.listen(false);
    r.apply(&[set(0, &[], &row(5, "e"))]);
    // Five records on row 0, a field written as it was, written, a field
    // removed, the row removed and made again: one notice, the last
    // record's type and version, the row as the take leaves it and as the
    // last take left it.
    let notices = vec![(u | b, 0, v(6), Some(enc(&row(5, "e"))), Some(enc(&row(1, "a"))))];
    assert_eq!(r.take(), Took { notices, listened: true, again: vec![] }, "nothing listens at this take");
    r.apply(&[set(0, &["a"], &Value::Int(7))]);
    let notices = vec![(u, 0, v(7), None, None)];
    assert_eq!(r.take(), Took { notices, ..Took::default() }, "the listener left at the take");
    assert_eq!(r.take(), Took::default(), "an empty window");
}

/// Rows numbered 0 to 3, each set once, and taken.
fn four_rows(r: &mut Run) {
    r.apply(&[
        set(0, &[], &row(1, "a")),
        set(1, &[], &row(1, "b")),
        set(2, &[], &row(1, "c")),
        set(3, &[], &row(1, "d")),
    ]);
    r.take();
    assert_eq!(r.g.count(), 4);
}

/// The take that turns listening on (SHAPES 10.3 kind 8): its window was
/// made while nothing listened, so in place of its lean notices it gives
/// each row they named, once, in row number order, with the row as the
/// take before left it, or no row. A row edited twice is named once; a
/// row the window made has no row before; a row a refused field edit
/// saved and no record moved is not named; and the reads by number show
/// each row as it is now. Then the window listens: each row's one notice
/// carries its row before, a row first saved by a refused edit among them
/// (spec/SURFACE.md 5.15).
#[test]
fn the_take_that_turns_listening_on_gives_each_row_to_read_again() {
    let mut r = Run::new();
    four_rows(&mut r);
    r.listen(true);
    r.apply(&[
        set(2, &["a"], &Value::Int(2)),
        remove(3, &["toString"]),
        set(4, &[], &row(1, "e")),
        set(0, &["a"], &Value::Int(2)),
        set(2, &["a"], &Value::Int(3)),
        remove(1, &[]),
    ]);
    let old = |k: u32, name: &str| Some((v(u64::from(k) + 1), enc(&row(1, name))));
    let again = vec![(0, old(0, "a")), (1, old(1, "b")), (2, old(2, "c")), (4, None)];
    assert_eq!(r.take(), Took { again, ..Took::default() });
    assert_eq!(r.g.count(), 4, "row 1 went and row 4 came");
    assert_eq!(r.by_number(1), Some((key_bytes(1), None)), "row 1 is gone now");
    assert_eq!(r.by_number(2), Some((key_bytes(2), Some((v(9), enc(&row(3, "c")))))));
    assert_eq!(r.by_number(4), Some((key_bytes(4), Some((v(7), enc(&row(1, "e")))))));
    // Listened from here: each row's one notice carries its row before.
    let (u, rm, b) = (Type::Update.code(), Type::Remove.code(), Notice::BEFORE);
    r.apply(&[
        remove(3, &["toString"]),
        set(3, &["a"], &Value::Int(5)),
        set(3, &["a"], &Value::Int(6)),
        set(1, &[], &row(7, "b")),
    ]);
    r.apply(&[remove(4, &[])]);
    let notices = vec![
        (u | b, 3, v(13), Some(enc(&row(6, "d"))), Some(enc(&row(1, "d")))),
        (u | b, 1, v(14), Some(enc(&row(7, "b"))), Some(vec![])),
        (rm | Notice::GONE | b, 4, v(15), None, Some(enc(&row(1, "e")))),
    ];
    assert_eq!(r.take(), Took { notices, listened: true, again: vec![] });
    assert_eq!(r.g.count(), 4, "row 1 came back and row 4 went");
}

/// A record the fold leaves as nothing names no row in kind 8, and a record
/// that leaves the row as it was does (SHAPES 10.3 kind 8): a whole set of
/// an equal value, or a remove of a field the row has not. Its notice
/// carries the same flag, so it names its row, with the row as the last
/// take left it. Each rides the take that turns listening on.
#[test]
fn a_set_of_an_equal_value_names_its_row_in_kind_8_and_a_refused_edit_names_none() {
    let mut r = Run::new();
    four_rows(&mut r);
    r.listen(true);
    // Row 0 set to the value it has, and row 2 a remove of a field it has
    // not: both leave the row as it was and move its version. Row 1 a
    // refused field edit, and a remove of a row not there: nothing.
    r.apply(&[set(0, &[], &row(1, "a")), remove(1, &["toString"]), remove(2, &["nothing"]), remove(5, &[])]);
    let old = |k: u32, name: &str| Some((v(u64::from(k) + 1), enc(&row(1, name))));
    let took = r.take();
    assert_eq!(took, Took { again: vec![(0, old(0, "a")), (2, old(2, "c"))], ..Took::default() });
}

/// The regression for listening that goes off and comes back between two
/// takes (SHAPES 10.3 kind 8; `data`'s BACKING B5, widened): records
/// applied while the window listened, then listening off and on again
/// before the take, as a view disposed and a new one made does. The take
/// gives the rows to read again, not notices. The same when listening goes
/// off at one take, a take nothing listens to comes between, and it comes
/// back before the next. A switch on and off between two takes gives
/// notices, since nothing listens at the take.
#[test]
fn listening_off_and_on_between_two_takes_gives_rows_to_read_again() {
    let mut r = Run::new();
    four_rows(&mut r);
    r.listen(true);
    r.take();
    r.apply(&[set(0, &["a"], &Value::Int(2))]);
    r.listen(false);
    r.apply(&[set(1, &["a"], &Value::Int(2))]);
    r.listen(true);
    r.apply(&[set(0, &["a"], &Value::Int(3))]);
    let old = |k: u32, name: &str| Some((v(u64::from(k) + 1), enc(&row(1, name))));
    let t = r.take();
    assert_eq!(t, Took { listened: true, again: vec![(0, old(0, "a")), (1, old(1, "b"))], ..Took::default() });
    // The next window listens all through: notices.
    r.apply(&[set(2, &["a"], &Value::Int(2))]);
    let t = r.take();
    assert_eq!((t.notices.len(), t.again.len(), t.listened), (1, 0, true));
    // Off at one take, a take nothing listens to, then on again.
    r.listen(false);
    r.take();
    r.apply(&[set(3, &["a"], &Value::Int(2))]);
    assert_eq!(r.take().notices.len(), 1, "nothing listens at this take");
    r.apply(&[set(3, &["a"], &Value::Int(3))]);
    r.listen(true);
    let t = r.take();
    assert_eq!(t, Took { again: vec![(3, Some((v(9), enc(&row(2, "d")))))], ..Took::default() });
    // On and off between two takes: nothing listens at the take.
    r.listen(false);
    r.take();
    r.apply(&[set(2, &["a"], &Value::Int(4))]);
    r.listen(true);
    r.listen(false);
    let t = r.take();
    assert_eq!((t.notices.len(), t.again.len(), t.listened), (1, 0, false));
}

/// A key removed and added again within one take keeps its row number
/// (SHAPES 10.1; `data`'s BACKING B6, its converse), so one take never
/// names one key at two numbers: with notices, while something listens,
/// and with rows to read again, at the take that turns listening on.
#[test]
fn a_key_removed_and_added_again_in_one_take_keeps_its_row_number() {
    let mut r = Run::new();
    four_rows(&mut r);
    r.listen(true);
    r.take();
    let (u, b) = (Type::Update.code(), Notice::BEFORE);
    r.apply(&[remove(2, &[]), set(5, &[], &row(1, "f")), set(2, &[], &row(9, "c"))]);
    // Row 2's one notice, at its first record's place: removed and made
    // again, so there, with its last bytes (spec/SURFACE.md 5.15).
    let notices = vec![
        (u | b, 2, v(7), Some(enc(&row(9, "c"))), Some(enc(&row(1, "c")))),
        (u | b, 4, v(6), Some(enc(&row(1, "f"))), Some(vec![])),
    ];
    assert_eq!(r.take(), Took { notices, listened: true, again: vec![] });
    assert_eq!(r.by_number(2), Some((key_bytes(2), Some((v(7), enc(&row(9, "c")))))));
    // With rows to read again: off, then on, and the key removed and
    // added again in the window between.
    r.listen(false);
    r.take();
    r.listen(true);
    r.apply(&[remove(2, &[]), set(2, &[], &row(10, "c"))]);
    let t = r.take();
    assert_eq!(t, Took { again: vec![(2, Some((v(7), enc(&row(9, "c")))))], ..Took::default() });
    assert_eq!(r.by_number(2), Some((key_bytes(2), Some((v(9), enc(&row(10, "c")))))));
    assert_eq!(r.g.count(), 5);
}

/// The float in its one form (SHAPES 4): a NaN written over a NaN leaves
/// the leaf, or the whole row, as it was (bit 3), and -0 written over 0, or
/// 0 over -0, changes it, as `Object.is` reads them (SHAPES 10.6). The
/// kernel holds no float: it compares the bytes, which one form makes
/// `Object.is`. Each record alone in its take, so its row's notice is its
/// own (spec/SURFACE.md 5.15).
#[test]
fn a_nan_over_a_nan_is_as_it_was_and_minus_zero_is_not_zero() {
    let mut r = Run::new();
    let (u, same) = (Type::Update.code(), Notice::SAME);
    let (nan, minus_zero, zero) = (Value::Float(NAN), Value::Float(1 << 63), Value::Int(0));
    let x = |v: &Value| Value::Object(vec![("x".into(), v.clone())]);
    let recs = [
        set(0, &[], &x(&nan)),
        set(0, &["x"], &nan),
        set(0, &["x"], &minus_zero),
        set(0, &["x"], &minus_zero),
        set(0, &["x"], &zero),
        set(0, &["x"], &minus_zero),
        set(1, &[], &nan),
        set(1, &[], &nan),
        set(1, &[], &minus_zero),
        set(1, &[], &zero),
        set(1, &[], &zero),
    ];
    let mut flags = Vec::new();
    for rec in recs {
        r.apply(&[rec]);
        flags.extend(r.take().notices.iter().map(|w| w.0));
    }
    assert_eq!(flags, [u, u | same, u, u | same, u, u, u, u | same, u, u, u | same]);
    assert_eq!(r.read(0).map(|(_, b)| b), Some(enc(&x(&minus_zero))));
    assert_eq!(r.read(1).map(|(_, b)| b), Some(enc(&zero)));
}

/// A random value that is no object: an int, bytes, an array, the one NaN
/// or -0, so a write of what is there compares as `Object.is` does.
fn seeded_plain(r: &mut Seeded, n: i32) -> Value {
    match r.below(6) {
        0 | 1 => Value::Int(n),
        2 => Value::Float(NAN),
        3 => Value::Float(1 << 63),
        4 => Value::Bytes(vec![u8::try_from(n).unwrap()]),
        _ => Value::Array(vec![Value::Int(n), Value::Bytes(vec![])]),
    }
}

/// A random record on one of six keys: whole sets of an object, some long,
/// or of a plain value, field writes of `a`, field removes of `b`, and
/// whole removes. Records on a row not there change nothing.
fn seeded_rec(r: &mut Seeded) -> Rec {
    let k = u32::try_from(r.below(6)).unwrap();
    let n = i32::try_from(r.below(4)).unwrap();
    match r.below(10) {
        0 | 1 => set(k, &[], &seeded_plain(r, n)),
        2..=4 => {
            let b = if r.below(3) == 0 { "l".repeat(100) } else { "s".into() };
            set(k, &[], &row(n, &b))
        }
        5..=7 => set(k, &["a"], &seeded_plain(r, n)),
        8 => remove(k, &["b"]),
        _ => remove(k, &[]),
    }
}

/// On seeded runs of entries, takes and listener switches, after every
/// step the reads by key, by row number and the full pass, and the count,
/// show the rows as the model kept them at the last take, and every take
/// hands on the notices the model worked out, with the bytes and the bytes
/// before it worked out, or the rows to read again it worked out. Some
/// whole sets write the very value that is there.
#[test]
fn seeded_reads_and_takes_agree_with_a_plain_model() {
    let mut same = 0;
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
                    m.listen(on);
                }
                _ => {
                    let recs: Vec<Rec> = (0..1 + s.below(4)).map(|_| seeded_rec(&mut s)).collect();
                    let before = m.window.len();
                    for (rec, v, holds) in changes(&entry(r.next, &recs)) {
                        let n = m.window.len();
                        m.apply(&rec, v, holds);
                        same +=
                            usize::from(rec.path.is_empty() && m.window[n..].iter().any(|n| n.0 & Notice::SAME != 0));
                    }
                    let made = r.apply(&recs);
                    assert_eq!(usize::try_from(made).unwrap(), m.window.len() - before, "{at}: the notices made");
                }
            }
            for k in 0..6 {
                let want = m.taken.get(&key_bytes(k)).and_then(|(_, v, b)| b.clone().map(|b| (*v, b)));
                assert_eq!(r.read(k), want, "{at}: key {k}");
            }
            for row in 0..8 {
                let want = m.taken.iter().find(|(_, t)| t.0 == row).map(|(k, _)| k.clone());
                assert_eq!(r.key_at(row), want, "{at}: row {row}");
            }
            let mut want: Vec<_> =
                m.taken.iter().filter_map(|(k, (row, v, b))| b.clone().map(|b| (*row, k.clone(), *v, b))).collect();
            want.sort();
            let mut got = r.pass();
            got.sort();
            assert_eq!(got, want, "{at}: the full pass");
            assert_eq!(r.g.count(), u64::try_from(want.len()).unwrap(), "{at}: the count");
        }
    }
    assert!(same > 0, "no whole set wrote the value that is there");
}
