//! The row store's parts (DESIGN 2.2, 2.3; ROWSTORE parts 2 and 4), as
//! step B2 builds them: long rows and their free list, and the place.
//!
//! A test that reaches a rule marker calls `common::arm` first, so a stray
//! `RULE_OFF` in the shell cannot turn it red (DESIGN 1.3). One test may
//! switch `row-store.1` off: `a_new_place_takes_its_log_end_facts`, and only
//! in the copy of this binary that the test after it runs (DESIGN 5.4 gate
//! 10).

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use kernel::{Big, KeyWords, Place};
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
    // word 2 B8's, word 3 no buffer, word 4 the lengths and the flags.
    assert_eq!((p.word(0), p.word(1), p.word(2), p.word(3)), (v(1, 5).number(), v(1, 5).number(), 0, 0));
    let flags = (1 << 56) | (1 << 57) | (1 << 58);
    assert_eq!(p.word(4), 10 | (10 << 32) | flags);
    // Byte i of the 88 is in word 5 + i / 8, least significant first.
    assert_eq!(p.word(5), u64::from_le_bytes(*b"ABCDEFGH"));
    assert_eq!(p.word(6), u64::from_le_bytes(*b"ij012345"));
    assert_eq!(p.word(7) & 0xff_ffff, u64::from(u32::from_le_bytes(*b"6789")) & 0xff_ffff);
    assert_eq!(p.word(7) >> 32, 0, "bytes past the value are left as they were");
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
    // (DESIGN 5.4 gate 10).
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
