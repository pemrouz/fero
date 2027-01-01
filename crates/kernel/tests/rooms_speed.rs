//! What a new row costs more where rows are in groups (spec/GROUPED.md 4,
//! "The costs"). A reading, never a bar.
//!
//! A follower applies a log of 1,000,000 new rows, 64 a batch: the next row
//! of each of 100,000 rooms in turn, 10 times over, so each room's newest
//! place is long out of the processor's caches. The yardstick is the same
//! rows in a resource of plain rows, each key one step of the same text.
//! Printed in nanoseconds a row, with the room their tables take a row when
//! the tally is built.
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p kernel --features tally --test rooms_speed -- --ignored --nocapture`.

#![allow(clippy::print_stdout)]

mod common;
#[path = "common/timing.rs"]
mod timing;

use common::ask::set;
use common::bench::{Bench, Logged};
use kernel::{Entry, Input};
use std::time::Instant;
use timing::{places, shown, tenths, time_alone};
use wire::value::Value;

const ROOMS: u32 = 100_000;
const ROWS: u32 = 10;
const BATCH: u32 = 64;

/// The log of every row's first set, by the key `key` gives it.
fn log(key: impl Fn(u32, u32) -> Vec<String>) -> Vec<Logged> {
    let mut lead = Bench::lead(1);
    lead.door = false;
    let mut from = 0;
    while from < ROOMS * ROWS {
        let asks: Vec<_> = (from..(from + BATCH).min(ROOMS * ROWS))
            .map(|k| {
                let key = key(k % ROOMS, k / ROOMS);
                let key: Vec<&str> = key.iter().map(String::as_str).collect();
                set("", &[], Value::Int(7)).keyed(&key)
            })
            .collect();
        lead.asks(&asks);
        let index = lead.append();
        lead.commit(index);
        lead.apply(index);
        from += BATCH;
    }
    lead.log
}

/// A new follower applies `log`: tenths of a nanosecond a row.
fn run(log: &[Logged], room: &mut u64) -> u128 {
    let mut f = Bench::follower();
    let start = Instant::now();
    for (index, term, data) in log {
        f.g.step(&mut f.c, Input::Apply(Entry { index: *index, term: *term, data }), &mut f.fx);
    }
    let took = tenths(start.elapsed().as_nanos(), ROOMS * ROWS);
    let mut rows = 0;
    f.g.rows(&f.c, &mut |_, _, _| rows += 1);
    assert_eq!(rows, ROOMS * ROWS);
    #[cfg(feature = "tally")]
    {
        *room = f.g.room().share;
    }
    let _ = room;
    took
}

#[test]
#[ignore = "a timed reading: run it alone"]
fn rooms_speed() {
    let rooms = log(|room, row| vec![format!("room-{room:05}"), format!("m{row}")]);
    let plain = log(|room, row| vec![format!("room-{room:05}-m{row}")]);
    let (mut of_rooms, mut of_plain) = (0, 0);
    let r = time_alone((1, 3), || run(&rooms, &mut of_rooms), || run(&plain, &mut of_plain));
    println!(
        "rooms new row: {} ns, plain {} ns, ratio {}; {} bytes of tables more a row",
        shown(r.case),
        shown(r.yard),
        places(r.ratio),
        places(u128::from(of_rooms.saturating_sub(of_plain)) * 100 / u128::from(ROOMS * ROWS)),
    );
}
