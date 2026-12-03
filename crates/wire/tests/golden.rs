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

use wire::change::{put_change, Change, Step, Type};
use wire::crc::crc32;
use wire::num::{put_int, put_u16, put_u32, put_u64, put_varint};
use wire::slot::{slot_of, SLOT_MASK};
use wire::text::{put_bytes, put_text};
use wire::value::{put_value, Value};
use wire::version::put_position;
use wire::{Reader, Refused, Version};

/// A value as a golden case says it, borrowed, so a case can be a
/// constant. It becomes a [`Value`] to write and to compare.
#[derive(Clone, Debug, PartialEq)]
enum V<'a> {
    Null,
    Undefined,
    Bool(bool),
    Int(i32),
    Text(&'a str),
    Object(&'a [(&'a str, V<'a>)]),
    Array(&'a [V<'a>]),
    Bytes(&'a [u8]),
}

impl V<'_> {
    fn value(&self) -> Value {
        match *self {
            V::Null => Value::Null,
            V::Undefined => Value::Undefined,
            V::Bool(b) => Value::Bool(b),
            V::Int(n) => Value::Int(n),
            V::Text(s) => Value::Text(s.to_string()),
            V::Object(fields) => Value::Object(fields.iter().map(|(k, v)| (k.to_string(), v.value())).collect()),
            V::Array(items) => Value::Array(items.iter().map(V::value).collect()),
            V::Bytes(b) => Value::Bytes(b.to_vec()),
        }
    }
}

/// A change as a golden case says it (SHAPES 5.1): its type, which rides in
/// the kind byte before it, its key's two lists, `at` and the value.
#[derive(Clone, Debug, PartialEq)]
struct C<'a> {
    ty: Type,
    rows: &'a [Step<'a>],
    path: &'a [Step<'a>],
    at: Option<Step<'a>>,
    value: Option<V<'a>>,
}

/// A change as the reader gives it back.
#[derive(Clone, Debug, PartialEq)]
struct CBack<'a> {
    ty: Type,
    rows: Vec<Step<'a>>,
    path: Vec<Step<'a>>,
    at: Option<Step<'a>>,
    value: Option<Value>,
}

impl<'a> C<'a> {
    fn write(&self, out: &mut Vec<u8>) {
        let value = self.value.as_ref().map(|v| {
            let mut b = Vec::new();
            put_value(&mut b, &v.value());
            b
        });
        put_change(out, self.rows, self.path, self.at, value.as_deref());
    }

    fn back(&self) -> CBack<'a> {
        CBack {
            ty: self.ty,
            rows: self.rows.to_vec(),
            path: self.path.to_vec(),
            at: self.at,
            value: self.value.as_ref().map(V::value),
        }
    }
}

impl<'a> CBack<'a> {
    fn of(c: &Change<'a>) -> Self {
        CBack {
            ty: c.ty(),
            rows: c.rows().collect(),
            path: c.path().collect(),
            at: c.at(),
            value: c.value().map(|v| Reader::new(v).value_tree().unwrap()),
        }
    }
}

/// `n` arrays one inside another, each holding one item, around null.
fn nested(n: u32) -> Value {
    (0..n).fold(Value::Null, |inner, _| Value::Array(vec![inner]))
}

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
    /// A value (SHAPES 4).
    Value(V<'a>),
    /// A value of `n` arrays one inside another around null.
    Nested(u32),
    /// A value as the reader gives it back.
    Decoded(Value),
    /// A change (SHAPES 5.1).
    Change(C<'a>),
    /// A change as the reader gives it back.
    ChangeBack(CBack<'a>),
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
    Value,
    /// A change of this type, with `at` when the flag says so.
    Change(Type, bool),
}

/// A golden file's case: bytes that say a meaning, or bytes the page makes
/// illegal in a form, with the refusal they must get.
enum Case {
    Good(Meaning<'static>),
    Bad(Form, Refused),
}

use Case::{Bad, Good};

const U1: Step<'static> = Step::Text("u1");
const UPDATE: Form = Form::Change(Type::Update, false);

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
    ("value-null", Good(Meaning::Value(V::Null))),
    ("value-undefined", Good(Meaning::Value(V::Undefined))),
    ("value-false", Good(Meaning::Value(V::Bool(false)))),
    ("value-true", Good(Meaning::Value(V::Bool(true)))),
    ("value-int-300", Good(Meaning::Value(V::Int(300)))),
    ("value-int-minus-1", Good(Meaning::Value(V::Int(-1)))),
    ("value-int-max", Good(Meaning::Value(V::Int(i32::MAX)))),
    ("value-text", Good(Meaning::Value(V::Text("fero")))),
    ("value-text-empty", Good(Meaning::Value(V::Text("")))),
    ("value-object", Good(Meaning::Value(V::Object(&[("a", V::Int(1)), ("b", V::Text("x"))])))),
    ("value-object-empty", Good(Meaning::Value(V::Object(&[])))),
    ("value-object-key-order", Good(Meaning::Value(V::Object(&[("b", V::Int(1)), ("a", V::Int(2))])))),
    ("value-object-nested", Good(Meaning::Value(V::Object(&[("a", V::Object(&[("b", V::Null)]))])))),
    ("value-array", Good(Meaning::Value(V::Array(&[V::Int(1), V::Text("a"), V::Null])))),
    ("value-array-empty", Good(Meaning::Value(V::Array(&[])))),
    ("value-bytes", Good(Meaning::Value(V::Bytes(&[0x00, 0xff, 0x80])))),
    ("value-deep-60", Good(Meaning::Nested(60))),
    ("bad-value-deep-61", Bad(Form::Value, Refused::TooDeep)),
    ("bad-value-tag-0", Bad(Form::Value, Refused::BadTag)),
    ("bad-value-tag-11", Bad(Form::Value, Refused::BadTag)),
    ("bad-value-float", Bad(Form::Value, Refused::FloatNotYet)),
    ("bad-value-int-big", Bad(Form::Value, Refused::IntTooBig)),
    ("bad-value-int-long", Bad(Form::Value, Refused::LongVarint)),
    ("bad-value-duplicate-key", Bad(Form::Value, Refused::DuplicateKey)),
    ("bad-value-key-not-utf8", Bad(Form::Value, Refused::NotUtf8)),
    ("bad-value-past-end", Bad(Form::Value, Refused::PastEnd)),
    (
        "change-depth-1",
        Good(Meaning::Change(C {
            ty: Type::Update,
            rows: &[U1],
            path: &[Step::Text("name")],
            at: None,
            value: Some(V::Text("ab")),
        })),
    ),
    (
        "change-depth-2",
        Good(Meaning::Change(C {
            ty: Type::Update,
            rows: &[Step::Text("eu"), U1],
            path: &[],
            at: None,
            value: Some(V::Object(&[("a", V::Int(1))])),
        })),
    ),
    (
        "change-number-steps",
        Good(Meaning::Change(C {
            ty: Type::Update,
            rows: &[Step::Number(300)],
            path: &[Step::Number(0), Step::Text("x")],
            at: None,
            value: Some(V::Bool(true)),
        })),
    ),
    (
        "change-remove",
        Good(Meaning::Change(C { ty: Type::Remove, rows: &[U1], path: &[Step::Text("x")], at: None, value: None })),
    ),
    (
        "change-insert-at",
        Good(Meaning::Change(C {
            ty: Type::Insert,
            rows: &[Step::Text("l")],
            path: &[],
            at: Some(Step::Number(2)),
            value: Some(V::Int(7)),
        })),
    ),
    (
        "change-step-max",
        Good(Meaning::Change(C {
            ty: Type::Update,
            rows: &[Step::Number((1 << 53) - 1)],
            path: &[],
            at: None,
            value: Some(V::Null),
        })),
    ),
    ("bad-change-step-2-53", Bad(UPDATE, Refused::StepTooBig)),
    ("bad-change-step-tag-3", Bad(UPDATE, Refused::BadStep)),
    ("bad-change-no-row", Bad(UPDATE, Refused::EmptyKey)),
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
            Meaning::Value(_) | Meaning::Nested(_) | Meaning::Decoded(_) => Form::Value,
            Meaning::Change(c) => Form::Change(c.ty, c.at.is_some()),
            Meaning::ChangeBack(c) => Form::Change(c.ty, c.at.is_some()),
        }
    }

    /// The meaning as the reader gives it back: a value as a tree.
    fn read_back(&self) -> Self {
        match self {
            Meaning::Value(v) => Meaning::Decoded(v.value()),
            Meaning::Nested(n) => Meaning::Decoded(nested(*n)),
            Meaning::Change(c) => Meaning::ChangeBack(c.back()),
            other => other.clone(),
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
            Meaning::Value(ref v) => put_value(out, &v.value()),
            Meaning::Nested(n) => put_value(out, &nested(n)),
            Meaning::Decoded(ref v) => put_value(out, v),
            Meaning::Change(ref c) => c.write(out),
            Meaning::ChangeBack(_) => unreachable!("a meaning read back is never written"),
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
        Form::Value => Meaning::Decoded(r.value_tree()?),
        Form::Change(ty, at) => Meaning::ChangeBack(CBack::of(&r.change(ty, at)?)),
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
                    Ok(meaning.read_back()),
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
