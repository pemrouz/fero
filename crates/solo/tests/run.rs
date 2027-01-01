//! One server alone over a client's link: what [`Solo`] gives a test world
//! (spec/WORLD.md 5 and 7). The world's own table, over the same thing as
//! WebAssembly, is server/test/test-world.test.ts.

extern crate alloc;

use alloc::collections::BTreeMap;
use kernel::{Row, RowBody};
use solo::Solo;
use wire::answer::{answer, DONE};
use wire::ask::{begin_ask, put_ask_more_write, AskHead, AskKind, Check, Guard, NO_PATH};
use wire::batch::read;
use wire::change::{Step, Type};
use wire::frame::{self, end_message, ANSWER, VERSION};
use wire::link::{put_hello, Hello};
use wire::record::{Reason, Record};
use wire::tape::{kind, put_body, Event};
use wire::value::{put_value, Value};
use wire::Keys;

const PROJECT: &str = "shop";
const NAME: &str = "stock";
const START: u64 = 1_900_000_000_000;
const LINK: u32 = 1;

/// A server with one resource open and one client's link up, and what the
/// client was told.
struct Bench {
    solo: Solo,
    asks: u64,
    /// Each row's writes so far.
    sent: BTreeMap<u64, u64>,
    /// Each answer: the world's time, the ask, its code and its version.
    said: Vec<(u64, u64, u8, Option<u64>)>,
    /// Every frame that came, with its time.
    came: Vec<(u64, Vec<u8>)>,
}

impl Bench {
    fn new(seed: u8) -> Bench {
        let solo = Solo::new(PROJECT, [seed; 16], START);
        let mut b = Bench { solo, asks: 0, sent: BTreeMap::new(), said: Vec::new(), came: Vec::new() };
        b.start();
        b
    }

    /// A life's start: the open, and the client's link.
    fn start(&mut self) {
        let mut open = Vec::new();
        put_body(&mut open, &Event::Open { name: NAME, options: &[8, 0] });
        assert_eq!(self.solo.line(kind::OPEN, &open).0, 1, "the first resource's number");
        self.solo.dial(LINK);
        let mut hello = Vec::new();
        put_hello(&mut hello, &Hello::client(PROJECT, VERSION, [9; 16])).unwrap();
        self.send(&hello);
    }

    /// Sends one message in a frame of its own.
    fn send(&mut self, message: &[u8]) {
        let mut f = Vec::new();
        frame::begin(&mut f);
        f.extend_from_slice(message);
        frame::seal(&mut f, VERSION, &[]).unwrap();
        self.solo.frame(LINK, &f);
        self.take();
    }

    /// Takes what the link is owed, and the main thread's turn.
    fn take(&mut self) {
        self.solo.woke();
        let mut keys = Keys::new();
        while let Some((link, f)) = self.solo.hand() {
            assert_eq!(link, LINK);
            assert!(!f.is_empty(), "nothing closes the link");
            for m in frame::read(&f, frame::CAP).unwrap().messages().filter(|m| m.verb == ANSWER) {
                let a = answer(m.flags, m.body, &mut keys).unwrap();
                self.said.push((self.solo.now(), a.ask, a.code, a.version.map(|v| v.seq())));
            }
            self.came.push((self.solo.now(), f));
        }
    }

    /// Sets a row, which ends `ttl` milliseconds on, 0 for never. Each row
    /// is a stream of its own, since a stream's asks follow each other in a
    /// group.
    fn set(&mut self, row: u64, n: i32, ttl: u64) {
        self.asks += 1;
        let number = self.sent.entry(row).and_modify(|n| *n += 1).or_insert(1);
        let head = AskHead {
            ask: self.asks,
            kind: AskKind::Write,
            resource: [0; 16],
            check: Some(Check { name: NAME, version: VERSION, incarnation: 0 }),
            stream: 5 + row,
            number: *number,
            floor: 0,
            copy: 0,
            call_id: self.asks,
            time_left: 1_000,
            before: *number - 1,
            stage: 0,
            path: NO_PATH,
            count: 1,
        };
        let (mut m, mut v) = (Vec::new(), Vec::new());
        let at = begin_ask(&mut m, &head);
        put_value(&mut v, &Value::Int(n));
        let name = format!("r{row}");
        put_ask_more_write(
            &mut m,
            false,
            Type::Update,
            &[Step::Text(&name)],
            &[],
            None,
            Some(&v),
            Guard::None,
            ttl,
            None,
        );
        end_message(&mut m, at, 0).unwrap();
        self.send(&m);
    }

    /// Moves the world's time to `at`, `by` one way or the other.
    fn to(&mut self, at: u64, by: By) {
        while self.solo.now() < at {
            match by {
                By::Jumps => _ = self.solo.run(at),
                By::Ticks => self.solo.tick(self.solo.now() + 1),
            }
            self.take();
        }
    }

    /// How many rows went by their end: the journal's expiry records.
    fn ends(&self) -> usize {
        let batch = |r: &Row| match &r.body {
            RowBody::Entry { batch, .. } if !batch.is_empty() => Some(batch.clone()),
            _ => None,
        };
        let ended = |r: &Record<'_>| r.reason() == Some(Reason::Ttl);
        let ends = |b: Vec<u8>| read(&b, &mut Keys::new()).unwrap().records().filter(ended).count();
        self.solo.journal().rows().iter().filter_map(batch).map(ends).sum()
    }

    fn journal(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.solo.journal().put(&mut out);
        out
    }
}

/// How a bench's time moves: in jumps to what is due, or a tick a
/// millisecond.
#[derive(Clone, Copy)]
enum By {
    Jumps,
    Ticks,
}

/// Seeded numbers: a linear congruential step.
struct Draw(u64);

impl Draw {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

/// A write is answered with no time passed, and a row with an end goes at
/// it, not a millisecond before: one just set, one touched again after an
/// end, and one whose end is the next millisecond.
#[test]
fn a_write_takes_no_time_and_a_row_goes_at_its_end() {
    let mut b = Bench::new(1);
    let mut at = START;
    for (n, ttl) in [1_000, 1_000, 1].into_iter().enumerate() {
        b.set(1, 7, ttl);
        assert_eq!(b.said[n].0, at, "answered at once");
        assert_eq!(b.said[n].2, DONE);
        b.to(at + ttl - 1, By::Jumps);
        assert_eq!(b.ends(), n, "there to its last millisecond");
        b.to(at + ttl, By::Jumps);
        assert_eq!(b.ends(), n + 1, "and gone at its end");
        at += ttl;
    }
}

/// A server that ends and starts again has its rows, and no time passes: a
/// row's next version goes on from its last, and a row whose end passed with
/// no server is gone at once.
#[test]
fn a_server_started_again_has_its_rows() {
    let mut b = Bench::new(1);
    b.set(1, 7, 0);
    b.set(2, 7, 500);
    b.solo.again([2; 16], START + 2_000);
    b.start();
    b.to(START + 2_001, By::Jumps);
    assert_eq!(b.ends(), 1, "the row whose end passed");
    b.set(1, 8, 0);
    let versions: Vec<_> = b.said.iter().filter(|s| s.1 != 2).map(|s| (s.2, s.3)).collect();
    assert_eq!(versions, [(DONE, Some(1)), (DONE, Some(2))]);
}

/// T10: time in jumps is time in ticks of a millisecond. Over 100 seeds of
/// writes with ends and waits between them, both give the same journal's
/// bytes, and the client the same answers at the same times.
#[test]
fn a_jump_is_a_tick_a_millisecond() {
    let mut ends = 0;
    for seed in 0..100 {
        let [jumps, ticks] = [By::Jumps, By::Ticks].map(|by| {
            let mut d = Draw(seed);
            let mut b = Bench::new(1);
            for n in 0..30 {
                let ttl = if d.below(2) == 0 { 0 } else { 1 + d.below(400) };
                b.set(d.below(6), n, ttl);
                let wait = [0, 0, 1, 5, 40, 700][usize::try_from(d.below(6)).unwrap()];
                b.to(b.solo.now() + wait, by);
            }
            b.to(b.solo.now() + 1_000, by);
            b
        });
        assert_eq!(jumps.said, ticks.said, "seed {seed}: the answers");
        assert_eq!(jumps.journal(), ticks.journal(), "seed {seed}: the journal");
        ends += jumps.ends();
        assert!(jumps.said.len() == 30 && jumps.said.iter().all(|s| s.2 == DONE), "seed {seed}: every write is done");
    }
    assert!(ends > 500, "{ends} rows went by their end");
}
