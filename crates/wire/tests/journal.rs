//! A journal segment and its rows (SHAPES 6.3 to 6.6, 11.5; `spec/RECORDER.md`
//! 5.1).
//!
//! **Golden files**, in `golden/` as `journal-*.txt` and `bad-journal-*.txt`,
//! in `tests/golden.rs`'s form: the first line is `= ` and the case's meaning
//! as one line of JSON; each line after is hex bytes, then `#` and the
//! SHAPES field they hold. They are made by hand from the page's tables,
//! their checksums worked out apart from this crate, never by its writer, so
//! a mistake the writer and the reader share still shows. For each case this
//! test writes the meaning and compares the bytes, and reads the bytes and
//! compares the meaning; a `bad-` case must be refused by name, and a
//! refused head or row must leave the reader where it was. Every such file
//! has a case here, and every case a file.
//!
//! **The rest**: a torn last row is cut at every byte, and a whole wrong row
//! refused where it is; each kind written and read back; an entry row
//! (spec/SHELL.md 3.1) read into its parts and written from them.

use std::fs;
use std::path::Path;

use wire::journal::{self, kind, put_entry, put_row, put_segment, Bad, Entry, Refusal, Row, Segment};
use wire::tape::{Group, Header};
use wire::{Reader, Refused};

/// A journal case: a meaning to write and read back, or bytes to refuse.
enum Case {
    /// A segment's head.
    Segment(Segment),
    /// One row.
    Row(Row<'static>),
    /// A whole segment file: its head, rows, then the bytes of a torn last row.
    File(Segment, &'static [Row<'static>], &'static [u8]),
    /// A segment's head, refused.
    BadSegment(Bad),
    /// A row, refused.
    BadRow(Bad),
    /// A file, refused at an offset.
    BadFile(u64, Bad),
}
use Case::{BadFile, BadRow, BadSegment};

const MEMBER: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
const RES: [u8; 16] = [0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f];
const G: Group = Group { resource: RES, group: 1 };
const SEG: Segment = Segment { header: Header { epoch: 3, member: MEMBER }, first: 7, reserve: false };

/// A batch's bytes, which a row holds whole and does not read.
const BATCH: &[u8] = &[0xde, 0xad, 0xbe, 0xef];
/// An entry's body: index 5, term 3, type 1, then `BATCH`.
const ENTRY: &[u8] = &[5, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 1, 0xde, 0xad, 0xbe, 0xef];
/// Raft's own empty entry: index 5, term 3, type 0.
const EMPTY: &[u8] = &[5, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0];
/// A term and vote's body: term 5, vote 2, commit 9.
const TV: &[u8] = &[5, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0];
/// A cut's body: the last offset kept 12, the last index kept 4.
const CUT: &[u8] = &[12, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0];

const R7: Row<'static> = Row { kind: kind::ENTRY, chain: 7, group: G, body: ENTRY };
const R7E: Row<'static> = Row { kind: kind::ENTRY, chain: 7, group: G, body: EMPTY };
const R8: Row<'static> = Row { kind: kind::TERM_VOTE, chain: 8, group: G, body: TV };
const R9: Row<'static> = Row { kind: kind::CUT, chain: 9, group: G, body: CUT };

const CASES: &[(&str, Case)] = &[
    ("journal-segment", Case::Segment(SEG)),
    ("journal-segment-reserve", Case::Segment(Segment { reserve: true, ..SEG })),
    ("journal-row-entry", Case::Row(R7)),
    ("journal-row-entry-empty", Case::Row(R7E)),
    ("journal-row-term-vote", Case::Row(R8)),
    ("journal-row-cut", Case::Row(R9)),
    ("journal-file", Case::File(SEG, &[R7, R8, R9], &[])),
    (
        "journal-file-empty",
        Case::File(Segment { header: Header { epoch: 1, member: MEMBER }, first: 1, reserve: false }, &[], &[]),
    ),
    ("journal-file-torn", Case::File(SEG, &[R7], &[2, 0, 0, 0, 24, 0, 0, 0, 8, 0])),
    (
        "journal-file-torn-body",
        Case::File(
            SEG,
            &[R7],
            &[
                2, 0, 0, 0, 24, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18,
                0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 1, 0, 0, 0, 0xc3, 0xcf, 0x3a, 0x62, 5, 0, 0, 0, 0,
            ],
        ),
    ),
    (
        "journal-file-torn-entry",
        Case::File(
            SEG,
            &[R7],
            &[
                1, 0, 0, 0, 21, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18,
                0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 1, 0, 0, 0, 0x2b, 0x22, 0x98, 0xad, 6, 0, 0, 0, 0, 0, 0, 0,
                3, 0,
            ],
        ),
    ),
    ("bad-journal-segment-file-kind", BadSegment(Bad::FileKind)),
    ("bad-journal-segment-reserve-2", BadSegment(Bad::Reserve)),
    ("bad-journal-segment-first-0", BadSegment(Bad::Chain)),
    ("bad-journal-segment-version-1", BadSegment(Bad::Version)),
    ("bad-journal-segment-version-2", BadSegment(Bad::Version)),
    ("bad-journal-row-kind-0", BadRow(Bad::Kind)),
    ("bad-journal-row-kind-4", BadRow(Bad::Kind)),
    ("bad-journal-row-reserved", BadRow(Bad::RowReserved)),
    ("bad-journal-row-reserved-end", BadRow(Bad::RowReserved)),
    ("bad-journal-row-crc", BadRow(Bad::RowCrc)),
    ("bad-journal-row-term-vote-body", BadRow(Bad::RowCrc)),
    ("bad-journal-row-cut-length", BadRow(Bad::BodyLength)),
    ("bad-journal-row-crc-length", BadRow(Bad::RowCrc)),
    ("bad-journal-row-entry-index", BadRow(Bad::RowCrc)),
    ("bad-journal-row-entry-type-2", BadRow(Bad::EntryType)),
    ("bad-journal-row-entry-short", BadRow(Bad::BodyLength)),
    ("bad-journal-row-entry-empty-with-batch", BadRow(Bad::BodyLength)),
    ("bad-journal-row-entry-batch-none", BadRow(Bad::BodyLength)),
    ("bad-journal-file-chain", BadFile(106, Bad::Chain)),
    ("bad-journal-file-first", BadFile(45, Bad::Chain)),
    ("bad-journal-file-middle", BadFile(106, Bad::Kind)),
];

/// The meaning of a case, as the golden files' first line says it.
mod json {
    use super::{Case, Group, Row, Segment};

    fn num(n: impl core::fmt::Display) -> String {
        format!("\"{n}\"")
    }

    fn hex(b: &[u8]) -> String {
        format!("\"{}\"", b.iter().map(|x| format!("{x:02x}")).collect::<String>())
    }

    fn group(g: &Group) -> String {
        format!("{{\"resource\":{},\"group\":{}}}", hex(&g.resource), num(g.group))
    }

    fn segment(s: &Segment) -> String {
        format!(
            "{{\"header\":{{\"epoch\":{},\"member\":{}}},\"first\":{},\"reserve\":{}}}",
            num(s.header.epoch),
            hex(&s.header.member),
            num(s.first),
            s.reserve
        )
    }

    fn row(r: &Row<'_>) -> String {
        format!(
            "{{\"kind\":{},\"chain\":{},\"group\":{},\"body\":{}}}",
            num(r.kind),
            num(r.chain),
            group(&r.group),
            hex(r.body)
        )
    }

    pub fn case(c: &Case) -> String {
        match c {
            Case::Segment(s) => format!("{{\"form\":\"journal-segment\",\"segment\":{}}}", segment(s)),
            Case::Row(r) => format!("{{\"form\":\"journal-row\",\"row\":{}}}", row(r)),
            Case::File(s, rows, torn) => format!(
                "{{\"form\":\"journal\",\"segment\":{},\"rows\":[{}],\"torn\":{}}}",
                segment(s),
                rows.iter().map(row).collect::<Vec<_>>().join(","),
                hex(torn)
            ),
            Case::BadSegment(why) => format!("{{\"form\":\"journal-segment\",\"refused\":\"{why:?}\"}}"),
            Case::BadRow(why) => format!("{{\"form\":\"journal-row\",\"refused\":\"{why:?}\"}}"),
            Case::BadFile(at, why) => format!("{{\"form\":\"journal\",\"refused\":\"{why:?}\",\"at\":{}}}", num(at)),
        }
    }
}

/// The bytes of a golden file, as `tests/golden.rs` reads them.
fn bytes_of(name: &str, text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate().skip(1) {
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

fn write_case(c: &Case) -> Vec<u8> {
    let mut out = Vec::new();
    match c {
        Case::Segment(s) => put_segment(&mut out, s),
        Case::Row(r) => put_row(&mut out, r),
        Case::File(s, rows, torn) => {
            put_segment(&mut out, s);
            for r in *rows {
                put_row(&mut out, r);
            }
            out.extend_from_slice(torn);
        }
        BadSegment(_) | BadRow(_) | BadFile(..) => unreachable!("a bad case has no meaning to write"),
    }
    out
}

#[test]
fn every_journal_golden_case_encodes_to_its_bytes_and_decodes_to_its_meaning() {
    for (name, case) in CASES {
        let text =
            fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap_or_else(|e| panic!("{name}.txt: {e}"));
        let first = text.lines().next().unwrap_or_default();
        assert_eq!(
            first.strip_prefix("= "),
            Some(json::case(case).as_str()),
            "{name}: the first line is not the meaning"
        );
        let bytes = bytes_of(name, &text);
        let mut r = Reader::new(&bytes);
        match case {
            Case::Segment(s) => {
                assert_eq!(write_case(case), bytes, "{name}: the meaning encodes to other bytes");
                assert_eq!(r.journal_segment(), Ok(*s), "{name}: the bytes decode to another meaning");
                assert!(r.is_done(), "{name}: bytes are left");
            }
            Case::Row(row) => {
                assert_eq!(write_case(case), bytes, "{name}: the meaning encodes to other bytes");
                assert_eq!(r.journal_row(), Ok(*row), "{name}: the bytes decode to another meaning");
                assert!(r.is_done(), "{name}: bytes are left");
            }
            Case::File(s, rows, torn) => {
                assert_eq!(write_case(case), bytes, "{name}: the meaning encodes to other bytes");
                let read = journal::read(&bytes).unwrap_or_else(|e| panic!("{name}: refused: {e:?}"));
                assert_eq!(read.segment, *s, "{name}: another head");
                assert_eq!(read.iter().collect::<Vec<_>>(), rows.to_vec(), "{name}: other rows");
                assert_eq!(read.count, rows.len() as u64, "{name}: another count");
                assert_eq!(read.torn, torn.len() as u64, "{name}: another torn count");
            }
            BadSegment(why) => {
                assert_eq!(r.journal_segment(), Err(*why), "{name}: not refused by name");
                assert_eq!(r.rest(), &bytes[..], "{name}: a refused read moved the reader");
            }
            BadRow(why) => {
                assert_eq!(r.journal_row(), Err(*why), "{name}: not refused by name");
                assert_eq!(r.rest(), &bytes[..], "{name}: a refused read moved the reader");
            }
            BadFile(at, why) => {
                assert_eq!(journal::read(&bytes), Err(Refusal { at: *at, why: *why }), "{name}: not refused by name");
            }
        }
    }
}

#[test]
fn every_journal_golden_file_has_a_case_and_every_case_a_file() {
    let mut files: Vec<String> = fs::read_dir(golden_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("journal-") || n.starts_with("bad-journal-"))
        .collect();
    files.sort();
    let mut cases: Vec<String> = CASES.iter().map(|(n, _)| format!("{n}.txt")).collect();
    cases.sort();
    assert_eq!(files, cases);
}

/// A segment of three rows, one of each kind.
fn whole() -> (Vec<u8>, Vec<u64>) {
    let mut out = Vec::new();
    put_segment(&mut out, &SEG);
    let mut ends = vec![out.len() as u64];
    for r in [R7, R8, R9] {
        put_row(&mut out, &r);
        ends.push(out.len() as u64);
    }
    (out, ends)
}

#[test]
fn a_torn_last_row_is_cut_at_every_byte_and_a_torn_head_refused() {
    let (bytes, ends) = whole();
    for cut in 0..bytes.len() {
        let got = journal::read(&bytes[..cut]);
        if (cut as u64) < ends[0] {
            assert!(matches!(got, Err(Refusal { at: 0, why: Bad::Field(Refused::PastEnd) })), "{cut}: {got:?}");
            continue;
        }
        let read = got.unwrap_or_else(|e| panic!("cut at {cut}: {e:?}"));
        let whole_rows = ends.iter().filter(|&&e| e <= cut as u64).count() as u64 - 1;
        let last = ends[usize::try_from(whole_rows).unwrap()];
        assert_eq!(read.count, whole_rows, "cut at {cut}");
        assert_eq!(read.torn, cut as u64 - last, "cut at {cut}");
    }
    let read = journal::read(&bytes).unwrap();
    assert_eq!((read.count, read.torn), (3, 0));
}

#[test]
fn a_wrong_byte_in_a_whole_row_is_refused_where_it_is_not_cut() {
    let (bytes, ends) = whole();
    // Each byte of each row's head, flipped: refused at its row.
    for (row, &from) in ends.iter().take(3).enumerate() {
        for k in 0..40u64 {
            let mut b = bytes.clone();
            let at = usize::try_from(from + k).unwrap();
            b[at] ^= 0x01;
            let got = journal::read(&b);
            let Err(Refusal { at: where_, why }) = got else { panic!("row {row} byte {k} flipped, read: {got:?}") };
            assert_eq!(where_, from, "row {row} byte {k}: refused at another row ({why:?})");
        }
    }
}

#[test]
fn a_term_and_vote_or_a_cut_has_its_body_under_its_checksum() {
    let (bytes, ends) = whole();
    for row in [1, 2] {
        let mut b = bytes.clone();
        let at = usize::try_from(ends[row] + 40).unwrap();
        b[at] ^= 0x80;
        assert_eq!(journal::read(&b), Err(Refusal { at: ends[row], why: Bad::RowCrc }), "row {row}");
    }
    // An entry's index, term and type are under the row's checksum.
    for k in 0..17 {
        let mut b = bytes.clone();
        let at = usize::try_from(ends[0] + 40 + k).unwrap();
        b[at] ^= 0x80;
        assert_eq!(journal::read(&b), Err(Refusal { at: ends[0], why: Bad::RowCrc }), "entry byte {k}");
    }
    // A batch is not: its damage is the batch's to find.
    let mut b = bytes.clone();
    let at = usize::try_from(ends[0] + 40 + 17).unwrap();
    b[at] ^= 0x80;
    assert_eq!(journal::read(&b).map(|r| r.count), Ok(3));
}

#[test]
fn an_entry_row_reads_into_its_parts_and_writes_from_them() {
    assert_eq!(R7.entry(), Some(Entry { index: 5, term: 3, batch: Some(BATCH) }));
    assert_eq!(R7E.entry(), Some(Entry { index: 5, term: 3, batch: None }));
    assert_eq!(R8.entry(), None, "a term and vote is no entry");
    for (row, e) in
        [(R7, Entry { index: 5, term: 3, batch: Some(BATCH) }), (R7E, Entry { index: 5, term: 3, batch: None })]
    {
        let (mut by_parts, mut whole) = (Vec::new(), Vec::new());
        put_entry(&mut by_parts, row.chain, &row.group, &e);
        put_row(&mut whole, &row);
        assert_eq!(by_parts, whole, "{e:?}");
        assert_eq!(Reader::new(&by_parts).journal_row().map(|r| r.entry()), Ok(Some(e)));
    }
    // A body a reader refuses has no parts.
    for body in [&ENTRY[..16], &[EMPTY, BATCH].concat()[..], &ENTRY[..17]] {
        let leak: &'static [u8] = Box::leak(body.to_vec().into_boxed_slice());
        assert_eq!(Row { body: leak, ..R7 }.entry(), None, "{body:?}");
    }
}

#[test]
fn a_batch_s_last_offset_is_its_base_and_count_less_one() {
    // SHAPES 5.3: length 4, group 18, term 8, base offset 8 at byte 30, time 8, kind 1, count 4 at byte 47.
    let mut b = vec![0u8; 55];
    b[30..38].copy_from_slice(&40u64.to_le_bytes());
    b[47..51].copy_from_slice(&3u32.to_le_bytes());
    assert_eq!(journal::last_offset(&b), Some(42));
    b[47..51].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(journal::last_offset(&b), None, "no record");
    assert_eq!(journal::last_offset(&b[..50]), None, "too short");
}

#[test]
fn each_header_refusal_keeps_its_own_name_in_a_journal_segment() {
    let mut good = Vec::new();
    put_segment(&mut good, &Segment { header: Header { epoch: 1, member: [7; 16] }, first: 1, reserve: false });
    // A byte of the header changed, its checksum worked out again, so only that field is wrong.
    let damaged = |at: usize| {
        let mut b = good.clone();
        b[at] ^= 1;
        let crc = wire::crc::crc32(&b[..32]).to_le_bytes();
        b[32..36].copy_from_slice(&crc);
        b
    };
    let read = |b: &[u8]| Reader::new(b).journal_segment().expect_err("refused");
    assert_eq!(read(&damaged(0)), Bad::Magic);
    assert_eq!(read(&damaged(4)), Bad::FileKind);
    assert_eq!(read(&damaged(5)), Bad::Version);
    assert_eq!(read(&damaged(7)), Bad::Reserved);
    let mut b = good.clone();
    b[35] ^= 1;
    assert_eq!(read(&b), Bad::HeaderCrc);
    assert_eq!(read(&good[..20]), Bad::Field(Refused::PastEnd));
    // A byte past the header: the reserve byte is 0 or 1, and the first chain number is not 0.
    let mut b = good.clone();
    b[44] = 2;
    assert_eq!(read(&b), Bad::Reserve);
    let mut b = good.clone();
    b[36..44].fill(0);
    assert_eq!(read(&b), Bad::Chain);
}
