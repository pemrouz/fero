//! A record (SHAPES 5.2), written into a batch's buffer in place and read
//! strictly: its kinds, its marks (bit 6 with a deriver's stream), its more
//! flags (a row's end, field 12, and a lock, field 13) and its unknown
//! tail. Each
//! refusal is by name and leaves the reader where it was, and seeded random
//! records, and bytes mutated from them, are read strictly: refused by
//! name, or read in their one legal form.

mod draw;

use draw::Rng;
use wire::change::{put_change, put_steps, Change, Step, Steps, Type};
use wire::num::{len64, put_u64, put_varint};
use wire::record::{
    put_change_record, put_change_record_more, put_mark_record, put_outcome, put_outcome_record,
    put_outcome_record_locked, put_set_record_more, record_kind, Body, Ending, Lock, More, Numbers, Outcome, Record,
    HAS_AT, HAS_MARK, HAS_MORE, HEAD_MOST, MARK_STREAM, MORE_EXPIRY, MORE_LOCK, MORE_TIE,
};
use wire::text::put_text;
use wire::value::{put_value, Value};
use wire::version::put_position;
use wire::{Keys, Reader, Refused, Version};

/// The bytes of a value.
fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

/// A change's bytes: its key, `at` and the value.
fn change_bytes(rows: &[Step<'_>], path: &[Step<'_>], at: Option<Step<'_>>, v: Option<&Value>) -> Vec<u8> {
    let value = v.map(enc);
    let mut out = Vec::new();
    put_change(&mut out, rows, path, at, value.as_deref());
    out
}

/// A row key's steps, read strictly.
fn steps_bytes(rows: &[Step<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, rows);
    out
}

/// A record laid out field by field from the field writers, not from the
/// record writers: the length, then the kind byte as given, the more flags,
/// the slot sequence, fields 5 to 7 when given, field 11 as bytes, and the
/// tail.
fn lay(kind: u8, more: &[u8], seq: u64, numbers: Option<&Numbers>, body: &[u8], tail: &[u8]) -> Vec<u8> {
    let mut inner = vec![kind];
    inner.extend_from_slice(more);
    put_varint(&mut inner, seq);
    if let Some(n) = numbers {
        put_u64(&mut inner, n.stream);
        put_varint(&mut inner, n.number);
        put_varint(&mut inner, n.floor);
    }
    inner.extend_from_slice(body);
    inner.extend_from_slice(tail);
    let mut out = Vec::new();
    put_varint(&mut out, len64(&inner));
    out.extend_from_slice(&inner);
    out
}

/// The bytes a read record gives back, laid out again from its parts. For
/// a kind the reader skips, the kind byte is taken from the bytes read,
/// since its other bits mean nothing to this reader.
fn again(rec: &Record<'_>) -> Vec<u8> {
    let more_bit = if rec.more.is_empty() { 0 } else { HAS_MORE };
    let mark_bit = |n: &Numbers| if n.stream >> 63 == 1 { HAS_MARK } else { 0 };
    match rec.body {
        Body::Change { numbers, change } => {
            let rows: Vec<Step<'_>> = change.rows().collect();
            let path: Vec<Step<'_>> = change.path().collect();
            let mut body = Vec::new();
            put_change(&mut body, &rows, &path, change.at(), change.value());
            let at = if change.at().is_some() { HAS_AT } else { 0 };
            let kind = change.ty().code() | at | mark_bit(&numbers) | more_bit;
            lay(kind, rec.more, rec.seq, Some(&numbers), &body, rec.tail)
        }
        Body::Outcome { numbers, row, outcome } => {
            let mut body = steps_bytes(&row.collect::<Vec<_>>());
            body.push(0);
            match outcome {
                Outcome::Refusal(code) => body.extend_from_slice(&[1, code]),
                Outcome::Nothing => body.push(2),
                Outcome::CallTaken => body.push(3),
                Outcome::RoomNothing => body.push(4),
            }
            let kind = (1 << 2) | mark_bit(&numbers) | more_bit;
            lay(kind, rec.more, rec.seq, Some(&numbers), &body, rec.tail)
        }
        Body::Mark { numbers, slot } => {
            assert_eq!(mark_bit(&numbers), HAS_MARK, "a bare mark read on a stream that is not a mark's");
            let kind = (2 << 2) | HAS_MARK | more_bit;
            lay(kind, rec.more, rec.seq, Some(&numbers), &slot.to_le_bytes(), rec.tail)
        }
        Body::Skipped { kind } => {
            let mut r = Reader::new(rec.bytes);
            r.varint().unwrap();
            let byte = r.u8().unwrap();
            assert_eq!(record_kind(byte), kind);
            lay(byte, rec.more, rec.seq, None, &[], rec.tail)
        }
    }
}

const N: Numbers = Numbers { stream: 0x0102_0304_0506_0708, number: 300, floor: 7 };

/// A deriver reader's numbers: the stream of the name "totals" from source
/// slot 7 (bit 63, the name's 51-bit hash, the slot), and a mark of source
/// sequence 300, write 1.
/// The slot leader's own stream, 0, which no lease binds.
const OWN: Numbers = Numbers { stream: 0, number: 1, floor: 1 };
const M: Numbers = Numbers { stream: MARK_STREAM | (0x3_9cf6_1f15_2e4a << 12) | 7, number: 300 * 256 + 1, floor: 1 };

#[test]
fn a_change_record_round_trips_and_carries_the_change_whole() {
    let cases = [
        (Type::Update, change_bytes(&[Step::Text("u1")], &[Step::Text("a")], None, Some(&Value::Int(1)))),
        (Type::Insert, change_bytes(&[Step::Text("l")], &[], Some(Step::Number(3)), Some(&Value::Null))),
        (Type::Remove, change_bytes(&[Step::Text("eu"), Step::Number(9)], &[], None, None)),
    ];
    for (ty, bytes) in cases {
        let at = ty == Type::Insert;
        let change = Reader::new(&bytes).change(ty, at, &mut Keys::new()).unwrap();
        let mut out = vec![0xee];
        put_change_record(&mut out, 1 << 20, &N, &change);
        // The writer appends after what the buffer holds, in place.
        assert_eq!(out[0], 0xee);
        let mut r = Reader::new(&out[1..]);
        let rec = r.record(&mut Keys::new()).unwrap();
        assert!(r.is_done());
        assert_eq!(rec.bytes, &out[1..]);
        assert_eq!((rec.seq, rec.more, rec.tail), (1 << 20, &[][..], &[][..]));
        let Body::Change { numbers, change: read } = rec.body else { panic!("{:?}", rec.body) };
        assert_eq!(numbers, N);
        assert_eq!(read.bytes(), &bytes[..]);
        // CP2: the change's bytes are the record's last bytes, as the ask
        // carried them.
        assert!(out.ends_with(&bytes));
        assert_eq!(again(&rec), out[1..]);
    }
}

#[test]
fn an_outcome_record_round_trips_for_each_outcome() {
    for outcome in
        [Outcome::Refusal(50), Outcome::Refusal(255), Outcome::Nothing, Outcome::CallTaken, Outcome::RoomNothing]
    {
        // A room write's outcome names its room alone; the others a row.
        let steps = [Step::Text("eu"), Step::Text("u1")];
        let steps = if outcome == Outcome::RoomNothing { &steps[..1] } else { &steps[..] };
        let rows = steps_bytes(steps);
        let row = Reader::new(&rows).steps().unwrap();
        let mut out = Vec::new();
        put_outcome_record(&mut out, 4, &N, &row, outcome);
        let mut r = Reader::new(&out);
        let rec = r.record(&mut Keys::new()).unwrap();
        assert!(r.is_done());
        let Body::Outcome { numbers, row: read, outcome: got } = rec.body else { panic!("{:?}", rec.body) };
        assert_eq!((numbers, got), (N, outcome));
        assert_eq!(read.collect::<Vec<_>>(), steps);
        assert_eq!(again(&rec), out);
        // A change's row key is what an outcome's writer takes.
        let bytes = change_bytes(steps, &[Step::Text("x")], None, None);
        let change = Reader::new(&bytes).change(Type::Remove, false, &mut Keys::new()).unwrap();
        let mut again_out = Vec::new();
        put_outcome_record(&mut again_out, 4, &N, &change.rows(), outcome);
        assert_eq!(again_out, out);
    }
}

/// A room write that made no record has its room's one step as its key
/// (SHAPES 5.2 field 11, outcome 4): a key of more is refused by name, on a
/// plain stream and a marked one, and the reader does not move. Every other
/// outcome names a row, of any steps.
#[test]
fn a_room_write_s_outcome_names_one_step() {
    let steps = [Step::Text("eu"), Step::Text("u1"), Step::Number(3)];
    for outcome in [Outcome::Refusal(50), Outcome::Nothing, Outcome::CallTaken, Outcome::RoomNothing] {
        for n in 1..=steps.len() {
            let rows = steps_bytes(&steps[..n]);
            let row = Reader::new(&rows).steps().unwrap();
            let taken = outcome != Outcome::RoomNothing || n == 1;
            let mut field = Vec::new();
            put_outcome(&mut field, &row, outcome);
            let mut r = Reader::new(&field);
            let got = r.outcome().map(|(row, o)| (row.collect::<Vec<_>>(), o));
            assert_eq!(got, if taken { Ok((steps[..n].to_vec(), outcome)) } else { Err(Refused::BadOutcome) });
            assert_eq!(r.left(), if taken { 0 } else { len64(&field) }, "{outcome:?} of {n} steps");
            for numbers in [N, M] {
                let mut out = Vec::new();
                put_outcome_record(&mut out, 4, &numbers, &row, outcome);
                let got = Reader::new(&out).record(&mut Keys::new()).map(|rec| again(&rec));
                assert_eq!(got, if taken { Ok(out) } else { Err(Refused::BadOutcome) }, "{outcome:?} of {n} steps");
            }
        }
    }
}

/// `HEAD_MOST` bounds a record's fields before its body: a record of
/// each kind, its numbers small or at their widest, is at most
/// `HEAD_MOST` bytes and its body, an outcome's body its row steps and at
/// most 3, a bare mark's 2 (spec/SHELL.md 2.6, the seal at 1 MiB).
#[test]
fn head_most_bounds_a_records_fields_before_its_body() {
    let wide = Numbers { stream: u64::MAX, number: u64::MAX, floor: u64::MAX };
    let rows = steps_bytes(&[Step::Text("eu"), Step::Text("u1")]);
    let row = Reader::new(&rows).steps().unwrap();
    let bytes = change_bytes(&[Step::Text("eu"), Step::Text("u1")], &[Step::Text("x")], None, Some(&Value::Int(7)));
    let change = Reader::new(&bytes).change(Type::Update, false, &mut Keys::new()).unwrap();
    let big = 1 << 30;
    for (seq, n) in [(u64::MAX, wide), (1, N), (big, Numbers { number: big, floor: big, ..N })] {
        let mut out = Vec::new();
        put_change_record(&mut out, seq, &n, &change);
        assert!(len64(&out) <= HEAD_MOST + len64(&bytes), "a change record of {} bytes", out.len());
        for outcome in [Outcome::Refusal(50), Outcome::Nothing, Outcome::CallTaken, Outcome::RoomNothing] {
            out.clear();
            put_outcome_record(&mut out, seq, &n, &row, outcome);
            assert!(len64(&out) <= HEAD_MOST + len64(&rows) + 3, "an outcome record of {} bytes", out.len());
        }
        out.clear();
        put_mark_record(&mut out, seq, &Numbers { stream: MARK_STREAM | n.stream, ..n }, 9);
        assert!(len64(&out) <= HEAD_MOST + 2, "a bare mark of {} bytes", out.len());
    }
    // The length's own `varint` takes 10 bytes only for a record past
    // 2^63 bytes, and one here, so with every other field at its widest
    // the bound is loose by those 9 bytes and no more.
    let mut out = Vec::new();
    put_change_record(&mut out, u64::MAX, &wide, &change);
    assert_eq!(len64(&out), HEAD_MOST - 9 + len64(&bytes));
}

#[test]
fn a_mark_is_bit_6_with_a_marks_stream_on_each_kind() {
    // A change: the writer sets bit 6 from the stream, and adds no byte.
    let body = change_bytes(&[Step::Text("u1")], &[], None, Some(&Value::Int(5)));
    let change = Reader::new(&body).change(Type::Update, false, &mut Keys::new()).unwrap();
    let (mut marked, mut plain) = (Vec::new(), Vec::new());
    put_change_record(&mut marked, 7, &M, &change);
    put_change_record(&mut plain, 7, &Numbers { stream: 9, ..M }, &change);
    assert_eq!(marked, lay(HAS_MARK, &[], 7, Some(&M), &body, &[]));
    assert_eq!((marked.len(), marked[1], plain[1]), (plain.len(), HAS_MARK, 0));
    let rec = Reader::new(&marked).record(&mut Keys::new()).unwrap();
    assert!(matches!(rec.body, Body::Change { numbers, .. } if numbers == M && numbers.is_mark()));
    assert_eq!(again(&rec), marked);
    // An outcome on a deriver's stream: a refusal and its code.
    let rows = steps_bytes(&[Step::Number(1)]);
    let mut out = Vec::new();
    put_outcome_record(&mut out, 7, &M, &Reader::new(&rows).steps().unwrap(), Outcome::Refusal(50));
    assert_eq!(out[1], (1 << 2) | HAS_MARK);
    let rec = Reader::new(&out).record(&mut Keys::new()).unwrap();
    assert!(matches!(rec.body, Body::Outcome { numbers, outcome: Outcome::Refusal(50), .. } if numbers == M));
    assert_eq!(again(&rec), out);
    // A bare mark: its output slot is its field 11, a u16.
    for slot in [0u16, 9, 4095] {
        let mut out = Vec::new();
        let n = Numbers { number: 300 * 256 + 255, ..M };
        put_mark_record(&mut out, 7, &n, slot);
        assert_eq!(out, lay((2 << 2) | HAS_MARK, &[], 7, Some(&n), &slot.to_le_bytes(), &[]));
        let mut r = Reader::new(&out);
        let rec = r.record(&mut Keys::new()).unwrap();
        assert!(r.is_done());
        assert_eq!(rec.body, Body::Mark { numbers: n, slot });
        assert_eq!(again(&rec), out);
    }
    // A bare mark's writer given a stream that is not a mark's: bytes the
    // read refuses.
    let mut out = Vec::new();
    put_mark_record(&mut out, 7, &N, 9);
    assert_eq!(Reader::new(&out).record(&mut Keys::new()), Err(Refused::BadKind));
}

/// Field 13's bytes: a lock's name as `text`, then its token as a
/// position.
fn lock_bytes(name: &str, token: Version) -> Vec<u8> {
    let mut out = Vec::new();
    put_text(&mut out, name);
    put_position(&mut out, token);
    out
}

#[test]
fn the_tail_and_more_flags_are_stepped_over() {
    let body = change_bytes(&[Step::Text("u1")], &[], None, Some(&Value::Null));
    let lock = lock_bytes("job", Version::new(2, 7).unwrap());
    // Each more flag a data change sets, with its fields, then fields this
    // reader does not know: the end and its length, 30, around the lock.
    let end_lock: Vec<u8> = [&[0xe8, 0x07][..], &lock, &[0x1e]].concat();
    for (more, fields) in [(0x01, &[0xe8, 0x07, 0x1e][..]), (0x04, &lock[..]), (0x05, &end_lock[..])] {
        let tail = [fields, &[0xaa, 0xbb]].concat();
        let bytes = lay(HAS_MORE, &[more], 1, Some(&N), &body, &tail);
        let mut r = Reader::new(&bytes);
        let rec = r.record(&mut Keys::new()).unwrap();
        assert!(r.is_done());
        assert_eq!((rec.more, rec.tail), (&[more][..], &tail[..]));
        assert_eq!(again(&rec), bytes);
        assert_eq!(rec.ending(), (more & MORE_EXPIRY != 0).then_some(Ending { end: 1000, length: 30 }));
        let want = (more & MORE_LOCK != 0).then(|| Lock { name: "job", token: Version::new(2, 7).unwrap() });
        assert_eq!(rec.lock(), want);
        // A record after it is read from where this one ends.
        let mut two = bytes.clone();
        two.extend_from_slice(&bytes);
        let mut r = Reader::new(&two);
        assert_eq!(r.record(&mut Keys::new()).unwrap().seq, 1);
        assert_eq!(r.record(&mut Keys::new()).unwrap().tail, &tail[..]);
        assert!(r.is_done());
    }
    // A remove of nothing sets bit 2 alone.
    let mut nothing = steps_bytes(&[Step::Text("u1")]);
    nothing.extend_from_slice(&[0, 2]);
    let bytes = lay((1 << 2) | HAS_MORE, &[0x04], 1, Some(&N), &nothing, &lock);
    let rec = Reader::new(&bytes).record(&mut Keys::new()).unwrap();
    assert_eq!(rec.lock().map(|l| l.name), Some("job"));
    assert_eq!(again(&rec), bytes);
}

#[test]
fn a_lock_is_written_as_field_13_after_field_12_and_before_field_15() {
    let change_b = change_bytes(&[Step::Text("u1")], &[], None, Some(&Value::Int(5)));
    let change: Change<'_> = Reader::new(&change_b).change(Type::Update, false, &mut Keys::new()).unwrap();
    let rows = steps_bytes(&[Step::Text("u1")]);
    let row = Reader::new(&rows).steps().unwrap();
    let lock = Lock { name: "caf\u{e9}", token: Version::new(3, 1 << 40).unwrap() };
    let value = enc(&Value::Int(9));
    let ending = |end| Ending { end, length: 30_000 };
    for end in [None, Some(ending(1)), Some(ending(1 << 40))] {
        for with_lock in [None, Some(lock)] {
            for tie in [false, true] {
                let more = More { end, tie, lock: with_lock };
                assert_eq!(more.is_empty(), end.is_none() && !tie && with_lock.is_none());
                let varint = |n| {
                    let mut b = Vec::new();
                    put_varint(&mut b, n);
                    b
                };
                let fields = [
                    end.map(|e| varint(e.end)).unwrap_or_default(),
                    with_lock.map(|l| lock_bytes(l.name, l.token)).unwrap_or_default(),
                    end.map(|e| varint(e.length)).unwrap_or_default(),
                ]
                .concat();
                assert_eq!(more.len(), len64(&fields));
                let flags: &[u8] = if more.is_empty() { &[] } else { &[more.flags()] };
                let kind = if more.is_empty() { 0 } else { HAS_MORE };
                // A change whole, and a set of a value at its key.
                let mut out = Vec::new();
                put_change_record_more(&mut out, 4, &N, &change, &more);
                assert_eq!(out, lay(kind, flags, 4, Some(&N), &change_b, &fields));
                let rec = Reader::new(&out).record(&mut Keys::new()).unwrap();
                assert_eq!((rec.ending(), rec.tied(), rec.lock()), (end, tie, with_lock));
                let mut out = Vec::new();
                put_set_record_more(&mut out, 4, &N, &change, &value, &more);
                let set_b = [&rows[..], &[0], &value].concat();
                assert_eq!(out, lay(kind, flags, 4, Some(&N), &set_b, &fields));
                let rec = Reader::new(&out).record(&mut Keys::new()).unwrap();
                assert_eq!((rec.tied(), rec.lock()), (tie, with_lock));
            }
        }
    }
    // A remove of nothing under a lock, and the same with no lock.
    let mut out = Vec::new();
    put_outcome_record_locked(&mut out, 4, &N, &row, lock);
    let mut nothing = rows.clone();
    nothing.extend_from_slice(&[0, 2]);
    assert_eq!(out, lay((1 << 2) | HAS_MORE, &[0x04], 4, Some(&N), &nothing, &lock_bytes(lock.name, lock.token)));
    let rec = Reader::new(&out).record(&mut Keys::new()).unwrap();
    assert_eq!((rec.lock(), rec.ending()), (Some(lock), None));
    let mut plain = Vec::new();
    put_outcome_record(&mut plain, 4, &N, &row, Outcome::Nothing);
    assert_eq!(Reader::new(&plain).record(&mut Keys::new()).unwrap().lock(), None);
}

#[test]
fn kinds_5_and_6_are_skipped_with_their_slot_sequence_read() {
    for kind in [5u8, 6] {
        for bits in [0u8, HAS_AT | HAS_MARK | 1] {
            let bytes = lay((kind << 2) | bits, &[], 300, None, &[], &[9, 9, 9]);
            let mut r = Reader::new(&bytes);
            let rec = r.record(&mut Keys::new()).unwrap();
            assert!(r.is_done());
            assert_eq!((rec.seq, rec.body, rec.tail), (300, Body::Skipped { kind }, &[9, 9, 9][..]));
            assert_eq!(again(&rec), bytes);
        }
    }
}

#[test]
fn each_refusal_is_named_and_leaves_the_reader_where_it_was() {
    let change = change_bytes(&[Step::Text("u1")], &[], None, Some(&Value::Null));
    let mut outcome = steps_bytes(&[Step::Text("u1")]);
    outcome.extend_from_slice(&[0, 2]);
    let outcome_of = |o: &[u8], row: &[Step<'_>]| [steps_bytes(row), vec![0], o.to_vec()].concat();
    let refusal = outcome_of(&[1, 50], &[Step::Text("u1")]);
    let taken = outcome_of(&[3], &[Step::Text("u1")]);
    let room = outcome_of(&[4], &[Step::Text("g1")]);
    let lock = lock_bytes("job", Version::new(0, 7).unwrap());
    let end_lock = [&[0x05][..], &lock].concat();
    let remove = change_bytes(&[Step::Text("u1")], &[], None, None);
    let insert_at = change_bytes(&[Step::Text("u1")], &[], Some(Step::Number(0)), Some(&Value::Null));
    let field = change_bytes(&[Step::Text("u1")], &[Step::Text("x")], None, Some(&Value::Null));
    let n = Some(&N);
    let m = Some(&M);
    let slot = 9u16.to_le_bytes();
    let cases: Vec<(Vec<u8>, Refused)> = vec![
        // Record kinds a reader must understand and this one does not yet.
        // Kind 3 is an expiry, a remove alone: an update of kind 3 is not
        // its form (`tests/ttl.rs` holds the rest).
        (lay(3 << 2, &[], 1, n, &change, &[]), Refused::BadKind),
        (lay(4 << 2, &[], 1, n, &[0x01], &[]), Refused::MustUnderstand),
        (lay(7 << 2, &[], 1, n, &change, &[]), Refused::MustUnderstand),
        // Change type 3, in a record of any kind.
        (lay(3, &[], 1, n, &change, &[]), Refused::MustUnderstand),
        (lay((1 << 2) | 3, &[], 1, n, &outcome, &[]), Refused::MustUnderstand),
        (lay((5 << 2) | 3, &[], 1, None, &[], &[]), Refused::MustUnderstand),
        // Bits that do not fit together.
        (lay((1 << 2) | 1, &[], 1, n, &outcome, &[]), Refused::BadKind),
        (lay((1 << 2) | HAS_AT, &[], 1, n, &outcome, &[]), Refused::BadKind),
        (lay((2 << 2) | 2 | HAS_MARK, &[], 1, m, &slot, &[]), Refused::BadKind),
        (lay((2 << 2) | HAS_AT | HAS_MARK, &[], 1, m, &slot, &[]), Refused::BadKind),
        (lay(2 << 2, &[], 1, m, &slot, &[]), Refused::BadKind),
        (lay(2 << 2, &[], 1, n, &slot, &[]), Refused::BadKind),
        // Bit 6 and the stream's bit 63 that disagree, on each kind.
        (lay(HAS_MARK, &[], 1, n, &change, &[]), Refused::BadMark),
        (lay(0, &[], 1, m, &change, &[]), Refused::BadMark),
        (lay((1 << 2) | HAS_MARK, &[], 1, n, &outcome, &[]), Refused::BadMark),
        (lay(1 << 2, &[], 1, m, &outcome, &[]), Refused::BadMark),
        (lay((2 << 2) | HAS_MARK, &[], 1, n, &slot, &[]), Refused::BadMark),
        (lay(HAS_MARK | HAS_MORE, &[0x01], 1, n, &change, &[]), Refused::BadMark),
        // A last more-flags byte of 0, alone or after one saying more.
        (lay(HAS_MORE, &[0x00], 1, n, &change, &[]), Refused::EmptyFlags),
        (lay(HAS_MORE, &[0x81, 0x00], 1, n, &change, &[]), Refused::EmptyFlags),
        // A more flag the record's kind never sets: on a data change any
        // but bits 0 to 2, or a second byte; on a remove of nothing any
        // but bit 2; on any other outcome and on a bare mark, any.
        // Bit 1, a tie, only on a whole-row update with no `at`, in a
        // stream not 0 and with no bit 63 (spec/SURFACE.md 5.17).
        (lay(2 | HAS_MORE, &[0x02], 1, n, &remove, &[]), Refused::BadKind),
        (lay(1 | HAS_MORE, &[0x02], 1, n, &change, &[]), Refused::BadKind),
        (lay(1 | HAS_AT | HAS_MORE, &[0x02], 1, n, &insert_at, &[]), Refused::BadKind),
        (lay(HAS_MORE, &[0x02], 1, n, &field, &[]), Refused::BadKind),
        (lay(HAS_MORE, &[0x03], 1, n, &field, &[0x05]), Refused::BadKind),
        (lay(HAS_MORE, &[0x02], 1, Some(&OWN), &change, &[]), Refused::BadKind),
        (lay(HAS_MARK | HAS_MORE, &[0x02], 1, m, &change, &[]), Refused::BadKind),
        (lay((1 << 2) | HAS_MORE, &[0x02], 1, n, &outcome, &[]), Refused::BadKind),
        (lay((1 << 2) | HAS_MORE, &[0x06], 1, n, &outcome, &lock), Refused::BadKind),
        (lay((2 << 2) | HAS_MARK | HAS_MORE, &[0x02], 1, m, &slot, &[]), Refused::BadKind),
        (lay(HAS_MORE, &[0x08], 1, n, &change, &lock), Refused::BadKind),
        (lay(HAS_MORE, &[0x40], 1, n, &change, &lock), Refused::BadKind),
        (lay(HAS_MORE, &[0x81, 0x04], 1, n, &change, &lock), Refused::BadKind),
        (lay(HAS_MORE, &[0x84, 0x01], 1, n, &change, &lock), Refused::BadKind),
        (lay((1 << 2) | HAS_MORE, &[0x01], 1, n, &outcome, &[0x05]), Refused::BadKind),
        (lay((1 << 2) | HAS_MORE, &[0x05], 1, n, &outcome, &end_lock), Refused::BadKind),
        (lay((1 << 2) | HAS_MORE, &[0x04], 1, n, &refusal, &lock), Refused::BadKind),
        (lay((1 << 2) | HAS_MORE, &[0x04], 1, n, &taken, &lock), Refused::BadKind),
        (lay((1 << 2) | HAS_MORE, &[0x04], 1, n, &room, &lock), Refused::BadKind),
        (lay((2 << 2) | HAS_MARK | HAS_MORE, &[0x04], 1, m, &slot, &lock), Refused::BadKind),
        (lay((2 << 2) | HAS_MARK | HAS_MORE, &[0x01], 1, m, &slot, &[0x05]), Refused::BadKind),
        // Fields 12 and 13 cut short, or not in their form.
        (lay(HAS_MORE, &[0x01], 1, n, &change, &[]), Refused::PastEnd),
        (lay(HAS_MORE, &[0x01], 1, n, &change, &[0x80]), Refused::PastEnd),
        (lay(HAS_MORE, &[0x01], 1, n, &change, &[0x80, 0x00]), Refused::LongVarint),
        (lay(HAS_MORE, &[0x04], 1, n, &change, &[]), Refused::PastEnd),
        (lay(HAS_MORE, &[0x04], 1, n, &change, &lock[..lock.len() - 1]), Refused::PastEnd),
        (lay(HAS_MORE, &[0x05], 1, n, &change, &[0x05]), Refused::PastEnd),
        (lay(HAS_MORE, &[0x04], 1, n, &change, &[0x01, 0xff, 0x00, 0x00]), Refused::NotUtf8),
        (lay(HAS_MORE, &[0x04], 1, n, &change, &[0x00, 0x80, 0x80, 0x80, 0x80, 0x10, 0x00]), Refused::EpochTooBig),
        (lay((1 << 2) | HAS_MORE, &[0x04], 1, n, &outcome, &[0x00, 0x00]), Refused::PastEnd),
        // More flags that run past the record.
        (lay(HAS_MORE, &[0x80], 1, None, &[], &[]), Refused::PastEnd),
        // A bare mark's output slot past the last slot, or cut short.
        (lay((2 << 2) | HAS_MARK, &[], 1, m, &[0x00, 0x10], &[]), Refused::BadSlot),
        (lay((2 << 2) | HAS_MARK, &[], 1, m, &[0xff, 0xff], &[]), Refused::BadSlot),
        (lay((2 << 2) | HAS_MARK, &[], 1, m, &[0x09], &[]), Refused::PastEnd),
        (lay((2 << 2) | HAS_MARK, &[], 1, m, &[], &[]), Refused::PastEnd),
        // Bad outcomes.
        (lay(1 << 2, &[], 1, n, &[0x01, 0x01, 0x01, 0x61, 0x00, 0x00], &[]), Refused::BadOutcome),
        (lay(1 << 2, &[], 1, n, &[0x01, 0x01, 0x01, 0x61, 0x00, 0x05], &[]), Refused::BadOutcome),
        (lay(1 << 2, &[], 1, n, &[0x01, 0x01, 0x01, 0x61, 0x00, 0xff], &[]), Refused::BadOutcome),
        (lay(1 << 2, &[], 1, n, &[0x01, 0x01, 0x01, 0x61, 0x00, 0x01, 0x00], &[]), Refused::BadOutcome),
        (lay(1 << 2, &[], 1, n, &[0x01, 0x01, 0x01, 0x61, 0x01, 0x02, 0x00, 0x02], &[]), Refused::BadOutcome),
        // An outcome whose key names no row.
        (lay(1 << 2, &[], 1, n, &[0x00, 0x00, 0x02], &[]), Refused::EmptyKey),
        // Fields 5 to 7 missing, or cut.
        (lay(0, &[], 1, None, &[], &[]), Refused::PastEnd),
        (lay(1 << 2, &[], 1, None, &[0x01, 0x02], &[]), Refused::PastEnd),
        // A change that does not read.
        (lay(0, &[], 1, n, &[0x01, 0x03, 0x00, 0x00, 0x01], &[]), Refused::BadStep),
        (
            lay(0, &[], 1, n, &[0x01, 0x01, 0x01, 0x61, 0x00, 0x06, 0, 0, 0, 0, 0, 0, 0xf8, 0xff], &[]),
            Refused::OtherNan,
        ),
        // An empty record, and a length past the bytes.
        (vec![0x00], Refused::PastEnd),
        (vec![0x05, 0x00, 0x01], Refused::PastEnd),
        // A length written long.
        (vec![0x82, 0x00, 0x00, 0x01], Refused::LongVarint),
    ];
    for (bytes, why) in cases {
        let mut r = Reader::new(&bytes);
        assert_eq!(r.record(&mut Keys::new()), Err(why), "{bytes:02x?}");
        assert_eq!(r.rest(), &bytes[..], "{bytes:02x?}: a refused read moved the reader");
    }
    // A sequence written long inside a record's length.
    let mut long_seq = vec![0x03, 5 << 2, 0x81, 0x00];
    let mut r = Reader::new(&long_seq);
    assert_eq!(r.record(&mut Keys::new()), Err(Refused::LongVarint));
    long_seq[0] = 0x02;
    assert_eq!(Reader::new(&long_seq).record(&mut Keys::new()), Err(Refused::PastEnd));
}

#[test]
fn an_outcome_s_field_11_is_read_alone() {
    let mut bytes = steps_bytes(&[Step::Number(7)]);
    bytes.extend_from_slice(&[0, 3]);
    let (row, outcome): (Steps<'_>, Outcome) = Reader::new(&bytes).outcome().unwrap();
    assert_eq!((row.collect::<Vec<_>>(), outcome), (vec![Step::Number(7)], Outcome::CallTaken));
    let mut out = Vec::new();
    put_outcome(&mut out, &Reader::new(&bytes).steps().unwrap(), Outcome::CallTaken);
    assert_eq!(out, bytes);
}

impl Rng {
    fn step(&mut self) -> Step<'static> {
        if self.below(2) == 0 {
            Step::Text(self.pick(&["", "a", "u1", "caf\u{e9}"]))
        } else {
            Step::Number(*self.pick(&[0, 1, 127, 128, 300, (1 << 53) - 1]))
        }
    }

    fn steps(&mut self, at_least: u64) -> Vec<Step<'static>> {
        (0..at_least + self.below(3)).map(|_| self.step()).collect()
    }

    fn number(&mut self) -> u64 {
        *self.pick(&[0, 1, 127, 128, 300, 1 << 40, u64::MAX])
    }

    fn numbers(&mut self) -> Numbers {
        Numbers { stream: self.number(), number: self.number(), floor: self.number() }
    }

    /// A deriver reader's numbers: bit 63 set on the stream.
    fn mark(&mut self) -> Numbers {
        let stream = MARK_STREAM | *self.pick(&[0, 7, 4095, (1 << 63) - 1]);
        Numbers { stream, number: self.number(), floor: self.number() }
    }

    fn bytes(&mut self, most: u64) -> Vec<u8> {
        (0..self.below(most + 1)).map(|_| *self.pick(&[0x00, 0x01, 0x7f, 0x80, 0xff])).collect()
    }

    /// More flags of those `may` holds, drawn with their fields: an end
    /// (bit 0), a lock (bit 2), each or both, or none half the time.
    fn more(&mut self, may: u8) -> (Vec<u8>, Vec<u8>) {
        let flags = if self.below(2) == 0 { 0 } else { *self.pick(&[1u8, 4, 5]) & may };
        if flags == 0 {
            return (Vec::new(), Vec::new());
        }
        let mut fields = Vec::new();
        // The end, never 0 (field 12).
        if flags & MORE_EXPIRY != 0 {
            put_varint(&mut fields, self.number().max(1));
        }
        if flags & MORE_LOCK != 0 {
            let name = *self.pick(&["", "a", "job", "caf\u{e9}"]);
            let token = Version::from_number(self.number() & ((1 << 53) - 1)).unwrap();
            fields.extend_from_slice(&lock_bytes(name, token));
        }
        // The end's length, last: 1 to 2^53 - 1 (field 15).
        if flags & MORE_EXPIRY != 0 {
            put_varint(&mut fields, 1 + self.number() % ((1 << 53) - 1));
        }
        (vec![flags], fields)
    }

    /// A random record, written by the record writers when it can be, and
    /// laid out by hand when it has more flags or a tail.
    fn record(&mut self) -> Vec<u8> {
        let seq = self.number();
        let n = if self.below(3) == 0 { self.mark() } else { self.numbers() };
        let kind = self.below(5);
        let outcome = *self.pick(&[
            Outcome::Refusal(1),
            Outcome::Refusal(144),
            Outcome::Nothing,
            Outcome::CallTaken,
            Outcome::RoomNothing,
        ]);
        let may = match kind {
            0..=2 => MORE_EXPIRY | MORE_LOCK,
            3 if outcome == Outcome::Nothing => MORE_LOCK,
            _ => 0,
        };
        let (mut more, fields) = self.more(may);
        let tail = if self.below(3) == 0 { [fields, self.bytes(3)].concat() } else { fields };
        let mark_bit = if n.is_mark() { HAS_MARK } else { 0 };
        match kind {
            0..=2 => {
                let ty = *self.pick(&[Type::Update, Type::Insert, Type::Remove]);
                let at = (ty == Type::Insert && self.below(2) == 0).then(|| self.step());
                let v =
                    (ty != Type::Remove).then(|| self.pick(&[Value::Null, Value::Int(-1), Value::Bool(true)]).clone());
                let rows = self.steps(1);
                let path = self.steps(0);
                // A tie, bit 1 with no field, on a whole-row update in a
                // stream a lease may bind (spec/SURFACE.md 5.17).
                let ties = ty == Type::Update && path.is_empty() && n.stream != 0 && !n.is_mark();
                if ties && self.below(3) == 0 {
                    match more.first_mut() {
                        Some(f) => *f |= MORE_TIE,
                        None => more.push(MORE_TIE),
                    }
                }
                let more_bit = if more.is_empty() { 0 } else { HAS_MORE };
                let plain = more.is_empty() && tail.is_empty();
                let body = change_bytes(&rows, &path, at, v.as_ref());
                if plain {
                    let change: Change<'_> = Reader::new(&body).change(ty, at.is_some(), &mut Keys::new()).unwrap();
                    let mut out = Vec::new();
                    put_change_record(&mut out, seq, &n, &change);
                    out
                } else {
                    let kind = ty.code() | if at.is_some() { HAS_AT } else { 0 } | mark_bit | more_bit;
                    lay(kind, &more, seq, Some(&n), &body, &tail)
                }
            }
            3 => {
                let more_bit = if more.is_empty() { 0 } else { HAS_MORE };
                let plain = more.is_empty() && tail.is_empty();
                let mut steps = self.steps(1);
                if outcome == Outcome::RoomNothing {
                    steps.truncate(1);
                }
                let rows = steps_bytes(&steps);
                let row = Reader::new(&rows).steps().unwrap();
                if plain {
                    let mut out = Vec::new();
                    put_outcome_record(&mut out, seq, &n, &row, outcome);
                    out
                } else {
                    let mut body = Vec::new();
                    put_outcome(&mut body, &row, outcome);
                    lay((1 << 2) | mark_bit | more_bit, &more, seq, Some(&n), &body, &tail)
                }
            }
            _ => {
                let more_bit = if more.is_empty() { 0 } else { HAS_MORE };
                let plain = more.is_empty() && tail.is_empty();
                let n = self.mark();
                let slot = *self.pick(&[0u16, 9, 4095]);
                if plain {
                    let mut out = Vec::new();
                    put_mark_record(&mut out, seq, &n, slot);
                    out
                } else {
                    lay((2 << 2) | HAS_MARK | more_bit, &more, seq, Some(&n), &slot.to_le_bytes(), &tail)
                }
            }
        }
    }
}

#[test]
fn random_records_round_trip_and_mutated_bytes_are_read_strictly() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let (mut accepted, mut refused) = (0u32, 0u32);
    for _ in 0..30_000 {
        let bytes = rng.record();
        let mut r = Reader::new(&bytes);
        let rec = r.record(&mut Keys::new()).unwrap();
        assert!(r.is_done());
        assert_eq!(again(&rec), bytes);
        // A byte changed, cut or added: refused by name, or read in its one
        // legal form, taking exactly the bytes the writer gives for it.
        let mut bad = bytes.clone();
        let i = usize::try_from(rng.below(u64::try_from(bad.len()).unwrap())).unwrap();
        match rng.below(3) {
            0 => bad[i] = u8::try_from(rng.below(256)).unwrap(),
            1 => bad.truncate(i),
            _ => bad.insert(i, *rng.pick(&[0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x40, 0x80, 0xff])),
        }
        let mut r = Reader::new(&bad);
        match r.record(&mut Keys::new()) {
            Ok(rec) => {
                let took = bad.len() - r.rest().len();
                assert_eq!(rec.bytes, &bad[..took]);
                assert_eq!(again(&rec), bad[..took], "took {:02x?}", &bad[..took]);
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
fn random_bytes_are_read_strictly_as_a_record() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut accepted = 0u32;
    for _ in 0..200_000 {
        // A kind byte, often one this reader knows, then bytes drawn from
        // the edges the varints turn on, framed by a length that fits, or,
        // one time in four, by any length.
        let kind = if rng.below(2) == 0 {
            *rng.pick(&[0x00, 0x02, 0x04, 0x14, 0x18, 0x48, 0x80])
        } else {
            u8::try_from(rng.below(256)).unwrap()
        };
        let mut inner = vec![kind];
        inner.extend_from_slice(&rng.bytes(24));
        let mut bytes = Vec::new();
        put_varint(&mut bytes, if rng.below(4) == 0 { rng.below(30) } else { len64(&inner) });
        bytes.extend_from_slice(&inner);
        let mut r = Reader::new(&bytes);
        match r.record(&mut Keys::new()) {
            Ok(rec) => {
                let took = bytes.len() - r.rest().len();
                assert_eq!(again(&rec), bytes[..took]);
                accepted += 1;
            }
            Err(_) => assert_eq!(r.rest(), &bytes[..], "a refused read moved the reader"),
        }
    }
    assert!(accepted > 1_000, "{accepted} accepted");
}
