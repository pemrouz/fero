//! One item of an ask (SHAPES 7.5 fields 14 and 15: a write, or a bare
//! mark) and the parts the judge reads. Each guard round trips, a write's
//! mark is bit 6 of its kind byte, a bare mark is its kind byte and its
//! output slot, each refusal is by name and leaves the reader where it was,
//! the change goes into a record whole, and seeded random items, bytes
//! mutated from them and random bytes are read strictly: refused by name,
//! or read in their one legal form.

use wire::ask::{
    check_mark, put_ask_mark, put_ask_marked_write, put_ask_write, put_guard, AskParts, Guard, Item, Write,
};
use wire::change::{put_change, Step, Type};
use wire::num::put_u16;
use wire::record::{put_change_record, Body, Numbers, HAS_AT, HAS_MARK, MARK_STREAM};
use wire::{Keys, Reader, Refused, Version};

/// One write's bytes, laid out field by field: the kind byte, with bit 6
/// when `marked`, the change and the guard.
fn lay(ty: Type, rows: &[Step<'_>], at: Option<Step<'_>>, value: Option<&[u8]>, g: Guard<'_>, marked: bool) -> Vec<u8> {
    let mut out = vec![ty.code() | if at.is_some() { HAS_AT } else { 0 } | if marked { HAS_MARK } else { 0 }];
    put_change(&mut out, rows, &[], at, value);
    put_guard(&mut out, g);
    out
}

/// The bytes a read write gives back, laid out again from its parts.
fn again(w: &Write<'_>) -> Vec<u8> {
    let c = w.change;
    let rows: Vec<Step<'_>> = c.rows().collect();
    let path: Vec<Step<'_>> = c.path().collect();
    let mark_bit = if w.marked { HAS_MARK } else { 0 };
    let mut out = vec![c.ty().code() | if c.at().is_some() { HAS_AT } else { 0 } | mark_bit];
    put_change(&mut out, &rows, &path, c.at(), c.value());
    put_guard(&mut out, w.guard);
    out
}

/// The bytes a read item gives back, laid out again from its parts: a bare
/// mark's kind byte, record kind 2 with bit 6, and its slot, by hand.
fn again_item(item: &Item<'_>) -> Vec<u8> {
    match item {
        Item::Write(w) => again(w),
        Item::Mark(slot) => {
            let mut out = vec![0x48];
            put_u16(&mut out, *slot);
            out
        }
    }
}

fn v(epoch: u32, seq: u64) -> Version {
    Version::new(epoch, seq).unwrap()
}

#[test]
fn each_guard_round_trips() {
    let guards = [
        Guard::None,
        Guard::Version(Version::ZERO),
        Guard::Version(v(65_535, (1 << 47) - 1)),
        Guard::Equals(&[0x08, 0x01, 0x01, 0x61, 0x01]),
        Guard::Absent,
        Guard::Present,
        Guard::Lock("", v(0, 0)),
        Guard::Lock("caf\u{e9}", v(3, 300)),
        Guard::Expired,
    ];
    for (code, g) in [0u8, 1, 1, 2, 3, 4, 5, 5, 6].into_iter().zip(guards) {
        let mut bytes = Vec::new();
        put_guard(&mut bytes, g);
        assert_eq!(bytes[0], code);
        let mut r = Reader::new(&bytes);
        assert_eq!(r.guard(&mut Keys::new()), Ok(g));
        assert!(r.is_done());
    }
}

#[test]
fn a_write_round_trips_and_its_change_goes_into_a_record_whole() {
    let value = [0x05, 0x02];
    let mut bytes = Vec::new();
    let rows = [Step::Text("eu"), Step::Text("u1")];
    let guard = Guard::Version(v(1, 300));
    put_ask_write(&mut bytes, Type::Insert, &rows, &[Step::Number(0)], Some(Step::Number(4)), Some(&value), guard);
    let mut r = Reader::new(&bytes);
    let w = r.ask_write(&mut Keys::new()).unwrap();
    assert!(r.is_done());
    assert_eq!((w.guard, w.marked), (Guard::Version(v(1, 300)), false));
    assert_eq!(w.change.ty(), Type::Insert);
    assert_eq!(w.change.rows().collect::<Vec<_>>(), rows);
    assert_eq!(w.change.at(), Some(Step::Number(4)));
    assert_eq!(again(&w), bytes);
    // The change's bytes are the ask's, after the kind byte, up to the
    // guard, and a record takes them whole (CP2).
    let guard_len = 4;
    assert_eq!(w.change.bytes(), &bytes[1..bytes.len() - guard_len]);
    let mut record = Vec::new();
    put_change_record(&mut record, 1, &Numbers { stream: 9, number: 2, floor: 1 }, &w.change);
    assert!(record.ends_with(w.change.bytes()));
    let rec = Reader::new(&record).record(&mut Keys::new()).unwrap();
    assert!(matches!(rec.body, Body::Change { change, .. } if change == w.change));
    // The record's kind byte says what the ask's said: the type and `at`.
    assert_eq!(record[1], bytes[0]);
}

#[test]
fn a_marked_write_is_bit_6_and_nothing_more() {
    let rows = [Step::Text("u1")];
    let mut bytes = Vec::new();
    put_ask_marked_write(&mut bytes, Type::Update, &rows, &[], None, Some(&[0x01]), Guard::Present);
    assert_eq!(bytes, lay(Type::Update, &rows, None, Some(&[0x01]), Guard::Present, true));
    let mut plain = Vec::new();
    put_ask_write(&mut plain, Type::Update, &rows, &[], None, Some(&[0x01]), Guard::Present);
    // The same bytes but bit 6: field 17 is gone (SHAPES 7.5).
    assert_eq!((bytes.len(), bytes[0], &bytes[1..]), (plain.len(), plain[0] | HAS_MARK, &plain[1..]));
    let w = Reader::new(&bytes).ask_write(&mut Keys::new()).unwrap();
    assert!(w.marked);
    assert_eq!(again(&w), bytes);
    let item = Reader::new(&bytes).ask_item(&mut Keys::new()).unwrap();
    assert_eq!((item, item.marked()), (Item::Write(w), true));
    // The marked change goes into a record on a mark's stream with bit 6,
    // and into none on another stream without it.
    let sid = MARK_STREAM | (0x3_9cf6_1f15_2e4a << 12) | 7;
    let mut record = Vec::new();
    put_change_record(&mut record, 1, &Numbers { stream: sid, number: 76_801, floor: 76_801 }, &w.change);
    assert_eq!(record[1], bytes[0]);
    let mut record = Vec::new();
    put_change_record(&mut record, 1, &Numbers { stream: 9, number: 2, floor: 1 }, &w.change);
    assert_eq!(record[1], plain[0]);
}

#[test]
fn a_bare_mark_is_its_kind_byte_and_its_slot() {
    for slot in [0u16, 9, 4095] {
        let mut bytes = Vec::new();
        put_ask_mark(&mut bytes, slot);
        let mut want = vec![0x48];
        put_u16(&mut want, slot);
        assert_eq!(bytes, want);
        let mut r = Reader::new(&bytes);
        let item = r.ask_item(&mut Keys::new()).unwrap();
        assert!(r.is_done());
        assert_eq!((item, item.marked()), (Item::Mark(slot), true));
        // A write alone is not a bare mark.
        let mut r = Reader::new(&bytes);
        assert_eq!(r.ask_write(&mut Keys::new()), Err(Refused::BadKind));
        assert_eq!(r.rest(), &bytes[..]);
    }
    let mut cases: Vec<(Vec<u8>, Refused)> = vec![(vec![0x48, 0x00, 0x10], Refused::BadSlot)];
    cases.push((vec![0x48, 0xff, 0xff], Refused::BadSlot));
    cases.push((vec![0x48, 0x09], Refused::PastEnd));
    cases.push((vec![0x48], Refused::PastEnd));
    // A bare mark with bit 6 clear, a change type, `at` or more flags.
    for kind in [0x08, 0x49, 0x4a, 0x68, 0xc8] {
        cases.push((vec![kind, 0x09, 0x00], Refused::BadKind));
    }
    // Change type 3 must be understood, as in a record (SHAPES 11.11).
    cases.push((vec![0x4b, 0x09, 0x00], Refused::MustUnderstand));
    // Record kinds an ask has no item for: an outcome, kinds 3 to 7.
    for kind in [0x04, 0x44, 0x0c, 0x10, 0x14, 0x18, 0x1c, 0x5c] {
        cases.push((vec![kind, 0x09, 0x00], Refused::BadKind));
    }
    for (bytes, why) in cases {
        let mut r = Reader::new(&bytes);
        assert_eq!(r.ask_item(&mut Keys::new()), Err(why), "{bytes:02x?}");
        assert_eq!(r.rest(), &bytes[..], "{bytes:02x?}: a refused read moved the reader");
    }
}

#[test]
fn a_mark_needs_a_marks_stream_and_a_marks_stream_a_mark() {
    let sid = MARK_STREAM | 7;
    assert_eq!(check_mark(sid, true), Ok(()));
    assert_eq!(check_mark(9, false), Ok(()));
    assert_eq!(check_mark(u64::MAX >> 1, false), Ok(()));
    assert_eq!(check_mark(9, true), Err(Refused::BadMark));
    assert_eq!(check_mark(sid, false), Err(Refused::BadMark));
    assert_eq!(check_mark(u64::MAX, false), Err(Refused::BadMark));
}

#[test]
fn the_parts_carry_what_the_judge_reads() {
    let mut bytes = Vec::new();
    put_ask_write(&mut bytes, Type::Update, &[Step::Text("u1")], &[], None, Some(&[0x01]), Guard::None);
    let write = Reader::new(&bytes).ask_write(&mut Keys::new()).unwrap();
    let parts = AskParts { stream: 9, number: 5, floor: 3, copy: 2, before: 4, count: 1, item: Item::Write(write) };
    // Copied by value: the parts are slices of the frame's bytes.
    let copy = parts;
    assert_eq!(copy, parts);
    assert_eq!((copy.copy, copy.count, copy.item), (2, 1, Item::Write(write)));
    // A bare mark's parts carry its item, its output slot, and no write.
    let mark = AskParts { stream: MARK_STREAM | 7, item: Item::Mark(4095), ..parts };
    assert_eq!((mark.item, mark.item.marked()), (Item::Mark(4095), true));
}

#[test]
fn each_refusal_is_named_and_leaves_the_reader_where_it_was() {
    let u1 = [Step::Text("u1")];
    let null: Option<&[u8]> = Some(&[0x01]);
    let ok = lay(Type::Update, &u1, None, null, Guard::None, false);
    let mut cases: Vec<(Vec<u8>, Refused)> = Vec::new();
    // Guard kinds past 6.
    for kind in [7u8, 8, 0x7f, 0x80, 0xff] {
        let mut bad = ok.clone();
        *bad.last_mut().unwrap() = kind;
        cases.push((bad, Refused::BadGuard));
    }
    // A kind byte with another record kind, more flags, or type 3.
    for (kind, why) in [
        (0x04, Refused::BadKind),
        (0x08, Refused::BadKind),
        (0x1c, Refused::BadKind),
        (0x03, Refused::MustUnderstand),
        (0x23, Refused::MustUnderstand),
        // Type 3 wins over another record kind or more flags in the same
        // byte, as in a record (SHAPES 11.11 rule 3).
        (0x07, Refused::MustUnderstand),
        (0x0f, Refused::MustUnderstand),
        (0x47, Refused::MustUnderstand),
        (0x83, Refused::MustUnderstand),
    ] {
        let mut bad = ok.clone();
        bad[0] = kind;
        cases.push((bad, why));
    }
    // More flags no field is drawn for, and since slice 4's A3 a ttl on an
    // insert or a remove (`tests/ttl.rs` holds the rest). The byte after
    // the kind byte is the more-flags byte.
    for (kind, more, why) in [
        (0x80, 0x02, Refused::BadKind),
        (0x80, 0x04, Refused::BadKind),
        (0x80, 0x41, Refused::BadKind),
        (0x81, 0x01, Refused::BadTtl),
        (0x82, 0x01, Refused::BadTtl),
    ] {
        let mut bad = vec![kind, more];
        bad.extend_from_slice(&ok[1..]);
        cases.push((bad, why));
    }
    // Guard operands that do not read.
    let mut bad = ok.clone();
    bad.pop();
    bad.extend_from_slice(&[0x01, 0x80, 0x80, 0x04, 0x00]);
    cases.push((bad, Refused::EpochTooBig));
    let mut bad = ok.clone();
    bad.pop();
    bad.extend_from_slice(&[0x02, 0x06, 0, 0, 0, 0, 0, 0, 0, 0]);
    cases.push((bad, Refused::IntAsFloat));
    let mut bad = ok.clone();
    bad.pop();
    bad.extend_from_slice(&[0x05, 0x01, 0xff, 0x00, 0x00]);
    cases.push((bad, Refused::NotUtf8));
    // A guard cut short, and no guard at all.
    let mut bad = ok.clone();
    bad.pop();
    bad.extend_from_slice(&[0x01, 0x01]);
    cases.push((bad, Refused::PastEnd));
    let mut bad = ok.clone();
    bad.pop();
    cases.push((bad, Refused::PastEnd));
    // A change that does not read.
    cases.push((vec![0x00, 0x00, 0x00, 0x01, 0x00], Refused::EmptyKey));
    cases.push((vec![], Refused::PastEnd));
    for (bytes, why) in cases {
        let mut r = Reader::new(&bytes);
        assert_eq!(r.ask_write(&mut Keys::new()), Err(why), "{bytes:02x?}");
        assert_eq!(r.rest(), &bytes[..], "{bytes:02x?}: a refused read moved the reader");
    }
}

/// A fixed xorshift, so every run reads the same bytes.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[usize::try_from(self.below(u64::try_from(from.len()).unwrap())).unwrap()]
    }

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
}

#[test]
fn random_writes_round_trip_and_mutated_bytes_are_read_strictly() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let (mut accepted, mut refused) = (0u32, 0u32);
    for _ in 0..30_000 {
        let ty = *rng.pick(&[Type::Update, Type::Insert, Type::Remove]);
        let at = (ty == Type::Insert && rng.below(2) == 0).then(|| rng.step());
        let value = (ty != Type::Remove).then(|| *rng.pick::<&[u8]>(&[&[0x01], &[0x04], &[0x05, 0x7f]]));
        let rows: Vec<Step<'_>> = (0..1 + rng.below(2)).map(|_| rng.step()).collect();
        let guard = rng.guard();
        let mut bytes = Vec::new();
        match rng.below(4) {
            0 => put_ask_marked_write(&mut bytes, ty, &rows, &[], at, value, guard),
            1 => put_ask_mark(&mut bytes, *rng.pick(&[0, 9, 4095])),
            _ => put_ask_write(&mut bytes, ty, &rows, &[], at, value, guard),
        }
        let item = Reader::new(&bytes).ask_item(&mut Keys::new()).unwrap();
        assert_eq!(again_item(&item), bytes);
        // A byte changed, cut or added: refused by name, or read in its one
        // legal form, taking exactly the bytes the writer gives for it.
        let mut bad = bytes.clone();
        let i = usize::try_from(rng.below(u64::try_from(bad.len()).unwrap())).unwrap();
        match rng.below(3) {
            0 => bad[i] = u8::try_from(rng.below(256)).unwrap(),
            1 => bad.truncate(i),
            _ => bad.insert(i, *rng.pick(&[0x00, 0x01, 0x02, 0x05, 0x07, 0x20, 0x40, 0x80, 0xff])),
        }
        let mut r = Reader::new(&bad);
        match r.ask_item(&mut Keys::new()) {
            Ok(item) => {
                let took = bad.len() - r.rest().len();
                assert_eq!(again_item(&item), bad[..took], "took {:02x?}", &bad[..took]);
                accepted += 1;
            }
            Err(_) => {
                assert_eq!(r.rest(), &bad[..], "a refused read moved the reader");
                refused += 1;
            }
        }
    }
    // Both ways were taken often enough for the check to mean something.
    assert!(accepted > 3_000 && refused > 3_000, "{accepted} accepted, {refused} refused");
}

#[test]
fn random_bytes_are_read_strictly_as_a_write() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let (mut accepted, mut refused) = (0u32, 0u32);
    // For each field of a write, pieces that read and pieces that do not,
    // so a fair share of the reads get far and each field is tried.
    let rows: &[&[u8]] = &[&[0x01, 0x01, 0x01, 0x61], &[0x01, 0x02, 0xac, 0x02], &[0x00], &[0x01, 0x03, 0x00]];
    let paths: &[&[u8]] = &[&[0x00], &[0x01, 0x01, 0x01, 0x78], &[0x80, 0x00], &[0x01]];
    let ats: &[&[u8]] = &[&[], &[0x02, 0x02], &[0x01, 0x00], &[0x02, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x10]];
    let values: &[&[u8]] = &[&[], &[0x01], &[0x05, 0x02], &[0x06], &[0x00]];
    let guards: &[&[u8]] = &[
        &[0x00],
        &[0x01, 0x01, 0xac, 0x02],
        &[0x02, 0x05, 0x04],
        &[0x03],
        &[0x04],
        &[0x05, 0x01, 0x6c, 0x00, 0x07],
        &[0x06],
        &[0x07],
        &[0x01, 0x80],
    ];
    let strays: &[&[u8]] = &[&[], &[], &[0x00], &[0x80], &[0xff, 0x01]];
    for _ in 0..200_000 {
        // A kind byte, most times one a write may hold, else any byte.
        let kind = if rng.below(4) == 0 {
            u8::try_from(rng.below(256)).unwrap()
        } else {
            *rng.pick(&[0x00, 0x01, 0x02, 0x21, 0x40, 0x41, 0x61, 0x22, 0x48, 0x48])
        };
        let mut bytes = vec![kind];
        if kind == 0x48 && rng.below(2) == 0 {
            // A bare mark's slot, below 4,096 or not, then strays.
            bytes.extend_from_slice(rng.pick::<&[u8]>(&[&[0x09, 0x00], &[0xff, 0x0f], &[0x00, 0x10], &[0x01]]));
            bytes.extend_from_slice(rng.pick(strays));
        } else {
            for field in [rows, paths, ats, values, guards, strays] {
                bytes.extend_from_slice(rng.pick(field));
            }
        }
        let mut r = Reader::new(&bytes);
        match r.ask_item(&mut Keys::new()) {
            Ok(item) => {
                let took = bytes.len() - r.rest().len();
                assert_eq!(again_item(&item), bytes[..took], "took {:02x?} from {bytes:02x?}", &bytes[..took]);
                if let Item::Write(w) = item {
                    assert_eq!(w.change.bytes(), &bytes[1..1 + w.change.bytes().len()]);
                }
                accepted += 1;
            }
            Err(_) => {
                assert_eq!(r.rest(), &bytes[..], "{bytes:02x?}: a refused read moved the reader");
                refused += 1;
            }
        }
    }
    // Both ways were taken often enough for the check to mean something.
    assert!(accepted > 5_000 && refused > 5_000, "{accepted} accepted, {refused} refused");
}
