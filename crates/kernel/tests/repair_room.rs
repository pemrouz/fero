//! Repair takes no heap room as it goes (spec/HEAL.md 2.12). A copy with
//! no bad batch must cost one field read at each vote asked and each tick,
//! and nothing it runs often may take a heap call: a look, an ask taken,
//! an answer kept, a flush, an append.
//!
//! Two checks stand in for watching the heap calls (`scan::heap` says why):
//! - the code in `src/repair.rs` names no word that makes or gives back a
//!   heap block, but a push into the effects' two lists, the copies, once
//!   a config change, and where a bad batch joins the marks' list;
//! - with the `tally` feature, 2,000 warm copies fed 100 rounds of every
//!   input hold the same room (`Repair::room`, `Fx::room`) as after the
//!   first.

extern crate alloc;

use scan::heap::Source;

mod repairs;

#[test]
fn each_input_names_no_heap_word() {
    let effects = "into the effects' lists, which the caller empties and which keep their room";
    Source::of(env!("CARGO_MANIFEST_DIR"), "repair.rs").none_but(
        &[
            ("-> Repair {", "made once"),
            ("pub fn copies(", "once a config change"),
            ("fn hold(", "a newly found bad batch takes its place in the marks' list: the one place it grows"),
        ],
        &[("fx.asks.push(", effects), ("fx.answers.push(", effects)],
    );
}

/// With the tally: 2,000 warm copies hold their room through rounds of
/// every input: a bad batch found while leading and handed over, an ask
/// again at the look, an ask taken and answered, a garbled answer, a good
/// one kept and doubled, its row flushed, the files written; a second mark
/// cut by a leader's append and a third dropped by a snapshot; an append
/// flushed; the effects emptied each round.
#[cfg(feature = "tally")]
#[test]
fn warm_copies_take_no_room_as_they_go() {
    use kernel::repair::{Fx, Repair};
    use repairs::{answer, ask, batch, copy, follows, leads, mark, read, B, C, E, TERM};

    let good = batch(2, 5);
    let mut bad = good.clone();
    let mid = bad.len() / 2;
    bad[mid] ^= 0x40;
    let asked = ask(B, 6, 2);
    let kept = answer(B, 5, 2, &good);
    let twice = answer(C, 5, 2, &good);
    let garbled = answer(C, 5, 2, &bad);
    let mut rs: Vec<Repair> = (0..2_000).map(|_| copy().0).collect();
    let mut fx = Fx::new();
    let round = |rs: &mut Vec<Repair>, fx: &mut Fx, t: u64| {
        for r in rs.iter_mut() {
            r.found(t, mark(5, 2), &leads(&[8, 10]), fx);
            r.found(t, mark(9, 3), &leads(&[8, 10]), fx);
            r.found(t, mark(12, 3), &leads(&[8, 10]), fx);
            r.look(t + E, &leads(&[8, 10]), fx);
            r.asked(&read(&asked), Some(2), 10, fx);
            r.repaired(&read(&garbled), fx);
            r.repaired(&read(&kept), fx);
            r.repaired(&read(&twice), fx);
            let _ = r.flushed(mark(5, 2), fx);
            r.cut(10, fx);
            r.installed(9, true, fx);
            r.written(fx);
            r.written(fx);
            r.appended(&follows(B, TERM), fx);
            assert!(r.votes() && r.stands(), "a copy repaired each round");
        }
        fx.clear();
    };
    let room = |rs: &Vec<Repair>, fx: &Fx| rs.iter().map(Repair::room).sum::<u64>() + fx.room();
    round(&mut rs, &mut fx, 7_000_000);
    let warm = room(&rs, &fx);
    for r in 1..=100 {
        round(&mut rs, &mut fx, 7_000_000 + r * 10_000);
        assert_eq!(room(&rs, &fx), warm, "the room after round {r}");
    }
    assert!(warm > 0, "the room is read");
}
