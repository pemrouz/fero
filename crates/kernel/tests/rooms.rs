//! Each room's places (spec/GROUPED.md part 4, G3): 300 seeds of rows set
//! and removed one by one, of room writes over what is there, some judged
//! in one step and not yet applied, and of snapshots cut and installed, on
//! a plain model of rooms. After each step the leader and a follower give
//! each room's rows, no other's, in the order their places were given, in
//! one pass and in passes that stop at each row; and a room write judged
//! on either removes the rows the room holds, which the next step's check
//! sees.
//!
//! With the tally built, also what a pass costs: each room's walk reads
//! the room's own places, so all rooms' walks together read each place of
//! the group once, and one more a room to find it. A room's list with a
//! place left out, or handed another room's, turns the rows red; a walk of
//! the whole group turns only the count red.

extern crate alloc;

mod common;
mod snaps;

use alloc::collections::BTreeMap;

use common::draw::Seeded;
use kernel::snap::{Size, PIECE};
use kernel::Input;
use snaps::{enc, loaded, snapshot, Copy, Op, OPTS, W};
use wire::change::{put_steps, Step};
use wire::value::Value;

/// The rooms, one of them with a key past what a place holds of it.
const PARTS: [&str; 5] = [
    "a",
    "b",
    "general",
    "general-2",
    "a-room-whose-name-is-longer-than-the-eighty-eight-bytes-of-a-key-and-a-value-that-a-place-holds-itself",
];

/// Each room's rows: their value's bytes by their name.
type Model = BTreeMap<&'static str, BTreeMap<String, Vec<u8>>>;

/// Rows as a pass gives them: a key and a value each.
type Passed = Vec<(Vec<u8>, Vec<u8>)>;

/// A room's key, one step.
fn one(part: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, &[Step::Text(part)]);
    out
}

/// A pass over `one` from `from`, at most `most` rows of it: their keys and
/// values, and where it goes on.
fn pass(x: &Copy, one: &[u8], from: u32, most: usize) -> (Passed, Option<u32>) {
    let mut rows = Vec::new();
    let next = x.g.read_pass_from(&x.c, one, from, &mut |_, key, _, value| {
        let more = rows.len() < most;
        if more {
            rows.push((key.to_vec(), value.to_vec()));
        }
        more
    });
    (rows, next)
}

/// The copy's rows as of now, room by room, are the model's.
fn check(x: &mut Copy, model: &Model, at: &str) {
    x.step(Input::Take);
    let mut order: Vec<Vec<u8>> = pass(x, &[], 0, usize::MAX).0.into_iter().map(|r| r.0).collect();
    #[cfg(feature = "tally")]
    let (mut walked, all) = (0, reads(x, &[]));
    for part in PARTS {
        let one = one(part);
        let (rows, end) = pass(x, &one, 0, usize::MAX);
        assert_eq!(end, None, "{at}: a pass of {part} ends");
        let want: BTreeMap<Vec<u8>, Vec<u8>> =
            model[part].iter().map(|(row, v)| (snaps::key(part, row), v.clone())).collect();
        assert_eq!(rows.iter().cloned().collect::<BTreeMap<_, _>>(), want, "{at}: the rows of {part}");
        let mut keys = rows.iter().map(|r| &r.0);
        let mut next = keys.next();
        order.retain(|k| {
            let mine = next == Some(k);
            if mine {
                next = keys.next();
            }
            !mine
        });
        assert_eq!(next, None, "{at}: {part} is in the order its places were given");
        // A row a pass, each from where the one before it stopped.
        let (mut parts, mut from) = (Vec::new(), Some(0));
        while let Some(k) = from {
            let (some, next) = pass(x, &one, k, 1);
            parts.extend(some);
            from = next;
        }
        assert_eq!(parts, rows, "{at}: {part} a row a pass");
        // A row's own key gives that row alone, and no row for a name of none.
        for row in (0..12).map(|n| format!("r{n}")) {
            let key = snaps::key(part, &row);
            let mine: Vec<_> = rows.iter().filter(|r| r.0 == key).cloned().collect();
            assert_eq!(pass(x, &key, 0, usize::MAX), (mine, None), "{at}: {part} {row} alone");
            #[cfg(feature = "tally")]
            assert!(reads(x, &key) <= 2, "{at}: {part} {row} is read at its place");
        }
        #[cfg(feature = "tally")]
        {
            walked += reads(x, &one).saturating_sub(1);
        }
    }
    assert!(order.is_empty(), "{at}: rows of no room");
    #[cfg(feature = "tally")]
    assert_eq!(walked, all, "{at}: the rooms' walks read each place once");
}

/// How many places a pass over `one` reads.
#[cfg(feature = "tally")]
fn reads(x: &Copy, one: &[u8]) -> u64 {
    let was = x.c.reads();
    pass(x, one, 0, usize::MAX);
    x.c.reads() - was
}

/// One step's writes, drawn, and what they leave in the model. Each is its
/// own stream's first, so none waits on another's number.
fn writes(d: &mut Seeded, stream: &mut u64, model: &mut Model) -> Vec<W> {
    let value = |d: &mut Seeded| {
        let n = i32::try_from(d.below(1_000)).unwrap();
        if d.one_in(6) {
            Value::Text("long ".repeat(40) + &n.to_string())
        } else {
            Value::Int(n)
        }
    };
    (0..=d.below(5))
        .map(|_| {
            let (part, row) = (*d.pick(&PARTS), format!("r{}", d.below(12)));
            let room = model.get_mut(part).unwrap();
            let op = match d.below(8) {
                0 => {
                    room.clear();
                    Op::Room(None)
                }
                1 => {
                    let rows: BTreeMap<String, Value> =
                        (0..d.below(5)).map(|_| (format!("r{}", d.below(12)), value(d))).collect();
                    *room = rows.iter().map(|(row, v)| (row.clone(), enc(v))).collect();
                    Op::Room(Some(Value::Object(rows.into_iter().collect())))
                }
                2 | 3 => {
                    room.remove(&row);
                    Op::Remove
                }
                _ => {
                    let v = value(d);
                    room.insert(row.clone(), enc(&v));
                    Op::Set(v)
                }
            };
            *stream += 1;
            W { part: part.into(), row, op, stream: *stream, number: 1, before: 0, copy: 0 }
        })
        .collect()
}

#[test]
fn each_room_gives_its_own_rows_and_walks_its_own_places() {
    for seed in 0..300 {
        let mut d = Seeded(seed);
        let mut model: Model = PARTS.iter().map(|&p| (p, BTreeMap::new())).collect();
        let (mut stream, mut term) = (100, 1);
        let mut l = Copy::leader(&OPTS);
        let mut f = Copy::new(&OPTS);
        for step in 0..12u64 {
            let at = format!("seed {seed} step {step}");
            let ws = writes(&mut d, &mut stream, &mut model);
            let had = l.last();
            l.write(&ws, 1_000 + step, None);
            f.follow(&l.log, had + 1, l.last());
            check(&mut l, &model, &format!("{at}, the leader"));
            check(&mut f, &model, &format!("{at}, the follower"));
            if d.one_in(4) {
                // A copy that installs the leader's snapshot follows it from there, or leads.
                let size = Size { rows: 1 + u32::try_from(d.below(6)).unwrap(), ..PIECE };
                f = loaded(&OPTS, &snapshot(&l, size), size).unwrap();
                check(&mut f, &model, &format!("{at}, installed"));
                if d.one_in(2) {
                    core::mem::swap(&mut l, &mut f);
                    term += 1;
                    l.gain(term);
                }
            }
        }
    }
}
