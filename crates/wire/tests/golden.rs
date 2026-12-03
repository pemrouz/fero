//! The golden files, in `golden/`: one case a file. Each line is hex bytes,
//! then `#` and the SHAPES field they hold. They are made by hand from the
//! page's tables, never by an encoder (the kernel's design, 3.5), so a
//! mistake shared by this crate's writer and its reader still shows here.
//!
//! For each case this test encodes the meaning and compares the bytes, and
//! decodes the bytes and compares the meaning. A case whose bytes the page
//! makes illegal has no meaning to encode: its bytes must be refused, by
//! name, and leave the reader where it was. Every file has a case here, and
//! every case has a file.

use std::fs;
use std::path::Path;

use wire::crc::crc32;
use wire::num::{put_int, put_u16, put_u32, put_u64, put_varint};
use wire::slot::{slot_of, SLOT_MASK};
use wire::text::{put_bytes, put_text};
use wire::version::put_position;
use wire::{Reader, Refused, Version};

/// What a golden file's bytes say.
#[derive(Clone, Debug, PartialEq)]
enum Meaning<'a> {
    Varint(u64),
    Int(i64),
    U16(u16),
    U32(u32),
    U64(u64),
    Bytes(&'a [u8]),
    Text(&'a str),
    /// Bytes, then their `crc` as a `u32`.
    Crc(&'a [u8], u32),
    /// A version as a position: its epoch, then its sequence.
    Position(u32, u64),
    /// A text partition's payload, its UTF-8, then its slot as a `u16`.
    SlotText(&'a str, u16),
    /// A number partition's payload, its `varint`, then its slot as a `u16`.
    SlotNumber(u64, u16),
}

/// Which form a file's bytes are read as.
#[derive(Clone, Copy, Debug)]
enum Form {
    Varint,
    Int,
    U16,
    U32,
    U64,
    Bytes,
    Text,
    Crc,
    Position,
    SlotText,
    SlotNumber,
}

/// A golden file's case: bytes that say a meaning, or bytes the page makes
/// illegal in a form, with the refusal they must get.
enum Case {
    Good(Meaning<'static>),
    Bad(Form, Refused),
}

use Case::{Bad, Good};

/// Every golden file, by name without `.txt`, and its case.
const CASES: &[(&str, Case)] = &[
    ("varint-0", Good(Meaning::Varint(0))),
    ("varint-1", Good(Meaning::Varint(1))),
    ("varint-127", Good(Meaning::Varint(127))),
    ("varint-128", Good(Meaning::Varint(128))),
    ("varint-max", Good(Meaning::Varint(u64::MAX))),
    ("int-i32-min", Good(Meaning::Int(i32::MIN as i64))),
    ("u16", Good(Meaning::U16(0x0102))),
    ("u32", Good(Meaning::U32(0x0102_0304))),
    ("u64", Good(Meaning::U64(0x0102_0304_0506_0708))),
    ("bad-varint-long", Bad(Form::Varint, Refused::LongVarint)),
    ("bad-varint-big", Bad(Form::Varint, Refused::BigVarint)),
    ("bad-varint-past-end", Bad(Form::Varint, Refused::PastEnd)),
    ("text-empty", Good(Meaning::Text(""))),
    ("text-fero", Good(Meaning::Text("fero"))),
    ("text-bom", Good(Meaning::Text("\u{feff}\u{e9}"))),
    ("bytes", Good(Meaning::Bytes(&[0x00, 0xff, 0x80]))),
    ("bad-text-not-utf8", Bad(Form::Text, Refused::NotUtf8)),
    ("bad-text-past-end", Bad(Form::Text, Refused::PastEnd)),
    ("bad-bytes-long-length", Bad(Form::Bytes, Refused::LongVarint)),
    ("crc-check", Good(Meaning::Crc(b"123456789", 0xcbf4_3926))),
    ("position-zero", Good(Meaning::Position(0, 0))),
    ("position-1-300", Good(Meaning::Position(1, 300))),
    ("position-top", Good(Meaning::Position(65_535, (1 << 47) - 1))),
    ("slot-text", Good(Meaning::SlotText("caf\u{e9}", 3465))),
    ("slot-number", Good(Meaning::SlotNumber(300, 2187))),
];

impl Meaning<'_> {
    fn form(&self) -> Form {
        match self {
            Meaning::Varint(_) => Form::Varint,
            Meaning::Int(_) => Form::Int,
            Meaning::U16(_) => Form::U16,
            Meaning::U32(_) => Form::U32,
            Meaning::U64(_) => Form::U64,
            Meaning::Bytes(_) => Form::Bytes,
            Meaning::Text(_) => Form::Text,
            Meaning::Crc(..) => Form::Crc,
            Meaning::Position(..) => Form::Position,
            Meaning::SlotText(..) => Form::SlotText,
            Meaning::SlotNumber(..) => Form::SlotNumber,
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        match *self {
            Meaning::Varint(v) => put_varint(out, v),
            Meaning::Int(n) => put_int(out, n),
            Meaning::U16(v) => put_u16(out, v),
            Meaning::U32(v) => put_u32(out, v),
            Meaning::U64(v) => put_u64(out, v),
            Meaning::Bytes(b) => put_bytes(out, b),
            Meaning::Text(s) => put_text(out, s),
            Meaning::Crc(b, _) => {
                out.extend_from_slice(b);
                put_u32(out, crc32(b));
            }
            Meaning::Position(epoch, seq) => put_position(out, Version::new(epoch, seq).unwrap()),
            Meaning::SlotText(text, _) => {
                out.extend_from_slice(text.as_bytes());
                put_u16(out, slot_of(text.as_bytes(), SLOT_MASK));
            }
            Meaning::SlotNumber(n, _) => {
                let mut payload = Vec::new();
                put_varint(&mut payload, n);
                out.extend_from_slice(&payload);
                put_u16(out, slot_of(&payload, SLOT_MASK));
            }
        }
    }
}

/// Reads one meaning of `form` from `r`.
fn read<'a>(form: Form, r: &mut Reader<'a>) -> Result<Meaning<'a>, Refused> {
    Ok(match form {
        Form::Varint => Meaning::Varint(r.varint()?),
        Form::Int => Meaning::Int(r.int()?),
        Form::U16 => Meaning::U16(r.u16()?),
        Form::U32 => Meaning::U32(r.u32()?),
        Form::U64 => Meaning::U64(r.u64()?),
        Form::Bytes => Meaning::Bytes(r.bytes()?),
        Form::Text => Meaning::Text(r.text()?),
        Form::Crc => {
            let covered = r.take(r.left().saturating_sub(4))?;
            let crc = r.u32()?;
            assert_eq!(crc32(covered), crc, "the checksum read is not the checksum of the bytes it covers");
            Meaning::Crc(covered, crc)
        }
        Form::Position => {
            let v = r.position()?;
            Meaning::Position(v.epoch(), v.seq())
        }
        Form::SlotText | Form::SlotNumber => {
            let payload = r.take(r.left().saturating_sub(2))?;
            let slot = r.u16()?;
            assert_eq!(slot_of(payload, SLOT_MASK), slot, "the slot read is not the slot of the payload");
            if let Form::SlotText = form {
                Meaning::SlotText(core::str::from_utf8(payload).map_err(|_| Refused::NotUtf8)?, slot)
            } else {
                let mut p = Reader::new(payload);
                let n = p.varint()?;
                assert!(p.is_done(), "bytes after the number's varint");
                Meaning::SlotNumber(n, slot)
            }
        }
    })
}

/// The bytes of a golden file. Every line is one or more bytes, each two
/// lowercase hex digits, then `#` and the SHAPES field they hold; a line
/// that is not panics, naming the file and the line.
fn bytes_of(name: &str, text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let at = format!("{name}.txt:{}", n + 1);
        let (hex, field) = line.split_once('#').unwrap_or_else(|| panic!("{at}: no `#` and SHAPES field"));
        assert!(field.trim_start().starts_with("SHAPES "), "{at}: the field does not name SHAPES");
        let tokens: Vec<&str> = hex.split_whitespace().collect();
        assert!(!tokens.is_empty(), "{at}: no bytes");
        for t in tokens {
            let hex_digit = |c: u8| c.is_ascii_digit() || (b'a'..=b'f').contains(&c);
            assert!(t.len() == 2 && t.bytes().all(hex_digit), "{at}: `{t}` is not two lowercase hex digits");
            out.push(u8::from_str_radix(t, 16).unwrap());
        }
    }
    out
}

fn golden_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("golden")
}

#[test]
fn every_golden_case_encodes_to_its_bytes_and_decodes_to_its_meaning() {
    for (name, case) in CASES {
        let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
        let bytes = bytes_of(name, &text);
        let mut r = Reader::new(&bytes);
        match case {
            Good(meaning) => {
                let mut out = Vec::new();
                meaning.write(&mut out);
                assert_eq!(out, bytes, "{name}: the meaning encodes to other bytes");
                assert_eq!(
                    read(meaning.form(), &mut r),
                    Ok(meaning.clone()),
                    "{name}: the bytes decode to another meaning"
                );
                assert!(r.is_done(), "{name}: bytes are left after the meaning");
            }
            Bad(form, why) => {
                assert_eq!(read(*form, &mut r), Err(*why), "{name}: the bytes are not refused by name");
                assert_eq!(r.rest(), &bytes[..], "{name}: a refused read moved the reader");
            }
        }
    }
}

#[test]
fn every_golden_file_has_a_case_and_every_case_a_file() {
    let mut files: Vec<String> =
        fs::read_dir(golden_dir()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    files.sort();
    let mut cases: Vec<String> = CASES.iter().map(|(name, _)| format!("{name}.txt")).collect();
    cases.sort();
    assert_eq!(files, cases);
}

#[test]
fn the_golden_reader_refuses_a_bad_line() {
    let bad =
        ["80 01", "8 01  # SHAPES 1", "80 1g  # SHAPES 1", "80 01  # 1 varint", "  # SHAPES 1", "80 0A  # SHAPES 1"];
    for line in bad {
        assert!(std::panic::catch_unwind(|| bytes_of("plant", line)).is_err(), "`{line}` was read");
    }
    assert_eq!(bytes_of("plant", "80 01  # SHAPES 1 varint\n02  # SHAPES 1 u8"), [0x80, 0x01, 0x02]);
}
