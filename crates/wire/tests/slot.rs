//! A partition's slot (SHAPES 2): FNV-1a 64, masked. The plain model's own
//! slot is checked against this one in the simulator's tests
//! (`crates/sim/tests/slot.rs`), where both can be named.

use wire::num::put_varint;
use wire::slot::{fnv1a64, part_group, slot_group, slot_of, SLOTS, SLOT_MASK};

#[test]
fn fnv1a64_gives_its_published_values() {
    // The empty input gives the start; "a" and "foobar" are FNV's own
    // published test values.
    assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
}

#[test]
fn the_pages_check_values_hold() {
    let cafe = "caf\u{e9}".as_bytes();
    assert_eq!(cafe, [0x63, 0x61, 0x66, 0xc3, 0xa9]);
    assert_eq!(fnv1a64(cafe), 0x48e8_823a_cfa4_0d89);
    assert_eq!(slot_of(cafe, SLOT_MASK), 3465);
    let mut n = Vec::new();
    put_varint(&mut n, 300);
    assert_eq!(n, [0xac, 0x02]);
    assert_eq!(fnv1a64(&n), 0x0986_5e07_b60c_288b);
    assert_eq!(slot_of(&n, SLOT_MASK), 2187);
}

#[test]
fn a_slot_is_the_hash_masked_by_a_power_of_two_count() {
    assert_eq!((SLOTS, SLOT_MASK), (4096, 0x0fff));
    let mut seen = vec![0u32; usize::from(SLOTS)];
    for i in 0u32..100_000 {
        let p = format!("p{i}");
        let h = fnv1a64(p.as_bytes());
        let slot = slot_of(p.as_bytes(), SLOT_MASK);
        assert_eq!(u64::from(slot), h & 0x0fff);
        assert_eq!(slot_of(p.as_bytes(), 1), slot & 1);
        assert_eq!(slot_of(p.as_bytes(), 0), 0);
        seen[usize::from(slot)] += 1;
    }
    // Every slot is reached by 100,000 names, so none is left out.
    assert!(seen.iter().all(|&n| n > 0));
}

#[test]
fn a_resource_s_two_groups_split_its_slots_in_half() {
    assert_eq!([0, 2047, 2048, 4095].map(slot_group), [0, 0, 1, 1]);
    // The page's `café` sits in slot 3,465.
    assert_eq!(part_group("caf\u{e9}".as_bytes()), 1);
}
