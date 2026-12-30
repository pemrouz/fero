//! The file header every binary file starts with (SHAPES 6.2), one writer
//! and one reader for each kind of file: the recorder's tape (`tape`, file
//! kind 3) and a journal segment (`journal`, file kind 2).
//!
//! The header is 36 bytes: the magic, the file kind, the format version, a
//! reserved byte, the lease epoch, the member id, then a CRC over the rest.
//! A reader is given the kind and the version it reads, and refuses any
//! other, by name; it reads every field before it judges any, so a header
//! cut short is refused `PastEnd` whatever its first bytes say.

use alloc::vec::Vec;

use crate::crc::crc32;
use crate::num::{ix64, len64, put_u16, put_u32, put_u64};
use crate::{Reader, Refused};

/// SHAPES 6.2 field 1: "a fero v5 file".
pub const MAGIC: [u8; 4] = [0xf5, 0x46, 0x45, 0x52];

/// The header's bytes: magic 4, kind 1, version 2, reserved 1, epoch 8,
/// member id 16, checksum 4.
pub const HEADER: u32 = 36;

/// A file's header (SHAPES 6.2), but the fields every file of a kind has
/// alike: its kind and its version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// Field 5: in a journal segment or a tape, the word of the server
    /// start that wrote it (spec/DISK.md 3); under a test world, the life.
    pub epoch: u64,
    /// Field 6: the disk's member id; under a test world, the world's id for
    /// the server.
    pub member: [u8; 16],
}

/// Why a header was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// The bytes end inside the header.
    Field(Refused),
    /// The first four bytes are not [`MAGIC`].
    Magic,
    /// The file kind is not the one read.
    FileKind,
    /// The format version is not the one read.
    Version,
    /// The reserved byte is not zero.
    Reserved,
    /// The checksum is not the CRC of fields 1 to 6.
    HeaderCrc,
}

/// Appends a file's header: SHAPES 6.2, of file `kind` and format `version`.
pub fn put_header(out: &mut Vec<u8>, kind: u8, version: u16, h: &Header) {
    let from = len64(out);
    out.extend_from_slice(&MAGIC);
    out.push(kind);
    put_u16(out, version);
    out.push(0);
    put_u64(out, h.epoch);
    out.extend_from_slice(&h.member);
    let crc = out.get(ix64(from)..).map_or(0, crc32);
    put_u32(out, crc);
}

impl Reader<'_> {
    /// A file's header, checked whole: magic, file kind, version, the
    /// reserved byte and the checksum. The reader moves only when it reads.
    ///
    /// # Errors
    /// The [`Bad`] that names the first field that is wrong.
    pub fn file_header(&mut self, kind: u8, version: u16) -> Result<Header, Bad> {
        let mut r = *self;
        let field = Bad::Field;
        let magic = r.take(4).map_err(field)?;
        let file_kind = r.u8().map_err(field)?;
        let v = r.u16().map_err(field)?;
        let reserved = r.u8().map_err(field)?;
        let epoch = r.u64().map_err(field)?;
        let id = r.take(16).map_err(field)?;
        let covered = r.since(*self);
        let crc = r.u32().map_err(field)?;
        if magic != MAGIC {
            return Err(Bad::Magic);
        }
        if file_kind != kind {
            return Err(Bad::FileKind);
        }
        if v != version {
            return Err(Bad::Version);
        }
        if reserved != 0 {
            return Err(Bad::Reserved);
        }
        if crc32(covered) != crc {
            return Err(Bad::HeaderCrc);
        }
        let mut member = [0u8; 16];
        member.copy_from_slice(id);
        *self = r;
        Ok(Header { epoch, member })
    }
}
