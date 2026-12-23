//! A full disk's timed reading (spec/HEAL.md 2.11). The refusal sits on
//! every group's write path (the kernel's DESIGN 5.6, PK1), so while the
//! group's level is room it must cost one read of a byte the door already
//! has at hand and no heap. A reading, never a bar: every number it prints is
//! provisional until the quiet machine reads it.
//!
//! The cases, printed in nanoseconds an ask. One group leads, its 4,096
//! rows made off the clock; each run is 256 steps of 64 asks, each a
//! whole-row set of `{ name: 'user', n: 7 }` on the next row in turn:
//! - `judge`: the asks' step alone (`Input::Asks`), where the door sits;
//! - `step`: the whole leader step, as `guard_time.rs` runs it: each ask
//!   read by `wire`, judged, the batch sealed, appended, committed,
//!   applied and taken;
//! - `call`: 64 calls' takes a step (`Input::Call`), each on a partition
//!   of its own, where a call is refused once low; the rest off the clock,
//!   each call ended by a hand-in once its take has committed, its
//!   yardstick the CRC-32 of its row steps;
//! - `refused`: the same sets while the group is short, each refused
//!   `disk-full` at the door;
//! - `removes, short`: whole-row removes of rows not there while short,
//!   each read by `full::data` and taken (answered, no record);
//! - `post`: `Space::post` of free space that moves short each time, in
//!   nanoseconds a post;
//! - `spent`: `Space::spent` of one row's bytes far from short, in
//!   nanoseconds a row.
//!
//! Each run of a case is timed right after a run of its yardstick,
//! `wire`'s CRC-32 over the run's ask bytes, so a swing of the shared box
//! moves both. A process warms each case 3 runs, then times 9, and prints
//! the median of each and the median ratio. `the_write_path_times` names
//! nothing of `full.rs`, so this file cut at `the_refusal_times` builds on
//! a kernel without it too, for a reading beside one. The table's ping
//! and tick, which read each machine's full time, are read by
//! `members_speed.rs`.
//!
//! The reading on this box (provisional; median ns, the median ratio to
//! the yardstick beside it), the write path twelve runs, each beside one
//! of the kernel before the two levels in the order A B B A: `judge` 252.0
//! (12.28; before, 12.28), `step` 633.8 (30.74; before, 30.68), `call`
//! 363.6 (32.33; before, 31.92); the refusal's cases five runs:
//! `refused` 61.7 (3.04), `removes, short` 260.4 (20.62), `post` 4.1,
//! `spent` 3.7.

extern crate alloc;

use core::hint::black_box;
use std::time::Instant;

use kernel::{Ask, CallAsk, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
use wire::ask::{put_ask_write, AskParts, Guard, Item};
use wire::change::{put_steps, Step, Type};
use wire::hand::{put_hand_in, Head, Outcome};
use wire::value::{put_value, Value};
use wire::{Keys, Reader};

mod common;

const OPTS: GroupOpts =
    GroupOpts { resource: [12; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// Asks a step.
const K: u64 = 64;
/// Steps a run.
const STEPS: u64 = 256;
/// The rows the sets write in turn.
const ROWS: u64 = 4096;
/// The calls' stream.
const CALLS: u64 = 2;
/// Runs warmed, then timed.
const WARM: usize = 3;
const TIMED: usize = 9;

fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

/// A whole-row set of `value` on `["p", row]`, or its remove.
fn write(row: &str, value: Option<&[u8]>) -> Vec<u8> {
    let rows = [Step::Text("p"), Step::Text(row)];
    let ty = if value.is_some() { Type::Update } else { Type::Remove };
    let mut out = Vec::new();
    put_ask_write(&mut out, ty, &rows, &[], None, value, Guard::None);
    out
}

/// One group that leads, and its client's numbers.
struct Side {
    g: Group,
    c: Chunks,
    fx: Effects,
    next: u64,
    floor: u64,
    index: u64,
    row: u64,
    value: Vec<u8>,
    /// The calls' next number and their floor.
    call: u64,
    call_floor: u64,
}

impl Side {
    fn new() -> Side {
        let user = Value::Object(vec![("name".into(), Value::Text("user".into())), ("n".into(), Value::Int(7))]);
        let mut s = Side {
            g: common::group(&OPTS),
            c: Chunks::new(),
            fx: Effects::new(),
            next: 1,
            floor: 1,
            index: 0,
            row: 0,
            value: enc(&user),
            call: 1,
            call_floor: 1,
        };
        s.g.step(&mut s.c, Input::Gained { term: 1, tail: &[] }, &mut s.fx);
        for _ in 0..ROWS / K {
            let bytes = s.sets();
            s.whole(&bytes);
        }
        s
    }

    /// `K` sets on the next rows in turn.
    fn sets(&mut self) -> Vec<Vec<u8>> {
        (0..K)
            .map(|_| {
                let name = format!("r{}", self.row % ROWS);
                self.row += 1;
                write(&name, Some(&self.value))
            })
            .collect()
    }

    /// `K` removes of rows no set wrote.
    fn removes(&mut self) -> Vec<Vec<u8>> {
        (0..K)
            .map(|_| {
                let name = format!("gone{}", self.row);
                self.row += 1;
                write(&name, None)
            })
            .collect()
    }

    /// `K` calls' row keys, each on a partition of its own in turn.
    fn calls(&mut self) -> Vec<Vec<u8>> {
        (0..K)
            .map(|_| {
                let part = format!("call-{}", self.row % ROWS);
                self.row += 1;
                let mut key = Vec::new();
                put_steps(&mut key, &[Step::Text(&part), Step::Text("c")]);
                key
            })
            .collect()
    }

    /// The asks of `bytes`, each read by `wire`, numbered in turn.
    fn asks<'a>(&mut self, bytes: &'a [Vec<u8>], keys: &mut Keys) -> Vec<Ask<'a>> {
        bytes
            .iter()
            .map(|b| {
                let w = Reader::new(b).ask_write(keys).expect("a reading's write reads strictly");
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
            .collect()
    }

    /// The rest of a leader step after its asks: sealed, appended,
    /// committed, applied and taken. Gives the asks taken, those the asks'
    /// step answered at once among them.
    fn after(&mut self) -> u64 {
        let at_once = u64::try_from(self.fx.answers.iter().filter(|a| a.code == 0).count()).unwrap();
        self.g.step(&mut self.c, Input::Seal { clock: 1 }, &mut self.fx);
        let data = core::mem::take(&mut self.fx.batch);
        let taken = u64::try_from(self.fx.answers.iter().filter(|a| a.code == 0).count()).unwrap();
        if data.is_empty() {
            return at_once + taken;
        }
        self.index += 1;
        let index = self.index;
        self.g.step(&mut self.c, Input::Appended { index, term: 1 }, &mut self.fx);
        self.g.step(&mut self.c, Input::Committed { index }, &mut self.fx);
        let committed = u64::try_from(self.fx.answers.iter().filter(|a| a.code == 0).count()).unwrap();
        self.g.step(&mut self.c, Input::Apply(Entry { index, term: 1, data: &data }), &mut self.fx);
        self.g.step(&mut self.c, Input::Take, &mut self.fx);
        at_once + taken + committed
    }

    /// The whole leader step on `bytes`, every ask taken: ns.
    fn whole(&mut self, bytes: &[Vec<u8>]) -> u128 {
        let t = Instant::now();
        let mut keys = Keys::new();
        let asks = self.asks(bytes, &mut keys);
        self.g.step(&mut self.c, Input::Asks(black_box(&asks)), &mut self.fx);
        assert!(self.fx.full.is_none(), "a step's asks fit one batch");
        let taken = self.after();
        let took = t.elapsed().as_nanos();
        assert_eq!(taken, u64::try_from(bytes.len()).unwrap(), "every ask taken");
        self.floor += taken;
        took
    }

    /// The asks' step alone on `bytes`, the rest off the clock: ns. Each
    /// ask is answered `code`, or taken when `code` is 0.
    fn judge(&mut self, bytes: &[Vec<u8>], code: u8) -> u128 {
        let mut keys = Keys::new();
        let asks = self.asks(bytes, &mut keys);
        let t = Instant::now();
        self.g.step(&mut self.c, Input::Asks(black_box(&asks)), &mut self.fx);
        let took = t.elapsed().as_nanos();
        assert!(self.fx.full.is_none(), "a step's asks fit one batch");
        if code != 0 {
            assert!(self.fx.answers.iter().all(|a| a.code == code), "every ask answered {code}");
        }
        let taken = self.after();
        if code == 0 {
            assert_eq!(taken, u64::try_from(bytes.len()).unwrap(), "every ask taken");
            self.floor += taken;
        } else {
            // A refused ask leaves its stream's mark where it was: the next
            // asks go on from the same floor, numbered anew.
            self.next = self.floor;
        }
        took
    }
}

impl Side {
    /// The calls' steps alone on `keys`, each a call's take, the rest off
    /// the clock: sealed, appended, committed, applied and taken, then each
    /// call ended by a hand-in with no change. ns.
    fn take(&mut self, keys: &[Vec<u8>]) -> u128 {
        let calls: Vec<CallAsk<'_>> = keys
            .iter()
            .map(|k| {
                let rows = Reader::new(k).steps().expect("a row key reads strictly");
                let number = self.call;
                self.call += 1;
                let reply = Reply { link: 3, tag: 0, ask: number, session: 1 };
                CallAsk { reply, stream: CALLS, number, floor: self.call_floor, copy: 0, before: 0, rows }
            })
            .collect();
        let mut answered = 0;
        let t = Instant::now();
        for call in &calls {
            self.g.step(&mut self.c, Input::Call(black_box(*call)), &mut self.fx);
            answered += self.fx.answers.len();
        }
        let took = t.elapsed().as_nanos();
        assert!(answered == 0 && self.fx.full.is_none(), "every call taken, its take answering nothing");
        self.after();
        assert_eq!(self.fx.calls.len(), calls.len(), "every call goes up");
        let undefined = enc(&Value::Undefined);
        let mut ended = 0;
        for call in &calls {
            let head = Head { resource: OPTS.resource, group: OPTS.group, link: 3, ask: call.reply.ask };
            let mut bytes = Vec::new();
            put_hand_in(&mut bytes, &head, Outcome::Ended(&undefined), 0);
            self.g.step(&mut self.c, Input::HandIn(&bytes), &mut self.fx);
            ended += self.fx.answers.iter().filter(|a| a.code == 0).count();
        }
        assert_eq!(ended, calls.len(), "every call ends at once, its take committed");
        self.after();
        self.call_floor = self.call;
        took
    }
}

/// One run of a case: `STEPS` steps, its asks made off the clock. Gives
/// the case's ns and the yardstick's, run first over the same bytes.
fn run(
    s: &mut Side,
    make: fn(&mut Side) -> Vec<Vec<u8>>,
    case: &mut dyn FnMut(&mut Side, &[Vec<u8>]) -> u128,
) -> (u128, u128) {
    let steps: Vec<Vec<Vec<u8>>> = (0..STEPS).map(|_| make(s)).collect();
    let t = Instant::now();
    let mut crc = 0u32;
    for bytes in &steps {
        for b in bytes {
            crc ^= wire::crc::crc32(black_box(b));
        }
    }
    black_box(crc);
    let yard = t.elapsed().as_nanos();
    let mut took = 0;
    for bytes in &steps {
        took += case(s, bytes);
    }
    (took, yard)
}

fn median(mut v: Vec<u128>) -> u128 {
    v.sort_unstable();
    v[v.len() / 2]
}

/// Tenths of a nanosecond an ask, shown.
fn shown(tenths: u128) -> String {
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// A case warmed, then timed: its line.
#[allow(clippy::print_stdout)]
fn read(
    name: &str,
    s: &mut Side,
    make: fn(&mut Side) -> Vec<Vec<u8>>,
    mut case: impl FnMut(&mut Side, &[Vec<u8>]) -> u128,
) {
    for _ in 0..WARM {
        run(s, make, &mut case);
    }
    let asks = u128::from(K * STEPS);
    let (mut times, mut yards, mut ratios) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..TIMED {
        let (took, yard) = run(s, make, &mut case);
        times.push(took * 10 / asks);
        yards.push(yard * 10 / asks);
        ratios.push(took * 100 / yard.max(1));
    }
    let ratio = median(ratios);
    println!(
        "{name:<16} {:>7} ns an ask, the asks' CRC-32 {:>6} ns, {}.{:02} times",
        shown(median(times)),
        shown(median(yards)),
        ratio / 100,
        ratio % 100
    );
}

/// The write path: nothing here names `full.rs`.
#[test]
#[ignore = "a timed reading: run alone, under the timing lock"]
fn the_write_path_times() {
    let mut s = Side::new();
    read("judge", &mut s, Side::sets, |s, b| s.judge(b, 0));
    read("step", &mut s, Side::sets, Side::whole);
    read("call", &mut s, Side::calls, Side::take);
}

/// The refusal's own cases.
#[test]
#[ignore = "a timed reading: run alone, under the timing lock"]
#[allow(clippy::print_stdout)]
fn the_refusal_times() {
    let mut s = Side::new();
    s.g.short(kernel::full::Level::Short);
    read("refused", &mut s, Side::sets, |s, b| s.judge(b, kernel::full::DISK_FULL));
    read("removes, short", &mut s, Side::removes, |s, b| s.judge(b, 0));
    s.g.short(kernel::full::Level::Room);
    let mut space = kernel::full::Space::new();
    space.reserve(1 << 20);
    let n = 1u64 << 22;
    let t = Instant::now();
    let mut changed = 0u64;
    for i in 0..n {
        changed += u64::from(space.post(black_box(if i % 2 == 0 { 0 } else { 1 << 30 }), 0));
    }
    let took = t.elapsed().as_nanos();
    assert_eq!(changed, n, "each post moves the level");
    println!("post             {:>7} ns a post", shown(took * 10 / u128::from(n)));
    space.post(1 << 40, 0);
    let t = Instant::now();
    for _ in 0..n {
        changed += u64::from(space.spent(black_box(100)));
    }
    let took = t.elapsed().as_nanos();
    assert_eq!(changed, n, "no row handed moves the level");
    println!("spent            {:>7} ns a row", shown(took * 10 / u128::from(n)));
}
