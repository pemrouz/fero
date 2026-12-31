//! The edges of a look (`check.rs`; spec/RULES.md 3): what it says, where
//! it stops, and what ends it. Every kind of write, tried and then judged
//! beside a plain model, is `tests/mix.rs`'s; whole runs of checks, clashes
//! and lost leaders are `sim`'s (`beside/checked.rs`).

mod common;

use common::ask::{ask, batch, enc, nth_remove, nth_set, obj, op, other_part, room, set, text, touch, Ask, What, O, P};
use common::bench::{Bench, Pair, OPTS};
use kernel::full::Level;
use kernel::Input;
use wire::change::put_steps;
use wire::code::RULE;
use wire::edit::Step;
use wire::slot::slot_of;
use wire::value::Value;

/// The one pair of a write that changes the row `name` of the partition `P`.
fn pair_of(name: &str, before: Option<&Value>, after: Option<&Value>) -> Vec<Pair> {
    pair_in(P, name, before, after)
}

fn pair_in(part: &str, name: &str, before: Option<&Value>, after: Option<&Value>) -> Vec<Pair> {
    let mut key = Vec::new();
    put_steps(&mut key, &[Step::Text(part), Step::Text(name)]);
    vec![Pair { key, before: before.map(enc), after: after.map(enc) }]
}

/// The same, of the row `a`.
fn pair(before: Option<&Value>, after: Option<&Value>) -> Vec<Pair> {
    pair_of("a", before, after)
}

/// What a look says of `asks`, which has room.
fn tried(b: &mut Bench, asks: &[Ask]) -> Vec<Vec<Pair>> {
    b.tried(asks).expect("there is room")
}

const ONE: Value = Value::Int(1);
const TWO: Value = Value::Int(2);
const THREE: Value = Value::Int(3);

#[test]
fn a_row_a_room_write_changed_between_is_said_as_that_left_it() {
    let mut b = Bench::lead(1);
    let rooms = room(Some(obj(&[("b", THREE), ("a", TWO)]))).numbered(2);
    let got = tried(&mut b, &[nth_set("a", &[], ONE, 1), rooms, nth_set("a", &[], THREE, 3)]);
    // A room's rows come in the order of their keys.
    let both = [pair(Some(&ONE), Some(&TWO)), pair_of("b", None, Some(&THREE))].concat();
    assert_eq!(got, [pair(None, Some(&ONE)), both, pair(Some(&TWO), Some(&THREE))]);
}

#[test]
fn a_merge_and_a_push_in_a_batch_are_tried_with_it() {
    let mut b = Bench::lead(1);
    let list = Value::Array(vec![ONE]);
    let (first, last) = (obj(&[("x", ONE)]), obj(&[("x", ONE), ("y", TWO), ("l", list.clone())]));
    let both = batch(&[op("a", &[], O::Merge, obj(&[("y", TWO)])), op("a", &["l"], O::Push, list)]);
    let got = tried(&mut b, &[nth_set("a", &[], first.clone(), 1), both.numbered(2)]);
    assert_eq!(got, [pair(None, Some(&first)), pair(Some(&first), Some(&last))]);
}

#[test]
fn a_look_stops_at_the_first_that_changes_no_row_and_says_nothing_of_it() {
    let one = nth_set("a", &[], ONE, 1);
    let merge = op("a", &[], O::Merge, obj(&[("x", ONE)]));
    let rest = [
        ("a gap", nth_set("b", &[], TWO, 3)),
        ("the same again", one.copy(1)),
        ("a remove of nothing", nth_remove("b", &[], 2)),
        ("a condition that fails", nth_set("b", &[], TWO, 2).guard(9)),
        ("a touch", touch("a", 0).numbered(2)),
        ("a batch whose merge is refused", batch(&[set("b", &[], TWO), merge]).numbered(2)),
        ("a batch of two partitions", batch(&[set("b", &[], TWO), set("c", &[], TWO).part(other_part())]).numbered(2)),
        ("a deriver's", set("b", &[], TWO).derived(7)),
        ("a bare mark", ask("", &[], What::Mark(0)).derived(8)),
    ];
    for (what, a) in rest {
        let mut b = Bench::lead(1);
        let got = tried(&mut b, &[one.clone(), a.clone(), nth_set("c", &[], THREE, 3)]);
        assert_eq!(got, [pair(None, Some(&ONE))], "behind the first, {what}");
        // At the head of the line it is not even looked at.
        b.ask(one.clone());
        assert_eq!(tried(&mut b, &[a]), Vec::<Vec<Pair>>::new(), "at the head, {what}");
    }
}

/// The judge refuses `retry` a write behind its own writer's live call
/// (`stream-numbers.16`), so no check may see what it would have left.
#[test]
fn a_write_behind_its_own_writer_s_live_call_is_not_tried() {
    let mut b = Bench::lead(1);
    b.ask(ask("a", &[], What::Call).numbered(1));
    let behind = nth_set("b", &[], ONE, 2);
    assert_eq!(tried(&mut b, core::slice::from_ref(&behind)), Vec::<Vec<Pair>>::new());
    assert_eq!(tried(&mut b, &[behind.stream(2).before(0)]), [pair_of("b", None, Some(&ONE))], "another writer's");
    let elsewhere = set("b", &[], ONE).part(other_part()).numbered(1);
    assert_eq!(tried(&mut b, &[elsewhere]), [pair_in(other_part(), "b", None, Some(&ONE))], "in another partition");
}

#[test]
fn a_short_disk_and_a_session_that_ended_leave_nothing_to_try() {
    let mut b = Bench::lead(1);
    b.ask(nth_set("a", &[], ONE, 1));
    for level in [Level::Short, Level::Low] {
        b.g.level(level);
        assert_eq!(tried(&mut b, &[nth_set("a", &[], TWO, 2)]), Vec::<Vec<Pair>>::new(), "{level:?}: a set");
        assert_eq!(tried(&mut b, &[nth_remove("a", &[], 2)]), [pair(Some(&ONE), None)], "{level:?}: a remove");
    }
    b.g.level(Level::Room);
    assert_eq!(tried(&mut b, &[nth_set("a", &[], TWO, 2)]), [pair(Some(&ONE), Some(&TWO))]);
    b.step(Input::Lapsed { session: 1 });
    assert_eq!(tried(&mut b, &[nth_set("a", &[], TWO, 2)]), Vec::<Vec<Pair>>::new(), "the session ended");
}

/// A look says no more rows once they pass 1 MiB, and tries no more than
/// the open batch takes.
#[test]
fn a_look_ends_at_a_mebibyte_said_and_at_a_batch_s_room() {
    let long = text(&"x".repeat(300 << 10));
    let mut b = Bench::lead(1);
    let mut asks = vec![nth_set("a", &[], obj(&[("long", long.clone())]), 1)];
    asks.extend((2..9).map(|n| nth_set("a", &["n"], Value::Int(i32::try_from(n).unwrap()), n)));
    // Each says the row it leaves; the row before is the last one's.
    assert_eq!(tried(&mut b, &asks).len(), 4, "300 KiB each, the fourth past 1 MiB");
    // Three rows of 300 KiB fit a batch, and not the fourth.
    let asks: Vec<Ask> = (1..6).map(|n| nth_set(&n.to_string(), &[], long.clone(), n)).collect();
    assert_eq!(tried(&mut b, &asks).len(), 3);
    // The first that does not fit what is left asks for the seal, and is
    // tried after it.
    b.asks(&asks[..3]);
    assert_eq!(b.tried(&asks[3..]), None);
    b.append();
    assert_eq!(tried(&mut b, &asks[3..]).len(), 2);
}

/// A batch is one change: a row two of its items change is said once, as it
/// was before them all and as they leave it. One that is made and taken
/// away again was never there.
#[test]
fn a_batch_is_said_as_the_one_change_it_is() {
    let mut b = Bench::lead(1);
    b.ask(nth_set("a", &[], obj(&[("x", ONE), ("y", THREE)]), 1));
    let (x, y) = (set("a", &["x"], TWO), set("a", &["y"], TWO));
    let writes = [x, set("b", &[], ONE), set("c", &[], ONE), y, nth_remove("c", &[], 6)];
    let got = tried(&mut b, &[batch(&writes).numbered(2), nth_set("a", &[], ONE, 3)]);
    let (was, is) = (obj(&[("x", ONE), ("y", THREE)]), obj(&[("x", TWO), ("y", TWO)]));
    let both = [pair(Some(&was), Some(&is)), pair_of("b", None, Some(&ONE))].concat();
    assert_eq!(got, [both, pair(Some(&is), Some(&ONE))]);
}

/// What ends a look: every record of its slot, a dropped batch, a lapse fed
/// and a change of the disk's level; and nothing else.
#[test]
fn a_stamp_moves_with_all_that_the_judge_reads_and_with_nothing_else() {
    let mut b = Bench::lead(1);
    b.ask(nth_set("a", &[], ONE, 1));
    let mut was = b.g.stamp(slot_of(P.as_bytes(), 1));
    let mut moved = |b: &Bench| core::mem::replace(&mut was, b.g.stamp(slot_of(P.as_bytes(), 1))) != was;
    // What moves nothing in the slot.
    b.ask(set("a", &[], ONE).part(other_part()).numbered(1));
    assert!(!moved(&b), "a write in the other slot");
    b.ask(nth_set("a", &[], TWO, 2).guard(9));
    assert!(!moved(&b), "a refusal that is not logged");
    b.tried(&[nth_set("a", &[], TWO, 2)]);
    assert!(!moved(&b), "a look");
    b.through();
    assert!(!moved(&b), "a batch sealed, placed, committed and applied");
    // What moves it.
    b.ask(nth_set("a", &[], TWO, 2).guard(9).copy(1));
    assert!(moved(&b), "a refusal in the log, which moves its writer's mark");
    b.ask(nth_remove("none", &[], 3));
    assert!(moved(&b), "a remove of nothing, which is logged too");
    b.ask(ask("a", &[], What::Call).stream(9).numbered(1));
    assert!(moved(&b), "a call's take");
    b.append();
    b.ask(nth_set("a", &[], TWO, 4));
    assert!(moved(&b), "a set");
    b.seal();
    b.drop_batch(None);
    b.ask(nth_set("a", &[], THREE, 4));
    assert!(moved(&b), "a dropped batch, though a set has its sequence again");
    b.g.level(Level::Short);
    assert!(moved(&b), "the disk's level");
    b.step(Input::Lapsed { session: 1 });
    assert!(moved(&b), "a session's end");
}

/// In a group that keeps no rows a write has no row before it, and its row
/// after is the one it carries.
#[test]
fn a_group_that_keeps_no_rows_says_what_each_write_carries() {
    let mut b = Bench::of(&OPTS);
    b.g.keep_rows(false);
    b.gain(1);
    let both = batch(&[set("a", &[], TWO), set("b", &[], THREE)]).numbered(2);
    let got = tried(&mut b, &[nth_set("a", &[], ONE, 1), both, nth_set("a", &["f"], ONE, 3)]);
    let of = |name, after| pair_of(name, None, Some(after));
    assert_eq!(got, [of("a", &ONE), [of("a", &TWO), of("b", &THREE)].concat()], "a field write is none it takes");
}

/// A refusal by the check is as any final refusal: a first send's leaves no
/// record, a resend's is logged by its code, and answers every copy after.
#[test]
fn a_write_its_check_refused_is_answered_as_any_refusal_is() {
    let mut b = Bench::lead(1);
    let a = nth_set("a", &[], ONE, 1);
    b.refuse(&a, RULE, &[]);
    assert_eq!((b.now(), b.count()), (vec![a.refused(RULE)], 0));
    let again = a.copy(1);
    b.refuse(&again, RULE, &[]);
    assert_eq!((b.now(), b.count()), (vec![], 1), "its record goes first");
    assert_eq!(b.through(), [again.refused(RULE)]);
    assert_eq!(b.judge(&a.copy(2)), [a.copy(2).refused(RULE)], "a third copy, told the code that was logged");
    assert_eq!(b.value("a"), None);
}
