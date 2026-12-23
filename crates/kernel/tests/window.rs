//! The take, listen and the reads as of the last take (DESIGN 2.2, 2.3,
//! 2.4; ROWSTORE part 2; the leader-path page's E13), as step B8 builds
//! them, through the door:
//!
//! - a take hands on the window's notices, one a row since
//!   spec/SURFACE.md 5.15, each with its flags, row and version, and with
//!   its row's bytes while something listens; a listener comes or goes at
//!   the next take (`row-store.4`);
//! - since the server's S6 (DESIGN 6, "The server's S6, its kernel
//!   half"), a notice in a take while something listens carries the row
//!   as the last take left it (bit 2, field 5), since 5.15 every one; a take
//!   something listens to whose window had nothing listening at some
//!   moment since the take before gives each row its notices named, once,
//!   to read again, in their place (kind 8); a key removed and added again
//!   in one take keeps its row number; and the count of rows there as of
//!   the last take (call 6, form 4);
//! - a read between takes, by key, by row number or as a full pass, shows
//!   each row as the last take left it, not as the apply has made it since
//!   (`row-store.3`), long rows and rows made or removed since included;
//! - a seeded run against a plain model of rows, which keeps a copy of its
//!   rows at each take and works out each notice, folded one a row
//!   (`common::fold`);
//! - with the `tally` feature, a copy is saved once a row a window.

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};

use kernel::{Chunks, Effects, Entry, Group, GroupOpts, Input, Notice};
use wire::batch::{begin, seal, Head};
use wire::change::{put_change, put_steps, Type};
use wire::edit::{remove_at, set_at, Edit, Step};
use wire::record::{put_change_record, Numbers};
use wire::value::{put_value, Value, NAN};
use wire::{Keys, Reader, Version};

mod common;
use common::fold::one_a_row;
use common::group;

const RES: [u8; 16] = [5; 16];
const OPTS: GroupOpts = GroupOpts { resource: RES, group: 1, slots: 16, held: (0, 16), key: kernel::index::Key::FIXED };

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

/// A notice as a test reads it: its flags, row, version and bytes, and
/// with bit 2 its row's bytes before, empty for no row.
type Noted = (u8, u32, Version, Option<Vec<u8>>, Option<Vec<u8>>);

/// A row a take gives to read again: its number, and its version and
/// bytes as the take before left it, or none.
type Reread = (u32, Option<Row>);

/// A row as a read gives it: its version and bytes.
type Row = (Version, Vec<u8>);

/// What a take gave: its notices, whether something listened in its
/// window, and its rows to read again.
#[derive(Debug, Default, PartialEq, Eq)]
struct Took {
    notices: Vec<Noted>,
    listened: bool,
    again: Vec<Reread>,
}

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

    /// A take: each notice's flags, row, version, bytes and bytes
    /// before, whether something listened, and the rows to read again.
    /// Each notice with bit 2 takes the next span of bytes before, and
    /// there is one such span a notice with bit 2.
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

    /// Row `row`'s key and its row as of the last take, as call 6's form 2
    /// reads them.
    fn by_number(&self, row: u32) -> Option<(Vec<u8>, Option<Row>)> {
        let key = self.key_at(row)?;
        let mut out = Vec::new();
        Some((key.clone(), self.g.read(&self.c, &key, &mut out).map(|(v, b)| (v, b.to_vec()))))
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
/// `Object.is` (step B11). Each record alone in its take, so its row's
/// notice is its own (spec/SURFACE.md 5.15).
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

/// A row the open window saved for a record that moved nothing (a refused
/// field edit) notes where its notice would go, and another row's notice
/// takes that place; the row's later record checks the place names it,
/// so gets its own notice, not the other row's (spec/SURFACE.md 5.15, pick
/// 3: the index is taken only when it names the row).
#[test]
fn a_row_saved_by_a_refused_edit_gets_its_own_notice() {
    let mut r = Run::new();
    r.apply(&[set(0, &[], &row(1, "a")), set(1, &[], &row(1, "b"))]);
    r.take();
    let made = r.apply(&[remove(0, &["toString"]), set(1, &["a"], &Value::Int(2)), set(0, &["a"], &Value::Int(3))]);
    assert_eq!(made, 2, "the refused edit moves nothing");
    let u = Type::Update.code();
    let notices = vec![(u, 1, v(4), None, None), (u, 0, v(5), None, None)];
    assert_eq!(r.take(), Took { notices, ..Took::default() });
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
/// the open window and the rows they named, and the listener, with
/// whether it was switched off since the last take.
#[derive(Default)]
struct Model {
    rows: BTreeMap<u32, (u32, Version, Option<Vec<u8>>)>,
    made: u32,
    taken: BTreeMap<u32, (u32, Version, Option<Vec<u8>>)>,
    window: Vec<Noted>,
    noticed: BTreeSet<u32>,
    listening: bool,
    next: Option<bool>,
    off: bool,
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
        // A row's first notice in the window, while something listens,
        // carries the row as the last take left it: empty for no row.
        let first = self.noticed.insert(row);
        let before =
            (self.listening && first).then(|| self.taken.get(&rec.k).and_then(|t| t.2.clone()).unwrap_or_default());
        let flags = ty.code()
            | if same { Notice::SAME } else { 0 }
            | if gone { Notice::GONE } else { 0 }
            | if before.is_some() { Notice::BEFORE } else { 0 };
        let bytes = (self.listening && !same && !gone).then(|| new.clone().unwrap());
        self.window.push((flags, row, v, bytes, before));
        self.rows.insert(rec.k, (row, v, new));
    }

    fn listen(&mut self, on: bool) {
        self.next = Some(on);
        self.off |= !on;
    }

    /// A take: the window's notices, folded one a row; or, when something
    /// listens at it and nothing listened at some moment since the take
    /// before, each row they named, once, in row number order, as the last
    /// take left it.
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
            let by_row = |rows: &BTreeMap<u32, (u32, Version, Option<Vec<u8>>)>| {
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

    /// The rows there as of the last take.
    fn count(&self) -> u64 {
        u64::try_from(self.taken.values().filter(|t| t.2.is_some()).count()).unwrap()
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
/// step the reads by key, by row number and the full pass, and the count,
/// show the rows as the model kept them at the last take, and every take
/// hands on the notices the model worked out, with the bytes and the bytes
/// before it worked out, or the rows to read again it worked out.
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
                    m.listen(on);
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
            assert_eq!(r.g.count(), m.count(), "{at}: the count");
        }
    }
}
