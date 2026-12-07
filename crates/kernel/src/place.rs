//! One place: a row's fixed spot in the row store (`row-store.1`; ROWSTORE
//! parts 2 and 4; DESIGN 2.3).
//!
//! A place is 128 bytes, two cache lines, held as sixteen `u64` words. In
//! slice 1b each word becomes one a reader on another thread can read with
//! no lock and no `unsafe` (ROWSTORE part 2); holding bytes here would hide
//! that cost from slice 1a's pins (DESIGN 0, pick 10). The first five words
//! are the row's facts:
//!
//! | Word | Holds |
//! |---|---|
//! | 0 | `va`: the version as applied, as its number (SHAPES 3.2) |
//! | 1 | `ve`: the version at the log end |
//! | 2 | the take mark: the number of the newest window in which the apply edited the place, or made it; 0 for none |
//! | 3 | where a long row's bytes are, in its low 32 bits: its buffer in [`Big`], plus 1, 0 for none; where its saved copy is, in its high 32 bits: the copy's number in the window, plus 1, 0 for none |
//! | 4 | the value's length (bits 0 to 31), the key's length (bits 32 to 55), and the flags: here applied (`pa`), here at the log end (`pe`), inline, bytes may sit in the applied value (`ba`), a record judged past the applied version may hold bytes (`bp`) |
//!
//! Words 5 to 15 hold 88 bytes: always the key's first 88 bytes, and, when
//! the key and the value fit in 88 bytes together, the value right after
//! the key. Such a row is **inline**. A row that does not fit is a **long
//! row**: its key and value are kept apart, in a buffer of [`Big`], and the
//! place keeps the key's first bytes for the judge. Byte `i` of the 88 is
//! in word `5 + i / 8`, at bits `8 * (i % 8)`: least significant first, as
//! SHAPES writes numbers.
//!
//! **Lean words** (DESIGN 2.3). Safe Rust reads a word's bytes only by
//! shifting them out, so the code is written to touch few words:
//! - the judge packs a key into [`KeyWords`] once and compares it word by
//!   word, the last word masked, since the value's first bytes may share it;
//! - a write touches only the words its bytes cover, and keeps the other
//!   bytes of the first and the last of them, so a field edit of the same
//!   length stays in place;
//! - bytes past the key and the value are never read, and may hold bytes a
//!   longer value left there.
//!
//! **The mark and the saved copy** (ROWSTORE part 2; DESIGN 2.3). A read
//! as of the last take reads a place the open window has edited through
//! the copy saved before its first edit (`window.rs`). Words 2 and 3 say
//! which: the mark names the window, and word 3's high half the copy. A
//! copy holds the value's bytes as [`Place::value`] reads them, never the
//! words, since the bytes past a row's key and value depend on its history.
//!
//! A place is given to a key at the key's first apply, and in slice 1 never
//! to another key (`row-store.7` is slice 3), so [`Place::make`] refuses a
//! place that already has a key. The judge reads word 1 and `pe`, and for
//! a field write `ba` and `bp`, which say when it must look for bytes on
//! the write's path (DESIGN 2.5; `judge.rs`).

use alloc::vec::Vec;

use rule::rule;
use wire::num::{ix, ix64, len32};
use wire::Version;

use crate::big::Big;

/// Bytes of key and value a place holds itself.
pub const INLINE: u32 = 88;

/// The longest key a place takes: its length has 24 bits in word 4.
pub const KEY_MAX: u32 = (1 << 24) - 1;

/// The words a place holds.
const WORDS: u32 = 16;

/// The words of bytes, after the five of facts.
const BYTE_WORDS: u32 = 11;

/// Where the words of bytes start.
const BYTES_AT: u32 = WORDS - BYTE_WORDS;

/// The words of bytes in the place's first cache line, after the facts.
const LINE_WORDS: u32 = WORDS / 2 - BYTES_AT;

/// The facts' words.
const VA: u32 = 0;
const VE: u32 = 1;
const MARK: u32 = 2;
const BIG: u32 = 3;
const META: u32 = 4;

/// Word 3's halves: a long row's buffer in the low one, the saved copy in
/// the high one.
const LOW: u64 = (1 << 32) - 1;
const SAVED_SHIFT: u32 = 32;

/// Word 4's flags: here applied, here at the log end, inline, bytes may
/// sit in the applied value, a record judged past the applied version may
/// hold bytes.
const PA: u64 = 1 << 56;
const PE: u64 = 1 << 57;
const IN: u64 = 1 << 58;
const BA: u64 = 1 << 59;
const BP: u64 = 1 << 60;

// `Place::meet_end` copies `PA` up into `PE` by one shift.
const _: () = assert!(PE == PA << 1);

/// Word 4's two lengths.
const VALUE_LEN: u64 = (1 << 32) - 1;
const KEY_SHIFT: u32 = 32;

/// One place: sixteen words, two whole cache lines.
#[repr(C, align(128))]
#[derive(Clone, Copy, Debug)]
pub struct Place {
    w: [u64; 16],
}

impl Default for Place {
    fn default() -> Place {
        Place::EMPTY
    }
}

impl Place {
    /// A place no key has been given.
    pub const EMPTY: Place = Place { w: [0; 16] };

    /// Word `k`, as it is: for tests. A saved copy, a digest and a trace
    /// read a row through [`Place::key`] and [`Place::value`] instead.
    ///
    /// # Panics
    /// If `k` is 16 or more.
    #[must_use]
    pub fn word(&self, k: u32) -> u64 {
        self.w[ix(k)]
    }

    /// The version as applied.
    #[must_use]
    pub fn applied(&self) -> Version {
        version(self.w[ix(VA)])
    }

    /// The version at the log end.
    #[must_use]
    pub fn end(&self) -> Version {
        version(self.w[ix(VE)])
    }

    /// Whether the row is there, as applied.
    #[must_use]
    pub fn here_applied(&self) -> bool {
        self.meta() & PA != 0
    }

    /// Whether the row is there at the log end.
    #[must_use]
    pub fn here_at_end(&self) -> bool {
        self.meta() & PE != 0
    }

    /// Whether bytes (value tag 10) may sit in the applied value, at any
    /// depth: false only when no value the apply wrote since the last
    /// whole-row set or whole remove held bytes, so it can be true with
    /// none left.
    #[must_use]
    pub fn bytes_applied(&self) -> bool {
        self.meta() & BA != 0
    }

    /// Sets whether bytes may sit in the applied value.
    pub fn set_bytes_applied(&mut self, on: bool) {
        self.set_flag(BA, on);
    }

    /// Whether a record judged past the applied version may hold bytes. It
    /// means something only while the log end is past the applied version:
    /// once they meet, no such record is left, whatever it says.
    #[must_use]
    pub fn bytes_pending(&self) -> bool {
        self.meta() & BP != 0
    }

    /// Sets whether a record judged past the applied version may hold
    /// bytes.
    pub fn set_bytes_pending(&mut self, on: bool) {
        self.set_flag(BP, on);
    }

    /// Whether the key and the value are both in the place's words.
    #[must_use]
    pub fn is_inline(&self) -> bool {
        self.meta() & IN != 0
    }

    /// The key's length in bytes; 0 for a place no key has been given.
    #[must_use]
    pub fn key_len(&self) -> u32 {
        u32::try_from((self.meta() >> KEY_SHIFT) & u64::from(KEY_MAX)).unwrap_or(0)
    }

    /// The value's length in bytes.
    #[must_use]
    pub fn value_len(&self) -> u32 {
        u32::try_from(self.meta() & VALUE_LEN).unwrap_or(0)
    }

    /// The buffer of [`Big`] that holds a long row, or none for a row
    /// inline.
    #[must_use]
    pub fn big(&self) -> Option<u32> {
        let n = self.w[ix(BIG)] & LOW;
        (n != 0).then(|| u32::try_from(n - 1).unwrap_or(u32::MAX))
    }

    /// The take mark: the number of the newest window in which the apply
    /// edited the place, or made it; 0 for none.
    #[must_use]
    pub fn mark(&self) -> u64 {
        self.w[ix(MARK)]
    }

    /// The number of the place's saved copy in the window its mark names,
    /// or none: the place was made in that window.
    #[must_use]
    pub fn saved(&self) -> Option<u32> {
        let n = self.w[ix(BIG)] >> SAVED_SHIFT;
        (n != 0).then(|| u32::try_from(n - 1).unwrap_or(u32::MAX))
    }

    /// Marks the place as edited in window `window`, with its saved copy's
    /// number there, or none for a place made in it.
    ///
    /// # Panics
    /// If the copy's number is `u32::MAX`: a window saves at most one copy
    /// a place, and a region has fewer places.
    pub fn set_mark(&mut self, window: u64, saved: Option<u32>) {
        let k = saved.map_or(0, |k| k.checked_add(1).expect("row-store.3: a window saves one copy a place"));
        self.w[ix(MARK)] = window;
        self.w[ix(BIG)] = (self.w[ix(BIG)] & LOW) | (u64::from(k) << SAVED_SHIFT);
    }

    /// Sets the version and the presence as applied.
    pub fn set_applied(&mut self, v: Version, here: bool) {
        self.w[ix(VA)] = v.number();
        self.set_flag(PA, here);
    }

    /// Brings a log end that is not past `v` to the applied facts, the
    /// version and the presence both: what the apply of the record of
    /// version `v` leaves, unless the judge has moved the log end past it.
    /// A version's order is its number's (`wire`'s `Version`), so the two
    /// words compare as they sit.
    pub fn meet_end(&mut self, v: Version) {
        if self.w[ix(VE)] <= v.number() {
            self.w[ix(VE)] = self.w[ix(VA)];
            // `PE` is the bit above `PA`.
            let m = self.w[ix(META)];
            self.w[ix(META)] = (m & !PE) | ((m & PA) << 1);
        }
    }

    /// Sets the version and the presence at the log end.
    pub fn set_end(&mut self, v: Version, here: bool) {
        self.w[ix(VE)] = v.number();
        self.set_flag(PE, here);
    }

    /// Gives this empty place to `key`, at the key's first apply, a
    /// whole-row set of `value` at version `applied`. `end` is the key's
    /// version and presence at the log end, which the caller finds where
    /// the judge left them (the overlay, from step B5); with nothing judged
    /// past this record they are `applied` and true.
    ///
    /// # Panics
    /// If the place already has a key (`row-store.7` is slice 3), if `key`
    /// is empty, or longer than [`KEY_MAX`] bytes.
    pub fn make(&mut self, big: &mut Big, key: &[u8], value: &[u8], applied: Version, end: (Version, bool)) {
        assert!(self.key_len() == 0, "row-store.1: a place is given to one key only, once");
        let klen = match len32(key) {
            Some(n) if (1..=KEY_MAX).contains(&n) => n,
            _ => panic!("row-store.1: a key is 1 to {KEY_MAX} bytes, not {}", key.len()),
        };
        put(self.bytes_mut(), 0, &key[..ix(klen.min(INLINE))]);
        self.w[ix(META)] = u64::from(klen) << KEY_SHIFT;
        if klen > INLINE {
            let n = big.take();
            big.bytes_mut(n).extend_from_slice(key);
            self.set_big(Some(n));
        }
        self.set_value(big, value);
        self.set_applied(applied, true);
        // A new place holds its key's log-end facts, not only its first
        // record's: later records of the key may be judged already, on a
        // leader, and the judge reads the place from now on.
        let (ve, pe) = rule!("row-store.1", end, off = (applied, true));
        self.set_end(ve, pe);
    }

    /// Whether the place's key is `k`'s.
    #[must_use]
    pub fn key_is(&self, big: &Big, k: &KeyWords<'_>) -> bool {
        let klen = self.key_len();
        if klen != k.len {
            return false;
        }
        let head = klen.min(INLINE);
        let (full, rest) = (head / 8, head % 8);
        let mine = self.bytes();
        if mine[..ix(full)] != k.w[..ix(full)] {
            return false;
        }
        if rest != 0 && (mine[ix(full)] ^ k.w[ix(full)]) & low_bytes(rest) != 0 {
            return false;
        }
        klen <= INLINE || self.big().is_some_and(|n| big.bytes(n)[ix(INLINE)..ix(klen)] == k.key[ix(INLINE)..])
    }

    /// The key's bytes: from the long row's buffer, or unpacked into `out`
    /// (emptied first).
    #[must_use]
    pub fn key<'a>(&'a self, big: &'a Big, out: &'a mut Vec<u8>) -> &'a [u8] {
        let klen = self.key_len();
        match self.big() {
            Some(n) => &big.bytes(n)[..ix(klen)],
            None => {
                out.clear();
                get(self.bytes(), 0, klen, out);
                out
            }
        }
    }

    /// The value's bytes: from the long row's buffer, or unpacked into
    /// `out` (emptied first).
    #[must_use]
    pub fn value<'a>(&'a self, big: &'a Big, out: &'a mut Vec<u8>) -> &'a [u8] {
        let (klen, vlen) = (self.key_len(), self.value_len());
        match self.big() {
            Some(n) => &big.bytes(n)[ix(klen)..ix64(u64::from(klen) + u64::from(vlen))],
            None => {
                out.clear();
                get(self.bytes(), klen, vlen, out);
                out
            }
        }
    }

    /// The value's bytes, as [`Place::value`] reads them, with no heap
    /// call: from the long row's buffer, or unpacked into `room`, which
    /// holds an inline row's words.
    #[must_use]
    pub fn value_in<'a>(&'a self, big: &'a Big, room: &'a mut [u8; ix(INLINE)]) -> &'a [u8] {
        let (klen, vlen) = (self.key_len(), self.value_len());
        match self.big() {
            Some(n) => &big.bytes(n)[ix(klen)..ix64(u64::from(klen) + u64::from(vlen))],
            None => {
                for (b, w) in room.chunks_exact_mut(8).zip(self.bytes()) {
                    b.copy_from_slice(&w.to_le_bytes());
                }
                &room[ix(klen)..ix(klen + vlen)]
            }
        }
    }

    /// Appends the value's bytes to `out`, as [`Place::value`] reads them,
    /// keeping what `out` holds: a saved copy, and a notice's bytes.
    pub fn copy_value(&self, big: &Big, out: &mut Vec<u8>) {
        let (klen, vlen) = (self.key_len(), self.value_len());
        match self.big() {
            Some(n) => out.extend_from_slice(&big.bytes(n)[ix(klen)..ix64(u64::from(klen) + u64::from(vlen))]),
            None => get(self.bytes(), klen, vlen, out),
        }
    }

    /// Sets the whole value, keeping the key. A value that fits beside the
    /// key goes into the place's words, touching only the words it covers,
    /// and a long row's buffer, if the row had one, goes back to `big`.
    /// Else key and value go to a long row's buffer. An empty value is a
    /// removed row's: the key and the place stay (`row-store.7`).
    ///
    /// # Panics
    /// If the place has no key, or the value is past 2^32 - 1 bytes.
    pub fn set_value(&mut self, big: &mut Big, value: &[u8]) {
        let klen = self.key_len();
        assert!(klen != 0, "row-store.1: a value is set on a place that has a key");
        let vlen = len32(value).expect("row-store.1: a value is under 2^32 bytes");
        if u64::from(klen) + u64::from(vlen) <= u64::from(INLINE) {
            put(self.bytes_mut(), klen, value);
            if let Some(n) = self.big() {
                big.give(n);
                self.set_big(None);
            }
            self.w[ix(META)] |= IN;
        } else {
            let n = match self.big() {
                Some(n) => n,
                None => {
                    // Only a key that fits is ever inline, so the words
                    // hold all of it.
                    let n = big.take();
                    get(self.bytes(), 0, klen, big.bytes_mut(n));
                    self.set_big(Some(n));
                    n
                }
            };
            let b = big.bytes_mut(n);
            b.truncate(ix(klen));
            b.extend_from_slice(value);
            self.w[ix(META)] &= !IN;
        }
        self.w[ix(META)] = (self.meta() & !VALUE_LEN) | u64::from(vlen);
    }

    /// Writes `bytes` over the value's bytes from byte `at`, in place: a
    /// field edit that keeps the value's length. Only the words the bytes
    /// cover are touched.
    ///
    /// # Panics
    /// If the bytes reach past the value's end.
    pub fn write_at(&mut self, big: &mut Big, at: u32, bytes: &[u8]) {
        let (klen, vlen) = (self.key_len(), self.value_len());
        let end = len32(bytes).and_then(|n| n.checked_add(at)).filter(|&e| e <= vlen);
        assert!(end.is_some(), "row-store.1: an edit in place stays inside the value");
        match self.big() {
            Some(n) => {
                let from = ix(klen) + ix(at);
                big.bytes_mut(n)[from..from + bytes.len()].copy_from_slice(bytes);
            }
            None => put(self.bytes_mut(), klen + at, bytes),
        }
    }

    fn meta(&self) -> u64 {
        self.w[ix(META)]
    }

    fn set_flag(&mut self, flag: u64, on: bool) {
        if on {
            self.w[ix(META)] |= flag;
        } else {
            self.w[ix(META)] &= !flag;
        }
    }

    fn set_big(&mut self, n: Option<u32>) {
        // A buffer's number is below the region's places, under 2^31
        // (`index.rs`'s `ID_MAX`), so plus 1 fits the low half.
        let n = n.map_or(0, |n| u64::from(n) + 1);
        self.w[ix(BIG)] = (self.w[ix(BIG)] & !LOW) | n;
    }

    fn bytes(&self) -> &[u64] {
        &self.w[ix(BYTES_AT)..]
    }

    fn bytes_mut(&mut self) -> &mut [u64] {
        &mut self.w[ix(BYTES_AT)..]
    }
}

/// A key packed into words once, as a place holds its first 88 bytes, so
/// the judge compares it with each place word by word.
#[derive(Clone, Copy, Debug)]
pub struct KeyWords<'k> {
    w: [u64; 11],
    len: u32,
    key: &'k [u8],
}

impl<'k> KeyWords<'k> {
    /// `key`, packed.
    #[must_use]
    pub fn pack(key: &'k [u8]) -> KeyWords<'k> {
        let len = len32(key).unwrap_or(u32::MAX);
        let mut w = [0; 11];
        put(&mut w, 0, &key[..ix(len.min(INLINE))]);
        KeyWords { w, len, key }
    }

    /// The key's bytes.
    #[must_use]
    pub fn key(&self) -> &'k [u8] {
        self.key
    }
}

/// The version a word holds: always one a version wrote.
fn version(n: u64) -> Version {
    Version::from_number(n).expect("row-store.1: a place's version word holds a version")
}

/// A mask of the low `n` bytes of a word, for `n` from 1 to 7.
fn low_bytes(n: u32) -> u64 {
    (1 << (8 * n)) - 1
}

/// Writes `bytes` into `words` from byte `at`, keeping every other byte of
/// the words it touches. Where `bytes` holds a whole word or more, the
/// part word at its start is cut from its first eight bytes and the part
/// word at its end from its last eight, one load each, with no copy
/// through a buffer on the stack.
fn put(words: &mut [u64], at: u32, bytes: &[u8]) {
    let mut at = at;
    let mut rest = bytes;
    let lead = at % 8;
    if lead != 0 && !rest.is_empty() {
        let n = (8 - lead).min(len32(rest).unwrap_or(u32::MAX));
        let (head, tail) = rest.split_at(ix(n));
        let k = ix(at / 8);
        words[k] = match bytes.first_chunk::<8>() {
            // With eight bytes or more, the head fills the word's rest:
            // `lead + n` is 8, and the shift drops the bytes past it.
            Some(first) => (words[k] & low_bytes(lead)) | (u64::from_le_bytes(*first) << (8 * lead)),
            None => merge(words[k], lead, head),
        };
        at += 8 - lead;
        rest = tail;
    }
    let mut eights = rest.chunks_exact(8);
    for c in &mut eights {
        let mut b = [0; 8];
        b.copy_from_slice(c);
        words[ix(at / 8)] = u64::from_le_bytes(b);
        at += 8;
    }
    let tail = eights.remainder();
    if !tail.is_empty() {
        let k = ix(at / 8);
        let t = len32(tail).unwrap_or(0);
        words[k] = match bytes.last_chunk::<8>() {
            // `t` is 1 to 7 here: the last eight bytes end with the tail,
            // and the shift brings the tail down to the word's start.
            Some(last) => (words[k] & !low_bytes(t)) | (u64::from_le_bytes(*last) >> (8 * (8 - t))),
            None => merge(words[k], 0, tail),
        };
    }
}

/// `w` with `bytes` written over its bytes from byte `from`.
fn merge(w: u64, from: u32, bytes: &[u8]) -> u64 {
    let mut b = w.to_le_bytes();
    b[ix(from)..ix(from) + bytes.len()].copy_from_slice(bytes);
    u64::from_le_bytes(b)
}

/// Appends `len` bytes of `words`, from byte `at`, to `out`. The words are
/// copied to a buffer on the stack, and the bytes appended from it in one
/// copy, not one a word: every read of a row inline pays this. The copy to
/// the stack is of a fixed count of words, so it is a few wide moves with
/// no loop: the three words of the place's first cache line when the bytes
/// end there, so a short row's read stays on that line, else all eleven.
/// `words` are a place's 11 words of bytes, so the buffer holds [`INLINE`].
/// A read of no bytes, such as an empty value, returns at once.
fn get(words: &[u64], at: u32, len: u32, out: &mut Vec<u8>) {
    if len == 0 {
        return;
    }
    let end = at + len;
    let mut b = [0; ix(INLINE)];
    if end <= 8 * LINE_WORDS {
        for (to, w) in b.chunks_exact_mut(8).zip(&words[..ix(LINE_WORDS)]) {
            to.copy_from_slice(&w.to_le_bytes());
        }
    } else {
        for (to, w) in b.chunks_exact_mut(8).zip(&words[..ix(BYTE_WORDS)]) {
            to.copy_from_slice(&w.to_le_bytes());
        }
    }
    out.extend_from_slice(&b[ix(at)..ix(end)]);
}
