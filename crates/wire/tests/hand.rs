//! A hand-in (SHAPES 10.2): what one turn of an ask's app code hands down.
//! Each outcome round trips, each refusal is by name and leaves the reader
//! where it was, the numbers in the run start at 1 and rise, a marked write
//! and a bare mark are refused, group "none" hands down only an end, a
//! refusal's code is one SHAPES 11.7 names and only `threw` comes with
//! changes, a change goes into a record whole, the walk over a read hand-in
//! gives what the strict read gave, and seeded random hand-ins, bytes
//! mutated from them and random bytes are read strictly: refused by name,
//! or read in their one legal form.

mod draw;

use draw::Rng;
use wire::ask::{put_ask_mark, put_ask_marked_write, put_ask_room_write, put_ask_touch, put_ask_write, put_guard};
use wire::ask::{Guard, Write, MORE_OP, MORE_ROOM, MORE_TTL, TTL_KEPT};
use wire::change::{put_change, Step, Type};
use wire::hand::{self, put_hand_in_as, put_number, HandIn, HandWrite, Head, Outcome};
use wire::num::put_varint;
use wire::op::put_op;
use wire::record::{put_change_record, Body, Numbers, HAS_AT, HAS_MARK, HAS_MORE};
use wire::{Keys, Reader, Refused, Version};

/// A group that is not "none": a zero resource id, as in the simulator,
/// and group 1.
const HEAD: Head = Head { resource: [0; 16], group: 1, link: 7, ask: 3 };
/// Where the outcome sits in a hand-in made with [`HEAD`]: after the
/// group's 18 bytes, the link's 4 and the ask number's 1.
const AT_OUTCOME: usize = 23;
const U1: [Step<'static>; 1] = [Step::Text("u1")];
const NULL: [u8; 1] = [0x01];

/// The refusal codes SHAPES 11.7 names, typed from its table number by
/// number, block by block: 77 of them. This list is the test's own; it
/// takes nothing from `wire::code`, so the two are held against each
/// other below.
#[rustfmt::skip]
const NAMED: [u8; 77] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60,
    70, 71, 72, 73, 74, 75,
    90, 91, 92, 93,
    100, 101, 102, 103, 104, 105, 106, 107, 108, 109,
    120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132,
    140, 141, 142, 143, 144, 145, 146,
];
/// `threw` in SHAPES 11.7's table: the one code that comes with changes.
const THREW: u8 = 56;
/// `rule` in SHAPES 11.7's table: a named code that is not `threw`.
const RULE: u8 = 52;

/// One write's bytes, laid out field by field: the kind byte, the change
/// and the guard.
fn lay_write(out: &mut Vec<u8>, w: &Write<'_>) {
    let c = w.change;
    let rows: Vec<Step<'_>> = c.rows().collect();
    let path: Vec<Step<'_>> = c.path().collect();
    let mark_bit = if w.marked { HAS_MARK } else { 0 };
    // A change may carry a ttl (more-flags bit 0) and an op (bit 5), each
    // after the guard, the ttl first; or be a room write (bit 6).
    let ttl = if w.ttl == TTL_KEPT { 0 } else { w.ttl };
    let more = if ttl != 0 { MORE_TTL } else { 0 }
        | if w.op.is_some() { MORE_OP } else { 0 }
        | if w.room { MORE_ROOM } else { 0 };
    let more_bit = if more != 0 { HAS_MORE } else { 0 };
    out.push(c.ty().code() | if c.at().is_some() { HAS_AT } else { 0 } | mark_bit | more_bit);
    if more != 0 {
        out.push(more);
    }
    put_change(out, &rows, &path, c.at(), c.value());
    put_guard(out, w.guard);
    if ttl != 0 {
        put_varint(out, ttl);
    }
    if let Some(op) = w.op {
        put_op(out, op);
    }
}

/// The bytes a read hand-in gives back, laid out again from its parts.
fn again(h: &HandIn<'_>) -> Vec<u8> {
    let mut out = Vec::new();
    put_hand_in_as(&mut out, &h.head(), h.outcome(), h.places().map(|p| p.bytes()), h.whole(), h.count());
    for HandWrite { number, write } in h.writes() {
        put_number(&mut out, number);
        lay_write(&mut out, &write);
    }
    out
}

/// A hand-in's changes, each as its number in the run and a write already
/// in bytes.
type Changes = Vec<(u64, Vec<u8>)>;

/// A hand-in's bytes: its head, its outcome, and each change as its number
/// in the run and a write already in bytes.
fn lay(head: &Head, outcome: Outcome<'_>, changes: &[(u64, Vec<u8>)]) -> Vec<u8> {
    lay_as(false, head, outcome, changes)
}

/// A hand-in's bytes as [`lay`] gives them, taken whole when `whole` (field
/// 3's bit 7, with field 7's count of 0 checks; spec/SURFACE.md 5.8 pick 7).
fn lay_as(whole: bool, head: &Head, outcome: Outcome<'_>, changes: &[(u64, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let count = u64::try_from(changes.len()).unwrap();
    put_hand_in_as(&mut out, head, outcome, None, whole, count);
    for (number, write) in changes {
        put_number(&mut out, *number);
        out.extend_from_slice(write);
    }
    out
}

/// One write of an ask, in bytes, through wire's writer.
fn write_bytes(ty: Type, rows: &[Step<'_>], path: &[Step<'_>], value: Option<&[u8]>, guard: Guard<'_>) -> Vec<u8> {
    let mut out = Vec::new();
    put_ask_write(&mut out, ty, rows, path, None, value, guard);
    out
}

/// A write that sets row `u1` to null, with no guard: 9 bytes.
fn u1_null() -> Vec<u8> {
    write_bytes(Type::Update, &U1, &[], Some(&NULL), Guard::None)
}

/// A touch of row `u1`, `absent` its guard; a `ttl` of 0 is none.
fn touch_bytes(ttl: u64) -> Vec<u8> {
    let mut out = Vec::new();
    put_ask_touch(&mut out, &U1, Guard::Absent, ttl);
    out
}

/// A room's rows, `u1` its one: 1.
const ROOM_ROWS: [u8; 7] = [0x08, 0x01, 0x02, 0x75, 0x31, 0x05, 0x02];

/// A room write on room `u1`.
fn room_bytes(ty: Type, rows: Option<&[u8]>) -> Vec<u8> {
    let mut out = Vec::new();
    put_ask_room_write(&mut out, ty, &U1, &[], None, rows, Guard::None);
    out
}

fn v(epoch: u32, seq: u64) -> Version {
    Version::new(epoch, seq).unwrap()
}

/// Reads `bytes` as one hand-in, both ways, which must agree.
fn refusal_of(bytes: &[u8]) -> Refused {
    let mut r = Reader::new(bytes);
    let why = r.hand_in(&mut Keys::new()).expect_err("the bytes read");
    assert_eq!(r.rest(), bytes, "{bytes:02x?}: a refused read moved the reader");
    assert_eq!(hand::read(bytes, &mut Keys::new()), Err(why), "{bytes:02x?}");
    why
}

#[test]
fn each_outcome_round_trips_with_and_without_changes() {
    let object = [0x08, 0x01, 0x01, 0x61, 0x05, 0x02];
    let reason = [0x07, 0x04, 0x62, 0x6f, 0x6f, 0x6d];
    let outcomes = [
        Outcome::Goes,
        Outcome::Ended(&[0x02]),
        Outcome::Ended(&object),
        Outcome::Refused { code: THREW, reason: &reason },
        Outcome::Refused { code: RULE, reason: &NULL },
        Outcome::Refused { code: 146, reason: &object },
    ];
    let ab = [0x07, 0x02, 0x61, 0x62];
    let guarded = write_bytes(Type::Update, &U1, &[Step::Text("name")], Some(&ab), Guard::Version(v(1, 300)));
    let remove = write_bytes(Type::Remove, &[Step::Text("eu"), Step::Number(5)], &[Step::Text("x")], None, Guard::None);
    let lists: [&[(u64, Vec<u8>)]; 3] =
        [&[], &[(1, u1_null())], &[(1, guarded.clone()), (300, remove.clone()), (u64::MAX, u1_null())]];
    let head = Head { resource: *b"0123456789abcdef", group: 0xfffe, link: u32::MAX, ask: 1 << 40 };
    for (code, outcome) in [0u8, 1, 1, 2, 2, 2].into_iter().zip(outcomes) {
        for changes in lists {
            // Of the refusals, only `threw` comes with changes.
            if matches!(outcome, Outcome::Refused { code, .. } if code != THREW) && !changes.is_empty() {
                assert_eq!(refusal_of(&lay(&head, outcome, changes)), Refused::BadHand);
                continue;
            }
            let bytes = lay(&head, outcome, changes);
            // The outcome sits after the 18 bytes of the group, the link's
            // 4 and the ask number's varint, here 6 bytes.
            assert_eq!(bytes[28], code);
            let h = hand::read(&bytes, &mut Keys::new()).unwrap();
            assert_eq!((h.head(), h.outcome(), h.bytes()), (head, outcome, &bytes[..]));
            assert_eq!(h.count(), u64::try_from(changes.len()).unwrap());
            let walked: Vec<HandWrite<'_>> = h.writes().collect();
            assert_eq!(walked.len(), changes.len());
            for (w, (number, write)) in walked.iter().zip(changes) {
                assert_eq!(w.number, *number);
                // Each change is one write as an ask holds it.
                let mut r = Reader::new(write);
                assert_eq!(r.ask_write(&mut Keys::new()), Ok(w.write));
                assert!(r.is_done());
            }
            assert_eq!(again(&h), bytes);
            // The same bytes read from the front of a reader, which is left
            // at their end.
            let mut r = Reader::new(&bytes);
            assert_eq!(r.hand_in(&mut Keys::new()), Ok(h));
            assert!(r.is_done());
        }
    }
}

#[test]
fn a_hand_in_that_says_nothing_still_reads() {
    // Outcome 0 with no change, in a group: no writer hands one down, and
    // its bytes still read, as an empty batch's do.
    let bytes = lay(&HEAD, Outcome::Goes, &[]);
    assert_eq!(bytes.len(), 18 + 4 + 1 + 1 + 1);
    let h = hand::read(&bytes, &mut Keys::new()).unwrap();
    assert_eq!((h.outcome(), h.count(), h.writes().next()), (Outcome::Goes, 0, None));
}

#[test]
fn the_parts_are_slices_of_the_bytes_read() {
    let result = [0x07, 0x02, 0x6f, 0x6b];
    let bytes = lay(&HEAD, Outcome::Ended(&result), &[(9, u1_null())]);
    let h = hand::read(&bytes, &mut Keys::new()).unwrap();
    let within = |part: &[u8]| bytes.as_ptr_range().contains(&part.as_ptr());
    let Outcome::Ended(read) = h.outcome() else { panic!("the outcome is not `ended`") };
    assert!(within(read) && read == result);
    let w = h.writes().next().unwrap();
    assert!(within(w.write.change.bytes()) && within(h.writes().bytes()) && within(h.bytes()));
    // The walk is a copy: walking it leaves the hand-in's own as it was.
    let mut walk = h.writes();
    assert_eq!((walk.left(), walk.next().map(|c| c.number), walk.left()), (1, Some(9), 0));
    assert_eq!((walk.next(), walk.bytes().len()), (None, 0));
    assert_eq!(h.writes().left(), 1);
}

#[test]
fn a_change_goes_into_a_record_whole() {
    let value = [0x05, 0x02];
    let rows = [Step::Text("eu"), Step::Text("u1")];
    let write = write_bytes(Type::Update, &rows, &[Step::Number(0)], Some(&value), Guard::Version(v(1, 300)));
    let bytes = lay(&HEAD, Outcome::Goes, &[(4, write.clone())]);
    let h = hand::read(&bytes, &mut Keys::new()).unwrap();
    let w = h.writes().next().unwrap();
    assert_eq!((w.number, w.write.guard, w.write.marked), (4, Guard::Version(v(1, 300)), false));
    // The change's bytes are the write's, after its kind byte, up to the
    // guard, and a record takes them whole (CP2).
    let guard_len = 4;
    assert_eq!(w.write.change.bytes(), &write[1..write.len() - guard_len]);
    let mut record = Vec::new();
    put_change_record(&mut record, 7, &Numbers { stream: 0, number: 7, floor: 0 }, &w.write.change);
    assert!(record.ends_with(w.write.change.bytes()));
    let rec = Reader::new(&record).record(&mut Keys::new()).unwrap();
    assert!(matches!(rec.body, Body::Change { change, .. } if change == w.write.change));
    // A change of a hand-in has bits 6 and 7 clear, so its kind byte is the
    // record's own.
    assert_eq!(record[1], write[0]);
}

#[test]
fn the_numbers_start_at_1_and_rise_and_may_skip() {
    let list = |numbers: &[u64]| -> Vec<(u64, Vec<u8>)> { numbers.iter().map(|n| (*n, u1_null())).collect() };
    // Rising numbers read, next to each other or not, from 1 or from above.
    for numbers in [&[1][..], &[1, 2, 3], &[2, 5], &[7], &[127, 128, 16_384], &[1, u64::MAX], &[u64::MAX]] {
        let bytes = lay(&HEAD, Outcome::Goes, &list(numbers));
        let h = hand::read(&bytes, &mut Keys::new()).unwrap();
        assert_eq!(h.writes().map(|w| w.number).collect::<Vec<_>>(), numbers);
        assert_eq!(again(&h), bytes);
    }
    // A number of 0, first or later; a number equal to the one before it;
    // a number below it. With each outcome that may bring changes.
    for numbers in [&[0][..], &[0, 1], &[1, 0], &[1, 1], &[2, 1], &[5, 6, 6], &[5, 6, 3], &[u64::MAX, u64::MAX]] {
        for outcome in [Outcome::Goes, Outcome::Ended(&NULL), Outcome::Refused { code: 56, reason: &NULL }] {
            let bytes = lay(&HEAD, outcome, &list(numbers));
            assert_eq!(refusal_of(&bytes), Refused::BadHand, "{numbers:?}");
        }
    }
}

#[test]
fn a_count_and_numbers_of_two_bytes_read() {
    // 300 changes, numbered 1 to 300: the count and the numbers past 127
    // are varints of two bytes.
    let changes: Vec<(u64, Vec<u8>)> = (1..=300).map(|n| (n, u1_null())).collect();
    let bytes = lay(&HEAD, Outcome::Goes, &changes);
    assert_eq!(bytes[AT_OUTCOME + 1..AT_OUTCOME + 3], [0xac, 0x02]);
    // Each change is its number, of 1 byte up to 127 and 2 past it, and a
    // write of 9 bytes.
    assert_eq!(bytes.len(), AT_OUTCOME + 3 + 127 * 10 + 173 * 11);
    let h = hand::read(&bytes, &mut Keys::new()).unwrap();
    assert_eq!(h.count(), 300);
    assert!(h.writes().map(|w| w.number).eq(1..=300));
    assert_eq!(again(&h), bytes);
    // One change short of the count, and one past it.
    assert_eq!(refusal_of(&bytes[..bytes.len() - 11]), Refused::PastEnd);
    let mut more = bytes.clone();
    put_number(&mut more, 301);
    more.extend_from_slice(&u1_null());
    assert_eq!(hand::read(&more, &mut Keys::new()), Err(Refused::Trailing));
}

#[test]
fn a_marked_write_and_a_bare_mark_are_no_change_of_a_hand_in() {
    // A deriver's write, bit 6 set: an ask's write reads it, a hand-in
    // refuses it, alone and after a good change.
    let mut marked = Vec::new();
    put_ask_marked_write(&mut marked, Type::Update, &U1, &[], None, Some(&NULL), Guard::None);
    assert_eq!(marked[0], 0x40);
    assert!(Reader::new(&marked).ask_write(&mut Keys::new()).unwrap().marked);
    assert_eq!(refusal_of(&lay(&HEAD, Outcome::Goes, &[(1, marked.clone())])), Refused::BadMark);
    assert_eq!(
        refusal_of(&lay(&HEAD, Outcome::Ended(&NULL), &[(1, u1_null()), (2, marked.clone())])),
        Refused::BadMark
    );
    // Bit 6 with `at`, on an insert and on a remove.
    for kind in [0x41u8, 0x42, 0x61] {
        let mut write = Vec::new();
        let at = (kind & HAS_AT != 0).then_some(Step::Number(0));
        let ty = [Type::Update, Type::Insert, Type::Remove][usize::from(kind & 3)];
        put_ask_write(&mut write, ty, &U1, &[], at, (ty != Type::Remove).then_some(&NULL[..]), Guard::None);
        assert_eq!(
            hand::read(&lay(&HEAD, Outcome::Goes, &[(1, write.clone())]), &mut Keys::new()).map(|h| h.count()),
            Ok(1)
        );
        write[0] = kind;
        assert_eq!(refusal_of(&lay(&HEAD, Outcome::Goes, &[(1, write)])), Refused::BadMark, "{kind:#04x}");
    }
    // A bare mark: record kind 2 with bit 6, then its output slot. An ask's
    // item reads it; a hand-in's change is a write, so it is refused.
    let mut bare = Vec::new();
    put_ask_mark(&mut bare, 7);
    assert_eq!(bare, [0x48, 0x07, 0x00]);
    assert!(Reader::new(&bare).ask_item(&mut Keys::new()).is_ok());
    assert_eq!(refusal_of(&lay(&HEAD, Outcome::Goes, &[(1, bare.clone())])), Refused::BadKind);
    assert_eq!(refusal_of(&lay(&HEAD, Outcome::Ended(&NULL), &[(1, u1_null()), (2, bare)])), Refused::BadKind);
}

/// A touch, with a ttl and with none, and a room write (spec/METHODS.md
/// picks 21 to 23) are changes in their ask's form, and say that the
/// hand-in may log more than its bytes, as a merge does. In a hand-in taken
/// whole each is refused by its name.
#[test]
fn a_touch_and_a_room_write_are_changes_of_a_hand_in_not_taken_whole() {
    let plain = hand::read(&lay(&HEAD, Outcome::Goes, &[(1, u1_null())]), &mut Keys::new()).map(|h| h.grows());
    assert_eq!(plain, Ok(false));
    for (write, why) in [
        (touch_bytes(0), Refused::BadOp),
        (touch_bytes(30_000), Refused::BadOp),
        (room_bytes(Type::Update, Some(&ROOM_ROWS)), Refused::BadRoom),
        (room_bytes(Type::Remove, None), Refused::BadRoom),
    ] {
        for changes in [vec![(1, write.clone())], vec![(1, u1_null()), (4, write.clone()), (5, u1_null())]] {
            let bytes = lay(&HEAD, Outcome::Goes, &changes);
            let mut keys = Keys::new();
            let h = hand::read(&bytes, &mut keys).unwrap();
            assert!(h.grows(), "{why:?}");
            assert_eq!(again(&h), bytes, "{why:?}: one legal form");
            assert_eq!(refusal_of(&lay_as(true, &HEAD, Outcome::Goes, &changes)), why, "taken whole");
        }
    }
}

#[test]
fn group_none_hands_down_only_an_end() {
    let none = Head::of_no_group(7, 3);
    assert_eq!(none, Head { resource: [0; 16], group: 0, link: 7, ask: 3 });
    assert!(none.no_group());
    // Its one legal form: outcome 1 or 2, and no change.
    let reason = [0x07, 0x02, 0x6e, 0x6f];
    for outcome in [
        Outcome::Ended(&[0x02]),
        Outcome::Ended(&reason),
        Outcome::Refused { code: THREW, reason: &reason },
        Outcome::Refused { code: 22, reason: &reason },
    ] {
        let bytes = lay(&none, outcome, &[]);
        assert_eq!(bytes[..18], [0; 18]);
        let h = hand::read(&bytes, &mut Keys::new()).unwrap();
        assert!(h.head().no_group());
        assert_eq!((h.head(), h.outcome(), h.count()), (none, outcome, 0));
        assert_eq!(again(&h), bytes);
    }
    // Outcome 0, which could only say nothing, with a change and with none.
    assert_eq!(refusal_of(&lay(&none, Outcome::Goes, &[])), Refused::BadHand);
    assert_eq!(refusal_of(&lay(&none, Outcome::Goes, &[(1, u1_null())])), Refused::BadHand);
    // A change, which no log could take: after an end, and after `threw`.
    for outcome in [Outcome::Ended(&NULL), Outcome::Refused { code: 56, reason: &NULL }] {
        assert_eq!(refusal_of(&lay(&none, outcome, &[(1, u1_null())])), Refused::BadHand);
        assert_eq!(refusal_of(&lay(&none, outcome, &[(1, u1_null()), (2, u1_null())])), Refused::BadHand);
    }
    // A count past 0 is refused at the count, whatever follows it.
    let mut bytes = lay(&none, Outcome::Ended(&NULL), &[]);
    *bytes.last_mut().unwrap() = 0x05;
    assert_eq!(refusal_of(&bytes), Refused::BadHand);
    // Only all 18 bytes zero is "none". One byte set anywhere names a
    // group, which takes changes and outcome 0 as any group does.
    for at in 0..18 {
        let mut bytes = lay(&none, Outcome::Goes, &[(1, u1_null())]);
        bytes[at] = 0x01;
        let h = hand::read(&bytes, &mut Keys::new()).unwrap();
        assert!(!h.head().no_group(), "byte {at}");
        assert_eq!((h.outcome(), h.count()), (Outcome::Goes, 1));
    }
    assert!(!HEAD.no_group());
    assert!(!Head { resource: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], ..none }.no_group());
    assert!(!Head { group: 0x0100, ..none }.no_group());
}

#[test]
fn a_refusal_code_is_one_shapes_11_7_names_and_only_threw_brings_changes() {
    // The test's own table and wire's agree on every byte: 0 is done, and
    // no refusal.
    assert!(NAMED.contains(&THREW) && NAMED.contains(&RULE) && !NAMED.contains(&0));
    assert_eq!((THREW, wire::code::DONE), (wire::code::THREW, 0));
    for code in 0..=u8::MAX {
        assert_eq!(wire::code::is_named(code), code == 0 || NAMED.contains(&code), "code {code}");
    }
    let object = [0x08, 0x01, 0x01, 0x61, 0x05, 0x02];
    for code in 0..=u8::MAX {
        // With no change: a code 11.7 names reads, with any reason; 0 and a
        // code it does not name are refused. The count is still there.
        for reason in [&NULL[..], &object] {
            let bytes = lay(&HEAD, Outcome::Refused { code, reason }, &[]);
            assert_eq!(bytes[bytes.len() - 1], 0x00);
            if NAMED.contains(&code) {
                let h = hand::read(&bytes, &mut Keys::new()).unwrap();
                assert_eq!((h.outcome(), h.count()), (Outcome::Refused { code, reason }, 0));
                assert_eq!(again(&h), bytes);
            } else {
                assert_eq!(refusal_of(&bytes), Refused::BadHand, "code {code}");
            }
        }
        // With a change, or two: only `threw` reads.
        for changes in [&[(1, u1_null())][..], &[(3, u1_null()), (9, u1_null())]] {
            let bytes = lay(&HEAD, Outcome::Refused { code, reason: &NULL }, changes);
            if code == THREW {
                let h = hand::read(&bytes, &mut Keys::new()).unwrap();
                assert_eq!(h.outcome(), Outcome::Refused { code, reason: &NULL });
                assert_eq!(h.writes().count(), changes.len());
                assert_eq!(again(&h), bytes);
            } else {
                assert_eq!(refusal_of(&bytes), Refused::BadHand, "code {code} with changes");
            }
        }
    }
    // A code that is not named is refused at the code, before its reason is
    // read: a reason that does not read, or bytes that end there, change
    // nothing. A named code's reason is read, and its fault named.
    for code in [0u8, 27, 49, 61, 69, 76, 89, 94, 99, 110, 119, 133, 139, 147, 200, 255] {
        for rest in [&[][..], &[0x00], &[0x07, 0x01, 0xff, 0x00], &[0x01]] {
            let mut bytes = lay(&HEAD, Outcome::Goes, &[])[..AT_OUTCOME].to_vec();
            bytes.extend_from_slice(&[0x02, code]);
            bytes.extend_from_slice(rest);
            assert_eq!(refusal_of(&bytes), Refused::BadHand, "code {code}, then {rest:02x?}");
        }
    }
    for (rest, why) in [
        (&[][..], Refused::PastEnd),
        (&[0x00], Refused::BadTag),
        (&[0x07, 0x01, 0xff, 0x00], Refused::NotUtf8),
        (&[0x01], Refused::PastEnd),
    ] {
        let mut bytes = lay(&HEAD, Outcome::Goes, &[])[..AT_OUTCOME].to_vec();
        bytes.extend_from_slice(&[0x02, RULE]);
        bytes.extend_from_slice(rest);
        assert_eq!(refusal_of(&bytes), why, "`rule`, then {rest:02x?}");
    }
    // A change after a code that is not `threw` is refused at the count,
    // whatever follows it: a count past the bytes, a change that does not
    // read. After `threw` the same bytes are read on, and their fault named.
    for (after_count, threw) in [
        (&[0x01][..], Refused::PastEnd),
        (&[0x05, 0x01], Refused::PastEnd),
        (&[0x01, 0x00, 0x00], Refused::BadHand),
        // A kind byte with more flags whose more-flags byte is 0.
        (&[0x01, 0x01, 0x80, 0x00], Refused::BadKind),
        (&[0x80, 0x00], Refused::LongVarint),
    ] {
        for (code, why) in [(RULE, Refused::BadHand), (THREW, threw)] {
            let mut bytes = lay(&HEAD, Outcome::Refused { code, reason: &NULL }, &[]);
            bytes.pop();
            bytes.extend_from_slice(after_count);
            // A count that does not read is refused as a count, before the
            // rule on changes.
            let why = if after_count == [0x80, 0x00] { Refused::LongVarint } else { why };
            assert_eq!(refusal_of(&bytes), why, "code {code}, then {after_count:02x?}");
        }
    }
}

/// Every hand-in a method sends (server/DESIGN.md 2.9, steps 4 to 8) reads:
/// a yield with its writes, an end with its value, a throw with the writes
/// since the last yield, and a root call's end, with group "none". A loss
/// (step 7) sends nothing down.
#[test]
fn every_hand_in_a_method_sends_reads() {
    let ok = [0x07, 0x02, 0x6f, 0x6b];
    let boom = [0x07, 0x04, 0x62, 0x6f, 0x6f, 0x6d];
    let guarded = write_bytes(Type::Update, &U1, &[Step::Text("name")], Some(&ok), Guard::Version(v(1, 300)));
    let none = Head::of_no_group(7, 3);
    let sent: [(&Head, Outcome<'_>, Changes); 9] = [
        // Step 4, a yield: outcome 0 with the turn's writes, numbered.
        (&HEAD, Outcome::Goes, vec![(1, u1_null())]),
        (&HEAD, Outcome::Goes, vec![(2, guarded.clone()), (3, u1_null())]),
        // Step 5, the end: outcome 1 with the value, alone or with the
        // writes since the last yield; `undefined` when it returned nothing.
        (&HEAD, Outcome::Ended(&ok), vec![]),
        (&HEAD, Outcome::Ended(&[0x02]), vec![(4, guarded.clone())]),
        // Step 6, a throw: outcome 2, `threw`, and the writes since the
        // last yield, or none.
        (&HEAD, Outcome::Refused { code: THREW, reason: &boom }, vec![(5, u1_null()), (6, guarded)]),
        (&HEAD, Outcome::Refused { code: THREW, reason: &boom }, vec![]),
        // Step 8, a root call: its end with group "none", a value or a
        // throw, and no change.
        (&none, Outcome::Ended(&ok), vec![]),
        (&none, Outcome::Ended(&[0x02]), vec![]),
        (&none, Outcome::Refused { code: THREW, reason: &boom }, vec![]),
    ];
    for (head, outcome, changes) in sent {
        let bytes = lay(head, outcome, &changes);
        let h = hand::read(&bytes, &mut Keys::new()).unwrap();
        assert_eq!((h.head(), h.outcome()), (*head, outcome));
        assert!(h.writes().map(|w| w.number).eq(changes.iter().map(|(number, _)| *number)));
        assert_eq!(again(&h), bytes);
    }
}

#[test]
fn each_refusal_is_named_and_leaves_the_reader_where_it_was() {
    let ok = lay(&HEAD, Outcome::Goes, &[(1, u1_null())]);
    assert_eq!(ok[AT_OUTCOME..AT_OUTCOME + 3], [0x00, 0x01, 0x01]);
    let ended = lay(&HEAD, Outcome::Ended(&NULL), &[]);
    let mut cases: Vec<(Vec<u8>, Refused)> = Vec::new();
    // An outcome no hand-in has.
    for outcome in [3u8, 4, 0x7f, 0x80, 0xff] {
        let mut bad = ok.clone();
        bad[AT_OUTCOME] = outcome;
        cases.push((bad, Refused::BadHand));
    }
    // A refusal code of 0, with a reason and with the bytes ending there.
    cases.push((lay(&HEAD, Outcome::Refused { code: 0, reason: &NULL }, &[(1, u1_null())]), Refused::BadHand));
    let mut bad = ok[..AT_OUTCOME].to_vec();
    bad.extend_from_slice(&[0x02, 0x00]);
    cases.push((bad, Refused::BadHand));
    // A refusal code SHAPES 11.7 does not name: past the last name of a
    // block, and past every block; with a reason, and with the bytes ending
    // there.
    for code in [27u8, 61, 147, 255] {
        cases.push((lay(&HEAD, Outcome::Refused { code, reason: &NULL }, &[]), Refused::BadHand));
        let mut bad = ok[..AT_OUTCOME].to_vec();
        bad.extend_from_slice(&[0x02, code]);
        cases.push((bad, Refused::BadHand));
    }
    // A change after a named code that is not `threw`: one, and two.
    for code in [RULE, 19, 1, 146] {
        cases.push((lay(&HEAD, Outcome::Refused { code, reason: &NULL }, &[(1, u1_null())]), Refused::BadHand));
        let two = [(1, u1_null()), (2, u1_null())];
        cases.push((lay(&HEAD, Outcome::Refused { code, reason: &NULL }, &two), Refused::BadHand));
    }
    // A value that does not read: the return value, then the reason.
    for (value, why) in [
        (&[0x00][..], Refused::BadTag),
        (&[0x0b][..], Refused::MustUnderstand),
        (&[0x06, 0, 0, 0, 0, 0, 0, 0, 0][..], Refused::IntAsFloat),
        (&[0x07, 0x01, 0xff][..], Refused::NotUtf8),
        (&[0x08, 0x02, 0x01, 0x61, 0x01, 0x01, 0x61, 0x01][..], Refused::DuplicateKey),
        (&[0x05, 0x80, 0x00][..], Refused::LongVarint),
        (&[0x07, 0x05, 0x61][..], Refused::PastEnd),
    ] {
        for refused in [false, true] {
            let mut bad = ok[..AT_OUTCOME].to_vec();
            bad.extend_from_slice(if refused { &[0x02, 0x38] } else { &[0x01] });
            bad.extend_from_slice(value);
            bad.push(0x00);
            cases.push((bad, why));
        }
    }
    // A return value left out: the count reads as a value's tag.
    let mut bad = ok[..AT_OUTCOME].to_vec();
    bad.extend_from_slice(&[0x01, 0x00]);
    cases.push((bad, Refused::BadTag));
    // A number not in its shortest form, or past a `u64`: the ask number,
    // the count, the number in the run.
    let long = [0x81, 0x00];
    let big = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02];
    for (at, len) in [(AT_OUTCOME - 1, 1), (AT_OUTCOME + 1, 1), (AT_OUTCOME + 2, 1)] {
        for (number, why) in [(&long[..], Refused::LongVarint), (&big[..], Refused::BigVarint)] {
            let mut bad = ok.clone();
            bad.splice(at..at + len, number.iter().copied());
            cases.push((bad, why));
        }
    }
    // A number in the run of 0, and one not above the one before it.
    let mut bad = ok.clone();
    bad[AT_OUTCOME + 2] = 0x00;
    cases.push((bad, Refused::BadHand));
    cases.push((lay(&HEAD, Outcome::Goes, &[(3, u1_null()), (3, u1_null())]), Refused::BadHand));
    cases.push((lay(&HEAD, Outcome::Goes, &[(3, u1_null()), (2, u1_null())]), Refused::BadHand));
    // A count past the changes that follow, by one and by all a `u64` holds:
    // refused at once, with no long loop.
    let mut bad = ok.clone();
    bad[AT_OUTCOME + 1] = 0x02;
    cases.push((bad, Refused::PastEnd));
    let mut bad = ended.clone();
    bad.pop();
    bad.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]);
    cases.push((bad, Refused::PastEnd));
    // A write that does not read as an ask's write: an outcome's kind, a
    // kind past the ones drawn, more flags, a bare mark's kind, and change
    // type 3, which wins over any other fault in the byte.
    let at_kind = AT_OUTCOME + 3;
    for (kind, why) in [
        (0x04, Refused::BadKind),
        (0x1c, Refused::BadKind),
        (0x48, Refused::BadKind),
        (0x03, Refused::MustUnderstand),
        (0x23, Refused::MustUnderstand),
        (0x43, Refused::MustUnderstand),
        (0x4b, Refused::MustUnderstand),
    ] {
        let mut bad = ok.clone();
        bad[at_kind] = kind;
        cases.push((bad, why));
    }
    // More flags no field is drawn for. Bit 0 is a ttl, so the more-flags
    // byte is put in by hand.
    for (kind, more) in [(0x80u8, 0x02u8), (0x80, 0x04), (0x80, 0x41), (0xc0, 0x02)] {
        let mut bad = ok.clone();
        bad[at_kind] |= kind;
        bad.insert(at_kind + 1, more);
        cases.push((bad, Refused::BadKind));
    }
    // A marked write: bit 6 on a write that reads.
    let mut bad = ok.clone();
    bad[at_kind] = 0x40;
    cases.push((bad, Refused::BadMark));
    for guard in [7u8, 0x80, 0xff] {
        let mut bad = ok.clone();
        *bad.last_mut().unwrap() = guard;
        cases.push((bad, Refused::BadGuard));
    }
    let no_row = vec![0x00, 0x00, 0x00, 0x01, 0x00];
    cases.push((lay(&HEAD, Outcome::Goes, &[(1, no_row)]), Refused::EmptyKey));
    let step_too_big = vec![0x00, 0x01, 0x02, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x10, 0x00, 0x01, 0x00];
    cases.push((lay(&HEAD, Outcome::Goes, &[(1, u1_null()), (2, step_too_big)]), Refused::StepTooBig));
    // A value that does not read inside a change: the write's value, then
    // an `equals` guard's operand, in the first change and in the second.
    // The walk over a read hand-in makes neither check, so the read must.
    for (value, why) in [
        (&[0x07, 0x01, 0xff][..], Refused::NotUtf8),
        (&[0x08, 0x02, 0x01, 0x61, 0x01, 0x01, 0x61, 0x01][..], Refused::DuplicateKey),
        (&[0x08, 0x01, 0x01, 0xff, 0x01][..], Refused::NotUtf8),
    ] {
        let as_value = write_bytes(Type::Update, &U1, &[], Some(value), Guard::None);
        let as_operand = write_bytes(Type::Update, &U1, &[], Some(&NULL), Guard::Equals(value));
        for bad in [as_value, as_operand] {
            cases.push((lay(&HEAD, Outcome::Goes, &[(1, bad.clone())]), why));
            cases.push((lay(&HEAD, Outcome::Ended(&NULL), &[(1, u1_null()), (2, bad)]), why));
        }
    }
    // Group "none" with outcome 0, and with a change.
    let none = Head::of_no_group(7, 3);
    cases.push((lay(&none, Outcome::Goes, &[]), Refused::BadHand));
    cases.push((lay(&none, Outcome::Ended(&NULL), &[(1, u1_null())]), Refused::BadHand));
    // Bytes that end too soon: every cut of two good hand-ins, and none.
    for good in [&ok, &ended] {
        for cut in 0..good.len() {
            cases.push((good[..cut].to_vec(), Refused::PastEnd));
        }
    }
    for (bytes, why) in cases {
        assert_eq!(refusal_of(&bytes), why, "{bytes:02x?}");
    }
}

#[test]
fn bytes_after_the_last_change_are_refused_where_the_bytes_hold_one_hand_in() {
    let first = lay(&HEAD, Outcome::Ended(&NULL), &[(1, u1_null())]);
    for more in [&[0x00][..], &[0x01], &[0xff, 0xff]] {
        let mut bytes = first.clone();
        bytes.extend_from_slice(more);
        assert_eq!(hand::read(&bytes, &mut Keys::new()), Err(Refused::Trailing));
        // A reader takes the hand-in from the front and leaves the rest.
        let mut r = Reader::new(&bytes);
        let h = r.hand_in(&mut Keys::new()).unwrap();
        assert_eq!((h.bytes(), r.rest()), (&first[..], more));
    }
    // Two hand-ins one after the other are read one at a time. The numbers
    // of the second are not held against the first's: that is the kernel's
    // check, with the run's last number.
    let second = lay(&Head { ask: 4, ..HEAD }, Outcome::Goes, &[(1, u1_null())]);
    let both = [first.clone(), second.clone()].concat();
    assert_eq!(hand::read(&both, &mut Keys::new()), Err(Refused::Trailing));
    let mut r = Reader::new(&both);
    let (a, b) = (r.hand_in(&mut Keys::new()).unwrap(), r.hand_in(&mut Keys::new()).unwrap());
    assert_eq!((a.bytes(), b.bytes(), b.head().ask), (&first[..], &second[..], 4));
    assert!(r.is_done());
}

#[test]
fn a_field_where_the_outcome_leaves_none_is_never_read_as_that_hand_in() {
    // Fields 4 and 5 have no flag: the outcome alone says whether they are
    // there. So a value after outcome 0, or a second value after outcome 1,
    // is read as the fields that follow it. Such bytes are refused by name,
    // or they are the one legal form of another hand-in: never the hand-in
    // without the stray field.
    let changes = [(1, u1_null())];
    let values: [&[u8]; 6] =
        [&[0x01], &[0x02], &[0x05, 0x02], &[0x07, 0x01, 0x61], &[0x08, 0x00], &[0x08, 0x01, 0x01, 0x61, 0x01]];
    let (mut read, mut refused) = (0, 0);
    for stray in values {
        for (outcome, list) in [(Outcome::Goes, &changes[..]), (Outcome::Goes, &[]), (Outcome::Ended(&NULL), &changes)]
        {
            let good = lay(&HEAD, outcome, list);
            let mut bad = good.clone();
            bad.splice(AT_OUTCOME + 1..AT_OUTCOME + 1, stray.iter().copied());
            match hand::read(&bad, &mut Keys::new()) {
                Ok(h) => {
                    assert_eq!(again(&h), bad);
                    assert_ne!(Ok(h), hand::read(&good, &mut Keys::new()));
                    read += 1;
                }
                Err(_) => refused += 1,
            }
        }
    }
    // The stray field moves every field after it, so none of these reads.
    assert_eq!((read, refused), (0, 18));
}

#[test]
fn the_walk_gives_what_the_strict_read_gave() {
    // Values a walk by structure steps over without the strict read's
    // checks: a wide object, a text past ASCII, an `equals` guard's operand.
    let mut wide = vec![0x08, 40];
    for i in 0..40u8 {
        wide.extend_from_slice(&[0x02, b'k', b'A' + i, 0x05, i]);
    }
    let text = [0x07, 0x05, 0x63, 0x61, 0x66, 0xc3, 0xa9];
    let mut equals = Vec::new();
    put_ask_write(&mut equals, Type::Update, &U1, &[Step::Text("a")], None, Some(&wide), Guard::Equals(&wide));
    let lock = write_bytes(Type::Update, &U1, &[], Some(&text), Guard::Lock("caf\u{e9}", v(3, 300)));
    let (mut insert, at) = (Vec::new(), Some(Step::Number(2)));
    put_ask_write(&mut insert, Type::Insert, &[Step::Number(300)], &[], at, Some(&text), Guard::Absent);
    let rest = [Guard::Present, Guard::Expired, Guard::Version(v(0, 0))]
        .map(|g| write_bytes(Type::Remove, &U1, &[Step::Text("x")], None, g));
    let mut changes = vec![(1, equals), (2, lock), (3, insert), (4, u1_null())];
    // A touch with no ttl keeps its row's, by either read; and room writes.
    let rows =
        [touch_bytes(0), touch_bytes(9), room_bytes(Type::Update, Some(&ROOM_ROWS)), room_bytes(Type::Remove, None)];
    changes.extend(rest.into_iter().chain(rows).zip(5..).map(|(w, n)| (n, w)));
    let bytes = lay(&HEAD, Outcome::Ended(&wide), &changes);
    let mut keys = Keys::new();
    let h = hand::read(&bytes, &mut keys).unwrap();
    let mut walk = h.writes();
    for (number, write) in &changes {
        let w = walk.next().unwrap();
        assert_eq!(w.number, *number);
        assert_eq!(Reader::new(write).ask_write(&mut keys), Ok(w.write));
    }
    assert_eq!((walk.next(), walk.left()), (None, 0));
    assert_eq!(again(&h), bytes);
}

impl Rng {
    fn step(&mut self) -> Step<'static> {
        if self.below(2) == 0 {
            Step::Text(self.pick(&["", "a", "u1", "caf\u{e9}"]))
        } else {
            Step::Number(*self.pick(&[0, 1, 127, 128, 300, (1 << 53) - 1]))
        }
    }

    fn guard(&mut self) -> Guard<'static> {
        let token = v(*self.pick(&[0, 1, 65_535]), *self.pick(&[0, 300, (1 << 47) - 1]));
        match self.below(7) {
            0 => Guard::None,
            1 => Guard::Version(token),
            2 => Guard::Equals(self.pick::<&[u8]>(&[&[0x01], &[0x05, 0x02], &[0x07, 0x01, 0x78]])),
            3 => Guard::Absent,
            4 => Guard::Present,
            5 => Guard::Lock(self.pick(&["", "l"]), token),
            _ => Guard::Expired,
        }
    }

    fn value(&mut self) -> &'static [u8] {
        self.pick::<&[u8]>(&[
            &[0x01],
            &[0x02],
            &[0x04],
            &[0x05, 0x7f],
            &[0x07, 0x02, 0xc3, 0xa9],
            &[0x08, 0x01, 0x01, 0x61, 0x09, 0x01, 0x03],
            &[0x0a, 0x02, 0x00, 0xff],
        ])
    }

    /// One write of an ask, never marked. `alone`: its hand-in is not taken
    /// whole, so it may be a touch or a room write.
    fn write(&mut self, alone: bool) -> Vec<u8> {
        let kind = if alone { self.below(8) } else { 7 };
        if kind < 2 {
            let (row, guard, mut out) = (self.step(), self.guard(), Vec::new());
            if kind == 0 {
                let ttl = *self.pick(&[0, 1, 30_000]);
                put_ask_touch(&mut out, &[row], guard, ttl);
            } else if self.below(2) == 0 {
                put_ask_room_write(&mut out, Type::Remove, &[row], &[], None, None, Guard::None);
            } else {
                put_ask_room_write(&mut out, Type::Update, &[row], &[], None, Some(&[0x08, 0x00]), Guard::None);
            }
            return out;
        }
        let ty = *self.pick(&[Type::Update, Type::Insert, Type::Remove]);
        let at = (ty == Type::Insert && self.below(2) == 0).then(|| self.step());
        let value = (ty != Type::Remove).then(|| self.value());
        let rows: Vec<Step<'_>> = (0..1 + self.below(2)).map(|_| self.step()).collect();
        let path: Vec<Step<'_>> = (0..self.below(3)).map(|_| self.step()).collect();
        let guard = self.guard();
        let mut out = Vec::new();
        put_ask_write(&mut out, ty, &rows, &path, at, value, guard);
        out
    }

    /// A hand-in in bytes, legal by SHAPES 10.2: its numbers start at 1 or
    /// above and rise by a step that is often more than 1, group "none"
    /// comes only with an end and no change, and a refusal has a code SHAPES
    /// 11.7 names, with changes only after `threw`.
    fn hand_in(&mut self) -> Vec<u8> {
        let mut resource = [0u8; 16];
        if self.below(2) == 0 {
            resource[usize::try_from(self.below(16)).unwrap()] = 0xa5;
        }
        let head = Head {
            resource,
            group: *self.pick(&[0, 1, 300, u16::MAX]),
            link: *self.pick(&[0, 7, u32::MAX]),
            ask: *self.pick(&[0, 1, 127, 128, 300, 1 << 32, u64::MAX]),
        };
        let none = head.no_group();
        // A refusal's code is one SHAPES 11.7 names, `threw` half the time.
        let code = if self.below(2) == 0 { THREW } else { *self.pick(&NAMED) };
        let outcome = match self.below(3) {
            0 if !none => Outcome::Goes,
            1 => Outcome::Ended(self.value()),
            _ => Outcome::Refused { code, reason: self.value() },
        };
        let mut number = *self.pick(&[0, 0, 1, 126, 299, (1 << 32) - 1]);
        // Of the refusals, only `threw` comes with changes.
        let bare = none || matches!(outcome, Outcome::Refused { code, .. } if code != THREW);
        let count = if bare { 0 } else { self.below(4) };
        // A whole hand-in now and then, never of group "none".
        let whole = !none && self.below(4) == 0;
        let changes: Vec<(u64, Vec<u8>)> = (0..count)
            .map(|_| {
                number += *self.pick(&[1, 1, 2, 128, 1 << 40]);
                (number, self.write(!whole))
            })
            .collect();
        lay_as(whole, &head, outcome, &changes)
    }
}

/// Reads `bytes` both ways and checks them against each other: a refused
/// read moves nothing, an accepted one took the one legal form of what it
/// read, and all of `bytes` is one hand-in only when nothing is left. What
/// reads holds SHAPES 10.2's own laws: rising numbers from 1, no mark,
/// group "none" only with an end and no change, and a refusal code SHAPES
/// 11.7 names, with changes only after `threw`.
fn read_strictly(bytes: &[u8]) -> bool {
    let mut r = Reader::new(bytes);
    let whole = hand::read(bytes, &mut Keys::new());
    match r.hand_in(&mut Keys::new()) {
        Ok(h) => {
            let took = bytes.len() - r.rest().len();
            assert_eq!(again(&h), bytes[..took], "took {:02x?} from {bytes:02x?}", &bytes[..took]);
            assert_eq!(h.bytes(), &bytes[..took]);
            assert_eq!(u64::try_from(h.writes().count()).unwrap(), h.count(), "{bytes:02x?}: the walk fell short");
            assert_eq!(whole, if took == bytes.len() { Ok(h) } else { Err(Refused::Trailing) });
            let mut last = 0;
            for w in h.writes() {
                assert!(w.number > last && !w.write.marked, "{bytes:02x?}: a number or a mark");
                last = w.number;
            }
            if h.head().no_group() {
                assert!(h.outcome() != Outcome::Goes && h.count() == 0, "{bytes:02x?}: group none");
            }
            if let Outcome::Refused { code, .. } = h.outcome() {
                assert!(NAMED.contains(&code), "{bytes:02x?}: a code SHAPES 11.7 does not name");
                assert!(code == THREW || h.count() == 0, "{bytes:02x?}: changes after a code that is not `threw`");
            }
            true
        }
        Err(why) => {
            assert_eq!(r.rest(), bytes, "{bytes:02x?}: a refused read moved the reader");
            assert_eq!(whole, Err(why));
            false
        }
    }
}

#[test]
fn random_hand_ins_round_trip_and_mutated_bytes_are_read_strictly() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let (mut accepted, mut refused, mut none) = (0u32, 0u32, 0u32);
    for _ in 0..30_000 {
        let bytes = rng.hand_in();
        let h = hand::read(&bytes, &mut Keys::new()).unwrap();
        assert_eq!(again(&h), bytes);
        none += u32::from(h.head().no_group());
        // A byte changed, cut or added: refused by name, or read in its one
        // legal form, taking exactly the bytes the writer gives for it.
        let mut bad = bytes.clone();
        let i = usize::try_from(rng.below(u64::try_from(bad.len()).unwrap())).unwrap();
        match rng.below(3) {
            0 => bad[i] = u8::try_from(rng.below(256)).unwrap(),
            1 => bad.truncate(i),
            _ => bad.insert(i, *rng.pick(&[0x00, 0x01, 0x02, 0x05, 0x07, 0x20, 0x40, 0x80, 0xff])),
        }
        if read_strictly(&bad) {
            accepted += 1;
        } else {
            refused += 1;
        }
    }
    // Both ways were taken often enough for the check to mean something,
    // and group "none" was among the hand-ins made.
    assert!(accepted > 3_000 && refused > 3_000, "{accepted} accepted, {refused} refused");
    assert!(none > 1_000, "{none} hand-ins of group none");
}

/// One piece of a field: most times one that reads, else one that does not.
fn piece(rng: &mut Rng, good: &[&'static [u8]], bad: &[&'static [u8]]) -> &'static [u8] {
    if rng.below(8) == 0 {
        rng.pick(bad)
    } else {
        rng.pick(good)
    }
}

#[test]
fn random_bytes_are_read_strictly_as_a_hand_in() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let (mut accepted, mut refused) = (0u32, 0u32);
    // For each field of a hand-in, pieces that read and pieces that do not,
    // so a fair share of the reads get far and each field is tried. Group
    // "none", 18 zero bytes, sits among the pieces that do not read: it
    // reads only with an end and no change.
    let groups: [&[&[u8]]; 2] =
        [&[&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0], &[0xff; 18]], &[&[0; 18], &[0; 18], &[0; 17], &[]]];
    let links: [&[&[u8]]; 2] = [&[&[0x07, 0, 0, 0], &[0xff; 4]], &[&[0x07, 0, 0]]];
    let asks: [&[&[u8]]; 2] = [&[&[0x00], &[0x03], &[0xac, 0x02]], &[&[0x80, 0x00], &[0x80], &[]]];
    // The outcome with the fields it brings: none, a value, a code and a
    // value. Among the codes that read, `threw` (0x38) twice, and `rule`
    // (0x34) and `empty` (0x92), which read only when no change follows;
    // among those that do not, 0, and 27 and 255, which SHAPES 11.7 does
    // not name.
    let outcomes: [&[&[u8]]; 2] = [
        &[
            &[0x00],
            &[0x01, 0x01],
            &[0x01, 0x05, 0x02],
            &[0x02, 0x38, 0x07, 0x01, 0x61],
            &[0x02, 0x38, 0x02],
            &[0x02, 0x34, 0x01],
            &[0x02, 0x92, 0x02],
        ],
        &[
            &[0x03],
            &[0x02, 0x00, 0x01],
            &[0x02, 0x1b, 0x01],
            &[0x02, 0xff, 0x02],
            &[0x01],
            &[0x01, 0x06],
            &[0x01, 0x00],
            &[0x02],
            &[0x00, 0x01],
            &[],
        ],
    ];
    let counts: [&[&[u8]]; 2] = [&[&[0x00], &[0x01], &[0x02]], &[&[0x80, 0x00], &[0xff, 0x01], &[0x03]]];
    // A change's number in the run: for the first change and for the
    // second, numbers that rise whichever is picked, and numbers that do
    // not read or do not rise.
    let numbers: [[&[&[u8]]; 2]; 2] = [
        [&[&[0x01], &[0x03]], &[&[0x00], &[0x80, 0x00], &[0x80], &[]]],
        [&[&[0x04], &[0xac, 0x02]], &[&[0x00], &[0x01], &[0x03], &[0x80, 0x00], &[]]],
    ];
    let writes: [&[&[u8]]; 2] = [
        &[
            &[0x00, 0x01, 0x01, 0x01, 0x61, 0x00, 0x01, 0x00],
            &[0x02, 0x01, 0x02, 0xac, 0x02, 0x01, 0x01, 0x01, 0x78, 0x01, 0x01, 0xac, 0x02],
            &[0x21, 0x01, 0x01, 0x01, 0x61, 0x00, 0x02, 0x00, 0x05, 0x02, 0x03],
        ],
        &[
            &[0x80, 0x01, 0x01, 0x01, 0x61, 0x00, 0x01, 0x00],
            &[0x40, 0x01, 0x01, 0x01, 0x61, 0x00, 0x01, 0x00],
            &[0x48, 0x07, 0x00],
            &[0x00, 0x00, 0x00, 0x01, 0x00],
            &[0x00, 0x01, 0x01, 0x01, 0x61, 0x00, 0x01, 0x07],
            &[],
        ],
    ];
    let strays: [&[&[u8]]; 2] = [&[&[]], &[&[0x00], &[0x80], &[0xff, 0x01]]];
    for _ in 0..200_000 {
        let mut bytes = Vec::new();
        for [good, bad] in [groups, links, asks, outcomes] {
            bytes.extend_from_slice(piece(&mut rng, good, bad));
        }
        // A count, most times the count of the changes that follow it.
        let changes = usize::try_from(rng.below(3)).unwrap();
        bytes.extend_from_slice(piece(&mut rng, &counts[0][changes..=changes], counts[1]));
        for number in numbers.iter().take(changes) {
            for [good, bad] in [*number, writes] {
                bytes.extend_from_slice(piece(&mut rng, good, bad));
            }
        }
        bytes.extend_from_slice(piece(&mut rng, strays[0], strays[1]));
        if read_strictly(&bytes) {
            accepted += 1;
        } else {
            refused += 1;
        }
    }
    // Both ways were taken often enough for the check to mean something.
    assert!(accepted > 20_000 && refused > 20_000, "{accepted} accepted, {refused} refused");
}

/// The code drawn from the whole byte, on a hand-in that is legal in every
/// other field: it reads only as SHAPES 10.2 says, by the test's own table
/// of SHAPES 11.7's names. With no change, a named code reads; with a
/// change, only `threw` does; all else is refused `BadHand`.
#[test]
fn a_code_drawn_from_the_whole_byte_reads_only_as_the_page_says() {
    let mut rng = Rng(0x0123_4567_89ab_cdef);
    let (mut bare, mut threw, mut unnamed, mut with_changes) = (0u32, 0u32, 0u32, 0u32);
    for _ in 0..200_000 {
        let head = Head {
            resource: [*rng.pick(&[0, 0xa5]); 16],
            group: *rng.pick(&[0, 1, 300, u16::MAX]),
            link: *rng.pick(&[0, 7, u32::MAX]),
            ask: *rng.pick(&[0, 1, 300, u64::MAX]),
        };
        let none = head.no_group();
        let code = u8::try_from(rng.below(256)).unwrap();
        let count = if none { 0 } else { rng.below(3) };
        let mut number = *rng.pick(&[0, 5, 1 << 40]);
        let changes: Vec<(u64, Vec<u8>)> = (0..count)
            .map(|_| {
                number += *rng.pick(&[1, 2, 300]);
                (number, rng.write(true))
            })
            .collect();
        let outcome = Outcome::Refused { code, reason: rng.value() };
        let bytes = lay(&head, outcome, &changes);
        let reads = NAMED.contains(&code) && (count == 0 || code == THREW);
        if reads {
            let h = hand::read(&bytes, &mut Keys::new()).unwrap();
            assert_eq!((h.outcome(), h.count()), (outcome, count));
            assert_eq!(again(&h), bytes);
            bare += u32::from(count == 0 && code != THREW);
            threw += u32::from(count != 0);
        } else {
            assert_eq!(refusal_of(&bytes), Refused::BadHand, "code {code} with {count} changes");
            unnamed += u32::from(!NAMED.contains(&code));
            with_changes += u32::from(NAMED.contains(&code));
        }
        assert_eq!(read_strictly(&bytes), reads);
    }
    // Each way was taken often enough to mean something: a named code with
    // no change, `threw` with changes, a code that is not named, and a
    // named code that is not `threw` with changes.
    assert!(bare > 10_000 && threw > 100 && unnamed > 100_000 && with_changes > 10_000);
    assert!(bare + threw + unnamed + with_changes <= 200_000);
}

/// A hand-in taken whole (spec/SURFACE.md 5.8 pick 7; W1): field 3's bit 7
/// beside the outcome, then field 7, a count of 0 checks, before the
/// changes. It is written back whole; a plain one reads as not whole. A
/// count of checks above 0, bit 7 on group "none" and bit 6 are refused.
#[test]
fn a_whole_hand_in_reads_with_no_check_and_refuses_what_a9_has_not_drawn() {
    let head = Head { resource: [7; 16], group: 1, link: 7, ask: 3 };
    let changes = vec![(1, u1_null()), (2, u1_null())];
    let at = 16 + 2 + 4 + 1;
    for outcome in [Outcome::Goes, Outcome::Ended(&NULL), Outcome::Refused { code: THREW, reason: &NULL }] {
        let bytes = lay_as(true, &head, outcome, &changes);
        let h = hand::read(&bytes, &mut Keys::new()).unwrap();
        assert!(h.whole());
        assert_eq!((h.outcome(), h.count()), (outcome, 2));
        assert_eq!(again(&h), bytes);
        assert_eq!(bytes[at] & 0x80, 0x80, "field 3's bit 7");
        assert!(read_strictly(&bytes));
    }
    let goes = lay_as(true, &head, Outcome::Goes, &changes);
    assert_eq!(&goes[at..at + 3], &[0x80, 0, 2], "bit 7, 0 checks, then 2 changes");
    assert!(!hand::read(&lay(&head, Outcome::Goes, &changes), &mut Keys::new()).unwrap().whole());
    // A check: A9 draws the kinds, so a count of 1 is refused.
    let mut check = goes.clone();
    check[at + 1] = 1;
    assert_eq!(hand::read(&check, &mut Keys::new()).map(|_| ()), Err(Refused::BadHand));
    // Bit 7 on group "none", with an end and no change.
    let none = Head { resource: [0; 16], group: 0, link: 7, ask: 3 };
    let ended = lay_as(true, &none, Outcome::Ended(&NULL), &[]);
    assert_eq!(hand::read(&ended, &mut Keys::new()).map(|_| ()), Err(Refused::BadHand));
    assert!(hand::read(&lay(&none, Outcome::Ended(&NULL), &[]), &mut Keys::new()).is_ok());
    // Bit 6, and bit 7 with outcome 3.
    for byte in [0x40, 0x83] {
        let mut bad = goes.clone();
        bad[at] = byte;
        assert_eq!(hand::read(&bad, &mut Keys::new()).map(|_| ()), Err(Refused::BadHand), "{byte:#x}");
    }
}
