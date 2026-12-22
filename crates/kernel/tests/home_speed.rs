//! The home records' timed reading (spec/HEAL.md 2.2; step G5's kernel
//! half: the apply runs once a home-log record, a lookup may run once a
//! frame or an ask). A reading, never a bar: every number it prints is
//! provisional until the quiet machine reads it.
//!
//! Tables of 2, 16, 1,000 and 100,000 groups: 2 is a resource as slice 1
//! makes it, 16 the most runs whose slot lookup searches the runs (above
//! 16 a table keeps a list a slot). A resource has at most 4,096 groups
//! (each holds a slot), so 100,000 is 25 tables of 4,000, one a resource,
//! as one thread would hold them; the cases go round every group of every
//! table, so the reading pays for the room 100,000 records take. Each
//! group is founded, then given a first placement of A, B and C, so the
//! picks are spread. The cases, each 1,000,000 inputs, are printed in
//! nanoseconds an input:
//! - `update`: a leader's update of each group in turn, its `at` one more
//!   each round, by turns one of placement A, B, C (voters A, B, C, leader
//!   A) and one of D, E, B (voters B, D, E, leader D), so each round's
//!   placement leaves out the head the last round's picked: every group
//!   whose preferred member is A, C or D picks again, two in three of the
//!   updates in each round after the first (B, named by both, stays). The
//!   line after it prints the share that picked again;
//! - `hint`: a lead hint of each group in turn, C and D by turns, so each
//!   moves the preferred member and two counts;
//! - `members`: the members record of five machines, taken whole, two of
//!   the same size by turns, so each is a change;
//! - `members=`: the same members record again, which changes nothing;
//! - `record`, `preferred`, `group_of`: a group's record, its preferred
//!   member, a slot's group, looked up.
//!
//! The yardsticks. For an apply, `wire`'s read of the same records, each
//! update's `at` written the same way. A lookup has no read to stand
//! beside it, so its yardstick is the floor of a lookup: one index into a
//! plain list, a word a group for `record` and `preferred` (a group's
//! record is wider than a word, so at 100,000 groups the table misses the
//! cache more often than the list), and a group number a slot for
//! `group_of` (the form a table above 16 runs keeps, so at 2 and 16 groups
//! the ratio is the runs' search against it). Each run of a case is timed
//! right after a run of its yardstick, so a swing of the shared box moves
//! both, and the line prints the median of 5 of each and the median of the
//! 5 ratios. Before the 5, the case and the yardstick run in turn until
//! the case's time holds within 5 % from one run to the next (at most 30
//! runs). The loops do no division: the group and the record come from
//! counters; the inputs go through `black_box`, so none is worked out
//! ahead.
//!
//! Beside each time, the room the case grew (`Home::room`), the stand-in
//! for a heap call that tests/home_room.rs explains; it reads 0 when built
//! with the `tally` feature, and is not counted without it. With `tally`
//! each size's last line is a table's room, the first table's.
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p kernel --features tally --test home_speed -- --ignored --nocapture`.

#![allow(clippy::print_stdout)]

extern crate alloc;

mod homes;

use core::hint::black_box;
use std::time::Instant;

use homes::{even_slots, first_placement, founding, hint, members, settings, update, version, A, B, C, D, E};
use kernel::home::{moved, Applied, Home};
use wire::Reader;

const INPUTS: u32 = 1_000_000;

/// The tables of one size, and the records the cases apply.
struct Tables {
    homes: Vec<Home>,
    /// Groups a table.
    per: u16,
    /// Each group's two updates, by table then group, then its round.
    updates: Vec<[Vec<u8>; 2]>,
    /// Each group's two hints, by table then group.
    hints: Vec<[Vec<u8>; 2]>,
    /// The members record.
    members: Vec<u8>,
    /// A second members record, the same size, one machine's mark moved.
    twin: Vec<u8>,
    /// The next round: every group's next update's entry and `at`.
    round: u64,
    /// Each group's next hint, as the last hint case left it.
    hinted: u32,
    /// The lookups' floor: a word a group, by table then group.
    words: Vec<Vec<u64>>,
    /// The slot lookup's floor: a group number a slot, a list a table.
    slots: Vec<Vec<u16>>,
    /// Updates applied, and how many of them picked again.
    updated: u64,
    picked: u64,
}

/// `groups` groups, as tables of at most 4,000: each founded and placed.
fn tables(groups: u32) -> Tables {
    let per = u16::try_from(groups.min(4_000)).unwrap();
    let count = groups / u32::from(per);
    let mut homes = Vec::new();
    let mut updates = Vec::new();
    let mut hints = Vec::new();
    for _ in 0..count {
        let mut h = Home::new();
        h.apply(1, &members(&[(A, "a:1", false)])).unwrap();
        h.apply(1, &settings(1, 1, None)).unwrap();
        h.apply(1, &even_slots(per)).unwrap();
        h.apply(1, &version(1)).unwrap();
        for g in 0..per {
            h.apply(1, &founding(g, &[A], &[A])).unwrap();
        }
        for g in 0..per {
            h.apply(2, &first_placement(g, 0, &[C, B, A])).unwrap();
            updates.push([
                update(g, 0, &[A, B, C], &[], A, &[A, B, C], 1),
                update(g, 0, &[B, D, E], &[], D, &[D, E, B], 1),
            ]);
            hints.push([hint(g, 0, C), hint(g, 0, D)]);
        }
        homes.push(h);
    }
    let five =
        |gone| members(&[(A, "a:1", false), (B, "b:1", false), (C, "c:1", gone), (D, "d:1", false), (E, "e:1", false)]);
    let words = homes.iter().map(|_| (0..u64::from(per)).collect()).collect();
    let share = 4_096 / u32::from(per);
    let slots = homes
        .iter()
        .map(|_| (0..4_096u32).map(|s| u16::try_from((s / share).min(u32::from(per) - 1)).unwrap()).collect())
        .collect();
    // The first round is above the placements' entry, 2.
    Tables {
        homes,
        per,
        updates,
        hints,
        members: five(true),
        twin: five(false),
        round: 3,
        hinted: 0,
        words,
        slots,
        updated: 0,
        picked: 0,
    }
}

#[cfg(feature = "tally")]
fn room(t: &Tables) -> u64 {
    t.homes.iter().map(Home::room).sum()
}

#[cfg(not(feature = "tally"))]
fn room(_: &Tables) -> u64 {
    0
}

/// A case: it runs on warm tables and gives the count of its inputs.
type Case = fn(&mut Tables) -> u32;

/// Tenths of a nanosecond an input.
fn tenths(start: Instant, inputs: u32) -> u128 {
    start.elapsed().as_nanos() * 10 / u128::from(inputs)
}

/// Tenths as a number with one place.
fn shown(tenths: u128) -> String {
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// The median of a list.
fn median(mut v: Vec<u128>) -> u128 {
    v.sort_unstable();
    v[v.len() / 2]
}

/// Writes `at` into an update's last eight bytes, where its `at` is.
#[inline]
fn stamp(record: &mut [u8], at: u64) {
    let n = record.len();
    record[n - 8..].copy_from_slice(&at.to_le_bytes());
}

/// Goes round every group of every table, `INPUTS` times in all, calling
/// `each` with the table, the group, the group's place in the lists and
/// the round. No division: three counters.
#[inline]
fn round_all(t: &mut Tables, mut each: impl FnMut(&mut Tables, u32, u16, u32, u64)) -> u32 {
    let (mut home, mut group, mut k) = (0u32, 0u16, 0u32);
    let tables = u32::try_from(t.homes.len()).unwrap();
    for _ in 0..INPUTS {
        let round = t.round;
        each(t, home, group, k, round);
        group += 1;
        k += 1;
        if group == t.per {
            group = 0;
            home += 1;
            if home == tables {
                home = 0;
                k = 0;
                t.round += 1;
            }
        }
    }
    INPUTS
}

fn ix(n: u32) -> usize {
    usize::try_from(n).unwrap()
}

fn update_case(t: &mut Tables) -> u32 {
    let (mut updated, mut picked) = (0, 0);
    let inputs = round_all(t, |t, home, _, k, round| {
        let r = &mut t.updates[ix(k)][ix(u32::from(round & 1 == 1))];
        stamp(r, round);
        let m = black_box(t.homes[ix(home)].apply(round, black_box(r)).unwrap());
        updated += 1;
        if let Applied::Group { moved, .. } = m {
            picked += u64::from(moved & moved::PREFERRED != 0);
        }
    });
    t.updated += updated;
    t.picked += picked;
    inputs
}

fn hint_case(t: &mut Tables) -> u32 {
    let last = u32::from(t.per) * u32::try_from(t.homes.len()).unwrap() - 1;
    round_all(t, |t, home, _, k, _| {
        let r = &t.hints[ix(k)][ix(t.hinted & 1)];
        let index = t.homes[ix(home)].index();
        black_box(t.homes[ix(home)].apply(index, black_box(r)).unwrap());
        if k == last {
            t.hinted += 1;
        }
    })
}

fn members_case(t: &mut Tables) -> u32 {
    let index = t.homes[0].index();
    for k in 0..INPUTS {
        let r = if k & 1 == 0 { &t.members } else { &t.twin };
        black_box(t.homes[0].apply(index, black_box(r)).unwrap());
    }
    INPUTS
}

fn members_again_case(t: &mut Tables) -> u32 {
    let index = t.homes[0].index();
    for _ in 0..INPUTS {
        black_box(t.homes[0].apply(index, black_box(&t.members)).unwrap());
    }
    INPUTS
}

fn record_case(t: &mut Tables) -> u32 {
    round_all(t, |t, home, group, _, _| {
        black_box(t.homes[ix(home)].record(black_box(group)));
    })
}

fn preferred_case(t: &mut Tables) -> u32 {
    round_all(t, |t, home, group, _, _| {
        black_box(t.homes[ix(home)].preferred(black_box(group)));
    })
}

fn group_of_case(t: &mut Tables) -> u32 {
    let mut slot = 0u16;
    round_all(t, |t, home, _, _, _| {
        slot = if slot == 4_095 { 0 } else { slot + 1 };
        black_box(t.homes[ix(home)].group_of(black_box(slot)));
    })
}

/// Which yardstick a case reads: for an apply, `wire`'s read of the
/// case's own records; for a lookup, a plain list's index.
#[derive(Clone, Copy)]
enum Yard {
    Updates,
    Hints,
    Members,
    MembersAgain,
    Words,
    Slots,
}

/// The yardstick, `INPUTS` of it, in tenths of a nanosecond an input: the
/// case's records read by `wire`, each update's `at` written as the case
/// writes it; or a word a group, or a slot's group, read from a plain
/// list in the case's order.
fn yard(t: &mut Tables, which: Yard) -> u128 {
    let start = Instant::now();
    match which {
        Yard::Members => {
            for k in 0..INPUTS {
                let r = if k & 1 == 0 { &t.members } else { &t.twin };
                black_box(Reader::new(black_box(r)).system_record().unwrap());
            }
        }
        Yard::MembersAgain => {
            for _ in 0..INPUTS {
                black_box(Reader::new(black_box(&t.members)).system_record().unwrap());
            }
        }
        Yard::Words => {
            round_all(t, |t, home, group, _, _| {
                black_box(t.words[ix(home)][usize::from(black_box(group))]);
            });
        }
        Yard::Slots => {
            let mut slot = 0u16;
            round_all(t, |t, home, _, _, _| {
                slot = if slot == 4_095 { 0 } else { slot + 1 };
                black_box(t.slots[ix(home)][usize::from(black_box(slot))]);
            });
        }
        // Its rounds count on, so the next update's `at` stays above each
        // record's.
        Yard::Updates => {
            round_all(t, |t, _, _, k, round| {
                let r = &mut t.updates[ix(k)][ix(u32::from(round & 1 == 1))];
                stamp(r, round);
                black_box(Reader::new(black_box(r)).system_record().unwrap());
            });
        }
        Yard::Hints => {
            round_all(t, |t, _, _, k, _| {
                let r = &t.hints[ix(k)][ix(t.hinted & 1)];
                black_box(Reader::new(black_box(r)).system_record().unwrap());
            });
        }
    }
    tenths(start, INPUTS)
}

/// What one case read: its median time, the yardstick's median beside it,
/// the median of the runs' ratios in hundredths, the warm runs it took and
/// the room the timed runs grew.
struct Read {
    case: u128,
    yard: u128,
    ratio: u128,
    warmed: u32,
    grew: u64,
}

/// `case` on warm tables: runs of it and of the yardstick in turn until
/// the case holds within 5 %, then 5 timed pairs.
fn time(t: &mut Tables, case: Case, which: Yard) -> Read {
    let run = |t: &mut Tables| {
        let start = Instant::now();
        let inputs = case(t);
        tenths(start, inputs)
    };
    let mut last = u128::MAX;
    let mut warmed = 0;
    while warmed < 30 {
        black_box(yard(t, which));
        let took = run(t);
        warmed += 1;
        if warmed >= 3 && took.abs_diff(last) * 20 <= last {
            break;
        }
        last = took;
    }
    let before = room(t);
    let (mut cases, mut yards, mut ratios) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..5 {
        let y = yard(t, which).max(1);
        let took = run(t);
        cases.push(took);
        yards.push(y);
        ratios.push(took * 100 / y);
    }
    let grew = room(t) - before;
    Read { case: median(cases), yard: median(yards), ratio: median(ratios), warmed, grew }
}

#[test]
#[ignore = "a timed reading: run alone, see the file's head"]
fn speed() {
    let cases: [(&str, Case, Yard); 7] = [
        ("update", update_case, Yard::Updates),
        ("hint", hint_case, Yard::Hints),
        ("members", members_case, Yard::Members),
        ("members=", members_again_case, Yard::MembersAgain),
        ("record", record_case, Yard::Words),
        ("preferred", preferred_case, Yard::Words),
        ("group_of", group_of_case, Yard::Slots),
    ];
    for groups in [2, 16, 1_000, 100_000] {
        let mut t = tables(groups);
        for (name, case, which) in cases {
            let r = time(&mut t, case, which);
            let yard = match which {
                Yard::Words | Yard::Slots => "a list's index",
                _ => "a record read",
            };
            println!(
                "{groups:>7} groups  {name:<9} {:>6} ns an input  {yard} {:>5} ns  {}.{:02} of it  warm runs {:>2}  room grew {}",
                shown(r.case),
                shown(r.yard),
                r.ratio / 100,
                r.ratio % 100,
                r.warmed,
                r.grew
            );
            if matches!(which, Yard::Updates) {
                println!(
                    "{groups:>7} groups  update    picked again {} of {} updates ({} %)",
                    t.picked,
                    t.updated,
                    t.picked * 100 / t.updated.max(1)
                );
            }
        }
        println!("{groups:>7} groups  a table's room {} bytes", t.homes.first().map_or(0, room_one));
    }
}

#[cfg(feature = "tally")]
fn room_one(h: &Home) -> u64 {
    h.room()
}

#[cfg(not(feature = "tally"))]
fn room_one(_: &Home) -> u64 {
    0
}
