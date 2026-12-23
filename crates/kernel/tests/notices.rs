//! One notice a row a take (spec/SURFACE.md 5.15, pick 6), through the
//! door, on a leader that applies its batches from its tail rows and a
//! follower that applies them from their bytes:
//!
//! - N1: seeded takes against a plain model, which folds each record of
//!   each batch alone from the batch's bytes, works out the notice each
//!   record made before the step, a notice a record, and folds a take's
//!   notices one a row by pick 1's rule (`one_a_row`); the asks mix
//!   whole-row sets, some long, field sets and removes, whole removes,
//!   merges, `op.add`, room writes, sets with a ttl, touches and the
//!   expiries after them, rows set back to the bytes the last take left,
//!   rows made and removed in one take, and several batches between two
//!   takes, with a listener that comes and goes;
//! - N2: named cases, each row of pick 1's table among them, the order of
//!   a take's notices, and a row let go named in kind 8;
//! - N3: the listened take of one merge of n keys holds one notice and the
//!   row's bytes twice, before and after;
//! - N4: 7.2 item 30's merge: one of 13,000 keys of 5.14's shape is
//!   `too-large`, and the largest the judge takes, 12,008, holds one notice;
//!   and a listened merge on a row of about 9 MB, whose take passed 4 GiB
//!   and stopped the kernel before the step, takes.
//!
//! Every ask is in stream 1, numbered from 1 by the harness, with the
//! number before it 0, so no gap is ever met.

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};

use kernel::{Chunks, Effects, Entry, Group, GroupOpts, Input, Notice, Reply};
use wire::ask::{put_ask_more_write, put_ask_room_write, put_ask_touch, AskParts, Guard, Item};
use wire::change::{put_steps, Step, Type};
use wire::edit::{remove_at, set_at, Edit, Leaf};
use wire::op::Op;
use wire::record::Body;
use wire::value::{by_value, put_value, Value};
use wire::{Keys, Reader, Version};

mod common;
use common::fold::{one_a_row, Made, Noted};
use common::group;

const OPTS: GroupOpts =
    GroupOpts { resource: [9; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// The rows of room `p` the draw writes: `[p, name]`.
const ROWS: [&str; 6] = ["a", "b", "c", "d", "e", "f"];
/// The rows of room `r`, which the draw's room writes write.
const ROOM: [&str; 3] = ["x", "y", "z"];

fn enc(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, value);
    out
}

fn obj(fields: &[(&str, Value)]) -> Value {
    Value::Object(fields.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect())
}

fn int(n: i32) -> Value {
    Value::Int(n)
}

fn text(t: &str) -> Value {
    Value::Text(t.into())
}

/// The key of the row `[room, row]`.
fn key(room: &str, row: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, &[Step::Text(room), Step::Text(row)]);
    out
}

/// One write, as a test names it.
#[derive(Clone, Debug)]
enum A {
    /// A write on the row `[room, row]` at `path`: a set of these bytes (so
    /// a row can be set back to bytes a take left), or a remove with none;
    /// with a ttl when not 0, and an op on the value. With `touch`, a touch
    /// of the row with the ttl.
    Write {
        room: &'static str,
        row: String,
        path: Vec<String>,
        value: Option<Vec<u8>>,
        ttl: u64,
        op: Option<Op<'static>>,
        touch: bool,
    },
    /// `room.set(rows)` on room `r`, or `room.remove()` with none.
    Room(Option<Value>),
}

fn write(room: &'static str, row: &str, path: &[&str], value: Option<Vec<u8>>) -> A {
    A::Write {
        room,
        row: row.to_string(),
        path: path.iter().map(|s| (*s).to_string()).collect(),
        value,
        ttl: 0,
        op: None,
        touch: false,
    }
}

fn set(row: &str, path: &[&str], value: &Value) -> A {
    write("p", row, path, Some(enc(value)))
}

fn set_bytes(row: &str, bytes: Vec<u8>) -> A {
    write("p", row, &[], Some(bytes))
}

fn remove(row: &str, path: &[&str]) -> A {
    write("p", row, path, None)
}

impl A {
    fn in_room(self, r: &'static str) -> A {
        match self {
            A::Write { row, path, value, ttl, op, touch, .. } => A::Write { room: r, row, path, value, ttl, op, touch },
            a => a,
        }
    }

    fn op(self, o: Op<'static>) -> A {
        match self {
            A::Write { room, row, path, value, ttl, touch, .. } => {
                A::Write { room, row, path, value, ttl, op: Some(o), touch }
            }
            a => a,
        }
    }

    fn ttl(self, t: u64) -> A {
        match self {
            A::Write { room, row, path, value, op, touch, .. } => {
                A::Write { room, row, path, value, ttl: t, op, touch }
            }
            a => a,
        }
    }

    /// The write's bytes (SHAPES 7.5).
    fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        match self {
            A::Write { room, row, path, value, ttl, op, touch } => {
                let rows = [Step::Text(room), Step::Text(row)];
                if *touch {
                    put_ask_touch(&mut out, &rows, Guard::None, *ttl);
                    return out;
                }
                let path: Vec<Step<'_>> = path.iter().map(|s| Step::Text(s)).collect();
                let ty = if value.is_some() { Type::Update } else { Type::Remove };
                put_ask_more_write(&mut out, false, ty, &rows, &path, None, value.as_deref(), Guard::None, *ttl, *op);
            }
            A::Room(rows) => {
                let value = rows.as_ref().map(enc);
                let ty = if value.is_some() { Type::Update } else { Type::Remove };
                put_ask_room_write(&mut out, ty, &[Step::Text("r")], &[], None, value.as_deref(), Guard::None);
            }
        }
        out
    }
}

fn merge(row: &str, operand: &Value) -> A {
    set(row, &[], operand).op(Op::Merge)
}

fn add(row: &str, path: &[&str], n: i32) -> A {
    set(row, path, &int(n)).op(Op::Add)
}

fn with_ttl(row: &str, value: &Value, ttl: u64) -> A {
    set(row, &[], value).ttl(ttl)
}

fn touch(row: &str, ttl: u64) -> A {
    A::Write { room: "p", row: row.to_string(), path: vec![], value: None, ttl, op: None, touch: true }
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

/// One change record of a batch, as the model folds it.
#[derive(Clone, Debug)]
struct Rec {
    key: Vec<u8>,
    path: Vec<S>,
    value: Option<Vec<u8>>,
}

/// A batch's change records, read strictly, each with its version: an
/// expiry is a whole remove, a touch a whole-row set of the row's value.
fn records(data: &[u8]) -> Vec<(Rec, Version)> {
    let mut keys = Keys::new();
    let batch = wire::batch::read(data, &mut keys).expect("a sealed batch reads strictly");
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
        out.push((r, Version::new(0, rec.seq).unwrap()));
    }
    out
}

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

/// The plain model: each record folded alone, as the apply does, with the
/// notice it made before the step, and the rows as of the last take.
#[derive(Default)]
struct Model {
    rows: BTreeMap<Vec<u8>, Kept>,
    made: u32,
    taken: BTreeMap<Vec<u8>, Kept>,
    window: Vec<Made>,
    listening: bool,
    next: Option<bool>,
    off: bool,
}

impl Model {
    /// Applies each record of a batch's bytes `data`, in turn: how many
    /// moved a version.
    fn entry(&mut self, data: &[u8]) -> u32 {
        let before = self.window.len();
        for (rec, v) in records(data) {
            self.apply(&rec, v);
        }
        u32::try_from(self.window.len() - before).unwrap()
    }

    /// Applies one record at version `v`, and works out its notice as the
    /// kernel made it before the step.
    fn apply(&mut self, rec: &Rec, v: Version) {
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
        let flags = ty.code() | if same { Notice::SAME } else { 0 } | if new.is_none() { Notice::GONE } else { 0 };
        self.window.push((flags, row, v));
        self.rows.insert(rec.key.clone(), (row, v, new));
    }

    fn listen(&mut self, on: bool) {
        self.next = Some(on);
        self.off |= !on;
    }

    /// Each row there, by number: its bytes.
    fn by_row(rows: &BTreeMap<Vec<u8>, Kept>) -> BTreeMap<u32, Vec<u8>> {
        rows.values().filter_map(|(row, _, b)| b.clone().map(|b| (*row, b))).collect()
    }

    /// A take: the window's notices folded one a row; or, when something
    /// listens at it and nothing listened at some moment since the take
    /// before, each row a record of the window moved, once, in row number
    /// order, as the last take left it (kind 8, as before the step).
    fn take(&mut self) -> Took {
        let listened = self.listening;
        let window = core::mem::take(&mut self.window);
        let t = if self.next.unwrap_or(self.listening) && (self.off || !self.listening) {
            let named: BTreeSet<u32> = window.iter().map(|n| n.1).collect();
            let then = |row: u32| self.taken.values().find(|t| t.0 == row).and_then(|t| t.2.clone().map(|b| (t.1, b)));
            Took { notices: vec![], listened, again: named.into_iter().map(|row| (row, then(row))).collect() }
        } else {
            let notices = one_a_row(&window, &Model::by_row(&self.taken), &Model::by_row(&self.rows), listened);
            Took { notices, listened, again: vec![] }
        };
        if let Some(on) = self.next.take() {
            self.listening = on;
        }
        self.off = false;
        self.taken = self.rows.clone();
        t
    }
}

/// One group's copy.
struct Copy {
    g: Group,
    c: Chunks,
    fx: Effects,
}

impl Copy {
    fn new() -> Copy {
        Copy { g: group(&OPTS), c: Chunks::new(), fx: Effects::new() }
    }

    /// A take: what it gave, and the length of the arena its bytes sit in.
    fn take(&mut self) -> (Took, usize) {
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
        (Took { notices, listened: fx.listened, again }, fx.arena.len())
    }
}

/// A leader and a follower, the follower applying the leader's batches
/// from their bytes, beside the model.
struct T {
    lead: Copy,
    follow: Copy,
    m: Model,
    index: u64,
    /// The next number of stream 1.
    next: u64,
    clock: u64,
    keys: Keys,
}

impl T {
    fn new() -> T {
        let mut t = T {
            lead: Copy::new(),
            follow: Copy::new(),
            m: Model::default(),
            index: 0,
            next: 1,
            clock: 1_000,
            keys: Keys::new(),
        };
        let l = &mut t.lead;
        l.g.step(&mut l.c, Input::Gained { term: 1, tail: &[] }, &mut l.fx);
        // W is set at the term's first seal, before which a ttl is `retry`.
        l.g.step(&mut l.c, Input::Seal { clock: t.clock }, &mut l.fx);
        assert!(l.fx.batch.is_empty());
        t
    }

    /// Gives `asks` through the leader's door, one step each.
    fn asks(&mut self, asks: &[A]) {
        for a in asks {
            let bytes = a.bytes();
            let number = self.next;
            self.next += 1;
            let w = Reader::new(&bytes).ask_write(&mut self.keys).expect("a test's write reads strictly");
            let parts = AskParts { stream: 1, number, floor: 0, copy: 0, before: 0, count: 1, item: Item::Write(w) };
            let ask = kernel::Ask { reply: Reply { link: 3, tag: 4, ask: number, session: 1 }, parts };
            let l = &mut self.lead;
            l.g.step(&mut l.c, Input::Asks(&[ask]), &mut l.fx);
            assert!(l.fx.full.is_none(), "the ask fits the open batch");
        }
    }

    /// A seal `after` milliseconds past the last, its batch appended,
    /// committed and applied on both copies and folded by the model: the
    /// batch's bytes, if it held a record.
    fn through(&mut self, after: u64) -> Option<Vec<u8>> {
        self.clock += after;
        let l = &mut self.lead;
        l.g.step(&mut l.c, Input::Seal { clock: self.clock }, &mut l.fx);
        let data = core::mem::take(&mut l.fx.batch);
        if data.is_empty() {
            return None;
        }
        self.index += 1;
        let index = self.index;
        l.g.step(&mut l.c, Input::Appended { index, term: 1 }, &mut l.fx);
        l.g.step(&mut l.c, Input::Committed { index }, &mut l.fx);
        let moved = self.m.entry(&data);
        for (name, c) in [("leader", &mut self.lead), ("follower", &mut self.follow)] {
            c.g.step(&mut c.c, Input::Apply(Entry { index, term: 1, data: &data }), &mut c.fx);
            assert_eq!(c.fx.made, moved, "the {name}'s apply of entry {index}: the records that moved a version");
        }
        Some(data)
    }

    /// `asks`, then a seal 1 ms on, applied: the batch's bytes.
    fn write(&mut self, asks: &[A]) -> Vec<u8> {
        self.asks(asks);
        self.through(1).expect("the writes logged a record")
    }

    fn listen(&mut self, on: bool) {
        for c in [&mut self.lead, &mut self.follow] {
            c.g.step(&mut c.c, Input::Listen(on), &mut c.fx);
        }
        self.m.listen(on);
    }

    /// A take on each copy, each held to the model's: the take, and the
    /// length of each copy's arena.
    fn take_sized(&mut self, at: &str) -> (Took, [usize; 2]) {
        let want = self.m.take();
        let mut arena = [0; 2];
        for (i, (name, c)) in [("leader", &mut self.lead), ("follower", &mut self.follow)].into_iter().enumerate() {
            let (got, len) = c.take();
            assert_eq!(got, want, "{at}: the {name}'s take");
            arena[i] = len;
        }
        (want, arena)
    }

    fn take(&mut self, at: &str) -> Took {
        self.take_sized(at).0
    }

    /// Row `[room, name]`'s number, version and bytes, applied.
    fn row(&self, room: &str, name: &str) -> Kept {
        self.m.rows[&key(room, name)].clone()
    }

    /// Row `[room, name]`'s bytes as of the last take, none if not there.
    fn taken(&self, room: &str, name: &str) -> Option<Vec<u8>> {
        self.m.taken.get(&key(room, name)).and_then(|t| t.2.clone())
    }
}

/// A small seeded source of numbers.
struct Seeded(u64);

impl Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }

    fn of(&mut self, from: &[&'static str]) -> &'static str {
        from[usize::try_from(self.below(u64::try_from(from.len()).unwrap())).unwrap()]
    }

    fn small(&mut self) -> i32 {
        i32::try_from(self.below(3)).unwrap()
    }
}

/// A row's value: an object of fields `a` and `b`, some long, or a number
/// or a text, held by value.
fn seeded_value(s: &mut Seeded) -> Value {
    let n = s.small();
    match s.below(6) {
        0 => int(n),
        1 => text(if n == 0 { "t" } else { "u" }),
        2 => obj(&[("a", int(n)), ("b", text(&"l".repeat(120)))]),
        _ => obj(&[("a", int(n)), ("b", text("s"))]),
    }
}

/// One draw of writes: whole-row sets, field sets (some of what the field
/// holds) and removes, whole removes, merges, `op.add`, sets with a ttl,
/// touches, a row set back to the bytes the last take left, a field set
/// then a whole set, room writes and writes on a room's rows, and a row
/// made and removed. `fresh` counts the rows made and removed.
fn seeded_writes(s: &mut Seeded, t: &T, fresh: &mut u32) -> Vec<A> {
    let row = s.of(&ROWS);
    match s.below(18) {
        0..=2 => vec![set(row, &[], &seeded_value(s))],
        3 | 4 => vec![set(row, &["a"], &int(s.small()))],
        5 => vec![set(row, &["b"], &text("s"))],
        6 => vec![remove(row, &["b"])],
        7 => vec![remove(row, &[])],
        8 => vec![merge(row, &obj(&[("a", int(s.small())), ("c", int(s.small()))]))],
        9 => vec![add(row, &["a"], 1)],
        10 => vec![with_ttl(row, &seeded_value(s), 1 + s.below(40))],
        11 => vec![touch(row, 1 + s.below(40))],
        12 => match t.taken("p", row) {
            Some(b) => vec![set_bytes(row, b)],
            None => vec![remove(row, &[])],
        },
        13 => {
            // One row or two, each named once.
            let (x, y) = (s.of(&ROOM), s.of(&ROOM));
            let mut rows = vec![(x, seeded_value(s))];
            if y != x {
                rows.push((y, seeded_value(s)));
            }
            vec![A::Room(Some(obj(&rows)))]
        }
        14 => {
            vec![if s.below(3) == 0 { A::Room(None) } else { set(s.of(&ROOM), &["a"], &int(s.small())).in_room("r") }]
        }
        15 => {
            let x = s.of(&ROOM);
            vec![set(x, &[], &seeded_value(s)).in_room("r")]
        }
        16 => {
            *fresh += 1;
            let name = format!("n{fresh}");
            vec![set(&name, &[], &seeded_value(s)), remove(&name, &[])]
        }
        _ => vec![set(row, &["a"], &int(s.small())), set(row, &[], &seeded_value(s))],
    }
}

/// N1: on seeded runs of writes, seals (some far enough on that rows
/// expire), takes and a listener that comes and goes, each copy's take is
/// the model's: one notice a row by pick 1, or kind 8's rows; and each
/// apply moved the versions the model's did.
#[test]
fn n1_seeded_takes_give_one_notice_a_row() {
    let (mut folded, mut let_go, mut listened, mut expired) = (0, 0, 0, 0);
    for seed in 1..=40 {
        let mut s = Seeded(seed * 2_654_435_761);
        let mut t = T::new();
        let mut fresh = 0;
        for step in 0..100 {
            let at = format!("seed {seed}, step {step}");
            match s.below(8) {
                0 => {
                    let records = t.m.window.len();
                    let took = t.take(&at);
                    if took.again.is_empty() {
                        folded += records - took.notices.len();
                        listened += usize::from(took.listened);
                    }
                }
                1 => t.listen(s.below(2) == 0),
                2 => {
                    // Far enough on that rows set with a ttl expire.
                    let before = t.m.window.len();
                    t.through(100);
                    expired += t.m.window.len() - before;
                }
                _ => {
                    for _ in 0..1 + s.below(4) {
                        let writes = seeded_writes(&mut s, &t, &mut fresh);
                        let_go += usize::from(writes.len() == 2 && matches!(&writes[1], A::Write { value: None, .. }));
                        t.asks(&writes);
                    }
                    t.through(1 + s.below(5));
                }
            }
        }
    }
    assert!(
        folded > 1_000 && let_go > 200 && listened > 100 && expired > 50,
        "{folded} records folded into a notice they did not make, {let_go} rows made and removed, {listened} \
         listened takes, {expired} rows expired"
    );
}

/// The row `[room, name]`'s notice as pick 1 gives it: its row and last
/// version as the model holds them, these flags, bit 2 too while something
/// listens, and while something listens its bytes now unless bit 3 or 5,
/// and its bytes as the last take left them.
fn noted(t: &T, room: &str, name: &str, flags: u8, listen: bool) -> Noted {
    let (row, version, now) = t.row(room, name);
    let bytes = (listen && flags & (Notice::SAME | Notice::GONE) == 0).then(|| now.unwrap());
    let before = listen.then(|| t.taken(room, name).unwrap_or_default());
    (flags | if listen { Notice::BEFORE } else { 0 }, row, version, bytes, before)
}

/// N2: each row of pick 1's table, in one take, listened and not, over
/// three batches, the rows' records mixed: a row changed several times; one
/// changed, then set back to the bytes the last take left (an object, so no
/// bit 3: its bytes equal its bytes before); one made and removed (none);
/// one removed, then made again; one a write that left it as it was, then
/// one that changed it; one the other way; one only writes that left it as
/// it was (bit 3); one expired (bit 5); one touched; a room write's rows
/// (one changed, one set to an equal object, one made, one removed); a
/// field write the judge refuses (none). The notices come in the order of
/// each row's first record.
#[test]
fn n2_each_case_of_pick_1_gives_one_notice() {
    let (u, rm, same, gone) = (Type::Update.code(), Type::Remove.code(), Notice::SAME, Notice::GONE);
    let start = |n: i32| obj(&[("a", int(n)), ("b", text("s"))]);
    for listen in [false, true] {
        let mut t = T::new();
        let mut first: Vec<A> = ["several", "back", "again", "samethen", "thensame", "same", "touch"]
            .iter()
            .map(|n| set(n, &[], &start(1)))
            .collect();
        first.push(with_ttl("ttl", &start(1), 10));
        first.push(set("refused", &[], &int(4)));
        for x in ["x", "y", "w"] {
            first.push(set(x, &[], &start(1)).in_room("r"));
        }
        t.write(&first);
        t.listen(listen);
        t.take("the rows made");
        if listen {
            t.take("the take after the one that turned listening on");
        }
        let back = t.taken("p", "back").unwrap();
        t.write(&[
            set("several", &["a"], &int(2)),
            set("back", &["a"], &int(9)),
            set("made", &[], &start(1)),
            remove("again", &[]),
            set("samethen", &["a"], &int(1)),
            set("thensame", &["a"], &int(3)),
            set("same", &["a"], &int(1)),
            remove("same", &["c"]),
            set("refused", &["a"], &int(1)),
            touch("touch", 50),
        ]);
        // The row with a ttl expires at this seal, by a record of its own.
        t.through(20).expect("an expiry");
        let third = t.write(&[
            set("several", &["b"], &text("t")),
            set("several", &["a"], &int(5)),
            set_bytes("back", back),
            remove("made", &[]),
            set("again", &[], &start(7)),
            set("samethen", &["a"], &int(6)),
            set("thensame", &["a"], &int(3)),
            set("same", &["a"], &int(1)),
            A::Room(Some(obj(&[("x", start(2)), ("y", start(1)), ("z", start(3))]))),
        ]);
        let mut want = vec![
            noted(&t, "p", "several", u, listen),
            noted(&t, "p", "back", u, listen),
            noted(&t, "p", "again", u, listen),
            noted(&t, "p", "samethen", u, listen),
            noted(&t, "p", "thensame", u, listen),
            noted(&t, "p", "same", u | same, listen),
            noted(&t, "p", "touch", u, listen),
            noted(&t, "p", "ttl", rm | gone, listen),
        ];
        // The room write's records, in the order the judge logged them.
        let names = ["x", "y", "z", "w"];
        let room: Vec<&str> =
            records(&third).iter().filter_map(|(r, _)| names.into_iter().find(|n| key("r", n) == r.key)).collect();
        assert_eq!(room.len(), 4, "the room write's records: {room:?}");
        for name in room {
            want.push(noted(&t, "r", name, if name == "w" { rm | gone } else { u }, listen));
        }
        let got = t.take("the window");
        assert_eq!(got, Took { notices: want, listened: listen, again: vec![] }, "listen {listen}");
        if listen {
            let b = |name: &str| got.notices.iter().find(|n| n.1 == t.row("p", name).0).unwrap();
            assert_eq!(b("back").3, b("back").4, "set back: its bytes are its bytes before, and no bit 3");
            let y = got.notices.iter().find(|n| n.1 == t.row("r", "y").0).unwrap();
            assert_eq!(y.3, y.4, "set to an equal object: an update, as `data` folds it");
        }
    }
}

/// N2: the order of a take's notices is each row's first record's (pick
/// 2), and a row made, removed and made again in one take keeps the place
/// of its first notice, with no row before; a row made and removed gets no
/// notice, listened or not, and a take whose window holds nothing else
/// hands up no notice.
#[test]
fn n2_the_order_of_a_take_and_rows_let_go() {
    let (u, b) = (Type::Update.code(), Notice::BEFORE);
    for listen in [false, true] {
        let mut t = T::new();
        t.write(&[set("o", &[], &int(1))]);
        t.listen(listen);
        t.take("made");
        t.take("settled");
        t.write(&[set("m", &[], &int(1)), set("o", &[], &int(2)), remove("m", &[])]);
        t.write(&[set("q", &[], &int(3)), set("m", &[], &int(4))]);
        let got = t.take("the window");
        let rows: Vec<u32> = got.notices.iter().map(|n| n.1).collect();
        assert_eq!(rows, [t.row("p", "m").0, t.row("p", "o").0, t.row("p", "q").0], "listen {listen}");
        let l = if listen { b } else { 0 };
        assert_eq!(got.notices[0].0, u | l, "made again: an add, as an update");
        if listen {
            assert_eq!(got.notices[0].4, Some(vec![]), "no row before");
            assert_eq!(got.notices[0].3, Some(enc(&int(4))));
        }
        // Made and removed alone.
        t.write(&[set("gone", &[], &int(1)), remove("gone", &[])]);
        let got = t.take("made and removed");
        assert_eq!(got, Took { listened: listen, ..Took::default() }, "no notice, listen {listen}");
    }
}

/// N2: a row made and removed while nothing listens is named in kind 8 at
/// the take that turns listening on, with no row before, as before the
/// step: kind 8 names each row a record of the window moved.
#[test]
fn n2_a_row_let_go_is_named_in_kind_8() {
    let mut t = T::new();
    t.write(&[set("o", &[], &int(1))]);
    t.take("made");
    t.write(&[set("gone", &[], &int(1)), remove("gone", &[])]);
    t.write(&[set("o", &[], &int(2))]);
    t.listen(true);
    let (o, gone) = (t.row("p", "o").0, t.row("p", "gone").0);
    let mut want = vec![(o, Some((t.m.taken[&key("p", "o")].1, enc(&int(1))))), (gone, None)];
    want.sort_unstable_by_key(|w| w.0);
    let got = t.take("turned on");
    assert_eq!(got.again, want);
}

/// The bench's shape (spec/SURFACE.md 5.14): `n` keys `k00000` on, each
/// `{ a: k + r, b: 'abcdefgh' }`.
fn wide(n: usize, r: usize) -> Value {
    Value::Object(
        (0..n)
            .map(|k| {
                let a = int(i32::try_from(k + r).unwrap());
                (format!("k{k:05}"), obj(&[("a", a), ("b", text("abcdefgh"))]))
            })
            .collect(),
    )
}

/// A row of `n` keys, a listener, and one merge that sets every key: the
/// take after it, and each copy's arena.
fn one_merge(n: usize) -> (T, Took, [usize; 2]) {
    let mut t = T::new();
    t.write(&[set("m", &[], &wide(n, 0))]);
    t.listen(true);
    t.take("made");
    t.take("settled");
    t.write(&[merge("m", &wide(n, 1))]);
    let (took, arena) = t.take_sized("the merge");
    (t, took, arena)
}

/// N3: the listened take of one merge of n keys on a row of n keys holds
/// one notice, and its arena is exactly the row as the last take left it
/// and the row as this take leaves it, on the leader and on a follower.
#[test]
fn n3_a_listened_merge_takes_its_row_twice() {
    for n in [16, 256, 1_024, 4_096] {
        let (t, took, arena) = one_merge(n);
        let (before, after) = (enc(&wide(n, 0)), enc(&wide(n, 1)));
        let (u, b) = (Type::Update.code(), Notice::BEFORE);
        let (row, version, _) = t.row("p", "m");
        assert_eq!(took.notices, [(u | b, row, version, Some(after.clone()), Some(before.clone()))], "n {n}");
        assert_eq!(arena, [before.len() + after.len(); 2], "n {n}: the arena holds the row twice");
    }
}

/// N4: 7.2 item 30's merge. As the frame wrote it, 13,000 keys of 5.14's
/// shape: at its first run the judge refuses that merge `too-large`, since
/// its records pass a batch's 1 MiB, and takes at most 12,008 keys of the
/// shape, below the 12,850 at which a listened take passed 4 GiB before
/// the step (spec/SURFACE.md 5.15, "As built"). So one merge of that shape
/// never reached the panic. The largest it takes holds one notice and the
/// row twice.
#[test]
fn n4_a_merge_of_13000_keys_is_too_large_and_12008_takes() {
    let mut t = T::new();
    t.write(&[set("m", &[], &wide(13_000, 0))]);
    t.asks(&[merge("m", &wide(13_000, 1))]);
    let codes: Vec<u8> = t.lead.fx.answers.iter().map(|a| a.code).collect();
    assert_eq!(codes, [kernel::judge::TOO_LARGE], "13,000 keys: too-large");
    let n = 12_008;
    let (_, took, arena) = one_merge(n);
    assert_eq!(took.notices.len(), 1);
    assert_eq!(arena, [enc(&wide(n, 0)).len() + enc(&wide(n, 1)).len(); 2]);
}

/// N4, the merge that does pass 4 GiB before the step: a row of about 9 MB
/// (ten fields of 900,000 bytes, each set in a batch of its own), then one
/// merge of 600 small keys, whose listened take held a copy of the row a
/// key, about 5.4 GB, and stopped the kernel (7.2 item 30). Now it applies
/// and its take holds one notice and the row twice, on the leader and on a
/// follower.
#[test]
fn n4_a_listened_merge_on_a_big_row_takes() {
    let mut t = T::new();
    t.write(&[set("m", &[], &obj(&[]))]);
    for f in 0..10 {
        t.write(&[set("m", &[&format!("f{f}")], &text(&"x".repeat(900_000)))]);
    }
    t.listen(true);
    t.take("made");
    t.take("settled");
    let before = t.row("p", "m").2.unwrap();
    t.write(&[merge("m", &wide(600, 1))]);
    let (took, arena) = t.take_sized("the merge");
    let after = t.row("p", "m").2.unwrap();
    assert!(before.len() > 9_000_000 && before.len() * 600 > 1 << 32, "the row, {} bytes", before.len());
    assert_eq!(took.notices.len(), 1);
    assert_eq!(arena, [before.len() + after.len(); 2]);
}
