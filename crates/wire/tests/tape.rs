//! The recorder's tape (SHAPES 10.4, 11.10; `spec/RECORDER.md` 3 and 5.2).
//!
//! **Golden files**, in `golden/` as `tape-*.txt` and `bad-tape-*.txt`,
//! in `tests/golden.rs`'s form: the first line is `= ` and the case's
//! meaning as one line of JSON; each line after is hex bytes, then `#` and
//! the SHAPES field they hold. They are made by hand from the page's
//! tables, never by an encoder, so a mistake shared by the writer and the
//! reader still shows. For each case this test encodes the meaning and
//! compares the bytes, and reads the bytes and compares the meaning; a
//! `bad-` case must be refused by name, and leave the reader where it was.
//! Every such file has a case here, and every case a file.
//!
//! **The rest**: each kind written and read back with the length it says;
//! a torn last event cut at every byte; a wrong byte refused, not cut; the
//! running hash against the slot's; and SHAPES 11.10's list against the
//! kinds this crate reads.

use std::fs;
use std::path::Path;

use wire::num::ix64;
use wire::slot::fnv1a64;
use wire::tape::{self, fact, form, kind, put_event, put_header, Bad, Event, Fnv, Group, Header, Pointer, Refusal};
use wire::{Reader, Refused};

/// A tape case: a meaning to write and read back, or bytes to refuse.
enum Case {
    /// A header (SHAPES 6.2, file kind 3).
    Header(Header),
    /// One event.
    Event(Event<'static>),
    /// A whole file: a header, events, then the bytes of a torn last event.
    File(Header, &'static [Event<'static>], &'static [u8]),
    /// A header's bytes, refused.
    BadHeader(Bad),
    /// An event's bytes, refused.
    BadEvent(Bad),
    /// A file's bytes, refused at an offset.
    BadFile(u64, Bad),
}
use Case::{BadEvent, BadFile, BadHeader};

const MEMBER: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
const ZERO16: [u8; 16] = [0; 16];
const H: Header = Header { epoch: 3, member: MEMBER };
const G1: Group = Group { resource: ZERO16, group: 1 };
/// The read-back files' group: resource id 1 to 16, group 1.
const G_BACK: Group = Group { resource: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16], group: 1 };

/// A frame: SHAPES 7.1's header, body length 6, then one message (7.2) of 6
/// bytes, a `PING` (verb 0x03) with no body. The tape reads only the
/// header's length.
const PING: &[u8] =
    &[0xf5, 0x01, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00, 0xaa, 0xbb, 0xcc, 0xdd, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00];

/// `tape-frame-pointed`'s frame, its two batches left out: the header and
/// an `APPEND`'s head as the whole frame has them, then its fields, its
/// count and each entry's term and type (SHAPES 7.1, 7.4).
const POINTED_FRAME: &[u8] = &[
    0xf5, 0x01, 0x00, 0x00, 0xc9, 0x00, 0x00, 0x00, 0xaa, 0xbb, 0xcc, 0xdd, 0x12, 0x00, 0xc3, 0x00, 0x00, 0x00, 0x01,
    0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10, 0x01, 0x00, 0x02, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x05,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
];

/// A pointer that names no batch, inside a Raft fact.
const NONE: Pointer = Pointer { first: 0, count: 0 };

/// A tail's list of entries that hold no batch, with none.
const NO_ENTRY: &[u8] = &[0];

/// A listen's two fields: `a`, and `b` then item 3.
const FIELDS_TWO: &[u8] = &[2, 1, 1, 1, b'a', 2, 1, 1, b'b', 2, 3];

const CASES: &[(&str, Case)] = &[
    ("tape-header", Case::Header(H)),
    ("bad-tape-header-magic", BadHeader(Bad::Magic)),
    ("bad-tape-header-file-kind", BadHeader(Bad::FileKind)),
    ("bad-tape-header-version", BadHeader(Bad::Version)),
    ("bad-tape-header-version-0", BadHeader(Bad::Version)),
    ("bad-tape-header-reserved", BadHeader(Bad::Reserved)),
    ("bad-tape-header-crc", BadHeader(Bad::HeaderCrc)),
    ("bad-tape-header-short", BadHeader(Bad::Field(Refused::PastEnd))),
    ("tape-frame", Case::Event(Event::Frame { link: 7, frame: PING })),
    ("bad-tape-frame-short", BadEvent(Bad::NotOneFrame)),
    ("bad-tape-frame-long", BadEvent(Bad::NotOneFrame)),
    ("bad-tape-frame-no-header", BadEvent(Bad::NotOneFrame)),
    // The pointer form (since step H4c): two batches left out, rows 40
    // and 43, from one APPEND of two type 1 entries of empty batches.
    (
        "tape-frame-pointed",
        Case::Event(Event::Pointed { link: 7, count: 2, rows: &[40, 0, 0, 0, 0, 0, 0, 0, 3], frame: POINTED_FRAME }),
    ),
    ("bad-tape-frame-pointed-count-0", BadEvent(Bad::EmptyPointer)),
    ("bad-tape-frame-pointed-step-0", BadEvent(Bad::EmptyPointer)),
    ("bad-tape-frame-pointed-long", BadEvent(Bad::NotOneFrame)),
    ("bad-tape-frame-pointed-no-header", BadEvent(Bad::NotOneFrame)),
    ("tape-pointer", Case::Event(Event::Pointer(Pointer { first: 40, count: 3 }))),
    ("bad-tape-pointer-zero", BadEvent(Bad::EmptyPointer)),
    ("bad-tape-pointer-wraps", BadEvent(Bad::TooBig)),
    ("bad-tape-pointer-count-0", BadEvent(Bad::EmptyPointer)),
    ("tape-tick", Case::Event(Event::Tick { steady_ns: 5_000_000, wall_ms: 1_700_000_000_005 })),
    ("tape-fsync", Case::Event(Event::Fsync { durable: 4096 })),
    ("tape-store", Case::Event(Event::Store { call: 300, code: 2 })),
    ("tape-boot", Case::Event(Event::Boot { first: 70, last: 77, end: true })),
    ("tape-boot-piece", Case::Event(Event::Boot { first: 1, last: 1, end: false })),
    ("bad-tape-boot-falls", BadEvent(Bad::Boot)),
    ("bad-tape-boot-end-2", BadEvent(Bad::Flag)),
    ("tape-bad-batch", Case::Event(Event::BadBatch { group: G1, offset: 12 })),
    ("tape-hand-in", Case::Event(Event::HandIn(&[1, 2, 3, 4, 5]))),
    ("tape-link-up", Case::Event(Event::LinkUp { link: 2, hello: &[0x01, 0x02, 0x03] })),
    ("tape-link-down", Case::Event(Event::LinkDown { link: 2 })),
    ("tape-take", Case::Event(Event::Take { room: 65536 })),
    ("tape-listen", Case::Event(Event::Listen { resource: 3, on: true, fields: &[1, 1, 1, 1, b'a'] })),
    ("tape-listen-off", Case::Event(Event::Listen { resource: 3, on: false, fields: &[0] })),
    ("bad-tape-listen-flag-2", BadEvent(Bad::Flag)),
    ("bad-tape-listen-off-fields", BadEvent(Bad::Fields)),
    ("bad-tape-listen-empty-path", BadEvent(Bad::Fields)),
    (
        "tape-read-key",
        Case::Event(Event::Read {
            resource: 3,
            room: 64,
            form: form::BY_KEY,
            operands: &[2, 1, 1, 2, b'u', b'1', 1, 2, 0xac, 0x02],
        }),
    ),
    (
        "tape-read-number",
        Case::Event(Event::Read { resource: 3, room: 64, form: form::BY_NUMBER, operands: &[3, 0, 0xac, 0x02, 0x7f] }),
    ),
    ("tape-read-pass", Case::Event(Event::Read { resource: 3, room: 64, form: form::PASS, operands: &[0, 0] })),
    (
        "tape-read-pass-partition",
        Case::Event(Event::Read { resource: 3, room: 64, form: form::PASS, operands: &[0x80, 0x01, 1, 1, 2, 7] }),
    ),
    ("tape-read-count", Case::Event(Event::Read { resource: 3, room: 64, form: form::COUNT, operands: &[] })),
    (
        "tape-read-marks",
        Case::Event(Event::Read { resource: 3, room: 64, form: form::MARKS, operands: &[1, 2, 3, 4, 5, 6, 7, 0] }),
    ),
    ("bad-tape-read-pass-flag-2", BadEvent(Bad::Flag)),
    ("bad-tape-read-pass-empty-key", BadEvent(Bad::Field(Refused::EmptyKey))),
    ("bad-tape-read-marks-wide", BadEvent(Bad::TooBig)),
    ("bad-tape-read-form-6", BadEvent(Bad::Form)),
    ("bad-tape-read-key-empty", BadEvent(Bad::Field(Refused::EmptyKey))),
    ("tape-open", Case::Event(Event::Open { name: "orders", options: &[0x08, 0x01, 0x01, b'a', 0x05, 0x02] })),
    ("tape-close", Case::Event(Event::Close { resource: 300 })),
    ("bad-tape-open-code-3", BadEvent(Bad::OpenCode)),
    ("bad-tape-open-name-utf8", BadEvent(Bad::Field(Refused::NotUtf8))),
    ("bad-tape-open-options-duplicate", BadEvent(Bad::Field(Refused::DuplicateKey))),
    ("bad-tape-open-options", BadEvent(Bad::Field(Refused::BadTag))),
    ("tape-drain", Case::Event(Event::Drain { room: 4096 })),
    ("tape-health", Case::Event(Event::Health { room: 127 })),
    ("tape-digest", Case::Event(Event::Digest { inputs: 9, digest: 0x0123_4567_89ab_cdef })),
    (
        "tape-raft-appended",
        Case::Event(Event::Raft {
            group: G1,
            fact: fact::APPENDED,
            index: 5,
            term: 2,
            target: 0,
            entries: NONE,
            no_batch: &[],
        }),
    ),
    (
        "tape-raft-committed",
        Case::Event(Event::Raft {
            group: G1,
            fact: fact::COMMITTED,
            index: 5,
            term: 0,
            target: 0,
            entries: NONE,
            no_batch: &[],
        }),
    ),
    (
        "tape-raft-apply",
        Case::Event(Event::Raft {
            group: G1,
            fact: fact::APPLY,
            index: 6,
            term: 2,
            target: 0,
            entries: Pointer { first: 40, count: 1 },
            no_batch: &[],
        }),
    ),
    (
        "tape-raft-apply-none",
        Case::Event(Event::Raft {
            group: G1,
            fact: fact::APPLY,
            index: 7,
            term: 3,
            target: 0,
            entries: NONE,
            no_batch: &[],
        }),
    ),
    (
        "tape-raft-gained",
        Case::Event(Event::Raft {
            group: G1,
            fact: fact::GAINED,
            index: 5,
            term: 3,
            target: 0,
            entries: Pointer { first: 40, count: 2 },
            no_batch: &[1, 7, 3],
        }),
    ),
    (
        "tape-raft-dropped",
        Case::Event(Event::Raft {
            group: G1,
            fact: fact::DROPPED,
            index: 5,
            term: 0,
            target: 0,
            entries: Pointer { first: 40, count: 1 },
            no_batch: NO_ENTRY,
        }),
    ),
    ("bad-tape-raft-fact-10", BadEvent(Bad::Fact)),
    ("bad-tape-raft-committed-entries", BadEvent(Bad::Fact)),
    ("bad-tape-raft-appended-entries", BadEvent(Bad::Fact)),
    ("bad-tape-raft-apply-two", BadEvent(Bad::Fact)),
    ("bad-tape-raft-no-batch-order", BadEvent(Bad::Fact)),
    ("bad-tape-raft-no-batch-outside", BadEvent(Bad::Fact)),
    ("bad-tape-raft-no-batch-missing", BadEvent(Bad::Field(Refused::PastEnd))),
    ("bad-tape-raft-pointer-first", BadEvent(Bad::EmptyPointer)),
    (
        "tape-raft-lost",
        Case::Event(Event::Raft {
            group: G1,
            fact: fact::LOST,
            index: 0,
            term: 0,
            target: 0,
            entries: NONE,
            no_batch: &[],
        }),
    ),
    (
        "tape-raft-cut",
        Case::Event(Event::Raft {
            group: G1,
            fact: fact::CUT,
            index: 5,
            term: 0,
            target: 0,
            entries: NONE,
            no_batch: &[],
        }),
    ),
    (
        "tape-raft-dropped-target",
        Case::Event(Event::Raft {
            group: G1,
            fact: fact::DROPPED,
            index: 5,
            term: 0,
            target: 2,
            entries: Pointer { first: 40, count: 1 },
            no_batch: NO_ENTRY,
        }),
    ),
    ("bad-tape-raft-pointer-wraps", BadEvent(Bad::TooBig)),
    ("bad-tape-raft-lost-term", BadEvent(Bad::Fact)),
    ("bad-tape-raft-cut-target", BadEvent(Bad::Fact)),
    ("bad-tape-raft-dropped-target-wide", BadEvent(Bad::Fact)),
    ("bad-tape-raft-empty-tail-index", BadEvent(Bad::Fact)),
    (
        "tape-raft-leader",
        Case::Event(Event::Raft {
            group: G1,
            fact: fact::LEADER,
            index: 0,
            term: 3,
            target: 2,
            entries: NONE,
            no_batch: &[],
        }),
    ),
    (
        "tape-raft-leader-none",
        Case::Event(Event::Raft {
            group: G1,
            fact: fact::LEADER,
            index: 0,
            term: 4,
            target: 0,
            entries: NONE,
            no_batch: &[],
        }),
    ),
    ("bad-tape-raft-leader-index", BadEvent(Bad::Fact)),
    (
        "tape-raft-read",
        Case::Event(Event::Raft {
            group: G1,
            fact: fact::READ,
            index: 200,
            term: 0,
            target: 3,
            entries: NONE,
            no_batch: &[],
        }),
    ),
    ("bad-tape-raft-read-term", BadEvent(Bad::Fact)),
    ("bad-tape-raft-leader-target-wide", BadEvent(Bad::Fact)),
    ("bad-tape-raft-leader-entries", BadEvent(Bad::Fact)),
    ("tape-sub", Case::Event(Event::Sub { link: 0, message: &[0x30, 0, 3, 0, 0, 0, 2, 1, 0] })),
    ("tape-sub-end", Case::Event(Event::Sub { link: 0, message: &[0x33, 0, 0, 0, 0, 0] })),
    ("bad-tape-sub-verb", BadEvent(Bad::NotOneMessage)),
    ("bad-tape-sub-verb-0x32", BadEvent(Bad::NotOneMessage)),
    ("bad-tape-sub-length", BadEvent(Bad::NotOneMessage)),
    ("tape-sent", Case::Event(Event::Sent { link: 3, count: 1500 })),
    ("tape-fresh", Case::Event(Event::Fresh { resource: 300 })),
    ("tape-go-on", Case::Event(Event::GoOn)),
    ("bad-tape-go-on-body", BadEvent(Bad::Trailing)),
    (
        "tape-log-from",
        Case::Event(Event::LogFrom { link: 0, sub: 3, first: 120, cut: &[2, 7, 0, 0xac, 0x02, 0x01, 0x08, 5] }),
    ),
    ("tape-log-from-uncut", Case::Event(Event::LogFrom { link: 0, sub: 300, first: 1, cut: &[0] })),
    ("tape-log-past", Case::Event(Event::Past { link: 5, sub: 3, index: 200, entry: Pointer { first: 40, count: 1 } })),
    ("tape-log-past-empty", Case::Event(Event::Past { link: 0, sub: 3, index: 7, entry: NONE })),
    // Raft's read-back (since step H4b): rows 40, 43 and 300; and one row
    // at the last chain number.
    (
        "tape-log-back",
        Case::Event(Event::Back { group: G_BACK, first: 200, count: 3, rows: &[40, 0, 0, 0, 0, 0, 0, 0, 3, 0x81, 2] }),
    ),
    ("tape-log-back-one", Case::Event(Event::Back { group: G_BACK, first: 7, count: 1, rows: &[0xff; 8] })),
    ("bad-tape-log-back-link", BadEvent(Bad::LogRead)),
    ("bad-tape-log-back-sub", BadEvent(Bad::LogRead)),
    ("bad-tape-log-back-empty", BadEvent(Bad::LogRead)),
    ("bad-tape-log-back-step-0", BadEvent(Bad::LogRead)),
    ("bad-tape-log-back-chain-past", BadEvent(Bad::TooBig)),
    ("bad-tape-log-back-index-past", BadEvent(Bad::TooBig)),
    ("bad-tape-log-back-short", BadEvent(Bad::Field(Refused::PastEnd))),
    ("bad-tape-log-back-trailing", BadEvent(Bad::Trailing)),
    ("bad-tape-log-form-0", BadEvent(Bad::LogRead)),
    ("bad-tape-log-form-3", BadEvent(Bad::LogRead)),
    ("bad-tape-log-cut-falls", BadEvent(Bad::LogRead)),
    ("bad-tape-log-cut-twice", BadEvent(Bad::LogRead)),
    ("bad-tape-log-cut-slot", BadEvent(Bad::LogRead)),
    ("bad-tape-log-cut-short", BadEvent(Bad::Field(Refused::PastEnd))),
    ("bad-tape-log-trailing", BadEvent(Bad::Trailing)),
    ("bad-tape-log-past-two", BadEvent(Bad::LogRead)),
    ("bad-tape-log-past-pointer-first", BadEvent(Bad::EmptyPointer)),
    ("bad-tape-kind-0", BadEvent(Bad::Kind)),
    ("bad-tape-kind-24", BadEvent(Bad::Kind)),
    ("bad-tape-trailing", BadEvent(Bad::Trailing)),
    ("bad-tape-length-long", BadEvent(Bad::Field(Refused::LongVarint))),
    (
        "tape-file",
        Case::File(
            H,
            &[Event::Tick { steady_ns: 1_000_000, wall_ms: 1_700_000_000_001 }, Event::LinkDown { link: 1 }],
            &[],
        ),
    ),
    ("tape-file-torn", Case::File(H, &[Event::LinkDown { link: 1 }], &[0x03, 0x10, 0x40, 0x42])),
    ("tape-file-empty", Case::File(H, &[], &[])),
    ("bad-tape-file-middle", BadFile(42, Bad::Trailing)),
    ("bad-tape-file-short-body-middle", BadFile(36, Bad::Field(Refused::PastEnd))),
    ("bad-tape-file-short-body-last", BadFile(36, Bad::Field(Refused::PastEnd))),
];

/// The case's meaning as one line of JSON: the golden file's first line.
mod json {
    use super::{Case, Event, Group, Header, Pointer};

    pub fn num(n: impl core::fmt::Display) -> String {
        format!("\"{n}\"")
    }

    pub fn hex(b: &[u8]) -> String {
        format!("\"{}\"", b.iter().map(|x| format!("{x:02x}")).collect::<String>())
    }

    /// Text in JSON; the cases hold printable ASCII only.
    fn text(t: &str) -> String {
        assert!(t.bytes().all(|b| (b' '..=b'~').contains(&b) && b != b'"' && b != b'\\'));
        format!("\"{t}\"")
    }

    fn header(h: &Header) -> String {
        format!("{{\"epoch\":{},\"member\":{}}}", num(h.epoch), hex(&h.member))
    }

    fn group(g: &Group) -> String {
        format!("{{\"resource\":{},\"group\":{}}}", hex(&g.resource), num(g.group))
    }

    fn pointer(p: &Pointer) -> String {
        format!("{{\"first\":{},\"count\":{}}}", num(p.first), num(p.count))
    }

    pub fn event(e: &Event<'_>) -> String {
        match e {
            Event::Frame { link, frame } => {
                format!("{{\"kind\":\"frame\",\"link\":{},\"frame\":{}}}", num(link), hex(frame))
            }
            Event::Pointed { link, count, rows, frame } => format!(
                "{{\"kind\":\"pointed\",\"link\":{},\"count\":{},\"rows\":{},\"frame\":{}}}",
                num(link),
                num(count),
                hex(rows),
                hex(frame)
            ),
            Event::Pointer(p) => format!("{{\"kind\":\"pointer\",\"pointer\":{}}}", pointer(p)),
            Event::Tick { steady_ns, wall_ms } => {
                format!("{{\"kind\":\"tick\",\"steady_ns\":{},\"wall_ms\":{}}}", num(steady_ns), num(wall_ms))
            }
            Event::Fsync { durable } => format!("{{\"kind\":\"fsync\",\"durable\":{}}}", num(durable)),
            Event::Store { call, code } => {
                format!("{{\"kind\":\"store\",\"call\":{},\"code\":{}}}", num(call), num(code))
            }
            Event::Boot { first, last, end } => {
                format!("{{\"kind\":\"boot\",\"first\":{},\"last\":{},\"end\":{end}}}", num(first), num(last))
            }
            Event::BadBatch { group: g, offset } => {
                format!("{{\"kind\":\"bad-batch\",\"group\":{},\"offset\":{}}}", group(g), num(offset))
            }
            Event::HandIn(b) => format!("{{\"kind\":\"hand-in\",\"buffer\":{}}}", hex(b)),
            Event::LinkUp { link, hello } => {
                format!("{{\"kind\":\"link-up\",\"link\":{},\"hello\":{}}}", num(link), hex(hello))
            }
            Event::LinkDown { link } => format!("{{\"kind\":\"link-down\",\"link\":{}}}", num(link)),
            Event::Take { room } => format!("{{\"kind\":\"take\",\"room\":{}}}", num(room)),
            Event::Listen { resource, on, fields } => {
                format!("{{\"kind\":\"listen\",\"resource\":{},\"on\":{on},\"fields\":{}}}", num(resource), hex(fields))
            }
            Event::Read { resource, room, form, operands } => format!(
                "{{\"kind\":\"read\",\"resource\":{},\"room\":{},\"form\":{},\"operands\":{}}}",
                num(resource),
                num(room),
                num(form),
                hex(operands)
            ),
            Event::Open { name, options } => {
                format!("{{\"kind\":\"open\",\"name\":{},\"options\":{}}}", text(name), hex(options))
            }
            Event::Close { resource } => format!("{{\"kind\":\"close\",\"resource\":{}}}", num(resource)),
            Event::Drain { room } => format!("{{\"kind\":\"drain\",\"room\":{}}}", num(room)),
            Event::Health { room } => format!("{{\"kind\":\"health\",\"room\":{}}}", num(room)),
            Event::Digest { inputs, digest } => {
                format!("{{\"kind\":\"digest\",\"inputs\":{},\"digest\":{}}}", num(inputs), num(digest))
            }
            Event::Raft { group: g, fact, index, term, target, entries, no_batch } => format!(
                "{{\"kind\":\"raft\",\"group\":{},\"fact\":{},\"index\":{},\"term\":{},\"target\":{},\"entries\":{},\"no_batch\":{}}}",
                group(g),
                num(fact),
                num(index),
                num(term),
                num(target),
                pointer(entries),
                hex(no_batch)
            ),
            Event::Sub { link, message } => {
                format!("{{\"kind\":\"sub\",\"link\":{},\"message\":{}}}", num(link), hex(message))
            }
            Event::Sent { link, count } => {
                format!("{{\"kind\":\"sent\",\"link\":{},\"count\":{}}}", num(link), num(count))
            }
            Event::LogFrom { link, sub, first, cut } => format!(
                "{{\"kind\":\"log-from\",\"link\":{},\"sub\":{},\"first\":{},\"cut\":{}}}",
                num(link),
                num(sub),
                num(first),
                hex(cut)
            ),
            Event::Past { link, sub, index, entry } => format!(
                "{{\"kind\":\"past\",\"link\":{},\"sub\":{},\"index\":{},\"entry\":{}}}",
                num(link),
                num(sub),
                num(index),
                pointer(entry)
            ),
            Event::Back { group: g, first, count, rows } => format!(
                "{{\"kind\":\"back\",\"group\":{},\"first\":{},\"count\":{},\"rows\":{}}}",
                group(g),
                num(first),
                num(count),
                hex(rows)
            ),
            Event::Fresh { resource } => format!("{{\"kind\":\"fresh\",\"resource\":{}}}", num(resource)),
            Event::GoOn => "{\"kind\":\"go-on\"}".to_string(),
        }
    }

    pub fn case(c: &Case) -> String {
        match c {
            Case::Header(h) => format!("{{\"form\":\"tape-header\",\"header\":{}}}", header(h)),
            Case::Event(e) => format!("{{\"form\":\"tape-event\",\"event\":{}}}", event(e)),
            Case::File(h, events, torn) => format!(
                "{{\"form\":\"tape\",\"header\":{},\"events\":[{}],\"torn\":{}}}",
                header(h),
                events.iter().map(event).collect::<Vec<_>>().join(","),
                hex(torn)
            ),
            Case::BadHeader(why) => format!("{{\"form\":\"tape-header\",\"refused\":\"{why:?}\"}}"),
            Case::BadEvent(why) => format!("{{\"form\":\"tape-event\",\"refused\":\"{why:?}\"}}"),
            Case::BadFile(at, why) => format!("{{\"form\":\"tape\",\"refused\":\"{why:?}\",\"at\":{}}}", num(at)),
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

fn is_tape_file(name: &str) -> bool {
    name.starts_with("tape-") || name.starts_with("bad-tape-")
}

fn write_case(c: &Case) -> Vec<u8> {
    let mut out = Vec::new();
    match c {
        Case::Header(h) => put_header(&mut out, h),
        Case::Event(e) => put_event(&mut out, e),
        Case::File(h, events, torn) => {
            put_header(&mut out, h);
            for e in *events {
                put_event(&mut out, e);
            }
            out.extend_from_slice(torn);
        }
        BadHeader(_) | BadEvent(_) | BadFile(..) => unreachable!("a bad case has no meaning to write"),
    }
    out
}

#[test]
fn every_tape_golden_case_encodes_to_its_bytes_and_decodes_to_its_meaning() {
    for (name, case) in CASES {
        let text =
            fs::read_to_string(golden_dir().join(format!("{name}.txt"))).unwrap_or_else(|e| panic!("{name}.txt: {e}"));
        let first = text.lines().next().unwrap_or_default();
        assert_eq!(
            first.strip_prefix("= "),
            Some(json::case(case).as_str()),
            "{name}: the first line is not the case's meaning"
        );
        let bytes = bytes_of(name, &text);
        let mut r = Reader::new(&bytes);
        match case {
            Case::Header(h) => {
                assert_eq!(write_case(case), bytes, "{name}: the meaning encodes to other bytes");
                assert_eq!(r.tape_header(), Ok(*h), "{name}: the bytes decode to another meaning");
                assert!(r.is_done(), "{name}: bytes are left");
            }
            Case::Event(e) => {
                assert_eq!(write_case(case), bytes, "{name}: the meaning encodes to other bytes");
                assert_eq!(r.tape_event(), Ok(*e), "{name}: the bytes decode to another meaning");
                assert!(r.is_done(), "{name}: bytes are left");
            }
            Case::File(h, events, torn) => {
                assert_eq!(write_case(case), bytes, "{name}: the meaning encodes to other bytes");
                let read = tape::read(&bytes).unwrap_or_else(|e| panic!("{name}: refused: {e:?}"));
                assert_eq!(read.header, *h, "{name}: another header");
                assert_eq!(read.iter().collect::<Vec<_>>(), events.to_vec(), "{name}: other events");
                assert_eq!(read.torn, torn.len() as u64, "{name}: another torn count");
            }
            BadHeader(why) => {
                assert_eq!(r.tape_header(), Err(*why), "{name}: not refused by name");
                assert_eq!(r.rest(), &bytes[..], "{name}: a refused read moved the reader");
            }
            BadEvent(why) => {
                assert_eq!(r.tape_event(), Err(*why), "{name}: not refused by name");
                assert_eq!(r.rest(), &bytes[..], "{name}: a refused read moved the reader");
            }
            BadFile(at, why) => {
                assert_eq!(tape::read(&bytes), Err(Refusal { at: *at, why: *why }), "{name}: not refused by name");
            }
        }
    }
}

#[test]
fn every_tape_golden_file_has_a_case_and_every_case_a_file() {
    let mut files: Vec<String> = fs::read_dir(golden_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|f| is_tape_file(f))
        .collect();
    files.sort();
    let mut cases: Vec<String> = CASES.iter().map(|(name, _)| format!("{name}.txt")).collect();
    cases.sort();
    assert_eq!(files, cases);
}

/// A gained tail of 303 places from index 10, with its 300 batches of
/// `one_of_each` and three entries that hold none: at 10, its first place;
/// at 200; and at 312, its last.
const TAIL_GAPS: &[u8] = &[3, 10, 3, 0xc8, 0x01, 3, 0xb8, 0x02, 3];

/// A read by number of 128 row numbers, 0 to 127: its count takes two
/// bytes.
const NUMBERS_128: [u8; 130] = {
    let mut b = [0u8; 130];
    b[0] = 0x80;
    b[1] = 0x01;
    let (mut i, mut n) = (0, 0u8);
    while i < 128 {
        b[i + 2] = n;
        i += 1;
        n = n.wrapping_add(1);
    }
    b
};

/// One event of every kind, with fields that take more than one byte.
fn one_of_each() -> Vec<Event<'static>> {
    let p = Pointer { first: 1 << 40, count: 300 };
    let one = Pointer { first: 1 << 40, count: 1 };
    let g = Group { resource: MEMBER, group: 0xfffe };
    vec![
        // A frame received has bit 31 of its link clear; the pointer form
        // names the link with it clear too, and the tape sets it.
        Event::Frame { link: tape::POINTED - 1, frame: PING },
        Event::Pointed { link: tape::POINTED - 1, count: 2, rows: &[40, 0, 0, 0, 0, 0, 0, 0, 3], frame: POINTED_FRAME },
        Event::Pointer(p),
        Event::Tick { steady_ns: u64::MAX, wall_ms: 1 },
        Event::Fsync { durable: 1 << 33 },
        Event::Store { call: u64::MAX, code: 255 },
        Event::Boot { first: 0, last: u64::MAX, end: true },
        Event::BadBatch { group: g, offset: u64::MAX },
        Event::HandIn(&[9; 200]),
        Event::LinkUp { link: 0, hello: &[] },
        Event::LinkDown { link: 1 << 20 },
        Event::Take { room: 65536 },
        Event::Listen { resource: 1 << 14, on: true, fields: FIELDS_TWO },
        Event::Listen { resource: 0, on: true, fields: &[0] },
        Event::Listen { resource: 0, on: false, fields: &[0] },
        Event::Read {
            resource: 2,
            room: 1 << 16,
            form: form::BY_KEY,
            operands: &[2, 1, 1, 2, b'u', b'1', 1, 2, 0xac, 0x02],
        },
        Event::Read { resource: 2, room: 64, form: form::BY_NUMBER, operands: &[3, 0, 0xac, 0x02, 0x7f] },
        Event::Read { resource: 2, room: 64, form: form::BY_NUMBER, operands: &NUMBERS_128 },
        Event::Read { resource: 2, room: 64, form: form::PASS, operands: &[0, 0] },
        Event::Read { resource: 2, room: 64, form: form::PASS, operands: &[0x80, 0x01, 1, 1, 2, 7] },
        Event::Read { resource: 2, room: 0, form: form::COUNT, operands: &[] },
        Event::Read { resource: 2, room: 64, form: form::MARKS, operands: &[1, 2, 3, 4, 5, 6, 7, 0] },
        Event::Open { name: "orders", options: &[0x08, 0x01, 0x01, b'a', 0x05, 0x02] },
        Event::Close { resource: 300 },
        Event::Drain { room: 1 << 21 },
        Event::Health { room: 127 },
        Event::Digest { inputs: u64::MAX, digest: 0 },
        Event::Raft {
            group: g,
            fact: fact::APPENDED,
            index: 1 << 35,
            term: 9,
            target: 0,
            entries: NONE,
            no_batch: &[],
        },
        Event::Raft { group: g, fact: fact::COMMITTED, index: 3, term: 0, target: 0, entries: NONE, no_batch: &[] },
        Event::Raft { group: g, fact: fact::APPLY, index: 4, term: 2, target: 0, entries: one, no_batch: &[] },
        Event::Raft { group: g, fact: fact::APPLY, index: 5, term: 2, target: 0, entries: NONE, no_batch: &[] },
        Event::Raft { group: g, fact: fact::GAINED, index: 10, term: 3, target: 0, entries: p, no_batch: TAIL_GAPS },
        Event::Raft { group: g, fact: fact::GAINED, index: 0, term: 1, target: 0, entries: NONE, no_batch: NO_ENTRY },
        Event::Raft { group: g, fact: fact::LOST, index: 0, term: 0, target: 0, entries: NONE, no_batch: &[] },
        Event::Raft {
            group: g,
            fact: fact::DROPPED,
            index: 8,
            term: 0,
            target: tape::MOST_TARGET,
            entries: one,
            no_batch: &[1, 9, 2],
        },
        Event::Raft { group: g, fact: fact::DROPPED, index: 0, term: 0, target: 0, entries: NONE, no_batch: NO_ENTRY },
        Event::Raft { group: g, fact: fact::CUT, index: 5, term: 0, target: 0, entries: NONE, no_batch: &[] },
        Event::Sub { link: 0, message: &[0x30, 0, 3, 0, 0, 0, 2, 1, 0] },
        Event::Sub { link: 0, message: &[0x33, 0, 0, 0, 0, 0] },
        Event::Sent { link: 3, count: 1 << 30 },
        Event::LogFrom { link: 0, sub: 1 << 40, first: u64::MAX, cut: CUT_EDGES },
        Event::LogFrom { link: u32::MAX, sub: 0, first: 0, cut: &[0] },
        Event::Past { link: 0, sub: 3, index: u64::MAX, entry: Pointer { first: u64::MAX, count: 1 } },
        Event::Past { link: 1, sub: 3, index: 0, entry: NONE },
        Event::Back { group: g, first: u64::MAX, count: 1, rows: &[0; 8] },
        Event::Back { group: g, first: 1 << 40, count: 3, rows: &[1, 0, 0, 0, 0, 0, 0, 0, 0xff, 0x7f, 1] },
        Event::Fresh { resource: u64::MAX },
        Event::GoOn,
    ]
}

/// A cut at its edges: slots 0 and 4,095, the first and the last, with a
/// sequence of 0 and the largest a `varint` holds.
const CUT_EDGES: &[u8] = &[2, 0, 0, 0, 0xff, 0x0f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];

#[test]
fn every_kind_is_written_with_the_length_it_says_and_read_back() {
    let events = one_of_each();
    let mut kinds: Vec<u8> = events.iter().map(Event::kind).collect();
    kinds.dedup();
    assert_eq!(kinds, (1..=kind::LAST).collect::<Vec<_>>(), "one event of each kind, in order");
    for e in &events {
        let mut out = vec![0xee];
        put_event(&mut out, e);
        let mut r = Reader::new(&out[1..]);
        assert_eq!(r.u8(), Ok(e.kind()));
        let len = r.varint().unwrap();
        assert_eq!(len, e.body_len(), "{e:?}: the length is not the body's");
        assert_eq!(r.left(), len, "{e:?}: the body is not as long as its length");
        let mut r = Reader::new(&out[1..]);
        assert_eq!(r.tape_event(), Ok(*e));
        assert!(r.is_done());
        assert_eq!(out[0], 0xee, "the writer touched bytes before its own");
    }
}

/// A tape of every kind, to cut and to break.
fn whole_tape() -> (Vec<u8>, Vec<u64>) {
    let mut out = Vec::new();
    put_header(&mut out, &H);
    let mut starts = Vec::new();
    for e in &one_of_each() {
        starts.push(out.len() as u64);
        put_event(&mut out, e);
    }
    (out, starts)
}

#[test]
fn a_whole_tape_reads_back_event_for_event() {
    let (bytes, _) = whole_tape();
    let read = tape::read(&bytes).unwrap();
    assert_eq!(read.header, H);
    assert_eq!(read.torn, 0);
    assert_eq!(read.iter().collect::<Vec<_>>(), one_of_each());
}

#[test]
fn a_torn_last_event_is_cut_at_every_byte() {
    let (bytes, starts) = whole_tape();
    let last = *starts.last().unwrap();
    let events = one_of_each();
    for end in last + 1..bytes.len() as u64 {
        let cut = &bytes[..ix64(end)];
        let read = tape::read(cut).unwrap_or_else(|e| panic!("cut at {end}: refused {e:?}"));
        assert_eq!(read.torn, end - last, "cut at {end}");
        assert_eq!(read.iter().collect::<Vec<_>>(), events[..events.len() - 1].to_vec(), "cut at {end}");
    }
    // A cut at an event's start cuts nothing.
    for (i, &s) in starts.iter().enumerate() {
        let read = tape::read(&bytes[..ix64(s)]).unwrap();
        assert_eq!((read.torn, read.iter().count()), (0, i));
    }
}

#[test]
fn a_torn_header_is_refused_not_cut() {
    let (bytes, _) = whole_tape();
    for end in 0..tape::HEADER as usize {
        assert_eq!(
            tape::read(&bytes[..end]),
            Err(Refusal { at: 0, why: Bad::Field(Refused::PastEnd) }),
            "cut at {end}"
        );
    }
}

#[test]
fn a_wrong_byte_is_refused_where_it_is_not_cut() {
    let (bytes, starts) = whole_tape();
    for (i, &s) in starts.iter().enumerate() {
        // An unknown kind, in the middle and at the end.
        let mut b = bytes.clone();
        b[ix64(s)] = kind::LAST + 1;
        assert_eq!(tape::read(&b), Err(Refusal { at: s, why: Bad::Kind }), "event {i}");
        let mut b = bytes[..ix64(s)].to_vec();
        b.push(0);
        assert_eq!(tape::read(&b), Err(Refusal { at: s, why: Bad::Kind }), "kind 0 at the end, after event {i}");
        // A length one byte longer than the body, past its end: torn only at
        // the very end of the file.
        let e = &one_of_each()[i];
        let mut b = bytes[..ix64(s)].to_vec();
        b.push(e.kind());
        b.push(0x80 | 1);
        b.push(0);
        assert_eq!(tape::read(&b), Err(Refusal { at: s, why: Bad::Field(Refused::LongVarint) }), "event {i}");
    }
}

#[test]
fn a_refused_event_leaves_the_reader_where_it_was() {
    for bytes in
        [&[0u8][..], &[22, 0], &[21, 0], &[1, 3, 0, 0, 0], &[2, 9, 1, 0, 0, 0, 0, 0, 0, 0, 0], &[10, 5, 1, 0, 0, 0, 0]]
    {
        let mut r = Reader::new(bytes);
        assert!(r.tape_event().is_err(), "{bytes:?}");
        assert_eq!(r.rest(), bytes);
    }
}

#[test]
fn the_running_hash_is_the_slots_hash_fed_in_pieces() {
    let data: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
    for split in [0, 1, 7, 500, 999, 1000] {
        let mut h = Fnv::new();
        h.fold(&data[..split]);
        h.fold(&data[split..]);
        assert_eq!(h.value(), fnv1a64(&data), "split at {split}");
    }
    let mut h = Fnv::default();
    h.fold_u64(0x0102_0304_0506_0708);
    assert_eq!(h.value(), fnv1a64(&[8, 7, 6, 5, 4, 3, 2, 1]));
    assert_eq!(Fnv::new().value(), fnv1a64(&[]));
}

#[test]
fn the_kinds_read_are_those_of_shapes_11_10() {
    let page = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/SHAPES.md")).unwrap();
    let (_, after) = page.split_once("### 11.10 Tape event kinds").expect("SHAPES 11.10's heading");
    let line = after.lines().map(str::trim).find(|l| !l.is_empty()).expect("SHAPES 11.10's list");
    // The words in brackets are notes on a kind, and may hold commas.
    let mut list = String::new();
    let mut depth = 0u32;
    for c in line.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth == 0 => list.push(c),
            _ => {}
        }
    }
    let list = list.trim_end_matches('.');
    let numbers: Vec<u8> = list
        .split(", ")
        .map(|item| item.split(' ').next().unwrap().parse().unwrap_or_else(|_| panic!("`{item}`")))
        .collect();
    assert_eq!(numbers, (1..=kind::LAST).collect::<Vec<_>>(), "SHAPES 11.10 gives other kinds than this crate reads");
    // Each kind the page gives is read: one event of it reads back.
    let mut seen: Vec<u8> = one_of_each().iter().map(Event::kind).collect();
    seen.dedup();
    assert_eq!(seen, numbers);
}

/// Writes one Raft fact of group 1 with this index, term 3 and target 7,
/// each only if the fact has it, then reads it.
fn raft_fact(fact: u8, index: u64, entries: Pointer, no_batch: &[u8]) -> Result<(), Bad> {
    let [i, t, g] = tape::fact_numbers(fact);
    let (index, term, target) = (if i { index } else { 0 }, if t { 3 } else { 0 }, if g { 7 } else { 0 });
    raft_numbers(fact, [index, term, target], entries, no_batch)
}

/// Writes one Raft fact of group 1 with these numbers, then reads it.
fn raft_numbers(fact: u8, numbers: [u64; 3], entries: Pointer, no_batch: &[u8]) -> Result<(), Bad> {
    let [index, term, target] = numbers;
    let mut out = Vec::new();
    put_event(&mut out, &Event::Raft { group: G1, fact, index, term, target, entries, no_batch });
    Reader::new(&out).tape_event().map(|_| ())
}

#[test]
fn a_raft_fact_has_only_its_own_numbers() {
    let one = Pointer { first: 40, count: 1 };
    let tail = |f: u8| if tape::fact_is_tail(f) { NO_ENTRY } else { &[] };
    let all = [
        fact::APPENDED,
        fact::COMMITTED,
        fact::APPLY,
        fact::GAINED,
        fact::LOST,
        fact::DROPPED,
        fact::CUT,
        fact::LEADER,
        fact::READ,
    ];
    let has = [
        [true, true, false],
        [true, false, false],
        [true, true, false],
        [true, true, false],
        [false; 3],
        [true, false, true],
        [true, false, false],
        [false, true, true],
        [true, false, true],
    ];
    assert_eq!(all, [1, 2, 3, 4, 5, 6, 7, 8, 9], "SHAPES 10.4's codes");
    for (f, has) in all.into_iter().zip(has) {
        assert_eq!(tape::fact_numbers(f), has, "fact {f}");
        // A tail that holds one batch, so its index may be other than 0.
        let entries = if tape::fact_is_tail(f) { one } else { NONE };
        for n in 0..3 {
            let mut numbers = [0; 3];
            numbers[n] = 5;
            let want = if has[n] { Ok(()) } else { Err(Bad::Fact) };
            assert_eq!(raft_numbers(f, numbers, entries, tail(f)), want, "fact {f}, number {n}");
        }
    }
    // Dropped's target is Raft's id for a server, its u32 number plus one;
    // an empty tail's index is 0.
    let most = tape::MOST_TARGET;
    assert_eq!(most, u64::from(u32::MAX) + 1);
    assert_eq!(raft_numbers(fact::DROPPED, [5, 0, most], one, NO_ENTRY), Ok(()));
    assert_eq!(raft_numbers(fact::DROPPED, [5, 0, most + 1], one, NO_ENTRY), Err(Bad::Fact));
    // The leader known's target is the same id, 0 for none, at any term.
    assert_eq!(raft_numbers(fact::LEADER, [0, u64::MAX, most], NONE, &[]), Ok(()));
    assert_eq!(raft_numbers(fact::LEADER, [0, 0, 0], NONE, &[]), Ok(()));
    assert_eq!(raft_numbers(fact::LEADER, [0, 3, most + 1], NONE, &[]), Err(Bad::Fact));
    // A read index's target is the fresh point it answers.
    assert_eq!(raft_numbers(fact::READ, [7, 0, 3], NONE, &[]), Ok(()));
    assert_eq!(raft_numbers(fact::READ, [7, 0, most + 1], NONE, &[]), Err(Bad::Fact));
    assert_eq!(raft_numbers(fact::READ, [7, 0, 3], Pointer { first: 40, count: 1 }, &[]), Err(Bad::Fact));
    // No code past a read index, nor 0.
    for f in [0, fact::READ + 1, u8::MAX] {
        assert_eq!(raft_numbers(f, [0, 0, 0], NONE, &[]), Err(Bad::Fact), "fact {f}");
    }
    for f in [fact::GAINED, fact::DROPPED] {
        assert_eq!(raft_numbers(f, [0, 0, 0], NONE, NO_ENTRY), Ok(()));
        assert_eq!(raft_numbers(f, [5, 0, 0], NONE, NO_ENTRY), Err(Bad::Fact), "an empty tail at 5");
        assert_eq!(raft_numbers(f, [5, 0, 0], NONE, &[1, 5, 1]), Ok(()), "a tail of one entry with no batch");
    }
}

#[test]
fn a_pointer_never_runs_past_the_last_chain_number_and_a_name_part_is_51_bits() {
    let read = |e: &Event<'_>| {
        let mut out = Vec::new();
        put_event(&mut out, e);
        Reader::new(&out).tape_event().map(|_| ())
    };
    assert_eq!(read(&Event::Pointer(Pointer { first: u64::MAX, count: 1 })), Ok(()));
    assert_eq!(read(&Event::Pointer(Pointer { first: u64::MAX - 4, count: 5 })), Ok(()));
    assert_eq!(read(&Event::Pointer(Pointer { first: u64::MAX - 4, count: 6 })), Err(Bad::TooBig));
    assert_eq!(read(&Event::Pointer(Pointer { first: u64::MAX, count: 5 })), Err(Bad::TooBig));
    for (name, want) in [((1 << 51) - 1, Ok(())), (1 << 51, Err(Bad::TooBig)), (u64::MAX, Err(Bad::TooBig))] {
        let operands = u64::to_le_bytes(name);
        assert_eq!(read(&Event::Read { resource: 1, room: 64, form: form::MARKS, operands: &operands }), want);
    }
}

#[test]
fn a_tails_entries_with_no_batch_read_back_and_must_sit_inside_it_in_order() {
    let mut list = Vec::new();
    tape::put_no_batch(&mut list, &[(10, 3), (200, 3), (312, 4)]);
    assert_eq!(list, TAIL_GAPS[..8].iter().copied().chain([4]).collect::<Vec<_>>());
    assert_eq!(tape::no_batch(&list).collect::<Vec<_>>(), [(10, 3), (200, 3), (312, 4)]);
    assert_eq!(tape::no_batch(NO_ENTRY).count(), 0);

    // A tail from 10 of 300 batches and 3 such entries runs to 312.
    let p = Pointer { first: 1 << 40, count: 300 };
    let list = |entries: &[(u64, u64)]| {
        let mut out = Vec::new();
        tape::put_no_batch(&mut out, entries);
        out
    };
    for f in [fact::GAINED, fact::DROPPED] {
        assert_eq!(raft_fact(f, 10, p, &list(&[(10, 3), (200, 3), (312, 3)])), Ok(()));
        assert_eq!(raft_fact(f, 10, p, &list(&[(9, 3), (200, 3), (312, 3)])), Err(Bad::Fact), "before the tail");
        assert_eq!(raft_fact(f, 10, p, &list(&[(10, 3), (200, 3), (313, 3)])), Err(Bad::Fact), "past the tail");
        assert_eq!(raft_fact(f, 10, p, &list(&[(10, 3), (200, 3), (200, 3)])), Err(Bad::Fact), "twice");
        assert_eq!(raft_fact(f, 10, p, &list(&[(200, 3), (10, 3), (312, 3)])), Err(Bad::Fact), "out of order");
        // A tail may end at the last index, u64::MAX, and no further.
        assert_eq!(raft_fact(f, u64::MAX, NONE, &list(&[(u64::MAX, 3)])), Ok(()), "a tail at the last index");
        assert_eq!(raft_fact(f, u64::MAX - 1, NONE, &list(&[(u64::MAX - 1, 3), (u64::MAX, 3)])), Ok(()));
        let one = Pointer { first: 40, count: 1 };
        assert_eq!(raft_fact(f, u64::MAX, one, &list(&[(u64::MAX, 3)])), Err(Bad::Fact), "a tail past the last index");
        assert_eq!(raft_fact(f, u64::MAX - 1, one, &list(&[(u64::MAX, 3)])), Ok(()));
        assert_eq!(raft_fact(f, u64::MAX - 1, one, &list(&[(u64::MAX - 1, 3)])), Ok(()));
        // A tail's pointer may not run past the last chain number either.
        let wraps = Pointer { first: u64::MAX, count: 2 };
        assert_eq!(raft_fact(f, 10, wraps, &list(&[])), Err(Bad::TooBig), "a tail's pointer that wraps");
        assert_eq!(raft_fact(f, 10, p, &[]), Err(Bad::Field(Refused::PastEnd)), "a tail says its list");
    }
    // Only gained and dropped carry the list; on the others it is a byte too many.
    for f in [fact::APPENDED, fact::COMMITTED, fact::APPLY, fact::LOST, fact::CUT, fact::LEADER] {
        assert_eq!(raft_fact(f, 10, NONE, &[]), Ok(()));
        assert_eq!(raft_fact(f, 10, NONE, NO_ENTRY), Err(Bad::Trailing));
    }
    // An entry to apply carries one batch at most; the five others none.
    assert_eq!(raft_fact(fact::APPLY, 10, Pointer { first: 40, count: 1 }, &[]), Ok(()));
    assert_eq!(raft_fact(fact::APPLY, 10, Pointer { first: 40, count: 2 }, &[]), Err(Bad::Fact));
    for f in [fact::APPENDED, fact::COMMITTED, fact::LOST, fact::CUT, fact::LEADER] {
        assert_eq!(raft_fact(f, 10, Pointer { first: 40, count: 1 }, &[]), Err(Bad::Fact));
    }
}

/// Writes a `LogFrom` of these positions, then reads it.
fn log_from(positions: &[(u16, u64)]) -> Result<Vec<(u16, u64)>, Bad> {
    let mut cut = Vec::new();
    tape::put_cut(&mut cut, positions);
    let mut out = Vec::new();
    put_event(&mut out, &Event::LogFrom { link: 0, sub: 3, first: 1, cut: &cut });
    match Reader::new(&out).tape_event()? {
        Event::LogFrom { cut, .. } => Ok(tape::cut(cut).collect()),
        e => panic!("read back as {e:?}"),
    }
}

#[test]
fn a_cut_names_each_slot_once_rising_inside_the_slots_and_an_entry_one_batch_at_most() {
    // A cut reads back position for position, any sequence a `varint` holds.
    for good in [&[][..], &[(0, 0)], &[(0, 1), (1, u64::MAX)], &[(7, 300), (2049, 5), (4095, 1 << 47)]] {
        assert_eq!(log_from(good), Ok(good.to_vec()), "{good:?}");
    }
    let all: Vec<(u16, u64)> = (0..4096).map(|s| (s, u64::from(s))).collect();
    assert_eq!(log_from(&all), Ok(all.clone()));
    // Slots that fall or repeat, or one past 4,095, are refused.
    for bad in [&[(9, 1), (8, 1)][..], &[(9, 1), (9, 2)], &[(4096, 1)], &[(0, 1), (u16::MAX, 1)], &[(5, 1), (0, 1)]] {
        assert_eq!(log_from(bad), Err(Bad::LogRead), "{bad:?}");
    }
    // An entry holds one batch at most; none has a first chain number of 0.
    let past = |entry: Pointer| {
        let mut out = Vec::new();
        put_event(&mut out, &Event::Past { link: 0, sub: 3, index: 9, entry });
        Reader::new(&out).tape_event().map(|_| ())
    };
    assert_eq!(past(Pointer { first: 0, count: 0 }), Ok(()));
    assert_eq!(past(Pointer { first: 7, count: 1 }), Ok(()));
    assert_eq!(past(Pointer { first: u64::MAX, count: 1 }), Ok(()));
    assert_eq!(past(Pointer { first: 7, count: 2 }), Err(Bad::LogRead));
    assert_eq!(past(Pointer { first: 7, count: 0 }), Err(Bad::EmptyPointer));
    // Each form, and only those, is read.
    for f in 0..=255u8 {
        let mut out = vec![kind::LOG, 6, 0, 0, 0, 0, 3, f];
        if f == tape::log::FROM {
            out[1] = 8;
            out.extend_from_slice(&[1, 0]);
        }
        if f == tape::log::PAST {
            out[1] = 16;
            out.extend_from_slice(&[9, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        }
        let read = Reader::new(&out).tape_event();
        assert_eq!(read.is_ok(), f == tape::log::FROM || f == tape::log::PAST, "form {f}: {read:?}");
        if read.is_err() {
            assert_eq!(read, Err(Bad::LogRead), "form {f}");
        }
    }
}

#[test]
fn a_read_back_s_rows_are_written_and_walked_as_chain_numbers() {
    // The golden file's rows: 40, then steps of 3 and 257.
    let mut out = Vec::new();
    tape::put_chains(&mut out, &[40, 43, 300]);
    assert_eq!(out, [40, 0, 0, 0, 0, 0, 0, 0, 3, 0x81, 2]);
    assert_eq!(tape::chains(&out).collect::<Vec<_>>(), [40, 43, 300]);
    // One row at the last chain number; and the walk stops at bytes it
    // cannot read, or a step past the last.
    tape::put_chains(&mut out, &[]);
    let mut one = Vec::new();
    tape::put_chains(&mut one, &[u64::MAX]);
    assert_eq!(tape::chains(&one).collect::<Vec<_>>(), [u64::MAX]);
    one.push(1);
    assert_eq!(tape::chains(&one).collect::<Vec<_>>(), [u64::MAX]);
    assert_eq!(tape::chains(&[1, 2, 3]).count(), 0);
    // What the writer gives, the reader takes as the same event.
    let e = Event::Back { group: G_BACK, first: 9, count: 3, rows: &out };
    let mut bytes = Vec::new();
    put_event(&mut bytes, &e);
    assert_eq!(Reader::new(&bytes).tape_event(), Ok(e));
}

/// A frame of an `APPEND` of a batch, Raft's own entry and a batch, an
/// `APPENDED`, then an `APPEND` of one batch: whole, read strictly.
fn member_frame() -> (Vec<u8>, Vec<Vec<u8>>) {
    use wire::raft::{self, AppendHead, Appended, Head, Kind};
    let batch = |len: u32, fill: u8| {
        let mut b = len.to_le_bytes().to_vec();
        b.resize(usize::try_from(len).unwrap(), fill);
        b
    };
    let batches = vec![batch(60, 1), batch(300, 2), batch(55, 3)];
    let head = Head { group: Group { resource: MEMBER, group: 1 }, from: 2, to: 1, term: 5 };
    let fields = AppendHead { head, prev_term: 5, prev_index: 9, commit: 9, kind: Kind::Entries, context: None };
    let mut f = Vec::new();
    wire::frame::begin(&mut f);
    let at = raft::begin_append(&mut f, &fields, 3);
    raft::put_entry(&mut f, 5, Some(&batches[0]));
    raft::put_entry(&mut f, 5, None);
    raft::put_entry(&mut f, 5, Some(&batches[1]));
    raft::end_append(&mut f, at, &fields).unwrap();
    let a =
        Appended { head, index: 9, hint_index: 0, hint_term: 0, kind: Kind::Entries, refused: false, context: None };
    raft::put_appended(&mut f, &a).unwrap();
    let next = AppendHead { prev_index: 12, ..fields };
    let at = raft::begin_append(&mut f, &next, 1);
    raft::put_entry(&mut f, 5, Some(&batches[2]));
    raft::end_append(&mut f, at, &next).unwrap();
    wire::frame::seal(&mut f, 1, &[]).unwrap();
    wire::frame::read(&f, wire::frame::CAP).unwrap();
    (f, batches)
}

#[test]
fn a_frame_in_its_pointer_form_is_put_back_whole_from_its_rows() {
    let (whole, batches) = member_frame();
    let mut left = Vec::new();
    assert_eq!(tape::leave_out(&whole, &mut left), 3, "three batches, Raft's own entry has none");
    let gone: usize = batches.iter().map(Vec::len).sum();
    assert_eq!(left.len() + gone, whole.len());
    // Rows 40, 41 and 300 hold the three batches.
    let chains = [40, 41, 300];
    let mut rows = Vec::new();
    tape::put_chains(&mut rows, &chains);
    let e = Event::Pointed { link: 4, count: 3, rows: &rows, frame: &left };
    let mut out = Vec::new();
    put_event(&mut out, &e);
    // The kind, a two-byte length, then the link with bit 31 set.
    assert_eq!(out[3..7], (4 | tape::POINTED).to_le_bytes(), "bit 31 marks the form on the tape");
    let mut r = Reader::new(&out);
    let read = r.tape_event().unwrap();
    assert_eq!(read, e);
    let batch_of = |c: u64| chains.iter().position(|&x| x == c).map(|k| batches[k].as_slice());
    let mut again = Vec::new();
    tape::put_back(&left, &rows, batch_of, &mut again).unwrap();
    assert_eq!(again, whole);
    // A row that holds another batch of another length, a missing row, or
    // a row too many, is refused.
    let short = |c: u64| if c == 41 { Some(batches[2].as_slice()) } else { batch_of(c) };
    let mut x = Vec::new();
    assert_eq!(tape::put_back(&left, &rows, short, &mut x), Err(Bad::NotOneFrame));
    let none = |c: u64| if c == 300 { None } else { batch_of(c) };
    assert_eq!(tape::put_back(&left, &rows, none, &mut Vec::new()), Err(Bad::NotOneFrame));
    let mut more = Vec::new();
    tape::put_chains(&mut more, &[40, 41, 300, 301]);
    assert_eq!(tape::put_back(&left, &more, batch_of, &mut Vec::new()), Err(Bad::NotOneFrame));
    // A frame with no APPEND leaves nothing out, and is put back as it was.
    let mut ping = Vec::new();
    assert_eq!(tape::leave_out(PING, &mut ping), 0);
    assert_eq!(ping, PING);
}
