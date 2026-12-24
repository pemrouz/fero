//! The runs' slot is SHAPES's slot. The runs beside the plain model route a
//! partition by the low bit of FNV-1a 64 over its bytes (`words::slot_of`,
//! with 2 slots); SHAPES 2 gives every client FNV-1a 64 over the partition
//! step's payload, masked by a power-of-two count, which `wire` holds. So
//! with the mask 1 the two must agree on every partition.

use sim::words::slot_of as low_bit;
use wire::slot::slot_of;

/// Every partition of no, one and two bytes, and texts of 1 to 40 bytes from
/// a fixed xorshift, so every run checks the same ones.
fn partitions() -> Vec<Vec<u8>> {
    let mut ps = vec![Vec::new()];
    for a in 0..=255u8 {
        ps.push(vec![a]);
        for b in 0..=255u8 {
            ps.push(vec![a, b]);
        }
    }
    let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
    for _ in 0..20_000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let len = 1 + x % 40;
        ps.push((0..len).map(|i| (x >> (i % 8 * 8)).to_le_bytes()[0] ^ u8::try_from(i).unwrap()).collect());
    }
    ps
}

#[test]
fn the_runs_slot_is_wires_with_two_slots() {
    let ps = partitions();
    assert!(ps.len() > 80_000);
    let mut per_slot = [0u32; 2];
    for p in &ps {
        let slot = low_bit(p);
        assert_eq!(slot, u32::from(slot_of(p, 1)), "partition {p:02x?}");
        per_slot[usize::try_from(slot).unwrap()] += 1;
    }
    // Both slots are reached, so the check is not one-sided.
    assert!(per_slot.iter().all(|&n| n > 10_000), "{per_slot:?}");
}
