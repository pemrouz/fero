//! The table of machines on the hot path takes no heap room (spec/HEAL.md
//! 2.1). A frame's sign of life and a `PING` run once a frame, so each
//! must be a few stores to one row with no heap call.
//!
//! Two checks stand in for watching the heap calls (`scan::heap` says why):
//! - the code in `src/members.rs`, but where a machine is new, comes up or
//!   is listed, names no word that makes or gives back a heap block;
//! - with the `tally` feature, a warm table of 64 machines fed frames,
//!   `PING`s whose flags change, ticks, machines gone and back and links
//!   cut and made again holds the same room, its own and its effects',
//!   through more than 500,000 inputs.
//!
//! With the `tally` feature it also pins the tick's speed by what it does,
//! not by a clock: a tick at rest, before any row could fall due, looks at
//! no row (`Machines::looked`), and a tick past the soonest end walks each
//! row once.

mod machines;

use scan::heap::Source;

#[cfg(feature = "tally")]
use machines::{peer, table, who, EVICT, T0};

#[test]
fn a_frame_and_a_ping_name_no_heap_word() {
    let effects = "into the effects' lists, which the caller empties and which keep their room";
    Source::of(env!("CARGO_MANIFEST_DIR"), "members.rs").none_but(
        &[
            ("address: String,", "a machine's address, held in its row and in `hosts`"),
            ("struct Numbers(", "each row's number by its peer id, shared with Node's drive"),
            ("fn clone(&self) -> Numbers", "a clone of the table, a map of its own"),
            ("fn insert(", "each row's number by its peer id, which only a new machine grows"),
            ("-> Machines {", "made once"),
            ("pub fn up(", "a link that comes up"),
            ("pub fn members(&mut self", "a new record of the machines"),
            ("pub fn listing(", "a directory's listing"),
            ("fn address(", "a machine's new address"),
        ],
        &[("fx.changes.push(", effects), ("fx.dials.push(", effects)],
    );
}

/// Machine `n` of the 64 beside this server, from 1, its root its own.
#[cfg(feature = "tally")]
fn machine(n: u32) -> kernel::members::Who {
    let k = 1 + u8::try_from(n).unwrap();
    who(k, k)
}

/// One round of a warm table's life: every machine gone, then back on a
/// frame, a `PING` whose flags change, its link cut and made again, then
/// 1,000 rounds of frames and ticks. Each round's effects are as many as
/// the one before, so after one round they need no more room.
#[cfg(feature = "tally")]
fn round(t: &mut kernel::members::Machines, fx: &mut kernel::members::Fx, now: &mut u64, flags: u8, machines: u32) {
    *now += EVICT + 1;
    t.tick(*now, fx);
    for n in 1..=machines {
        *now += 1;
        t.frame(n, *now, fx);
        t.ping(n, flags, *now, fx);
        t.down(n, 1_000 + n - 1);
        t.up(1_000 + n - 1, machine(n), *now, fx).unwrap();
    }
    let told = fx.changes.len();
    for _ in 0..1_000 {
        *now += 5;
        for n in 1..=machines {
            t.frame(n, *now, fx);
        }
        t.tick(*now, fx);
    }
    assert_eq!(fx.changes.len(), told, "a frame at rest tells nothing");
    fx.clear();
}

/// With the tally: a tick at rest looks at no row, however many come; a
/// tick past the soonest end looks at each row once, and once all are gone
/// the ticks look at none again.
#[cfg(feature = "tally")]
#[test]
fn a_tick_at_rest_looks_at_no_row() {
    use kernel::members::Change;

    let (mut t, mut fx) = table();
    let machines: u32 = 64;
    for k in 0..machines {
        t.up(1_000 + k, machine(k + 1), T0, &mut fx).unwrap();
    }
    fx.clear();
    let mut now = T0;
    while now < T0 + EVICT {
        now += 5;
        t.tick(now, &mut fx);
    }
    assert_eq!(t.looked(), 0, "ticks at rest, up to evict.after");
    t.tick(now + 1, &mut fx);
    assert_eq!(t.looked(), u64::from(machines), "a tick past evict.after");
    assert_eq!(fx.changes.iter().filter(|c| matches!(c, Change::Gone(_))).count(), 64);
    for _ in 0..100_000 {
        now += 5;
        t.tick(now, &mut fx);
    }
    assert_eq!(t.looked(), u64::from(machines), "ticks once every row is gone");
}

/// With the tally: a warm table's room, its effects' too, stays put.
#[cfg(feature = "tally")]
#[test]
fn a_warm_table_takes_no_room_on_the_hot_path() {
    use kernel::members::{Change, DRAINED, DRAINING, RETIRING};

    let (mut t, mut fx) = table();
    let machines: u32 = 64;
    for k in 0..machines {
        let w = machine(k + 1);
        let n = t.up(1_000 + k, w, T0, &mut fx).unwrap();
        assert_eq!(t.server(peer(w)), Some(n));
    }
    fx.clear();
    // Each round's flags differ from the round before's.
    let flags = [DRAINING, DRAINING | RETIRING, DRAINED, 0];
    let mut now = T0;
    round(&mut t, &mut fx, &mut now, flags[0], machines);
    let room = (t.room(), fx.room());
    for (r, &f) in flags.iter().cycle().skip(1).take(7).enumerate() {
        round(&mut t, &mut fx, &mut now, f, machines);
        assert_eq!((t.room(), fx.room()), room, "round {}: the table's room and its effects'", r + 1);
    }
    assert_eq!(t.count(), machines + 1, "no row made again");
    // The rounds kept every machine alive to the last: a tick past
    // `evict.after` tells each one gone.
    t.tick(now + EVICT + 1, &mut fx);
    assert_eq!(fx.changes.iter().filter(|c| matches!(c, Change::Gone(_))).count(), 64);
}
