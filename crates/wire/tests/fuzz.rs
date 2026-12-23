//! The fuzz loop (the kernel's design, 3.5; step B11). A seeded loop that
//! feeds `wire`'s strict readers values, changes, records, ask writes and
//! batches, first as the writers give them, then mutated, then as random
//! bytes, and checks each reader against the writer and against the other
//! readers of the same bytes:
//!
//! - nothing panics, whatever the bytes; a panic names the round and the
//!   input in hex;
//! - a refused read leaves the reader where it was, and every refusal is a
//!   name of [`Refused`]; the loop counts the names it met, and wants the
//!   float's two among them, so each round also feeds a float in a form
//!   that is not legal, alone and in an array;
//! - the writers' bytes read back as what was written: a value as its
//!   tree, with the tags it holds at any depth, a change with its value's
//!   tags (`Change::holds`), a record, an ask write and a sealed batch;
//! - a value the strict read accepts, mutated or not, was written in its
//!   one legal form: written again from its tree it is the same bytes, the
//!   strict read, the read of its tags, the read of its tree and the walk
//!   by structure take the same bytes, and the tags read are its tree's;
//!   and each float in it is legal as a second check reads it, with `f64`
//!   (a float's bits write back as they were read, so the round trip
//!   alone cannot see one taken in a form that is not legal);
//! - `equals` says two values are the same exactly when their trees are,
//!   objects' fields in any order; and for two values compared by what
//!   they hold (`by_value`), exactly when their bytes are, and exactly when
//!   `Object.is` says so, read here with `f64`: a NaN is a NaN, and -0 is
//!   not 0.
//!
//! In the gates (`cargo test --release`) it runs 40,000 rounds from a fixed
//! seed, under a second. Once, at a step that changes a reader, it runs
//! long: `WIRE_FUZZ_ROUNDS` sets the rounds and `WIRE_FUZZ_SEED` the seed,
//! and the step's commit keeps the run. Any input it finds that fails is a bug, fixed
//! with a test of its own that holds that input.

extern crate alloc;

use alloc::collections::BTreeMap;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use wire::ask::{put_ask_write, Guard};
use wire::batch::{begin, read, seal, Head};
use wire::change::{put_change, Type};
use wire::edit::Step;
use wire::record::{put_change_record, Numbers};
use wire::value::{by_value, equals, put_value, Value, NAN};
use wire::{Keys, Reader, Refused};

/// A fixed xorshift, so a seed always draws the same rounds.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn ix(&mut self, n: usize) -> usize {
        usize::try_from(self.below(u64::try_from(n).unwrap())).unwrap()
    }
}

/// The float's edges, each in its one form: NaN, -0, both infinities, the
/// largest number, the smallest, a fraction, 2^31 and -2^31 - 1 just past
/// `i32`, and the smallest and largest numbers below the normal ones.
const FLOATS: [u64; 12] = [
    NAN,
    1 << 63,
    0x7ff0_0000_0000_0000,
    0xfff0_0000_0000_0000,
    0x7fef_ffff_ffff_ffff,
    0xffef_ffff_ffff_ffff,
    0x3ff8_0000_0000_0000,
    0x41e0_0000_0000_0000,
    0xc1e0_0000_0020_0000,
    1,
    0x800f_ffff_ffff_ffff,
    0x3fb9_9999_9999_999a,
];

/// A float's bits in their one form: an edge, or random bits, which are
/// some NaN of other bits or a whole number of `i32` too rarely to matter,
/// so those are read as numbers here and drawn again.
fn float(rng: &mut Rng) -> u64 {
    if rng.below(2) == 0 {
        return FLOATS[rng.ix(FLOATS.len())];
    }
    loop {
        let bits = rng.next();
        let x = f64::from_bits(bits);
        if !x.is_nan() && (x != x.trunc() || x.abs() > 2_147_483_648.0 || bits == 1 << 63) {
            return bits;
        }
    }
}

/// A float's bits in a form that is not legal, built with `f64` in the
/// test: a whole number of `i32` but -0 (an edge, or any one), or a NaN in
/// other bits than [`NAN`] (another payload, the sign set, or signalling).
/// Random bits and mutations meet a whole number of `i32` too rarely, so
/// the loop draws them here, for the strict read to refuse.
fn illegal_float(rng: &mut Rng) -> u64 {
    if rng.below(2) == 0 {
        let edges = [0, 1, -1, 2, 1 << 30, (1 << 30) + 1, i32::MAX, i32::MAX - 1, i32::MIN, i32::MIN + 1];
        let pick = rng.ix(edges.len() + 1);
        let n = edges
            .get(pick)
            .copied()
            .unwrap_or_else(|| i32::from_ne_bytes(u32::try_from(rng.below(1 << 32)).unwrap().to_ne_bytes()));
        return f64::from(n).to_bits();
    }
    loop {
        let fraction = match rng.below(3) {
            0 => 1 << rng.below(52),
            1 => rng.next() & ((1 << 52) - 1),
            _ => 1 << 51,
        };
        let bits = (rng.below(2) << 63) | (0x7ff << 52) | fraction;
        if fraction != 0 && bits != NAN {
            return bits;
        }
    }
}

/// A text of a few units, some past ASCII.
fn text(rng: &mut Rng) -> String {
    let parts = ["a", "b", "length", "0", "12", "é", "ж", "語", "😀", "toString", ""];
    (0..rng.below(4)).map(|_| parts[rng.ix(parts.len())]).collect()
}

/// A value of every tag, nested at most `deep` more levels.
fn value(rng: &mut Rng, deep: u32) -> Value {
    match rng.below(if deep == 0 { 8 } else { 11 }) {
        0 => Value::Null,
        1 => Value::Undefined,
        2 => Value::Bool(rng.below(2) == 0),
        3 => {
            let edges = [0, 1, -1, i32::MAX, i32::MIN, 63, 64, -64, -65];
            let pick = rng.ix(edges.len() + 1);
            Value::Int(edges.get(pick).copied().unwrap_or_else(|| i32::try_from(rng.below(1 << 20)).unwrap()))
        }
        4 | 5 => Value::Float(float(rng)),
        6 => Value::Text(text(rng)),
        7 => Value::Bytes((0..rng.below(5)).map(|_| u8::try_from(rng.below(256)).unwrap()).collect()),
        8 => Value::Array((0..rng.below(4)).map(|_| value(rng, deep - 1)).collect()),
        _ => {
            let mut fields: Vec<(String, Value)> = Vec::new();
            for _ in 0..rng.below(5) {
                let name = text(rng);
                if fields.iter().all(|(k, _)| *k != name) {
                    fields.push((name, value(rng, deep - 1)));
                }
            }
            Value::Object(fields)
        }
    }
}

/// The tags `v` holds at any depth, tag `t` as bit `t`.
fn tags_of(v: &Value) -> u16 {
    let (tag, inner): (u8, u16) = match v {
        Value::Null => (1, 0),
        Value::Undefined => (2, 0),
        Value::Bool(false) => (3, 0),
        Value::Bool(true) => (4, 0),
        Value::Int(_) => (5, 0),
        Value::Float(_) => (6, 0),
        Value::Text(_) => (7, 0),
        Value::Object(fs) => (8, fs.iter().fold(0, |a, (_, x)| a | tags_of(x))),
        Value::Array(xs) => (9, xs.iter().fold(0, |a, x| a | tags_of(x))),
        Value::Bytes(_) => (10, 0),
    };
    (1 << tag) | inner
}

/// Two trees the same as `equals` reads them: objects' fields in any
/// order, a float by its bits.
fn same_tree(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let ys: BTreeMap<&str, &Value> = y.iter().map(|(k, v)| (k.as_str(), v)).collect();
            x.len() == y.len() && x.iter().all(|(k, v)| ys.get(k.as_str()).is_some_and(|w| same_tree(v, w)))
        }
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(v, w)| same_tree(v, w)),
        _ => a == b,
    }
}

/// `Object.is` on two values compared by what they hold, read with `f64`.
fn object_is(a: &Value, b: &Value) -> bool {
    let num = |v: &Value| match v {
        Value::Int(n) => Some(f64::from(*n)),
        Value::Float(bits) => Some(f64::from_bits(*bits)),
        _ => None,
    };
    match (num(a), num(b)) {
        (Some(x), Some(y)) => (x.is_nan() && y.is_nan()) || (x == y && x.is_sign_negative() == y.is_sign_negative()),
        (None, None) => a == b,
        _ => false,
    }
}

/// Whether every float in `v`, at any depth, is in its one legal form
/// (SHAPES 4), read here a second way, with `f64` and not with `wire`'s
/// bit walk: a NaN only as [`NAN`], and no whole number from -2^31 to
/// 2^31 - 1 but -0. Written again from its tree, a float gives back the
/// bits it was read from, so the round trip alone cannot see a float the
/// read took in a form that is not legal.
fn floats_legal(v: &Value) -> bool {
    match v {
        Value::Float(bits) => {
            let x = f64::from_bits(*bits);
            if x.is_nan() {
                return *bits == NAN;
            }
            let minus_zero = x == 0.0 && x.is_sign_negative();
            let whole_i32 = x == x.trunc() && (-2_147_483_648.0..=2_147_483_647.0).contains(&x);
            minus_zero || !whole_i32
        }
        Value::Object(fs) => fs.iter().all(|(_, x)| floats_legal(x)),
        Value::Array(xs) => xs.iter().all(floats_legal),
        _ => true,
    }
}

fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

/// One mutation of `b`: a bit flipped, a byte set, cut short, a byte put
/// in or taken out, or a run copied from `other`.
fn mutate(rng: &mut Rng, b: &[u8], other: &[u8]) -> Vec<u8> {
    let mut m = b.to_vec();
    let at = rng.ix(m.len() + 1);
    match rng.below(6) {
        0 if !m.is_empty() => {
            let k = rng.ix(m.len());
            m[k] ^= 1 << rng.below(8);
        }
        1 if !m.is_empty() => {
            let k = rng.ix(m.len());
            m[k] = [0x00, 0x06, 0x0a, 0x7f, 0x80, 0xf8, 0xff][rng.ix(7)];
        }
        2 => m.truncate(at),
        3 => m.insert(at, u8::try_from(rng.below(256)).unwrap()),
        4 if at < m.len() => {
            m.remove(at);
        }
        _ => {
            let from = rng.ix(other.len() + 1);
            let to = (from + rng.ix(9)).min(other.len());
            m.splice(at..at, other[from..to].iter().copied());
        }
    }
    m
}

/// What the loop saw: the refusals met, by name.
#[derive(Default)]
struct Seen {
    refused: BTreeMap<String, u64>,
    accepted: u64,
}

impl Seen {
    fn note<T>(&mut self, r: &Result<T, Refused>) {
        match r {
            Ok(_) => self.accepted += 1,
            Err(why) => *self.refused.entry(format!("{why:?}")).or_default() += 1,
        }
    }
}

/// Runs `f` on `input`, naming the round and the input if it panics.
fn guarded<T>(what: &str, round: u64, input: &[u8], f: impl FnOnce() -> T) -> T {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(t) => t,
        Err(_) => panic!("fuzz round {round}: {what} panicked on {}", hex(input)),
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Reads `b` as a value every way there is, and checks them against each
/// other and against the writer.
fn check_value(b: &[u8], round: u64, seen: &mut Seen) {
    guarded("a value's reads", round, b, || {
        let mut keys = Keys::new();
        let mut r = Reader::new(b);
        let strict = r.value(&mut keys);
        seen.note(&strict);
        let mut t = Reader::new(b);
        let tree = t.value_tree();
        let mut g = Reader::new(b);
        let tags = g.value_tags(&mut keys);
        match strict {
            Ok(took) => {
                let tree = tree.unwrap_or_else(|why| panic!("the strict read took it, its tree is refused: {why:?}"));
                assert_eq!(enc(&tree), took, "accepted bytes are their one form, round {round}: {}", hex(b));
                assert!(floats_legal(&tree), "an accepted float is in its one form, round {round}: {}", hex(b));
                assert_eq!(t.rest(), r.rest(), "the tree took other bytes");
                assert_eq!(tags, Ok((took, tags_of(&tree))), "the tags read are the tree's");
                assert_eq!(Reader::new(b).skip_value(), Ok(took), "the walk by structure took other bytes");
                assert!(equals(took, took));
            }
            Err(_) => {
                assert_eq!(r.rest(), b, "a refused read moved the reader");
                assert!(tree.is_err() && tags.is_err(), "the strict read refused, another read took: {}", hex(b));
            }
        }
    });
}

/// Reads `b` as a change, a record, an ask write and a batch, and checks
/// that each refusal leaves its reader where it was.
fn check_frames(b: &[u8], round: u64, seen: &mut Seen) {
    guarded("a frame's reads", round, b, || {
        let mut keys = Keys::new();
        for ty in [Type::Update, Type::Remove] {
            let mut r = Reader::new(b);
            let c = r.change(ty, false, &mut keys);
            seen.note(&c);
            match c {
                Ok(c) => {
                    if let Some(v) = c.value() {
                        let tree = Reader::new(v).value_tree().expect("a change's value reads as a tree");
                        let tags = tags_of(&tree);
                        assert!((0..16).all(|t| c.holds(t) == (tags & (1 << t) != 0)), "{}", hex(b));
                    }
                }
                Err(_) => assert_eq!(r.rest(), b, "a refused change moved the reader"),
            }
        }
        let mut r = Reader::new(b);
        let rec = r.record(&mut keys);
        seen.note(&rec);
        if rec.is_err() {
            assert_eq!(r.rest(), b, "a refused record moved the reader");
        }
        let mut r = Reader::new(b);
        let ask = r.ask_write(&mut keys);
        seen.note(&ask);
        if ask.is_err() {
            assert_eq!(r.rest(), b, "a refused ask moved the reader");
        }
        let batch = read(b, &mut keys);
        seen.note(&batch);
        if let Ok(batch) = batch {
            assert_eq!(batch.records().count(), usize::try_from(batch.count()).unwrap());
        }
    });
}

const HEAD: Head = Head { resource: [3; 16], group: 2, term: 7, base: 11, time: 1_000 };

/// The rounds and the seed: the gates' unless the environment sets them.
fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().map_or(default, |s| s.parse().unwrap_or_else(|_| panic!("{name} is a number")))
}

#[test]
fn the_fuzz_loop() {
    let rounds = setting("WIRE_FUZZ_ROUNDS", 40_000);
    let mut rng = Rng(setting("WIRE_FUZZ_SEED", 0x9e37_79b9_7f4a_7c15).max(1));
    let mut seen = Seen::default();
    let mut last = enc(&Value::Null);
    let rows = [Step::Text("p"), Step::Number(3)];
    for round in 0..rounds {
        let v = value(&mut rng, 3);
        let b = enc(&v);
        // As written: every read takes it, as it was written.
        let mut keys = Keys::new();
        assert_eq!(Reader::new(&b).value_tree(), Ok(v.clone()), "round {round}");
        check_value(&b, round, &mut seen);
        // Two values: `equals`, the trees and, by value, the bytes and
        // `Object.is`, all agree.
        let w = Reader::new(&last).value_tree().unwrap();
        assert_eq!(equals(&b, &last), same_tree(&v, &w), "round {round}: {} {}", hex(&b), hex(&last));
        if by_value(&b) && by_value(&last) {
            assert_eq!(equals(&b, &last), b == last, "round {round}");
            assert_eq!(b == last, object_is(&v, &w), "round {round}: {v:?} {w:?}");
        }
        // The value in a change, a record, an ask write and a batch, as
        // written, then mutated.
        let path = [Step::Text("x")];
        let mut ch = Vec::new();
        put_change(&mut ch, &rows, &path[..rng.ix(2)], None, Some(&b));
        let c = Reader::new(&ch).change(Type::Update, false, &mut keys).expect("a change as written reads");
        assert!((0..16).all(|t| c.holds(t) == (tags_of(&v) & (1 << t) != 0)), "round {round}");
        let mut rec = Vec::new();
        let n = Numbers { stream: rng.below(1 << 40), number: 1 + rng.below(9), floor: 0 };
        put_change_record(&mut rec, 1 + rng.below(1_000), &n, &c);
        assert!(Reader::new(&rec).record(&mut keys).is_ok(), "round {round}: a record as written reads");
        let mut ask = Vec::new();
        put_ask_write(&mut ask, Type::Update, &rows, &path, None, Some(&b), Guard::None);
        assert!(Reader::new(&ask).ask_write(&mut keys).is_ok(), "round {round}: an ask as written reads");
        let mut batch = Vec::new();
        begin(&mut batch);
        batch.extend_from_slice(&rec);
        let mut odd = batch.clone();
        seal(&mut batch, &HEAD, 1).unwrap();
        assert!(read(&batch, &mut keys).is_ok(), "round {round}: a batch as sealed reads");
        // A batch whose record is mutated before the seal, so its checksum
        // holds and the record reader meets the mutation.
        let rest = mutate(&mut rng, &odd.split_off(odd.len() - rec.len()), &b);
        odd.extend_from_slice(&rest);
        seal(&mut odd, &HEAD, 1).unwrap();
        check_frames(&odd, round, &mut seen);
        for _ in 0..4 {
            let m = mutate(&mut rng, &b, &last);
            check_value(&m, round, &mut seen);
            for frame in [&ch, &rec, &ask, &batch] {
                let m = mutate(&mut rng, frame, &b);
                check_frames(&m, round, &mut seen);
            }
        }
        // A float in a form that is not legal, alone and in an array: the
        // strict read must refuse it, and any read that takes it fails the
        // form's second check.
        let bad = Value::Float(illegal_float(&mut rng));
        check_value(&enc(&bad), round, &mut seen);
        check_value(&enc(&Value::Array(vec![v.clone(), bad])), round, &mut seen);
        let noise: Vec<u8> = (0..rng.below(24)).map(|_| u8::try_from(rng.below(256)).unwrap()).collect();
        check_value(&noise, round, &mut seen);
        check_frames(&noise, round, &mut seen);
        last = b;
    }
    // The reading of the run, which a long run's commit keeps.
    #[allow(clippy::print_stdout)]
    {
        println!("fuzz: {rounds} rounds, {} reads taken, refused {:?}", seen.accepted, seen.refused);
    }
    // The loop reaches the float's refusals and cuts short, so its checks
    // mean something there.
    if rounds >= 4_000 {
        for name in ["OtherNan", "IntAsFloat", "PastEnd"] {
            assert!(seen.refused.get(name).is_some_and(|&n| n > 10), "{name} met too rarely: {:?}", seen.refused);
        }
    }
}
