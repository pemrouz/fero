//! The row store's parts (DESIGN 2.2, 2.3; ROWSTORE parts 2 and 4), as
//! step B2 builds them: long rows and their free list, the place, the
//! chunks of places, and the parts at work together against a plain model.
//!
//! A test that reaches a rule marker calls `common::arm` first, so a stray
//! `RULE_OFF` in the shell cannot turn it red (DESIGN 1.3). One test may
//! switch `row-store.1` off: `a_new_place_takes_its_log_end_facts`, and only
//! in the copy of this binary that the test after it runs (DESIGN 5.4 gate
//! 10).

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

extern crate alloc;

use alloc::collections::BTreeMap;

use kernel::chunks::{Share, CHUNK, CHUNKS_MAX, CHUNK_BITS};
use kernel::index::{Hole, Id, Index, ID_MAX};
use kernel::{Big, Chunks, KeyWords, Place};
use wire::Version;

#[allow(dead_code, reason = "this file makes no group: it takes common's arm only")]
mod common;

/// The message a closure panicked with, or none if it returned.
fn panic_text(f: impl FnOnce()) -> Option<String> {
    let err = catch_unwind(AssertUnwindSafe(f)).err()?;
    if let Some(s) = err.downcast_ref::<String>() {
        return Some(s.clone());
    }
    Some(err.downcast_ref::<&str>().map_or_else(String::new, |s| (*s).to_string()))
}

// ---- long rows ----

#[test]
fn a_buffer_given_back_is_taken_again_with_its_room() {
    let mut big = Big::new();
    let a = big.take();
    let b = big.take();
    assert_eq!((a, b), (0, 1));
    big.bytes_mut(a).extend_from_slice(&[7; 1000]);
    big.bytes_mut(b).extend_from_slice(b"long");
    assert_eq!((big.made(), big.held(), big.spare()), (2, 2, 0));
    big.give(a);
    assert_eq!((big.made(), big.held(), big.spare()), (2, 1, 1));
    let again = big.take();
    assert_eq!(again, a, "the free list's buffer is taken before a new one is made");
    assert!(big.bytes(again).is_empty(), "a buffer given back is emptied");
    assert!(big.bytes_mut(again).capacity() >= 1000, "a buffer given back keeps its room");
    assert_eq!(big.bytes(b), b"long", "the other buffer is untouched");
    assert_eq!((big.made(), big.held(), big.spare()), (2, 2, 0));
}

#[test]
fn the_free_list_is_last_in_first_out() {
    let mut big = Big::new();
    let ids: Vec<u32> = (0..5).map(|_| big.take()).collect();
    assert_eq!(ids, [0, 1, 2, 3, 4]);
    for n in [1, 3, 0] {
        big.give(n);
    }
    let again: Vec<u32> = (0..4).map(|_| big.take()).collect();
    assert_eq!(again, [0, 3, 1, 5], "given back last, taken first; then a new one");
    assert_eq!((big.made(), big.held(), big.spare()), (6, 6, 0));
}

#[test]
fn a_buffer_no_row_holds_is_a_fault() {
    let gone = "row-store.1: long row buffer 0 is held by no row";
    let never = "row-store.1: long row buffer 9 is held by no row";
    let mut big = Big::new();
    let n = big.take();
    big.give(n);
    assert_eq!(panic_text(|| big.give(n)).as_deref(), Some(gone), "given back twice");
    assert_eq!(
        panic_text(|| {
            let _ = big.bytes(n);
        })
        .as_deref(),
        Some(gone),
        "read once given back"
    );
    assert_eq!(
        panic_text(|| {
            let _ = big.bytes_mut(n);
        })
        .as_deref(),
        Some(gone),
        "written once given back"
    );
    assert_eq!(
        panic_text(|| {
            let _ = big.bytes(9);
        })
        .as_deref(),
        Some(never),
        "never taken"
    );
    assert_eq!(panic_text(|| big.give(9)).as_deref(), Some(never), "never taken");
}

// ---- the place ----

/// The version at `epoch` and `seq`.
fn v(epoch: u32, seq: u64) -> Version {
    Version::new(epoch, seq).unwrap()
}

/// A place made for `key` and `value` at version (1, 5), with nothing
/// judged past it.
fn made(big: &mut Big, key: &[u8], value: &[u8]) -> Place {
    common::arm();
    let mut p = Place::EMPTY;
    p.make(big, key, value, v(1, 5), (v(1, 5), true));
    p
}

/// `n` bytes counting up from `from`.
fn run(from: u8, n: u32) -> Vec<u8> {
    (0..n).map(|i| from.wrapping_add(u8::try_from(i % 251).unwrap())).collect()
}

/// The place's key and value, read out.
fn read(p: &Place, big: &Big) -> (Vec<u8>, Vec<u8>) {
    let (mut k, mut val) = (Vec::new(), Vec::new());
    (p.key(big, &mut k).to_vec(), p.value(big, &mut val).to_vec())
}

#[test]
fn a_place_is_two_cache_lines() {
    assert_eq!(size_of::<Place>(), 128);
    assert_eq!(align_of::<Place>(), 128);
    let p = Place::EMPTY;
    assert_eq!((p.key_len(), p.value_len(), p.big()), (0, 0, None));
    assert_eq!((p.applied(), p.end()), (Version::ZERO, Version::ZERO));
    assert!(!p.here_applied() && !p.here_at_end() && !p.is_inline());
}

#[test]
fn a_short_row_is_held_in_its_place_by_the_words_design_draws() {
    let mut big = Big::new();
    let p = made(&mut big, b"ABCDEFGHij", b"0123456789");
    assert_eq!(read(&p, &big), (b"ABCDEFGHij".to_vec(), b"0123456789".to_vec()));
    assert!(p.is_inline() && p.big().is_none());
    assert_eq!(big.made(), 0, "a short row takes no buffer");
    // DESIGN 2.3: word 0 the version as applied, word 1 at the log end,
    // word 2 no take mark, word 3 no buffer and no saved copy, word 4 the
    // lengths and the flags.
    assert_eq!((p.word(0), p.word(1), p.word(2), p.word(3)), (v(1, 5).number(), v(1, 5).number(), 0, 0));
    let flags = (1 << 56) | (1 << 57) | (1 << 58);
    assert_eq!(p.word(4), 10 | (10 << 32) | flags);
    // Byte i of the 88 is in word 5 + i / 8, least significant first.
    assert_eq!(p.word(5), u64::from_le_bytes(*b"ABCDEFGH"));
    assert_eq!(p.word(6), u64::from_le_bytes(*b"ij012345"));
    assert_eq!(p.word(7) & 0xff_ffff, u64::from(u32::from_le_bytes(*b"6789")) & 0xff_ffff);
    assert_eq!(p.word(7) >> 32, 0, "a new place's bytes past the value are 0");
}

#[test]
fn the_judge_compares_a_key_word_by_word() {
    let mut big = Big::new();
    // The key's last word is shared with the value's first bytes.
    let p = made(&mut big, b"abc", b"defgh");
    assert_eq!(p.word(5), u64::from_le_bytes(*b"abcdefgh"));
    assert!(p.key_is(&big, &KeyWords::pack(b"abc")));
    for other in [&b"abd"[..], b"ab", b"abcd", b"abcdefgh", b"xbc", b""] {
        assert!(!p.key_is(&big, &KeyWords::pack(other)), "{other:?}");
    }
    // A key of whole words, and one a byte past them.
    for len in [8, 16, 9, 88, 87] {
        let key = run(b'a', len);
        let p = made(&mut big, &key, b"v");
        assert!(p.key_is(&big, &KeyWords::pack(&key)), "{len}");
        for at in [0, len / 2, len - 1] {
            let mut other = key.clone();
            other[usize::try_from(at).unwrap()] ^= 1;
            assert!(!p.key_is(&big, &KeyWords::pack(&other)), "{len} {at}");
        }
        assert!(!p.key_is(&big, &KeyWords::pack(&key[..key.len() - 1])), "{len} shorter");
    }
    assert_eq!(KeyWords::pack(b"abc").key(), b"abc");
}

#[test]
fn a_row_fits_its_place_up_to_88_bytes_of_key_and_value() {
    let key = run(b'k', 8);
    for (vlen, inline) in [(79, true), (80, true), (81, false)] {
        let mut big = Big::new();
        let value = run(b'0', vlen);
        let p = made(&mut big, &key, &value);
        assert_eq!(p.is_inline(), inline, "{} bytes", 8 + vlen);
        assert_eq!(p.big().is_some(), !inline);
        assert_eq!(big.held(), u32::from(!inline));
        assert_eq!(read(&p, &big), (key.clone(), value.clone()));
        assert_eq!(p.word(3), p.big().map_or(0, |n| u64::from(n) + 1));
        assert!(p.key_is(&big, &KeyWords::pack(&key)));
    }
}

#[test]
fn a_key_of_88_bytes_fits_its_place_only_with_no_value() {
    // The key fills all 88 bytes, so the row is inline only while its
    // value is empty: a removed row's, or a whole-row set of no bytes. Such
    // a row must still be found by its key, or the apply would give the
    // key a second place (plant X2's failure).
    let mut big = Big::new();
    let key = run(b'a', 88);
    let mut p = made(&mut big, &key, b"");
    assert!(p.is_inline() && p.big().is_none(), "88 bytes of key and none of value fit");
    assert_eq!(big.made(), 0);
    assert_eq!(read(&p, &big), (key.clone(), Vec::new()));
    assert!(p.key_is(&big, &KeyWords::pack(&key)));
    for at in [0, 44, 87] {
        let mut other = key.clone();
        other[at] ^= 1;
        assert!(!p.key_is(&big, &KeyWords::pack(&other)), "byte {at}");
    }
    assert!(!p.key_is(&big, &KeyWords::pack(&key[..87])), "a byte shorter");
    // One byte of value makes it a long row, and none makes it inline again.
    p.set_value(&mut big, b"v");
    assert!(!p.is_inline() && p.big().is_some());
    assert!(p.key_is(&big, &KeyWords::pack(&key)));
    p.set_value(&mut big, b"");
    assert!(p.is_inline() && p.big().is_none());
    assert_eq!(read(&p, &big), (key.clone(), Vec::new()));
    assert!(p.key_is(&big, &KeyWords::pack(&key)), "found again once its value is gone");
}

/// Word 3 holds a long row's buffer in its low half and the saved copy in
/// its high half (DESIGN 2.3): setting either keeps the other, as the
/// value moves apart and back. The value's bytes copy out as the place
/// reads them, onto what the buffer holds.
#[test]
fn the_saved_copy_and_a_long_rows_buffer_share_word_3() {
    let mut big = Big::new();
    let key = run(b'k', 10);
    let mut p = made(&mut big, &key, &run(b'a', 100));
    let n = p.big().expect("a long row");
    assert_eq!((p.mark(), p.saved()), (0, None));
    p.set_mark(7, Some(3));
    assert_eq!((p.mark(), p.saved(), p.big()), (7, Some(3), Some(n)));
    assert_eq!(p.word(3), (4 << 32) | u64::from(n + 1));
    p.set_value(&mut big, b"short");
    assert_eq!((p.saved(), p.big()), (Some(3), None), "the buffer goes back, the copy stays");
    p.set_value(&mut big, &run(b'b', 90));
    assert_eq!((p.saved(), p.big().is_some()), (Some(3), true), "a buffer again, the copy still");
    p.set_mark(8, None);
    assert_eq!((p.mark(), p.saved(), p.big().is_some()), (8, None, true));
    p.set_mark(9, Some(u32::MAX - 1));
    assert_eq!(p.saved(), Some(u32::MAX - 1));
    assert_eq!(read(&p, &big), (key.clone(), run(b'b', 90)));
    // The value copies out after what the buffer held, long or inline.
    let mut out = b"x".to_vec();
    p.copy_value(&big, &mut out);
    assert_eq!(out, [&b"x"[..], &run(b'b', 90)].concat());
    p.set_value(&mut big, b"inline");
    out.truncate(1);
    p.copy_value(&big, &mut out);
    assert_eq!(out, b"xinline");
    assert_eq!(
        panic_text(|| p.set_mark(1, Some(u32::MAX))).as_deref(),
        Some("row-store.3: a window saves one copy a place")
    );
}

#[test]
fn a_value_that_grows_past_its_place_moves_apart_and_comes_back() {
    let mut big = Big::new();
    let key = run(b'k', 10);
    let mut p = made(&mut big, &key, &run(b'a', 78));
    assert!(p.is_inline());
    p.set_value(&mut big, &run(b'b', 79));
    assert!(!p.is_inline());
    assert_eq!(p.big(), Some(0));
    assert_eq!(read(&p, &big), (key.clone(), run(b'b', 79)));
    assert!(p.key_is(&big, &KeyWords::pack(&key)), "the place keeps the key's first bytes");
    p.set_value(&mut big, &run(b'c', 500));
    assert_eq!(p.big(), Some(0), "a long row keeps its buffer as it grows");
    assert_eq!(read(&p, &big), (key.clone(), run(b'c', 500)));
    p.set_value(&mut big, b"small");
    assert!(p.is_inline());
    assert_eq!((p.big(), p.word(3)), (None, 0));
    assert_eq!((big.held(), big.spare()), (0, 1), "the buffer goes back to the free list");
    assert_eq!(read(&p, &big), (key.clone(), b"small".to_vec()));
    let q = made(&mut big, b"other", &run(b'd', 100));
    assert_eq!(q.big(), Some(0), "the next long row takes the buffer given back");
    assert_eq!(big.spare(), 0);
}

#[test]
fn a_key_longer_than_its_place_is_kept_apart_with_its_value() {
    let mut big = Big::new();
    let key = run(b'K', 200);
    let mut p = made(&mut big, &key, b"tiny");
    assert!(!p.is_inline());
    assert_eq!(p.key_len(), 200);
    assert_eq!(read(&p, &big), (key.clone(), b"tiny".to_vec()));
    assert!(p.key_is(&big, &KeyWords::pack(&key)));
    for at in [3, 87, 88, 150, 199] {
        let mut other = key.clone();
        other[at] ^= 1;
        assert!(!p.key_is(&big, &KeyWords::pack(&other)), "byte {at}");
    }
    // The key's first 88 bytes stay in the words, for the judge.
    assert_eq!(p.word(5), u64::from_le_bytes(key[..8].try_into().unwrap()));
    assert_eq!(p.word(15), u64::from_le_bytes(key[80..88].try_into().unwrap()));
    // A value of no bytes is still a long row: the key alone does not fit.
    p.set_value(&mut big, b"");
    assert!(!p.is_inline());
    assert_eq!(read(&p, &big), (key.clone(), Vec::new()));
    assert!(p.key_is(&big, &KeyWords::pack(&key)), "a value's bytes are not the key's");
    p.set_value(&mut big, &run(b'v', 1000));
    assert_eq!(read(&p, &big), (key.clone(), run(b'v', 1000)));
    assert_eq!(big.made(), 1);
}

#[test]
fn a_field_edit_of_the_same_length_touches_only_the_words_it_covers() {
    let mut big = Big::new();
    let key = run(b'k', 6);
    let value = run(b'a', 60);
    let mut p = made(&mut big, &key, &value);
    let before = p;
    p.write_at(&mut big, 13, b"XYZW");
    let mut want = value.clone();
    want[13..17].copy_from_slice(b"XYZW");
    assert_eq!(read(&p, &big), (key.clone(), want));
    // The bytes are 19 to 22 of the 88: all in word 5 + 2.
    for k in 0..16 {
        assert_eq!(p.word(k) == before.word(k), k != 7, "word {k}");
    }
    // Across a word's end: bytes 22 to 25 are in words 7 and 8.
    let before = p;
    p.write_at(&mut big, 16, b"0123");
    for k in 0..16 {
        assert_eq!(p.word(k) == before.word(k), k != 7 && k != 8, "word {k}");
    }
    // In a long row, the edit is made in its buffer.
    let mut q = made(&mut big, &key, &run(b'a', 300));
    q.write_at(&mut big, 250, b"END");
    let mut want = run(b'a', 300);
    want[250..253].copy_from_slice(b"END");
    assert_eq!(read(&q, &big), (key, want));
}

/// The 88 bytes of a place's words 5 to 15, as they sit.
fn held(p: &Place) -> Vec<u8> {
    (5..16).flat_map(|k| p.word(k).to_le_bytes()).collect()
}

#[test]
fn a_write_at_any_start_of_any_length_keeps_every_other_byte() {
    // A write puts the part word at its start and the part word at its end
    // by one load each where it holds eight bytes or more, and byte by byte
    // where it is shorter. Either way it writes its own bytes and keeps
    // every other byte of the 88: here every start and every length of an
    // edit in place, and every length of a whole value, against the same
    // write made on plain bytes.
    let mut big = Big::new();
    for klen in [1, 3, 7, 8, 9, 15, 16, 21] {
        let key = run(b'k', klen);
        let full = run(0x80, 88 - klen);
        for at in 0..88 - klen {
            for len in 0..=88 - klen - at {
                let mut p = made(&mut big, &key, &full);
                let mut want = held(&p);
                let bytes = run(1, len);
                let from = usize::try_from(klen + at).unwrap();
                want[from..from + bytes.len()].copy_from_slice(&bytes);
                p.write_at(&mut big, at, &bytes);
                assert_eq!(held(&p), want, "key {klen}, an edit of {len} at {at}");
            }
        }
        for len in 0..=88 - klen {
            let mut p = made(&mut big, &key, &full);
            let mut want = held(&p);
            let value = run(1, len);
            let from = usize::try_from(klen).unwrap();
            want[from..from + value.len()].copy_from_slice(&value);
            p.set_value(&mut big, &value);
            assert_eq!(held(&p), want, "key {klen}, a value of {len}");
            assert_eq!(read(&p, &big), (key.clone(), value));
        }
    }
}

#[test]
fn a_read_gives_a_rows_bytes_whichever_cache_line_they_end_in() {
    // A read copies a fixed count of the place's words to the stack: the
    // three of its first cache line when the bytes end there, else all
    // eleven. Every key length with every value length beside it, across
    // that line's edge at byte 24, reads back whole: the key, the value,
    // and the value appended after bytes a buffer already holds.
    let mut big = Big::new();
    for klen in 1..=40 {
        let key = run(b'k', klen);
        for vlen in 0..=88 - klen {
            let value = run(0x30, vlen);
            let p = made(&mut big, &key, &value);
            assert_eq!(read(&p, &big), (key.clone(), value.clone()), "key {klen}, value {vlen}");
            let mut out = vec![7, 7];
            p.copy_value(&big, &mut out);
            assert_eq!(out, [&[7, 7][..], &value].concat(), "key {klen}, value {vlen}, appended");
        }
    }
}

#[test]
fn an_edit_past_the_value_is_refused() {
    let mut big = Big::new();
    let mut p = made(&mut big, b"key", b"0123");
    let stay = "row-store.1: an edit in place stays inside the value";
    assert_eq!(panic_text(|| p.write_at(&mut big, 2, b"abc")).as_deref(), Some(stay));
    assert_eq!(panic_text(|| p.write_at(&mut big, u32::MAX, b"a")).as_deref(), Some(stay));
    p.write_at(&mut big, 4, b"");
    assert_eq!(read(&p, &big).1, b"0123");
}

#[test]
fn a_shorter_value_writes_only_the_words_it_covers() {
    // DESIGN 2.3: the apply writes only the words the new value covers. A
    // value that shrinks writes its own bytes and leaves the rest of the
    // words as they were, holding the longer value's old bytes.
    let mut big = Big::new();
    let mut p = made(&mut big, b"abc", &run(b'z', 80));
    let before = p;
    p.set_value(&mut big, b"de");
    assert_eq!(read(&p, &big), (b"abc".to_vec(), b"de".to_vec()));
    // The key's 3 bytes and the value's 2 are bytes 0 to 4: all in word 5,
    // whose last 3 bytes keep the old value's.
    let mut w5 = before.word(5).to_le_bytes();
    w5[3..5].copy_from_slice(b"de");
    assert_eq!(p.word(5), u64::from_le_bytes(w5));
    for k in 6..16 {
        assert_ne!(before.word(k), 0, "word {k} held the old value");
        assert_eq!(p.word(k), before.word(k), "word {k} is not written");
    }
    // Of the facts, only word 4 moves: the value's length.
    for k in 0..4 {
        assert_eq!(p.word(k), before.word(k), "word {k}");
    }
    assert_eq!(p.value_len(), 2);
}

#[test]
fn bytes_a_longer_value_left_are_never_read() {
    let mut big = Big::new();
    let mut p = made(&mut big, b"abc", &run(b'z', 85));
    p.set_value(&mut big, b"d");
    assert_eq!(read(&p, &big), (b"abc".to_vec(), b"d".to_vec()));
    assert!(p.key_is(&big, &KeyWords::pack(b"abc")));
    assert!(!p.key_is(&big, &KeyWords::pack(b"abcd")));
    // A removed row's place keeps its key; its value has no bytes.
    p.set_value(&mut big, b"");
    p.set_applied(v(1, 6), false);
    p.set_end(v(1, 6), false);
    assert_eq!(read(&p, &big), (b"abc".to_vec(), Vec::new()));
    assert!(!p.here_applied() && !p.here_at_end());
    assert_eq!((p.applied(), p.end()), (v(1, 6), v(1, 6)));
}

#[test]
fn a_log_end_not_past_a_record_meets_the_applied_facts() {
    // The apply of the record of version `v` brings the log end to the
    // applied facts unless the judge moved it past `v`: the version and
    // the presence both, for a row there and for one taken out.
    let mut big = Big::new();
    for here in [true, false] {
        for (end, end_here) in [(v(1, 4), true), (v(1, 5), false), (v(1, 6), true), (v(2, 0), false)] {
            let mut p = made(&mut big, b"key", b"0123");
            p.set_applied(v(1, 5), here);
            p.set_end(end, end_here);
            let mut want = p;
            if want.end() <= v(1, 5) {
                want.set_end(want.applied(), want.here_applied());
            }
            p.meet_end(v(1, 5));
            for k in 0..16 {
                assert_eq!(p.word(k), want.word(k), "word {k}: here {here}, the log end {end:?} {end_here}");
            }
            let past = end > v(1, 5);
            assert_eq!((p.end(), p.here_at_end()), if past { (end, end_here) } else { (v(1, 5), here) });
        }
    }
}

#[test]
fn a_place_is_given_to_one_key_once() {
    let mut big = Big::new();
    let mut p = made(&mut big, b"first", b"1");
    let once = "row-store.1: a place is given to one key only, once";
    assert_eq!(panic_text(|| p.make(&mut big, b"second", b"2", v(1, 6), (v(1, 6), true))).as_deref(), Some(once));
    assert_eq!(read(&p, &big), (b"first".to_vec(), b"1".to_vec()));
    let mut q = Place::EMPTY;
    let empty = "row-store.1: a key is 1 to 16777215 bytes, not 0";
    assert_eq!(panic_text(|| q.make(&mut big, b"", b"2", v(1, 6), (v(1, 6), true))).as_deref(), Some(empty));
    let none = "row-store.1: a value is set on a place that has a key";
    assert_eq!(panic_text(|| q.set_value(&mut big, b"2")).as_deref(), Some(none));
}

/// Set in the copy of this test binary that
/// `row_store_1_switched_off_turns_the_new_place_check_red` runs.
#[cfg(feature = "switch")]
const COPY: &str = "KERNEL_STORE_TEST_COPY";

/// Every rule on; or, in the copy of this binary the bite test runs,
/// `row-store.1` off.
fn arm_unless_copy() {
    #[cfg(feature = "switch")]
    if std::env::var_os(COPY).is_some() {
        rule::switch_off("row-store.1");
        return;
    }
    common::arm();
}

#[test]
fn a_new_place_takes_its_log_end_facts() {
    // row-store.1: on a leader, later records of a key may be judged
    // before its first record is applied, so the key's version and
    // presence at the log end are past the record's. The new place takes
    // them, since the judge reads the place from then on (plant X1).
    arm_unless_copy();
    let mut big = Big::new();
    let mut p = Place::EMPTY;
    p.make(&mut big, b"user:7", b"{}", v(1, 5), (v(1, 9), false));
    assert_eq!((p.applied(), p.here_applied()), (v(1, 5), true), "the place holds the record's version as applied");
    assert_eq!(
        (p.end(), p.here_at_end()),
        (v(1, 9), false),
        "row-store.1: a new place holds its key's version and presence at the log end"
    );
}

#[cfg(feature = "switch")]
#[test]
fn row_store_1_switched_off_turns_the_new_place_check_red() {
    // No input of the kernel's door reaches a place before the apply
    // (step B4), so no event table can show row-store.1's first marker
    // bite yet. This test shows it: it runs the check above in a copy of
    // this binary with row-store.1 switched off, and wants it red there
    // (DESIGN 5.4 gate 10). It stays after B4: switched off, the id's site
    // in apply.rs can turn a table red alone, which says nothing of this
    // site.
    if std::env::var_os(COPY).is_some() {
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_new_place_takes_its_log_end_facts", "--test-threads", "1"])
        .env(COPY, "1")
        .env_remove("RULE_OFF")
        .env_remove("RULE_HIT_FILE")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(
        !out.status.success()
            && text.contains(" 1 failed;")
            && text.contains("row-store.1: a new place holds its key's version and presence at the log end"),
        "the copy with row-store.1 off:\n{text}"
    );
}

// ---- chunks of places ----

#[test]
fn a_row_number_is_its_chunk_times_the_size_plus_its_place() {
    assert_eq!((CHUNK_BITS, CHUNK), (10, 1024));
    assert_eq!(Chunks::row(0, 0), 0);
    assert_eq!(Chunks::row(3, 5), 3 * 1024 + 5);
    assert_eq!(CHUNKS_MAX, (1 << 21) - 1);
    assert!(Chunks::row(CHUNKS_MAX - 1, CHUNK - 1) <= ID_MAX, "the last row number is an id the index holds");
}

#[test]
fn a_region_takes_whole_chunks_and_two_regions_share_the_list() {
    let mut c = Chunks::new();
    let (mut a, mut b) = (Share::new(), Share::new());
    let first: Vec<u32> = (0..CHUNK).map(|_| a.give(&mut c)).collect();
    assert_eq!(first, (0..CHUNK).collect::<Vec<_>>());
    assert_eq!(c.count(), 1);
    assert_eq!(b.give(&mut c), CHUNK, "b's first place is in a chunk of its own");
    assert_eq!(a.give(&mut c), 2 * CHUNK, "a's chunk is full, so it takes the next");
    assert_eq!(b.give(&mut c), CHUNK + 1, "b goes on filling its own chunk");
    assert_eq!(c.count(), 3);
    assert_eq!((a.given(), b.given()), (CHUNK + 1, 2));
    assert_eq!((a.row(CHUNK), a.row(CHUNK + 1)), (Some(2 * CHUNK), None));
    assert_eq!((b.row(1), b.row(2)), (Some(CHUNK + 1), None));
    // Each holds the places it gave, and no other: not the other's, not
    // one past its last, not one in a chunk never taken.
    assert!(a.holds(0) && a.holds(CHUNK - 1) && a.holds(2 * CHUNK));
    assert!(!a.holds(CHUNK) && !a.holds(2 * CHUNK + 1) && !a.holds(5 * CHUNK));
    assert!(b.holds(CHUNK) && b.holds(CHUNK + 1) && !b.holds(CHUNK + 2) && !b.holds(0));
    assert!(!Share::new().holds(0));
}

#[test]
fn the_list_grows_by_a_chunk_and_never_moves_a_place() {
    common::arm();
    let mut c = Chunks::new();
    let mut s = Share::new();
    let mut big = Big::new();
    let row = s.give(&mut c);
    c.place_mut(row).make(&mut big, b"first", b"1", v(1, 1), (v(1, 1), true));
    let at = core::ptr::from_ref(c.place(row));
    for _ in 0..40 * CHUNK {
        let _ = s.give(&mut c);
    }
    assert_eq!(c.count(), 41);
    assert!(core::ptr::eq(at, c.place(row)), "the place is where it was");
    assert_eq!(read(c.place(row), &big), (b"first".to_vec(), b"1".to_vec()));
    let last = s.row(40 * CHUNK).unwrap();
    assert_eq!((last, c.place(last).key_len()), (40 * CHUNK, 0), "a new chunk's places are empty");
}

#[test]
fn a_row_in_a_chunk_not_taken_is_a_fault() {
    let mut c = Chunks::new();
    let gone = "row-store.1: row 5 is in a chunk not taken";
    assert_eq!(
        panic_text(|| {
            let _ = c.place(5);
        })
        .as_deref(),
        Some(gone)
    );
    let _ = c.take();
    let past = "row-store.1: row 1024 is in a chunk not taken";
    assert_eq!(
        panic_text(|| {
            let _ = c.place_mut(CHUNK);
        })
        .as_deref(),
        Some(past)
    );
}

// ---- the parts together, against a plain model ----

/// One region: its share of the chunks, its key index and its long rows.
struct Region {
    share: Share,
    index: Index,
    big: Big,
}

impl Region {
    /// The row of `key`, or the hole where its index entry goes.
    fn find(&self, c: &Chunks, key: &[u8]) -> Result<u32, Hole> {
        let k = KeyWords::pack(key);
        let found = self.index.find(self.index.hash(key), |id| match id {
            Id::Row(r) => c.place(r).key_is(&self.big, &k),
            Id::Overlay(_) => panic!("no overlay id in this run"),
        });
        found.map(|id| match id {
            Id::Row(r) => r,
            Id::Overlay(_) => panic!("no overlay id in this run"),
        })
    }
}

/// A small seeded sequence of numbers (xorshift64).
struct Draws(u64);

impl Draws {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }

    fn small(&mut self, n: u64) -> u32 {
        u32::try_from(self.below(n)).unwrap()
    }
}

/// Region `r`'s key number `n`: short; or one in 7 longer than a place;
/// or one in 7 exactly 88 bytes, inline only with no value.
fn key_of(r: u32, n: u32) -> Vec<u8> {
    let mut key = format!("r{r}/k{n}").into_bytes();
    if n.is_multiple_of(7) {
        key.extend(run(u8::try_from(n % 200).unwrap(), 90 + n % 110));
    } else if n % 7 == 3 {
        key.resize(88, u8::try_from(n % 251).unwrap());
    }
    key
}

/// What the model holds for one key: its value, its version and whether
/// the row is there.
type Fact = (Vec<u8>, Version, bool);

#[test]
fn many_steps_on_two_regions_agree_with_a_plain_model() {
    common::arm();
    for seed in 1..=4u64 {
        let mut d = Draws(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let mut c = Chunks::new();
        let mut regions: Vec<Region> = (0..2)
            .map(|_| Region { share: Share::new(), index: Index::new(kernel::index::Key::FIXED), big: Big::new() })
            .collect();
        let mut model: BTreeMap<(u32, Vec<u8>), (u32, Fact)> = BTreeMap::new();
        for step in 1..=20_000u64 {
            let r = d.small(2);
            let key = key_of(r, d.small(400));
            let at = v(1, step);
            let region = &mut regions[usize::try_from(r).unwrap()];
            let found = region.find(&c, &key);
            let known = model.get(&(r, key.clone()));
            assert_eq!(found.ok(), known.map(|k| k.0), "seed {seed} step {step}: the key's row");
            match (d.below(10), found) {
                // A whole-row set, of a value from empty to well past a place.
                (0..=5, found) => {
                    let len = if d.below(2) == 0 { d.small(60) } else { d.small(300) };
                    let value = run(u8::try_from(step % 256).unwrap(), len);
                    let row = match found {
                        Ok(row) => {
                            let p = c.place_mut(row);
                            p.set_value(&mut region.big, &value);
                            p.set_applied(at, true);
                            p.set_end(at, true);
                            row
                        }
                        Err(hole) => {
                            let row = region.share.give(&mut c);
                            c.place_mut(row).make(&mut region.big, &key, &value, at, (at, true));
                            region.index.put(hole, Id::Row(row));
                            row
                        }
                    };
                    model.insert((r, key), (row, (value, at, true)));
                }
                // A remove: the key keeps its place, with no value.
                (6..=7, Ok(row)) => {
                    let p = c.place_mut(row);
                    p.set_value(&mut region.big, b"");
                    p.set_applied(at, false);
                    p.set_end(at, false);
                    model.insert((r, key), (row, (Vec::new(), at, false)));
                }
                // A field edit of the same length, inside the value.
                (8..=9, Ok(row)) => {
                    let (_, (value, _, here)) = model.get_mut(&(r, key)).unwrap();
                    if value.is_empty() {
                        continue;
                    }
                    let from = d.small(u64::try_from(value.len()).unwrap());
                    let len = d.small(u64::from(u32::try_from(value.len()).unwrap() - from)) + 1;
                    let bytes = run(b'#', len);
                    c.place_mut(row).write_at(&mut region.big, from, &bytes);
                    let from = usize::try_from(from).unwrap();
                    value[from..from + bytes.len()].copy_from_slice(&bytes);
                    assert!(*here);
                }
                _ => {}
            }
        }
        // Every key reads back as the model has it, from the row it was
        // first given; each long row holds one buffer and no other does.
        for (r, region) in regions.iter().enumerate() {
            let r = u32::try_from(r).unwrap();
            let mut long = 0;
            let mut keys = 0;
            for ((_, key), (row, (value, at, here))) in model.range((r, Vec::new())..(r + 1, Vec::new())) {
                let p = c.place(*row);
                assert_eq!(region.find(&c, key).ok(), Some(*row));
                assert_eq!(read(p, &region.big), (key.clone(), value.clone()), "seed {seed}");
                assert_eq!((p.applied(), p.end(), p.here_applied(), p.here_at_end()), (*at, *at, *here, *here));
                assert_eq!(p.is_inline(), key.len() + value.len() <= 88);
                long += u32::from(!p.is_inline());
                keys += 1;
            }
            assert_eq!(region.big.held(), long, "seed {seed} region {r}: one buffer a long row");
            assert_eq!(
                (region.share.given(), region.index.len()),
                (keys, keys),
                "seed {seed} region {r}: one place a key"
            );
        }
    }
}
