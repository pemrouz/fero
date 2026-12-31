//! An op's bytes and its numbers (SHAPES 7.5 field 16; spec/SURFACE.md
//! 5.6, W1 and W2).
//!
//! W2: `wire::op`'s add, max and min, which work on a double's bits with
//! whole numbers only, against the machine's own doubles, bit for bit, on
//! a list of edge values and a million pairs drawn from a fixed seed. Each
//! NaN the machine makes is read as the one legal NaN.
//!
//! W1: a write with an op, written and read back by the strict read, by
//! structure inside a step's question, by `put_item` and by the read that encodes
//! again; and each form the reads refuse.
#![allow(clippy::float_arithmetic)]

use wire::ask::{put_ask_op_write, put_ask_write, put_guard, put_item, Guard, Item, MORE_OP, MORE_ROOM};
use wire::change::{Step, Type};
use wire::op::{add, int_of, less, max, min, number_of, of_i32, of_whole, put_number, put_op, whole_of, Op};
use wire::value::{put_value, Value, NAN};
use wire::{Keys, Reader, Refused};

/// The machine's result read as the legal form reads it: any NaN as the
/// one NaN.
fn legal(x: f64) -> u64 {
    if x.is_nan() {
        NAN
    } else {
        x.to_bits()
    }
}

/// Edge values: the zeros, the infinities, NaN, the smallest and largest of
/// each kind, values about to round either way, whole numbers at an i32's
/// edges, and a few plain ones.
fn edges() -> Vec<f64> {
    let tiny = f64::from_bits(1);
    let mut v = vec![
        0.0,
        -0.0,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        tiny,
        -tiny,
        f64::MIN_POSITIVE,
        -f64::MIN_POSITIVE,
        f64::from_bits(f64::MIN_POSITIVE.to_bits() - 1),
        f64::MAX,
        f64::MIN,
        f64::EPSILON,
        1.0,
        -1.0,
        0.1,
        0.2,
        0.3,
        1.5,
        2.5,
        -2.5,
        1e16,
        1e16 + 2.0,
        9_007_199_254_740_992.0,
        9_007_199_254_740_993.0,
        2_147_483_647.0,
        2_147_483_648.0,
        -2_147_483_648.0,
        -2_147_483_649.0,
        1e308,
        -1e308,
        5e-324,
        1.0 + f64::EPSILON,
        1.0 - f64::EPSILON / 2.0,
        f64::from_bits(0x3ff0_0000_0000_0001),
        f64::from_bits(0x433f_ffff_ffff_ffff),
        f64::from_bits(0x4340_0000_0000_0001),
    ];
    let more: Vec<f64> = v.iter().flat_map(|x| [x * 0.5, x * 3.0, -x]).collect();
    v.extend(more);
    v
}

/// A small seeded draw (xorshift64*), so every run checks the same pairs.
struct Draw(u64);

impl Draw {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// A double: any bits one time in four, else one near another's scale,
    /// so sums cancel and round often.
    fn double(&mut self) -> f64 {
        let bits = self.next();
        match bits % 4 {
            0 => f64::from_bits(self.next()),
            1 => f64::from(i32::try_from(self.next() % 2_000_001).unwrap() - 1_000_000),
            2 => f64::from_bits((self.next() & 0x800f_ffff_ffff_ffff) | (0x3f0u64 + (bits >> 8) % 32) << 52),
            _ => f64::from_bits(self.next() & 0x800f_ffff_ffff_ffff | ((bits >> 8) % 4) << 52),
        }
    }
}

fn check(a: f64, b: f64) {
    let (x, y) = (a.to_bits(), b.to_bits());
    assert_eq!(add(x, y), legal(a + b), "{a:e} + {b:e} ({x:#x} + {y:#x})");
    let want_max = if a.is_nan() || b.is_nan() {
        NAN
    } else if a == b {
        // `Math.max(-0, 0)` is +0, `Math.min` -0.
        if a.is_sign_negative() {
            b.to_bits()
        } else {
            a.to_bits()
        }
    } else {
        a.max(b).to_bits()
    };
    let want_min = if a.is_nan() || b.is_nan() {
        NAN
    } else if a == b {
        if a.is_sign_negative() {
            a.to_bits()
        } else {
            b.to_bits()
        }
    } else {
        a.min(b).to_bits()
    };
    assert_eq!(max(x, y), want_max, "max({a:e}, {b:e})");
    assert_eq!(min(x, y), want_min, "min({a:e}, {b:e})");
    assert_eq!(less(x, y), a < b, "{a:e} < {b:e}");
}

#[test]
fn add_max_and_min_are_the_machines_on_the_edges() {
    let e = edges();
    for &a in &e {
        for &b in &e {
            check(a, b);
        }
    }
}

#[test]
fn add_max_and_min_are_the_machines_on_a_million_drawn_pairs() {
    let mut d = Draw(0x9e37_79b9_7f4a_7c15);
    for _ in 0..1_000_000 {
        let (a, b) = (d.double(), d.double());
        check(a, b);
    }
}

#[test]
fn a_number_is_written_in_its_one_legal_form() {
    let cases: [(f64, Value); 9] = [
        (0.0, Value::Int(0)),
        (-0.0, Value::Float((-0.0f64).to_bits())),
        (5.0, Value::Int(5)),
        (-2_147_483_648.0, Value::Int(i32::MIN)),
        (2_147_483_647.0, Value::Int(i32::MAX)),
        (2_147_483_648.0, Value::Float(2_147_483_648.0f64.to_bits())),
        (0.5, Value::Float(0.5f64.to_bits())),
        (f64::NAN, Value::Float(NAN)),
        (f64::NEG_INFINITY, Value::Float(f64::NEG_INFINITY.to_bits())),
    ];
    for (x, want) in cases {
        let mut out = Vec::new();
        put_number(&mut out, x.to_bits());
        let mut expect = Vec::new();
        put_value(&mut expect, &want);
        assert_eq!(out, expect, "{x:e}");
        // It reads back strictly, as the number it is.
        assert_eq!(Reader::new(&out).value(&mut Keys::new()).map(|v| v.len()), Ok(out.len()));
        assert_eq!(number_of(&out), Some(legal(x)), "{x:e}");
    }
    // A machine NaN in other bits is written as the one NaN.
    let mut out = Vec::new();
    put_number(&mut out, 0xfff8_0000_0000_0001);
    assert_eq!(number_of(&out), Some(NAN));
    for n in [0, 1, -1, 7, i32::MAX, i32::MIN, 1 << 20, -(1 << 30)] {
        assert_eq!(of_i32(n), f64::from(n).to_bits(), "{n}");
        assert_eq!(int_of(of_i32(n)), Some(n), "{n}");
    }
    assert_eq!(int_of((-0.0f64).to_bits()), None);
    assert_eq!(int_of(0.5f64.to_bits()), None);
    assert_eq!(number_of(&[1]), None, "null is no number");
    assert_eq!(number_of(&[7, 1, b'1']), None, "a text is no number");
}

/// The whole numbers a time can be, 0 to 2^53 - 1, as a double's bits and
/// back, against the machine's; and none of the edges that is not one.
#[test]
fn a_whole_number_is_a_doubles_bits_and_back() {
    const TOP: u64 = 1 << 53;
    let mut draw = Draw(0x517c_c1b7_2722_0a95);
    let drawn = (0..100_000).map(|_| draw.next() >> (11 + draw.next() % 53));
    #[allow(clippy::cast_precision_loss)]
    for n in [0, 1, 2, 3, 1 << 31, (1 << 31) - 1, 1 << 52, TOP - 2, TOP - 1].into_iter().chain(drawn) {
        assert_eq!(of_whole(n), (n as f64).to_bits(), "{n}");
        assert_eq!(whole_of(of_whole(n)), Some(n), "{n}");
    }
    let whole = |x: f64| x.fract() == 0.0 && !x.is_sign_negative() && x < 9_007_199_254_740_992.0;
    for x in edges() {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let want = whole(x).then_some(x as u64);
        assert_eq!(whole_of(x.to_bits()), want, "{x:e}");
    }
}

fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

const ROWS: [Step<'static>; 2] = [Step::Text("p"), Step::Text("r")];

/// The ops a write can carry, with their bytes after the guard.
fn ops() -> Vec<(Op<'static>, Vec<u8>)> {
    let zero: &'static [u8] = Box::leak(enc(&Value::Int(0)).into_boxed_slice());
    let ten: &'static [u8] = Box::leak(enc(&Value::Int(10)).into_boxed_slice());
    vec![
        (Op::Add, vec![1]),
        (Op::Max, vec![2]),
        (Op::Min, vec![3]),
        (Op::Merge, vec![5]),
        (Op::Now, vec![7]),
        (Op::Push, vec![8]),
        (Op::Bounded { min: Some(zero), max: None }, [&[4, 1][..], zero].concat()),
        (Op::Bounded { min: None, max: Some(ten) }, [&[4, 2][..], ten].concat()),
        (Op::Bounded { min: Some(zero), max: Some(ten) }, [&[4, 3][..], zero, ten].concat()),
    ]
}

#[test]
fn a_write_with_an_op_reads_back_by_each_reader() {
    let operand = enc(&Value::Int(-3));
    for (op, tail) in ops() {
        for marked in [false, true] {
            for path in [&[][..], &[Step::Text("n")][..]] {
                let mut w = Vec::new();
                put_ask_op_write(&mut w, marked, &ROWS, path, &operand, Guard::Version(wire::Version::ZERO), op);
                assert_eq!(w[1], MORE_OP, "the more-flags byte follows the kind byte");
                assert!(w.ends_with(&tail), "{op:?}: {w:?}");
                let mut r = Reader::new(&w);
                let got = r.ask_write(&mut Keys::new()).unwrap();
                assert!(r.is_done());
                assert_eq!((got.op, got.marked), (Some(op), marked));
                assert_eq!(got.change.value(), Some(&operand[..]));
                assert_eq!(got.change.ty(), Type::Update);
                // `put_item` writes the same bytes again.
                let mut again = Vec::new();
                put_item(&mut again, &Item::Write(got));
                assert_eq!(again, w, "{op:?}");
            }
        }
    }
}

#[test]
fn an_op_rides_a_steps_question() {
    // A look with one write with an op: read strictly, then by structure.
    let operand = enc(&Value::Int(2));
    let mut q = vec![2, 9, 0, 0, 0, 3, 1];
    put_ask_op_write(&mut q, false, &ROWS, &[Step::Text("stock")], &operand, Guard::None, ops()[5].0);
    q.push(0);
    let mut walk = Reader::new(&q).question(&mut Keys::new()).unwrap().writes;
    assert_eq!(walk.write().map(|w| w.op), Some(Some(ops()[5].0)));
    assert_eq!(walk.write(), None);
    // A marked write with an op is still no step's.
    let mut m = vec![2, 9, 0, 0, 0, 3, 1];
    put_ask_op_write(&mut m, true, &ROWS, &[], &operand, Guard::None, Op::Add);
    m.push(0);
    assert_eq!(Reader::new(&m).question(&mut Keys::new()).map(|_| ()), Err(Refused::BadMark));
}

#[test]
fn the_reads_refuse_an_op_out_of_its_one_form() {
    let operand = enc(&Value::Int(1));
    let good = |op: Op<'_>| {
        let mut w = Vec::new();
        put_ask_op_write(&mut w, false, &ROWS, &[], &operand, Guard::None, op);
        w
    };
    let read = |w: &[u8]| Reader::new(w).ask_write(&mut Keys::new()).map(|_| ());
    // The more-flags byte: 0, or another bit beside or in place of bit 5,
    // bit 6 beside it among them (spec/SURFACE.md 5.9). Bit 0 is a ttl,
    // alone or beside bit 5 (`tests/ttl.rs`), and bit 1 a tie, alone or
    // beside either (`tests/tie.rs`).
    for more in [0u8, 4, 8, 16, 128, MORE_OP | 8, MORE_OP | MORE_ROOM, MORE_OP | MORE_ROOM | 1, MORE_OP | MORE_ROOM | 2]
    {
        let mut w = good(Op::Add);
        w[1] = more;
        assert_eq!(read(&w), Err(Refused::BadKind), "more flags {more:#x}");
    }
    // Bit 6 alone is a room write's, and this one's value is no object.
    let mut w = good(Op::Add);
    w[1] = MORE_ROOM;
    assert_eq!(read(&w), Err(Refused::BadRoom));
    // An op kind of 0 or 9 and up, and 6, a touch, on a value that is not
    // `undefined`.
    for kind in [0u8, 6, 9, 255] {
        let mut w = good(Op::Add);
        *w.last_mut().unwrap() = kind;
        assert_eq!(read(&w), Err(Refused::BadOp), "op kind {kind}");
    }
    // A bounds byte of 0 or with another bit.
    for which in [0u8, 4, 5, 128] {
        let mut w = good(Op::Add);
        w.pop();
        w.extend_from_slice(&[4, which]);
        w.extend_from_slice(&operand);
        assert_eq!(read(&w), Err(Refused::BadOp), "bounds {which:#x}");
    }
    // An op on a remove, an insert or an ordered write.
    for kind in [0x82u8, 0x81, 0xa0] {
        let mut w = good(Op::Add);
        w[0] = kind;
        assert_eq!(read(&w), Err(Refused::BadOp), "kind byte {kind:#x}");
    }
    // A bound that is no value, and bytes that end inside the op.
    let mut w = good(Op::Add);
    w.pop();
    w.extend_from_slice(&[4, 1, 0]);
    assert_eq!(read(&w), Err(Refused::BadTag));
    let mut w = good(Op::Add);
    w.pop();
    assert_eq!(read(&w), Err(Refused::PastEnd));
    // A write with no op keeps bit 7 clear, as before.
    let mut plain = Vec::new();
    put_ask_write(&mut plain, Type::Update, &ROWS, &[], None, Some(&operand), Guard::None);
    assert_eq!(plain[0] & 0x80, 0);
    let mut bounds = Vec::new();
    put_op(&mut bounds, Op::Bounded { min: Some(&operand), max: Some(&operand) });
    assert_eq!(bounds[..2], [4, 3]);
    let mut g = Vec::new();
    put_guard(&mut g, Guard::None);
    assert_eq!(g, [0]);
}
