//! The writers into a batch's buffer allocate nothing beyond the buffer
//! they are given, and the strict reads allocate nothing at all: they work
//! in place.
//!
//! The crate forbids `unsafe`, in its tests too, so no counting allocator
//! can watch the calls. Two checks stand in for one:
//! - in every file the writers and the reads run through, a `Vec` is named
//!   only as the buffer a caller gives, `&mut Vec<u8>`, or in the one `use`
//!   line, and no other word that makes a heap block appears. So no code
//!   there can allocate but by growing that buffer;
//! - given a buffer with room, the writers keep its block: its place in
//!   memory and its capacity stay the same.

use std::fs;
use std::path::Path;

use wire::batch::{self, Head};
use wire::change::{put_change, put_steps, Step, Type};
use wire::record::{put_change_record, put_outcome_record, Body, Numbers, Outcome};
use wire::Reader;

/// The files the writers and reads of changes, records, batches and asks run
/// through.
const FILES: &[&str] =
    &["num.rs", "text.rs", "crc.rs", "version.rs", "slot.rs", "change.rs", "record.rs", "batch.rs", "ask.rs"];

/// Words that make or may make a heap block of their own.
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
];

#[test]
fn a_vec_is_named_only_as_the_buffer_a_caller_gives() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for file in FILES {
        let text = fs::read_to_string(src.join(file)).unwrap();
        for (n, line) in text.lines().enumerate() {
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
}

const N: Numbers = Numbers { stream: u64::MAX, number: 1 << 40, floor: 300 };

#[test]
fn the_record_writers_keep_the_buffer_s_block() {
    let mut change = Vec::new();
    put_change(&mut change, &[Step::Text("eu"), Step::Text("u1")], &[Step::Text("a")], None, Some(&[0x05, 0x02]));
    let c = Reader::new(&change).change(Type::Update, false).unwrap();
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
    while let Ok(rec) = r.record() {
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
    let c = Reader::new(&change).change(Type::Update, false).unwrap();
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
    let b = batch::read(&buf).unwrap();
    assert_eq!(b.records().count(), 50);
    // The read's parts are slices of the entry, not copies.
    assert!(buf.as_ptr_range().contains(&b.records_bytes().as_ptr()));
}
