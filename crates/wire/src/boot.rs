//! The boot record (SHAPES 6.2, 11.4): the file a new holder of a dir
//! writes and flushes before it reads the folder it retired
//! (`dir-lease.16`; spec/SHELL.md 2.4 and 2.5, as built at H2).
//!
//! SHAPES 6.2's header, file kind 1, then four fields and a checksum over
//! them: the project (`text`), the retired folder's epoch (`u64`, 0 for
//! none), the end (`u64`, a bound in that folder this holder never reads
//! past) and this copy's Raft peer id (`u64`), then a CRC over the four
//! fields. The record is the whole file: bytes after it are refused.

use alloc::vec::Vec;

use crate::crc::crc32;
use crate::file::{self, Header};
use crate::num::{ix64, len64, put_u32, put_u64};
use crate::text::put_text;
use crate::{Reader, Refused};

/// SHAPES 11.4: a boot record is file kind 1.
pub const FILE_KIND: u8 = 1;

/// SHAPES 6.2 field 3: the boot record's format version.
pub const VERSION: u16 = 1;

/// A boot record, its project a slice of the bytes read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Boot<'a> {
    /// SHAPES 6.2's header: the holder's epoch and the dir's member id.
    pub header: Header,
    /// Field 1: the project the dir belongs to.
    pub project: &'a str,
    /// Field 2: the epoch of the folder this holder retired, 0 for none.
    pub retired: u64,
    /// Field 3: the bound in that folder this holder never reads past.
    pub end: u64,
    /// Field 4: this copy's Raft peer id.
    pub peer: u64,
}

/// Why a boot record's bytes were refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// A field's own refusal: bytes that end inside a field, or a project
    /// that is not UTF-8.
    Field(Refused),
    /// A header whose first four bytes are not the magic.
    Magic,
    /// A header whose file kind is not [`FILE_KIND`].
    FileKind,
    /// A header whose format version this reader cannot read.
    Version,
    /// A header whose reserved byte is not zero.
    Reserved,
    /// A header whose checksum is not the CRC of its fields 1 to 6.
    HeaderCrc,
    /// A checksum that is not the CRC of the four fields.
    BootCrc,
    /// Bytes after the record.
    Trailing,
}

impl From<Refused> for Bad {
    fn from(r: Refused) -> Self {
        Bad::Field(r)
    }
}

impl From<file::Bad> for Bad {
    fn from(b: file::Bad) -> Self {
        match b {
            file::Bad::Field(r) => Bad::Field(r),
            file::Bad::Magic => Bad::Magic,
            file::Bad::FileKind => Bad::FileKind,
            file::Bad::Version => Bad::Version,
            file::Bad::Reserved => Bad::Reserved,
            file::Bad::HeaderCrc => Bad::HeaderCrc,
        }
    }
}

/// Appends a boot record: the header (file kind 1, version 1), the four
/// fields, and the CRC over them.
pub fn put_boot(out: &mut Vec<u8>, b: &Boot<'_>) {
    file::put_header(out, FILE_KIND, VERSION, &b.header);
    let from = len64(out);
    put_text(out, b.project);
    put_u64(out, b.retired);
    put_u64(out, b.end);
    put_u64(out, b.peer);
    let crc = out.get(ix64(from)..).map_or(0, crc32);
    put_u32(out, crc);
}

impl<'a> Reader<'a> {
    /// A boot record, checked whole: its header, its fields and its
    /// checksum. The reader moves only when it reads.
    ///
    /// # Errors
    /// The [`Bad`] that names the first thing that is wrong.
    pub fn boot_record(&mut self) -> Result<Boot<'a>, Bad> {
        let mut r = *self;
        let header = r.file_header(FILE_KIND, VERSION)?;
        let from = r;
        let project = r.text()?;
        let retired = r.u64()?;
        let end = r.u64()?;
        let peer = r.u64()?;
        let covered = r.since(from);
        let crc = r.u32()?;
        if crc32(covered) != crc {
            return Err(Bad::BootCrc);
        }
        *self = r;
        Ok(Boot { header, project, retired, end, peer })
    }
}

/// A boot record file, read whole: the record, and nothing after it.
///
/// # Errors
/// The [`Bad`] that names the first thing that is wrong.
pub fn read(bytes: &[u8]) -> Result<Boot<'_>, Bad> {
    let mut r = Reader::new(bytes);
    let b = r.boot_record()?;
    if r.left() != 0 {
        return Err(Bad::Trailing);
    }
    Ok(b)
}
