//! The timed reading of the `equals` guard (spec/SURFACE.md 5.11, "The
//! guard's speed", written before its code): what an `equals` guard adds to
//! a write over the same write with no guard, through the kernel's whole
//! leader step. A count and a time, no bar.
//!
//! Ignored in the suite. Run it alone, under the box's timing lock:
//!
//! ```text
//! cargo test --release -p kernel --test guard_time -- --ignored --nocapture
//! ```
//!
//! **The step**, as `log_end_time.rs` runs it: the asks made before the
//! clock, then on the clock each ask read by `wire`, judged, the batch
//! sealed, appended, committed, applied and taken, the commit at once.
//!
//! **The frames.** 10,000 rows, 64 asks a step, each on the next row in
//! turn. R1, R64 and R8: each ask a whole-row set of the row's own value,
//! guarded by `equals` of that value with its keys in reverse order at
//! every level, so the compare goes out of step at once, against the same
//! set with no guard; the rows `{ name: 'user', n: 7 }` (R1), an object of
//! 64 keys (R64, the bench's F64) and a row nested 8 deep with four keys a
//! level (R8, the bar's D8). F: a field set of `n` to 7 on
//! `{ name: 'user', n: 7 }`, guarded by `equals: 7`, against the same field
//! set with no guard. Every ask of both forms is taken.
//!
//! **The reading**: each frame's median over 21 timed rounds after one
//! untimed, guarded and plain in turn round by round, in ns an ask; the
//! added time is guarded less plain. Each form keeps its own group.
//!
//! **The count**: with `GUARD_FORM` set to a frame and a form (`R1-guarded`,
//! `R1-plain`, `R64-guarded`, ..., `F-plain`), the test runs that form
//! alone: one untimed round, then the steps of one round in `measured`,
//! with every ask made before it. Under callgrind with
//! `--toggle-collect=*measured*`, the instructions over the asks it prints
//! are its instructions an ask.
#![allow(clippy::float_arithmetic)]

extern crate alloc;

use std::time::Instant;

use kernel::{Ask, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
use wire::ask::{put_ask_write, AskParts, Guard, Item};
use wire::change::{Step, Type};
use wire::value::{put_value, Value};
use wire::{Keys, Reader};

mod common;

const OPTS: GroupOpts =
    GroupOpts { resource: [11; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// The asks a round makes in each form.
const ROUND: u64 = 4096;
/// Asks a step.
const K: u64 = 64;
/// Timed rounds, after one untimed.
const ROUNDS: usize = 21;
/// The rows.
const ROWS: u64 = 10_000;

/// What a frame's rows hold and its asks write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Frame {
    /// `{ name: 'user', n: 7 }`, set whole.
    R1,
    /// 64 keys, set whole.
    R64,
    /// Nested 8 deep, four keys a level, set whole.
    R8,
    /// `{ name: 'user', n: 7 }`, its field `n` set.
    F,
}

impl Frame {
    fn name(self) -> &'static str {
        match self {
            Frame::R1 => "R1",
            Frame::R64 => "R64",
            Frame::R8 => "R8",
            Frame::F => "F",
        }
    }

    /// The row's value.
    fn row(self) -> Value {
        let user = || Value::Object(vec![("name".into(), Value::Text("user".into())), ("n".into(), Value::Int(7))]);
        match self {
            Frame::R1 | Frame::F => user(),
            Frame::R64 => Value::Object((0..64).map(|i| (format!("k{i}"), Value::Int(i))).collect()),
            Frame::R8 => (1..=8).rev().fold(Value::Int(8), |below, level| {
                Value::Object(vec![
                    ("n".into(), Value::Int(level)),
                    ("s".into(), Value::Text("abcdefgh".into())),
                    ("t".into(), Value::Bool(true)),
                    ("next".into(), below),
                ])
            }),
        }
    }
}

/// `v` with every object's keys in reverse order, at every level.
fn reversed(v: &Value) -> Value {
    match v {
        Value::Object(fields) => Value::Object(fields.iter().rev().map(|(k, v)| (k.clone(), reversed(v))).collect()),
        Value::Array(items) => Value::Array(items.iter().map(reversed).collect()),
        other => other.clone(),
    }
}

fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

/// One form's group, its client's numbers, and its next row.
struct Side {
    g: Group,
    c: Chunks,
    fx: Effects,
    frame: Frame,
    guarded: bool,
    next: u64,
    floor: u64,
    index: u64,
    row: u64,
    /// The value an ask sets, and the guard's operand.
    value: Vec<u8>,
    operand: Vec<u8>,
}

impl Side {
    fn new(frame: Frame, guarded: bool) -> Side {
        let row = frame.row();
        let (value, operand) = match frame {
            Frame::F => (enc(&Value::Int(7)), enc(&Value::Int(7))),
            _ => (enc(&row), enc(&reversed(&row))),
        };
        let mut s = Side {
            g: common::group(&OPTS),
            c: Chunks::new(),
            fx: Effects::new(),
            frame,
            guarded,
            next: 1,
            floor: 1,
            index: 0,
            row: 0,
            value,
            operand,
        };
        s.g.step(&mut s.c, Input::Gained { term: 1, tail: &[] }, &mut s.fx);
        // The rows, made untimed.
        let whole = enc(&row);
        for chunk in (0..ROWS).collect::<Vec<_>>().chunks(64) {
            let bytes: Vec<Vec<u8>> =
                chunk.iter().map(|r| write(&format!("r{r}"), &[], &whole, None)).collect::<Vec<_>>();
            s.step(&bytes);
        }
        s
    }

    /// The bytes of `k` asks of this form, made before the clock.
    fn make(&mut self, k: u64) -> Vec<Vec<u8>> {
        (0..k)
            .map(|_| {
                let name = format!("r{}", self.row % ROWS);
                self.row += 1;
                let path: &[&str] = if self.frame == Frame::F { &["n"] } else { &[] };
                let guard = self.guarded.then_some(&self.operand[..]);
                write(&name, path, &self.value, guard)
            })
            .collect()
    }

    /// One leader step on the asks `bytes`: read, judged, sealed,
    /// appended, committed, applied and taken; every ask taken.
    fn step(&mut self, bytes: &[Vec<u8>]) {
        let mut keys = Keys::new();
        let asks: Vec<Ask<'_>> = bytes
            .iter()
            .map(|b| {
                let w = Reader::new(b).ask_write(&mut keys).expect("a bench's write reads strictly");
                let number = self.next;
                self.next += 1;
                let parts = AskParts {
                    stream: 1,
                    number,
                    floor: self.floor,
                    copy: 0,
                    before: number - 1,
                    count: 1,
                    item: Item::Write(w),
                };
                Ask { reply: Reply { link: 1, tag: 0, ask: number, session: 1 }, parts }
            })
            .collect();
        self.g.step(&mut self.c, Input::Asks(&asks), &mut self.fx);
        assert!(self.fx.full.is_none(), "a step's asks fit one batch");
        self.g.step(&mut self.c, Input::Seal { clock: 1 }, &mut self.fx);
        let data = core::mem::take(&mut self.fx.batch);
        self.index += 1;
        let index = self.index;
        self.g.step(&mut self.c, Input::Appended { index, term: 1 }, &mut self.fx);
        self.g.step(&mut self.c, Input::Committed { index }, &mut self.fx);
        let taken = u64::try_from(self.fx.answers.iter().filter(|a| a.code == 0).count()).unwrap();
        assert_eq!(taken, u64::try_from(bytes.len()).unwrap(), "every ask taken, its guard passed");
        self.floor += taken;
        self.g.step(&mut self.c, Input::Apply(Entry { index, term: 1, data: &data }), &mut self.fx);
        self.g.step(&mut self.c, Input::Take, &mut self.fx);
    }

    /// One round of `ROUND` asks: ns an ask.
    fn round(&mut self) -> f64 {
        let mut total = 0u128;
        for _ in 0..ROUND / K {
            let bytes = self.make(K);
            let t = Instant::now();
            self.step(&bytes);
            total += t.elapsed().as_nanos();
        }
        total as f64 / ROUND as f64
    }
}

/// A whole-row or field set on `["p", row]` at `path` of `value`, guarded
/// by `equals` of `operand` when given.
fn write(row: &str, path: &[&str], value: &[u8], operand: Option<&[u8]>) -> Vec<u8> {
    let rows = [Step::Text("p"), Step::Text(row)];
    let path: Vec<Step<'_>> = path.iter().map(|s| Step::Text(s)).collect();
    let guard = operand.map_or(Guard::None, Guard::Equals);
    let mut out = Vec::new();
    put_ask_write(&mut out, Type::Update, &rows, &path, None, Some(value), guard);
    out
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// The steps of one round, every ask made before: what callgrind counts.
#[inline(never)]
fn measured(side: &mut Side, steps: &[Vec<Vec<u8>>]) {
    for bytes in steps {
        side.step(bytes);
    }
}

const FRAMES: [Frame; 4] = [Frame::R1, Frame::R64, Frame::R8, Frame::F];

#[test]
#[ignore = "a timed reading: run alone, under the timing lock"]
fn the_equals_guard_times() {
    #[allow(clippy::print_stdout)]
    if let Ok(form) = std::env::var("GUARD_FORM") {
        let (name, which) = form.split_once('-').expect("a frame and a form, as R1-guarded");
        let frame = FRAMES.into_iter().find(|f| f.name() == name).expect("a frame: R1, R64, R8 or F");
        let mut side = Side::new(frame, which == "guarded");
        side.round();
        let steps: Vec<Vec<Vec<u8>>> = (0..ROUND / K).map(|_| side.make(K)).collect();
        measured(&mut side, &steps);
        println!("count {form}: {ROUND} asks in measured");
        return;
    }
    let mut lines = Vec::new();
    for frame in FRAMES {
        let mut sides = [Side::new(frame, true), Side::new(frame, false)];
        for s in &mut sides {
            s.round();
        }
        let mut times = [Vec::new(), Vec::new()];
        for _ in 0..ROUNDS {
            for (s, t) in sides.iter_mut().zip(&mut times) {
                t.push(s.round());
            }
        }
        let [guarded, plain] = times.map(median);
        lines.push(format!(
            "{}: guarded {guarded:.0} ns, plain {plain:.0} ns, added {:.0} ns an ask",
            frame.name(),
            guarded - plain
        ));
    }
    #[allow(clippy::print_stdout)]
    for l in &lines {
        println!("{l}");
    }
}
