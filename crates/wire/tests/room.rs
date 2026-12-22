//! A room write's bytes (SHAPES 7.5 field 14 with more-flags bit 6;
//! spec/SURFACE.md 5.9, W2).
//!
//! `room.set(rows)` and `room.remove()` written and read back by the
//! strict read, by `put_item` and by the read that encodes again; each
//! form the strict read refuses `BadRoom`, bits 5 and 6 together
//! `BadKind`, a mark `BadMark`; a batch that holds one, first or later,
//! `BadRoom`; and a hand-in's change that is one `BadRoom`, since a
//! handler's room write is an own ask.

use wire::again;
use wire::ask::{self, put_ask_room_write, put_ask_write, put_item, Guard, Item, MORE_OP, MORE_ROOM};
use wire::change::{Step, Type};
use wire::hand::{self, put_hand_in, put_number, Head, Outcome};
use wire::record::{HAS_AT, HAS_MARK, HAS_MORE};
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Refused};

const ROOM: [Step<'static>; 1] = [Step::Text("g1")];

/// The rows of a `room.set`: `{ u1: 1, u2: "x" }`.
fn rows() -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, &Value::Object(vec![("u1".into(), Value::Int(1)), ("u2".into(), Value::Text("x".into()))]));
    out
}

fn set_bytes() -> Vec<u8> {
    let mut w = Vec::new();
    put_ask_room_write(&mut w, Type::Update, &ROOM, &[], None, Some(&rows()), Guard::None);
    w
}

fn remove_bytes() -> Vec<u8> {
    let mut w = Vec::new();
    put_ask_room_write(&mut w, Type::Remove, &ROOM, &[], None, None, Guard::None);
    w
}

fn read(w: &[u8]) -> Result<(), Refused> {
    let mut r = Reader::new(w);
    let got = r.ask_write(&mut Keys::new()).map(|_| ());
    if got.is_err() {
        assert_eq!(r.rest(), w, "a refused read moved the reader");
    }
    got
}

#[test]
fn a_room_set_and_a_room_remove_read_back_by_each_reader() {
    for w in [set_bytes(), remove_bytes()] {
        assert_eq!(w[0] & HAS_MORE, HAS_MORE);
        assert_eq!(w[1], MORE_ROOM, "the more-flags byte follows the kind byte");
        let mut r = Reader::new(&w);
        let got = r.ask_write(&mut Keys::new()).unwrap();
        assert!(r.is_done());
        assert!(got.room);
        assert_eq!((got.op, got.marked, got.guard), (None, false, Guard::None));
        assert_eq!(got.change.rows().collect::<Vec<_>>(), ROOM);
        assert_eq!(got.change.path().left(), 0);
        // `put_item` writes the same bytes again.
        let mut back = Vec::new();
        put_item(&mut back, &Item::Write(got));
        assert_eq!(back, w);
    }
    // A plain write is no room's.
    let mut plain = Vec::new();
    put_ask_write(&mut plain, Type::Update, &ROOM, &[], None, Some(&rows()), Guard::None);
    assert!(!Reader::new(&plain).ask_write(&mut Keys::new()).unwrap().room);
}

#[test]
fn the_strict_read_refuses_a_room_write_out_of_its_one_form() {
    let r = rows();
    let one = |ty: Type,
               rows_: &[Step<'_>],
               path: &[Step<'_>],
               at: Option<Step<'_>>,
               value: Option<&[u8]>,
               guard: Guard<'_>| {
        let mut w = Vec::new();
        put_ask_room_write(&mut w, ty, rows_, path, at, value, guard);
        read(&w)
    };
    let two = [Step::Text("g1"), Step::Text("u1")];
    assert_eq!(one(Type::Update, &two, &[], None, Some(&r), Guard::None), Err(Refused::BadRoom), "a row's key");
    assert_eq!(one(Type::Remove, &two, &[], None, None, Guard::None), Err(Refused::BadRoom), "a row's key");
    // A row key with no step is no key at all, for any write.
    assert_eq!(one(Type::Remove, &[], &[], None, None, Guard::None), Err(Refused::EmptyKey));
    assert_eq!(
        one(Type::Update, &ROOM, &[Step::Text("a")], None, Some(&r), Guard::None),
        Err(Refused::BadRoom),
        "a path"
    );
    assert_eq!(one(Type::Remove, &ROOM, &[Step::Text("a")], None, None, Guard::None), Err(Refused::BadRoom), "a path");
    assert_eq!(
        one(Type::Update, &ROOM, &[], Some(Step::Number(0)), Some(&r), Guard::None),
        Err(Refused::BadRoom),
        "at"
    );
    assert_eq!(one(Type::Insert, &ROOM, &[], None, Some(&r), Guard::None), Err(Refused::BadRoom), "an insert");
    for v in [Value::Int(1), Value::Array(vec![Value::Int(1)]), Value::Null, Value::Text("x".into())] {
        let mut b = Vec::new();
        put_value(&mut b, &v);
        assert_eq!(one(Type::Update, &ROOM, &[], None, Some(&b), Guard::None), Err(Refused::BadRoom), "{v:?}");
    }
    let mut empty = Vec::new();
    put_value(&mut empty, &Value::Object(vec![]));
    assert_eq!(
        one(Type::Update, &ROOM, &[], None, Some(&empty), Guard::None),
        Ok(()),
        "room.set({{}}) empties the room"
    );
    for g in [Guard::Absent, Guard::Present, Guard::Version(wire::Version::ZERO), Guard::Expired] {
        assert_eq!(one(Type::Update, &ROOM, &[], None, Some(&r), g), Err(Refused::BadRoom), "{g:?}");
        assert_eq!(one(Type::Remove, &ROOM, &[], None, None, g), Err(Refused::BadRoom), "{g:?}");
    }
    // Bits 5 and 6 together, or bit 6 with another: BadKind.
    for more in [MORE_OP | MORE_ROOM, MORE_ROOM | 1, MORE_ROOM | 0x80] {
        let mut w = set_bytes();
        w[1] = more;
        assert_eq!(read(&w), Err(Refused::BadKind), "more flags {more:#x}");
    }
    // A mark on a room write (`srchi-marks.15`), on a set and a remove.
    for mut w in [set_bytes(), remove_bytes()] {
        w[0] |= HAS_MARK;
        assert_eq!(read(&w), Err(Refused::BadMark));
    }
    // `at` is refused before the change is read.
    let mut w = set_bytes();
    w[0] |= HAS_AT;
    assert_eq!(read(&w), Err(Refused::BadRoom));
}

/// An ask's body of count `count` whose items' bytes are `items`.
fn ask_of(count: u8, items: &[&[u8]]) -> Vec<u8> {
    let mut b = vec![3, 1];
    b.extend_from_slice(&[7; 16]);
    b.extend_from_slice(&[9, 0, 0, 0, 0, 0, 0, 0]);
    b.extend_from_slice(&[4, 2, 0, 7, 0x88, 0x27, 3, 0, 0, 0, count]);
    for i in items {
        b.extend_from_slice(i);
    }
    b
}

#[test]
fn a_batch_takes_no_room_write_and_the_read_that_encodes_again_keeps_one() {
    let mut plain = Vec::new();
    put_ask_write(&mut plain, Type::Update, &ROOM, &[], None, Some(&rows()), Guard::None);
    let read_ask = |b: &[u8]| ask::ask(0, b, &mut Keys::new()).map(|a| a.count);
    assert_eq!(read_ask(&ask_of(1, &[&set_bytes()])), Ok(1));
    assert_eq!(read_ask(&ask_of(1, &[&remove_bytes()])), Ok(1));
    assert_eq!(read_ask(&ask_of(2, &[&set_bytes(), &plain])), Err(Refused::BadRoom), "first");
    assert_eq!(read_ask(&ask_of(2, &[&plain, &remove_bytes()])), Err(Refused::BadRoom), "later");
    // The read that encodes again writes a legal room write as it stands,
    // and leaves a room write's form to the strict read.
    for w in [set_bytes(), remove_bytes()] {
        let body = ask_of(1, &[&w]);
        let mut out = Vec::new();
        again::ask(0, &body, &mut out).unwrap();
        assert_eq!(out, body);
    }
    let body = ask_of(2, &[&set_bytes(), &plain]);
    let mut out = Vec::new();
    again::ask(0, &body, &mut out).unwrap();
    assert_eq!(out, body);
    let mut bits = set_bytes();
    bits[1] = MORE_OP | MORE_ROOM;
    assert_eq!(again::ask(0, &ask_of(1, &[&bits]), &mut out), Err(Refused::BadKind));
}

#[test]
fn a_hand_in_carries_no_room_write() {
    let head = Head { resource: [0; 16], group: 1, link: 7, ask: 3 };
    for w in [set_bytes(), remove_bytes()] {
        let mut h = Vec::new();
        put_hand_in(&mut h, &head, Outcome::Goes, 1);
        put_number(&mut h, 1);
        h.extend_from_slice(&w);
        assert_eq!(hand::read(&h, &mut Keys::new()).map(|_| ()), Err(Refused::BadRoom));
    }
}
