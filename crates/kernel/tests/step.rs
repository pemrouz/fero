//! A method that acts alone, through the door (`method-steps.2` to `.5`;
//! spec/STEPS.md): each question as SHAPES 10.2 draws it, and what is said
//! to it, byte for byte. The seeded runs against the plain model are the
//! simulator's (`crates/sim/tests/steps_alone.rs`); here are:
//!
//! - S1: seeded steps of sets, removes, merges, pushes, times, touches and
//!   room writes log
//!   the records, and leave the rows and their ends, that the same writes
//!   sent one at a time by a client do, and a look with the same writes
//!   before leaves nothing;
//! - S2: what a look is told: a row gone, a row and its version, a row the
//!   step wrote, a room's rows, an op's result;
//! - S3: a write by another between two questions is a clash until a new
//!   try, whether it is in the open batch or was dropped with it; one that
//!   was put back is none;
//! - S4: a question behind an end that did not stand is skipped, and one
//!   behind an end that stood reads its writes;
//! - S5: an end is answered with its value at the commit of what it was
//!   judged on, also when it wrote nothing;
//! - S6: a refused write is told by its place and undoes every write of the
//!   question, a merge's fields and a room's rows among them;
//! - S7: a question that does not fit the open batch is asked again after
//!   the seal, and one that fits no batch is refused;
//! - S8: a question of a call that has ended, was never taken, or runs on a
//!   copy that lost its term is late;
//! - S9: a read past the call's partition panics;
//! - S10: with the disk filling up, a question's first write that is not a
//!   remove is refused, and one of removes alone stands; a group that keeps
//!   no rows takes a step's sets and is read as holding none.

use kernel::full::Level;
use wire::batch::read;
use wire::change::Step;
use wire::code::{ABSENT_ROW, CONFLICT, CROSS_PARTITION, DISK_FULL, TOO_LARGE, UNKNOWN};
use wire::num::put_varint;
use wire::record::{Body, Ending};
use wire::step::{flag, put_look, put_question, said};
use wire::value::{put_value, Value};
use wire::version::put_position;
use wire::Keys;

mod common;
use common::ask::{add, ask, enc, key, obj, op, remove, room, set, touch, v, Ask, What, O, P};
use common::bench::{question, refusal, Bench, Look, Said, FIRST};
use common::draw::Seeded;
use common::panic_text;

const BEHIND: u8 = flag::BEHIND;

/// A call's name: its link and its ask's number.
type Call = (u32, u64);

/// The ask of the call named `call`, on `P`, in a stream of its own.
fn taken(call: Call) -> Ask {
    Ask { token: Some(call), ..ask("y", &[], What::Call).stream(100 + call.1).numbered(1) }
}

/// A copy that leads, `calls` running on it on partition `P`, their take
/// records applied: sequence 1 and on.
fn lead(calls: &[Call]) -> Bench {
    let mut t = Bench::lead(1);
    t.seal();
    for &call in calls {
        t.judge(&taken(call));
        t.through();
    }
    assert_eq!(t.take(), calls, "the calls go up");
    t
}

/// What is said to a question that stands: its writes' results, then what
/// its looks give.
fn stands(parts: &[&[u8]]) -> Vec<u8> {
    [&[said::STANDS][..], &parts.concat()].concat()
}

/// A write with no op says this.
const NONE: &[u8] = &[0x02];

fn row(seq: u64, value: &Value) -> Vec<u8> {
    let mut out = vec![said::ROW];
    put_position(&mut out, v(seq));
    put_value(&mut out, value);
    out
}

fn wrote(value: &Value) -> Vec<u8> {
    [vec![said::WROTE], enc(value)].concat()
}

const A: Call = (3, 1);
const B: Call = (3, 2);

/// One record as S1 compares it: its sequence, key, path, value and end.
type Rec = (u64, Vec<u8>, Vec<u8>, Option<Vec<u8>>, Option<Ending>);

fn records(data: &[u8]) -> Vec<Rec> {
    let mut keys = Keys::new();
    let batch = read(data, &mut keys).expect("a sealed batch reads strictly");
    batch
        .records()
        .filter_map(|r| match r.body {
            Body::Change { change: c, .. } => Some((
                r.seq,
                c.rows().bytes().to_vec(),
                c.path().bytes().to_vec(),
                c.value().map(<[u8]>::to_vec),
                r.ending(),
            )),
            _ => None,
        })
        .collect()
}

const ROWS: [&str; 5] = ["a", "b", "c", "d", "e"];

/// One write drawn for S1.
fn draw(r: &mut Seeded, n: i32) -> Ask {
    let row = ROWS[usize::try_from(r.below(5)).unwrap()];
    let ttl = [0, 0, 50, 5_000][usize::try_from(r.below(4)).unwrap()];
    let one = |k: &str| obj(&[(k, Value::Int(n))]);
    match r.below(13) {
        0 | 1 => set(row, &[], one("n")).ttl(ttl),
        2 => set(row, &["f"], Value::Int(n)),
        3 => remove(row, &[]),
        4 | 5 => op(row, &[], O::Merge, obj(&[("x", Value::Int(n)), ("y", Value::Int(-n))])),
        6 | 7 => touch(row, ttl),
        8 => {
            let given: Vec<(&str, Value)> = ROWS.iter().filter(|_| r.below(2) == 0).map(|k| (*k, one("r"))).collect();
            room(Some(obj(&given)))
        }
        9 | 10 => op(row, &["l"], O::Push, Value::Array(vec![Value::Int(n), Value::Int(-n)])),
        11 => op(row, &["at"], O::Now, Value::Int(n)),
        _ => room(None),
    }
}

#[test]
fn s1_a_steps_writes_do_what_a_clients_do_and_a_look_leaves_nothing() {
    let (mut touched, mut refusals) = (0, 0);
    for seed in 1..=300u64 {
        let mut r = Seeded(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let (mut client, mut t) = (lead(&[]), lead(&[]));
        for n in 1..=8 {
            let ctx = format!("seed {seed} step {n}");
            let call = (3, u64::try_from(n).unwrap());
            for b in [&mut client, &mut t] {
                b.judge(&taken(call));
            }
            assert_eq!(client.ends(call, FIRST, &[]), stands(&[]), "{ctx}");
            // The step asks again without the write refused, each time.
            let mut writes: Vec<Ask> = (0..=r.below(4)).map(|_| draw(&mut r, n)).collect();
            let mut took = writes.clone();
            took.retain(|w| {
                let number = client.ask(w.clone());
                client.answer(number).code == 0
            });
            let before = (t.open(), t.end());
            let mut flags = FIRST;
            loop {
                let words = t.look(call, flags, &writes, &[Look::Room]);
                assert_eq!((t.open(), t.end()), before, "{ctx}: a look leaves nothing");
                flags = 0;
                match words[0] {
                    said::STANDS => break,
                    said::REFUSED => writes.remove(usize::from(words[1])),
                    other => panic!("{ctx}: said {other}"),
                };
                refusals += 1;
            }
            assert_eq!(format!("{writes:?}"), format!("{took:?}"), "{ctx}: the writes taken");
            touched += writes.iter().filter(|w| matches!(w.what, What::Op(O::Touch, _))).count();
            assert_eq!(t.ends(call, 0, &writes)[0], said::STANDS, "{ctx}");
            if r.below(3) == 0 {
                continue;
            }
            let clock = 10 + u64::try_from(n).unwrap() * 20;
            let (a, b) = (client.at(clock).seal(), t.at(clock).seal());
            assert_eq!(records(&b), records(&a), "{ctx}: the records");
            for t in [&mut client, &mut t] {
                let index = t.place();
                t.commit(index);
                t.apply(index);
            }
            for row in ROWS {
                assert_eq!(t.value(row), client.value(row), "{ctx}: {row}");
                let ends = |t: &Bench| t.g.endings(&t.c, &key(P, row));
                assert_eq!(ends(&t), ends(&client), "{ctx}: the ends of {row}");
            }
        }
    }
    assert!(touched > 200 && refusals > 200, "{touched} touches taken, {refusals} writes refused");
}

#[test]
fn s2_a_look_is_told_each_writes_result_then_each_row_with_the_steps_own_writes_on() {
    let mut t = lead(&[A]);
    let (one, two) = (Value::Int(1), Value::Int(2));
    t.ask(set("a", &[], one.clone()));
    t.through();
    t.ask(set("b", &[], one.clone()));
    // Row a is applied, at sequence 2; b is in the open batch, at 3.
    let looks = [Look::Row("a"), Look::Row("b"), Look::Row("no")];
    assert_eq!(t.look(A, FIRST, &[], &looks), stands(&[&row(2, &one), &row(3, &one), &[said::GONE]]));
    let writes = [add("a", &[], two.clone()), set("c", &[], two.clone()), remove("b", &[])];
    let looks = [Look::Row("a"), Look::Row("b"), Look::Row("c")];
    let made = enc(&Value::Int(3));
    let rows = [&wrote(&Value::Int(3))[..], &[said::GONE], &wrote(&two)];
    assert_eq!(t.look(A, 0, &writes, &looks), stands(&[&made, NONE, NONE, &rows.concat()]));
    // The room, after the same writes: its rows but b, in the order held.
    let words = t.look(A, 0, &writes, &[Look::Room]);
    let head = stands(&[&made, NONE, NONE, &[2]]);
    let row_of = |k: &str, value: &Value| [key(P, k), wrote(value)].concat();
    let (a, c) = (row_of("a", &Value::Int(3)), row_of("c", &two));
    assert_eq!(words[..head.len()], head);
    let rest = &words[head.len()..];
    assert!(rest == [&a[..], &c].concat() || rest == [&c[..], &a].concat(), "{rest:02x?}");
    // A merge says nothing, a push its array's new length, a time itself.
    let push = |n: usize| op("d", &["l"], O::Push, Value::Array(vec![one.clone(); n]));
    let writes =
        [op("d", &[], O::Merge, obj(&[("x", one.clone())])), push(2), push(1), op("n", &[], O::Now, one.clone())];
    let row = wrote(&obj(&[("x", one.clone()), ("l", Value::Array(vec![one.clone(); 3]))]));
    let said = [NONE, &enc(&two), &enc(&Value::Int(3)), &enc(&Value::Int(6)), &row];
    assert_eq!(t.look(A, 0, &writes, &[Look::Row("d")]), stands(&said));
}

/// A place in a row: what is there, with the row's version while the row is
/// not the step's own write, wherever its newest record sits.
#[test]
fn s11_a_look_at_a_place_in_a_row_is_told_what_is_there_alone() {
    let mut t = lead(&[A]);
    let long = Value::Text("a text that no place of these holds, and that goes in no answer".into());
    let list = Value::Array(vec![Value::Int(7), Value::Int(8)]);
    t.ask(set("a", &[], obj(&[("list", list.clone()), ("long", long.clone())])));
    t.through();
    t.ask(set("b", &[], obj(&[("n", Value::Int(1)), ("long", long)])));
    let at = |head: Vec<u8>, left: u8, value: &Value| [head, vec![left], enc(value)].concat();
    let version = |seq: u64| row(seq, &Value::Null)[..3].to_vec();
    let (n, item, name) =
        ([Step::Text("n")], [Step::Text("list"), Step::Number(1)], [Step::Text("list"), Step::Text("length")]);
    let looks = [
        Look::Place("a", &item),
        Look::Place("a", &name),
        Look::Place("a", &n),
        Look::Place("b", &n),
        Look::Place("no", &n),
    ];
    let said_of = [
        at(version(2), 0, &Value::Int(8)),
        at(version(2), 1, &list),
        at(version(2), 0, &Value::Undefined),
        at(version(3), 0, &Value::Int(1)),
        vec![said::GONE],
    ];
    assert_eq!(t.look(A, FIRST, &[], &looks), stands(&[&said_of.concat()]));
    let writes = [add("b", &["n"], Value::Int(4))];
    let rows = [at(version(2), 0, &Value::Int(8)), at(vec![said::WROTE], 0, &Value::Int(5))];
    let looks = [Look::Place("a", &item), Look::Place("b", &n)];
    assert_eq!(t.look(A, 0, &writes, &looks), stands(&[&enc(&Value::Int(5)), &rows.concat()]));
}

#[test]
fn s3_a_write_by_another_since_the_steps_first_question_is_a_clash_until_a_new_try() {
    for dropped in [false, true] {
        let mut t = lead(&[A]);
        assert_eq!(t.look(A, FIRST, &[], &[Look::Row("a")]), stands(&[&[said::GONE]]));
        // A write refused, and one the step's own look put back, mark nothing.
        t.ask(set("a", &[], Value::Int(1)).guard(9));
        t.look(A, 0, &[set("a", &[], Value::Int(1))], &[]);
        assert_eq!(t.look(A, 0, &[], &[]), stands(&[]));
        t.ask(set("a", &[], Value::Int(1)));
        if dropped {
            // The try that read the write is a clash once a drop took it back.
            assert_eq!(t.look(A, FIRST, &[], &[Look::Row("a")]), stands(&[&row(2, &Value::Int(1))]));
            t.seal();
            t.drop_batch(None);
        }
        assert_eq!(t.look(A, 0, &[], &[]), [said::CLASH]);
        assert_eq!(t.ends(A, 0, &[]), [said::CLASH], "a clash stays one");
        let now = if dropped { vec![said::GONE] } else { row(2, &Value::Int(1)) };
        assert_eq!(t.look(A, FIRST, &[], &[Look::Row("a")]), stands(&[&now]));
        assert_eq!(t.ends(A, 0, &[]), stands(&[]));
    }
}

#[test]
fn s4_a_question_goes_behind_an_end_and_stands_only_if_it_did() {
    let mut t = lead(&[A, B]);
    let writes = [set("a", &[], Value::Int(1))];
    // The end of a step a write came between: neither it nor what goes
    // behind it stands.
    t.look(A, FIRST, &[], &[]);
    t.ask(set("b", &[], Value::Int(1)));
    assert_eq!(t.ends(A, 0, &writes), [said::CLASH]);
    assert_eq!(t.look(B, FIRST | BEHIND, &[], &[Look::Row("a")]), [said::SKIPPED]);
    assert_eq!(t.ends(B, FIRST | BEHIND, &[]), [said::SKIPPED], "nor what goes behind a skipped one");
    // An end that stands: the one behind it reads its writes.
    assert_eq!(t.ends(A, FIRST, &writes), stands(&[NONE]));
    let own = row(4, &Value::Int(1));
    assert_eq!(t.look(B, FIRST | BEHIND, &[], &[Look::Row("a")]), stands(&[&own]));
}

#[test]
fn s5_an_end_is_answered_with_its_value_once_what_it_was_judged_on_commits() {
    let mut t = lead(&[A, B]);
    let ended = |call: Call, value: &Value| {
        let (link, ask) = call;
        Said { value: Some(enc(value)), ..Said { link, ..common::bench::refused(ask, 0) } }
    };
    // Nothing waits: the answer goes at once.
    let seven = Value::Int(7);
    let end = question(A, FIRST, Some((0, &seven)), &[], &[]);
    assert_eq!(t.question(&end), Some(stands(&[])));
    assert_eq!(t.now(), [ended(A, &seven)]);
    // A write of another in the open batch, which the step may have read:
    // the end waits for it, though it wrote nothing.
    let w = set("a", &[], Value::Int(1)).numbered(1);
    t.ask(w.clone());
    let end = question(B, FIRST, Some((0, &seven)), &[], &[]);
    assert_eq!(t.question(&end), Some(stands(&[])));
    assert!(t.now().is_empty());
    let index = t.append();
    assert_eq!(t.commit(index), [w.done(3), ended(B, &seven)]);
    // A refusal says its reason, and logs nothing.
    let mut t = lead(&[A]);
    let end = question(A, FIRST, Some((52, &Value::Text("no".into()))), &[], &[]);
    assert_eq!(t.question(&end), Some(stands(&[])));
    assert_eq!(t.now(), [Said { code: 52, ..ended(A, &Value::Text("no".into())) }]);
    assert_eq!(t.count(), 0);
}

#[test]
fn s6_a_refused_write_is_told_by_its_place_and_undoes_the_question() {
    let mut t = lead(&[A]);
    let fields = obj(&[("x", Value::Int(1)), ("y", Value::Int(2))]);
    t.ask(set("a", &[], fields.clone()));
    t.through();
    let before = (t.open(), t.end());
    let writes = [op("a", &[], O::Merge, fields), room(None), set("b", &[], Value::Int(1))];
    let and = |w: Ask| [&writes[..], &[w]].concat();
    for (last, code, at) in [
        (set("b", &[], Value::Int(2)).guard(9), CONFLICT, Some(6)),
        (touch("no", 5), ABSENT_ROW, None),
        (set("a", &[], Value::Int(1)).part("other"), CROSS_PARTITION, None),
    ] {
        let words = t.ends(A, FIRST, &and(last));
        assert_eq!(words[..3], refusal(3, code, None)[..3], "{code}");
        assert_eq!(words[3] == 1, at.is_some(), "{code}: names a version");
        assert_eq!((t.open(), t.end()), before, "{code}: undone");
    }
    // The question again without it stands: its call still runs.
    assert_eq!(t.ends(A, 0, &writes)[0], said::STANDS);
}

#[test]
fn s7_a_question_past_the_open_batchs_room_waits_for_the_seal_and_one_past_any_is_refused() {
    let big = |n: u64| Value::Bytes(vec![7; usize::try_from(n).unwrap()]);
    let mut t = lead(&[A]);
    t.ask(set("fill", &[], big(600_000)));
    let writes = [set("a", &[], Value::Int(1)), set("b", &[], big(600_000))];
    let end = question(A, FIRST, Some((0, &Value::Undefined)), &writes, &[]);
    let before = t.open();
    assert_eq!(t.question(&end), None, "asked again after the seal");
    assert_eq!(t.open(), before);
    t.through();
    // The seal took nothing back and logged no write of another's.
    assert_eq!(t.question(&end), Some(stands(&[NONE, NONE])));
    assert_eq!(t.count(), 2);
    t.through();
    // Past any batch's room, whatever waits: refused at the write past it.
    let mut t = lead(&[A]);
    let writes = [writes[1].clone(), writes[0].clone(), set("c", &[], big(600_000))];
    let end = question(A, FIRST, Some((0, &Value::Undefined)), &writes, &[]);
    for _ in 0..2 {
        assert_eq!(t.question(&end), Some(refusal(2, TOO_LARGE, None)));
        t.ask(set("fill", &[], Value::Int(1)));
    }
    // A touch's record holds its row, which its own bytes do not say.
    let mut t = lead(&[A]);
    t.ask(set("a", &[], big(600_000)));
    t.through();
    t.ask(set("b", &[], big(600_000)));
    t.through();
    let two = [touch("a", 5), touch("b", 5)];
    assert_eq!(t.ends(A, FIRST, &two), refusal(1, TOO_LARGE, None));
    assert_eq!(t.count(), 0);
}

#[test]
fn s8_a_question_of_a_call_that_does_not_run_here_is_late() {
    let mut t = lead(&[A, B]);
    assert_eq!(t.ends(A, FIRST, &[]), stands(&[]));
    for call in [A, (3, 9), (4, 2)] {
        assert_eq!(t.look(call, FIRST, &[], &[]), [said::LATE], "{call:?}");
    }
    let gone = t.lose();
    assert_eq!(gone.iter().map(|s| (s.link, s.ask, s.code)).collect::<Vec<_>>(), [(3, 2, UNKNOWN)]);
    assert_eq!(t.look(B, FIRST, &[], &[]), [said::LATE]);
    t.gain(2);
    assert_eq!(t.ends(B, FIRST, &[set("a", &[], Value::Int(1))]), [said::LATE]);
    assert_eq!(t.count(), 0);
}

#[test]
fn s9_a_read_past_the_calls_partition_panics() {
    let mut t = lead(&[A]);
    let mut bytes = Vec::new();
    put_question(&mut bytes, A, FIRST, None, 0);
    put_varint(&mut bytes, 1);
    put_look(&mut bytes, false, &key("other", "a"));
    let why = panic_text(|| drop(t.question(&bytes))).expect("it panics");
    assert!(why.contains("past the partition"), "{why}");
}

#[test]
fn s10_a_filling_disk_takes_removes_alone_and_a_group_with_no_rows_takes_sets() {
    let mut t = lead(&[A]);
    t.ask(set("a", &[], Value::Int(1)));
    t.g.level(Level::Low);
    let writes = [remove("a", &[]), set("b", &[], Value::Int(1))];
    assert_eq!(t.ends(A, FIRST, &writes), refusal(1, DISK_FULL, None));
    assert_eq!(t.ends(A, 0, &writes[..1]), stands(&[NONE]));

    let mut t = Bench::follower();
    t.g.keep_rows(false);
    t.gain(1);
    t.seal();
    t.judge(&taken(A));
    t.through();
    let writes = [set("a", &[], Value::Int(1))];
    assert_eq!(t.look(A, FIRST, &writes, &[Look::Row("a"), Look::Room]), stands(&[NONE, &[said::GONE, 0]]));
    assert_eq!(t.ends(A, 0, &writes), stands(&[NONE]));
    assert_eq!(t.count(), 1);
}

/// Each rule this path holds, switched off, turns its test red.
#[cfg(feature = "switch")]
#[test]
fn each_rule_of_a_step_switched_off_bites() {
    for (id, test) in [
        ("method-steps.2", "s2_a_look_is_told_each_writes_result_then_each_row_with_the_steps_own_writes_on"),
        ("method-steps.4", "s3_a_write_by_another_since_the_steps_first_question_is_a_clash_until_a_new_try"),
        ("method-steps.5", "s5_an_end_is_answered_with_its_value_once_what_it_was_judged_on_commits"),
        ("stream-numbers.13", "s8_a_question_of_a_call_that_does_not_run_here_is_late"),
        ("writer-judging.9", "s6_a_refused_write_is_told_by_its_place_and_undoes_the_question"),
    ] {
        rule::copy::bites(id, test);
    }
}
