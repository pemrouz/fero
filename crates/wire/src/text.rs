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
}
