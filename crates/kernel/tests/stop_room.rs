//! The clean stop and the versions take no heap room (spec/HEAL.md 2.7 and
//! 2.14). The gate and the version checks run on every write and every
//! apply of every group, and a stop's parts over every group a server
//! holds, so none of it may make a heap call: the gate's reads are field
//! reads, a thread's report a walk of its groups, and a stopping leader's
//! step a few reads and the change it gives.
//!
//! Three checks stand in for watching the heap calls (`scan::heap` says why):
//! - `Gate`, `Going`, `Report`, `Held`, the dials and every answer are
//!   `Copy`, so they hold no heap block at all;
//! - the code in `src/stop.rs` and `src/version.rs`, but where a `Stop` or
//!   a `Build` is made once, names no word that makes or gives back a heap
//!   block (`tests/heal_room.rs` reads what they add to `src/heal.rs`);
//! - with the `tally` feature, warm heals, each leading a world a stop or
//!   a leave moves, a gain, its answers, the stop or the ask and a step
//!   round after round, and a table of codes told each machine's words at
//!   each of its links again, hold the same room (`Heal::room`,
//!   `Fx::room`, `Codes::room`) through 100 rounds.

extern crate alloc;

use scan::heap::Source;

mod heals;

/// Holds only for a type that owns no heap block.
fn copy<T: Copy>() {}

#[test]
fn the_stop_and_the_versions_name_no_heap_word() {
    copy::<kernel::stop::Kind>();
    copy::<kernel::stop::Dials>();
    copy::<kernel::stop::Report>();
    copy::<kernel::stop::Exit>();
    copy::<kernel::stop::Refusal>();
    copy::<kernel::stop::Going>();
    copy::<kernel::version::Held>();
    copy::<kernel::version::Gate>();
    copy::<kernel::version::Take>();
    copy::<kernel::version::Raise>();
    copy::<kernel::version::Differs>();
    let root = env!("CARGO_MANIFEST_DIR");
    Source::of(root, "stop.rs").none_but(&[("-> Stop {", "made once a stop")], &[]);
    Source::of(root, "version.rs").none_but(&[("-> Build {", "made once, at the start")], &[]);
}

/// With the tally: warm heals, each leading a world a stop or a leave
/// moves, given a gain, their followers' answers and the stop or the ask
/// before each step, round after round, time moving past `won` each round
/// so each hand-over may go again; and a table of codes told each
/// machine's words again at each round, as at each new link's `HELLO`;
/// hold the same room.
#[cfg(feature = "tally")]
#[test]
fn a_warm_heal_takes_no_room_through_a_stop() {
    use heals::{healthy, peer, updated, Built, Got, St, A, B, C, NOW, UP, W, WON};
    use kernel::members::RETIRING;
    use kernel::stop::{Dials, Kind};

    /// A world, its stop, its kept ask and its age, and its step's change.
    type Case = (W, Option<Kind>, Option<(u8, u64)>, Got);

    const LEAVE: u64 = 20_000;
    let one_and_a_learner = W {
        voters: vec![A],
        learners: vec![B],
        placement: vec![A, B],
        record: Some(updated(&[A], &[B], &[A, B], 10)),
        ..healthy()
    }
    .with(C, UP);
    // Each world, the stop it is told (none for a leave's ask at a leader
    // that does not stop), the ask it keeps, and what its step must give.
    let worlds: [Case; 6] = [
        (healthy(), Some(Kind::Drain), None, Got::Transfer(B, false)),
        (healthy().says(B, kernel::members::DRAINING), Some(Kind::Drain), None, Got::Transfer(C, false)),
        (healthy(), Some(Kind::Leave), None, Got::Transfer(B, false)),
        (one_and_a_learner, Some(Kind::Leave), None, Got::Promote(B)),
        (healthy().says(B, RETIRING), None, Some((B, 0)), Got::Rest),
        (
            healthy().says(B, RETIRING).st(C, St::Down(10)).answer(C, 12, Some(5_000)),
            None,
            Some((B, LEAVE)),
            Got::Remove(C),
        ),
    ];
    let mut built: Vec<Built> = worlds.iter().map(|(w, ..)| w.build()).collect();
    let round = |k: u64, built: &mut Vec<Built>| {
        let now = NOW + k * WON;
        for ((w, kind, ask, want), b) in worlds.iter().zip(built.iter_mut()) {
            b.heal.lead(b.applied);
            for &l in w.voters.iter().chain(&w.learners).filter(|&&l| l != w.me) {
                let (matched, age) = w.answers.get(&l).copied().unwrap_or((w.commit, Some(0)));
                if let Some(age) = age {
                    b.heal.answer(peer(l), matched, false, now - age);
                }
            }
            if kind.is_some() {
                b.heal.stopping(*kind);
                b.heal.calls(false);
            }
            if let Some((l, age)) = ask {
                b.heal.leave(peer(*l), now - age, &Dials { leave_ms: LEAVE, by_answer: false });
            }
            let got = b.step(now);
            assert_eq!(&got, want, "round {k}: {w:?}");
            if let Some((l, _)) = ask {
                let yes = b.heal.yes();
                assert_eq!(yes.is_some(), *want == Got::Rest, "round {k}: the yes for {l}");
            }
            b.heal.dropped();
            // Each machine's words again, as at a new link's `HELLO`.
            for n in 1..b.machines.count() {
                b.codes.down(n);
                b.codes.spoke(n, 1, 2, &[(1, 1), (1, 2)]);
            }
        }
    };
    let room = |built: &[Built]| built.iter().map(|b| b.heal.room() + b.fx.room() + b.codes.room()).sum::<u64>();
    round(0, &mut built);
    round(1, &mut built);
    let warm = room(&built);
    assert!(warm > 0, "the heals hold room");
    for k in 2..100 {
        round(k, &mut built);
        assert_eq!(room(&built), warm, "round {k}: the room");
    }
}
