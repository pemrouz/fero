//! The watchdog takes no heap room (spec/HEAL.md 2.8). The front records
//! every line call and looks at each tick, and each kernel thread reads
//! its verdict at every record it guards, so none of it may make a heap
//! call; a stalled leader's step that hands its group away runs at each
//! tick of every group it leads.
//!
//! Three checks stand in for watching the heap calls (`scan::heap` says why):
//! - `Watch` and `Told` are `Copy`, so they hold no heap block at all;
//! - the code in `src/watch.rs` names no word that makes or gives back a
//!   heap block (`tests/heal_room.rs` reads what it adds to `src/heal.rs`);
//! - with the `tally` feature, warm heals, each leading a world whose
//!   hand-away gives a transfer or waits, told stalled and healthy again
//!   and gaining their groups round after round, hold the same room
//!   (`Heal::room`, `Fx::room`, `Codes::room`) through 100 rounds.

extern crate alloc;

use scan::heap::Source;

mod heals;

/// Holds only for a type that owns no heap block.
fn copy<T: Copy>() {}

#[test]
fn the_watchdog_names_no_heap_word() {
    copy::<kernel::watch::Watch>();
    copy::<kernel::watch::Told>();
    copy::<kernel::watch::Verdict>();
    Source::of(env!("CARGO_MANIFEST_DIR"), "watch.rs").none_but(&[], &[]);
}

/// With the tally: warm heals, each leading a world its hand-away moves,
/// told stalled, stepped, told healthy and stepped again, and gaining
/// their group, round after round, time moving past `won` each round so
/// each hand-away may go again, hold the same room. A kept lead hint's
/// record goes first, so that world takes two steps to hand away.
#[cfg(feature = "tally")]
#[test]
fn a_warm_heal_takes_no_room_handing_its_group_away() {
    use heals::{healthy, peer, Built, Got, A, B, C, D, E, NOW, W, WON};
    use kernel::watch::{Told, Verdict};

    let five = [A, B, C, D, E];
    let worlds = [
        (healthy(), vec![Got::Transfer(B, false)]),
        (W { preferred: Some(C), ..healthy() }, vec![Got::Transfer(C, false)]),
        (W { stalled: vec![B], ..healthy() }, vec![Got::Transfer(C, false)]),
        (W { stalled: vec![B, C], ..healthy() }, vec![Got::Wait]),
        (W { preferred: Some(C), ask: Some((C, 0)), ..healthy() }, vec![Got::Transfer(C, true)]),
        (W { lead_hint: Some(C), ..healthy() }, vec![Got::Hint(C), Got::Transfer(B, false)]),
        (
            W {
                voters: five.to_vec(),
                placement: five.to_vec(),
                record: Some(heals::updated(&five, &[], &five, 10)),
                applied: 13,
                commit: 13,
                ..healthy()
            }
            .answer(B, 13, Some(0))
            .answer(C, 14, Some(0))
            .answer(D, 13, Some(0))
            .answer(E, 12, Some(0)),
            vec![Got::Transfer(C, false)],
        ),
    ];
    let mut built: Vec<Built> = worlds.iter().map(|(w, _)| w.build()).collect();
    let mut told = Told::new();
    let round = |k: u64, built: &mut Vec<Built>, told: &mut Told| {
        let now = NOW + k * WON;
        for ((w, wants), b) in worlds.iter().zip(built.iter_mut()) {
            // A gain, each follower's answer and the world's ask and hint,
            // as the world was built.
            b.heal.lead(b.applied);
            for &l in w.voters.iter().chain(&w.learners).filter(|&&l| l != w.me) {
                let (matched, age) = w.answers.get(&l).copied().unwrap_or((w.commit, Some(0)));
                if age.is_some() {
                    b.heal.answer(peer(l), matched, w.stalled.contains(&l), now);
                }
            }
            if let Some((l, _)) = w.ask {
                b.heal.asked(peer(l), now);
            }
            if let Some(l) = w.lead_hint {
                b.heal.lead_hint(peer(l));
            }
            told.told(Verdict::Stalled);
            b.heal.stalled(told.hands_away());
            let mut got = Got::Wait;
            for want in wants {
                got = b.step(now);
                assert_eq!(&got, want, "round {k}, told stalled: {w:?}");
            }
            assert_eq!(b.heal.handed(), matches!(got, Got::Transfer(..)), "round {k}: handed");
            if matches!(got, Got::Transfer(..)) {
                b.heal.dropped();
            }
            told.told(Verdict::Healthy);
            b.heal.stalled(told.hands_away());
            assert!(!b.heal.handed(), "round {k}: told healthy, nothing handed since");
        }
    };
    let room = |built: &[Built]| built.iter().map(|b| b.heal.room() + b.fx.room() + b.codes.room()).sum::<u64>();
    round(0, &mut built, &mut told);
    round(1, &mut built, &mut told);
    let warm = room(&built);
    assert!(warm > 0, "the heals hold room");
    for k in 2..100 {
        round(k, &mut built, &mut told);
        assert_eq!(room(&built), warm, "round {k}: the room");
    }
}
