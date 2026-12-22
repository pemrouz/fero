//! The timed reading of `equals`' bar (spec/SURFACE.md 5.11, the speed
//! work's frame, written before any run; V5-70): `equals` takes at most 5
//! times the strict read of the same value.
//!
//! Ignored in the suite. Run it alone, under the box's timing lock, three
//! times one after another at one commit with nothing uncommitted:
//!
//! ```text
//! cargo test --release -p wire --test equals_time -- --ignored --nocapture
//! ```
//!
//! **The cases** (`equals_common`): F17 to F10000, the bench's flat rows;
//! D2 to D60, rows nested 2 to 60 deep with four keys a level; W8, nested 8
//! deep with 64 keys a level; `b` reversed at every level. Each case is read
//! for the equal pair and for the unequal one, changed where it is reached
//! last.
//!
//! **The forms**: `equals(a, b)`, with no room, as the bench calls it; and
//! `equals_in(a, b, keys)`, its room kept warm across calls, as the judge
//! calls it (since the speed work; before it only the first form was).
//!
//! **The reading**, as the bench reads `equals`: `equals` on the pair and
//! the strict read of the second value, its room kept warm, timed in turn,
//! 15 rounds, the order swapped each round; each block makes
//! `max(20, 2,000,000 / k)` calls, `k` the keys of all the value's
//! objects; a round's ratio is `equals`' block over the read's; the
//! reading is the median of the 15. A case's reading is the middle of
//! three runs' medians. The bar is at most 5; every reading on this box is
//! provisional (V5-41).
//!
//! **Arrays below a key out of step** (`arrays_below_a_key_out_of_step`,
//! since the step's review; no bar): `{a:1, b:[null, ...]}` against the
//! same value with its keys the other way round, read the same way at 1K,
//! 16K and 128K nulls, and the room's bytes after one compare at 1 MiB and
//! 4 MiB of nulls, a count.
#![allow(clippy::print_stdout)]

use core::hint::black_box;
use std::time::Instant;

use wire::value::{equals, equals_in, put_value, Value};
use wire::{Keys, Reader};

mod equals_common;
use equals_common::{cases, Case};

/// The bar, in thousandths: at most 5 times the strict read (V5-70).
const BAR: u64 = 5_000;
/// Rounds a reading takes.
const ROUNDS: usize = 15;

/// How `equals` is called.
#[derive(Clone, Copy, Debug)]
enum Form {
    /// `equals(a, b)`, with no room: as the bench calls it.
    NoRoom,
    /// `equals_in(a, b, keys)`, its room kept warm across calls: as the
    /// judge calls it.
    Warm,
}

impl Form {
    fn name(self) -> &'static str {
        match self {
            Form::NoRoom => "no room",
            Form::Warm => "warm room",
        }
    }
}

/// The forms read.
const FORMS: &[Form] = &[Form::NoRoom, Form::Warm];

fn nanos(d: core::time::Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap()
}

fn median(mut v: Vec<u64>) -> u64 {
    v.sort_unstable();
    v[v.len() / 2]
}

/// One reading: `equals(a, b)` in form `form` against the strict read of
/// `b`, in turn: the median ratio in thousandths, and the medians of each
/// in picoseconds a call.
fn reading(form: Form, a: &[u8], b: &[u8], keys: u32) -> (u64, u64, u64) {
    let reps = (2_000_000 / keys).max(20);
    let mut room = Keys::new();
    assert!(Reader::new(b).value(&mut room).is_ok(), "the strict read takes it");
    let want = equals(a, b);
    let mut warm = Keys::new();
    assert_eq!(equals_in(a, b, &mut warm), want);
    let (mut ratios, mut eq, mut rd) = (Vec::new(), Vec::new(), Vec::new());
    for r in 0..ROUNDS {
        let mut t = [0u64; 2];
        for k in 0..2 {
            let at = (r + k) % 2;
            let start = Instant::now();
            for _ in 0..reps {
                if at == 0 {
                    let same = match form {
                        Form::NoRoom => equals(black_box(a), black_box(b)),
                        Form::Warm => equals_in(black_box(a), black_box(b), &mut warm),
                    };
                    assert_eq!(black_box(same), want);
                } else {
                    black_box(Reader::new(black_box(b)).value(&mut room).is_ok());
                }
            }
            t[at] = nanos(start.elapsed());
        }
        ratios.push(t[0] * 1000 / t[1].max(1));
        eq.push(t[0] * 1000 / u64::from(reps));
        rd.push(t[1] * 1000 / u64::from(reps));
    }
    (median(ratios), median(eq), median(rd))
}

fn ns(ps: u64) -> String {
    format!("{}.{} ns", ps / 1000, (ps % 1000) / 100)
}

fn times(th: u64) -> String {
    format!("{}.{:03}", th / 1000, th % 1000)
}

#[test]
#[ignore = "a timed reading: run alone, under the box's timing lock"]
fn equals_takes_at_most_5_times_the_strict_read() {
    let all: Vec<Case> = cases();
    let mut over = 0;
    let mut read = 0;
    for c in &all {
        assert!(equals(&c.a, &c.b) && c.a != c.b, "{}: the same value, its keys out of order", c.name);
        assert!(!equals(&c.a, &c.changed) && c.a.len() == c.changed.len(), "{}: changed, the same length", c.name);
        for &form in FORMS {
            for (pair, b) in [("equal", &c.b), ("unequal", &c.changed)] {
                let (ratio, eq, rd) = reading(form, &c.a, b, c.keys);
                let ok = ratio <= BAR;
                read += 1;
                if !ok {
                    over += 1;
                }
                println!(
                    "{} equals {} {pair}, {}: median {} a call, the strict read {}, {} times (bar {})",
                    if ok { "ok" } else { "over" },
                    c.name,
                    form.name(),
                    ns(eq),
                    ns(rd),
                    times(ratio),
                    times(BAR)
                );
            }
        }
    }
    if over == 0 {
        println!("ok equals-time: {read} readings, each at most {} times", times(BAR));
    } else {
        println!("FAIL equals-time: {over} of {read} readings over {} times", times(BAR));
    }
    assert_eq!(over, 0, "{over} of {read} readings over the bar");
}

/// `{a:1, b:[null, ...]}` with `n` nulls, and the same value with its two
/// keys the other way round: the array sits below a key out of step. The
/// review of `equals`' step read it at 1K, 16K and 128K items, where the
/// room took 48 bytes for each null.
fn nulls(n: u32) -> (Vec<u8>, Vec<u8>) {
    let items = Value::Array((0..n).map(|_| Value::Null).collect());
    let ab = Value::Object(vec![("a".into(), Value::Int(1)), ("b".into(), items.clone())]);
    let ba = Value::Object(vec![("b".into(), items), ("a".into(), Value::Int(1))]);
    let enc = |v: &Value| {
        let mut out = Vec::new();
        put_value(&mut out, v);
        out
    };
    (enc(&ab), enc(&ba))
}

/// Arrays below a key out of step, read as the bar's cases are, with no
/// bar (spec/SURFACE.md 5.11, "Fixed at `equals`' review"): at 1K, 16K and
/// 128K nulls, each form, the equal pair; `k` is the items. Then the
/// room's bytes after one compare at 1 MiB and 4 MiB of nulls (a count).
/// Ignored in the suite; run alone, under the box's timing lock:
///
/// ```text
/// cargo test --release -p wire --test equals_time -- --ignored --nocapture arrays
/// ```
#[test]
#[ignore = "a timed reading: run alone, under the box's timing lock"]
fn arrays_below_a_key_out_of_step() {
    for n in [1 << 10, 1 << 14, 1 << 17] {
        let (a, b) = nulls(n);
        assert!(equals(&a, &b) && a != b);
        for &form in FORMS {
            let (ratio, eq, rd) = reading(form, &a, &b, n);
            println!(
                "nulls {n}, {}: median {} a call, the strict read {}, {} times",
                form.name(),
                ns(eq),
                ns(rd),
                times(ratio)
            );
        }
    }
    for n in [1 << 20, 1 << 22] {
        let (a, b) = nulls(n);
        let mut room = Keys::new();
        assert!(equals_in(&a, &b, &mut room));
        println!("nulls {n}, {} bytes a value: the room holds {} bytes after one compare", a.len(), room.room());
    }
}
