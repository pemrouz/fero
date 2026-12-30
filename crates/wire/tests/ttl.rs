//! A row's ttl, a touch and an expiry in bytes (spec/SURFACE.md 5.13;
//! SHAPES 5.2 fields 11, 12 and 15, 7.5 fields 14, 16 and 20).
//!
//! T1: an ask's write with a ttl, a touch with and without one, a field
//! write with a ttl, a handler's change with a ttl and a batch whose items
//! each carry their own, and a record's end and its length (V5-81), with
//! a lock and a tie beside them, written and read back field for field.
//! T2: each form the reads refuse, by name, a record's end with no length
//! and a length of 0 or 2^53 among them. T3: a record with an end and an
//! expiry record, written and read back, each form the read refuses, and
//! a journal segment and a tape of format version 1 refused.

use wire::again;
use wire::ask::{
    self, begin_ask, put_ask_more_write, put_ask_touch, put_item, AskHead, AskKind, Guard, Item, Write, TTL_KEPT,
    TTL_MOST,
};
use wire::change::{put_change, Step, Type};
use wire::file::Header;
use wire::frame::end_message;
use wire::hand::{self, put_hand_in, put_number, Head, Outcome};
use wire::num::put_varint;
use wire::op::{put_op, Op};
use wire::record::{
    put_change_record, put_change_record_ending, put_change_record_more, put_expiry_record, put_set_record_ending,
    put_set_record_more, Body, Ending, Lock, More, Numbers, Reason, KIND_EXPIRY,
};
use wire::value::{put_value, Value};
use wire::{journal, tape, Keys, Reader, Refused, Version};

const U1: [Step<'static>; 1] = [Step::Text("u1")];
const HEAD: Head = Head { resource: [0; 16], group: 1, link: 7, ask: 3 };
const STOCK: [Step<'static>; 1] = [Step::Text("stock")];

fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

/// One write's bytes: `put_ask_more_write` with no mark and no `at`.
fn write(path: &[Step<'_>], value: &Value, guard: Guard<'_>, ttl: u64, op: Option<Op<'_>>) -> Vec<u8> {
    let mut out = Vec::new();
    put_ask_more_write(&mut out, false, Type::Update, &U1, path, None, Some(&enc(value)), guard, ttl, op);
    out
}

fn read(bytes: &[u8]) -> Result<Write<'_>, Refused> {
    let mut r = Reader::new(bytes);
    let w = r.ask_write(&mut Keys::new())?;
    assert!(r.is_done(), "{bytes:02x?}: bytes left after the write");
    Ok(w)
}

/// A refused read names its refusal and leaves the reader where it was.
fn refused(bytes: &[u8]) -> Refused {
    let mut r = Reader::new(bytes);
    let why = r.ask_write(&mut Keys::new()).expect_err("refused");
    assert_eq!(r.rest(), bytes, "{bytes:02x?}: a refused read moved the reader");
    why
}

fn head(count: u64) -> AskHead<'static> {
    AskHead {
        ask: 3,
        kind: AskKind::Write,
        resource: [7; 16],
        check: None,
        stream: 9,
        number: 4,
        floor: 2,
        copy: 0,
        call_id: 7,
        time_left: 5000,
        before: 3,
        stage: 0,
        path: ask::NO_PATH,
        count,
    }
}

/// A whole `ASK` of `items`, each a write's bytes; gives the message's
/// flags and body.
fn whole(items: &[Vec<u8>]) -> (u8, Vec<u8>) {
    let mut m = Vec::new();
    let at = begin_ask(&mut m, &head(u64::try_from(items.len()).unwrap()));
    for i in items {
        m.extend_from_slice(i);
    }
    end_message(&mut m, at, 0).unwrap();
    let msg = Reader::new(&m).message().unwrap();
    (msg.flags, msg.body.to_vec())
}

#[test]
fn t1_a_ttl_and_a_touch_read_back_field_for_field() {
    let one = Value::Int(1);
    // A whole-row set with a ttl, and with each guard beside it.
    for guard in [Guard::None, Guard::Expired, Guard::Absent, Guard::Present] {
        for ttl in [1, 1000, 86_400_000, TTL_MOST] {
            let b = write(&[], &one, guard, ttl, None);
            assert_eq!(b[0], 0x80, "bit 7, more flags");
            assert_eq!(b[1], 0x01, "bit 0 alone, a ttl");
            let w = read(&b).unwrap();
            assert_eq!((w.ttl, w.guard, w.op, w.room, w.marked), (ttl, guard, None, false, false));
            assert_eq!(w.change.value(), Some(&enc(&one)[..]));
            assert_eq!(w.change.path().left(), 0);
            let mut again = Vec::new();
            put_item(&mut again, &Item::Write(w));
            assert_eq!(again, b, "written back as read");
        }
    }
    // The ttl sits after the guard and before the op: a whole-row op with
    // a ttl.
    let b = write(&[], &Value::Int(-1), Guard::Version(Version::new(1, 300).unwrap()), 7, Some(Op::Add));
    assert_eq!(b[1], 0x21);
    let w = read(&b).unwrap();
    assert_eq!((w.ttl, w.op), (7, Some(Op::Add)));
    let mut again = Vec::new();
    put_item(&mut again, &Item::Write(w));
    assert_eq!(again, b);
    // A field write may carry one: the leader refuses it `field-ttl`.
    let field = write(&STOCK, &one, Guard::None, 1000, None);
    let w = read(&field).unwrap();
    assert_eq!((w.ttl, w.change.path().left()), (1000, 1));
    // A write with no ttl reads 0, and its bytes have no more flags.
    let b = write(&[], &one, Guard::None, 0, None);
    assert_eq!(b[0], 0x00);
    assert_eq!(read(&b).unwrap().ttl, 0);
    // A touch, with a ttl and without one, which reads as `TTL_KEPT` and
    // is written again with no field 20.
    for (ttl, more, read_as) in [(1000u64, 0x21u8, 1000), (0, 0x20, TTL_KEPT)] {
        let mut b = Vec::new();
        put_ask_touch(&mut b, &U1, Guard::Version(Version::new(0, 4).unwrap()), ttl);
        assert_eq!(b[1], more);
        let w = read(&b).unwrap();
        assert_eq!((w.ttl, w.op), (read_as, Some(Op::Touch)));
        assert_eq!(w.change.value(), Some(&[2u8][..]), "undefined");
        assert_eq!(w.change.path().left(), 0);
        let mut again = Vec::new();
        put_item(&mut again, &Item::Write(w));
        assert_eq!(again, b);
    }
    // A batch whose items carry their own ttls, the second none.
    let items = [
        write(&[], &one, Guard::None, 5, None),
        write(&[], &Value::Int(2), Guard::Absent, 0, None),
        write(&[], &Value::Int(3), Guard::None, 9, Some(Op::Max)),
    ];
    let (flags, body) = whole(&items);
    let a = ask::ask(flags, &body, &mut Keys::new()).unwrap();
    let Some(Item::Write(first)) = a.item else { panic!("a write") };
    let ttls: Vec<u64> = core::iter::once(first.ttl).chain(first.more().map(|w| w.unwrap().ttl)).collect();
    assert_eq!(ttls, [5, 0, 9]);
    // The read that encodes again keeps legal bytes as they are, and
    // writes a ttl in a long `varint` in its shortest form.
    let mut out = Vec::new();
    again::ask(flags, &body, &mut out).unwrap();
    assert_eq!(out, body);
    let mut long = write(&[], &one, Guard::None, 0, None);
    long[0] |= 0x80;
    long.insert(1, 0x01);
    long.extend_from_slice(&[0x85, 0x80, 0x00]);
    let (flags, body) = whole(&[long]);
    assert_eq!(ask::ask(flags, &body, &mut Keys::new()).map(|_| ()), Err(Refused::LongVarint));
    let mut out = Vec::new();
    again::ask(flags, &body, &mut out).unwrap();
    let a = ask::ask(flags, &out, &mut Keys::new()).unwrap();
    let Some(Item::Write(w)) = a.item else { panic!("a write") };
    assert_eq!(w.ttl, 5);
    // A handler's change carries a ttl as an ask's write does, read
    // strictly and then by its structure.
    let mut h = Vec::new();
    put_hand_in(&mut h, &HEAD, Outcome::Goes, 1);
    put_number(&mut h, 1);
    h.extend_from_slice(&write(&[], &one, Guard::None, 1000, None));
    let hand = hand::read(&h, &mut Keys::new()).unwrap();
    let writes: Vec<_> = hand.writes().collect();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].write.ttl, 1000);
}

#[test]
fn t2_each_form_out_of_its_one_form_is_refused_by_name() {
    let one = Value::Int(1);
    // A ttl of 0, and of 2^53 and past.
    for ttl in [0, TTL_MOST + 1, u64::MAX] {
        let mut b = write(&[], &one, Guard::None, 0, None);
        b[0] |= 0x80;
        b.insert(1, 0x01);
        put_varint(&mut b, ttl);
        assert_eq!(refused(&b), Refused::BadTtl, "ttl {ttl}");
    }
    // A ttl on a remove, an insert, and an update with `at`.
    for (ty, at) in [(Type::Remove, None), (Type::Insert, Some(Step::Number(0))), (Type::Update, Some(Step::Number(2)))]
    {
        let mut b = Vec::new();
        let value = if ty == Type::Remove { None } else { Some(enc(&one)) };
        put_ask_more_write(&mut b, false, ty, &U1, &[], at, value.as_deref(), Guard::None, 1000, None);
        assert_eq!(refused(&b), Refused::BadTtl, "{ty:?} {at:?}");
    }
    // More flags no field is drawn for, a room write with a ttl among
    // them, and every byte but the four legal ones and the tie's four
    // (`tests/tie.rs`).
    let legal = [0x01u8, 0x20, 0x21, 0x40, 0x02, 0x03, 0x22, 0x23];
    for more in 1..=255u8 {
        if legal.contains(&more) || more & 0x80 != 0 {
            continue;
        }
        let mut b = write(&[], &one, Guard::None, 0, None);
        b[0] |= 0x80;
        b.insert(1, more);
        assert_eq!(refused(&b), Refused::BadKind, "more flags {more:#x}");
    }
    // A touch on a field, with `at`, on a value other than `undefined`,
    // and as an insert.
    let undefined = enc(&Value::Undefined);
    let mut b = Vec::new();
    put_ask_more_write(
        &mut b,
        false,
        Type::Update,
        &U1,
        &STOCK,
        None,
        Some(&undefined),
        Guard::None,
        0,
        Some(Op::Touch),
    );
    assert_eq!(refused(&b), Refused::BadOp, "a field");
    let mut b = Vec::new();
    let at = Some(Step::Number(0));
    put_ask_more_write(&mut b, false, Type::Update, &U1, &[], at, Some(&undefined), Guard::None, 0, Some(Op::Touch));
    assert_eq!(refused(&b), Refused::BadOp, "at");
    for v in [Value::Null, Value::Int(0), Value::Text(String::new())] {
        assert_eq!(refused(&write(&[], &v, Guard::None, 1000, Some(Op::Touch))), Refused::BadOp, "{v:?}");
    }
    let mut b = vec![0x81, 0x20];
    put_change(&mut b, &U1, &[], Some(Step::Number(0)), Some(&undefined));
    b.push(0);
    put_op(&mut b, Op::Touch);
    assert_eq!(refused(&b), Refused::BadOp, "an insert");
    // Op kind 7 and up.
    for kind in [7u8, 8, 255] {
        let mut b = write(&[], &one, Guard::None, 0, Some(Op::Add));
        *b.last_mut().unwrap() = kind;
        assert_eq!(refused(&b), Refused::BadOp, "op kind {kind}");
    }
    // A touch in a batch, first or later, and in a hand-in.
    let mut touch = Vec::new();
    put_ask_touch(&mut touch, &U1, Guard::None, 1000);
    let plain = write(&[], &one, Guard::None, 0, None);
    for items in [[touch.clone(), plain.clone()], [plain.clone(), touch.clone()]] {
        let (flags, body) = whole(&items);
        assert_eq!(ask::ask(flags, &body, &mut Keys::new()).map(|_| ()), Err(Refused::BadOp));
    }
    let (flags, body) = whole(&[touch.clone()]);
    assert!(ask::ask(flags, &body, &mut Keys::new()).is_ok(), "a touch alone reads");
    let mut h = Vec::new();
    put_hand_in(&mut h, &HEAD, Outcome::Goes, 1);
    put_number(&mut h, 1);
    h.extend_from_slice(&touch);
    assert_eq!(hand::read(&h, &mut Keys::new()).map(|_| ()), Err(Refused::BadOp));
    // A ttl cut short.
    let mut b = write(&[], &one, Guard::None, 1000, None);
    b.pop();
    assert_eq!(refused(&b), Refused::PastEnd);
}

const N: Numbers = Numbers { stream: 9, number: 7, floor: 7 };
const OWN: Numbers = Numbers { stream: 0, number: 12, floor: 12 };

fn change_of(bytes: &[u8], ty: Type) -> wire::change::Change<'_> {
    Reader::new(bytes).change(ty, false, &mut Keys::new()).unwrap()
}

/// An expiry's bytes by hand: the length, `kind`, then the numbers, the
/// key's bytes `key` and the rest `after`.
fn lay_expiry(kind: u8, key: &[u8], after: &[u8]) -> Vec<u8> {
    let mut rest = vec![kind, 12];
    rest.extend_from_slice(&0u64.to_le_bytes());
    rest.extend_from_slice(&[12, 12]);
    rest.extend_from_slice(key);
    rest.extend_from_slice(after);
    let mut out = Vec::new();
    put_varint(&mut out, u64::try_from(rest.len()).unwrap());
    out.extend_from_slice(&rest);
    out
}

#[test]
fn t3_an_expiry_time_and_an_expiry_record() {
    let mut cb = Vec::new();
    put_change(&mut cb, &U1, &[], None, Some(&enc(&Value::Int(1))));
    let set = change_of(&cb, Type::Update);
    // A whole-row set with an end and its length, from the change and from
    // a value given: the end, then the length.
    for end in [1u64, 128, 1_700_000_000_000, u64::MAX] {
        let e = Ending { end, length: 30_000 };
        let mut out = Vec::new();
        put_change_record_ending(&mut out, 5, &N, &set, e);
        let mut given = Vec::new();
        put_set_record_ending(&mut given, 5, &N, &set, &enc(&Value::Int(1)), e);
        assert_eq!(given, out, "one form, by either writer");
        let mut r = Reader::new(&out);
        let rec = r.record(&mut Keys::new()).unwrap();
        assert!(r.is_done());
        assert_eq!(rec.more, &[0x01]);
        assert_eq!(rec.ending(), Some(e));
        assert_eq!(rec.reason(), None);
        let Body::Change { numbers, change } = rec.body else { panic!("{:?}", rec.body) };
        assert_eq!((numbers, change), (N, set));
        let mut tail = Vec::new();
        put_varint(&mut tail, end);
        put_varint(&mut tail, 30_000);
        assert_eq!(rec.tail, &tail[..]);
    }
    // A record with no end has none.
    let mut out = Vec::new();
    put_change_record(&mut out, 5, &N, &set);
    assert_eq!(Reader::new(&out).record(&mut Keys::new()).unwrap().ending(), None);
    // An expiry: the remove of the whole row, with its reason.
    let row = {
        let mut k = Vec::new();
        wire::change::put_steps(&mut k, &U1);
        k
    };
    for reason in [Reason::Ttl, Reason::Max, Reason::Where, Reason::Session] {
        let mut out = Vec::new();
        put_expiry_record(&mut out, 12, &OWN, &row, reason);
        assert_eq!(wire::record::record_kind(out[1]), KIND_EXPIRY);
        let mut r = Reader::new(&out);
        let rec = r.record(&mut Keys::new()).unwrap();
        assert!(r.is_done());
        assert_eq!((rec.seq, rec.more, rec.tail), (12, &[][..], &[][..]));
        assert_eq!(rec.reason(), Some(reason));
        assert_eq!(rec.ending(), None);
        let Body::Change { numbers, change } = rec.body else { panic!("{:?}", rec.body) };
        assert_eq!(numbers, OWN);
        assert_eq!((change.ty(), change.path().left(), change.at(), change.value()), (Type::Remove, 0, None, None));
        assert_eq!(change.rows().bytes(), &row[..]);
        // By its structure too, as a batch's walk reads it.
        let mut r = Reader::new(&out);
        assert_eq!(r.record(&mut Keys::new()).unwrap(), rec);
    }
    // Every other form of kind 3 is refused by name.
    let key = [0x01, 0x01, 0x02, 0x75, 0x31, 0x00];
    let cases: Vec<(Vec<u8>, Refused)> = vec![
        (lay_expiry(0x0c, &key, &[0x01]), Refused::BadKind),
        (lay_expiry(0x0d, &key, &[0x01]), Refused::BadKind),
        (lay_expiry(0x2e, &key, &[0x02, 0x00, 0x01]), Refused::BadKind),
        (lay_expiry(0x4e, &key, &[0x01]), Refused::BadKind),
        (lay_expiry(0x8e, &[0x01], &[]), Refused::BadKind),
        (lay_expiry(0x0f, &key, &[0x01]), Refused::MustUnderstand),
        (lay_expiry(0x0e, &[0x01, 0x01, 0x02, 0x75, 0x31, 0x01, 0x01, 0x01, 0x66], &[0x01]), Refused::BadOutcome),
        (lay_expiry(0x0e, &key, &[0x00]), Refused::BadOutcome),
        (lay_expiry(0x0e, &key, &[0x05]), Refused::BadOutcome),
        (lay_expiry(0x0e, &key, &[0xff]), Refused::BadOutcome),
        (lay_expiry(0x0e, &key, &[]), Refused::PastEnd),
        (lay_expiry(0x0e, &[0x00, 0x00], &[0x01]), Refused::EmptyKey),
    ];
    for (bytes, why) in cases {
        let mut r = Reader::new(&bytes);
        assert_eq!(r.record(&mut Keys::new()), Err(why), "{bytes:02x?}");
        assert_eq!(r.rest(), &bytes[..], "{bytes:02x?}: a refused read moved the reader");
    }
    // The good one laid by hand reads as the writer's.
    let mut out = Vec::new();
    put_expiry_record(&mut out, 12, &OWN, &row, Reason::Ttl);
    assert_eq!(lay_expiry(0x0e, &key, &[0x01]), out);
}

/// A whole-row set's change, `u1` set to 1.
fn set_change(bytes: &mut Vec<u8>) -> wire::change::Change<'_> {
    put_change(bytes, &U1, &[], None, Some(&enc(&Value::Int(1))));
    change_of(bytes, Type::Update)
}

#[test]
fn t1_a_records_end_and_its_length_read_back_field_for_field() {
    let mut cb = Vec::new();
    let set = set_change(&mut cb);
    let lock = Lock { name: "job", token: Version::new(1, 5).unwrap() };
    for (end, length) in [(1_000u64, 1u64), (1_700_000_030_000, 30_000), (u64::MAX, TTL_MOST)] {
        let e = Ending { end, length };
        for (tie, with_lock) in [(false, None), (true, None), (false, Some(lock)), (true, Some(lock))] {
            let more = More { end: Some(e), tie, lock: with_lock };
            for given in [false, true] {
                let mut out = Vec::new();
                if given {
                    put_set_record_more(&mut out, 4, &N, &set, &enc(&Value::Int(1)), &more);
                } else {
                    put_change_record_more(&mut out, 4, &N, &set, &more);
                }
                let mut r = Reader::new(&out);
                let rec = r.record(&mut Keys::new()).unwrap();
                assert!(r.is_done());
                assert_eq!((rec.ending(), rec.tied(), rec.lock()), (Some(e), tie, with_lock), "{more:?}");
                // The tail: the end, the lock, then the length, last.
                let mut tail = Vec::new();
                put_varint(&mut tail, end);
                if let Some(l) = with_lock {
                    wire::text::put_text(&mut tail, l.name);
                    wire::version::put_position(&mut tail, l.token);
                }
                put_varint(&mut tail, length);
                assert_eq!(rec.tail, &tail[..], "{more:?}");
                // What a newer writer adds after the length is stepped over.
                let mut newer = out.clone();
                newer.push(0x2a);
                newer[0] += 1;
                let rec = Reader::new(&newer).record(&mut Keys::new()).unwrap();
                assert_eq!((rec.ending(), rec.lock()), (Some(e), with_lock));
            }
        }
    }
    // A touch with no ttl: its bytes carry none, and read so.
    let mut b = Vec::new();
    put_ask_touch(&mut b, &U1, Guard::None, 0);
    assert_eq!(&b[..2], &[0x80, 0x20], "an op, no ttl");
    assert_eq!((read(&b).unwrap().ttl, read(&b).unwrap().op), (TTL_KEPT, Some(Op::Touch)));
}

#[test]
fn t2_a_records_end_of_0_or_with_no_length_or_a_length_out_of_its_form_is_refused_by_name() {
    let mut cb = Vec::new();
    let set = set_change(&mut cb);
    let lock = Lock { name: "job", token: Version::new(1, 5).unwrap() };
    for with_lock in [None, Some(lock)] {
        let good = {
            let mut out = Vec::new();
            put_change_record_more(
                &mut out,
                4,
                &N,
                &set,
                &More { end: Some(Ending { end: 9, length: 1 }), tie: false, lock: with_lock },
            );
            out
        };
        assert!(Reader::new(&good).record(&mut Keys::new()).is_ok());
        // The length cut off: format version 1's form, an end alone.
        let mut cut = good.clone();
        cut.pop();
        cut[0] -= 1;
        // A length of 0, of 2^53 and of 2^64 - 1.
        let with = |length: u64| {
            let mut b = cut.clone();
            let before = b.len();
            put_varint(&mut b, length);
            b[0] += u8::try_from(b.len() - before).unwrap();
            b
        };
        for (bytes, what) in
            [(cut.clone(), "no length"), (with(0), "0"), (with(TTL_MOST + 1), "2^53"), (with(u64::MAX), "2^64 - 1")]
        {
            let mut r = Reader::new(&bytes);
            assert_eq!(r.record(&mut Keys::new()), Err(Refused::BadTtl), "{what}, lock {with_lock:?}");
            assert_eq!(r.rest(), &bytes[..], "a refused read moved the reader");
        }
        // One cut inside a long length is refused so too.
        let mut short = with(TTL_MOST);
        short.pop();
        short[0] -= 1;
        assert_eq!(Reader::new(&short).record(&mut Keys::new()), Err(Refused::BadTtl), "a length cut short");
        // An end of 0 with a length: no stamp makes one, since an end is
        // writer time plus a length of 1 at least.
        let mut zero = Vec::new();
        let end = Ending { end: 0, length: 1 };
        put_change_record_more(&mut zero, 4, &N, &set, &More { end: Some(end), tie: false, lock: with_lock });
        let mut r = Reader::new(&zero);
        assert_eq!(r.record(&mut Keys::new()), Err(Refused::BadTtl), "an end of 0, lock {with_lock:?}");
        assert_eq!(r.rest(), &zero[..], "a refused read moved the reader");
    }
}

#[test]
fn t3_a_journal_segment_of_format_version_1_or_2_and_a_tape_of_1_are_refused() {
    assert_eq!((journal::VERSION, tape::VERSION), (3, 3));
    let h = Header { epoch: 3, member: [7; 16] };
    for (kind, version) in [
        (journal::FILE_KIND, 1u16),
        (journal::FILE_KIND, 2),
        (journal::FILE_KIND, 3),
        (tape::FILE_KIND, 1),
        (tape::FILE_KIND, 3),
    ] {
        let mut b = Vec::new();
        wire::file::put_header(&mut b, kind, version, &h);
        let ok = version == 3;
        if kind == journal::FILE_KIND {
            b.extend_from_slice(&7u64.to_le_bytes());
            b.push(0);
            let got = Reader::new(&b).journal_segment();
            assert_eq!(got.is_ok(), ok, "journal version {version}: {got:?}");
            if !ok {
                assert_eq!(got, Err(journal::Bad::Version));
            }
        } else {
            let got = Reader::new(&b).tape_header();
            assert_eq!(got.is_ok(), ok, "tape version {version}: {got:?}");
            if !ok {
                assert_eq!(got, Err(tape::Bad::Version));
            }
        }
    }
}
