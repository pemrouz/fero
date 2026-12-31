//! The golden files, in `golden/`: one case a file. The first line is `= `
//! and the case's meaning as one line of JSON (the `json` module below says
//! its form). Each line after is hex bytes, then `#` and the SHAPES field
//! they hold. They are made by hand from the page's tables, never by an
//! encoder (the kernel's design, 3.5), so a mistake shared by this crate's
//! writer and its reader still shows here.
//!
//! For each case of the table (`golden_cases/`) this test encodes the
//! meaning and compares the bytes, and decodes the bytes and compares the
//! meaning. A case whose bytes the page makes illegal has no meaning to
//! encode: its bytes must be refused, by name, and leave the reader where it
//! was. Every file has a case here, and every case has a file.

mod golden_cases;
mod golden_common;

use std::fs;

use golden_cases::{nested, read, Case, Form, Meaning, C, CASES, H, HO, Q, R, RB, X};
use golden_common::{bytes_of, golden_dir, is_link, meaning_of};
use wire::batch::Head;
use wire::change::Type;
use wire::{Reader, Version};
use Case::{Bad, Good};

/// A case's meaning as one line of JSON, the form the first line of its
/// file holds, so a reader in another language can check what it read.
/// Every whole number is a decimal string, since some pass 2^53; bytes are
/// lowercase hex; a value, a step, a guard, an outcome and a record's body
/// are each an array whose first item names the kind.
mod json {
    use super::*;
    use crate::golden_common::json::*;

    /// A change's fields, with no braces, so a record and an ask can hold
    /// them.
    fn change_fields(c: &C<'_>) -> String {
        let ty = match c.ty {
            Type::Update => "update",
            Type::Insert => "insert",
            Type::Remove => "remove",
        };
        format!(
            "\"type\":\"{ty}\",\"rows\":{},\"path\":{},\"at\":{},\"value\":{}",
            steps(c.rows),
            steps(c.path),
            c.at.map_or("null".into(), step),
            c.value.as_ref().map_or("null".into(), |v| value(&v.value())),
        )
    }

    fn change(c: &C<'_>) -> String {
        format!("{{{}}}", change_fields(c))
    }

    fn record(r: &R<'_>) -> String {
        let numbers = r.numbers.map_or("null".into(), |n| {
            format!("{{\"stream\":{},\"number\":{},\"floor\":{}}}", num(n.stream), num(n.number), num(n.floor))
        });
        let body = match &r.body {
            RB::Change(c) => format!("[\"change\",{}]", change(c)),
            RB::Outcome(rows, o) => format!("[\"outcome\",{},{}]", steps(rows), outcome(*o)),
            RB::Mark(slot) => format!("[\"mark\",{}]", num(slot)),
            RB::Expiry(rows, _) => {
                let gone = C { ty: Type::Remove, rows, path: &[], at: None, value: None };
                format!("[\"change\",{}]", change(&gone))
            }
            RB::Skipped(kind) => format!("[\"skipped\",{}]", num(kind)),
        };
        // An expiry says its reason after its tail; no other record does.
        let why = match &r.body {
            RB::Expiry(_, why) => format!(",\"reason\":{}", reason(*why)),
            _ => String::new(),
        };
        format!(
            "{{\"seq\":{},\"more\":{},\"numbers\":{numbers},\"mark\":{},\"body\":{body},\"tail\":{}{why}}}",
            num(r.seq),
            hex(r.more),
            r.mark,
            hex(r.tail),
        )
    }

    fn head(h: &Head) -> String {
        format!(
            "{{\"resource\":{},\"group\":{},\"term\":{},\"base\":{},\"time\":{}}}",
            hex(&h.resource),
            num(h.group),
            num(h.term),
            num(h.base),
            num(h.time),
        )
    }

    /// One place of a hand-in's field 8, as a cursor's slot.
    fn slot_at(&(slot, at): &(u16, Version)) -> String {
        format!("{{\"slot\":{},\"at\":{}}}", num(slot), version(at))
    }

    /// A hand-in's fields: its head, how the turn ended, and each change
    /// with its number in the run.
    fn hand_fields(h: &H<'_>) -> String {
        let outcome = match &h.outcome {
            HO::Goes => "[\"goes\"]".into(),
            HO::Ended(v) => format!("[\"ended\",{}]", value(&v.value())),
            HO::Refused(code, v) => format!("[\"refused\",{},{}]", num(code), value(&v.value())),
        };
        let changes = h.changes.iter().map(|(n, c, g, x)| {
            format!("{{\"number\":{},\"change\":{},\"guard\":{}{}}}", num(n), change(c), guard(*g), more(*x))
        });
        // A whole hand-in says so; any other's meaning is as before it.
        let whole = if h.whole { ",\"whole\":true" } else { "" };
        let places = h.places.map_or_else(String::new, |p| format!(",\"places\":{}", list(p.iter().map(slot_at))));
        format!(
            "\"resource\":{},\"group\":{},\"link\":{},\"ask\":{}{whole},\"outcome\":{outcome}{places},\"changes\":{}",
            hex(&h.head.resource),
            num(h.head.group),
            num(h.head.link),
            num(h.head.ask),
            list(changes),
        )
    }

    /// A step's question: its call, its flags, how the handler ended, its
    /// writes and its reads.
    fn question_fields(q: &Q<'_>) -> String {
        let end = q.end.as_ref().map_or("null".into(), |(code, v)| match code {
            0 => format!("[\"ended\",{}]", value(&v.value())),
            _ => format!("[\"refused\",{},{}]", num(code), value(&v.value())),
        });
        let writes = q
            .writes
            .iter()
            .map(|(c, g, x)| format!("{{\"change\":{},\"guard\":{}{}}}", change(c), guard(*g), more(*x)));
        let reads = q
            .reads
            .iter()
            .map(|(partition, key)| format!("[\"{}\",{}]", if *partition { "partition" } else { "row" }, steps(key)));
        format!(
            "\"link\":{},\"ask\":{},\"first\":{},\"behind\":{},\"end\":{end},\"writes\":{},\"reads\":{}",
            num(q.call.0),
            num(q.call.1),
            q.first,
            q.behind,
            list(writes),
            list(reads),
        )
    }

    /// What a write's more flags say, each only when it is there, so a
    /// write with none prints as it did before them.
    fn more(x: X<'_>) -> String {
        let given = x.ttl != 0 && x.ttl != wire::ask::TTL_KEPT;
        let ttl = if given { format!(",\"ttl\":{}", num(x.ttl)) } else { String::new() };
        let tie = if x.tie { ",\"tie\":true" } else { "" };
        let op = x.op.map_or_else(String::new, |o| format!(",\"op\":{}", op(o)));
        format!("{ttl}{tie}{op}{}", if x.room { ",\"room\":true" } else { "" })
    }

    pub fn form(f: Form) -> &'static str {
        match f {
            Form::Varint => "varint",
            Form::Int => "int",
            Form::U16 => "u16",
            Form::U32 => "u32",
            Form::U64 => "u64",
            Form::Bytes => "bytes",
            Form::Text => "text",
            Form::Crc => "crc",
            Form::Position => "position",
            Form::SlotText => "slot-text",
            Form::SlotNumber => "slot-number",
            Form::Value => "value",
            Form::Change => "change",
            Form::Outcome => "outcome",
            Form::Record => "record",
            Form::Batch => "batch",
            Form::AskWrite => "ask-write",
            Form::AskMark => "ask-mark",
            Form::Hand => "hand-in",
            Form::Question => "question",
        }
    }

    /// A case's line.
    pub fn case(case: &Case) -> String {
        let (f, rest) = match case {
            Bad(f, why) => (*f, format!("\"refused\":\"{why:?}\"")),
            Good(m) => (
                m.form(),
                match m {
                    Meaning::Varint(v) | Meaning::U64(v) => format!("\"value\":{}", num(v)),
                    Meaning::Int(n) => format!("\"value\":{}", num(n)),
                    Meaning::U16(v) => format!("\"value\":{}", num(v)),
                    Meaning::U32(v) => format!("\"value\":{}", num(v)),
                    Meaning::Bytes(b) => format!("\"value\":{}", hex(b)),
                    Meaning::Text(t) => format!("\"value\":{}", text(t)),
                    Meaning::Crc(b, c) => format!("\"covered\":{},\"crc\":{}", hex(b), num(c)),
                    Meaning::Position(e, q) => format!("\"epoch\":{},\"seq\":{}", num(e), num(q)),
                    Meaning::SlotText(t, slot) => format!("\"payload\":{},\"slot\":{}", text(t), num(slot)),
                    Meaning::SlotNumber(n, slot) => format!("\"payload\":{},\"slot\":{}", num(n), num(slot)),
                    Meaning::Value(v) => format!("\"value\":{}", value(&v.value())),
                    Meaning::Nested(n) => format!("\"value\":{}", value(&nested(*n))),
                    Meaning::Change(c) => change_fields(c),
                    Meaning::Outcome(rows, o) => format!("\"rows\":{},\"outcome\":{}", steps(rows), outcome(*o)),
                    Meaning::Record(r) => format!("\"record\":{}", record(r)),
                    Meaning::Batch(h, rs) => {
                        format!("\"head\":{},\"records\":{}", head(h), list(rs.iter().map(record)))
                    }
                    Meaning::AskWrite(c, g, m, x) => {
                        format!("\"change\":{},\"guard\":{},\"mark\":{m}{}", change(c), guard(*g), more(*x))
                    }
                    Meaning::AskMark(slot) => format!("\"slot\":{}", num(slot)),
                    Meaning::Hand(h) => hand_fields(h),
                    Meaning::Question(q) => question_fields(q),
                    Meaning::Decoded(_)
                    | Meaning::ChangeBack(_)
                    | Meaning::OutcomeBack(..)
                    | Meaning::RecordBack(_)
                    | Meaning::BatchBack(..)
                    | Meaning::AskWriteBack(..)
                    | Meaning::HandBack(_)
                    | Meaning::QuestionBack(_) => unreachable!("a case's meaning is never one read back"),
                },
            ),
        };
        format!("{{\"form\":\"{}\",{rest}}}", form(f))
    }
}

#[test]
fn every_golden_case_encodes_to_its_bytes_and_decodes_to_its_meaning() {
    for (name, case) in CASES {
        let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
        let bytes = bytes_of(name, &text);
        assert_eq!(
            meaning_of(name, &text),
            json::case(case),
            "{name}: the file's first line is not the case's meaning"
        );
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

/// Golden files whose cases live in another test file, by the start of
/// their names, each with that file.
const ELSEWHERE: &[&str] = &[
    "cursor-",      // the client's, the only reader of a cursor's text (SHAPES 3.3)
    "bad-cursor-",  // the client's
    "tape-",        // tests/tape.rs: the recorder's tape (SHAPES 10.4)
    "bad-tape-",    // tests/tape.rs
    "again-",       // tests/again.rs: the read that encodes again (`links.5`)
    "bad-again-",   // tests/again.rs
    "journal-",     // tests/journal.rs: a journal segment and its rows (SHAPES 6.3, 6.6)
    "bad-journal-", // tests/journal.rs
    "boot-",        // tests/boot.rs: the boot record (SHAPES 6.2)
    "bad-boot-",    // tests/boot.rs
    "heal-",        // tests/golden_heal.rs: slice 2's new shapes (spec/HEAL.md 6, step GW)
    "bad-heal-",    // tests/golden_heal.rs
];

/// Every record file's length (SHAPES 5.2 field 1) counts the bytes after
/// it, refused files too, unless the length is the fault: so a refused
/// file holds only the fault its name says, and a reader that checks the
/// length first still meets that fault.
#[test]
fn every_record_file_s_length_counts_the_bytes_after_it() {
    let length_faults = ["bad-record-change-past-length"];
    let mut checked = 0;
    for (name, case) in CASES {
        let form = match case {
            Good(meaning) => meaning.form(),
            Bad(form, _) => *form,
        };
        if !matches!(form, Form::Record) || length_faults.contains(name) {
            continue;
        }
        let text = fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap();
        let bytes = bytes_of(name, &text);
        let mut r = Reader::new(&bytes);
        let len = r.varint().unwrap_or_else(|e| panic!("{name}: no length: {e:?}"));
        assert_eq!(len, r.left(), "{name}: the length does not count the bytes after it");
        checked += 1;
    }
    assert!(checked > 20, "{checked} record files checked");
}

#[test]
fn every_golden_file_has_a_case_and_every_case_a_file() {
    // The link messages' files have their cases in `tests/golden_link.rs`.
    let mut files: Vec<String> = fs::read_dir(golden_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| !is_link(name) && !ELSEWHERE.iter().any(|p| name.starts_with(p)))
        .collect();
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
        let text = format!("= {{}}\n{line}");
        assert!(std::panic::catch_unwind(|| bytes_of("plant", &text)).is_err(), "`{line}` was read");
    }
    let good = "= {\"form\":\"varint\",\"value\":\"128\"}\n80 01  # SHAPES 1 varint\n02  # SHAPES 1 u8";
    assert_eq!(bytes_of("plant", good), [0x80, 0x01, 0x02]);
    assert_eq!(meaning_of("plant", good), "{\"form\":\"varint\",\"value\":\"128\"}");
    assert!(std::panic::catch_unwind(|| meaning_of("plant", "80 01  # SHAPES 1 varint")).is_err());
}
