//! The boot record (SHAPES 6.2, 11.4; `src/boot.rs`; slice 1b's H2).
//!
//! **Golden files**, in `golden/` as `boot-*.txt` and `bad-boot-*.txt`, in
//! `tests/golden.rs`'s form: the first line is `= ` and the case's meaning
//! as one line of JSON; each line after is hex bytes, then `#` and the
//! SHAPES field they hold. They are made by hand from SHAPES 6.2's tables,
//! their checksums worked out apart from this crate, never by its writer.
//! For each case this test writes the meaning and compares the bytes, and
//! reads the bytes and compares the meaning; a `bad-` case must be refused
//! by name, and a refused record must leave the reader where it was. Every
//! such file has a case here, and every case a file.

mod golden_common;

use std::fs;

use golden_common::{bytes_of, golden_dir, json, meaning_of};
use wire::boot::{self, put_boot, Bad, Boot};
use wire::file::Header;
use wire::{Reader, Refused};

const MEMBER: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

const B4: Boot<'static> =
    Boot { header: Header { epoch: 4, member: MEMBER }, project: "shop", retired: 3, end: 170, peer: 7 };

/// A case: a record to write and read back, or bytes to refuse.
enum Case {
    Good(Boot<'static>),
    Refused(Bad),
}

const CASES: &[(&str, Case)] = &[
    ("boot-record", Case::Good(B4)),
    ("boot-record-none", Case::Good(Boot { header: Header { epoch: 1, member: MEMBER }, retired: 0, end: 0, ..B4 })),
    ("bad-boot-record-crc", Case::Refused(Bad::BootCrc)),
    ("bad-boot-record-file-kind", Case::Refused(Bad::FileKind)),
    ("bad-boot-record-version-2", Case::Refused(Bad::Version)),
    ("bad-boot-record-trailing", Case::Refused(Bad::Trailing)),
    ("bad-boot-record-past-end", Case::Refused(Bad::Field(Refused::PastEnd))),
    ("bad-boot-record-project-utf8", Case::Refused(Bad::Field(Refused::NotUtf8))),
];

fn meaning(c: &Case) -> String {
    match c {
        Case::Good(b) => format!(
            "{{\"form\":\"boot-record\",\"boot\":{{\"header\":{{\"epoch\":{},\"member\":{}}},\"project\":{},\"retired\":{},\"end\":{},\"peer\":{}}}}}",
            json::num(b.header.epoch),
            json::hex(&b.header.member),
            json::text(b.project),
            json::num(b.retired),
            json::num(b.end),
            json::num(b.peer)
        ),
        Case::Refused(why) => format!("{{\"form\":\"boot-record\",\"refused\":\"{why:?}\"}}"),
    }
}

#[test]
fn every_boot_golden_case_encodes_to_its_bytes_and_decodes_to_its_meaning() {
    for (name, case) in CASES {
        let text =
            fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap_or_else(|e| panic!("{name}.txt: {e}"));
        assert_eq!(meaning_of(name, &text), meaning(case), "{name}: the first line is not the meaning");
        let bytes = bytes_of(name, &text);
        match case {
            Case::Good(b) => {
                let mut out = Vec::new();
                put_boot(&mut out, b);
                assert_eq!(out, bytes, "{name}: the writer's bytes differ");
                assert_eq!(boot::read(&bytes), Ok(*b), "{name}: read back");
                let mut r = Reader::new(&bytes);
                assert_eq!(r.boot_record(), Ok(*b), "{name}: read by the reader");
                assert_eq!(r.left(), 0, "{name}: the reader did not take the whole record");
            }
            Case::Refused(why) => {
                assert_eq!(boot::read(&bytes), Err(*why), "{name}: not refused by name");
                if *why != Bad::Trailing {
                    let mut r = Reader::new(&bytes);
                    assert_eq!(r.boot_record(), Err(*why), "{name}: not refused by the reader");
                    assert_eq!(r.rest(), &bytes[..], "{name}: a refused read moved the reader");
                }
            }
        }
    }
}

#[test]
fn every_boot_golden_file_has_a_case_and_every_case_a_file() {
    let mut files: Vec<String> = fs::read_dir(golden_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("boot-") || n.starts_with("bad-boot-"))
        .collect();
    files.sort();
    let mut cases: Vec<String> = CASES.iter().map(|(n, _)| format!("{n}.txt")).collect();
    cases.sort();
    assert_eq!(files, cases);
}

/// A record cut at any byte is refused, never read; a byte changed anywhere
/// is refused by the header's checksum, the record's or a field.
#[test]
fn a_record_cut_or_changed_anywhere_is_refused() {
    let mut whole = Vec::new();
    put_boot(&mut whole, &B4);
    for n in 0..whole.len() {
        assert!(boot::read(&whole[..n]).is_err(), "cut at {n} was read");
    }
    for i in 0..whole.len() {
        for bit in 0..8 {
            let mut b = whole.clone();
            b[i] ^= 1 << bit;
            assert!(boot::read(&b).is_err(), "byte {i} bit {bit} changed was read");
        }
    }
}
