//! Quiet groups take no heap room as they go (spec/HEAL.md 2.9, PERF-12).
//! A quiet copy must cost nothing a tick, and an awake one, its look and
//! its wake no heap call: each runs once a tick, a frame or a look of
//! every group a thread holds.
//!
//! Two checks stand in for watching the heap calls (`scan::heap` says why):
//! - the code in `src/quiet.rs` names no word that makes or gives back a
//!   heap block, but a push into the effects' two lists, and the voters'
//!   set, once a config change;
//! - with the `tally` feature, 2,000 warm copies fed 100 rounds of every
//!   input hold the same room (`Quiet::room`, `Fx::room`) as after the
//!   first.

extern crate alloc;

use scan::heap::Source;

mod quiets;

#[test]
fn each_input_names_no_heap_word() {
    let effects = "into the effects' lists, which the caller empties and which keep their room";
    Source::of(env!("CARGO_MANIFEST_DIR"), "quiet.rs").none_but(
        &[("-> Quiet {", "made once"), ("pub fn voters(", "once a config change")],
        &[("fx.sends.push(", effects), ("fx.answers.push(", effects)],
    );
}

/// With the tally: 2,000 warm copies, leaders and followers, hold their
/// room through rounds of every input: ticks to quiet, looks with a
/// majority heard and with a voter heard again, a wake taken, a log end,
/// a write, "quiet at" taken and a wake asked, a vote asked, a leader's
/// frame, a Raft that sends, a link back; the effects emptied each round.
#[cfg(feature = "tally")]
#[test]
fn warm_copies_take_no_room_as_they_go() {
    use kernel::quiet::{Fx, Quiet};
    use quiets::{follows, leads, said, AT, B, C, E, ME, TERM};
    use wire::raft_heal::Quiet as Said;

    let mut qs: Vec<(Quiet, Quiet)> = (0..2_000)
        .map(|_| {
            let mut l = Quiet::new(ME, E);
            l.voters(&[B, C]);
            let mut f = Quiet::new(ME, E);
            f.voters(&[B, C]);
            (l, f)
        })
        .collect();
    let mut fx = Fx::new();
    let both = [AT, AT];
    let round = |qs: &mut Vec<(Quiet, Quiet)>, fx: &mut Fx, t: u64| {
        for (l, f) in qs.iter_mut() {
            let lead = leads(AT, &both);
            l.tick(t, &lead, &[Some(t), None], fx);
            l.tick(t + 50, &lead, &[Some(t), None], fx);
            l.look(t + 100, &[Some(t + 100), Some(t + 100)], fx);
            l.take(t + 150, &said(C, TERM, Said::End { index: AT, term: TERM }), &lead, &[Some(t), Some(t)], fx);
            l.take(t + 200, &said(B, TERM, Said::Wake), &lead, &[Some(t), Some(t)], fx);
            l.tick(t + 250, &lead, &[Some(t + 250), Some(t + 250)], fx);
            l.tick(t + 300, &lead, &[Some(t + 250), Some(t + 250)], fx);
            l.write(t + 350, &[Some(t + 350), Some(t + 350)], fx);
            l.back(B, &lead, fx);
            let follow = follows(B, AT);
            f.take(t, &said(B, TERM, Said::At(AT)), &follow, &[Some(t), Some(t)], fx);
            f.look(t + E, &[Some(t + 100), Some(t)], fx);
            f.asked(t + E + 10, &[Some(t), Some(t)], fx);
            f.take(t + E + 20, &said(B, TERM, Said::At(AT + 1)), &follow, &[Some(t), Some(t)], fx);
            f.take(t + E + 30, &said(B, TERM, Said::At(AT)), &follow, &[Some(t), Some(t)], fx);
            f.led(t + E + 40, TERM, &follow, &[Some(t), Some(t)], fx);
            f.take(t + E + 50, &said(B, TERM, Said::At(AT)), &follow, &[Some(t), Some(t)], fx);
            f.sends(t + E + 60, &[Some(t), Some(t)], fx);
        }
        fx.clear();
    };
    let room = |qs: &Vec<(Quiet, Quiet)>, fx: &Fx| qs.iter().map(|(l, f)| l.room() + f.room()).sum::<u64>() + fx.room();
    round(&mut qs, &mut fx, 7_000_000);
    let warm = room(&qs, &fx);
    for r in 1..=100 {
        round(&mut qs, &mut fx, 7_000_000 + r * 10_000);
        assert_eq!(room(&qs, &fx), warm, "the room after round {r}");
    }
    assert!(warm > 0, "the room is read");
}
