//! The home records' lookups take no heap room, and a warm table's apply
//! of a record the same size as the last makes no heap call (spec/HEAL.md
//! 2.2). A lookup may run once a frame or an ask, so each must be an index
//! into a list with no heap call; the apply runs once a home-log record,
//! and a record like the last one must fit the room the last one left.
//!
//! Two checks stand in for watching the heap calls (`scan::heap` says why):
//! - the code in `src/home.rs`, but an apply's, names no word that makes
//!   or gives back a heap block;
//! - with the `tally` feature, a warm table of 1,000 groups fed rounds of
//!   every record it keeps, each the same size as the round before's,
//!   holds the same room (`Home::room`, `Own::room`) through 100 rounds.

extern crate alloc;

use scan::heap::Source;

mod homes;

#[test]
fn a_lookup_names_no_heap_word() {
    let applies = "a record's apply, which the room check below watches";
    Source::of(env!("CARGO_MANIFEST_DIR"), "home.rs").none_but(
        &[
            ("pub address: String,", "a machine's address, held in its row"),
            ("pub reason: String,", "a group's reason, held in the table"),
            ("-> Own {", "made once"),
            ("pub fn apply(", applies),
            ("fn keep(", applies),
            ("fn take_members(", applies),
            ("fn group(&mut self", applies),
            ("fn prefer(", applies),
            ("fn take(", applies),
            ("fn cap_of(", "the room a text holds, for the tally"),
        ],
        &[],
    );
}

/// With the tally: a table of a resource with 16 runs or fewer keeps no
/// list of each slot's group, 8 KiB that would be most of its room, and
/// one past 16 runs keeps it.
#[cfg(feature = "tally")]
#[test]
fn a_small_table_keeps_no_slot_list() {
    use homes::{even_slots, founding, members, settings, version, A, B, C, D, E};
    use kernel::home::Home;

    let table = |groups: u16| {
        let mut h = Home::new();
        let five = [(A, "a:1", false), (B, "b:1", false), (C, "c:1", false), (D, "d:1", false), (E, "e:1", false)];
        h.apply(1, &members(&five)).unwrap();
        h.apply(1, &settings(1, 1, None)).unwrap();
        h.apply(1, &even_slots(groups)).unwrap();
        h.apply(1, &version(1)).unwrap();
        for g in 0..groups {
            h.apply(1, &founding(g, &[A], &[A])).unwrap();
        }
        h.room()
    };
    let (two, sixteen, seventeen) = (table(2), table(16), table(17));
    assert!(two < 8_192, "two groups: {two} bytes, the list's 8 KiB not kept");
    assert!(sixteen < 8_192, "sixteen groups: {sixteen} bytes, the list's 8 KiB not kept");
    assert!(seventeen > sixteen + 8_192, "seventeen groups: {seventeen} bytes, the list kept");
}

/// With the tally: a warm table's room stays put through rounds of every
/// record it keeps, each round's records the same size as the last's: a
/// lead hint of each group, then an update whose placement drops the
/// hinted machine, so a pick is made again each round, two of each by
/// turns; a members record, the settings, the slot table, the version and
/// a recover of the home group; and a group's own records beside it.
#[cfg(feature = "tally")]
#[test]
fn a_warm_table_takes_no_room_on_a_record_like_the_last() {
    use homes::{
        even_slots, first_placement, fold, founding, hint, members, placement, recover, settings, settings_taken,
        update, version, version_taken, A, B, C, D, E,
    };
    use kernel::home::{Home, Own};

    let groups: u16 = 1_000;
    let mut h = Home::new();
    let mut o = Own::new(0);
    let five = |gone: bool| {
        members(&[(A, "a:1", false), (B, "b:1", gone), (C, "c:1", false), (D, "d:1", false), (E, "e:1", false)])
    };
    h.apply(1, &five(false)).unwrap();
    h.apply(1, &settings(1, 1, None)).unwrap();
    h.apply(1, &even_slots(groups)).unwrap();
    h.apply(1, &version(1)).unwrap();
    for g in 0..groups {
        h.apply(1, &founding(g, &[A], &[A])).unwrap();
    }
    for g in 0..groups {
        h.apply(2, &first_placement(g, 0, &[C, B, A])).unwrap();
    }
    let round = |h: &mut Home, o: &mut Own, k: u64| {
        let index = 3 + k;
        let even = k.is_multiple_of(2);
        let (voters, leader, place): (&[u64], u64, &[u64]) =
            if even { (&[A, B, C], A, &[A, B, C]) } else { (&[A, B, D], B, &[A, B, D]) };
        for g in 0..groups {
            h.apply(index, &hint(g, 0, if even { D } else { C })).unwrap();
            h.apply(index, &update(g, 0, voters, &[E], leader, place, index)).unwrap();
        }
        h.apply(index, &five(!even)).unwrap();
        h.apply(index, &settings(k, 2, if even { Some("a roll") } else { Some("a ro11") })).unwrap();
        h.apply(index, &even_slots(groups)).unwrap();
        h.apply(index, &version(2)).unwrap();
        h.apply(index, &recover(0, index, &[A])).unwrap();
        o.apply(index, &placement(&[C, A, B])).unwrap();
        o.apply(index, &settings_taken(k)).unwrap();
        o.apply(index, &version_taken(2)).unwrap();
        o.apply(index, &fold(4, k)).unwrap();
        o.apply(index, &recover(0, index, &[A, B])).unwrap();
    };
    round(&mut h, &mut o, 0);
    round(&mut h, &mut o, 1);
    let room = (h.room(), o.room());
    assert!(room.0 > 0, "the table holds room");
    for k in 2..100 {
        round(&mut h, &mut o, k);
        assert_eq!((h.room(), o.room()), room, "round {k}: the table's room and the group's own");
    }
    assert_eq!(h.groups().count(), usize::from(groups), "no record made again");
    // Each group's pick made again, of A, but the home group's: round 0's
    // hint named D outside its placement, so its update kept D, and round
    // 0's recover raised its incarnation above every later update's.
    assert_eq!(h.prefers(A), u32::from(groups) - 1, "each group's pick made again, of A");
    assert_eq!(h.preferred(0), D, "the home group keeps round 0's hint");
}
