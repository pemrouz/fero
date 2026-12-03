//! The world's slot is SHAPES's slot. The leader-path world routes a
//! partition by the low bit of FNV-1a 64 over its bytes (`lead::slot_of`,
//! with 2 slots); SHAPES 2 gives every client FNV-1a 64 over the partition
//! step's payload, masked by a power-of-two count, which `wire` holds. So
//! with the mask 1 the two must agree on every partition: the world's own
//! names, and many others.

use sim::lead::slot_of as world_slot;
use sim::lead_client::fixed_keys;
use wire::slot::slot_of;

/// Every partition of no, one and two bytes; the world's fixed partitions
/// and the names it makes for new rows (`n<who>x<count>`); and texts of 1 to
/// 40 bytes from a fixed xorshift, so every run checks the same ones.
fn partitions() -> Vec<Vec<u8>> {
    let mut ps = vec![Vec::new()];
    for a in 0..=255u8 {
        ps.push(vec![a]);
        for b in 0..=255u8 {
            ps.push(vec![a, b]);
        }
    }
    for group in 0..2 {
        ps.extend(fixed_keys(group).into_iter().map(|k| k.partition));
    }
    for who in 0..16 {
        for made in 0..256 {
            ps.push(format!("n{who}x{made}").into_bytes());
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
fn the_worlds_slot_is_wires_with_two_slots() {
    let ps = partitions();
    assert!(ps.len() > 80_000);
    let mut per_slot = [0u32; 2];
    for p in &ps {
        let world = world_slot(p);
        assert_eq!(world, u32::from(slot_of(p, 1)), "partition {p:02x?}");
        per_slot[usize::try_from(world).unwrap()] += 1;
    }
    // Both slots are reached, so the check is not one-sided.
    assert!(per_slot.iter().all(|&n| n > 10_000), "{per_slot:?}");
}
