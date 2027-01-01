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
use wire::tape::{
    self, form, kind, put_event, put_header, put_stood, Bad, Ends, Event, Fnv, Group, Hand, Header, Pointer, Refusal,
    Stood, HEADER,
};
use wire::{Reader, Refused};

/// A tape case: a meaning to write and read back, or bytes to refuse.
enum Case {
    /// A header (SHAPES 6.2, file kind 3).
    Header(Header),
    /// One event.
    Event(Event<'static>),
    /// A whole file: a header, events, then the bytes of a torn last event.
    File(Header, &'static [Event<'static>], &'static [u8]),
    /// A life's later file: a header, the trips and the events that stood
    /// as it began, then events.
    Later(Header, u64, &'static [Event<'static>], &'static [Event<'static>]),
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
/// A resource id, drawn at a founding (spec/HEAL.md 2.3).
const ID: [u8; 16] = [0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xab, 0xac, 0xad, 0xae, 0xaf];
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
/// an `APPEND`'s head as the whole frame has them, then its fields (the
/// incarnation after the group), its count and each entry's term and type
/// (SHAPES 7.1, 7.4).
const POINTED_FRAME: &[u8] = &[
    0xf5, 0x01, 0x00, 0x00, 0xca, 0x00, 0x00, 0x00, 0xaa, 0xbb, 0xcc, 0xdd, 0x12, 0x00, 0xc4, 0x00, 0x00, 0x00, 0x01,
    0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10, 0x01, 0x00, 0x00, 0x02,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
    0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
];

/// A list of one session, 5, and of two, 5 and 0x0102030405060708 (SHAPES
/// 10.4, kind 23).
/// One question: the end of call 3 of link 7, undefined, with no write.
const STEP_ENDS: &[u8] = &[1, 7, 0, 0, 0, 3, 0, 2, 0];
const SESSIONS_ONE: &[u8] = &[1, 5, 0, 0, 0, 0, 0, 0, 0];
const SESSIONS_TWO: &[u8] = &[2, 5, 0, 0, 0, 0, 0, 0, 0, 8, 7, 6, 5, 4, 3, 2, 1];
const BESIDE: &[u8] = b"\x02\x03a:1\x03a:2";

/// Kind 25's part, one message of a frame of two, each a `PING` with no
/// body: the whole frame's header, then the message taken.
const ONE_OF_TWO_PINGS: &[u8] =
    &[0xf5, 0x01, 0x00, 0x00, 0x0c, 0x00, 0x00, 0x00, 0xaa, 0xbb, 0xcc, 0xdd, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00];

/// `tape-part-pointed`'s part, of a frame of two messages: an `APPEND` of
/// two type 1 entries whose batches are left out (message 0, on the list);
/// the `PING` that is message 1 is not there. Its header says the whole
/// frame's length, 208, which the left-out batches (two empty ones, 55
/// bytes each) and the `PING` make up.
const PART_POINTED_FRAME: &[u8] = &[
    0xf5, 0x01, 0x00, 0x00, 0xd0, 0x00, 0x00, 0x00, 0xaa, 0xbb, 0xcc, 0xdd, 0x12, 0x00, 0xc4, 0x00, 0x00, 0x00, 0x01,
    0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10, 0x01, 0x00, 0x00, 0x02,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
    0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
];

/// A pointer that names no batch.
const NONE: Pointer = Pointer { first: 0, count: 0 };

/// A listen's two fields: `a`, and `b` then item 3.
const FIELDS_TWO: &[u8] = &[2, 1, 1, 1, b'a', 2, 1, 1, b'b', 2, 3];

const CASES: &[(&str, Case)] = &[
    ("tape-header", Case::Header(H)),
    ("bad-tape-header-magic", BadHeader(Bad::Magic)),
    ("bad-tape-header-file-kind", BadHeader(Bad::FileKind)),
    ("bad-tape-header-version", BadHeader(Bad::Version)),
    ("bad-tape-header-version-0", BadHeader(Bad::Version)),
    ("bad-tape-header-version-2", BadHeader(Bad::Version)),
    ("bad-tape-header-version-3", BadHeader(Bad::Version)),
    ("bad-tape-header-reserved", BadHeader(Bad::Reserved)),
    ("bad-tape-header-crc", BadHeader(Bad::HeaderCrc)),
    ("bad-tape-header-short", BadHeader(Bad::Field(Refused::PastEnd))),
    ("tape-frame", Case::Event(Event::Frame { link: 7, frame: PING })),
    ("bad-tape-frame-short", BadEvent(Bad::NotOneFrame)),
    ("bad-tape-frame-long", BadEvent(Bad::NotOneFrame)),
    ("bad-tape-frame-no-header", BadEvent(Bad::NotOneFrame)),
    // The pointer form: two batches left out, rows 40 and 43, from one
    // APPEND of two type 1 entries of empty batches.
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
    (
        "tape-free",
        Case::Event(Event::Free { free: 1 << 30, written: 4096, reserve: 64 << 20, threads: 3, room: 3 << 20 }),
    ),
    ("tape-store", Case::Event(Event::Store { resource: 300, form: 2, id: ID })),
    ("bad-tape-store-form-4", BadEvent(Bad::Store)),
    ("tape-boot", Case::Event(Event::Boot { group: G1, first: 70, last: 77, end: Ends::Last })),
    ("tape-boot-piece", Case::Event(Event::Boot { group: G1, first: 1, last: 1, end: Ends::More })),
    ("tape-boot-none", Case::Event(Event::Boot { group: G1, first: 1, last: 0, end: Ends::Last })),
    ("tape-boot-now", Case::Event(Event::Boot { group: G1, first: 78, last: 77, end: Ends::Now })),
    ("bad-tape-boot-falls", BadEvent(Bad::Boot)),
    ("bad-tape-boot-none-not-last", BadEvent(Bad::Boot)),
    ("bad-tape-boot-end-3", BadEvent(Bad::Boot)),
    ("tape-bad-batch", Case::Event(Event::BadBatch { group: G1, index: 12, term: 3 })),
    ("bad-tape-bad-batch-short", BadEvent(Bad::Field(Refused::PastEnd))),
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
    ("tape-close-dropped", Case::Event(Event::Dropped { resource: 300 })),
    ("bad-tape-open-code-4", BadEvent(Bad::OpenCode)),
    ("bad-tape-open-name-utf8", BadEvent(Bad::Field(Refused::NotUtf8))),
    ("bad-tape-open-options-duplicate", BadEvent(Bad::Field(Refused::DuplicateKey))),
    ("bad-tape-open-options", BadEvent(Bad::Field(Refused::BadTag))),
    ("tape-drain", Case::Event(Event::Drain { room: 4096 })),
    ("tape-health", Case::Event(Event::Health { room: 127 })),
    ("tape-digest", Case::Event(Event::Digest { inputs: 9, digest: 0x0123_4567_89ab_cdef })),
    ("tape-sub", Case::Event(Event::Sub { link: 0, message: &[0x30, 0, 3, 0, 0, 0, 2, 1, 0] })),
    ("tape-sub-end", Case::Event(Event::Sub { link: 0, message: &[0x33, 0, 0, 0, 0, 0] })),
    ("bad-tape-sub-verb", BadEvent(Bad::NotOneMessage)),
    ("bad-tape-sub-verb-0x32", BadEvent(Bad::NotOneMessage)),
    ("bad-tape-sub-length", BadEvent(Bad::NotOneMessage)),
    ("tape-sent", Case::Event(Event::Sent { link: 3, count: 1500 })),
    ("tape-fresh", Case::Event(Event::Fresh { resource: 300 })),
    ("tape-step", Case::Event(Event::Step { resource: 300, group: 1, room: 4096, asks: STEP_ENDS })),
    ("tape-save", Case::Event(Event::Save { group: G_BACK, begins: true })),
    ("tape-load", Case::Event(Event::Load { group: G_BACK, file: (3, 1 << 40, 9000), part: 2, at: 134, len: 65_600 })),
    ("bad-tape-save-form-3", BadEvent(Bad::Save)),
    ("bad-tape-save-flag-2", BadEvent(Bad::Flag)),
    ("bad-tape-load-part-4", BadEvent(Bad::Save)),
    ("bad-tape-load-empty", BadEvent(Bad::Save)),
    ("bad-tape-load-past", BadEvent(Bad::Save)),
    ("tape-gave-take", Case::Event(Event::Gave { call: 2, gave: 317, bytes: Some(GAVE_TAKE) })),
    ("tape-gave-read", Case::Event(Event::Gave { call: 6, gave: 2, bytes: Some(&[7, 0]) })),
    ("tape-gave-open", Case::Event(Event::Gave { call: 8, gave: 300, bytes: None })),
    ("tape-gave-left-out", Case::Event(Event::Gave { call: 6, gave: 1 << 20, bytes: None })),
    ("bad-tape-gave-nothing", BadEvent(Bad::Gave)),
    ("bad-tape-gave-call-1", BadEvent(Bad::Gave)),
    ("bad-tape-gave-short", BadEvent(Bad::Gave)),
    ("bad-tape-gave-notices-whole", BadEvent(Bad::Gave)),
    (
        "tape-log-from",
        Case::Event(Event::LogFrom { link: 0, sub: 3, first: 120, cut: &[2, 7, 0, 0xac, 0x02, 0x01, 0x08, 5] }),
    ),
    ("tape-log-from-uncut", Case::Event(Event::LogFrom { link: 0, sub: 300, first: 1, cut: &[0] })),
    ("tape-log-past", Case::Event(Event::Past { link: 5, sub: 3, index: 200, entry: Pointer { first: 40, count: 1 } })),
    ("tape-log-past-empty", Case::Event(Event::Past { link: 0, sub: 3, index: 7, entry: NONE })),
    // Raft's read-back: rows 40, 43 and 300; and one row at the last chain
    // number.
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
    ("bad-tape-kind-18", BadEvent(Bad::Kind)),
    ("bad-tape-kind-31", BadEvent(Bad::Kind)),
    // Kinds 23 to 25 (SHAPES 10.4).
    (
        "tape-hand-leader",
        Case::Event(Event::Hand(Hand::Leader { resource: 3, group: G_BACK, term: 300, leader: 2, holder: "" })),
    ),
    (
        "tape-hand-leader-holder",
        Case::Event(Event::Hand(Hand::Leader {
            resource: 3,
            group: G_BACK,
            term: 300,
            leader: 0,
            holder: "127.0.0.1:4000",
        })),
    ),
    ("tape-hand-coming", Case::Event(Event::Hand(Hand::Coming { resource: 300, sessions: SESSIONS_TWO }))),
    ("tape-hand-held", Case::Event(Event::Hand(Hand::Held { resource: 1, sessions: SESSIONS_ONE }))),
    (
        "tape-hand-lapses",
        Case::Event(Event::Hand(Hand::Lapses { lapsed: &[1, 7, 0, 0, 0, 0, 0, 0, 0], waiting: &[0] })),
    ),
    (
        "tape-hand-half",
        Case::Event(Event::Hand(Hand::Half { resource: 3, first: 2048, len: 2048, group: 1, leader: 3, rows: 300 })),
    ),
    ("tape-hand-fresh-half", Case::Event(Event::Hand(Hand::FreshHalf { resource: 3, point: 7, ended: true }))),
    (
        "tape-hand-applied",
        Case::Event(Event::Hand(Hand::Applied { resource: 1, sessions: SESSIONS_ONE, applied: false })),
    ),
    ("tape-hand-gone", Case::Event(Event::Hand(Hand::Gone { resource: 300 }))),
    ("tape-hand-dropped", Case::Event(Event::Hand(Hand::Dropped { link: 5, sub: 300 }))),
    (
        "tape-hand-open",
        Case::Event(Event::Hand(Hand::Open {
            resource: 3,
            group: 1,
            id: ID,
            founds: false,
            name: "orders",
            options: &[0x08, 0x01, 0x01, b'a', 0x05, 0x02],
        })),
    ),
    (
        "tape-hand-open-founds",
        Case::Event(Event::Hand(Hand::Open {
            resource: 3,
            group: 0,
            id: ID,
            founds: true,
            name: "orders",
            options: &[0x08, 0x00],
        })),
    ),
    ("bad-tape-hand-open-founds-group-1", BadEvent(Bad::HandOff)),
    ("tape-hand-close", Case::Event(Event::Hand(Hand::Close { resource: 3 }))),
    ("tape-hand-fresh", Case::Event(Event::Hand(Hand::Fresh { resource: 3, point: 300 }))),
    ("tape-hand-gather", Case::Event(Event::Hand(Hand::Gather))),
    ("tape-hand-paused", Case::Event(Event::Hand(Hand::Paused { link: 5 }))),
    ("tape-hand-go", Case::Event(Event::Hand(Hand::Go { link: u32::MAX }))),
    ("tape-hand-holder", Case::Event(Event::Hand(Hand::Holder { resource: 3, address: "127.0.0.1:4000" }))),
    ("tape-hand-follows", Case::Event(Event::Hand(Hand::Follows { resource: 3, address: "127.0.0.1:4000" }))),
    ("tape-hand-wants", Case::Event(Event::Hand(Hand::Wants { resource: 300 }))),
    ("tape-hand-beside", Case::Event(Event::Hand(Hand::Beside { addresses: BESIDE }))),
    ("bad-tape-hand-beside-twice", BadEvent(Bad::HandOff)),
    ("tape-hand-known", Case::Event(Event::Hand(Hand::Known { sessions: SESSIONS_TWO }))),
    ("tape-hand-taken", Case::Event(Event::Hand(Hand::Taken))),
    ("tape-hand-records", Case::Event(Event::Hand(Hand::Records { resource: 3, index: 300, records: &[9, 8, 7] }))),
    ("bad-tape-hand-form-0", BadEvent(Bad::HandOff)),
    ("bad-tape-hand-form-16", BadEvent(Bad::HandOff)),
    ("bad-tape-hand-form-23", BadEvent(Bad::HandOff)),
    ("bad-tape-hand-form-30", BadEvent(Bad::HandOff)),
    ("bad-tape-hand-open-code-4", BadEvent(Bad::HandOff)),
    ("bad-tape-hand-group-2", BadEvent(Bad::HandOff)),
    ("bad-tape-hand-half-reserved", BadEvent(Bad::HandOff)),
    ("bad-tape-hand-trailing", BadEvent(Bad::Trailing)),
    ("bad-tape-hand-sessions-short", BadEvent(Bad::Field(Refused::PastEnd))),
    ("bad-tape-hand-paused-short", BadEvent(Bad::Field(Refused::PastEnd))),
    ("bad-tape-hand-go-trailing", BadEvent(Bad::Trailing)),
    ("tape-call-take", Case::Event(Event::Called { call: 2, input: &[0x80, 0x80, 0x04], threads: &[2, 0, 3] })),
    ("tape-call-take-none", Case::Event(Event::Called { call: 2, input: &[0x80, 0x80, 0x04], threads: &[0] })),
    ("tape-call-read", Case::Event(Event::Called { call: 6, input: &[3, 64, 4], threads: &[] })),
    (
        "tape-call-open",
        Case::Event(Event::Called {
            call: 8,
            input: &[1, 6, b'o', b'r', b'd', b'e', b'r', b's', 0x08, 0x01, 0x01, b'a', 0x05, 0x02],
            threads: &[],
        }),
    ),
    ("tape-call-hand-in", Case::Event(Event::Called { call: 1, input: &[1, 2, 3, 4, 5], threads: &[] })),
    ("bad-tape-call-0", BadEvent(Bad::Call)),
    ("bad-tape-call-11", BadEvent(Bad::Call)),
    ("bad-tape-call-threads-twice", BadEvent(Bad::Call)),
    ("bad-tape-call-fresh-trailing", BadEvent(Bad::Trailing)),
    ("bad-tape-call-open-code-4", BadEvent(Bad::OpenCode)),
    ("tape-part", Case::Event(Event::Part { link: 7, list: &[1, 1], of: 2, part: ONE_OF_TWO_PINGS })),
    ("bad-tape-part-empty", BadEvent(Bad::Part)),
    ("bad-tape-part-every", BadEvent(Bad::Part)),
    ("bad-tape-part-past", BadEvent(Bad::Part)),
    ("bad-tape-part-falls", BadEvent(Bad::Part)),
    ("bad-tape-part-frame-short", BadEvent(Bad::NotOneFrame)),
    ("bad-tape-part-untaken", BadEvent(Bad::Part)),
    ("bad-tape-part-fewer", BadEvent(Bad::Part)),
    ("bad-tape-part-walk", BadEvent(Bad::NotOneFrame)),
    ("bad-tape-part-of-huge", BadEvent(Bad::NotOneFrame)),
    // Kind 27 (SHAPES 10.4): no body.
    ("tape-held", Case::Event(Event::Held)),
    ("bad-tape-step-group-short", BadEvent(Bad::Field(Refused::PastEnd))),
    ("bad-tape-held-trailing", BadEvent(Bad::Trailing)),
    (
        "tape-part-pointed",
        Case::Event(Event::PartPointed {
            link: 7,
            list: &[1, 0],
            of: 2,
            count: 2,
            rows: &[0x28, 0, 0, 0, 0, 0, 0, 0, 3],
            part: PART_POINTED_FRAME,
        }),
    ),
    ("bad-tape-part-pointed-past", BadEvent(Bad::Part)),
    ("bad-tape-part-pointed-every", BadEvent(Bad::Part)),
    ("bad-tape-part-pointed-untaken", BadEvent(Bad::Part)),
    ("bad-tape-part-pointed-walk", BadEvent(Bad::NotOneFrame)),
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
    (
        "tape-file-stood",
        Case::Later(
            H,
            300,
            &[
                Event::Tick { steady_ns: 1_000_000, wall_ms: 1_700_000_000_001 },
                Event::LinkUp { link: 2, hello: &[1, 2, 3] },
                Event::Called { call: 8, input: &[1, 1, b'a', 8, 0], threads: &[] },
                Event::Gave { call: 8, gave: 1, bytes: None },
                Event::Called { call: 2, input: &[0], threads: &[0] },
                Event::Gave { call: 2, gave: 7, bytes: Some(&[10, 2, 0, 0, 0, 1, 9]) },
            ],
            &[Event::LinkDown { link: 1 }],
        ),
    ),
    ("bad-tape-file-stood-link-down", BadFile(36, Bad::Stood)),
    ("bad-tape-file-stood-late", BadFile(42, Bad::Kind)),
    ("bad-tape-file-middle", BadFile(42, Bad::Trailing)),
    ("bad-tape-file-short-body-middle", BadFile(36, Bad::Field(Refused::PastEnd))),
    ("bad-tape-file-short-body-last", BadFile(36, Bad::Field(Refused::PastEnd))),
];

/// The case's meaning as one line of JSON: the golden file's first line.
mod json {
    use super::{Case, Ends, Event, Group, Hand, Header, Pointer};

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
            Event::Free { free, written, reserve, threads, room } => format!(
                "{{\"kind\":\"free\",\"free\":{},\"written\":{},\"reserve\":{},\"threads\":{},\"room\":{}}}",
                num(free),
                num(written),
                num(reserve),
                num(threads),
                num(room)
            ),
            Event::Store { resource, form, id } => {
                format!(
                    "{{\"kind\":\"store\",\"resource\":{},\"form\":{},\"id\":{}}}",
                    num(resource),
                    num(form),
                    hex(id)
                )
            }
            Event::Boot { group: g, first, last, end } => {
                format!(
                    "{{\"kind\":\"boot\",\"group\":{},\"first\":{},\"last\":{},\"end\":\"{}\"}}",
                    group(g),
                    num(first),
                    num(last),
                    match end {
                        Ends::More => "more",
                        Ends::Last => "last",
                        Ends::Now => "now",
                    }
                )
            }
            Event::BadBatch { group: g, index, term } => {
                format!(
                    "{{\"kind\":\"bad-batch\",\"group\":{},\"index\":{},\"term\":{}}}",
                    group(g),
                    num(index),
                    num(term)
                )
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
            Event::Dropped { resource } => format!("{{\"kind\":\"dropped\",\"resource\":{}}}", num(resource)),
            Event::Drain { room } => format!("{{\"kind\":\"drain\",\"room\":{}}}", num(room)),
            Event::Health { room } => format!("{{\"kind\":\"health\",\"room\":{}}}", num(room)),
            Event::Digest { inputs, digest } => {
                format!("{{\"kind\":\"digest\",\"inputs\":{},\"digest\":{}}}", num(inputs), num(digest))
            }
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
            Event::Step { resource, group, room, asks } => format!(
                "{{\"kind\":\"step\",\"resource\":{},\"group\":{},\"room\":{},\"asks\":{}}}",
                num(resource),
                num(group),
                num(room),
                hex(asks)
            ),
            Event::Save { group: g, begins } => {
                format!("{{\"kind\":\"save\",\"group\":{},\"begins\":{begins}}}", group(g))
            }
            Event::Load { group: g, file: (hold, word, index), part, at, len } => format!(
                "{{\"kind\":\"load\",\"group\":{},\"hold\":{},\"word\":{},\"index\":{},\"part\":{},\"at\":{},\"len\":{}}}",
                group(g),
                num(hold),
                num(word),
                num(index),
                num(part),
                num(at),
                num(len)
            ),
            Event::Gave { call, gave, bytes } => format!(
                "{{\"kind\":\"gave\",\"call\":{},\"gave\":{},\"bytes\":{}}}",
                num(call),
                num(gave),
                bytes.map_or("null".to_owned(), hex)
            ),
            Event::Hand(h) => hand(h),
            Event::Called { call, input, threads } => format!(
                "{{\"kind\":\"called\",\"call\":{},\"input\":{},\"threads\":{}}}",
                num(call),
                hex(input),
                hex(threads)
            ),
            Event::Part { link, list, of, part } => format!(
                "{{\"kind\":\"part\",\"link\":{},\"list\":{},\"of\":{},\"part\":{}}}",
                num(link),
                hex(list),
                num(of),
                hex(part)
            ),
            Event::PartPointed { link, list, of, count, rows, part } => format!(
                "{{\"kind\":\"part-pointed\",\"link\":{},\"list\":{},\"of\":{},\"count\":{},\"rows\":{},\"part\":{}}}",
                num(link),
                hex(list),
                num(of),
                num(count),
                hex(rows),
                hex(part)
            ),
            Event::Held => "{\"kind\":\"held\"}".to_owned(),
        }
    }

    fn hand(h: &Hand<'_>) -> String {
        let body = match h {
            Hand::Leader { resource, group: g, term, leader, holder } => format!(
                "\"form\":\"leader\",\"resource\":{},\"group\":{},\"term\":{},\"leader\":{},\"holder\":{}",
                num(resource),
                group(g),
                num(term),
                num(leader),
                text(holder)
            ),
            Hand::Coming { resource, sessions } => {
                format!("\"form\":\"coming\",\"resource\":{},\"sessions\":{}", num(resource), hex(sessions))
            }
            Hand::Held { resource, sessions } => {
                format!("\"form\":\"held\",\"resource\":{},\"sessions\":{}", num(resource), hex(sessions))
            }
            Hand::Lapses { lapsed, waiting } => {
                format!("\"form\":\"lapses\",\"lapsed\":{},\"waiting\":{}", hex(lapsed), hex(waiting))
            }
            Hand::Half { resource, first, len, group, leader, rows } => format!(
                "\"form\":\"half\",\"resource\":{},\"first\":{},\"len\":{},\"group\":{},\"leader\":{},\"rows\":{}",
                num(resource),
                num(first),
                num(len),
                num(group),
                num(leader),
                num(rows)
            ),
            Hand::FreshHalf { resource, point, ended } => format!(
                "\"form\":\"fresh-half\",\"resource\":{},\"point\":{},\"ended\":{ended}",
                num(resource),
                num(point)
            ),
            Hand::Applied { resource, sessions, applied } => format!(
                "\"form\":\"applied\",\"resource\":{},\"sessions\":{},\"applied\":{applied}",
                num(resource),
                hex(sessions)
            ),
            Hand::Gone { resource } => format!("\"form\":\"gone\",\"resource\":{}", num(resource)),
            Hand::Dropped { link, sub } => format!("\"form\":\"dropped\",\"link\":{},\"sub\":{}", num(link), num(sub)),
            Hand::Open { resource, group, id, founds, name, options } => format!(
                "\"form\":\"open\",\"resource\":{},\"group\":{},\"id\":{},\"founds\":{founds},\"name\":{},\"options\":{}",
                num(resource),
                num(group),
                hex(id),
                text(name),
                hex(options)
            ),
            Hand::Close { resource } => format!("\"form\":\"close\",\"resource\":{}", num(resource)),
            Hand::Fresh { resource, point } => {
                format!("\"form\":\"fresh\",\"resource\":{},\"point\":{}", num(resource), num(point))
            }
            Hand::Gather => "\"form\":\"gather\"".to_string(),
            Hand::Paused { link } => format!("\"form\":\"paused\",\"link\":{}", num(link)),
            Hand::Go { link } => format!("\"form\":\"go\",\"link\":{}", num(link)),
            Hand::Holder { resource, address } => {
                format!("\"form\":\"holder\",\"resource\":{},\"address\":{}", num(resource), text(address))
            }
            Hand::Follows { resource, address } => {
                format!("\"form\":\"follows\",\"resource\":{},\"address\":{}", num(resource), text(address))
            }
            Hand::Wants { resource } => format!("\"form\":\"wants\",\"resource\":{}", num(resource)),
            Hand::Beside { addresses } => format!("\"form\":\"beside\",\"addresses\":{}", hex(addresses)),
            Hand::Taken => "\"form\":\"taken\"".to_string(),
            Hand::Records { resource, index, records } => format!(
                "\"form\":\"records\",\"resource\":{},\"index\":{},\"records\":{}",
                num(resource),
                num(index),
                hex(records)
            ),
            Hand::Known { sessions } => format!("\"form\":\"known\",\"sessions\":{}", hex(sessions)),
        };
        format!("{{\"kind\":\"hand\",{body}}}")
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
            Case::Later(h, trips, stood, events) => format!(
                "{{\"form\":\"tape\",\"header\":{},\"stood\":{{\"trips\":{},\"events\":[{}]}},\"events\":[{}]}}",
                header(h),
                num(trips),
                stood.iter().map(event).collect::<Vec<_>>().join(","),
                events.iter().map(event).collect::<Vec<_>>().join(","),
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

/// The events, one behind the other.
fn encoded(events: &[Event<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    for e in events {
        put_event(&mut out, e);
    }
    out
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
        Case::Later(h, trips, stood, events) => {
            put_header(&mut out, h);
            put_stood(&mut out, &Stood { trips: *trips, events: &encoded(stood) });
            out.extend(encoded(events));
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
            Case::Later(h, trips, stood, events) => {
                assert_eq!(write_case(case), bytes, "{name}: the meaning encodes to other bytes");
                let read = tape::read(&bytes).unwrap_or_else(|e| panic!("{name}: refused: {e:?}"));
                assert_eq!(read.header, *h, "{name}: another header");
                assert_eq!(read.stood, Some(Stood { trips: *trips, events: &encoded(stood) }), "{name}: stood");
                assert_eq!(read.iter().collect::<Vec<_>>(), events.to_vec(), "{name}: other events");
                // Cut inside what stood, it is torn there, with no event; cut anywhere else, as any file.
                let first = HEADER as usize;
                let last = bytes.len() - encoded(events).len();
                for cut in first + 1..last {
                    let read = tape::read(&bytes[..cut]).unwrap_or_else(|e| panic!("{name}: cut at {cut}: {e:?}"));
                    assert_eq!((read.stood, read.events.len()), (None, 0), "{name}: cut at {cut}");
                    assert_eq!(read.torn, (cut - first) as u64, "{name}: cut at {cut}");
                }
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

/// One event of every kind but the retired one, with fields that take
/// more than one byte.
fn one_of_each() -> Vec<Event<'static>> {
    let p = Pointer { first: 1 << 40, count: 300 };
    let g = Group { resource: MEMBER, group: 0xfffe };
    vec![
        // A frame received has bit 31 of its link clear; the pointer form
        // names the link with it clear too, and the tape sets it.
        Event::Frame { link: tape::POINTED - 1, frame: PING },
        Event::Pointed { link: tape::POINTED - 1, count: 2, rows: &[40, 0, 0, 0, 0, 0, 0, 0, 3], frame: POINTED_FRAME },
        Event::Pointer(p),
        Event::Tick { steady_ns: u64::MAX, wall_ms: 1 },
        Event::Fsync { durable: 1 << 33 },
        Event::Store { resource: u64::MAX, form: 3, id: [0xff; 16] },
        Event::Boot { group: g, first: 0, last: u64::MAX, end: Ends::Last },
        Event::BadBatch { group: g, index: u64::MAX, term: u64::MAX },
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
        Event::Hand(Hand::Leader {
            resource: u64::MAX,
            group: Group { resource: MEMBER, group: 1 },
            term: 1 << 40,
            leader: 0,
            holder: "127.0.0.1:4000",
        }),
        Event::Hand(Hand::Beside { addresses: BESIDE }),
        Event::Hand(Hand::Beside { addresses: &[0] }),
        Event::Hand(Hand::Coming { resource: u64::MAX, sessions: SESSIONS_TWO }),
        Event::Hand(Hand::Held { resource: 1, sessions: &[0] }),
        Event::Hand(Hand::Lapses { lapsed: SESSIONS_TWO, waiting: SESSIONS_ONE }),
        Event::Hand(Hand::Half { resource: 1, first: 0, len: 2048, group: 0, leader: 0, rows: u64::MAX }),
        Event::Hand(Hand::FreshHalf { resource: 1 << 20, point: u64::MAX, ended: false }),
        Event::Hand(Hand::Applied { resource: 1 << 20, sessions: SESSIONS_TWO, applied: true }),
        Event::Hand(Hand::Gone { resource: 1 }),
        Event::Hand(Hand::Dropped { link: u32::MAX, sub: u64::MAX }),
        Event::Hand(Hand::Open {
            resource: 1 << 30,
            group: 0,
            id: [0; 16],
            founds: true,
            name: "o",
            options: &[0x08, 0x00],
        }),
        Event::Hand(Hand::Open {
            resource: 1,
            group: 1,
            id: [7; 16],
            founds: false,
            name: "orders",
            options: &[0x08, 0x00],
        }),
        Event::Hand(Hand::Close { resource: u64::MAX }),
        Event::Hand(Hand::Fresh { resource: 2, point: 1 << 33 }),
        Event::Hand(Hand::Gather),
        Event::Hand(Hand::Paused { link: 0 }),
        Event::Hand(Hand::Go { link: 1 << 31 }),
        Event::Hand(Hand::Taken),
        Event::Hand(Hand::Known { sessions: SESSIONS_ONE }),
        Event::Hand(Hand::Known { sessions: &[0] }),
        Event::Called { call: 2, input: &[0x80, 0x80, 0x04], threads: &[3, 0, 0x80, 0x01, 0x81, 0x01] },
        Event::Called { call: 1, input: &[9; 200], threads: &[] },
        Event::Called { call: 3, input: &[0, 0, 0, 0, 0x33, 0, 0, 0, 0, 0], threads: &[] },
        Event::Called { call: 4, input: &[0x7f], threads: &[] },
        Event::Called { call: 5, input: &[0x80, 0x01], threads: &[] },
        Event::Called { call: 6, input: &[2, 64, form::BY_NUMBER, 3, 0, 0xac, 0x02, 0x7f], threads: &[] },
        Event::Called { call: 7, input: &[0, 0, 0], threads: &[] },
        Event::Called { call: 8, input: &[2, 0xac, 0x02], threads: &[] },
        Event::Called { call: 9, input: &[0xac, 0x02], threads: &[] },
        Event::Part { link: tape::POINTED - 1, list: &[1, 0], of: 2, part: ONE_OF_TWO_PINGS },
        Event::PartPointed {
            link: 7,
            list: &[1, 0],
            of: 2,
            count: 2,
            rows: &[40, 0, 0, 0, 0, 0, 0, 0, 3],
            part: PART_POINTED_FRAME,
        },
        Event::Free { free: u64::MAX, written: 1 << 40, reserve: 64 << 20, threads: u32::MAX, room: u64::MAX },
        Event::Held,
        Event::Step { resource: 300, group: u16::MAX, room: 1 << 20, asks: STEP_ENDS },
        Event::Save { group: g, begins: false },
        Event::Load { group: g, file: (u64::MAX, u64::MAX, 1), part: 3, at: u64::MAX - 1, len: 1 },
        Event::Gave { call: 2, gave: 317, bytes: Some(GAVE_TAKE) },
        Event::Gave { call: 10, gave: 1, bytes: Some(&[3]) },
        Event::Gave { call: 8, gave: u64::MAX, bytes: None },
    ]
}

/// A take's three items as a tape keeps them: the 300 bytes of the one in
/// the middle, notices, are left out.
const GAVE_TAKE: &[u8] = &[12, 2, 0, 0, 0, 3, 0, 0x87, 0x2c, 1, 0, 0, 13, 0, 0, 0, 0];

/// A tape leaves out of a take what the disk holds already, and the writer
/// does it: a take's items as the take filled them go on as their kept form
/// does.
#[test]
fn a_takes_items_go_on_without_what_the_disk_holds() {
    let take =
        |kinds: &[u8]| -> Vec<u8> { kinds.iter().flat_map(|&k| [&[k, 3, 0, 0, 0][..], &[k; 3]].concat()).collect() };
    let put = |bytes: &[u8]| {
        let mut out = Vec::new();
        put_event(&mut out, &Event::Gave { call: 2, gave: bytes.len() as u64, bytes: Some(bytes) });
        out
    };
    let kinds: Vec<u8> = (1..=16).collect();
    for kinds in [&kinds[..], &[1, 9, 1, 1], &[2, 16], &[7]] {
        let (whole, out) = (take(kinds), put(&take(kinds)));
        let Ok(Event::Gave { call: 2, gave, bytes: Some(kept) }) = Reader::new(&out).tape_event() else {
            panic!("{kinds:?}: does not read: {out:?}")
        };
        assert_eq!(gave, whole.len() as u64);
        let want = kinds.iter().flat_map(|&k| match k {
            1 | 7 | 8 | 16 => vec![k | 0x80, 3, 0, 0, 0],
            _ => vec![k, 3, 0, 0, 0, k, k, k],
        });
        assert_eq!(kept, want.collect::<Vec<u8>>(), "{kinds:?}");
        let mut again = Vec::new();
        put_event(&mut again, &Event::Gave { call: 2, gave, bytes: Some(kept) });
        assert_eq!(again, out, "{kinds:?}: the kept form is written as it is");
    }
}

/// A cut at its edges: slots 0 and 4,095, the first and the last, with a
/// sequence of 0 and the largest a `varint` holds.
const CUT_EDGES: &[u8] = &[2, 0, 0, 0, 0xff, 0x0f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];

/// The kinds this crate reads: 1 to the last, but the retired one.
fn kinds_read() -> Vec<u8> {
    (1..=kind::LAST).filter(|&k| k != kind::RETIRED).collect()
}

#[test]
fn every_kind_is_written_with_the_length_it_says_and_read_back() {
    let events = one_of_each();
    let mut kinds: Vec<u8> = events.iter().map(Event::kind).collect();
    kinds.dedup();
    assert_eq!(kinds, kinds_read(), "one event of each kind, in order");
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
    for end in 0..HEADER as usize {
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
        // An unknown kind, in the middle and at the end; the retired kind
        // is one.
        for k in [kind::LAST + 1, kind::RETIRED] {
            let mut b = bytes.clone();
            b[ix64(s)] = k;
            assert_eq!(tape::read(&b), Err(Refusal { at: s, why: Bad::Kind }), "event {i}, kind {k}");
        }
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
    let drawn: Vec<u8> = (1..=kind::LAST).chain([kind::STOOD]).collect();
    assert_eq!(numbers, drawn, "SHAPES 11.10 gives other kinds than this crate knows");
    // The retired kind keeps its place in the list, and the page says it is
    // retired; it is refused (`bad-tape-kind-18`).
    let note = format!("{} a Raft fact (", kind::RETIRED);
    let (_, note) = line.split_once(&note).expect("SHAPES 11.10's retired kind");
    assert!(note.split(')').next().unwrap().contains("retired"), "SHAPES 11.10 does not say kind 18 is retired");
    // Each other kind the page gives is read: one event of it reads back.
    let mut seen: Vec<u8> = one_of_each().iter().map(Event::kind).collect();
    seen.dedup();
    assert_eq!(seen, kinds_read());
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
    tape::put_chains(&mut out, [40, 43, 300]);
    assert_eq!(out, [40, 0, 0, 0, 0, 0, 0, 0, 3, 0x81, 2]);
    assert_eq!(tape::chains(&out).collect::<Vec<_>>(), [40, 43, 300]);
    // One row at the last chain number; and the walk stops at bytes it
    // cannot read, or a step past the last.
    tape::put_chains(&mut out, []);
    let mut one = Vec::new();
    tape::put_chains(&mut one, [u64::MAX]);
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

/// A frame of an `APPEND` of a batch, Raft's own entry, a member change
/// and a batch, an `APPENDED`, then an `APPEND` of one batch: whole, read
/// strictly. Its incarnation, 300, takes two bytes, so a walk that steps
/// over one byte for it loses its place.
fn member_frame() -> (Vec<u8>, Vec<Vec<u8>>) {
    use wire::raft::{self, AppendHead, Appended, Data, Head, Kind};
    use wire::rows::{Change, Conf, MemberChange};
    let batch = |len: u32, fill: u8| {
        let mut b = len.to_le_bytes().to_vec();
        b.resize(usize::try_from(len).unwrap(), fill);
        b
    };
    let batches = vec![batch(60, 1), batch(300, 2), batch(55, 3)];
    let head = Head { group: Group { resource: MEMBER, group: 1 }, incarnation: 300, from: 2, to: 1, term: 5 };
    let fields = AppendHead { head, prev_term: 5, prev_index: 9, commit: 9, kind: Kind::Entries, context: None };
    let mut f = Vec::new();
    wire::frame::begin(&mut f);
    let at = raft::begin_append(&mut f, &fields, 4);
    raft::put_entry(&mut f, 5, Data::Batch(&batches[0]));
    raft::put_entry(&mut f, 5, Data::Empty);
    raft::put_entry(&mut f, 5, Data::Member(Conf::Simple(MemberChange { change: Change::Learner, peer: 3 })));
    raft::put_entry(&mut f, 5, Data::Batch(&batches[1]));
    raft::end_append(&mut f, at, &fields).unwrap();
    let a = Appended {
        head,
        index: 9,
        hint_index: 0,
        hint_term: 0,
        kind: Kind::Entries,
        refused: false,
        context: None,
        unhealthy: false,
    };
    raft::put_appended(&mut f, &a).unwrap();
    let next = AppendHead { prev_index: 13, ..fields };
    let at = raft::begin_append(&mut f, &next, 1);
    raft::put_entry(&mut f, 5, Data::Batch(&batches[2]));
    raft::end_append(&mut f, at, &next).unwrap();
    wire::frame::seal(&mut f, 1, &[]).unwrap();
    wire::frame::read(&f, wire::frame::CAP).unwrap();
    (f, batches)
}

#[test]
fn a_frame_in_its_pointer_form_is_put_back_whole_from_its_rows() {
    let (whole, batches) = member_frame();
    let mut left = Vec::new();
    assert_eq!(tape::leave_out(&whole, &mut left), 3, "three batches; Raft's own entry and the change have none");
    let gone: usize = batches.iter().map(Vec::len).sum();
    assert_eq!(left.len() + gone, whole.len());
    // Rows 40, 41 and 300 hold the three batches.
    let chains = [40, 41, 300];
    let mut rows = Vec::new();
    tape::put_chains(&mut rows, chains);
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
    tape::put_chains(&mut more, [40, 41, 300, 301]);
    assert_eq!(tape::put_back(&left, &more, batch_of, &mut Vec::new()), Err(Bad::NotOneFrame));
    // A frame with no APPEND leaves nothing out, and is put back as it was.
    let mut ping = Vec::new();
    assert_eq!(tape::leave_out(PING, &mut ping), 0);
    assert_eq!(ping, PING);
}

/// A part in its pointer form is walked past an `APPEND`'s context, which
/// comes after its entries (SHAPES 7.4), and its frame's length has room
/// for what is left out (SHAPES 10.4, "What a reader checks"): the batches
/// of each `APPEND`, at least 55 bytes each, and 6 bytes for a message not
/// taken, whatever the `APPEND` says of its own length.
#[test]
fn a_part_in_its_pointer_form_has_room_for_its_batches_and_the_messages_left_out() {
    use wire::raft::{self, AppendHead, Data, Head, Kind};
    let head = Head { group: Group { resource: MEMBER, group: 1 }, incarnation: 0, from: 2, to: 1, term: 5 };
    let entries = AppendHead { head, prev_term: 5, prev_index: 9, commit: 9, kind: Kind::Entries, context: None };
    let mut batch = 55u32.to_le_bytes().to_vec();
    batch.resize(55, 7);
    let mut f = Vec::new();
    wire::frame::begin(&mut f);
    let at = raft::begin_append(&mut f, &entries, 1);
    raft::put_entry(&mut f, 5, Data::Batch(&batch));
    raft::end_append(&mut f, at, &entries).unwrap();
    let beat = AppendHead { kind: Kind::Heartbeat, context: Some(&[9; 16]), ..entries };
    let at = raft::begin_append(&mut f, &beat, 0);
    raft::end_append(&mut f, at, &beat).unwrap();
    // The message not taken, the least one there can be: its head alone.
    f.extend_from_slice(&[0x03, 0, 0, 0, 0, 0]);
    let said = u32::try_from(f.len() - 12).unwrap();
    f[4..8].copy_from_slice(&said.to_le_bytes());
    let (mut part, mut left) = (Vec::new(), Vec::new());
    assert_eq!(tape::part_of(&f, &[2, 0, 1], &mut part), Some(3));
    assert_eq!(tape::leave_out(&part, &mut left), 1);
    let rows = [40, 0, 0, 0, 0, 0, 0, 0];
    let written = |part: &[u8]| {
        let mut out = Vec::new();
        put_event(&mut out, &Event::PartPointed { link: 4, list: &[2, 0, 1], of: 3, count: 1, rows: &rows, part });
        Reader::new(&out).tape_event().map(|_| ())
    };
    assert_eq!(written(&left), Ok(()), "the frame's length to the byte, a context in the part");
    let mut short = left.clone();
    short[4..8].copy_from_slice(&(said - 1).to_le_bytes());
    assert_eq!(written(&short), Err(Bad::NotOneFrame), "a frame one byte too short for the message left out");
    // The same frame, whose first `APPEND` (its length at bytes 14 to 17)
    // says less than its entries and an empty batch take.
    short[14] ^= 4;
    assert_eq!(written(&short), Err(Bad::NotOneFrame), "the frame is as short, whatever its APPEND says");
}

/// Kind 25 (SHAPES 10.4, "A frame in part"): the event holds the frame's
/// header and the messages on the list, each whole, and no byte of the
/// others, in the plain form and in the pointer form, where the batches
/// named are those of the part. The writer from the whole frame and the
/// writer of the event give the same bytes.
#[test]
fn a_frame_in_part_holds_its_listed_messages_and_no_byte_of_the_others() {
    let (whole, batches) = member_frame();
    // Messages: 0, the APPEND of two batches; 1, the APPENDED; 2, the
    // APPEND of one.
    let mut messages = Vec::new();
    let mut at = 12;
    while at < whole.len() {
        let len = u32::from_le_bytes(whole[at + 2..at + 6].try_into().unwrap());
        let end = at + 6 + usize::try_from(len).unwrap();
        messages.push(&whole[at..end]);
        at = end;
    }
    assert_eq!(messages.len(), 3);
    let places = [&[0u64][..], &[1], &[2], &[0, 1], &[0, 2], &[1, 2], &[0, 1, 2]];
    let named = [&[0usize, 1][..], &[], &[2], &[0, 1], &[0, 1, 2], &[2], &[0, 1, 2]];
    for (places, named) in places.into_iter().zip(named) {
        let mut list = Vec::new();
        tape::put_rising(&mut list, places);
        let mut want = whole[..12].to_vec();
        want.extend(places.iter().flat_map(|&p| messages[ix64(p)]));
        let mut part = vec![9];
        assert_eq!(tape::part_of(&whole, &list, &mut part), Some(3));
        assert_eq!(part, want, "{places:?}: the header and the messages listed");
        let e = Event::Part { link: 4, list: &list, of: 3, part: &part };
        let (mut out, mut straight) = (Vec::new(), Vec::new());
        put_event(&mut out, &e);
        assert!(tape::put_part(&mut straight, 4, &list, &whole));
        assert_eq!(straight, out, "{places:?}: the same event straight from the frame");
        // A list that names every message is kind 1's, and kind 25 refuses
        // it, in both forms.
        let every = places.len() == 3;
        let reads = |bytes: &[u8], e: Event<'_>| {
            let read = Reader::new(bytes).tape_event();
            assert!(if every { read == Err(Bad::Part) } else { read == Ok(e) }, "{places:?}: {read:?}");
        };
        reads(&out, e);
        // The pointer form.
        let mut left = Vec::new();
        let count = tape::leave_out(&part, &mut left);
        assert_eq!(count, wire::num::len64(named), "{places:?}");
        let gone: usize = named.iter().map(|&k| batches[k].len()).sum();
        assert_eq!(left.len() + gone, part.len(), "{places:?}: no batch stays in, and nothing else goes");
        if count == 0 {
            continue;
        }
        let chains: Vec<u64> = (0..count).map(|k| 7 + 2 * k).collect();
        let mut rows = Vec::new();
        tape::put_chains(&mut rows, chains.iter().copied());
        let batch_of = |c: u64| chains.iter().position(|&x| x == c).map(|k| batches[named[k]].as_slice());
        let mut again = Vec::new();
        tape::put_back(&left, &rows, batch_of, &mut again).unwrap();
        assert_eq!(again, part, "{places:?}");
        let e = Event::PartPointed { link: 4, list: &list, of: 3, count, rows: &rows, part: &left };
        out.clear();
        put_event(&mut out, &e);
        reads(&out, e);
    }
    // A place past the messages, or a frame whose messages do not end with
    // it, gives no event, and nothing is written.
    let mut out = Vec::new();
    assert!(!tape::put_part(&mut out, 4, &[1, 3], &whole));
    assert!(!tape::put_part(&mut out, 4, &[1, 0], &whole[..whole.len() - 1]));
    assert!(!tape::put_part(&mut out, 4, &[1, 0], &whole[..11]));
    assert_eq!(out, []);
}
