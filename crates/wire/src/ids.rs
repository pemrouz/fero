//! Slice 2's two id files: the resource id file (SHAPES 6.10, file kind
//! 6; spec/HEAL.md 2.3, 3.1) and the store's id object (SHAPES 6.12, file
//! kind 9; `store-calls.1`, `genesis-conditional-create.1`).
//!
//! **The resource id file.** The file header (6.2), the state (`u8`: 1 a
//! candidate this dir drew and has not yet seen stored, 2 the resource's
//! id), the id (`id16`), the resource's name (`text`) and a `crc` over
//! those three fields.
//!
//! **The store's id object.** The file header, with the epoch and member
//! id of the dir that made it; the project (`text`), the resource's name
//! (`text`), the id (`id16`) and a `crc` over those three fields.
//!
//! Each file is the whole of its bytes: bytes after the checksum are
//! refused. A reader here checks the bytes only. A file that holds another
//! name than the one its name's hash was taken from (a collision of the
//! hash), or a store object of another project (`wrong-project`), reads
//! well here, and its caller, who knows the name and the project it asked
//! for, refuses it.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::crc::crc32;
use crate::file::{self, put_header, Header};
use crate::num::{ix64, len64, put_u32};
use crate::text::put_text;
use crate::{Reader, Refused};

/// The file kind of a resource id file (SHAPES 11.4).
pub const RESOURCE_KIND: u8 = 6;
/// The file kind of the store's id object (SHAPES 11.4).
pub const STORE_KIND: u8 = 9;
/// The header's format version this module writes and reads, for both
/// files.
pub const FILE_VERSION: u16 = 1;

/// Why an id file was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// The file header's refusal (6.2).
    Header(file::Bad),
    /// A field's own refusal: bytes that end inside a field, a name that is
    /// not UTF-8, a state that is not 1 or 2 ([`Refused::BadCode`]), or
    /// bytes after the checksum ([`Refused::Trailing`]).
    Field(Refused),
    /// A checksum that is not the CRC of the fields it covers.
    Crc,
}

impl From<Refused> for Bad {
    fn from(r: Refused) -> Self {
        Bad::Field(r)
    }
}

/// A resource id file's state (SHAPES 6.10 field 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// 1: a candidate this dir drew and has not yet seen stored.
    Candidate,
    /// 2: the resource's id, founded or adopted.
    Id,
}

impl State {
    const fn code(self) -> u8 {
        match self {
            State::Candidate => 1,
            State::Id => 2,
        }
    }
}

/// What the dir's resource id file holds for the name (SHAPES 6.10's
/// state).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// No file: the dir holds nothing for the name.
    Nothing,
    /// State 1: a candidate this dir drew and has not yet seen stored.
    Candidate([u8; 16]),
    /// State 2: the resource's id, founded or adopted.
    Id([u8; 16]),
}

impl Dir {
    /// The resource's id, at state 2.
    #[must_use]
    pub const fn id(self) -> Option<[u8; 16]> {
        if let Dir::Id(id) = self {
            Some(id)
        } else {
            None
        }
    }
}

/// What the journal holds of one group, as Node reads it from the
/// group's restored log (HEAL 2.3, "What the journal holds of a group"),
/// and SHAPES 6.1's `<home>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// 0: no copy of the group.
    Nothing,
    /// 1: a copy whose log holds no batch: made, and perhaps its leader's
    /// empty entry or a config entry flushed, but not its first entry.
    Copy,
    /// 2: a copy whose log or snapshot holds an entry with a batch,
    /// committed or not: the group's first entry (the home group's first
    /// entry, or another group's opening), since its leader proposes
    /// nothing before it.
    First,
}

/// SHAPES 6.1's `ids` field, onto `out`: each id file a dir held at boot,
/// in the order given (rising by name), `<name in hex>:<state>:<id in 32
/// hex digits>:<home>`, a comma between; `-` for none. A name the dir
/// holds no file of is no file, so it is left out.
pub fn put_ids<'a>(out: &mut String, ids: impl IntoIterator<Item = (&'a str, Dir, Held)>) {
    let start = out.len();
    let hex = |out: &mut String, bytes: &[u8]| bytes.iter().for_each(|b| out.push_str(&format!("{b:02x}")));
    for (name, dir, home) in ids {
        let (state, id) = match dir {
            Dir::Nothing => continue,
            Dir::Candidate(id) => ('1', id),
            Dir::Id(id) => ('2', id),
        };
        if out.len() > start {
            out.push(',');
        }
        hex(out, name.as_bytes());
        out.extend([':', state, ':']);
        hex(out, &id);
        out.extend([':', char::from(b'0' + home as u8)]);
    }
    if out.len() == start {
        out.push('-');
    }
}

/// [`put_ids`]'s field read back; none for a field that does not read: a
/// name empty or not rising, a state or a home not listed, an id not of
/// 16 bytes.
#[must_use]
pub fn read_ids(text: &str) -> Option<Vec<(String, Dir, Held)>> {
    let unhex = |h: &str| -> Option<Vec<u8>> {
        h.len().is_multiple_of(2).then_some(())?;
        (0..h.len()).step_by(2).map(|i| u8::from_str_radix(h.get(i..i + 2)?, 16).ok()).collect()
    };
    let mut ids: Vec<(String, Dir, Held)> = Vec::new();
    for one in text.split(',').filter(|_| text != "-") {
        let mut part = one.split(':');
        let name = String::from_utf8(unhex(part.next()?)?).ok()?;
        let state = part.next()?;
        let id: [u8; 16] = unhex(part.next()?)?.try_into().ok()?;
        let dir = match state {
            "1" => Dir::Candidate(id),
            "2" => Dir::Id(id),
            _ => return None,
        };
        let home = match part.next()? {
            "0" => Held::Nothing,
            "1" => Held::Copy,
            "2" => Held::First,
            _ => return None,
        };
        if name.is_empty() || part.next().is_some() || ids.last().is_some_and(|l| l.0 >= name) {
            return None;
        }
        ids.push((name, dir, home));
    }
    Some(ids)
}

/// A resource id file (SHAPES 6.10), its name a slice of the bytes read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceId<'a> {
    /// The file header's epoch and member id.
    pub header: Header,
    /// Field 2: a candidate, or the id.
    pub state: State,
    /// Field 3: the candidate, or the id.
    pub id: [u8; 16],
    /// Field 4: the resource's name.
    pub name: &'a str,
}

/// The store's id object (SHAPES 6.12), its texts slices of the bytes read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoreId<'a> {
    /// The file header: the epoch and member id of the dir that made it.
    pub header: Header,
    /// Field 2: the project.
    pub project: &'a str,
    /// Field 3: the resource's name.
    pub name: &'a str,
    /// Field 4: the resource's id.
    pub id: [u8; 16],
}

/// Appends the `crc` over the bytes of `out` from `from` on.
fn put_crc(out: &mut Vec<u8>, from: u64) {
    let crc = out.get(ix64(from)..).map_or(0, crc32);
    put_u32(out, crc);
}

/// Appends a resource id file: the header (file kind 6), the three fields
/// and the CRC over them.
pub fn put_resource_id(out: &mut Vec<u8>, f: &ResourceId<'_>) {
    put_header(out, RESOURCE_KIND, FILE_VERSION, &f.header);
    let from = len64(out);
    out.push(f.state.code());
    out.extend_from_slice(&f.id);
    put_text(out, f.name);
    put_crc(out, from);
}

/// Appends the store's id object: the header (file kind 9), the three
/// fields and the CRC over them.
pub fn put_store_id(out: &mut Vec<u8>, f: &StoreId<'_>) {
    put_header(out, STORE_KIND, FILE_VERSION, &f.header);
    let from = len64(out);
    put_text(out, f.project);
    put_text(out, f.name);
    out.extend_from_slice(&f.id);
    put_crc(out, from);
}

/// Reads the checksum after the fields read since `from`, then checks that
/// nothing is left.
fn end(r: &mut Reader<'_>, from: Reader<'_>) -> Result<(), Bad> {
    let covered = r.since(from);
    let crc = r.u32()?;
    if crc32(covered) != crc {
        return Err(Bad::Crc);
    }
    if r.left() != 0 {
        return Err(Bad::Field(Refused::Trailing));
    }
    Ok(())
}

/// A resource id file, read whole.
///
/// # Errors
/// The [`Bad`] that names the first thing that is wrong: the header, a
/// field that ends early, the checksum, then the state.
pub fn read_resource_id(bytes: &[u8]) -> Result<ResourceId<'_>, Bad> {
    let mut r = Reader::new(bytes);
    let header = r.file_header(RESOURCE_KIND, FILE_VERSION).map_err(Bad::Header)?;
    let from = r;
    let state = r.u8()?;
    let id = r.take16()?;
    let name = r.text()?;
    end(&mut r, from)?;
    let state = match state {
        1 => State::Candidate,
        2 => State::Id,
        _ => return Err(Bad::Field(Refused::BadCode)),
    };
    Ok(ResourceId { header, state, id, name })
}

/// The store's id object, read whole.
///
/// # Errors
/// The [`Bad`] that names the first thing that is wrong: the header, a
/// field that ends early or a text that is not UTF-8, then the checksum.
pub fn read_store_id(bytes: &[u8]) -> Result<StoreId<'_>, Bad> {
    let mut r = Reader::new(bytes);
    let header = r.file_header(STORE_KIND, FILE_VERSION).map_err(Bad::Header)?;
    let from = r;
    let project = r.text()?;
    let name = r.text()?;
    let id = r.take16()?;
    end(&mut r, from)?;
    Ok(StoreId { header, project, name, id })
}
