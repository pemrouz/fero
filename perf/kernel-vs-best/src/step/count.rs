//! `count`: one side of the bench alone for cachegrind, a step of the
//! bench's own split from it (`step.rs`). The `rowless` sides run the
//! kernel's on a group that keeps no rows (spec/SURFACE.md 5.18), its asks
//! guardless whole-row sets: such a group takes no guard.

use std::hint::black_box;

use kernel::Group;

use super::{best_round, kernel_round, Asks, BestSide, Follower, Leader, Shape, STEP, STEPS};

/// One side alone for cachegrind: its store of `rows` rows made and one
/// untimed round run, then `steps` steps more. Two runs that differ only in `steps` give
/// the counts of the steps between them. The client makes and hears each
/// step's asks there too, so `kernel-client` and `best-client` run the
/// same round, then only the client's part of `steps` steps more: its asks
/// made, and the last step's answers heard again. A side's count less its
/// client's is the step's alone. `follower` and `follower-leader` run
/// PK4's frame at `writers` writers: a leader and its follower through one
/// untimed round, then `steps` steps more, where only `follower` has the
/// follower apply each step's batch from its bytes and take; so
/// `follower`'s count less `follower-leader`'s is the follower's alone.
/// `rowless`, `rowless-follower` and `rowless-follower-leader` are
/// `kernel`, `follower` and `follower-leader` on groups that keep no rows.
/// With `names` above 0, the kernel's sides are the lock side
/// ([`super::KernelClient`]), and each says how many fences its table holds.
pub(crate) fn count(a: &Asks, side: &str, writers: u64, steps: usize, rows: u32, names: u32) {
    assert!(steps <= STEPS, "at most {STEPS} steps");
    let fences = |g: &Group| {
        let mut n = 0u64;
        g.fences(&mut |_, _, _, _| n += 1);
        println!("count: {names} names, {n} fences");
    };
    // A rowless side is the kernel's side of the same name on groups that
    // keep no rows; such a group takes no lock, and any other is no side.
    let (keep, plain) = match side.strip_prefix("rowless") {
        Some("") if names == 0 => (false, "kernel"),
        Some(rest) if names == 0 && rest.starts_with("-follower") => (false, &rest[1..]),
        Some(_) => (true, ""),
        None => (true, side),
    };
    match plain {
        "kernel" | "kernel-client" => {
            let (mut l, mut cl) = Leader::new_as(writers, rows, Shape::Whole, keep, |_| {});
            (cl.names, l.locks) = (names, names > 0);
            kernel_round(&mut l, &mut cl, a, STEPS);
            if plain == "kernel" {
                kernel_round(&mut l, &mut cl, a, steps);
            } else {
                let last = (STEPS - 1) * STEP;
                for k in 0..steps {
                    cl.make(a, k * STEP, STEP);
                    cl.hear(a, last, black_box(&l.answers));
                }
            }
            println!("count: {side} with {writers} writers, {steps} steps after a round, {} asks taken", l.taken);
            fences(&l.g);
        }
        "best" | "best-client" if names == 0 => {
            let (mut b, mut cl) = BestSide::new(rows, Shape::Whole, false, |_| {});
            best_round(&mut b, &mut cl, a, STEPS);
            if side == "best" {
                best_round(&mut b, &mut cl, a, steps);
            } else {
                let last = (STEPS - 1) * STEP;
                for k in 0..steps {
                    cl.make(a, k * STEP);
                    cl.hear(a, last, black_box(&b.v.answers));
                }
            }
            println!("count: {side}, {steps} steps after a round, {} asks taken", b.taken);
        }
        "follower" | "follower-leader" => {
            let mut kf = Follower::new(keep);
            let (mut l, mut cl) = Leader::new_as(writers, rows, Shape::Whole, keep, |l| {
                kf.follow(l);
            });
            (cl.names, l.locks) = (names, names > 0);
            let mut part = [0u64; 8];
            for k in 0..STEPS + steps {
                let from = (k % STEPS) * STEP;
                cl.make(a, from, STEP);
                l.step(&cl.src, &cl.spans, from, &mut part);
                cl.hear(a, from, &l.answers);
                if k < STEPS || plain == "follower" {
                    black_box(kf.follow(&l));
                }
            }
            println!("count: {side} with {writers} writers, {steps} steps after a round, {} asks taken", l.taken);
            fences(&l.g);
        }
        _ => panic!(
            "count: the side is kernel, kernel-client, best, best-client, follower, follower-leader, rowless, \
             rowless-follower or rowless-follower-leader, not {side}, and best's and a rowless one's take no names"
        ),
    }
}
