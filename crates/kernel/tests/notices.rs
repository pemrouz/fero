//! One notice a row a take (spec/SURFACE.md 5.15), through the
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
//! Every ask is in stream 1, numbered from 1 by the bench, with the
//! number before it 0, so no gap is ever met.

use kernel::{Input, Notice};
use wire::change::Type;
use wire::value::Value;
use wire::Reader;

mod common;
use common::ask::{add, enc, key, obj, op, remove, room, set, text, touch, Ask, What, O};
use common::bench::{Bench, OPTS};
use common::draw::Seeded;
use common::fold::Noted;
use common::notices::{changes, took, Copy, Kept, Model, Took};

/// The rows of room `p` the draw writes: `[p, name]`.
const ROWS: [&str; 6] = ["a", "b", "c", "d", "e", "f"];
/// The rows of room `r`, which the draw's room writes write.
const ROOM: [&str; 3] = ["x", "y", "z"];

fn int(n: i32) -> Value {
    Value::Int(n)
}

/// A whole-row set back to the bytes a take left.
fn set_back(row: &str, bytes: &[u8]) -> Ask {
    let value = Reader::new(bytes).value_tree().expect("a row's bytes read strictly");
    assert_eq!(enc(&value), bytes, "a value has one form");
    set(row, &[], value)
}

fn merge(row: &str, operand: Value) -> Ask {
    op(row, &[], O::Merge, operand)
}

/// A leader and a follower, the follower applying the leader's batches
/// from their bytes, beside the model.
struct T {
    lead: Bench,
    follow: Copy,
    m: Model,
}

impl T {
    fn new() -> T {
        let mut lead = Bench::lead(1);
        // W is set at the term's first seal, before which a ttl is `retry`.
        assert!(lead.at(1_000).seal().is_empty());
        T { lead, follow: Copy::new(&OPTS), m: Model::default() }
    }

    /// Gives `asks` through the leader's door, one step each.
    fn asks(&mut self, asks: &[Ask]) {
        for a in asks {
            self.lead.asks(core::slice::from_ref(a));
            assert!(self.lead.fx.full.is_none(), "the ask fits the open batch");
        }
    }

    /// A seal `after` milliseconds past the last, its batch appended,
    /// committed and applied on both copies and folded by the model: the
    /// batch's bytes, if it held a record.
    fn through(&mut self, after: u64) -> Option<Vec<u8>> {
        self.lead.clock += after;
        let data = self.lead.seal();
        if data.is_empty() {
            return None;
        }
        let index = self.lead.place();
        self.lead.commit(index);
        let before = self.m.window.len();
        self.m.entry(&data);
        let moved = u32::try_from(self.m.window.len() - before).unwrap();
        for (name, made) in [("leader", self.lead.apply(index)), ("follower", self.follow.apply(index, &data))] {
            assert_eq!(made, moved, "the {name}'s apply of entry {index}: the records that moved a version");
        }
        Some(data)
    }

    /// `asks`, then a seal 1 ms on, applied: the batch's bytes.
    fn write(&mut self, asks: &[Ask]) -> Vec<u8> {
        self.asks(asks);
        self.through(1).expect("the writes logged a record")
    }

    fn listen(&mut self, on: bool) {
        self.lead.step(Input::Listen(on));
        self.follow.listen(on);
        self.m.listen(on);
    }

    /// A take on each copy, each held to the model's: the take, and the
    /// length of each copy's arena.
    fn take_sized(&mut self, at: &str) -> (Took, [usize; 2]) {
        let want = self.m.take();
        self.lead.step(Input::Take);
        assert_eq!(took(&self.lead.fx), want, "{at}: the leader's take");
        assert_eq!(self.follow.take(), want, "{at}: the follower's take");
        (want, [&self.lead.fx, &self.follow.fx].map(|fx| fx.arena.len()))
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

/// A small number a write sets: 0, 1 or 2.
fn small(s: &mut Seeded) -> i32 {
    i32::try_from(s.below(3)).unwrap()
}

/// A row's value: an object of fields `a` and `b`, some long, or a number
/// or a text, held by value.
fn seeded_value(s: &mut Seeded) -> Value {
    let n = small(s);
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
fn seeded_writes(s: &mut Seeded, t: &T, fresh: &mut u32) -> Vec<Ask> {
    let row = *s.pick(&ROWS);
    match s.below(18) {
        0..=2 => vec![set(row, &[], seeded_value(s))],
        3 | 4 => vec![set(row, &["a"], int(small(s)))],
        5 => vec![set(row, &["b"], text("s"))],
        6 => vec![remove(row, &["b"])],
        7 => vec![remove(row, &[])],
        8 => vec![merge(row, obj(&[("a", int(small(s))), ("c", int(small(s)))]))],
        9 => vec![add(row, &["a"], int(1))],
        10 => {
            let value = seeded_value(s);
            vec![set(row, &[], value).ttl(1 + s.below(40))]
        }
        11 => vec![touch(row, 1 + s.below(40))],
        12 => match t.taken("p", row) {
            Some(b) => vec![set_back(row, &b)],
            None => vec![remove(row, &[])],
        },
        13 => {
            // One row or two, each named once.
            let (x, y) = (*s.pick(&ROOM), *s.pick(&ROOM));
            let mut rows = vec![(x, seeded_value(s))];
            if y != x {
                rows.push((y, seeded_value(s)));
            }
            vec![room(Some(obj(&rows))).part("r")]
        }
        14 => {
            vec![if s.below(3) == 0 { room(None) } else { set(s.pick(&ROOM), &["a"], int(small(s))) }.part("r")]
        }
        15 => {
            let x = *s.pick(&ROOM);
            vec![set(x, &[], seeded_value(s)).part("r")]
        }
        16 => {
            *fresh += 1;
            let name = format!("n{fresh}");
            vec![set(&name, &[], seeded_value(s)), remove(&name, &[])]
        }
        _ => vec![set(row, &["a"], int(small(s))), set(row, &[], seeded_value(s))],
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
                        let_go += usize::from(writes.len() == 2 && matches!(writes[1].what, What::Remove));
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
        let mut first: Vec<Ask> = ["several", "back", "again", "samethen", "thensame", "same", "touch"]
            .iter()
            .map(|n| set(n, &[], start(1)))
            .collect();
        first.push(set("ttl", &[], start(1)).ttl(10));
        first.push(set("refused", &[], int(4)));
        for x in ["x", "y", "w"] {
            first.push(set(x, &[], start(1)).part("r"));
        }
        t.write(&first);
        t.listen(listen);
        t.take("the rows made");
        if listen {
            t.take("the take after the one that turned listening on");
        }
        let back = t.taken("p", "back").unwrap();
        t.write(&[
            set("several", &["a"], int(2)),
            set("back", &["a"], int(9)),
            set("made", &[], start(1)),
            remove("again", &[]),
            set("samethen", &["a"], int(1)),
            set("thensame", &["a"], int(3)),
            set("same", &["a"], int(1)),
            remove("same", &["c"]),
            set("refused", &["a"], int(1)),
            touch("touch", 50),
        ]);
        // The row with a ttl expires at this seal, by a record of its own.
        t.through(20).expect("an expiry");
        let third = t.write(&[
            set("several", &["b"], text("t")),
            set("several", &["a"], int(5)),
            set_back("back", &back),
            remove("made", &[]),
            set("again", &[], start(7)),
            set("samethen", &["a"], int(6)),
            set("thensame", &["a"], int(3)),
            set("same", &["a"], int(1)),
            room(Some(obj(&[("x", start(2)), ("y", start(1)), ("z", start(3))]))).part("r"),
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
            changes(&third).iter().filter_map(|(r, ..)| names.into_iter().find(|n| key("r", n) == r.key)).collect();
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
        t.write(&[set("o", &[], int(1))]);
        t.listen(listen);
        t.take("made");
        t.take("settled");
        t.write(&[set("m", &[], int(1)), set("o", &[], int(2)), remove("m", &[])]);
        t.write(&[set("q", &[], int(3)), set("m", &[], int(4))]);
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
        t.write(&[set("gone", &[], int(1)), remove("gone", &[])]);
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
    t.write(&[set("o", &[], int(1))]);
    t.take("made");
    t.write(&[set("gone", &[], int(1)), remove("gone", &[])]);
    t.write(&[set("o", &[], int(2))]);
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
    t.write(&[set("m", &[], wide(n, 0))]);
    t.listen(true);
    t.take("made");
    t.take("settled");
    t.write(&[merge("m", wide(n, 1))]);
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
/// the step (spec/SURFACE.md 5.15). So one merge of that shape
/// never reached the panic. The largest it takes holds one notice and the
/// row twice.
#[test]
fn n4_a_merge_of_13000_keys_is_too_large_and_12008_takes() {
    let mut t = T::new();
    t.write(&[set("m", &[], wide(13_000, 0))]);
    t.asks(&[merge("m", wide(13_000, 1))]);
    let codes: Vec<u8> = t.lead.now().iter().map(|a| a.code).collect();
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
    t.write(&[set("m", &[], obj(&[]))]);
    for f in 0..10 {
        t.write(&[set("m", &[&format!("f{f}")], text(&"x".repeat(900_000)))]);
    }
    t.listen(true);
    t.take("made");
    t.take("settled");
    let before = t.row("p", "m").2.unwrap();
    t.write(&[merge("m", wide(600, 1))]);
    let (took, arena) = t.take_sized("the merge");
    let after = t.row("p", "m").2.unwrap();
    assert!(before.len() > 9_000_000 && before.len() * 600 > 1 << 32, "the row, {} bytes", before.len());
    assert_eq!(took.notices.len(), 1);
    assert_eq!(arena, [before.len() + after.len(); 2]);
}
