//! A hand-in's change that logs rows its bytes do not hold: a touch, whose
//! record holds its row's value, and a room write, with a remove for each
//! row not given (spec/METHODS.md picks 21 to 23), through the door:
//!
//! - G1: seeded hand-ins of sets, removes, merges, touches and room writes
//!   answer, log and leave the rows and their ends as the same writes do
//!   when a client sends them one at a time;
//! - G2: one that does not fit what is left of the open batch stops the
//!   hand-in at its place, with nothing of it done, and the rest handed in
//!   after the seal logs each change once; one byte more of room takes it;
//! - G3: a touch logs what the change before it set, and one on a row not
//!   there is `absent-row`, the changes after it judged.

use kernel::Input;
use wire::batch::{read, EMPTY};
use wire::code::ABSENT_ROW;
use wire::hand::Outcome;
use wire::record::{Body, Ending, HEAD_MOST};
use wire::slot::slot_of;
use wire::value::Value;
use wire::Keys;

mod common;
use common::ask::{ask, enc, key, obj, op, remove, room, set, touch, Ask, What, O, P};
use common::bench::{hand_in, head, Bench, Said};
use common::draw::Seeded;

/// A sealed batch's cap (`links.4`), and a record's most past its body
/// (`batch.rs`).
const CAP: u64 = 1 << 20;
const RECORD_MOST: u64 = HEAD_MOST + 3;
/// What a touch's end and length add at most (`reckon.rs`, `TTL_MORE`).
const TTL_MORE: u64 = 19;

/// What an answer says of its write: its code and its version.
type Told = (u8, Option<u64>);

/// One record as a test compares it: its sequence, key, path, value and
/// end, or an outcome's name for its path.
type Rec = (u64, Vec<u8>, Vec<u8>, Option<Vec<u8>>, Option<Ending>);

fn told(s: &Said) -> Told {
    (s.code, s.version)
}

fn records(data: &[u8]) -> Vec<Rec> {
    let mut keys = Keys::new();
    let batch = read(data, &mut keys).expect("a sealed batch reads strictly");
    let rec = |r: wire::record::Record<'_>| match r.body {
        Body::Change { change: c, .. } => {
            (r.seq, c.rows().bytes().to_vec(), c.path().bytes().to_vec(), c.value().map(<[u8]>::to_vec), r.ending())
        }
        Body::Outcome { row, outcome, .. } => {
            (r.seq, row.bytes().to_vec(), format!("{outcome:?}").into_bytes(), None, None)
        }
        other => panic!("a record no test here makes: {other:?}"),
    };
    batch.records().map(rec).collect()
}

/// A copy that leads and a call that runs on it, in a slot no row here is
/// in, so the rows' sequences are a client's.
struct Run {
    t: Bench,
    call: (u32, u64),
    /// The run's last number.
    last: u64,
}

impl Run {
    fn new() -> Run {
        let mut t = Bench::lead(1);
        t.seal();
        let away = (0..).map(|n| format!("away{n}")).find(|p| slot_of(p.as_bytes(), 1) != slot_of(P.as_bytes(), 1));
        let call = (3, 1);
        t.judge(&Ask { token: Some(call), ..ask("y", &[], What::Call).part(&*away.unwrap()).numbered(1) });
        t.through();
        assert_eq!(t.take(), [call], "the call goes up");
        Run { t, call, last: 0 }
    }

    /// One hand-in of these writes, each with the run's next number. Gives
    /// the answers it brought, each with its number, those that wait
    /// first; and where it stopped.
    fn hand(&mut self, writes: &[Ask], ends: bool) -> (Vec<(u64, Told)>, Option<u32>) {
        let changes: Vec<Ask> = writes.iter().zip(self.last + 1..).map(|(w, n)| w.clone().numbered(n)).collect();
        let nothing = enc(&Value::Undefined);
        let outcome = if ends { Outcome::Ended(&nothing) } else { Outcome::Goes };
        let first = self.last + 1;
        self.t.step(Input::HandIn(&hand_in(&head(self.call), outcome, false, &changes)));
        let stopped = self.t.fx.full;
        self.last += stopped.map_or(writes.len() as u64, u64::from);
        let mut out = Vec::new();
        self.t.g.waiting_hands(&mut |a, n| {
            if n >= first {
                out.push((n, told(&Said::read(&a, None))));
            }
        });
        let now = self.t.now();
        out.extend(self.t.fx.hands.iter().map(|h| (h.number, told(&now[usize::try_from(h.answer).unwrap()]))));
        out.sort_unstable();
        (out, stopped)
    }
}

const ROWS: [&str; 5] = ["a", "b", "c", "d", "e"];

/// One write drawn for G1.
fn draw(r: &mut Seeded, n: i32) -> Ask {
    let row = ROWS[usize::try_from(r.below(5)).unwrap()];
    let ttl = [0, 0, 50, 5_000][usize::try_from(r.below(4)).unwrap()];
    let one = |k: &str| obj(&[(k, Value::Int(n))]);
    match r.below(10) {
        0 | 1 => set(row, &[], one("n")).ttl(ttl),
        2 => set(row, &["f"], Value::Int(n)),
        3 => remove(row, &[]),
        4 | 5 => op(row, &[], O::Merge, obj(&[("x", Value::Int(n)), ("y", Value::Int(-n))])),
        6 | 7 => touch(row, ttl),
        8 => {
            let given: Vec<(&str, Value)> = ROWS.iter().filter(|_| r.below(2) == 0).map(|k| (*k, one("r"))).collect();
            room(Some(obj(&given)))
        }
        _ => room(None),
    }
}

/// G1: a handler's writes are a client's, whatever their kinds and order.
#[test]
fn g1_a_hand_ins_writes_do_what_a_clients_do() {
    let (mut touched, mut rooms) = (0, 0);
    for seed in 1..=400u64 {
        let mut r = Seeded(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let mut client = Bench::lead(1);
        client.seal();
        let mut run = Run::new();
        for n in 1..=12 {
            let ctx = format!("seed {seed} hand-in {n}");
            let writes: Vec<Ask> = (0..=r.below(4)).map(|_| draw(&mut r, n)).collect();
            let mut want = Vec::new();
            for w in &writes {
                let first = want.is_empty();
                let number = client.ask(w.clone());
                assert!(first || client.fx.full.is_none(), "{ctx}: nothing here fills a batch");
                want.push(told(&client.answer(number)));
            }
            let (got, stopped) = run.hand(&writes, false);
            assert_eq!(stopped, None, "{ctx}");
            assert_eq!(got.iter().map(|g| g.1).collect::<Vec<_>>(), want, "{ctx}: {writes:?}");
            touched +=
                want.iter().zip(&writes).filter(|(t, w)| t.0 == 0 && matches!(w.what, What::Op(O::Touch, _))).count();
            rooms += writes.iter().filter(|w| matches!(w.what, What::Room(_))).count();
            if r.below(3) == 0 {
                continue;
            }
            let clock = 10 + u64::try_from(n).unwrap() * 20;
            let (a, b) = (client.at(clock).seal(), run.t.at(clock).seal());
            assert_eq!(a.is_empty(), b.is_empty(), "{ctx}");
            if a.is_empty() {
                continue;
            }
            assert_eq!(records(&b), records(&a), "{ctx}: the records");
            for t in [&mut client, &mut run.t] {
                let index = t.place();
                t.commit(index);
                t.apply(index);
            }
            assert_eq!(run.t.rows().iter().filter(|x| x.0.starts_with(&key(P, "")[..3])).count(), client.rows().len());
            for row in ROWS {
                assert_eq!(run.t.value(row), client.value(row), "{ctx}: {row}");
                let ends = |t: &Bench| t.g.endings(&t.c, &key(P, row));
                assert_eq!(ends(&run.t), ends(&client), "{ctx}: the ends of {row}");
            }
        }
    }
    assert!(touched > 500 && rooms > 1_000, "{touched} touches taken, {rooms} room writes");
}

/// What is left of the open batch, once it holds a record.
fn left(t: &Bench) -> u64 {
    CAP - u64::from(EMPTY) - t.g.open().0.len() as u64
}

/// A run whose group holds the rows `ready` makes, and whose open batch
/// holds one set, of the bytes that leave `want` of it.
fn filled(ready: &[Ask], want: u64) -> Run {
    let mut bytes = 500_000;
    loop {
        let mut run = Run::new();
        for w in ready {
            run.t.ask(w.clone());
            run.t.through();
        }
        run.t.ask(set("fill", &[], Value::Bytes(vec![0; usize::try_from(bytes).unwrap()])));
        let now = left(&run.t);
        if now == want {
            return run;
        }
        bytes = (bytes + now).checked_sub(want).expect("a batch with room for the test's write");
    }
}

/// G2: `write`, which needs `most` bytes and logs `logs` records. With
/// `most` left it is taken; with a byte less the hand-in stops at it,
/// nothing of it done, and after the seal the rest of the hand-in is
/// taken, each change once, then the call's end.
fn holds_the_cap(ready: &[Ask], write: &Ask, most: u64, logs: u32) {
    let writes = [write.clone(), set("after", &[], Value::Int(1))];
    for (spare, taken) in [(1, 1), (0, 1), (-1, 0)] {
        let room = most.checked_add_signed(spare).unwrap();
        let mut run = filled(ready, room);
        let before = run.t.count();
        let (got, stopped) = run.hand(&writes, true);
        let ctx = format!("{room} bytes left for {most}");
        assert_eq!((stopped, got.len()), (Some(taken), usize::try_from(taken).unwrap()), "{ctx}: where it stops");
        assert_eq!(run.t.count() - before, if taken == 1 { logs } else { 0 }, "{ctx}: what is logged");
        assert!(run.t.fx.ends.is_empty(), "{ctx}: the call has not ended");
        let data = run.t.seal();
        assert!(data.len() as u64 <= CAP, "{ctx}: a batch of {} bytes", data.len());
        let index = run.t.place();
        run.t.commit(index);
        run.t.apply(index);
        let rest = &writes[usize::try_from(taken).unwrap()..];
        let (got, stopped) = run.hand(rest, true);
        assert_eq!((stopped, got.len()), (None, rest.len()), "{ctx}: the rest is taken");
        let index = run.t.append();
        let data = &run.t.log.last().unwrap().2;
        assert_eq!(
            records(data).len(),
            if taken == 1 { 1 } else { usize::try_from(logs).unwrap() + 1 },
            "{ctx}: each change once"
        );
        let sent: Vec<_> = run.t.commit(index).iter().map(|s| (s.link, s.ask, s.code)).collect();
        assert_eq!(sent, vec![(3, 1, 0); rest.len() + 1], "{ctx}: the writes left, then the end");
    }
}

/// G2, a touch: its record's most is its row's, with an end and a length.
#[test]
fn g2_a_touch_that_does_not_fit_stops_the_hand_in_at_its_place() {
    let row = Value::Bytes(vec![7; 300_000]);
    let most = RECORD_MOST + (key(P, "big").len() + 1 + enc(&row).len()) as u64 + TTL_MORE;
    holds_the_cap(&[set("big", &[], row)], &touch("big", 1_000), most, 1);
}

/// G2, a room write: each remove's most is a record's, its key's and its
/// path's count, reckoned beside those before it.
#[test]
fn g2_a_room_write_that_does_not_fit_stops_the_hand_in_at_its_place() {
    let names: Vec<String> = (0..40).map(|n| format!("row{n:02}")).collect();
    let ready: Vec<Ask> = names.iter().map(|n| set(n, &[], Value::Int(1))).collect();
    // What the removes log, `fill`'s among them, from a run with room. The
    // last is reckoned at its most, so the least that takes them all is
    // that and what its record falls short of its most.
    let mut wide = filled(&ready, 400_000);
    let (_, stopped) = wide.hand(&[room(None)], false);
    assert_eq!((stopped, wide.t.count()), (None, 42));
    let logged = 400_000 - left(&wide.t);
    let takes = |room_left: &u64| filled(&ready, *room_left).hand(&[room(None)], false).1.is_none();
    let most = (logged..logged + RECORD_MOST).find(takes).expect("the last remove falls short of its most");
    holds_the_cap(&ready, &room(None), most, 41);
}

/// G3: a touch in the hand-in of its row's set logs what that set, its
/// end the touch's. One on a row not there is refused alone.
#[test]
fn g3_a_touch_logs_what_the_change_before_it_set() {
    let mut run = Run::new();
    let new = obj(&[("n", Value::Int(2))]);
    run.t.ask(set("a", &[], obj(&[("n", Value::Int(1))])));
    run.t.through();
    let writes = [touch("no", 100), set("a", &[], new.clone()), touch("a", 100), set("b", &[], Value::Int(3))];
    let (got, stopped) = run.hand(&writes, true);
    assert_eq!(stopped, None);
    assert_eq!(got.iter().map(|g| (g.0, g.1 .0)).collect::<Vec<_>>(), [(1, ABSENT_ROW), (2, 0), (3, 0), (4, 0)]);
    let index = run.t.append();
    let logged = records(&run.t.log.last().unwrap().2);
    let whole: Vec<_> = logged.iter().map(|r| (r.1.clone(), r.3.clone(), r.4.map(|e| e.length))).collect();
    let (a, b) = (key(P, "a"), key(P, "b"));
    assert_eq!(
        whole,
        [(a.clone(), Some(enc(&new)), None), (a, Some(enc(&new)), Some(100)), (b, Some(enc(&Value::Int(3))), None)]
    );
    run.t.commit(index);
    run.t.apply(index);
    assert_eq!(run.t.value("a"), Some(enc(&new)));
}
