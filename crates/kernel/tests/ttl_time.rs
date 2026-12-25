//! What a ttl costs (spec/SURFACE.md 5.13, "What a ttl costs"): a write
//! with a ttl, a touch and an expiry, against a plain write and a plain
//! whole remove, through the kernel's whole leader step. A count, a time
//! and the end tables' bytes; the check lines are read from the counts by
//! hand.
//!
//! Ignored in the suite. Run it alone, under the box's timing lock:
//!
//! ```text
//! cargo test --release -p kernel --test ttl_time -- --ignored --nocapture --test-threads 1
//! ```
//!
//! **The step**, as `guard_time.rs` runs it: the asks made before the
//! clock, then on the clock each ask read by `wire`, judged, the batch
//! sealed, appended, committed, applied and taken. Every seal is stamped
//! with one clock, which moves for an expiry's seals and by 1 before each
//! touch round, so that each touch moves its row's end.
//!
//! **The frames.** One group, made as `tests/ttl.rs` makes it, leads.
//! Before any reading it holds `others` rows with an end far off (10^3 or
//! 10^5, the "other ends") and 4,096 rows of 8 small fields, which the
//! write forms write in turn, an ask a row. The forms: a plain whole-row
//! set of a row's value; the same with a ttl; a touch with a ttl; a touch
//! with none, which keeps the row's length (V5-81); a plain whole remove;
//! and the expiry of `n` rows that end at one time, n = 1,
//! 1,000 and 100,000, made off the clock with the ttl 1, then on the clock
//! seals past their end and applies until every one is gone. Before each
//! write form's round its rows are made ready off the clock: a plain set,
//! a ttl set and a remove meet rows with no end, set plain again; a touch
//! of either form meets rows a ttl set gave an end.
//!
//! **The time**: each form's median over 21 timed rounds after one
//! untimed (5 for the expiry of 100,000), in ns an ask, or a row gone.
//!
//! **The count**: with `TTL_COUNT` set to `form,others,k` (forms `plain`,
//! `ttl`, `touch`, `touch0`, `remove`, `expiry`), the test runs that form
//! alone:
//! for a write form, `k` asks in steps of 64 in `measured`, every ask made
//! before it; for `expiry`, the `k` rows made before it and their seals
//! and applies in it. Under callgrind with `--toggle-collect=*measured*`,
//! the instructions with `k` less those with `k` = 0, over `k`, are its
//! instructions an ask or a row. The leader's heap of ends is made again
//! just before a write form's `measured` ([`Side::fresh_heap`]), so that
//! no form's counted asks hold a rebuild of it, which the count checks.
//!
//! **The bytes**: with `TTL_BYTES` set to `leader` or `follower` and
//! `ttl`, `tied` or `plain` (`leader-ttl`, ...), the test makes 10^5 rows,
//! with an end, tied to the writer's session (spec/SURFACE.md 5.17) or
//! neither, on a leader, or on a follower applying a leader's batches,
//! and prints how much the process's resident memory grew. The bytes the
//! end tables hold a row are the `ttl` growth less the `plain`, over 10^5,
//! and the ties' the `tied` growth less the `plain`.
//! The workspace forbids `unsafe`, in its tests too, so no counting
//! allocator can read them (DESIGN 7.3 item 12); the resident memory of a
//! fresh process is read instead, to its 4 KiB pages.
#![allow(clippy::float_arithmetic)]

extern crate alloc;

use std::time::Instant;

use kernel::{Chunks, Effects, Entry, Group, GroupOpts, Input};
use wire::ask::{put_ask_more_write, put_ask_tied_write, put_ask_touch, Guard};
use wire::change::{Step, Type};
use wire::value::Value;
use wire::Keys;

mod common;
use common::ask::enc;
use common::writer::{seal, settle, Writer};
#[path = "common/timing.rs"]
mod timing;
use timing::median_float;

const OPTS: GroupOpts =
    GroupOpts { resource: [6; 16], group: 1, slots: 2, held: (0, 2), key: kernel::index::Key::FIXED };

/// The asks a round makes in a write form, one on each of the rows.
const ROUND: u64 = 4096;
/// The rows the write forms write.
const ROWS: u64 = ROUND;
/// Asks a step.
const K: u64 = 64;
/// Timed rounds, after one untimed; fewer for the expiry of 100,000.
const ROUNDS: usize = 21;
const BIG_ROUNDS: usize = 5;
/// The time of the first seal, W from then on.
const CLOCK: u64 = 1_000_000;
/// The other rows' ttl, and a write form's: none ends in a reading.
const FAR: u64 = 1 << 40;
const TTL: u64 = 1 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Plain,
    Ttl,
    Touch,
    /// A touch with no ttl, which keeps the row's length.
    Touch0,
    Remove,
}

impl Form {
    fn name(self) -> &'static str {
        match self {
            Form::Plain => "plain",
            Form::Ttl => "ttl",
            Form::Touch => "touch",
            Form::Touch0 => "touch0",
            Form::Remove => "remove",
        }
    }
}

/// A row of 8 small fields.
fn row_value() -> Vec<u8> {
    let fields = ["a", "b", "c", "d", "e", "f", "g", "h"];
    enc(&Value::Object(fields.iter().zip(1i32..).map(|(k, n)| (k.to_string(), Value::Int(n))).collect()))
}

/// A whole-row set of `value` on `["p", row]`, with `ttl` when not 0.
fn set(row: &str, value: &[u8], ttl: u64) -> Vec<u8> {
    let rows = [Step::Text("p"), Step::Text(row)];
    let mut out = Vec::new();
    put_ask_more_write(&mut out, false, Type::Update, &rows, &[], None, Some(value), Guard::None, ttl, None);
    out
}

fn remove(row: &str) -> Vec<u8> {
    let rows = [Step::Text("p"), Step::Text(row)];
    let mut out = Vec::new();
    put_ask_more_write(&mut out, false, Type::Remove, &rows, &[], None, None, Guard::None, 0, None);
    out
}

/// A touch of `["p", row]`, with `ttl` when not 0.
fn touch(row: &str, ttl: u64) -> Vec<u8> {
    let rows = [Step::Text("p"), Step::Text(row)];
    let mut out = Vec::new();
    put_ask_touch(&mut out, &rows, Guard::None, ttl);
    out
}

/// A whole-row set of `value` on `["p", row]` tied to the writer's session.
fn tied(row: &str, value: &[u8]) -> Vec<u8> {
    let rows = [Step::Text("p"), Step::Text(row)];
    let mut out = Vec::new();
    put_ask_tied_write(&mut out, false, Type::Update, &rows, &[], None, Some(value), Guard::None, 0, None);
    out
}

/// One leader.
struct Side {
    g: Group,
    c: Chunks,
    fx: Effects,
    w: Writer,
    index: u64,
    row: u64,
    /// The time each seal is stamped with.
    clock: u64,
    value: Vec<u8>,
    /// The asks the last batch's commit answered `done`.
    answered: u64,
    /// Each batch's bytes, kept for a follower when the bytes reading asks.
    kept: Option<Vec<Vec<u8>>>,
}

impl Side {
    /// A leader holding `others` rows with an end far off and the rows the
    /// write forms write, every batch applied.
    fn new(others: u64) -> Side {
        Side::keeping(others, false)
    }

    fn keeping(others: u64, keep: bool) -> Side {
        let mut s = Side {
            g: common::group(&OPTS),
            c: Chunks::new(),
            fx: Effects::new(),
            w: Writer::new(),
            index: 0,
            row: 0,
            clock: CLOCK,
            value: row_value(),
            answered: 0,
            kept: keep.then(Vec::new),
        };
        s.g.step(&mut s.c, Input::Gained { term: 1, tail: &[] }, &mut s.fx);
        // The term's first seal: W.
        assert!(!s.seal_apply());
        let value = s.value.clone();
        for chunk in (0..others).collect::<Vec<_>>().chunks(64) {
            let bytes: Vec<Vec<u8>> = chunk.iter().map(|r| set(&format!("e{r}"), &value, FAR)).collect();
            s.step(&bytes);
        }
        s.put_back();
        s
    }

    /// The rows the write forms write, set plain, off the clock.
    fn put_back(&mut self) {
        let value = self.value.clone();
        for chunk in (0..ROWS).collect::<Vec<_>>().chunks(64) {
            let bytes: Vec<Vec<u8>> = chunk.iter().map(|r| set(&format!("w{r}"), &value, 0)).collect();
            self.step(&bytes);
        }
    }

    /// The bytes of `k` asks of `form`, made before the clock.
    fn make(&mut self, form: Form, k: u64) -> Vec<Vec<u8>> {
        (0..k)
            .map(|_| {
                let name = format!("w{}", self.row % ROWS);
                self.row += 1;
                match form {
                    Form::Plain => set(&name, &self.value, 0),
                    Form::Ttl => set(&name, &self.value, TTL),
                    Form::Touch => touch(&name, TTL),
                    Form::Touch0 => touch(&name, 0),
                    Form::Remove => remove(&name),
                }
            })
            .collect()
    }

    /// One leader step on the asks `bytes`: read, judged, sealed,
    /// appended, committed, applied and taken; every ask taken.
    fn step(&mut self, bytes: &[Vec<u8>]) {
        let mut keys = Keys::new();
        let asks = self.w.asks(bytes, &mut keys);
        self.g.step(&mut self.c, Input::Asks(&asks), &mut self.fx);
        assert!(self.fx.full.is_none(), "a step's asks fit one batch");
        let data = self.seal();
        self.place(&data);
        let taken = self.answered;
        assert_eq!(taken, u64::try_from(bytes.len()).unwrap(), "every ask taken");
        self.w.answered(taken);
    }

    /// A seal at the clock: its batch, empty when it held no record.
    fn seal(&mut self) -> Vec<u8> {
        seal(&mut self.g, &mut self.c, self.clock, &mut self.fx)
    }

    /// The batch `data` appended, committed, applied and taken; its bytes
    /// kept when the bytes reading keeps them.
    fn place(&mut self, data: &[u8]) {
        self.index += 1;
        self.g.step(&mut self.c, Input::Appended { index: self.index, term: 1 }, &mut self.fx);
        self.answered = settle(&mut self.g, &mut self.c, self.index, data, &mut self.fx);
        if let Some(kept) = &mut self.kept {
            kept.push(data.to_vec());
        }
    }

    /// A seal with no asks, committed and applied: whether it held records.
    fn seal_apply(&mut self) -> bool {
        let data = self.seal();
        if data.is_empty() {
            return false;
        }
        self.place(&data);
        true
    }

    /// The live ends the leader's heap counts.
    fn live(&self) -> u64 {
        self.g.expiry().3
    }

    /// The pairs the leader's heap holds, live or not.
    fn pairs(&self) -> u64 {
        self.g.expiry().1
    }

    /// The leader's heap made again, off the clock: spare rows set with a
    /// ttl, a new end at each step, until the heap's pairs pass its bound
    /// and fall, then set plain. Its pairs are then about its live ends,
    /// so a round of asks, each a pair at most, holds no rebuild.
    fn fresh_heap(&mut self) {
        let value = self.value.clone();
        for ttl in FAR.. {
            let pairs = self.pairs();
            let bytes: Vec<Vec<u8>> = (0..K).map(|r| set(&format!("s{r}"), &value, ttl)).collect();
            self.step(&bytes);
            if self.pairs() < pairs {
                break;
            }
        }
        let bytes: Vec<Vec<u8>> = (0..K).map(|r| set(&format!("s{r}"), &value, 0)).collect();
        self.step(&bytes);
    }

    /// `n` rows that end at one time, made off the clock with the ttl 1:
    /// the time past their end.
    fn make_ending(&mut self, n: u64) -> u64 {
        let value = self.value.clone();
        let w = self.g.expiry().0.expect("W, from the term's first seal");
        for chunk in (0..n).collect::<Vec<_>>().chunks(64) {
            let bytes: Vec<Vec<u8>> = chunk.iter().map(|r| set(&format!("x{r}"), &value, 1)).collect();
            self.step(&bytes);
        }
        w + 2
    }

    /// Seals at `past` and applies until every row past its end is gone.
    fn expire(&mut self, past: u64) {
        self.clock = past;
        while self.seal_apply() {}
    }

    /// One round of `ROUND` asks of `form`, its rows made ready by
    /// [`ready`]: ns an ask.
    fn round(&mut self, form: Form) -> f64 {
        let mut total = 0u128;
        for _ in 0..ROUND / K {
            let bytes = self.make(form, K);
            let t = Instant::now();
            self.step(&bytes);
            total += t.elapsed().as_nanos();
        }
        total as f64 / ROUND as f64
    }

    /// One round of the expiry of `n` rows: ns a row.
    fn expiry_round(&mut self, n: u64) -> f64 {
        let past = self.make_ending(n);
        let live = self.live();
        let t = Instant::now();
        self.expire(past);
        let ns = t.elapsed().as_nanos();
        assert_eq!(self.live(), live - n, "every row past its end is gone");
        ns as f64 / n as f64
    }
}

/// What callgrind counts: `k` asks of a write form in steps of 64, every
/// ask made before; or, for an expiry, the seals and applies until its
/// rows are gone.
#[inline(never)]
fn measured(side: &mut Side, steps: &[Vec<Vec<u8>>], past: Option<u64>) {
    for bytes in steps {
        side.step(bytes);
    }
    if let Some(past) = past {
        side.expire(past);
    }
}

/// Before a write form's counted or timed asks: its rows as the rounds
/// leave them for it. A plain set, a ttl set and a remove meet rows with no
/// end; a touch meets rows a ttl set gave one, and then W moves on by an
/// empty seal, so that each touch moves its row's end.
fn ready(side: &mut Side, form: Form) {
    match form {
        Form::Plain | Form::Ttl | Form::Remove => side.put_back(),
        Form::Touch | Form::Touch0 => {
            side.round(Form::Ttl);
            side.clock += 1;
            assert!(!side.seal_apply(), "an empty seal moves W");
        }
    }
}

#[allow(clippy::print_stdout)]
fn count(spec: &str) {
    let mut parts = spec.split(',');
    let form = parts.next().expect("a form");
    let others: u64 = parts.next().and_then(|s| s.parse().ok()).expect("the other ends: 1000 or 100000");
    let k: u64 = parts.next().and_then(|s| s.parse().ok()).expect("k");
    let mut side = Side::new(others);
    let line = if form == "expiry" {
        side.expiry_round(1);
        let past = if k == 0 {
            // None to go: one seal past W, which makes no record.
            side.g.expiry().0.expect("W") + 1
        } else {
            side.make_ending(k)
        };
        measured(&mut side, &[], Some(past));
        format!("count expiry with {others} other ends: {k} rows in measured")
    } else {
        let form =
            FORMS.into_iter().find(|f| f.name() == form).expect("a form: plain, ttl, touch, touch0, remove or expiry");
        // A touch with no ttl on a row with no end is refused: its first
        // round meets rows a ttl set gave one, as every later one does.
        if form == Form::Touch0 {
            ready(&mut side, form);
        }
        side.round(form);
        ready(&mut side, form);
        side.fresh_heap();
        let steps: Vec<Vec<Vec<u8>>> = (0..k / K).map(|_| side.make(form, K)).collect();
        let pairs = side.pairs();
        measured(&mut side, &steps, None);
        // Each ask with an end to move moves it: a pair each, none dropped.
        let moves = if matches!(form, Form::Plain | Form::Remove) { 0 } else { k };
        assert_eq!(side.pairs(), pairs + moves, "the counted asks hold no rebuild of the heap");
        format!("count {} with {others} other ends: {k} asks in measured", form.name())
    };
    println!("{line}");
}

/// The process's resident memory, in bytes.
fn resident() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("Linux's /proc");
    let line = status.lines().find(|l| l.starts_with("VmRSS:")).expect("VmRSS");
    let kb: u64 = line.split_whitespace().nth(1).and_then(|s| s.parse().ok()).expect("a number of kB");
    kb * 1024
}

/// The rows the bytes reading makes.
const MANY: u64 = 100_000;

/// A leader of `MANY` rows of 8 small fields, with an end each, tied
/// each to the writer's session, or neither.
fn many(ttl: u64, tie: bool, keep: bool) -> Side {
    let mut s = Side::keeping(0, keep);
    let value = row_value();
    for chunk in (0..MANY).collect::<Vec<_>>().chunks(64) {
        let bytes: Vec<Vec<u8>> = chunk
            .iter()
            .map(|r| if tie { tied(&format!("m{r}"), &value) } else { set(&format!("m{r}"), &value, ttl) })
            .collect();
        s.step(&bytes);
    }
    assert_eq!(s.live(), if ttl == 0 { 0 } else { MANY });
    assert_eq!(s.g.tied()[2], if tie { MANY } else { 0 }, "the ties' index: a row each");
    s
}

#[allow(clippy::print_stdout)]
fn bytes_of(spec: &str) {
    let (copy, form) = spec.split_once('-').expect("leader or follower, then -ttl, -tied or -plain");
    let (ttl, tie) = match form {
        "ttl" => (FAR, false),
        "tied" => (0, true),
        "plain" => (0, false),
        _ => panic!("ttl, tied or plain"),
    };
    let grew = match copy {
        "leader" => {
            let before = resident();
            let s = many(ttl, tie, false);
            let grew = resident() - before;
            drop(s);
            grew
        }
        "follower" => {
            // The leader's batches, kept; the leader kept too, so the
            // follower's blocks are new ones, not the leader's given back.
            let mut s = many(ttl, tie, true);
            let kept = s.kept.take().unwrap();
            let before = resident();
            let mut g = common::group(&OPTS);
            let mut c = Chunks::new();
            let mut fx = Effects::new();
            for (index, data) in (1u64..).zip(&kept) {
                g.step(&mut c, Input::Apply(Entry { index, term: 1, data }), &mut fx);
                g.step(&mut c, Input::Take, &mut fx);
            }
            let grew = resident() - before;
            assert_eq!(g.expiry().2, if ttl == 0 { 0 } else { MANY }, "a follower's side table: a row an entry");
            assert_eq!(g.tied()[0], if tie { MANY } else { 0 }, "a follower's ties: a row an entry");
            drop(s);
            grew
        }
        _ => panic!("leader or follower"),
    };
    println!("bytes {spec}: {grew} grown over {MANY} rows");
}

const FORMS: [Form; 5] = [Form::Plain, Form::Ttl, Form::Touch, Form::Touch0, Form::Remove];

#[test]
#[ignore = "a timed reading: run alone, under the timing lock"]
#[allow(clippy::print_stdout)]
fn a_ttl_costs() {
    if let Ok(spec) = std::env::var("TTL_COUNT") {
        count(&spec);
        return;
    }
    if let Ok(spec) = std::env::var("TTL_BYTES") {
        bytes_of(&spec);
        return;
    }
    let mut lines = Vec::new();
    for others in [1_000, 100_000] {
        let mut side = Side::new(others);
        for f in FORMS {
            ready(&mut side, f);
            side.round(f);
        }
        let mut times = [Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        for _ in 0..ROUNDS {
            for (f, t) in FORMS.iter().zip(&mut times) {
                ready(&mut side, *f);
                t.push(side.round(*f));
            }
        }
        for (f, t) in FORMS.iter().zip(times) {
            lines.push(format!("{} with {others} other ends: {:.0} ns an ask", f.name(), median_float(t)));
        }
        for n in [1, 1_000, 100_000] {
            side.expiry_round(n);
            let rounds = if n == 100_000 { BIG_ROUNDS } else { ROUNDS };
            let t: Vec<f64> = (0..rounds).map(|_| side.expiry_round(n)).collect();
            lines.push(format!("expiry of {n} with {others} other ends: {:.0} ns a row", median_float(t)));
        }
    }
    for l in &lines {
        println!("{l}");
    }
}
