//! The writers into a batch's buffer allocate nothing beyond the buffer
//! they are given, and the strict reads allocate nothing beyond the room
//! for keys they are given ([`Keys`]): they work in place, and a room kept
//! between reads keeps its block, so a read once warm makes no heap call,
//! however many keys an object holds.
//!
//! The crate forbids `unsafe`, in its tests too, so no counting allocator
//! can watch the calls. Two checks stand in for one:
//! - in every file the writers and the reads run through, a `Vec` is named
//!   only as the buffer a caller gives, `&mut Vec<u8>`, or in the one `use`
//!   line, and no other word that makes a heap block appears. So no code
//!   there can allocate but by growing that buffer. In `value.rs` a few
//!   items are left out, each named in [`LEFT_OUT`] with its reason: the
//!   room for keys, whose block is the caller's as the buffer is, and what
//!   no writer and no read here runs;
//! - given a buffer with room, the writers keep its block: its place in
//!   memory and its capacity stay the same. Given a warm room, the reads
//!   keep its capacity; the room never gives its block back, so a heap call
//!   by it would show as a larger capacity.

use std::fs;
use std::path::Path;

use wire::ask::{put_ask_write, Guard};
use wire::batch::{self, Head};
use wire::change::{put_change, put_steps, Step, Type};
use wire::record::{put_change_record, put_outcome_record, Body, Numbers, Outcome};
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Refused};

/// The files the writers and reads of values, changes, records, batches and
/// asks run through, and the edits an apply runs, which walk a change's
/// path in place.
const FILES: &[&str] = &[
    "num.rs",
    "edit.rs",
    "text.rs",
    "crc.rs",
    "version.rs",
    "slot.rs",
    "value.rs",
    "change.rs",
    "record.rs",
    "batch.rs",
    "ask.rs",
];

/// The items of a file the scan leaves out, by the line that starts each,
/// and why.
const LEFT_OUT: &[(&str, &str, &str)] = &[
    ("edit.rs", "const INHERITED: [&[u8]; 12] = [", "names as bytes: `toString` is a name here, not a type"),
    ("value.rs", "use alloc::string::String;", "the tree's text, below"),
    ("value.rs", "pub enum Value {", "a value as a tree, which no strict read makes; `value_tree` makes one"),
    ("value.rs", "fn tree(r: &mut Reader<'_>) -> Result<Value, Refused> {", "makes the tree"),
    ("value.rs", "pub struct Keys {", "the room for keys: the caller's, as the buffer is"),
    ("value.rs", "impl Keys {", "the room's own pushes, which grow only the room"),
    (
        "value.rs",
        "fn same_object(a: &mut Reader<'_>, b: &mut Reader<'_>, around: u32) -> bool {",
        "`equals` past 16 keys sorts a list of its own; no read or writer calls it",
    ),
];

/// Words that make or may make a heap block of their own. The stable sorts
/// make a buffer; `sort_unstable` sorts in place.
const MAKES: &[&str] = &[
    "vec!",
    "Vec::new",
    "with_capacity",
    "Box",
    "String",
    "collect",
    "to_vec",
    "to_owned",
    "to_string",
    "format!",
    "BTreeMap",
    "BTreeSet",
    "VecDeque",
    "Rc",
    "Arc",
    "clone",
    ".sort(",
    "sort_by(",
    "sort_by_key(",
    "sort_by_cached_key(",
];

/// Whether `line` starts an item of a file: at the line's start, an item's
/// keyword, or the end of one.
fn starts_item(line: &str) -> bool {
    let heads = ["pub ", "pub(crate) ", "fn ", "struct ", "enum ", "impl", "const ", "use ", "}"];
    heads.iter().any(|h| line.starts_with(h))
}

#[test]
fn a_vec_is_named_only_as_the_buffer_a_caller_gives() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut left_out = 0;
    for file in FILES {
        let text = fs::read_to_string(src.join(file)).unwrap();
        let mut skip = false;
        for (n, line) in text.lines().enumerate() {
            if starts_item(line) {
                skip = LEFT_OUT.iter().any(|&(f, head, _)| f == *file && line == head);
                left_out += usize::from(skip);
            }
            if skip {
                continue;
            }
            // The code before a comment; these files hold no `//` in a
            // string.
            let code = line.split("//").next().unwrap();
            let at = format!("{file}:{}", n + 1);
            for word in MAKES {
                assert!(!code.contains(word), "{at}: `{word}` may allocate: {line}");
            }
            if code.trim() == "use alloc::vec::Vec;" {
                continue;
            }
            let named = code.matches("Vec").count();
            let given = code.matches("&mut Vec<u8>").count();
            assert_eq!(named, given, "{at}: a `Vec` that is not the buffer a caller gives: {line}");
        }
    }
    // Every item left out is there to be left out, so a renamed one is
    // scanned, not passed over.
    assert_eq!(left_out, LEFT_OUT.len());
}

const N: Numbers = Numbers { stream: u64::MAX, number: 1 << 40, floor: 300 };

#[test]
fn the_record_writers_keep_the_buffer_s_block() {
    let mut change = Vec::new();
    put_change(&mut change, &[Step::Text("eu"), Step::Text("u1")], &[Step::Text("a")], None, Some(&[0x05, 0x02]));
    let c = Reader::new(&change).change(Type::Update, false, &mut Keys::new()).unwrap();
    let mut rows = Vec::new();
    put_steps(&mut rows, &[Step::Text("eu"), Step::Text("u1")]);
    let row = Reader::new(&rows).steps().unwrap();
    let mut buf: Vec<u8> = Vec::with_capacity(4096);
    let (place, room) = (buf.as_ptr(), buf.capacity());
    for seq in 0..20 {
        put_change_record(&mut buf, seq, &N, &c);
        put_outcome_record(&mut buf, seq, &N, &row, Outcome::Refusal(50));
        put_outcome_record(&mut buf, seq, &N, &c.rows(), Outcome::Nothing);
    }
    assert!(buf.len() > 1_000);
    assert_eq!((buf.as_ptr(), buf.capacity()), (place, room));
    // And the reads give back every record, in place.
    let mut r = Reader::new(&buf);
    let mut changes = 0;
    while let Ok(rec) = r.record(&mut Keys::new()) {
        if let Body::Change { change, .. } = rec.body {
            // A read part is a slice of the bytes read, not a copy.
            assert!(buf.as_ptr_range().contains(&change.bytes().as_ptr()));
            changes += 1;
        }
    }
    assert!(r.is_done());
    assert_eq!(changes, 20);
}

#[test]
fn a_batch_begun_filled_and_sealed_keeps_the_buffer_s_block() {
    let mut change = Vec::new();
    put_change(&mut change, &[Step::Text("u1")], &[], None, Some(&[0x01]));
    let c = Reader::new(&change).change(Type::Update, false, &mut Keys::new()).unwrap();
    // A buffer that held a batch before: opening it again keeps its block.
    let mut buf: Vec<u8> = Vec::with_capacity(4096);
    buf.extend_from_slice(&[7; 300]);
    let (place, room) = (buf.as_ptr(), buf.capacity());
    let head = Head { resource: [0; 16], group: 0, term: 1, base: 0, time: 0 };
    for _ in 0..3 {
        batch::begin(&mut buf);
        for seq in 0..50 {
            put_change_record(&mut buf, seq, &N, &c);
        }
        batch::seal(&mut buf, &head, 50).unwrap();
    }
    assert_eq!((buf.as_ptr(), buf.capacity()), (place, room));
    let b = batch::read(&buf, &mut Keys::new()).unwrap();
    assert_eq!(b.records().count(), 50);
    // The read's parts are slices of the entry, not copies.
    assert!(buf.as_ptr_range().contains(&b.records_bytes().as_ptr()));
}

/// The bytes of a value.
fn enc(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

/// An object of `n` keys `k0`, `k1`, ..., each holding `inner`.
fn wide(n: u32, inner: &Value) -> Value {
    Value::Object((0..n).map(|i| (format!("k{i}"), inner.clone())).collect())
}

#[test]
fn a_new_room_takes_no_block_for_sixteen_keys() {
    let mut keys = Keys::new();
    let v = enc(&wide(16, &wide(16, &Value::Null)));
    assert!(Reader::new(&v).value(&mut keys).is_ok());
    assert_eq!(keys.capacity(), 0);
}

#[test]
fn a_warm_room_keeps_its_block_for_objects_of_any_width() {
    let shapes = [
        wide(17, &Value::Null),
        wide(40, &Value::Int(1)),
        wide(300, &Value::Null),
        // Wide at two levels: the inner objects keep their keys after the
        // outer one's, and give the room back as each ends.
        wide(20, &wide(30, &Value::Int(1))),
    ];
    for shape in &shapes {
        let v = enc(shape);
        // The value at a key, alone and as the operand of an `equals`
        // guard; in a record; in a batch of 8 records.
        let mut change = Vec::new();
        put_change(&mut change, &[Step::Text("u1")], &[Step::Text("a")], None, Some(&v));
        let mut ask = Vec::new();
        put_ask_write(
            &mut ask,
            Type::Update,
            &[Step::Text("u1")],
            &[Step::Text("a")],
            None,
            Some(&v),
            Guard::Equals(&v),
        );
        let mut keys = Keys::new();
        let c = Reader::new(&change).change(Type::Update, false, &mut keys).unwrap();
        let mut record = Vec::new();
        put_change_record(&mut record, 1, &N, &c);
        let mut entry = Vec::new();
        batch::begin(&mut entry);
        for seq in 0..8 {
            put_change_record(&mut entry, seq, &N, &c);
        }
        let head = Head { resource: [0; 16], group: 0, term: 1, base: 0, time: 0 };
        batch::seal(&mut entry, &head, 8).unwrap();
        // A value that names a key twice, past the first 16: refused, and
        // the keys it left in the room are cleared by the next read.
        let mut twice = shape.clone();
        if let Value::Object(fields) = &mut twice {
            let first = fields[0].0.clone();
            fields.last_mut().unwrap().0 = first;
        }
        let twice = enc(&twice);
        let read_all = |keys: &mut Keys| {
            assert_eq!(Reader::new(&v).value(keys), Ok(&v[..]));
            assert!(Reader::new(&change).change(Type::Update, false, keys).is_ok());
            assert!(Reader::new(&record).record(keys).is_ok());
            assert_eq!(batch::read(&entry, keys).unwrap().count(), 8);
            assert!(Reader::new(&ask).ask_write(keys).is_ok());
            assert_eq!(Reader::new(&twice).value(keys), Err(Refused::DuplicateKey));
        };
        read_all(&mut keys);
        let room = keys.capacity();
        assert!(room > 0);
        for _ in 0..3 {
            read_all(&mut keys);
            assert_eq!(keys.capacity(), room);
        }
    }
}
