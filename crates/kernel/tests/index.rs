//! The key index (DESIGN 2.2; ROWSTORE part 2): 64 tables picked by the
//! hash's top 6 bits, linear probing, backward-shift delete, each table
//! growing alone; and a seeded run against a plain model.

extern crate alloc;

use alloc::collections::BTreeMap;

use kernel::index::{self, sip13, Id, Index, Key, ID_MAX, START, TABLES, TABLE_BITS};
use wire::slot::fnv1a64;

mod common;
use common::draw::Seeded;
use common::panic_text;

/// A key's hash under the tests' fixed key, as the index's own groups
/// in these tests hash.
fn hash(bytes: &[u8]) -> u32 {
    index::hash(&Key::FIXED, bytes)
}

/// A hash in table `t`, whose low bits start its probe at `slot`.
fn h(t: u32, slot: u32) -> u32 {
    (t << 26) | slot
}

/// Adds `id` under `hash`, where `keys` holds each id's key, and the key is
/// `key`. Fails if the key is there already.
fn add(ix: &mut Index, keys: &mut BTreeMap<Id, u64>, hash: u32, key: u64, id: Id) {
    let hole = ix.find(hash, |i| keys[&i] == key).expect_err("the key is new");
    ix.put(hole, id);
    keys.insert(id, key);
}

/// The id of `key`, under `hash`, if the index has it.
fn get(ix: &Index, keys: &BTreeMap<Id, u64>, hash: u32, key: u64) -> Option<Id> {
    ix.find(hash, |i| keys[&i] == key).ok()
}

#[test]
fn a_new_index_has_64_tables_of_8_slots() {
    let ix = Index::new(Key::FIXED);
    assert_eq!((TABLES, START), (64, 8));
    assert_eq!((ix.len(), ix.is_empty()), (0, true));
    for t in 0..TABLES {
        assert_eq!(ix.table(t), (0, 8));
    }
    let hole = ix.find(12345, |_| panic!("an empty table asks about no id"));
    assert!(hole.is_err());
}

#[test]
fn a_key_is_found_set_and_found_again() {
    let mut ix = Index::new(Key::FIXED);
    let mut keys = BTreeMap::new();
    for (n, key) in [b"alpha".as_slice(), b"beta", b"gamma"].into_iter().enumerate() {
        let k = u64::try_from(n).unwrap();
        add(&mut ix, &mut keys, hash(key), k, Id::Row(u32::try_from(n).unwrap() * 7));
    }
    assert_eq!(get(&ix, &keys, hash(b"beta"), 1), Some(Id::Row(7)));
    assert_eq!(get(&ix, &keys, hash(b"delta"), 3), None);
    assert_eq!(ix.len(), 3);
}

/// SipHash with `c` rounds a word and `d` to finish, written apart from
/// the kernel's from the paper (Aumasson and Bernstein, "SipHash: a fast
/// short-input PRF", 2012), so the kernel's can be checked against it.
fn sip(c: u32, d: u32, k: [u64; 2], m: &[u8]) -> u64 {
    fn round(v: &mut [u64; 4]) {
        v[0] = v[0].wrapping_add(v[1]);
        v[2] = v[2].wrapping_add(v[3]);
        v[1] = v[1].rotate_left(13) ^ v[0];
        v[3] = v[3].rotate_left(16) ^ v[2];
        v[0] = v[0].rotate_left(32);
        v[2] = v[2].wrapping_add(v[1]);
        v[0] = v[0].wrapping_add(v[3]);
        v[1] = v[1].rotate_left(17) ^ v[2];
        v[3] = v[3].rotate_left(21) ^ v[0];
        v[2] = v[2].rotate_left(32);
    }
    let mut v = [
        k[0] ^ 0x736f_6d65_7073_6575,
        k[1] ^ 0x646f_7261_6e64_6f6d,
        k[0] ^ 0x6c79_6765_6e65_7261,
        k[1] ^ 0x7465_6462_7974_6573,
    ];
    let mut padded = m.to_vec();
    padded.resize(m.len() / 8 * 8 + 8, 0);
    *padded.last_mut().unwrap() = u8::try_from(m.len() % 256).unwrap();
    for w in padded.chunks(8) {
        let w = u64::from_le_bytes(w.try_into().unwrap());
        v[3] ^= w;
        for _ in 0..c {
            round(&mut v);
        }
        v[0] ^= w;
    }
    v[2] ^= 0xff;
    for _ in 0..d {
        round(&mut v);
    }
    v[0] ^ v[1] ^ v[2] ^ v[3]
}

#[test]
fn the_hash_is_siphash_1_3_folded_to_32_bits() {
    // The paper's vectors for SipHash-2-4, key 00 01 .. 0f: of no bytes,
    // and of the 15 bytes 00 01 .. 0e (its appendix A's example).
    let k = [0x0706_0504_0302_0100, 0x0f0e_0d0c_0b0a_0908];
    assert_eq!(sip(2, 4, k, b""), 0x726f_db47_dd0e_0e31);
    let m: Vec<u8> = (0..15).collect();
    assert_eq!(sip(2, 4, k, &m), 0xa129_ca61_49be_45e5);
    for n in 0..=40u8 {
        let m: Vec<u8> = (0..n).map(|b| b.wrapping_mul(37) ^ 0x5a).collect();
        // Rust's own SipHash-2-4, so the reference's rounds are checked
        // past the paper's two vectors.
        #[allow(deprecated)]
        let mut std24 = core::hash::SipHasher::new_with_keys(k[0], k[1]);
        core::hash::Hasher::write(&mut std24, &m);
        assert_eq!(sip(2, 4, k, &m), core::hash::Hasher::finish(&std24), "2-4 of {n} bytes");
        // The kernel's SipHash-1-3 is the reference's with 1 and 3 rounds.
        assert_eq!(sip13(k, &m), sip(1, 3, k, &m), "1-3 of {n} bytes");
        assert_eq!(sip13([0, 0], &m), sip(1, 3, [0, 0], &m), "1-3 of {n} bytes, the key 0");
        // The index's hash: its two halves folded together by XOR.
        let f = Key::FIXED.bytes();
        let words = [u64::from_le_bytes(f[..8].try_into().unwrap()), u64::from_le_bytes(f[8..].try_into().unwrap())];
        let h = sip13(words, &m);
        assert_eq!(hash(&m), u32::try_from((h ^ (h >> 32)) & 0xffff_ffff).unwrap());
    }
}

/// DESIGN 2.2, "The stream table's start, keyed": the stream table's hash
/// is SipHash-1-3 under the group's key of the stream's eight bytes, then
/// the slot's two, little-endian, worked on the two numbers; it moves with
/// every byte of the key, of the stream and of the slot.
#[test]
fn the_stream_hash_is_siphash_1_3_of_the_stream_and_the_slot() {
    let keys =
        [Key::FIXED, Key::new([0x3c; 16]), Key::new(core::array::from_fn(|i| u8::try_from(i * 11 + 7).unwrap()))];
    let pairs =
        [(0, 0), (1, 0), (0, 1), (u64::MAX, u16::MAX), (0x8000_0000_0000_0001, 4095), (0x0123_4567_89ab_cdef, 0x0a0b)];
    for key in keys {
        let b = key.bytes();
        let k = [u64::from_le_bytes(b[..8].try_into().unwrap()), u64::from_le_bytes(b[8..].try_into().unwrap())];
        for (stream, slot) in pairs {
            let mut m = stream.to_le_bytes().to_vec();
            m.extend_from_slice(&slot.to_le_bytes());
            assert_eq!(index::stream_hash(&key, stream, slot), sip(1, 3, k, &m), "{stream:#x} in slot {slot}");
            for bit in 0..64 {
                let other = index::stream_hash(&key, stream ^ 1 << bit, slot);
                assert_ne!(other, index::stream_hash(&key, stream, slot), "the stream's bit {bit}");
            }
            for bit in 0..16 {
                let other = index::stream_hash(&key, stream, slot ^ 1 << bit);
                assert_ne!(other, index::stream_hash(&key, stream, slot), "the slot's bit {bit}");
            }
        }
        for byte in 0..16 {
            let mut c = b;
            c[byte] ^= 1;
            assert_ne!(index::stream_hash(&Key::new(c), 7, 3), index::stream_hash(&key, 7, 3), "the key's byte {byte}");
        }
    }
}

/// DESIGN 2.5, "Fences": the fence table's hash is SipHash-1-3 under the
/// group's key of the slot's two bytes, little-endian, then the lock's
/// name, at every length past a word's edge; it moves with the slot, the
/// name and the key.
#[test]
fn the_lock_hash_is_siphash_1_3_of_the_slot_and_the_name() {
    let keys = [Key::FIXED, Key::new([0x3c; 16])];
    for key in keys {
        let b = key.bytes();
        let k = [u64::from_le_bytes(b[..8].try_into().unwrap()), u64::from_le_bytes(b[8..].try_into().unwrap())];
        for n in 0..=30u8 {
            let name: Vec<u8> = (0..n).map(|b| b.wrapping_mul(29) ^ 0x61).collect();
            for slot in [0u16, 1, 4095, u16::MAX] {
                let mut m = slot.to_le_bytes().to_vec();
                m.extend_from_slice(&name);
                assert_eq!(index::lock_hash(&key, slot, &name), sip(1, 3, k, &m), "{n} bytes in slot {slot}");
                assert_ne!(index::lock_hash(&key, slot ^ 1, &name), index::lock_hash(&key, slot, &name));
            }
            if n > 0 {
                let mut other = name.clone();
                other[usize::from(n - 1)] ^= 1;
                assert_ne!(index::lock_hash(&key, 3, &other), index::lock_hash(&key, 3, &name), "{n} bytes");
            }
        }
        assert_ne!(index::lock_hash(&Key::new([1; 16]), 3, b"job"), index::lock_hash(&key, 3, b"job"));
    }
}

#[test]
fn a_key_reads_its_bytes_and_keeps_them_out_of_its_debug() {
    let b: [u8; 16] = core::array::from_fn(|i| u8::try_from(i * 13 + 1).unwrap());
    let k = Key::new(b);
    assert_eq!(k.bytes(), b);
    assert_eq!(format!("{k:?}"), "Key(..)");
    assert_eq!(Key::FIXED.bytes(), *b"fero fixed key\0\0");
    // Two keys hash one row key apart.
    assert_ne!(index::hash(&k, b"user:1"), index::hash(&Key::FIXED, b"user:1"));
}

#[test]
fn each_group_has_a_key_of_its_own() {
    let life = Key::new([5; 16]);
    let (r1, r2) = ([1u8; 16], [2u8; 16]);
    let keys = [life.group(&r1, 0), life.group(&r1, 1), life.group(&r2, 0), life.group(&r2, 1), life];
    for (n, a) in keys.iter().enumerate() {
        for b in &keys[n + 1..] {
            assert_ne!(a.bytes(), b.bytes(), "two keys alike");
        }
    }
    assert_eq!(life.group(&r1, 1).bytes(), Key::new([5; 16]).group(&r1, 1).bytes(), "one life, one group, one key");
    assert_ne!(life.group(&r1, 1).bytes(), Key::new([6; 16]).group(&r1, 1).bytes(), "another life, another key");
}

/// Kernel DESIGN 2.2, fix 2: a group's key has two halves that differ,
/// each made under the whole life's key, and each byte of the group's
/// number counts. Whole-key compares passed a 64-bit key (both halves
/// alike), a second half made under a zero key, and a group number cut to
/// its low byte.
#[test]
fn a_groups_key_has_two_halves_that_differ_and_each_moves_with_the_life_and_the_group() {
    let half = |k: &Key, h: usize| -> [u8; 8] { k.bytes()[h * 8..h * 8 + 8].try_into().unwrap() };
    let r = [9u8; 16];
    let life: [u8; 16] = core::array::from_fn(|i| u8::try_from(i * 7 + 3).unwrap());
    let key = Key::new(life).group(&r, 0);
    assert_ne!(half(&key, 0), half(&key, 1), "the two halves differ");
    // Each byte of the life's key moves both halves.
    for i in 0..16 {
        let mut other = life;
        other[i] ^= 1;
        let moved = Key::new(other).group(&r, 0);
        assert_ne!(half(&moved, 0), half(&key, 0), "first half, life byte {i}");
        assert_ne!(half(&moved, 1), half(&key, 1), "second half, life byte {i}");
    }
    // Each byte of the group's number moves both halves: some of these
    // numbers share a low byte, so a number cut to its low byte fails.
    let groups = [0u16, 1, 2, 255, 256, 257, 0x0100 * 2, 0x8000, 0xff00, 0xffff];
    for (n, a) in groups.iter().enumerate() {
        for b in &groups[n + 1..] {
            let (ka, kb) = (Key::new(life).group(&r, *a), Key::new(life).group(&r, *b));
            assert_ne!(half(&ka, 0), half(&kb, 0), "first half, groups {a} and {b}");
            assert_ne!(half(&ka, 1), half(&kb, 1), "second half, groups {a} and {b}");
        }
    }
}

/// How the keys `keys` spread over an index keyed by `key`, each put
/// once: the most keys any one table holds.
fn most_a_table(key: Key, keys: &[Vec<u8>]) -> u32 {
    let mut ix = Index::new(key);
    for (n, k) in keys.iter().enumerate() {
        let hole = ix.find(index::hash(&key, k), |_| false).expect_err("a new key");
        ix.put(hole, Id::Row(u32::try_from(n).unwrap()));
    }
    (0..TABLES).map(|t| ix.table(t).0).max().unwrap()
}

/// `count` keys `{prefix}{n}` that `h` sends to table 0 with the low 8
/// bits of their hash 0, found by a search: one table, and in it one start
/// in each 256 slots, so a find walks them all.
fn picked(prefix: &str, count: usize, h: impl Fn(&[u8]) -> u32) -> Vec<Vec<u8>> {
    (0u64..)
        .map(|n| format!("{prefix}{n}").into_bytes())
        .filter(|k| {
            let x = h(k);
            x >> (32 - TABLE_BITS) == 0 && x & 0xff == 0
        })
        .take(count)
        .collect()
}

/// DESIGN 2.2, "The key index's hash, keyed": keys picked against the
/// unkeyed hash the index had before, FNV-1a 64 folded to 32 bits, crowd one table
/// under it; under the keyed hash they spread as any keys do. 256 keys
/// over 64 tables are 4 a table on average; 20 or more in any one table
/// comes about once in 1.5 million draws of 256 keys.
#[test]
fn keys_picked_against_the_unkeyed_hash_spread_under_the_keyed_one() {
    let fnv = |k: &[u8]| {
        let h = fnv1a64(k);
        u32::try_from((h ^ (h >> 32)) & 0xffff_ffff).unwrap()
    };
    let keys = picked("u", 256, fnv);
    assert!(keys.iter().all(|k| fnv(k) >> 26 == 0), "the old hash puts every picked key in table 0");
    for key in [Key::FIXED, Key::new([0x3c; 16]), Key::new(*b"any server's key")] {
        let most = most_a_table(key, &keys);
        assert!(most < 20, "the keyed hash leaves {most} picked keys in one table");
    }
}

/// The guard is the key, not only another hash: keys picked against one
/// key, as a client that knew it could pick them, crowd one table under
/// that key, and spread under any other.
#[test]
fn keys_picked_against_one_key_spread_under_another() {
    let known = Key::new(*b"a key once known");
    let keys = picked("k", 256, |k| index::hash(&known, k));
    assert_eq!(most_a_table(known, &keys), 256, "under the key they were picked for, one table holds them all");
    for key in [Key::FIXED, Key::new([0x3c; 16]), known.group(&[7; 16], 0)] {
        let most = most_a_table(key, &keys);
        assert!(most < 20, "another key leaves {most} picked keys in one table");
    }
}

#[test]
fn hashes_that_collide_in_their_top_bits_share_one_table_which_grows_alone() {
    let mut ix = Index::new(Key::FIXED);
    let mut keys = BTreeMap::new();
    // 1,000 keys whose hashes all start 0b101010: table 42.
    for n in 0..1000 {
        add(&mut ix, &mut keys, h(42, n * 2654 % (1 << 26)), u64::from(n), Id::Row(n));
    }
    let (len, room) = ix.table(42);
    assert_eq!(len, 1000);
    assert_eq!(room, 2048, "doubled from 8 until 1,000 is at most half");
    for t in (0..TABLES).filter(|&t| t != 42) {
        assert_eq!(ix.table(t), (0, 8), "table {t} did not grow");
    }
    for n in 0..1000 {
        assert_eq!(get(&ix, &keys, h(42, n * 2654 % (1 << 26)), u64::from(n)), Some(Id::Row(n)));
    }
}

#[test]
fn a_table_is_never_more_than_half_full() {
    let mut ix = Index::new(Key::FIXED);
    let mut keys = BTreeMap::new();
    for n in 0..4 {
        add(&mut ix, &mut keys, h(3, n), u64::from(n), Id::Row(n));
    }
    assert_eq!(ix.table(3), (4, 8), "four of eight is half: no growth yet");
    add(&mut ix, &mut keys, h(3, 4), 4, Id::Row(4));
    assert_eq!(ix.table(3), (5, 16), "the fifth doubles the table");
    for n in 5..8 {
        add(&mut ix, &mut keys, h(3, n), u64::from(n), Id::Row(n));
    }
    assert_eq!(ix.table(3), (8, 16));
    add(&mut ix, &mut keys, h(3, 8), 8, Id::Row(8));
    assert_eq!(ix.table(3), (9, 32));
}

#[test]
fn a_probe_run_wraps_past_the_tables_end_and_a_delete_shifts_it_back() {
    let mut ix = Index::new(Key::FIXED);
    let mut keys = BTreeMap::new();
    // Four keys that all start at slot 7, the last of 8: they take slots
    // 7, 0, 1 and 2.
    for n in 0..4 {
        add(&mut ix, &mut keys, h(9, 7), u64::from(n), Id::Row(n));
    }
    assert_eq!(ix.table(9), (4, 8));
    for n in 0..4 {
        assert_eq!(get(&ix, &keys, h(9, 7), u64::from(n)), Some(Id::Row(n)));
    }
    // Take out the one at slot 7: the three after it, across the end,
    // shift back, so each is still found and the run has no gap.
    ix.remove(h(9, 7), Id::Row(0));
    keys.remove(&Id::Row(0));
    assert_eq!(ix.table(9), (3, 8));
    for n in 1..4 {
        assert_eq!(get(&ix, &keys, h(9, 7), u64::from(n)), Some(Id::Row(n)), "key {n}");
    }
    // A key that starts at slot 0 is put after the run, and found.
    add(&mut ix, &mut keys, h(9, 0), 10, Id::Row(10));
    assert_eq!(get(&ix, &keys, h(9, 0), 10), Some(Id::Row(10)));
    // Take out the one at slot 0, inside the run: the entries after it
    // shift back, the key that starts at 0 too, never before its start.
    ix.remove(h(9, 7), Id::Row(2));
    keys.remove(&Id::Row(2));
    for (hash, key, id) in [(h(9, 7), 1, 1), (h(9, 7), 3, 3), (h(9, 0), 10, 10)] {
        assert_eq!(get(&ix, &keys, hash, key), Some(Id::Row(id)), "key {key}");
    }
}

#[test]
fn a_delete_leaves_an_entry_that_cannot_move_before_its_start() {
    let mut ix = Index::new(Key::FIXED);
    let mut keys = BTreeMap::new();
    // Slot 2 and 3 hold keys that start there; take out slot 2's.
    add(&mut ix, &mut keys, h(5, 2), 1, Id::Row(1));
    add(&mut ix, &mut keys, h(5, 3), 2, Id::Row(2));
    ix.remove(h(5, 2), Id::Row(1));
    keys.remove(&Id::Row(1));
    assert_eq!(get(&ix, &keys, h(5, 3), 2), Some(Id::Row(2)));
    // Had it moved back to slot 2, a put starting at 2 would land at 3
    // after it; it lands at 2, and both are found.
    add(&mut ix, &mut keys, h(5, 2), 3, Id::Row(3));
    assert_eq!(get(&ix, &keys, h(5, 2), 3), Some(Id::Row(3)));
    assert_eq!(get(&ix, &keys, h(5, 3), 2), Some(Id::Row(2)));
}

#[test]
fn two_keys_with_one_whole_hash_are_told_apart_by_the_caller() {
    let mut ix = Index::new(Key::FIXED);
    let mut keys = BTreeMap::new();
    let same = 0xdead_beef;
    add(&mut ix, &mut keys, same, 1, Id::Row(1));
    add(&mut ix, &mut keys, same, 2, Id::Row(2));
    add(&mut ix, &mut keys, same, 3, Id::Overlay(3));
    for (key, id) in [(1, Id::Row(1)), (2, Id::Row(2)), (3, Id::Overlay(3))] {
        assert_eq!(get(&ix, &keys, same, key), Some(id));
    }
    let mut asked = Vec::new();
    let _ = ix.find(same, |i| {
        asked.push(i);
        false
    });
    assert_eq!(asked, [Id::Row(1), Id::Row(2), Id::Overlay(3)], "each id of the hash, in probe order");
}

#[test]
fn a_find_asks_only_about_ids_of_the_keys_whole_hash() {
    // CP3: a key costs one probe, and the caller compares keys only for an
    // entry whose whole 32-bit hash is the key's. Here three hashes share
    // table 9 and start slot 3, so their entries sit in one probe run.
    let (x, y, z) = (h(9, 3), h(9, 3 | (1 << 8)), h(9, 3 | (2 << 8)));
    let mut ix = Index::new(Key::FIXED);
    let mut keys = BTreeMap::new();
    add(&mut ix, &mut keys, x, 1, Id::Row(1));
    add(&mut ix, &mut keys, y, 2, Id::Row(2));
    add(&mut ix, &mut keys, x, 3, Id::Overlay(3));
    add(&mut ix, &mut keys, y, 4, Id::Row(4));
    let asked = |hash: u32| {
        let mut asked = Vec::new();
        let _ = ix.find(hash, |i| {
            asked.push(i);
            false
        });
        asked
    };
    assert_eq!(asked(x), [Id::Row(1), Id::Overlay(3)], "only the ids of x");
    assert_eq!(asked(y), [Id::Row(2), Id::Row(4)], "only the ids of y");
    assert!(asked(z).is_empty(), "a hash in the run with no entry asks about none");
}

#[test]
fn an_overlay_id_becomes_a_row_number_with_no_new_hash() {
    let mut ix = Index::new(Key::FIXED);
    let mut keys = BTreeMap::new();
    let k = hash(b"user:1");
    add(&mut ix, &mut keys, k, 1, Id::Overlay(0));
    add(&mut ix, &mut keys, k, 2, Id::Row(0));
    ix.swap(k, Id::Overlay(0), Id::Row(5));
    keys.remove(&Id::Overlay(0));
    keys.insert(Id::Row(5), 1);
    assert_eq!(get(&ix, &keys, k, 1), Some(Id::Row(5)));
    assert_eq!(get(&ix, &keys, k, 2), Some(Id::Row(0)), "row 0 and overlay 0 are two ids");
    assert_eq!(ix.len(), 2);
}

#[test]
fn ids_near_the_top_keep_row_and_overlay_apart() {
    assert_eq!(ID_MAX, (1 << 31) - 2);
    let mut ix = Index::new(Key::FIXED);
    let mut keys = BTreeMap::new();
    for (key, id) in [(1, Id::Row(ID_MAX)), (2, Id::Overlay(ID_MAX)), (3, Id::Row(0)), (4, Id::Overlay(0))] {
        add(&mut ix, &mut keys, 77, key, id);
    }
    for (key, id) in [(1, Id::Row(ID_MAX)), (2, Id::Overlay(ID_MAX)), (3, Id::Row(0)), (4, Id::Overlay(0))] {
        assert_eq!(get(&ix, &keys, 77, key), Some(id));
    }
    let hole = ix.find(78, |_| false).unwrap_err();
    let past = format!("key index: an id is at most {ID_MAX}, not {}", ID_MAX + 1);
    assert_eq!(panic_text(|| ix.put(hole, Id::Row(ID_MAX + 1))).as_deref(), Some(past.as_str()));
    assert!(panic_text(|| ix.put(hole, Id::Overlay(u32::MAX)))
        .is_some_and(|s| s.starts_with("key index: an id is at most")));
}

/// The fault a put into a stale hole raises.
const STALE: &str = "key index: a hole is used after its slot was filled or its table moved its entries";

#[test]
fn a_stale_hole_and_a_missing_entry_are_faults() {
    let mut ix = Index::new(Key::FIXED);
    // Two misses of hash 1 give one hole; the first put fills it.
    let first = ix.find(1, |_| false).unwrap_err();
    let second = ix.find(1, |_| false).unwrap_err();
    ix.put(first, Id::Row(1));
    assert_eq!(panic_text(|| ix.put(second, Id::Row(2))).as_deref(), Some(STALE), "its slot was filled");
    assert_eq!(panic_text(|| ix.put(first, Id::Row(2))).as_deref(), Some(STALE), "a hole is used once");
    let none = "key index: no entry of hash 0x00000001 names Row(2)";
    assert_eq!(panic_text(|| ix.remove(1, Id::Row(2))).as_deref(), Some(none));
    assert_eq!(panic_text(|| ix.swap(1, Id::Row(2), Id::Row(3))).as_deref(), Some(none));
    assert_eq!(ix.len(), 1);
}

#[test]
fn a_hole_stays_good_while_its_slot_is_empty_and_no_entry_moves() {
    // A put fills only the empty slot that ends its own probe, so a put
    // at another slot, in the hole's table or another, leaves a hole good,
    // and a find goes on from it. A remove in its table, or a grow, moves
    // entries: the hole is stale, and a find no longer goes on from it.
    let mut ix = Index::new(Key::FIXED);
    let hole = ix.find(h(4, 2), |_| false).unwrap_err();
    let other = ix.find(h(5, 2), |_| false).unwrap_err();
    ix.put(other, Id::Row(1));
    ix.remove(h(5, 2), Id::Row(1));
    assert!(ix.fresh(&hole), "a put and a remove in table 5 leave table 4's hole good");
    let near = ix.find(h(4, 5), |_| false).unwrap_err();
    ix.put(near, Id::Row(2));
    assert!(ix.fresh(&hole), "a put at another slot of table 4 leaves it good");
    assert_eq!(ix.resume(hole, |_| true), Some(Err(hole)));
    // A swap names another id in the same slot: no entry moves.
    ix.swap(h(4, 5), Id::Row(2), Id::Overlay(0));
    assert!(ix.fresh(&hole));
    ix.put(hole, Id::Row(3));
    assert!(!ix.fresh(&hole), "its slot is filled");
    assert_eq!(ix.find(h(4, 5), |_| true), Ok(Id::Overlay(0)));
    assert_eq!(ix.find(h(4, 2), |_| true), Ok(Id::Row(3)));
    // A remove in table 4 makes an older hole stale, even one far from it.
    let far = ix.find(h(4, 7), |_| false).unwrap_err();
    ix.remove(h(4, 5), Id::Overlay(0));
    assert!(!ix.fresh(&far));
    assert_eq!(ix.resume(far, |_| true), None);
    assert_eq!(panic_text(|| ix.put(far, Id::Row(4))).as_deref(), Some(STALE));
    // So does a grow. Table 4 holds one key in 8 slots; the fourth put
    // after this find takes it past half full.
    let far = ix.find(h(4, 7), |_| false).unwrap_err();
    for (slot, n) in [0, 1, 3, 4].into_iter().zip(10u32..) {
        assert!(ix.fresh(&far), "the put of row {n} comes while table 4 has not grown");
        let hole = ix.find(h(4, slot), |_| false).unwrap_err();
        ix.put(hole, Id::Row(n));
    }
    assert_eq!(ix.table(4), (5, 16));
    assert!(!ix.fresh(&far), "a grow moves table 4's entries");
    assert_eq!(ix.resume(far, |_| true), None);
    assert_eq!(panic_text(|| ix.put(far, Id::Row(20))).as_deref(), Some(STALE));
}

#[test]
fn a_find_goes_on_past_the_first_entry_of_its_hash() {
    // Keys 0 and 1 share one whole hash, starting at slot 2 of table 4,
    // and sit at slots 2 and 3. The first entry of the hash is key 0's,
    // with the find going on at slot 3: there it finds key 1, and for a
    // key 2 not there, the hole at slot 4.
    let hk = h(4, 2);
    let mut ix = Index::new(Key::FIXED);
    let mut keys = BTreeMap::new();
    add(&mut ix, &mut keys, hk, 0, Id::Row(0));
    add(&mut ix, &mut keys, hk, 1, Id::Row(1));
    let (id, past) = ix.first(hk).expect("key 0 is there");
    assert_eq!(id, Id::Row(0));
    assert_eq!(ix.resume(past, |i| keys[&i] == 1), Some(Ok(Id::Row(1))));
    // It goes on from past the first entry, never from the hash's start
    // again: asked of any id, it finds key 1, not key 0 a second time. A
    // walk from the start would give the same answers to the judge, whose
    // question says no to key 0, and read key 0's slot twice (CP3).
    assert_eq!(ix.resume(past, |_| true), Some(Ok(Id::Row(1))), "going on starts past the first entry");
    let Some(Err(hole)) = ix.resume(past, |i| keys[&i] == 2) else { panic!("key 2 is not there") };
    assert_eq!(Err(hole), ix.find(hk, |i| keys[&i] == 2));
    // A key put in that hole after the first find is found by going on.
    ix.put(hole, Id::Row(2));
    keys.insert(Id::Row(2), 2);
    assert_eq!(ix.resume(past, |i| keys[&i] == 2), Some(Ok(Id::Row(2))));
    // An empty table: the first find is the hole at the hash's start.
    assert_eq!(ix.first(h(6, 3)).err(), ix.find(h(6, 3), |_| true).err());
}

/// Asks `i` and `j` of a step name one key only when they are one ask.
fn apart(i: u32, j: u32) -> bool {
    i == j
}

#[test]
fn reserve_gives_each_table_room_for_its_new_keys_at_once() {
    let mut ix = Index::new(Key::FIXED);
    let mut order = Vec::new();
    let hashes: Vec<u32> = (0..20).map(|n| h(9, n)).collect();
    ix.reserve(&hashes[..4], &mut order, apart);
    assert_eq!(ix.table(9), (0, 8), "4 keys fit 8 slots at most half full");
    ix.reserve(&hashes, &mut order, apart);
    assert_eq!(ix.table(9), (0, 64), "20 keys need 40 slots: 8 doubles to 64");
    assert_eq!(ix.table(8), (0, 8), "the other tables stay");
    let holes: Vec<_> = hashes.iter().map(|&hk| ix.first(hk).unwrap_err()).collect();
    for (hole, n) in holes.into_iter().zip(0u32..) {
        ix.put(hole, Id::Row(n));
    }
    assert_eq!(ix.table(9), (20, 64), "the 20 puts grew no table, so every hole found first stayed good");
}

#[test]
fn reserve_counts_each_key_of_a_step_once() {
    // Table 9 holds one key in 8 slots. Steps of 8, 272 and 4,096 asks of
    // that key leave it so: one key, and room for one more, at most half
    // full. Counted one an ask, it grew to 32, 1,024 and 16,384 slots.
    let mut ix = Index::new(Key::FIXED);
    let mut order = Vec::new();
    let mut keys = BTreeMap::new();
    let hot = h(9, 3);
    add(&mut ix, &mut keys, hot, 0, Id::Row(0));
    for n in [8, 272, 4096] {
        ix.reserve(&vec![hot; n], &mut order, |_, _| true);
        assert_eq!(ix.table(9), (1, 8), "after a step of {n} asks of one key");
    }
    // Two keys with one whole hash are two keys: with table 9 holding 3,
    // room for both takes 10 slots, so 8 doubles. One of them asked twice
    // is one key: 8 slots hold 3 and 1 more.
    for (n, slot) in [(1u32, 4), (2, 5)] {
        add(&mut ix, &mut keys, h(9, slot), u64::from(n), Id::Row(n));
    }
    let shared = h(9, 6);
    let twice = [shared, shared];
    ix.reserve(&twice, &mut order, |_, _| true);
    assert_eq!(ix.table(9), (3, 8), "one key asked twice");
    ix.reserve(&twice, &mut order, apart);
    assert_eq!(ix.table(9), (3, 16), "two keys of one whole hash");
    // Seven asks of the 3 known keys and 2 new ones: each key once, the
    // table holds 3 and 5 more in 16 slots, where one an ask would need 20.
    // A known key counts as a new one would, since only a find tells them
    // apart: one new key more needs 18, and 16 slots double.
    let step = [hot, h(9, 4), h(9, 5), hot, h(9, 7), h(9, 8), h(9, 4), h(9, 9)];
    let names = [0, 1, 2, 0, 3, 4, 1, 5];
    ix.reserve(&step[..7], &mut order, |i, j| names[ix_of(i)] == names[ix_of(j)]);
    assert_eq!(ix.table(9), (3, 16), "five keys in seven asks");
    ix.reserve(&step, &mut order, |i, j| names[ix_of(i)] == names[ix_of(j)]);
    assert_eq!(ix.table(9), (3, 32), "six keys in eight asks");
}

/// A step's ask number as a position in a list.
fn ix_of(i: u32) -> usize {
    usize::try_from(i).unwrap()
}

#[test]
fn a_remove_makes_an_older_hole_stale() {
    // Three keys start at slot 2 of table 4 and take slots 2, 3 and 4. A
    // miss of a fourth key with that start walks them and gives the hole
    // at slot 5. Removing the first shifts the other two back to slots 2
    // and 3, so slot 4 is empty: a put at slot 5 would sit past it, where
    // no find of that key looks. So a remove makes a hole stale.
    let start = |n: u32| h(4, 2 | (n << 8));
    let mut ix = Index::new(Key::FIXED);
    let mut keys = BTreeMap::new();
    for n in 0..3 {
        add(&mut ix, &mut keys, start(n), u64::from(n), Id::Row(n));
    }
    let hole = ix.find(start(3), |i| keys[&i] == 3).unwrap_err();
    ix.remove(start(0), Id::Row(0));
    keys.remove(&Id::Row(0));
    assert_eq!(panic_text(|| ix.put(hole, Id::Row(3))).as_deref(), Some(STALE));
    // A find made after the remove gives a hole the key can use.
    add(&mut ix, &mut keys, start(3), 3, Id::Row(3));
    for n in 1..4 {
        assert_eq!(get(&ix, &keys, start(n), u64::from(n)), Some(Id::Row(n)), "key {n}");
    }
    assert_eq!(ix.len(), 3);
}

#[test]
fn a_remove_that_shifts_nothing_makes_an_older_hole_stale_too() {
    // A remove that moves no entry back still empties a slot, and a hole
    // found before it can sit past that slot. Two ways, in table 4.
    let at = |slot: u32, n: u32| h(4, slot | (n << 8));

    // The last entry of a run. Keys 0 and 1 start at slot 2 and take slots
    // 2 and 3; a miss of key 2, with the same start, gives the hole at 4.
    // Key 1's next slot is empty, so its remove shifts nothing and leaves
    // slot 3 empty: a put at 4 would sit past it, where no find of key 2
    // looks.
    let mut ix = Index::new(Key::FIXED);
    let mut keys = BTreeMap::new();
    for n in 0..2 {
        add(&mut ix, &mut keys, at(2, n), u64::from(n), Id::Row(n));
    }
    let hole = ix.find(at(2, 2), |i| keys[&i] == 2).unwrap_err();
    ix.remove(at(2, 1), Id::Row(1));
    keys.remove(&Id::Row(1));
    assert_eq!(panic_text(|| ix.put(hole, Id::Row(2))).as_deref(), Some(STALE), "the last of a run");
    add(&mut ix, &mut keys, at(2, 2), 2, Id::Row(2));
    for n in [0, 2] {
        assert_eq!(get(&ix, &keys, at(2, n), u64::from(n)), Some(Id::Row(n)), "key {n}");
    }

    // An entry whose next one stays. Key 0 starts at slot 2, key 1 at slot
    // 3; a miss of key 2, which starts at slot 2, walks both and gives the
    // hole at 4. Key 1 sits at its own start, so the remove of key 0 moves
    // nothing and leaves slot 2 empty, where a find of key 2 stops.
    let mut ix = Index::new(Key::FIXED);
    let mut keys = BTreeMap::new();
    add(&mut ix, &mut keys, at(2, 0), 0, Id::Row(0));
    add(&mut ix, &mut keys, at(3, 1), 1, Id::Row(1));
    let hole = ix.find(at(2, 2), |i| keys[&i] == 2).unwrap_err();
    ix.remove(at(2, 0), Id::Row(0));
    keys.remove(&Id::Row(0));
    assert_eq!(panic_text(|| ix.put(hole, Id::Row(2))).as_deref(), Some(STALE), "a next entry that stays");
    add(&mut ix, &mut keys, at(2, 2), 2, Id::Row(2));
    for (hash, n) in [(at(3, 1), 1), (at(2, 2), 2)] {
        assert_eq!(get(&ix, &keys, hash, u64::from(n)), Some(Id::Row(n)), "key {n}");
    }
    assert_eq!(ix.len(), 2);
}

/// A weak hash for the even keys, so that many share a table, a start and
/// a whole hash: 2 tables, 64 starts, and about 6 keys to each whole hash.
fn weak(key: u64) -> u32 {
    let k = u32::try_from(key % 512).unwrap();
    ((k % 4) << 26) | ((k / 4) % 64) | ((k / 256) << 8)
}

/// A key's hash in the run: the weak one for an even key, the index's own
/// for an odd one.
fn hash_of(key: u64) -> u32 {
    if key.is_multiple_of(2) {
        weak(key)
    } else {
        hash(&key.to_le_bytes())
    }
}

#[test]
fn many_steps_agree_with_a_plain_model() {
    for seed in 1..=8u64 {
        let mut d = Seeded(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let mut ix = Index::new(Key::FIXED);
        // The model: key to id. `keys` is the other way, for the index's
        // questions.
        let mut model: BTreeMap<u64, Id> = BTreeMap::new();
        let mut keys: BTreeMap<Id, u64> = BTreeMap::new();
        let mut next_row = 0;
        let mut next_overlay = 0;
        for step in 0..20_000 {
            let key = d.below(3000);
            let hk = hash_of(key);
            let found = ix.find(hk, |i| {
                assert_eq!(hash_of(keys[&i]), hk, "seed {seed} step {step}: asked about an id of another hash");
                keys[&i] == key
            });
            assert_eq!(found.ok(), model.get(&key).copied(), "seed {seed} step {step}: find {key}");
            match (d.below(10), found) {
                (0..=4, Err(hole)) => {
                    let id = if d.below(3) == 0 {
                        next_overlay += 1;
                        Id::Overlay(next_overlay - 1)
                    } else {
                        next_row += 1;
                        Id::Row(next_row - 1)
                    };
                    ix.put(hole, id);
                    model.insert(key, id);
                    keys.insert(id, key);
                }
                (5..=7, Ok(id)) => {
                    ix.remove(hk, id);
                    model.remove(&key);
                    keys.remove(&id);
                }
                (8, Ok(id @ Id::Overlay(_))) => {
                    let row = Id::Row(next_row);
                    next_row += 1;
                    ix.swap(hk, id, row);
                    model.insert(key, row);
                    keys.remove(&id);
                    keys.insert(row, key);
                }
                _ => {}
            }
            assert_eq!(ix.len(), u32::try_from(model.len()).unwrap());
        }
        for key in 0..3000 {
            let hk = hash_of(key);
            assert_eq!(ix.find(hk, |i| keys[&i] == key).ok(), model.get(&key).copied(), "seed {seed}: key {key}");
        }
        let mut held = 0;
        for t in 0..TABLES {
            let (len, room) = ix.table(t);
            assert!(len * 2 <= room, "seed {seed}: table {t} holds {len} in {room}");
            held += len;
        }
        assert_eq!(held, ix.len());
    }
}

#[test]
fn a_step_that_goes_on_from_its_warming_finds_what_finds_from_the_start_find() {
    // The judge's pattern (CP3): between steps some keys leave; in a step,
    // room is reserved for every ask's key, each ask's first entry found,
    // then each ask in turn goes on from there, and a miss may put its key.
    // Each answer must be a find's from the start, and no table may grow.
    let mut met = (0u32, 0u32);
    let mut order = Vec::new();
    for seed in 1..=8u64 {
        let mut d = Seeded(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let mut ix = Index::new(Key::FIXED);
        let mut model: BTreeMap<u64, Id> = BTreeMap::new();
        let mut keys: BTreeMap<Id, u64> = BTreeMap::new();
        let mut next = 0;
        for step in 0..300 {
            for _ in 0..d.below(6) {
                let key = d.below(700);
                if let Some(id) = model.remove(&key) {
                    ix.remove(hash_of(key), id);
                    keys.remove(&id);
                }
            }
            let asks: Vec<u64> = (0..=d.below(64)).map(|_| d.below(700)).collect();
            let hashes: Vec<u32> = asks.iter().map(|&k| hash_of(k)).collect();
            let before: Vec<(u32, u32)> = (0..TABLES).map(|t| ix.table(t)).collect();
            ix.reserve(&hashes, &mut order, |i, j| asks[ix_of(i)] == asks[ix_of(j)]);
            let sizes: Vec<u32> = (0..TABLES).map(|t| ix.table(t).1).collect();
            // A table grows only as far as its keys and the step's keys,
            // each counted once, need at most half full.
            for (t, &(len, room)) in (0..TABLES).zip(&before) {
                let mut mine: Vec<u64> = asks.iter().copied().filter(|&k| hash_of(k) >> 26 == t).collect();
                mine.sort_unstable();
                mine.dedup();
                let need = (2 * (len + u32::try_from(mine.len()).unwrap())).next_power_of_two();
                let most = room.max(need);
                let grown = sizes[ix_of(t)];
                assert!(grown <= most, "seed {seed} step {step}: table {t} grew to {grown}, past {most}");
            }
            let warmed: Vec<_> = hashes.iter().map(|&hk| ix.first(hk)).collect();
            for (n, ((&key, &hk), warm)) in asks.iter().zip(&hashes).zip(warmed).enumerate() {
                let is = |i: Id| keys[&i] == key;
                let found = match warm {
                    Ok((id, _)) if is(id) => Ok(id),
                    Ok((_, past)) | Err(past) => {
                        met.0 += u32::from(warm.is_ok());
                        ix.resume(past, is).expect("no table grew or had a remove in the step")
                    }
                };
                assert_eq!(found, ix.find(hk, is), "seed {seed} step {step} ask {n}: key {key}");
                assert_eq!(found.ok(), model.get(&key).copied(), "seed {seed} step {step} ask {n}");
                if let (Err(hole), 0..=2) = (found, d.below(4)) {
                    met.1 += u32::from(matches!(warm, Err(w) if w != hole));
                    let id = Id::Row(next);
                    next += 1;
                    ix.put(hole, id);
                    model.insert(key, id);
                    keys.insert(id, key);
                }
            }
            let after: Vec<u32> = (0..TABLES).map(|t| ix.table(t).1).collect();
            assert_eq!(sizes, after, "seed {seed} step {step}: no table grew in the step");
        }
    }
    // Both ways of going on were met often: past the first entry, which
    // held another key; and from a hole an earlier ask of the step filled.
    assert!(met.0 > 5000 && met.1 > 500, "met {met:?}");
}
