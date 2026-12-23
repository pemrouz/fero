//! Founding's opener and checks take no heap room (spec/HEAL.md 2.3, "As
//! built in the kernel"). The opener steps once an answer or a tick, and
//! the born check runs once a frame for a group the server does not hold,
//! so neither may make a heap call; the seed's index holds a list a row,
//! and the entries write into the buffer they are given.
//!
//! Two checks stand in for watching the heap calls (`scan::heap` says why):
//! - the code in `src/found.rs`, but what a founding runs once, and the
//!   opener's struct name no word that makes or gives back a heap block;
//! - with the `tally` feature, the seed's index holds a row's 16 bytes and
//!   at most twice that, as a list that doubles does, and none for no
//!   seed.

extern crate alloc;

use scan::heap::Source;

mod founds;

#[test]
fn the_opener_and_the_checks_name_no_heap_word() {
    let found = Source::of(env!("CARGO_MANIFEST_DIR"), "found.rs");
    found.none_but(
        &[
            ("-> Seed<'a> {", "no seed: an empty list makes no block"),
            ("-> Result<Seed<'a>, Bad> {", "the seed's index, made once a founding"),
            ("pub fn runs(", "the table's runs, once a founding"),
            ("pub fn check(", "a founding read whole, once an open"),
            ("pub fn first_entry(", "an entry of the founding, written once"),
            ("fn system(", "the same"),
            ("pub fn opening(", "the same"),
        ],
        &[],
    );
    assert!(!found.item("pub struct Opener {").contains("Vec"), "the opener holds a list");
}

/// With the tally: the seed's index holds a row's 16 bytes (its slot, its
/// length and where it starts), and at most twice that a row as its list
/// doubles; no seed, none.
#[cfg(feature = "tally")]
#[test]
fn the_seeds_index_holds_a_list_a_row() {
    use founds::Rows;
    use kernel::found::Seed;

    assert_eq!(Seed::none().room(), 0, "no seed holds no room");
    for n in [1u64, 2, 100, 4_096, 4_097, 10_000] {
        let rows = Rows::of(&(0..n).collect::<Vec<u64>>());
        let room = rows.seed().room();
        assert!(room >= n * 16, "{n} rows: {room} bytes, below a row's 16");
        assert!(room <= n.max(4) * 32, "{n} rows: {room} bytes, past twice a row's 16");
    }
}
