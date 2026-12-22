//! The cases `equals`' bar is read on (spec/SURFACE.md 5.11, the speed
//! work's frame, item 2), which the timed reading (`tests/equals_time.rs`)
//! and the count of the values `equals` reads (`tests/value.rs`) share.
//!
//! Each case is a value `a` and the same value `b` with every object's
//! keys in reverse order, so they are out of step at every level; and
//! `changed`, `b` with the last field `a` lists at the innermost level
//! holding a number one less, so the difference is reached last when `a`
//! is walked in its order, and the two keep the same length.

#![allow(dead_code)]

use wire::value::{put_value, Value};

/// One case: its name, the two values, the changed one, and how many keys
/// all of a value's objects hold.
#[derive(Debug)]
pub struct Case {
    pub name: String,
    pub a: Vec<u8>,
    pub b: Vec<u8>,
    pub changed: Vec<u8>,
    pub keys: u32,
}

fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

fn int(i: u32) -> Value {
    Value::Int(i32::try_from(i).unwrap())
}

/// `v` with every object's keys in reverse order, at every level.
pub fn reversed(v: &Value) -> Value {
    match v {
        Value::Object(fields) => Value::Object(fields.iter().rev().map(|(k, v)| (k.clone(), reversed(v))).collect()),
        Value::Array(items) => Value::Array(items.iter().map(reversed).collect()),
        other => other.clone(),
    }
}

/// F: an object of `n` keys `k0` to `k{n-1}`, each holding its number;
/// the bench's rows.
fn flat(n: u32) -> Case {
    let fields = |last: u32| -> Vec<(String, Value)> {
        (0..n).map(|i| (format!("k{i}"), int(if i + 1 == n { last } else { i }))).collect()
    };
    let a = Value::Object(fields(n - 1));
    let changed = reversed(&Value::Object(fields(n - 2)));
    Case { name: format!("F{n}"), a: enc(&a), b: enc(&reversed(&a)), changed: enc(&changed), keys: n }
}

/// One level of a row nested deep, the `level`th from the outside, over
/// `below`: four keys a level when `wide` is false (`n`, `s`, `t` and
/// `next`), else 64 (`k0` to `k62` and `next`).
fn level(level: u32, wide: bool, below: Value) -> Value {
    let mut fields: Vec<(String, Value)> = if wide {
        (0..63).map(|i| (format!("k{i}"), int(i))).collect()
    } else {
        vec![("n".into(), int(level)), ("s".into(), Value::Text("abcdefgh".into())), ("t".into(), Value::Bool(true))]
    };
    fields.push(("next".into(), below));
    Value::Object(fields)
}

/// A row nested `d` deep: `d` objects one inside another, `next` holding
/// the number `last` at the innermost level.
fn nested(d: u32, wide: bool, last: u32) -> Value {
    let mut v = int(last);
    for l in (1..=d).rev() {
        v = level(l, wide, v);
    }
    v
}

/// D: a row nested `d` deep with four keys a level; W: with 64.
fn deep(d: u32, wide: bool) -> Case {
    let a = nested(d, wide, d);
    let changed = reversed(&nested(d, wide, d - 1));
    let name = if wide { format!("W{d}") } else { format!("D{d}") };
    let keys = d * if wide { 64 } else { 4 };
    Case { name, a: enc(&a), b: enc(&reversed(&a)), changed: enc(&changed), keys }
}

/// Every case, in the frame's order: F17, F64, F300, F10000, D2, D8, D30,
/// D60 and W8.
pub fn cases() -> Vec<Case> {
    let mut out: Vec<Case> = [17, 64, 300, 10_000].into_iter().map(flat).collect();
    out.extend([2, 8, 30, 60].into_iter().map(|d| deep(d, false)));
    out.push(deep(8, true));
    out
}

/// How many values the value `v` holds, itself among them: each object,
/// array and scalar once, at any depth.
pub fn values(v: &Value) -> u64 {
    1 + match v {
        Value::Object(fields) => fields.iter().map(|(_, v)| values(v)).sum(),
        Value::Array(items) => items.iter().map(values).sum(),
        _ => 0,
    }
}
