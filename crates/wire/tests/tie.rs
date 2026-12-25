//! A row tied to a session in bytes (spec/SURFACE.md 5.17; SHAPES 5.2
//! field 3 bit 1, 7.5 field 14).
//!
//! I1: an ask's tied write alone and with a ttl, an op or both, and a
//! batch's tied items, read back field for field and written again as they
//! were read. I2: each form the reads refuse, by name: a tie on a remove,
//! an insert, `at` or a marked write, with a room write, on a touch, in
//! stream 0 or of a stream with bit 63, first or later in a batch, and in
//! a hand-in. I3: a tied record, alone, with an end and with a lock,
//! written and read back (`tests/record.rs` holds its refusals).

use wire::ask::{
    self, begin_ask, put_ask_more_write, put_ask_tied_write, put_item, AskHead, AskKind, Guard, Item, Write, MORE_TIE,
};
use wire::change::{Step, Type};
use wire::frame::end_message;
use wire::hand::{self, put_hand_in, put_number, Head, Outcome};
use wire::op::Op;
use wire::record::{put_change_record_more, put_set_record_more, Ending, Lock, More, Numbers, MARK_STREAM};
use wire::value::{put_value, Value, UNDEFINED};
use wire::{Keys, Reader, Refused, Version};

const U1: [Step<'static>; 1] = [Step::Text("u1")];
const X: [Step<'static>; 1] = [Step::Text("x")];

fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

/// One tied write's bytes, with no mark and no `at`.
fn tied(ty: Type, path: &[Step<'_>], value: Option<&[u8]>, ttl: u64, op: Option<Op<'_>>) -> Vec<u8> {
    let mut out = Vec::new();
    put_ask_tied_write(&mut out, false, ty, &U1, path, None, value, Guard::None, ttl, op);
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

fn head(count: u64, stream: u64) -> AskHead<'static> {
    AskHead {
        ask: 3,
        kind: AskKind::Write,
        resource: [7; 16],
        check: None,
        stream,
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

/// A whole `ASK` of `items` in `stream`; gives the message's flags and
/// body.
fn whole(items: &[Vec<u8>], stream: u64) -> (u8, Vec<u8>) {
    let mut m = Vec::new();
    let at = begin_ask(&mut m, &head(u64::try_from(items.len()).unwrap(), stream));
    for i in items {
        m.extend_from_slice(i);
    }
    end_message(&mut m, at, 0).unwrap();
    let msg = Reader::new(&m).message().unwrap();
    (msg.flags, msg.body.to_vec())
}

#[test]
fn i1_a_tie_reads_back_field_for_field() {
    let one = enc(&Value::Int(1));
    // Alone, with a ttl, with an op, and with both: the four legal bytes.
    for (ttl, op, more) in [(0, None, 0x02), (1000, None, 0x03), (0, Some(Op::Add), 0x22), (300, Some(Op::Max), 0x23)] {
        let b = tied(Type::Update, &[], Some(&one), ttl, op);
        assert_eq!((b[0], b[1]), (0x80, more), "bit 7, then the more-flags byte");
        let w = read(&b).unwrap();
        assert_eq!((w.tie, w.ttl, w.op, w.room, w.marked), (true, ttl, op, false, false));
        // Written again as it was read.
        let mut again = Vec::new();
        put_item(&mut again, &Item::Write(w));
        assert_eq!(again, b);
        // The same write without the tie is the ttl's and op's bytes.
        let mut plain = Vec::new();
        put_ask_more_write(&mut plain, false, Type::Update, &U1, &[], None, Some(&one), Guard::None, ttl, op);
        assert!(!read(&plain).unwrap().tie);
        let plain_more = if plain[0] & 0x80 == 0 { 0 } else { plain[1] };
        assert_eq!(plain_more | MORE_TIE, more);
    }
    // A field write may carry one: the leader refuses it `field-ttl`.
    let field = tied(Type::Update, &X, Some(&one), 0, None);
    let w = read(&field).unwrap();
    assert!(w.tie && w.change.path().left() == 1);
    // In an ask of a session's stream, and as each item of a batch.
    let a = tied(Type::Update, &[], Some(&one), 0, None);
    let b = tied(Type::Update, &[], Some(&one), 1000, None);
    let mut plain = Vec::new();
    put_ask_more_write(&mut plain, false, Type::Update, &U1, &[], None, Some(&one), Guard::None, 0, None);
    let all = [vec![a.clone()], vec![a.clone(), plain.clone(), b.clone()], vec![plain.clone(), b.clone()]];
    for items in all.into_iter().chain([vec![plain.clone()], vec![plain.clone(), plain.clone()]]) {
        let (flags, body) = whole(&items, 9);
        let got = ask::ask(flags, &body, &mut Keys::new()).unwrap();
        let Some(Item::Write(first)) = got.item else { panic!("a write") };
        let ties: Vec<bool> = core::iter::once(first).chain(first.more().map(Result::unwrap)).map(|w| w.tie).collect();
        let want: Vec<bool> = items.iter().map(|i| i[0] & 0x80 != 0 && i[1] & MORE_TIE != 0).collect();
        assert_eq!(ties, want);
        // The door's one look: whether any write of the ask is tied.
        assert_eq!(got.tied, want.contains(&true), "{want:?}");
        // A forward writes the ask's items again as they were read.
        let mut again = Vec::new();
        put_item(&mut again, &Item::Write(first));
        assert_eq!(again, items.concat());
    }
}

#[test]
fn i2_a_tie_out_of_its_one_form_is_refused_by_name() {
    let one = enc(&Value::Int(1));
    // On a remove, an insert and an update with `at`: no row to tie.
    assert_eq!(refused(&tied(Type::Remove, &[], None, 0, None)), Refused::BadKind);
    let mut b = Vec::new();
    put_ask_tied_write(&mut b, false, Type::Insert, &U1, &[], Some(Step::Number(0)), Some(&one), Guard::None, 0, None);
    assert_eq!(refused(&b), Refused::BadKind, "an insert");
    let mut b = Vec::new();
    put_ask_tied_write(&mut b, false, Type::Update, &U1, &[], Some(Step::Number(2)), Some(&one), Guard::None, 0, None);
    assert_eq!(refused(&b), Refused::BadKind, "at");
    // With a ttl or an op, that one's refusal, as without the tie.
    assert_eq!(refused(&tied(Type::Remove, &[], None, 1000, None)), Refused::BadTtl);
    assert_eq!(refused(&tied(Type::Remove, &[], None, 0, Some(Op::Add))), Refused::BadOp);
    // A marked write: its stream is a deriver reader's.
    let mut b = Vec::new();
    put_ask_tied_write(&mut b, true, Type::Update, &U1, &[], None, Some(&one), Guard::None, 0, None);
    assert_eq!(refused(&b), Refused::BadKind, "marked");
    // With a room write, 0x42, and every byte with bit 1 past the four.
    let legal = [0x02u8, 0x03, 0x22, 0x23];
    for more in (2..=127u8).filter(|m| m & MORE_TIE != 0 && !legal.contains(m)) {
        let mut b = tied(Type::Update, &[], Some(&one), 0, None);
        b[1] = more;
        assert_eq!(refused(&b), Refused::BadKind, "more flags {more:#x}");
    }
    // A touch has one form, and a tie is not in it.
    assert_eq!(refused(&tied(Type::Update, &[], Some(&[UNDEFINED]), 1000, Some(Op::Touch))), Refused::BadOp);
    assert_eq!(refused(&tied(Type::Update, &[], Some(&[UNDEFINED]), 0, Some(Op::Touch))), Refused::BadOp);
    // In stream 0 and of a stream with bit 63, alone or later in a batch:
    // no lease binds them. Bit 63 is refused so before the mark's check.
    let a = tied(Type::Update, &[], Some(&one), 0, None);
    let mut plain = Vec::new();
    put_ask_more_write(&mut plain, false, Type::Update, &U1, &[], None, Some(&one), Guard::None, 0, None);
    for stream in [0, MARK_STREAM | 9] {
        for items in [vec![a.clone()], vec![a.clone(), plain.clone()], vec![plain.clone(), a.clone()]] {
            let (flags, body) = whole(&items, stream);
            let got = ask::ask(flags, &body, &mut Keys::new()).map(|_| ());
            let want = if stream == 0 || items[0] == a { Refused::BadKind } else { Refused::BadMark };
            assert_eq!(got, Err(want), "stream {stream:#x}, {} items", items.len());
        }
    }
    // The same asks with no tie read in stream 0, and a tie in any other
    // stream with bit 63 clear.
    let (flags, body) = whole(&[plain.clone()], 0);
    assert!(ask::ask(flags, &body, &mut Keys::new()).is_ok());
    let (flags, body) = whole(core::slice::from_ref(&a), (1 << 63) - 1);
    assert!(ask::ask(flags, &body, &mut Keys::new()).is_ok());
    // A hand-in's change is in stream 0.
    let h = Head { resource: [0; 16], group: 1, link: 7, ask: 3 };
    let mut b = Vec::new();
    put_hand_in(&mut b, &h, Outcome::Goes, 1);
    put_number(&mut b, 1);
    b.extend_from_slice(&a);
    assert_eq!(hand::read(&b, &mut Keys::new()).map(|_| ()), Err(Refused::BadKind));
}

#[test]
fn i3_a_tied_record_is_bit_1_with_no_field() {
    let n = Numbers { stream: 9, number: 7, floor: 7 };
    let change_b = {
        let mut b = Vec::new();
        wire::change::put_change(&mut b, &U1, &[], None, Some(&enc(&Value::Int(5))));
        b
    };
    let change = Reader::new(&change_b).change(Type::Update, false, &mut Keys::new()).unwrap();
    let lock = Lock { name: "job", token: Version::new(1, 5).unwrap() };
    let e = Some(Ending { end: 1000, length: 30 });
    for (end, lock, flags) in [(None, None, 0x02), (e, None, 0x03), (e, Some(lock), 0x07)] {
        let more = More { end, tie: true, lock };
        assert_eq!(more.flags(), flags);
        let without = More { tie: false, ..more };
        let mut out = Vec::new();
        put_change_record_more(&mut out, 4, &n, &change, &more);
        let mut plain = Vec::new();
        put_change_record_more(&mut plain, 4, &n, &change, &without);
        // The tie adds its bit, and the more-flags byte only where it
        // alone is set.
        assert_eq!(out.len(), plain.len() + usize::from(without.is_empty()));
        let rec = Reader::new(&out).record(&mut Keys::new()).unwrap();
        assert_eq!((rec.tied(), rec.ending(), rec.lock()), (true, end, lock));
        assert!(!Reader::new(&plain).record(&mut Keys::new()).unwrap().tied());
        // An op's result, a touch or a merge's row: a set of a value.
        let mut out = Vec::new();
        put_set_record_more(&mut out, 4, &n, &change, &enc(&Value::Int(6)), &more);
        assert!(Reader::new(&out).record(&mut Keys::new()).unwrap().tied());
    }
}
