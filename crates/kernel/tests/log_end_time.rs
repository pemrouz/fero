//! The timed reading of A2's log-end walk (spec/SURFACE.md 5.6, "The
//! timed reading", written before any run): what reading the value at the
//! log end adds to an op over a plain write that reads no value, through
//! the kernel's whole leader step.
//!
//! Ignored in the suite. Run it alone, under the box's timing lock, three
//! times one after another at one commit with nothing uncommitted:
//!
//! ```text
//! cargo test --release -p kernel --test log_end_time -- --ignored --nocapture
//! ```
//!
//! **The step**, as PK1's since B9a: the asks made before the clock, then
//! on the clock each ask read by `wire`, judged, the batch sealed,
//! appended, committed, applied and taken. With the commit 4 steps late,
//! each step commits and applies the batch sealed 4 steps before, so up to
//! 4 sealed batches are read through the door.
//!
//! **The frames.** H: K asks a step (1, 8, 64) on one counter row, the op a
//! whole-row add of 1, the plain form a whole-row set of a number with no
//! guard. F: the same on the field `n` of one row `{ name: 'user', n }`,
//! the plain form a field set of a number. Each of H and F with the commit
//! at once and 4 steps late. S: 10,000 rows, 64 asks a step, each on the
//! next row in turn, whole-row add against whole-row set, the commit at
//! once.
//!
//! **The reading**: each frame's median over 21 timed rounds after one
//! untimed, op and plain in turn round by round, in ns an ask; the added
//! time is op less plain. After the untimed round every ask of both forms
//! must be taken, and the counter rows hold the count. Each form keeps its
//! own group, so nothing one does warms the other's tables.
//!
//! **The overlay** (5.6, the overlay's build, written after the walk's
//! three runs): with `--features overlay`, each frame times two more
//! forms in turn with the walk's, an op and a plain write whose group
//! enters every write it takes at once in its row's pending value
//! (`Group::enter_at_judging`).
#![allow(clippy::float_arithmetic)]

extern crate alloc;

use alloc::collections::VecDeque;
use std::time::Instant;

use kernel::{Ask, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
use wire::ask::{put_ask_op_write, put_ask_write, AskParts, Guard, Item};
use wire::change::{put_steps, Step, Type};
use wire::op::Op;
use wire::value::{put_value, Value};
use wire::{Keys, Reader};

mod common;

const OPTS: GroupOpts =
    GroupOpts { resource: [9; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// The asks a round makes in each form.
const ROUND: u64 = 4096;
/// Timed rounds, after one untimed.
const ROUNDS: usize = 21;
/// The rows of frame S.
const ROWS: u64 = 10_000;

/// What a frame's asks write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Frame {
    /// One counter row, whole.
    H,
    /// The field `n` of one row.
    F,
    /// 10,000 rows, the next in turn.
    S,
}

/// One form's group, its client's numbers and its batches not yet applied.
struct Side {
    g: Group,
    c: Chunks,
    fx: Effects,
    op: bool,
    frame: Frame,
    /// Steps late the commit and the apply come.
    late: usize,
    next: u64,
    floor: u64,
    index: u64,
    /// Sealed and appended, not yet committed and applied: index and bytes.
    held: VecDeque<(u64, Vec<u8>)>,
    /// The asks taken so far.
    done: u64,
    /// The next row of frame S.
    row: u64,
}

/// A form a frame times: an op or a plain write, and whether its group
/// enters each write at its judging (the overlay).
#[derive(Clone, Copy)]
struct Form {
    op: bool,
    entered: bool,
}

/// The forms each frame times, in turn.
#[cfg(not(feature = "overlay"))]
const FORMS: [Form; 2] = [Form { op: true, entered: false }, Form { op: false, entered: false }];
#[cfg(feature = "overlay")]
const FORMS: [Form; 4] = [
    Form { op: true, entered: false },
    Form { op: false, entered: false },
    Form { op: true, entered: true },
    Form { op: false, entered: true },
];

impl Side {
    fn new(frame: Frame, form: Form, late: usize) -> Side {
        let op = form.op;
        let mut s = Side {
            g: common::group(&OPTS),
            c: Chunks::new(),
            fx: Effects::new(),
            op,
            frame,
            late,
            next: 1,
            floor: 1,
            index: 0,
            held: VecDeque::new(),
            done: 0,
            row: 0,
        };
        #[cfg(feature = "overlay")]
        s.g.enter_at_judging(form.entered);
        #[cfg(not(feature = "overlay"))]
        assert!(!form.entered, "the overlay is built only with its feature");
        s.g.step(&mut s.c, Input::Gained { term: 1, tail: &[] }, &mut s.fx);
        // The row frame F writes into, and S's rows, made untimed.
        match frame {
            Frame::H => {}
            Frame::F => {
                let mut v = Vec::new();
                put_value(
                    &mut v,
                    &Value::Object(vec![("name".into(), Value::Text("user".into())), ("n".into(), Value::Int(0))]),
                );
                let bytes = vec![write(&["c"], &[], &v, false)];
                s.step(&bytes);
                s.drain();
            }
            Frame::S => {
                let mut v = Vec::new();
                put_value(&mut v, &Value::Int(0));
                for chunk in (0..ROWS).collect::<Vec<_>>().chunks(64) {
                    let names: Vec<String> = chunk.iter().map(|r| format!("r{r}")).collect();
                    let bytes: Vec<Vec<u8>> = names.iter().map(|n| write(&[n], &[], &v, false)).collect();
                    s.step(&bytes);
                }
                s.drain();
            }
        }
        s.done = 0;
        s
    }

    /// The bytes of `k` asks of this form, made before the clock.
    fn make(&mut self, k: u64) -> Vec<Vec<u8>> {
        let mut one = Vec::new();
        put_value(&mut one, &Value::Int(1));
        (0..k)
            .map(|_| match self.frame {
                Frame::H => write(&["c"], &[], &one, self.op),
                Frame::F => write(&["c"], &["n"], &one, self.op),
                Frame::S => {
                    let name = format!("r{}", self.row % ROWS);
                    self.row += 1;
                    write(&[&name], &[], &one, self.op)
                }
            })
            .collect()
    }

    /// One leader step on the asks `bytes`: read, judged, sealed,
    /// appended, and the batch `late` steps back committed, applied and
    /// taken.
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
        let held: Vec<(u64, &[u8])> = self.held.iter().map(|(i, b)| (*i, &b[..])).collect();
        self.g.step_held(&mut self.c, Input::Asks(&asks), &held, &mut self.fx);
        assert!(self.fx.full.is_none(), "a step's asks fit one batch");
        self.g.step(&mut self.c, Input::Seal { clock: 1 }, &mut self.fx);
        let data = core::mem::take(&mut self.fx.batch);
        self.index += 1;
        self.g.step(&mut self.c, Input::Appended { index: self.index, term: 1 }, &mut self.fx);
        self.held.push_back((self.index, data));
        while self.held.len() > self.late {
            self.settle();
        }
    }

    /// The oldest batch held committed, applied and taken.
    fn settle(&mut self) {
        let (index, data) = self.held.pop_front().expect("a batch held");
        self.g.step(&mut self.c, Input::Committed { index }, &mut self.fx);
        let taken = u64::try_from(self.fx.answers.iter().filter(|a| a.code == 0).count()).unwrap();
        assert_eq!(taken, u64::try_from(self.fx.answers.len()).unwrap(), "every ask taken");
        self.done += taken;
        self.floor += taken;
        self.g.step(&mut self.c, Input::Apply(Entry { index, term: 1, data: &data }), &mut self.fx);
        self.g.step(&mut self.c, Input::Take, &mut self.fx);
    }

    /// Every batch held settled.
    fn drain(&mut self) {
        while !self.held.is_empty() {
            self.settle();
        }
    }

    /// One round of `ROUND` asks, `k` a step: ns an ask.
    fn round(&mut self, k: u64) -> f64 {
        let mut total = 0u128;
        for _ in 0..ROUND / k {
            let bytes = self.make(k);
            let t = Instant::now();
            self.step(&bytes);
            total += t.elapsed().as_nanos();
        }
        total as f64 / ROUND as f64
    }

    /// The value of row `["p", row]` once applied.
    fn value(&self, row: &str) -> Vec<u8> {
        let mut want = Vec::new();
        put_steps(&mut want, &[Step::Text("p"), Step::Text(row)]);
        let mut found = Vec::new();
        self.g.rows(&self.c, &mut |k, _, b| {
            if k == want.as_slice() {
                found = b.to_vec();
            }
        });
        found
    }
}

/// A write on `["p", row...]` at `path` of `value`: a set, or an add.
fn write(row: &[&str], path: &[&str], value: &[u8], op: bool) -> Vec<u8> {
    let mut rows = vec![Step::Text("p")];
    rows.extend(row.iter().map(|r| Step::Text(r)));
    let path: Vec<Step<'_>> = path.iter().map(|s| Step::Text(s)).collect();
    let mut out = Vec::new();
    if op {
        put_ask_op_write(&mut out, false, &rows, &path, value, Guard::None, Op::Add);
    } else {
        put_ask_write(&mut out, Type::Update, &rows, &path, None, Some(value), Guard::None);
    }
    out
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// One frame: its forms in turn, round by round. Gives each form's
/// median, in the order of [`FORMS`].
fn frame(frame: Frame, k: u64, late: usize) -> Vec<f64> {
    let mut sides: Vec<Side> = FORMS.iter().map(|f| Side::new(frame, *f, late)).collect();
    for s in &mut sides {
        s.round(k);
    }
    // After the untimed round: every ask taken, and the counter rows hold
    // the count.
    for s in &mut sides {
        let done = s.done + u64::try_from(s.held.len()).unwrap() * k;
        assert_eq!(done, ROUND, "every ask of every form taken");
        s.drain();
    }
    let want = |n: u64| {
        let mut v = Vec::new();
        put_value(&mut v, &Value::Int(i32::try_from(n).unwrap()));
        v
    };
    for s in sides.iter().filter(|s| s.op) {
        match frame {
            Frame::H => assert_eq!(s.value("c"), want(ROUND)),
            Frame::F => {
                let mut v = Vec::new();
                let n = Value::Int(i32::try_from(ROUND).unwrap());
                put_value(&mut v, &Value::Object(vec![("name".into(), Value::Text("user".into())), ("n".into(), n)]));
                assert_eq!(s.value("c"), v);
            }
            Frame::S => assert_eq!(s.value("r0"), want(ROUND.div_ceil(ROWS))),
        }
    }
    let mut times: Vec<Vec<f64>> = sides.iter().map(|_| Vec::new()).collect();
    for _ in 0..ROUNDS {
        for (s, t) in sides.iter_mut().zip(&mut times) {
            t.push(s.round(k));
        }
    }
    times.into_iter().map(median).collect()
}

/// A frame's line: the walk's op and plain, then the overlay's when built.
fn line(name: &str, m: &[f64]) -> String {
    let mut l = format!("{name}: op {:.0} ns, plain {:.0} ns, added {:.0} ns", m[0], m[1], m[0] - m[1]);
    if let [op, plain] = m[2..] {
        l += &format!(" | overlay: op {op:.0} ns, plain {plain:.0} ns, added {:.0} ns", op - plain);
    }
    l
}

#[test]
#[ignore = "a timed reading: run alone, under the timing lock"]
fn the_log_end_walks_time() {
    let mut lines = Vec::new();
    for (name, f) in [("H", Frame::H), ("F", Frame::F)] {
        for late in [0, 4] {
            for k in [1, 8, 64] {
                let when = if late == 0 { "at once" } else { "4 late" };
                lines.push(line(&format!("{name} K={k:<2} {when}"), &frame(f, k, late)));
            }
        }
    }
    lines.push(line("S K=64 at once", &frame(Frame::S, 64, 0)));
    #[allow(clippy::print_stdout)]
    for l in &lines {
        println!("{l}");
    }
}
