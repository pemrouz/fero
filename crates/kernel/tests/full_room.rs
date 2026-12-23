//! A full disk's door takes no heap room (spec/HEAL.md 2.11; step G3's
//! kernel half and its speed). The door sits on every group's write path
//! (the kernel's DESIGN 5.6, PK1): while space is not short it is one read
//! of the group's flag, which `tests/alloc.rs` already runs through in its
//! steady records (`judge.rs` and `hand.rs` are in its scan); while short,
//! a refusal must make no heap block either, since a writer whose disk is
//! full asks again and again.
//!
//! Two checks stand in for watching the heap calls (`scan::heap` says why):
//! - the code of `src/full.rs` names no word that makes or gives back a
//!   heap block, but the one push of a refusal's answer into [`Effects`]'s
//!   answers, a list that keeps its room, which the second check watches;
//! - with the `tally` feature, one group told short, through 100 rounds of
//!   whole-row sets refused, batches with a set refused whole, field sets
//!   refused and ops refused, holds the same room, its own
//!   (`Group::room`) and its effects' answers, and so after a remove
//!   taken while short. The table's full time and healing's reads are
//!   held by `tests/members_room.rs` and `tests/heal_room.rs`, which scan
//!   the bodies they sit in. Run as the kernel's alloc test is:
//!   `cargo test --release -p kernel --features switch,tally --test full_room`.

extern crate alloc;

use scan::heap::Source;

mod common;
mod fulls;
// `heals` loads the draws file itself, for the files that take no
// `common`; this one takes both.
#[allow(clippy::duplicate_mod)]
mod heals;

/// The one heap word `src/full.rs` names: a refusal's answer, pushed into
/// the effects' answers.
const ANSWER: &str = "fx.answers.push(answer(ask, DISK_FULL, None, None, false));";

#[test]
fn a_full_disk_s_code_names_no_heap_word() {
    let full = Source::of(env!("CARGO_MANIFEST_DIR"), "full.rs");
    full.none_but(&[], &[(ANSWER, "a list that keeps its room, which the room check below watches")]);
    assert!(full.item("fn refused(").contains(ANSWER), "the push is the refusal's");
}

/// With the tally: one group told short, the same asks each round (a
/// writer whose disk is full asks again with the same numbers), holds the
/// same room through 100 rounds after its first.
#[cfg(feature = "tally")]
#[test]
fn a_short_group_s_refusals_take_no_room() {
    use fulls::{It, DISK_FULL, J};

    let room = |j: &J| {
        let cap = |n: usize| u64::try_from(n).unwrap();
        j.g.room().steady() + cap(j.fx.answers.capacity()) * cap(size_of::<kernel::Answer>())
    };
    let mut j = J::new();
    // Rows there before the disk fills: `o` an object, `a` an int.
    j.ask(&It::Merge("o", "f", 1));
    j.ask(&It::Set("a", 1));
    j.through();
    j.short(fulls::Level::Short);
    let sets = [It::Set("a", 2), It::Field("o", "f", 3), It::Add("o", "f", 1), It::Ttl("a", 4, 60_000)];
    let mut held = None;
    for round in 0..=100u64 {
        // The data writes, each refused `disk-full` at once, numbered past
        // the stream's mark each round the same.
        for (n, it) in (j.next..).zip(&sets) {
            let now = j.ask_as(it, n);
            assert_eq!(fulls::codes(&now), [DISK_FULL], "round {round}: {it:?} is refused");
        }
        // A batch with one set, refused whole.
        let number = j.next;
        let (_, now) = j.batch(&[It::Remove("a"), It::Set("b", 5)]);
        j.next = number;
        assert_eq!(fulls::codes(&now), [DISK_FULL], "round {round}: the batch is refused whole");
        assert_eq!(j.records(), 0, "round {round}: nothing refused leaves a record");
        if round == 0 {
            held = Some(room(&j));
        } else {
            assert_eq!(Some(room(&j)), held, "round {round}: the refusals took no room");
        }
    }
    // A remove of a row not there is taken while short, and a refusal
    // after it takes no room either.
    let (_, now) = j.ask(&It::Remove("gone"));
    assert!(fulls::codes(&now).iter().all(|&c| c != DISK_FULL), "a remove is taken while short: {now:?}");
    let before = room(&j);
    let n = j.next;
    for it in &sets {
        let now = j.ask_as(it, n);
        assert_eq!(fulls::codes(&now), [DISK_FULL]);
    }
    assert_eq!(room(&j), before, "a refusal after a taken remove takes no room");
}
