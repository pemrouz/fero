//! The table of golden cases: every file of `golden/` that `tests/golden.rs`
//! checks, by name, with what its bytes say ([`meaning`]).

mod meaning;

pub use meaning::{nested, read, Case, Form, Meaning, C, H, HO, Q, R, RB, X};

use meaning::{with_op, with_ttl, PLAIN, ROOM, V};
use wire::ask::{Guard, TTL_KEPT, TTL_MOST};
use wire::batch::Head;
use wire::change::{Step, Type};
use wire::hand;
use wire::op::Op;
use wire::record::{Numbers, Outcome, Reason, MARK_STREAM};
use wire::{Refused, Version};
use Case::{Bad, Good};

const U1: Step<'static> = Step::Text("u1");
const N9: Numbers = Numbers { stream: 9, number: 3, floor: 2 };
/// The stream of the deriver reader "totals" from source slot 7 (SHAPES 5.2
/// field 5): bit 63, then in bits 12 to 62 the low 51 bits of FNV-1a 64 of
/// "totals", 0x10d39cf61f152e4a, then the slot.
const TOTALS: u64 = MARK_STREAM | (0x3_9cf6_1f15_2e4a << 12) | 7;
/// The head of the golden batches: a zero resource id, as in the
/// simulator, group 1, term 2, base offset 5, and a writer time.
const HEAD: Head = Head { resource: [0; 16], group: 1, term: 2, base: 5, time: 1_700_000_000_000 };
/// `record-long`: its length takes two bytes.
const RECORD_LONG: R<'static> = R {
    seq: 5,
    more: &[],
    numbers: Some(N9),
    mark: false,
    body: RB::Change(C {
        ty: Type::Update,
        rows: &[U1],
        path: &[Step::Text("notes")],
        at: None,
        value: Some(V::Text(
            "abcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghij\
                 abcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghij",
        )),
    }),
    tail: &[],
};
/// `record-wide-numbers`: each number takes more than one byte, and the
/// stream is past 2^53.
const RECORD_WIDE: R<'static> = R {
    seq: 1 << 32,
    more: &[],
    numbers: Some(Numbers { stream: (1 << 53) + 1, number: 70_000, floor: 300 }),
    mark: false,
    body: RB::Change(C { ty: Type::Update, rows: &[U1], path: &[], at: None, value: Some(V::Int(5)) }),
    tail: &[],
};
/// The records of `batch-long`.
const LONG: &[R<'static>] = &[RECORD_LONG, RECORD_WIDE];
/// The records of `batch-three`: those of `record-change` and
/// `record-outcome`, then a remove.
const THREE: &[R<'static>] = &[
    R {
        seq: 5,
        more: &[],
        numbers: Some(N9),
        mark: false,
        body: RB::Change(C {
            ty: Type::Update,
            rows: &[U1],
            path: &[Step::Text("name")],
            at: None,
            value: Some(V::Text("ab")),
        }),
        tail: &[],
    },
    R {
        seq: 6,
        more: &[],
        numbers: Some(Numbers { stream: 9, number: 4, floor: 4 }),
        mark: false,
        body: RB::Outcome(&[U1], Outcome::Refusal(50)),
        tail: &[],
    },
    R {
        seq: 7,
        more: &[],
        numbers: Some(Numbers { stream: 9, number: 5, floor: 1 }),
        mark: false,
        body: RB::Change(C {
            ty: Type::Remove,
            rows: &[Step::Text("eu"), U1],
            path: &[Step::Text("x")],
            at: None,
            value: None,
        }),
        tail: &[],
    },
];
/// An expiry of the row `eu`, `u1`, at sequence 300 of the slot leader's own
/// stream.
const fn expiry(why: Reason) -> R<'static> {
    R {
        seq: 300,
        more: &[],
        numbers: Some(Numbers { stream: 0, number: 300, floor: 300 }),
        mark: false,
        body: RB::Expiry(&[Step::Text("eu"), U1], why),
        tail: &[],
    }
}
/// A version, made in a constant.
const fn version(epoch: u32, seq: u64) -> Version {
    match Version::new(epoch, seq) {
        Ok(v) => v,
        Err(_) => panic!("not a version"),
    }
}
/// A change to row `u1` that sets it to `value`, or its field `n` when
/// `path` says so.
const fn u1_set<'a>(path: &'a [Step<'a>], value: V<'a>) -> C<'a> {
    C { ty: Type::Update, rows: &[U1], path, at: None, value: Some(value) }
}
/// Field `n`.
const N: &[Step<'static>] = &[Step::Text("n")];
/// A room `g1`'s one step.
const G1: &[Step<'static>] = &[Step::Text("g1")];
/// A room's rows: `u1`, 1.
const ROWS: V<'static> = V::Object(&[("u1", V::Int(1))]);

/// A change to row `u1` that sets it to null: 7 bytes.
const U1_NULL: C<'static> = C { ty: Type::Update, rows: &[U1], path: &[], at: None, value: Some(V::Null) };

/// The head most hand-in files share: a zero resource id, group 1, link 7,
/// ask 3. Its group's 18 bytes are not all zero, so they name a group.
const HAND: hand::Head = hand::Head { resource: [0; 16], group: 1, link: 7, ask: 3 };

/// The head of a root call's end: group "none", link 7, ask 3.
const HAND_NONE: hand::Head = hand::Head::of_no_group(7, 3);

/// A resource id that is not zero.
const RESOURCE_1_TO_16: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

/// A change that sets field `name` of row `u1` to "ab".
const U1_NAME: C<'static> =
    C { ty: Type::Update, rows: &[U1], path: &[Step::Text("name")], at: None, value: Some(V::Text("ab")) };

/// Every golden file, by name without `.txt`, and its case.
pub const CASES: &[(&str, Case)] = &[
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
    ("bad-position-epoch", Bad(Form::Position, Refused::EpochTooBig)),
    ("bad-position-seq", Bad(Form::Position, Refused::SeqTooBig)),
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
    ("bad-value-tag-11", Bad(Form::Value, Refused::MustUnderstand)),
    ("bad-value-tag-12-body", Bad(Form::Value, Refused::MustUnderstand)),
    ("bad-value-tag-255", Bad(Form::Value, Refused::MustUnderstand)),
    ("bad-value-tag-13-nested", Bad(Form::Value, Refused::MustUnderstand)),
    ("bad-value-tag-11-past-end", Bad(Form::Value, Refused::PastEnd)),
    ("value-float", Good(Meaning::Value(V::Float(0x3ff8_0000_0000_0000)))),
    ("value-float-nan", Good(Meaning::Value(V::Float(0x7ff8_0000_0000_0000)))),
    ("value-float-minus-zero", Good(Meaning::Value(V::Float(0x8000_0000_0000_0000)))),
    ("value-float-infinity", Good(Meaning::Value(V::Float(0x7ff0_0000_0000_0000)))),
    ("value-float-minus-infinity", Good(Meaning::Value(V::Float(0xfff0_0000_0000_0000)))),
    ("value-float-max", Good(Meaning::Value(V::Float(0x7fef_ffff_ffff_ffff)))),
    ("value-float-min", Good(Meaning::Value(V::Float(1)))),
    ("value-float-2-31", Good(Meaning::Value(V::Float(0x41e0_0000_0000_0000)))),
    ("value-float-below-i32", Good(Meaning::Value(V::Float(0xc1e0_0000_0020_0000)))),
    (
        "value-object-float",
        Good(Meaning::Value(V::Object(&[
            ("a", V::Float(0x8000_0000_0000_0000)),
            ("b", V::Float(0x7ff8_0000_0000_0000)),
        ]))),
    ),
    ("bad-value-float-nan-payload", Bad(Form::Value, Refused::OtherNan)),
    ("bad-value-float-nan-sign", Bad(Form::Value, Refused::OtherNan)),
    ("bad-value-float-nan-signalling", Bad(Form::Value, Refused::OtherNan)),
    ("bad-value-float-nested", Bad(Form::Value, Refused::OtherNan)),
    ("bad-value-float-zero", Bad(Form::Value, Refused::IntAsFloat)),
    ("bad-value-float-one", Bad(Form::Value, Refused::IntAsFloat)),
    ("bad-value-float-int-max", Bad(Form::Value, Refused::IntAsFloat)),
    ("bad-value-float-int-min", Bad(Form::Value, Refused::IntAsFloat)),
    ("bad-value-float-past-end", Bad(Form::Value, Refused::PastEnd)),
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
    (
        "change-field-float",
        Good(Meaning::Change(C {
            ty: Type::Update,
            rows: &[U1],
            path: &[Step::Text("x")],
            at: None,
            value: Some(V::Float(0x7ff8_0000_0000_0000)),
        })),
    ),
    (
        "change-set-float",
        Good(Meaning::Change(C {
            ty: Type::Update,
            rows: &[U1],
            path: &[],
            at: None,
            value: Some(V::Float(0x8000_0000_0000_0000)),
        })),
    ),
    ("bad-change-float-nan", Bad(Form::Change, Refused::OtherNan)),
    ("bad-change-field-float-nan", Bad(Form::Change, Refused::OtherNan)),
    ("bad-change-step-2-53", Bad(Form::Change, Refused::StepTooBig)),
    ("bad-change-step-tag-3", Bad(Form::Change, Refused::BadStep)),
    ("bad-change-no-row", Bad(Form::Change, Refused::EmptyKey)),
    ("bad-change-kind-mark", Bad(Form::Change, Refused::BadKind)),
    ("outcome-refused", Good(Meaning::Outcome(&[U1], Outcome::Refusal(50)))),
    ("outcome-nothing", Good(Meaning::Outcome(&[Step::Text("eu"), U1], Outcome::Nothing))),
    ("outcome-call-taken", Good(Meaning::Outcome(&[Step::Number(7)], Outcome::CallTaken))),
    ("outcome-room-nothing", Good(Meaning::Outcome(&[Step::Text("g1")], Outcome::RoomNothing))),
    ("bad-outcome-path", Bad(Form::Outcome, Refused::BadOutcome)),
    ("bad-outcome-5", Bad(Form::Outcome, Refused::BadOutcome)),
    ("bad-outcome-room-row", Bad(Form::Outcome, Refused::BadOutcome)),
    ("bad-outcome-code-0", Bad(Form::Outcome, Refused::BadOutcome)),
    (
        "record-change",
        Good(Meaning::Record(R {
            seq: 5,
            more: &[],
            numbers: Some(N9),
            mark: false,
            body: RB::Change(C {
                ty: Type::Update,
                rows: &[U1],
                path: &[Step::Text("name")],
                at: None,
                value: Some(V::Text("ab")),
            }),
            tail: &[],
        })),
    ),
    (
        "record-change-float",
        Good(Meaning::Record(R {
            seq: 6,
            more: &[],
            numbers: Some(Numbers { stream: 9, number: 4, floor: 2 }),
            mark: false,
            body: RB::Change(C {
                ty: Type::Update,
                rows: &[U1],
                path: &[Step::Text("x")],
                at: None,
                value: Some(V::Float(0xfff0_0000_0000_0000)),
            }),
            tail: &[],
        })),
    ),
    (
        "record-outcome",
        Good(Meaning::Record(R {
            seq: 6,
            more: &[],
            numbers: Some(Numbers { stream: 9, number: 4, floor: 4 }),
            mark: false,
            body: RB::Outcome(&[U1], Outcome::Refusal(50)),
            tail: &[],
        })),
    ),
    (
        "record-remove-depth-2",
        Good(Meaning::Record(R {
            seq: 300,
            more: &[],
            numbers: Some(Numbers { stream: 9, number: 5, floor: 1 }),
            mark: false,
            body: RB::Change(C {
                ty: Type::Remove,
                rows: &[Step::Text("eu"), U1],
                path: &[Step::Text("x")],
                at: None,
                value: None,
            }),
            tail: &[],
        })),
    ),
    (
        "record-insert-at",
        Good(Meaning::Record(R {
            seq: 8,
            more: &[],
            numbers: Some(Numbers { stream: 9, number: 6, floor: 6 }),
            mark: false,
            body: RB::Change(C {
                ty: Type::Insert,
                rows: &[Step::Text("l")],
                path: &[],
                at: Some(Step::Number(2)),
                value: Some(V::Int(7)),
            }),
            tail: &[],
        })),
    ),
    (
        "record-mark",
        Good(Meaning::Record(R {
            seq: 7,
            more: &[],
            numbers: Some(Numbers { stream: TOTALS, number: 300 * 256 + 1, floor: 300 * 256 + 1 }),
            mark: true,
            body: RB::Change(C { ty: Type::Update, rows: &[U1], path: &[], at: None, value: Some(V::Int(5)) }),
            tail: &[],
        })),
    ),
    (
        "record-bare-mark",
        Good(Meaning::Record(R {
            seq: 7,
            more: &[],
            numbers: Some(Numbers { stream: TOTALS, number: 300 * 256 + 255, floor: 300 * 256 + 255 }),
            mark: true,
            body: RB::Mark(9),
            tail: &[],
        })),
    ),
    (
        "record-outcome-mark",
        Good(Meaning::Record(R {
            seq: 8,
            more: &[],
            numbers: Some(Numbers { stream: TOTALS, number: 300 * 256 + 2, floor: 300 * 256 + 1 }),
            mark: true,
            body: RB::Outcome(&[U1], Outcome::Refusal(50)),
            tail: &[],
        })),
    ),
    (
        "record-more-flags",
        Good(Meaning::Record(R {
            seq: 9,
            more: &[0x01],
            numbers: Some(Numbers { stream: 9, number: 7, floor: 7 }),
            mark: false,
            body: RB::Change(U1_NULL),
            tail: &[0xe8, 0x07, 0xe8, 0x07],
        })),
    ),
    // A write taken under a lock: field 13 behind more-flags bit 2, after
    // field 12 and before field 15 when bit 0 is set too, and on a remove
    // of nothing (spec/SURFACE.md 5.16).
    (
        "record-lock",
        Good(Meaning::Record(R {
            seq: 9,
            more: &[0x04],
            numbers: Some(Numbers { stream: 9, number: 7, floor: 7 }),
            mark: false,
            body: RB::Change(U1_NULL),
            tail: &[0x03, 0x6a, 0x6f, 0x62, 0x01, 0x05],
        })),
    ),
    (
        "record-lock-end",
        Good(Meaning::Record(R {
            seq: 9,
            more: &[0x05],
            numbers: Some(Numbers { stream: 9, number: 7, floor: 7 }),
            mark: false,
            body: RB::Change(U1_NULL),
            tail: &[0xe8, 0x07, 0x03, 0x6a, 0x6f, 0x62, 0x01, 0x05, 0xe8, 0x07],
        })),
    ),
    // A tied row (spec/SURFACE.md 5.17): bit 1, no field, alone and with
    // an end.
    (
        "record-tie",
        Good(Meaning::Record(R {
            seq: 9,
            more: &[0x02],
            numbers: Some(Numbers { stream: 9, number: 7, floor: 7 }),
            mark: false,
            body: RB::Change(U1_NULL),
            tail: &[],
        })),
    ),
    (
        "record-tie-end",
        Good(Meaning::Record(R {
            seq: 9,
            more: &[0x03],
            numbers: Some(Numbers { stream: 9, number: 7, floor: 7 }),
            mark: false,
            body: RB::Change(U1_NULL),
            tail: &[0xe8, 0x07, 0xe8, 0x07],
        })),
    ),
    (
        "record-nothing-lock",
        Good(Meaning::Record(R {
            seq: 6,
            more: &[0x04],
            numbers: Some(Numbers { stream: 9, number: 4, floor: 4 }),
            mark: false,
            body: RB::Outcome(&[U1], Outcome::Nothing),
            tail: &[0x03, 0x6a, 0x6f, 0x62, 0x01, 0x05],
        })),
    ),
    (
        "record-tail",
        Good(Meaning::Record(R {
            seq: 10,
            more: &[],
            numbers: Some(Numbers { stream: 9, number: 8, floor: 8 }),
            mark: false,
            body: RB::Change(U1_NULL),
            tail: &[0xaa, 0xbb, 0xcc],
        })),
    ),
    (
        "record-skip-kind-5",
        Good(Meaning::Record(R {
            seq: 11,
            more: &[],
            numbers: None,
            mark: false,
            body: RB::Skipped(5),
            tail: &[0x01, 0x02, 0x03, 0x04],
        })),
    ),
    ("record-long", Good(Meaning::Record(RECORD_LONG))),
    ("record-wide-numbers", Good(Meaning::Record(RECORD_WIDE))),
    // A handler's write to its own group, in the slot leader's own stream
    // (SHAPES 5.2 fields 5 and 7): stream 0, numbered by the slot sequence
    // the record takes, with its floor that number.
    (
        "record-own-stream",
        Good(Meaning::Record(R {
            seq: 12,
            more: &[],
            numbers: Some(Numbers { stream: 0, number: 12, floor: 12 }),
            mark: false,
            body: RB::Change(C {
                ty: Type::Update,
                rows: &[U1],
                path: &[Step::Text("name")],
                at: None,
                value: Some(V::Text("ab")),
            }),
            tail: &[],
        })),
    ),
    // An expiry (spec/SURFACE.md 5.13 pick 3): the slot leader's own stream,
    // its number and floor the slot sequence, and its one legal form.
    ("record-expiry-ttl", Good(Meaning::Record(expiry(Reason::Ttl)))),
    ("record-expiry", Good(Meaning::Record(expiry(Reason::Max)))),
    ("record-expiry-where", Good(Meaning::Record(expiry(Reason::Where)))),
    ("record-expiry-session", Good(Meaning::Record(expiry(Reason::Session)))),
    ("bad-record-expiry-update", Bad(Form::Record, Refused::BadKind)),
    ("bad-record-expiry-at", Bad(Form::Record, Refused::BadKind)),
    ("bad-record-expiry-mark", Bad(Form::Record, Refused::BadKind)),
    ("bad-record-expiry-more", Bad(Form::Record, Refused::BadKind)),
    ("bad-record-expiry-path", Bad(Form::Record, Refused::BadOutcome)),
    ("bad-record-expiry-reason-0", Bad(Form::Record, Refused::BadOutcome)),
    ("bad-record-expiry-reason-5", Bad(Form::Record, Refused::BadOutcome)),
    ("bad-record-no-stream", Bad(Form::Record, Refused::PastEnd)),
    ("bad-record-kind-7", Bad(Form::Record, Refused::MustUnderstand)),
    ("bad-record-type-3", Bad(Form::Record, Refused::MustUnderstand)),
    ("bad-record-value-tag-11", Bad(Form::Record, Refused::MustUnderstand)),
    ("bad-record-skip-type-3", Bad(Form::Record, Refused::MustUnderstand)),
    ("bad-record-outcome-at", Bad(Form::Record, Refused::BadKind)),
    ("bad-record-mark-slot", Bad(Form::Record, Refused::BadSlot)),
    ("bad-record-mark-no-bit", Bad(Form::Record, Refused::BadMark)),
    ("bad-record-mark-plain-stream", Bad(Form::Record, Refused::BadMark)),
    ("bad-record-bare-mark-no-bit", Bad(Form::Record, Refused::BadKind)),
    ("bad-record-bare-mark-plain-stream", Bad(Form::Record, Refused::BadMark)),
    ("bad-record-outcome-mark-plain-stream", Bad(Form::Record, Refused::BadMark)),
    ("bad-record-outcome-mark-no-bit", Bad(Form::Record, Refused::BadMark)),
    ("bad-record-flags-zero", Bad(Form::Record, Refused::EmptyFlags)),
    ("bad-record-change-past-length", Bad(Form::Record, Refused::PastEnd)),
    // An end with no length after it, a length of 0 or one of 2^53 (SHAPES
    // 5.2 field 15): the length is the ttl the end came from, so its refusal
    // is a ttl's.
    ("bad-record-end-no-length", Bad(Form::Record, Refused::BadTtl)),
    ("bad-record-length-0", Bad(Form::Record, Refused::BadTtl)),
    ("bad-record-length-2-53", Bad(Form::Record, Refused::BadTtl)),
    ("batch-empty", Good(Meaning::Batch(HEAD, &[]))),
    ("batch-one", Good(Meaning::Batch(HEAD, THREE.split_at(1).0))),
    ("batch-three", Good(Meaning::Batch(HEAD, THREE))),
    ("batch-long", Good(Meaning::Batch(HEAD, LONG))),
    ("bad-batch-crc", Bad(Form::Batch, Refused::BadCrc)),
    ("bad-batch-length", Bad(Form::Batch, Refused::BadLength)),
    ("bad-batch-short", Bad(Form::Batch, Refused::BadLength)),
    ("bad-batch-entry-kind-1", Bad(Form::Batch, Refused::BadEntryKind)),
    ("bad-batch-count-past", Bad(Form::Batch, Refused::PastEnd)),
    ("bad-batch-trailing", Bad(Form::Batch, Refused::Trailing)),
    ("bad-batch-record", Bad(Form::Batch, Refused::MustUnderstand)),
    (
        "ask-write-version",
        Good(Meaning::AskWrite(
            C { ty: Type::Update, rows: &[U1], path: &[Step::Text("name")], at: None, value: Some(V::Text("ab")) },
            Guard::Version(version(1, 300)),
            false,
            PLAIN,
        )),
    ),
    (
        "ask-write-remove",
        Good(Meaning::AskWrite(
            C { ty: Type::Remove, rows: &[U1], path: &[Step::Text("x")], at: None, value: None },
            Guard::None,
            false,
            PLAIN,
        )),
    ),
    (
        "ask-write-equals",
        Good(Meaning::AskWrite(
            C { ty: Type::Update, rows: &[U1], path: &[Step::Text("a")], at: None, value: Some(V::Int(2)) },
            Guard::Equals(&[0x05, 0x02]),
            false,
            PLAIN,
        )),
    ),
    ("ask-write-lock", Good(Meaning::AskWrite(U1_NULL, Guard::Lock("l", version(0, 7)), false, PLAIN))),
    (
        "ask-write-mark",
        Good(Meaning::AskWrite(
            C {
                ty: Type::Insert,
                rows: &[Step::Text("l")],
                path: &[],
                at: Some(Step::Number(2)),
                value: Some(V::Int(7)),
            },
            Guard::Absent,
            true,
            PLAIN,
        )),
    ),
    ("ask-mark", Good(Meaning::AskMark(9))),
    ("bad-ask-mark-slot", Bad(Form::AskMark, Refused::BadSlot)),
    ("bad-ask-mark-no-bit", Bad(Form::AskMark, Refused::BadKind)),
    ("bad-ask-mark-type", Bad(Form::AskMark, Refused::BadKind)),
    ("bad-ask-mark-at", Bad(Form::AskMark, Refused::BadKind)),
    ("bad-ask-mark-more", Bad(Form::AskMark, Refused::BadKind)),
    ("bad-ask-mark-type-3", Bad(Form::AskMark, Refused::MustUnderstand)),
    ("bad-ask-guard-7", Bad(Form::AskWrite, Refused::BadGuard)),
    ("bad-ask-kind-outcome", Bad(Form::AskWrite, Refused::BadKind)),
    ("bad-ask-more-flags", Bad(Form::AskWrite, Refused::BadKind)),
    ("bad-ask-type-3", Bad(Form::AskWrite, Refused::MustUnderstand)),
    ("bad-ask-type-3-outcome", Bad(Form::AskWrite, Refused::MustUnderstand)),
    ("bad-ask-type-3-more", Bad(Form::AskWrite, Refused::MustUnderstand)),
    // What a write's more flags say (since slice 4): a ttl, an op, and a
    // room write (SHAPES 7.5 fields 14, 16 and 20).
    ("ask-write-ttl", Good(Meaning::AskWrite(u1_set(&[], V::Int(7)), Guard::None, false, with_ttl(1000)))),
    ("ask-write-ttl-most", Good(Meaning::AskWrite(u1_set(N, V::Int(7)), Guard::Absent, false, with_ttl(TTL_MOST)))),
    ("ask-write-op-add", Good(Meaning::AskWrite(u1_set(N, V::Int(-1)), Guard::None, false, with_op(Op::Add, 0)))),
    ("ask-write-op-max", Good(Meaning::AskWrite(u1_set(N, V::Int(-1)), Guard::None, false, with_op(Op::Max, 0)))),
    ("ask-write-op-min", Good(Meaning::AskWrite(u1_set(N, V::Int(-1)), Guard::None, false, with_op(Op::Min, 0)))),
    (
        "ask-write-op-merge",
        Good(Meaning::AskWrite(
            u1_set(&[], V::Object(&[("a", V::Int(1))])),
            Guard::Present,
            false,
            with_op(Op::Merge, 0),
        )),
    ),
    (
        "ask-write-op-min-bound",
        Good(Meaning::AskWrite(
            u1_set(N, V::Int(1)),
            Guard::None,
            false,
            with_op(Op::Bounded { min: Some(&[0x05, 0x00]), max: None }, 0),
        )),
    ),
    (
        "ask-write-op-max-bound",
        Good(Meaning::AskWrite(
            u1_set(N, V::Int(1)),
            Guard::None,
            false,
            with_op(Op::Bounded { min: None, max: Some(&[0x05, 0xd0, 0x0f]) }, 0),
        )),
    ),
    (
        "ask-write-op-ttl",
        Good(Meaning::AskWrite(
            u1_set(N, V::Int(1)),
            Guard::None,
            true,
            with_op(Op::Bounded { min: Some(&[0x05, 0x00]), max: Some(&[0x05, 0xd0, 0x0f]) }, 300),
        )),
    ),
    (
        "ask-write-touch",
        Good(Meaning::AskWrite(u1_set(&[], V::Undefined), Guard::None, false, with_op(Op::Touch, 1000))),
    ),
    (
        "ask-write-room-set",
        Good(Meaning::AskWrite(
            C { ty: Type::Update, rows: G1, path: &[], at: None, value: Some(ROWS) },
            Guard::None,
            false,
            ROOM,
        )),
    ),
    (
        "ask-write-room-remove",
        Good(Meaning::AskWrite(
            C { ty: Type::Remove, rows: G1, path: &[], at: None, value: None },
            Guard::None,
            false,
            ROOM,
        )),
    ),
    ("bad-ask-ttl-0", Bad(Form::AskWrite, Refused::BadTtl)),
    ("bad-ask-ttl-past", Bad(Form::AskWrite, Refused::BadTtl)),
    ("bad-ask-ttl-remove", Bad(Form::AskWrite, Refused::BadTtl)),
    ("bad-ask-ttl-at", Bad(Form::AskWrite, Refused::BadTtl)),
    ("bad-ask-more-0", Bad(Form::AskWrite, Refused::BadKind)),
    ("bad-ask-more-room-ttl", Bad(Form::AskWrite, Refused::BadKind)),
    ("bad-ask-more-room-op", Bad(Form::AskWrite, Refused::BadKind)),
    ("bad-ask-more-tie-room", Bad(Form::AskWrite, Refused::BadKind)),
    // A tie (spec/SURFACE.md 5.17): never on a remove, nor on a marked
    // write, whose stream no lease binds.
    ("bad-ask-tie-remove", Bad(Form::AskWrite, Refused::BadKind)),
    ("bad-ask-tie-mark", Bad(Form::AskWrite, Refused::BadKind)),
    ("bad-ask-op-0", Bad(Form::AskWrite, Refused::BadOp)),
    ("bad-ask-op-7", Bad(Form::AskWrite, Refused::BadOp)),
    ("bad-ask-op-bounds-0", Bad(Form::AskWrite, Refused::BadOp)),
    ("bad-ask-op-bounds-4", Bad(Form::AskWrite, Refused::BadOp)),
    ("bad-ask-op-insert", Bad(Form::AskWrite, Refused::BadOp)),
    ("bad-ask-touch-field", Bad(Form::AskWrite, Refused::BadOp)),
    ("bad-ask-touch-value", Bad(Form::AskWrite, Refused::BadOp)),
    ("bad-ask-room-mark", Bad(Form::AskWrite, Refused::BadMark)),
    ("bad-ask-room-guard", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-two-steps", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-path", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-not-object", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-insert", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-at", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-three-steps", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-array", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-remove-at", Bad(Form::AskWrite, Refused::BadRoom)),
    ("bad-ask-room-remove-guard", Bad(Form::AskWrite, Refused::BadRoom)),
    (
        "hand-goes-one",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Goes,
            places: None,
            changes: &[(1, U1_NAME, Guard::None, PLAIN)],
        })),
    ),
    (
        "hand-goes-empty",
        Good(Meaning::Hand(H { head: HAND, whole: false, outcome: HO::Goes, places: None, changes: &[] })),
    ),
    (
        "hand-ends-empty",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Ended(V::Undefined),
            places: None,
            changes: &[],
        })),
    ),
    (
        "hand-ends-two",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Ended(V::Int(7)),
            places: None,
            changes: &[
                (
                    1,
                    C {
                        ty: Type::Update,
                        rows: &[Step::Text("eu"), U1],
                        path: &[],
                        at: None,
                        value: Some(V::Object(&[("a", V::Int(1))])),
                    },
                    Guard::None,
                    PLAIN,
                ),
                (
                    2,
                    C { ty: Type::Remove, rows: &[U1], path: &[Step::Text("x")], at: None, value: None },
                    Guard::None,
                    PLAIN,
                ),
            ],
        })),
    ),
    (
        "hand-numbers-skip",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Goes,
            places: None,
            changes: &[
                (2, U1_NULL, Guard::None, PLAIN),
                (
                    5,
                    C { ty: Type::Update, rows: &[Step::Text("u2")], path: &[], at: None, value: Some(V::Bool(true)) },
                    Guard::None,
                    PLAIN,
                ),
            ],
        })),
    ),
    (
        "hand-guard-version",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Goes,
            places: None,
            changes: &[(1, U1_NAME, Guard::Version(version(1, 300)), PLAIN)],
        })),
    ),
    (
        "hand-guard-equals",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Goes,
            places: None,
            changes: &[(
                1,
                C { ty: Type::Update, rows: &[U1], path: &[Step::Text("a")], at: None, value: Some(V::Int(2)) },
                Guard::Equals(&[0x05, 0x02]),
                PLAIN,
            )],
        })),
    ),
    (
        "hand-insert-at",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Goes,
            places: None,
            changes: &[(
                1,
                C {
                    ty: Type::Insert,
                    rows: &[Step::Text("l")],
                    path: &[],
                    at: Some(Step::Number(2)),
                    value: Some(V::Int(7)),
                },
                Guard::Absent,
                PLAIN,
            )],
        })),
    ),
    (
        "hand-long-value",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Ended(V::Text(
                "abcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghij\
                 abcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghij",
            )),
            places: None,
            changes: &[],
        })),
    ),
    (
        "hand-refused",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Refused(52, V::Text("no")),
            places: None,
            changes: &[],
        })),
    ),
    (
        "hand-threw",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Refused(56, V::Text("boom")),
            places: None,
            changes: &[(4, U1_NULL, Guard::None, PLAIN)],
        })),
    ),
    (
        "hand-wide-numbers",
        Good(Meaning::Hand(H {
            head: hand::Head { resource: RESOURCE_1_TO_16, group: 300, link: 0x0102_0304, ask: 300 },
            whole: false,
            outcome: HO::Ended(V::Int(-1)),
            places: None,
            changes: &[(
                1 << 32,
                C { ty: Type::Remove, rows: &[Step::Number(300)], path: &[], at: None, value: None },
                Guard::None,
                PLAIN,
            )],
        })),
    ),
    (
        "hand-group-0",
        Good(Meaning::Hand(H {
            head: hand::Head { resource: RESOURCE_1_TO_16, group: 0, link: 7, ask: 3 },
            whole: false,
            outcome: HO::Goes,
            places: None,
            changes: &[(1, U1_NULL, Guard::None, PLAIN)],
        })),
    ),
    (
        "hand-none-ended",
        Good(Meaning::Hand(H {
            head: HAND_NONE,
            whole: false,
            outcome: HO::Ended(V::Text("ok")),
            places: None,
            changes: &[],
        })),
    ),
    (
        "hand-none-refused",
        Good(Meaning::Hand(H {
            head: HAND_NONE,
            whole: false,
            outcome: HO::Refused(56, V::Text("boom")),
            places: None,
            changes: &[],
        })),
    ),
    // A hand-in taken whole (spec/SURFACE.md 5.8 pick 7): field 3's bit 7,
    // then field 7's count of 0 checks before the changes; a check, which
    // A9 draws, and bit 7 on group "none" are refused.
    (
        "hand-whole-goes",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: true,
            outcome: HO::Goes,
            places: None,
            changes: &[(1, U1_NAME, Guard::None, PLAIN), (2, U1_NULL, Guard::Absent, PLAIN)],
        })),
    ),
    // A handler's ttl and op.
    (
        "hand-ttl-op",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Goes,
            places: None,
            changes: &[
                (1, u1_set(&[], V::Int(7)), Guard::None, with_ttl(1000)),
                (2, u1_set(N, V::Int(1)), Guard::None, with_op(Op::Add, 0)),
                (3, C { ty: Type::Remove, rows: &[U1], path: &[], at: None, value: None }, Guard::None, PLAIN),
            ],
        })),
    ),
    // A handler's touch, with a ttl and with none, and its room writes
    // (spec/METHODS.md picks 21 to 23); in a hand-in taken whole, neither.
    (
        "hand-touch-room",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Goes,
            places: None,
            changes: &[
                (1, u1_set(&[], V::Undefined), Guard::None, with_op(Op::Touch, 1000)),
                (2, u1_set(&[], V::Undefined), Guard::None, with_op(Op::Touch, TTL_KEPT)),
                (3, C { ty: Type::Update, rows: G1, path: &[], at: None, value: Some(ROWS) }, Guard::None, ROOM),
                (4, C { ty: Type::Remove, rows: G1, path: &[], at: None, value: None }, Guard::None, ROOM),
            ],
        })),
    ),
    // Where the run's own asks wrote (spec/METHODS.md pick 20): field 3's
    // bit 6 and field 8, before a whole hand-in's checks.
    (
        "hand-ends-placed",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: false,
            outcome: HO::Ended(V::Undefined),
            places: Some(&[(9, version(0, 77)), (4095, version(3, 300))]),
            changes: &[(1, U1_NULL, Guard::None, PLAIN)],
        })),
    ),
    (
        "hand-none-ends-placed",
        Good(Meaning::Hand(H {
            head: HAND_NONE,
            whole: false,
            outcome: HO::Ended(V::Undefined),
            places: Some(&[(9, version(0, 77))]),
            changes: &[],
        })),
    ),
    (
        "hand-whole-ends-placed",
        Good(Meaning::Hand(H {
            head: HAND,
            whole: true,
            outcome: HO::Ended(V::Undefined),
            places: Some(&[]),
            changes: &[(1, U1_NULL, Guard::None, PLAIN)],
        })),
    ),
    // The questions of a step (spec/STEPS.md 1).
    (
        "step-look",
        Good(Meaning::Question(Q {
            call: (7, 3),
            first: true,
            behind: false,
            end: None,
            writes: &[],
            reads: &[(false, &[U1])],
        })),
    ),
    (
        "step-look-behind",
        Good(Meaning::Question(Q {
            call: (7, 3),
            first: true,
            behind: true,
            end: None,
            writes: &[(u1_set(&[], V::Int(7)), Guard::None, PLAIN)],
            reads: &[(false, &[U1]), (true, G1)],
        })),
    ),
    (
        "step-ends",
        Good(Meaning::Question(Q {
            call: (7, 3),
            first: false,
            behind: false,
            end: Some((0, V::Int(7))),
            writes: &[
                (u1_set(N, V::Int(1)), Guard::None, with_op(Op::Add, 1000)),
                (C { ty: Type::Remove, rows: G1, path: &[], at: None, value: None }, Guard::None, ROOM),
            ],
            reads: &[],
        })),
    ),
    (
        "step-ends-empty",
        Good(Meaning::Question(Q {
            call: (7, 3),
            first: true,
            behind: false,
            end: Some((0, V::Undefined)),
            writes: &[],
            reads: &[],
        })),
    ),
    (
        "step-refused",
        Good(Meaning::Question(Q {
            call: (7, 3),
            first: false,
            behind: false,
            end: Some((52, V::Text("no"))),
            writes: &[],
            reads: &[],
        })),
    ),
    (
        "step-wide",
        Good(Meaning::Question(Q {
            call: (0x0102_0304, 300),
            first: false,
            behind: false,
            end: None,
            writes: &[],
            reads: &[],
        })),
    ),
    ("bad-step-flag-3", Bad(Form::Question, Refused::BadHand)),
    ("bad-step-code-27", Bad(Form::Question, Refused::BadHand)),
    ("bad-step-refused-write", Bad(Form::Question, Refused::BadHand)),
    ("bad-step-marked", Bad(Form::Question, Refused::BadMark)),
    ("bad-step-tied", Bad(Form::Question, Refused::BadKind)),
    ("bad-step-read-2", Bad(Form::Question, Refused::BadHand)),
    ("bad-step-read-no-step", Bad(Form::Question, Refused::BadHand)),
    ("bad-step-no-reads", Bad(Form::Question, Refused::PastEnd)),
    ("bad-step-count-past", Bad(Form::Question, Refused::PastEnd)),
    ("bad-hand-refused-placed", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-placed-17", Bad(Form::Hand, Refused::BadCursor)),
    ("bad-hand-whole-check", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-whole-none", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-bit-6", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-outcome-3", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-code-0", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-code-61", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-code-255", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-rule-change", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-number-0", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-number-same", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-number-falls", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-marked-write", Bad(Form::Hand, Refused::BadMark)),
    ("bad-hand-marked-first", Bad(Form::Hand, Refused::BadMark)),
    ("bad-hand-bare-mark", Bad(Form::Hand, Refused::BadKind)),
    ("bad-hand-none-goes", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-none-change", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-none-threw-change", Bad(Form::Hand, Refused::BadHand)),
    ("bad-hand-trailing", Bad(Form::Hand, Refused::Trailing)),
    ("bad-hand-count-past", Bad(Form::Hand, Refused::PastEnd)),
    ("bad-hand-count-long", Bad(Form::Hand, Refused::LongVarint)),
    ("bad-hand-ends-no-value", Bad(Form::Hand, Refused::BadTag)),
    ("bad-hand-goes-value", Bad(Form::Hand, Refused::PastEnd)),
    ("bad-hand-touch", Bad(Form::Hand, Refused::BadOp)),
    ("bad-hand-room", Bad(Form::Hand, Refused::BadRoom)),
    ("bad-hand-ttl-0", Bad(Form::Hand, Refused::BadTtl)),
    ("bad-hand-write-more-flags", Bad(Form::Hand, Refused::BadKind)),
    ("bad-hand-write-key-twice", Bad(Form::Hand, Refused::DuplicateKey)),
    ("bad-hand-result-key-twice", Bad(Form::Hand, Refused::DuplicateKey)),
    ("bad-hand-reason-not-utf8", Bad(Form::Hand, Refused::NotUtf8)),
    ("bad-hand-number-long", Bad(Form::Hand, Refused::LongVarint)),
];
