//! S2, the named cases of a group's ties (`presence-rows.4`, `.6`;
//! spec/SURFACE.md 5.17 picks 1, 4 and 5), on a leader and a follower: what
//! ties and unties a row at the log end and once applied, what puts a tie
//! back, and the removes of a lapsed session's rows.

use alloc::collections::BTreeSet;

use kernel::{CallAsk, Input, Reply};
use wire::code::{CONFLICT, DONE, FIELD_TTL};
use wire::hand::Outcome;
use wire::record::Reason;
use wire::value::Value;
use wire::Reader;

use super::{key, records, Two};
use crate::common::ask::{add, batch, obj, op, set, touch, Ask, G, O};
use crate::common::bench::{hand_in, head};

/// Two sessions: their streams.
const S: u64 = 0x51;
const T: u64 = 0x52;
/// A sealed batch's cap (`links.4`).
const CAP: u64 = 1 << 20;

fn row(n: i32) -> Value {
    obj(&[("f", Value::Int(n))])
}

/// A whole-row set of `name` in stream `s`, tied.
fn tied(name: &str, s: u64) -> Ask {
    set(name, &[], row(1)).stream(s).tied()
}

/// The reasons of a batch's expiries, by row.
fn expiries(data: &[u8]) -> Vec<(Vec<u8>, Reason)> {
    records(data).into_iter().filter_map(|r| r.reason.map(|why| (r.key, why))).collect()
}

/// A tied set ties its row to its stream on the leader's log end at once,
/// through the overlay while the key has no place, and on both layers of
/// both copies once applied; its record has bit 1. An untied row costs no
/// table entry, and a tied whole-row op ties as a set does.
#[test]
fn a_tied_set_ties_its_row_on_every_copy_and_layer() {
    let mut t = Two::new();
    t.seal(1_000);
    let n = t.ask(tied("a", S));
    assert_eq!(t.code(n), DONE);
    assert_eq!(t.ties(0, "a"), Some((0, S)), "the log end alone, before the apply");
    assert_eq!(t.tied(0), [0, 1, 1, 0], "a key in the overlay");
    let recs = t.through(1_100);
    assert_eq!((recs.len(), recs[0].tie, recs[0].stream), (1, true, S));
    for i in 0..2 {
        assert_eq!(t.ties(i, "a"), Some((S, S)), "copy {i}");
        assert_eq!(t.tied(i), [1, 0, 1, 0], "copy {i}");
    }
    t.ask(set("b", &[], row(1)).stream(S));
    let recs = t.through(1_200);
    assert!(!recs[0].tie);
    assert_eq!(t.tied(1), [1, 0, 1, 0], "an untied row holds no entry");
    t.ask(set("n", &[], Value::Int(1)).stream(S));
    t.through(1_300);
    let n = t.ask(add("n", &[], Value::Int(2)).stream(T).tied());
    assert_eq!(t.code(n), DONE);
    let recs = t.through(1_400);
    assert!(recs[0].tie);
    assert_eq!(t.ties(1, "n"), Some((T, T)), "a whole-row op ties");
}

/// A field write keeps its row's tie on both layers; a tie on a field
/// write, a field's op or a merge is `field-ttl` (pick 1).
#[test]
fn a_field_write_keeps_the_tie_and_a_tied_one_is_field_ttl() {
    let mut t = Two::new();
    t.ask(tied("a", S));
    t.through(1_000);
    t.ask(set("a", &["f"], Value::Int(2)).stream(T));
    t.through(1_100);
    assert_eq!(t.ties(1, "a"), Some((S, S)));
    for a in [
        set("a", &["g"], Value::Int(3)).stream(S).tied(),
        add("a", &["f"], Value::Int(3)).stream(S).tied(),
        op("a", &[], O::Merge, obj(&[("g", Value::Int(3))])).stream(S).tied(),
    ] {
        let n = t.ask(a);
        assert_eq!(t.code(n), FIELD_TTL);
    }
    assert!(t.through(1_200).is_empty());
    assert_eq!(t.ties(0, "a"), Some((S, S)));
}

/// A whole-row write without the tie unties the row, so the session's
/// lapse leaves it; a whole remove unties too.
#[test]
fn a_rewrite_unties_and_the_lapse_leaves_the_row() {
    let mut t = Two::new();
    t.asks(&[tied("a", S), tied("b", S)]);
    t.through(1_000);
    t.ask(set("a", &[], row(2)).stream(S));
    assert_eq!(t.ties(0, "a"), Some((S, 0)), "untied at the log end, tied as applied");
    t.ask(crate::common::ask::remove("b", &[]).stream(S));
    t.through(1_100);
    for i in 0..2 {
        assert_eq!(t.ties(i, "a"), Some((0, 0)));
        assert_eq!(t.tied(i), [0, 0, 0, 0], "copy {i}");
    }
    t.lapse(0, S);
    t.lapse(1, S);
    assert_eq!(t.tied(0)[3], 0, "nothing tied to it: not queued");
    assert!(t.through(1_200).is_empty(), "no expiry");
    assert!(t.rows(1).contains_key(&key("a")));
}

/// A tied write of another session moves the tie to it: the first
/// session's lapse leaves the row, the second's removes it, by an expiry
/// of reason `session` in the leader's own stream.
#[test]
fn another_sessions_write_moves_the_tie() {
    let mut t = Two::new();
    t.ask(tied("a", S));
    t.through(1_000);
    t.ask(tied("a", T));
    t.through(1_100);
    assert_eq!(t.ties(1, "a"), Some((T, T)));
    t.lapse(0, S);
    t.lapse(1, S);
    assert!(t.through(1_200).is_empty());
    t.lapse(0, T);
    t.lapse(1, T);
    assert_eq!(t.tied(0)[3], 1, "queued on the leader");
    assert_eq!(t.tied(1)[3], 0, "a follower queues nothing");
    let data = t.seal(1_300).expect("the removes, with no write");
    let recs = records(&data);
    assert_eq!(recs.len(), 1);
    assert_eq!(
        (recs[0].key.clone(), recs[0].reason, recs[0].stream, recs[0].tie),
        (key("a"), Some(Reason::Session), 0, false)
    );
    t.apply_all();
    for i in 0..2 {
        assert!(t.rows(i).is_empty());
        assert_eq!(t.tied(i), [0, 0, 0, 0], "copy {i}");
    }
}

/// A touch of a row tied to the touch's own stream keeps the tie: its
/// record has bit 1, so every copy keeps it, and the session's lapse
/// removes the row. That holds for a key still in the overlay too. A
/// touch from another stream is a whole-row set with no `while`, and
/// unties the row, so the lapse leaves it (pick 1).
#[test]
fn a_touch_keeps_its_own_sessions_tie_and_another_unties() {
    let mut t = Two::new();
    t.seal(1_000);
    t.ask(tied("a", S));
    let n = t.ask(touch("a", 5_000).stream(S));
    assert_eq!(t.code(n), DONE);
    assert_eq!(t.ties(0, "a"), Some((0, S)), "kept at the log end, in the overlay");
    let recs = t.through(1_100);
    assert_eq!(recs.iter().map(|r| (r.tie, r.end.is_some())).collect::<Vec<_>>(), [(true, false), (true, true)]);
    t.ask(touch("a", 5_000).stream(S));
    let recs = t.through(1_200);
    assert_eq!((recs.len(), recs[0].tie, recs[0].stream), (1, true, S), "the touch's record keeps bit 1");
    for i in 0..2 {
        assert_eq!(t.ties(i, "a"), Some((S, S)), "copy {i}");
    }
    t.ask(tied("b", S));
    t.through(1_300);
    let n = t.ask(touch("b", 5_000).stream(T));
    assert_eq!(t.code(n), DONE);
    assert_eq!(t.ties(0, "b"), Some((S, 0)), "untied at the log end");
    let recs = t.through(1_400);
    assert!(!recs[0].tie, "another stream's touch has no bit 1");
    for i in 0..2 {
        assert_eq!(t.ties(i, "b").unwrap_or_default(), (0, 0), "copy {i}");
        assert_eq!(t.tied(i), [1, 0, 1, 0], "copy {i}: a alone");
    }
    t.lapse(0, S);
    t.lapse(1, S);
    let data = t.seal(1_500).expect("a's remove");
    assert_eq!(expiries(&data), [(key("a"), Reason::Session)], "b is untied, so it stays");
    t.apply_all();
    for i in 0..2 {
        assert_eq!(t.rows(i).keys().cloned().collect::<Vec<_>>(), [key("b")], "copy {i}");
    }
}

/// A call `number`'s take, whose run hands its writes in.
fn call(t: &mut Two, number: u64) {
    let rows = key("h");
    let steps = Reader::new(&rows).steps().unwrap();
    let reply = Reply { link: 9, tag: 4, ask: 70 + number, session: 9 };
    let call = CallAsk { reply, stream: 4 + number, number: 1, floor: 0, copy: 0, before: 0, rows: steps };
    t.leader().step(Input::Call(call));
}

/// A batch put back puts back each tie it moved, the tie a tied item made
/// and the one an untied item took off; a whole hand-in's put back puts
/// back the tie its set took off, and one taken takes it off.
#[test]
fn a_tie_is_put_back_with_its_batch_or_hand_in() {
    let mut t = Two::new();
    t.ask(tied("a", S));
    t.through(1_000);
    let fail = || set("z", &[], row(1)).guard(G::Version(99));
    let n = t.ask(batch(&[tied("a", T), tied("b", T), fail()]).stream(T));
    assert_eq!(t.code(n), CONFLICT);
    assert_eq!(
        (t.ties(0, "a"), t.ties(0, "b").unwrap_or_default()),
        (Some((S, S)), (0, 0)),
        "the batch's ties put back"
    );
    let n = t.ask(batch(&[set("a", &[], row(2)), fail()]).stream(T));
    assert_eq!(t.code(n), CONFLICT);
    assert_eq!(t.ties(0, "a"), Some((S, S)), "the untie put back");
    assert_eq!(t.tied(0), [1, 0, 1, 0]);
    call(&mut t, 1);
    let writes = [set("a", &[], row(3)), fail()];
    t.leader().step(Input::HandIn(&hand_in(&head((9, 71)), Outcome::Goes, true, &writes)));
    assert_eq!(t.ties(0, "a"), Some((S, S)), "the hand-in's untie put back");
    call(&mut t, 2);
    t.leader().step(Input::HandIn(&hand_in(&head((9, 72)), Outcome::Goes, true, &[set("a", &[], row(4))])));
    assert_eq!(t.ties(0, "a"), Some((S, 0)), "a hand-in's set unties");
    t.through(1_100);
    assert_eq!(t.ties(1, "a"), Some((0, 0)));
}

/// A row that ended by its ttl first is gone, and its session's lapse
/// finds no row; one removed by its lapse first leaves no end to expire.
#[test]
fn whichever_ends_first_removes_the_row() {
    let mut t = Two::new();
    t.seal(1_000);
    t.asks(&[tied("a", S).ttl(100), tied("b", S).ttl(500)]);
    t.through(1_050);
    let data = t.seal(1_200).expect("a's expiry");
    assert_eq!(expiries(&data), [(key("a"), Reason::Ttl)]);
    t.apply_all();
    assert_eq!(t.ties(1, "a").unwrap_or_default(), (0, 0));
    t.lapse(0, S);
    t.lapse(1, S);
    let data = t.seal(1_300).expect("b's remove");
    assert_eq!(expiries(&data), [(key("b"), Reason::Session)], "a is gone");
    t.apply_all();
    assert!(t.seal(2_000).is_none(), "b's end went with it");
    assert_eq!(t.on[0].g.expiry().2, 0, "no end left");
}

/// A new leader's gain queues each session fed to it that has rows tied
/// at the log end, and removes them at its first seal; a copy that does
/// not lead queues nothing.
#[test]
fn a_gain_removes_a_fed_sessions_rows() {
    let mut t = Two::new();
    t.asks(&[tied("a", S), tied("b", T)]);
    t.through(1_000);
    t.lapse(1, S);
    assert_eq!(t.tied(1)[3], 0, "a follower queues nothing");
    t.switch();
    assert_eq!(t.lead, 1);
    assert_eq!(t.tied(1)[3], 1, "the gain queues S, fed, and not T");
    let data = t.seal(1_100).expect("the removes");
    assert_eq!(expiries(&data), [(key("a"), Reason::Session)]);
    t.apply_all();
    assert_eq!(t.ties(0, "a").unwrap_or_default(), (0, 0), "the old leader applies the remove");
    assert_eq!(t.ties(0, "b"), Some((T, T)));
}

/// A key judged with no place yet holds its tie in the overlay: a lapse
/// fed then removes it from there, in the same batch as its set.
#[test]
fn a_key_in_the_overlay_is_removed_from_there() {
    let mut t = Two::new();
    t.ask(tied("a", S));
    t.lapse(0, S);
    t.lapse(1, S);
    let data = t.seal(1_000).expect("the set and its remove");
    let recs = records(&data);
    assert_eq!(
        recs.iter().map(|r| (r.tie, r.reason)).collect::<Vec<_>>(),
        [(true, None), (false, Some(Reason::Session))]
    );
    t.apply_all();
    for i in 0..2 {
        assert!(t.rows(i).is_empty());
        assert_eq!(t.tied(i), [0, 0, 0, 0], "copy {i}");
    }
}

/// A loss and a drop set each tie at the log end back to its applied one;
/// a drop that takes the removes with it queues their session again.
#[test]
fn a_loss_and_a_drop_put_the_ties_back() {
    let mut t = Two::new();
    t.ask(tied("a", S));
    t.through(1_000);
    t.ask(set("a", &[], row(2)).stream(S));
    assert!(t.seal_dropped(1_100).is_some());
    assert_eq!(t.ties(0, "a"), Some((S, S)), "the drop put the tie back");
    t.ask(set("a", &[], row(2)).stream(S));
    t.switch();
    t.switch();
    assert_eq!(t.ties(0, "a"), Some((S, S)), "the loss put the tie back");
    t.lapse(0, S);
    let data = t.seal_dropped(1_200).expect("the remove, dropped");
    assert_eq!(expiries(&data), [(key("a"), Reason::Session)]);
    assert_eq!(t.tied(0)[3], 1, "queued again");
    let data = t.seal(1_300).expect("the remove again");
    assert_eq!(expiries(&data), [(key("a"), Reason::Session)]);
}

/// 100,000 rows tied to one session go over several seals by the cap,
/// each once; no batch passes 1 MiB.
#[test]
fn more_tied_rows_than_one_batch_go_over_two_seals() {
    let mut t = Two::new();
    for chunk in 0..10u64 {
        let asks: Vec<Ask> = (0..10_000).map(|i| tied(&format!("r{}", chunk * 10_000 + i), S)).collect();
        t.asks(&asks);
        assert_eq!(t.leader().fx.full, None, "10,000 small sets fit a batch");
        t.through(1_000 + chunk);
    }
    t.lapse(0, S);
    t.lapse(1, S);
    let mut gone = Vec::new();
    let mut seals = 0;
    while let Some(data) = t.seal(2_000 + seals) {
        assert!(u64::try_from(data.len()).unwrap() <= CAP, "a batch of {} bytes", data.len());
        seals += 1;
        gone.extend(expiries(&data));
        assert_eq!(t.tied(0)[3], u64::from(gone.len() < 100_000), "queued until the last goes");
    }
    t.apply_all();
    assert!(seals >= 2, "{seals} seals");
    assert_eq!(gone.len(), 100_000);
    assert!(gone.iter().all(|g| g.1 == Reason::Session));
    assert_eq!(gone.iter().map(|g| &g.0).collect::<BTreeSet<_>>().len(), 100_000, "each once");
    for i in 0..2 {
        assert!(t.rows(i).is_empty());
        assert_eq!(t.tied(i), [0, 0, 0, 0], "copy {i}");
    }
}
