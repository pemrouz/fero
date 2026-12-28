//! The recover command's fence and check take no heap room, and a warm
//! caller's buffers keep theirs (spec/HEAL.md 2.15). The fence runs at
//! every Raft frame a copy takes and the check at every resource check, so
//! neither may make a heap call; a recovery runs once an operator's call
//! and grows only its own lists and the caller's.
//!
//! Three checks stand in for watching the heap calls (`scan::heap` says why):
//! - `Fence`, `Frame`, `Check` and every answer and outcome are `Copy`, so
//!   they hold no heap block at all;
//! - the code in `src/recover.rs` names no word that makes or gives back a
//!   heap block, but where a `Recover`, an `Fx` or a `Push` is made, where
//!   an answer's runs join the recovery's list, where a link comes up, and
//!   the pushes into the caller's buffers and the recovery's agreements;
//! - with the `tally` feature, one warm `Fx` through 100 recoveries of
//!   each outcome, and one warm `Push` through 100 rounds of links up,
//!   passed, risen and down, hold the same room (`Fx::room`, `Push::room`).

extern crate alloc;

use scan::heap::Source;

mod recovers;

/// Holds only for a type that owns no heap block.
fn copy<T: Copy>() {}

#[test]
fn the_fence_and_the_check_name_no_heap_word() {
    use kernel::recover::{Check, Counts, Fence, Frame, Log, Lost, Outcome, Run, Taken};
    copy::<Fence>();
    copy::<Frame>();
    copy::<Check>();
    copy::<Run>();
    copy::<Log<'_>>();
    copy::<Taken>();
    copy::<Counts>();
    copy::<Outcome>();
    copy::<Lost>();
    let fx = "into the caller's buffers, which it empties and which keep their room";
    Source::of(env!("CARGO_MANIFEST_DIR"), "recover.rs").none_but(
        &[
            ("-> Fx {", "empty buffers, made once"),
            ("-> Push {", "made once a resource"),
            // `Recover::new`, its head over lines; after `Push`'s, which
            // holds the same text.
            ("pub fn new(", "made once a recovery"),
            ("pub fn up(", "a link that comes up takes its place in the list: the one place it grows"),
        ],
        &[
            ("self.runs.extend_from_slice(log.runs);", "an answer's runs, kept once a voter"),
            ("self.agrees.push(a);", "each voter's agreement, once a recovery"),
            ("fx.config.push(v);", fx),
            ("fx.learners.push(v);", fx),
            ("fx.agree.push(self.agrees[k]);", fx),
            ("fx.lost.push(", fx),
            ("out.push(link);", fx),
        ],
    );
}

/// With the tally: one warm `Fx` through 100 recoveries of each outcome (a
/// restart with a listing, a listing alone, a refusal, none answering), and
/// one warm `Push` through 100 rounds of three links up, passed, the home
/// incarnation risen and a link down and up again, hold the same room.
#[cfg(feature = "tally")]
#[test]
fn warm_buffers_take_no_room_as_they_go() {
    use kernel::recover::{Fx, Outcome, Push, Recover, NEVER};
    use recovers::{copy, E, GROUP, INC, P1, P2, P3, P4, P5, T0};

    let voters = [P1, P2, P3, P4, P5];
    let s3 = copy(P3, 4, 2, &[1, 2]);
    let s5 = copy(P5, 3, 1, &[1, 3, 3]);
    let x = copy(P2, 3, 2, &[1, 2, 3, 3, 3]);
    let mut fx = Fx::new();
    let round = |fx: &mut Fx| {
        for (list, heard, copies, want) in [
            (false, NEVER, &[&s3, &s5, &x][..], Outcome::Restart),
            (true, NEVER, &[&s3, &s5, &x][..], Outcome::Listed),
            (false, T0 + 1, &[&s3][..], Outcome::Refused { voter: P1 }),
            (false, NEVER, &[][..], Outcome::Empty),
        ] {
            let mut r = Recover::new(GROUP, INC, &voters, &[], E, list, T0);
            for c in copies {
                c.answer(&mut r);
            }
            assert_eq!(r.look(T0 + E, &[heard; 5], fx), want);
        }
    };
    round(&mut fx);
    let warm = fx.room();
    for k in 1..=100 {
        round(&mut fx);
        assert_eq!(fx.room(), warm, "the effects' room after round {k}");
    }
    assert!(warm > 0, "the room is read");

    let mut push = Push::new();
    let mut out = Vec::new();
    let links = |push: &mut Push, out: &mut Vec<u32>, home: u64| {
        out.clear();
        for link in [7, 3, 5] {
            push.up(link, home, out);
            push.passed(link, home);
        }
        out.clear();
        push.rose(home + 1, out);
        assert_eq!(out, &[3, 5, 7], "every link checked again");
        push.down(5);
        push.up(5, home + 1, out);
        for link in [3, 5, 7] {
            push.down(link);
        }
    };
    links(&mut push, &mut out, 1);
    let warm = (push.room(), out.capacity());
    for k in 1..=100 {
        links(&mut push, &mut out, 1 + k);
        assert_eq!((push.room(), out.capacity()), warm, "the links' room after round {k}");
    }
    assert!(warm.0 > 0, "the room is read");
}
