//! Runs of bytes and text (SHAPES 1).
//!
//! - `bytes`: a `varint` length, then that many bytes.
//! - `text`: as `bytes`, and the bytes are UTF-8. A leading U+FEFF is text,
//!   kept like any other character, never dropped.
//!
//! A read refuses by name: bytes that end before the length says
//! ([`Refused::PastEnd`]), a length not in its shortest form, and text that
//! is not UTF-8 ([`Refused::NotUtf8`]). It gives a slice of the bytes read
//! and copies nothing.

use alloc::vec::Vec;

use crate::num::{len64, put_varint, Reader};
use crate::Refused;

/// The top bit of each byte of a word: set in a byte that is not ASCII.
const HIGH: u64 = 0x8080_8080_8080_8080;

/// Appends `b` as `bytes`: its length, then the bytes.
#[inline]
pub fn put_bytes(out: &mut Vec<u8>, b: &[u8]) {
    put_varint(out, len64(b));
    out.extend_from_slice(b);
}

/// Appends `s` as `text`: its length in bytes, then its UTF-8.
#[inline]
pub fn put_text(out: &mut Vec<u8>, s: &str) {
    put_bytes(out, s.as_bytes());
}

impl<'a> Reader<'a> {
    /// A run of `bytes`.
    ///
    /// # Errors
    /// As [`Reader::varint`] for the length, and [`Refused::PastEnd`] when
    /// fewer bytes are left than it says.
    #[inline]
    pub fn bytes(&mut self) -> Result<&'a [u8], Refused> {
        let mut r = *self;
        let n = r.varint()?;
        let b = r.take(n)?;
        *self = r;
        Ok(b)
    }

    /// A `text`.
    ///
    /// # Errors
    /// As [`Reader::bytes`], and [`Refused::NotUtf8`] when its bytes are not
    /// UTF-8.
    #[inline]
    pub fn text(&mut self) -> Result<&'a str, Refused> {
        let mut r = *self;
        let s = core::str::from_utf8(r.bytes()?).map_err(|_| Refused::NotUtf8)?;
        *self = r;
        Ok(s)
    }

    /// A `text`, as its bytes: read and refused as [`Reader::text`] reads
    /// and refuses, with no `str` made. For a read that only checks the
    /// text, or keeps its bytes: a key's steps as a list is read, a text
    /// inside a value, an object's key.
    ///
    /// Bytes that are all ASCII are UTF-8, and most texts are ASCII, so
    /// that is tested first, and only other bytes go through `from_utf8`.
    /// A text of 8 bytes or fewer, with 8 bytes left to read at its start,
    /// is tested in one word: the 8 bytes loaded, those past its end masked
    /// off, and the top bit of each byte left tested.
    ///
    /// # Errors
    /// As [`Reader::text`].
    #[inline]
    pub fn text_bytes(&mut self) -> Result<&'a [u8], Refused> {
        let mut r = *self;
        let n = r.varint()?;
        let short = match (u32::try_from(n), r.rest().first_chunk::<8>()) {
            (Ok(n), Some(word)) if n <= 8 => {
                // The bytes past the text's end: all of them for no text,
                // none for one of 8 bytes.
                let past = u64::MAX.checked_shl(8 * n).unwrap_or(0);
                u64::from_le_bytes(*word) & !past & HIGH == 0
            }
            _ => false,
        };
        let b = r.take(n)?;
        if !short && !b.is_ascii() && core::str::from_utf8(b).is_err() {
            return Err(Refused::NotUtf8);
        }
        *self = r;
        Ok(b)
    }
}
