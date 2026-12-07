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
//!   there can allocate but by growing that buffer. A few items are left
//!   out, each named in [`LEFT_OUT`] with its reason: the room for keys'
//!   type and its maker, whose block is the caller's as the buffer is, and
//!   what no writer and no read here runs. An item is left out from the
//!   line that starts it to the bracket that closes it, at any depth, so
//!   leaving out one method leaves the rest of its `impl` scanned: the
//!   room's push and its sort included;
//! - given a buffer with room, the writers keep its block: its place in
//!   memory and its capacity stay the same. Given a warm room, the reads
//!   keep its capacity; the room never gives its block back, so a heap call
//!   by it would show as a larger capacity.

use std::fs;
use std::path::Path;

use wire::answer::{self, put_answer, Answer};
use wire::ask::{self, begin_ask, put_ask_write, AskHead, AskKind, Check, Guard, NO_PATH};
use wire::batch::{self, Head};
use wire::change::{put_change, put_steps, Step, Type};
use wire::crc::crc32;
use wire::flow::{self, begin_delta, begin_snap, end_snap, put_end, put_row, put_run, put_sub};
use wire::frame::{self, Splice};
use wire::hand::{self, put_hand_in, put_number};
use wire::link::{self, put_hello, put_ping, Hello, Ping, Role};
use wire::num::len64;
use wire::record::{put_change_record, put_mark_record, put_outcome_record, Body, Numbers, Outcome};
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Refused, Version};

/// The files the writers and reads of values, changes, records, batches,
/// asks, hand-ins and the link messages run through, frames and cursors
/// included, and the edits an apply runs, which walk a change's path in
/// place.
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
    "frame.rs",
    "cursor.rs",
    "link.rs",
    "answer.rs",
    "flow.rs",
    "hand.rs",
];

/// The items of a file the scan leaves out, by the line that starts each
/// (its indent aside), and why.
const LEFT_OUT: &[(&str, &str, &str)] = &[
    ("edit.rs", "const INHERITED: [&[u8]; 12] = [", "names as bytes: `toString` is a name here, not a type"),
    ("value.rs", "use alloc::string::String;", "the tree's text, below"),
    ("value.rs", "pub enum Value {", "a value as a tree, which no strict read makes; `value_tree` makes one"),
    ("value.rs", "fn tree(r: &mut Reader<'_>) -> Result<Value, Refused> {", "makes the tree"),
    (
        "value.rs",
        "pub fn value_tree(&mut self) -> Result<Value, Refused> {",
        "reads a value as a tree, with a room of its own; no strict read and no walk calls it",
    ),
    ("value.rs", "pub struct Keys {", "the room for keys: the caller's, as the buffer is"),
    ("value.rs", "pub const fn new() -> Self {", "an empty room: `Vec::new` takes no block"),
    (
        "value.rs",
        "fn same_object(a: &mut Reader<'_>, b: &mut Reader<'_>, around: u32) -> bool {",
        "`equals` past 16 keys sorts a list of its own; no read or writer calls it",
    ),
];

/// Words that make or may make a heap block of their own. The stable sorts
/// make a buffer; `sort_unstable` sorts in place. A room for keys made
/// inside a read takes a block once a wide object fills it, and no caller
/// could keep it warm: so the room is always the caller's, and a walk by
/// structure, such as a hand-in's over its changes, has none.
const MAKES: &[&str] = &[
    "Keys::new",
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
    "concat",
    "join",
    "repeat",
    "to_lowercase",
    "to_uppercase",
    "into_boxed_slice",
    ".sort(",
    "sort_by(",
    "sort_by_key(",
    "sort_by_cached_key(",
];

/// How much deeper in brackets the code of a line leaves the file: each
/// `{`, `[` or `(` opens one and each `}`, `]` or `)` closes one.
fn depth_change(code: &str) -> i64 {
    code.chars()
        .map(|c| match c {
            '{' | '[' | '(' => 1,
            '}' | ']' | ')' => -1,
            _ => 0,
        })
        .sum()
}

/// Whether the code of a line holds a bracket inside a string or a
/// character, which would throw the count of depth off.
fn bracket_quoted(code: &str) -> bool {
    let brackets = |t: &str| t.contains(['{', '}', '[', ']', '(', ')']);
    let in_string = code.split('"').skip(1).step_by(2).any(brackets);
    let in_char = ["'{'", "'}'", "'['", "']'", "'('", "')'"].iter().any(|c| code.contains(c));
    in_string || in_char
}

#[test]
fn a_vec_is_named_only_as_the_buffer_a_caller_gives() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut left_out = 0;
    for file in FILES {
        let text = fs::read_to_string(src.join(file)).unwrap();
        // The depth in brackets before each line, and while an item is
        // left out, the depth it started at.
        let mut depth = 0i64;
        let mut skip: Option<i64> = None;
        for (n, line) in text.lines().enumerate() {
            // The code before a comment; these files hold no `//` in a
            // string.
            let code = line.split("//").next().unwrap();
            let at = format!("{file}:{}", n + 1);
            assert!(!bracket_quoted(code), "{at}: a bracket in a string or a character: {line}");
            if skip.is_none() && LEFT_OUT.iter().any(|&(f, head, _)| f == *file && line.trim() == head) {
                skip = Some(depth);
                left_out += 1;
            }
            depth += depth_change(code);
            if let Some(start) = skip {
                // The item ends on the line that brings the depth back.
                if depth <= start {
                    skip = None;
                }
                continue;
            }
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
        // The brackets balance, so no item left out ran past its end.
        assert_eq!((depth, skip), (0, None), "{file}: the brackets do not balance");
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
        // A deriver's bare mark: `N`'s stream has bit 63 set.
        put_mark_record(&mut buf, seq, &N, 9);
    }
    assert!(buf.len() > 1_000);
    assert_eq!((buf.as_ptr(), buf.capacity()), (place, room));
    // And the reads give back every record, in place.
    let mut r = Reader::new(&buf);
    let (mut changes, mut marks) = (0, 0);
    while let Ok(rec) = r.record(&mut Keys::new()) {
        match rec.body {
            Body::Change { change, .. } => {
                // A read part is a slice of the bytes read, not a copy.
                assert!(buf.as_ptr_range().contains(&change.bytes().as_ptr()));
                changes += 1;
            }
            Body::Mark { slot: 9, .. } => marks += 1,
            _ => {}
        }
    }
    assert!(r.is_done());
    assert_eq!((changes, marks), (20, 20));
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

#[test]
fn a_frame_begun_and_sealed_around_a_part_keeps_the_buffer_s_block() {
    let part = [2; 10];
    // A buffer that held a frame before: opening it again keeps its block.
    let mut buf: Vec<u8> = Vec::with_capacity(4096);
    buf.extend_from_slice(&[7; 300]);
    let (place, room) = (buf.as_ptr(), buf.capacity());
    for _ in 0..3 {
        frame::begin(&mut buf);
        for _ in 0..20 {
            let at = frame::begin_message(&mut buf, frame::SNAP, 0);
            buf.extend_from_slice(&[1; 40]);
            frame::end_message(&mut buf, at, 0).unwrap();
        }
        let at = frame::begin_message(&mut buf, frame::DELTA, 0);
        let gap = len64(&buf);
        frame::end_message(&mut buf, at, len64(&part)).unwrap();
        frame::seal(&mut buf, 1, &[Splice { at: gap, len: 10, crc: crc32(&part) }]).unwrap();
    }
    assert_eq!((buf.as_ptr(), buf.capacity()), (place, room));
    // The read's parts are slices of the frame, not copies.
    buf.extend_from_slice(&part);
    let f = frame::read(&buf, frame::CAP).unwrap();
    assert_eq!(f.messages().count(), 21);
    assert!(f.messages().all(|m| buf.as_ptr_range().contains(&m.body.as_ptr())));
}

#[test]
fn the_link_message_writers_keep_the_buffer_s_block_and_the_reads_a_warm_room() {
    let v = enc(&wide(40, &Value::Int(1)));
    let mut change = Vec::new();
    put_change(&mut change, &[Step::Text("u1")], &[Step::Text("a")], None, Some(&v));
    let c = Reader::new(&change).change(Type::Update, false, &mut Keys::new()).unwrap();
    let mut records = Vec::new();
    for seq in 0..4 {
        put_change_record(&mut records, seq, &N, &c);
    }
    let mut key = Vec::new();
    put_steps(&mut key, &[Step::Text("u1")]);
    let at = [(3, Version::new(0, 7).unwrap()), (9, Version::new(1, 2).unwrap())];
    let head = AskHead {
        ask: 3,
        kind: AskKind::Write,
        resource: [7; 16],
        check: Some(Check { name: "orders", version: 1, incarnation: 0 }),
        stream: 9,
        number: 4,
        floor: 2,
        copy: 0,
        time_left: 5000,
        before: 3,
        stage: 0,
        path: NO_PATH,
        count: 1,
    };
    let done = Answer {
        ask: 3,
        stage: 0,
        code: 0,
        version: None,
        skipped: false,
        retry_after: None,
        moved_to: None,
        current: None,
        reason: None,
        result: Some(&v),
        methods: 0,
        check: None,
    };
    let hello = Hello { project: "shop", version: 1, lowest: 1, role: Role::Client, member: [0; 16], nonce: [5; 16] };
    let mut buf: Vec<u8> = Vec::with_capacity(1 << 16);
    let (place, room) = (buf.as_ptr(), buf.capacity());
    for _ in 0..10 {
        put_hello(&mut buf, &hello).unwrap();
        put_ping(&mut buf, Ping { clock: 1, draining: true, retiring: false }).unwrap();
        let m = begin_ask(&mut buf, &head);
        put_ask_write(&mut buf, Type::Update, &[Step::Text("u1")], &[], None, Some(&v), Guard::Equals(&v));
        frame::end_message(&mut buf, m, 0).unwrap();
        put_answer(&mut buf, &done).unwrap();
        put_sub(&mut buf, 1, &[7; 16], flow::WHOLE, flow::STATE, 0, &at, None).unwrap();
        let m = begin_snap(&mut buf, 1, true, true, &at);
        put_row(&mut buf, &key, at[0].1, &v);
        put_row(&mut buf, &key, at[1].1, &v);
        end_snap(&mut buf, m, 2).unwrap();
        let m = begin_delta(&mut buf, 1, &at, 1);
        put_run(&mut buf, 12, 4);
        buf.extend_from_slice(&records);
        frame::end_message(&mut buf, m, 0).unwrap();
        put_end(&mut buf, 1, flow::EXPIRED, None, Some(&at)).unwrap();
    }
    assert_eq!((buf.as_ptr(), buf.capacity()), (place, room));
    // Every message read with one room: once warm, its block stays.
    let read_all = |keys: &mut Keys| {
        let mut r = Reader::new(&buf);
        let mut n = 0;
        while !r.is_done() {
            let m = r.message().unwrap();
            assert!(buf.as_ptr_range().contains(&m.body.as_ptr()));
            match m.verb {
                frame::HELLO => assert!(link::hello(m.body).is_ok()),
                frame::PING => assert!(link::ping(m.flags, m.body).is_ok()),
                frame::ASK => assert!(ask::ask(m.flags, m.body, keys).is_ok()),
                frame::ANSWER => assert!(answer::answer(m.flags, m.body, keys).is_ok()),
                frame::SUB => assert!(flow::sub(m.body).is_ok()),
                frame::SNAP => assert_eq!(flow::snap(m.flags, m.body, keys).unwrap().rows.count(), 2),
                frame::DELTA => {
                    let d = flow::delta(m.body, keys).unwrap();
                    assert_eq!(d.runs.map(|run| run.records().count()).sum::<usize>(), 4);
                }
                _ => assert!(flow::end(m.body).is_ok()),
            }
            n += 1;
        }
        assert_eq!(n, 80);
    };
    let mut keys = Keys::new();
    read_all(&mut keys);
    let warm = keys.capacity();
    assert!(warm > 0);
    for _ in 0..3 {
        read_all(&mut keys);
        assert_eq!(keys.capacity(), warm);
    }
}

#[test]
fn the_hand_in_writers_keep_the_buffer_s_block() {
    let head = hand::Head { resource: [9; 16], group: 300, link: u32::MAX, ask: 1 << 40 };
    let mut buf: Vec<u8> = Vec::with_capacity(4096);
    let (place, room) = (buf.as_ptr(), buf.capacity());
    // Twenty hand-ins end to end, of each outcome, each with two changes
    // whose numbers rise.
    for turn in 0..20_u64 {
        let outcome = match turn % 3 {
            0 => hand::Outcome::Goes,
            1 => hand::Outcome::Ended(&[0x05, 0x0e]),
            _ => hand::Outcome::Refused { code: 56, reason: &[0x07, 0x02, b'n', b'o'] },
        };
        put_hand_in(&mut buf, &head, outcome, 2);
        put_number(&mut buf, turn + 1);
        put_ask_write(
            &mut buf,
            Type::Update,
            &[Step::Text("eu"), Step::Text("u1")],
            &[Step::Text("a")],
            None,
            Some(&[0x05, 0x02]),
            Guard::Equals(&[0x01]),
        );
        put_number(&mut buf, (turn + 1) << 33);
        put_ask_write(&mut buf, Type::Remove, &[Step::Text("u1")], &[], None, None, Guard::None);
    }
    assert!(buf.len() > 1_000);
    assert_eq!((buf.as_ptr(), buf.capacity()), (place, room));
    // And the reads give back every hand-in, in place, with no room for
    // keys ever taken: no value here is wide.
    let mut keys = Keys::new();
    let mut r = Reader::new(&buf);
    let (mut hands, mut changes) = (0, 0);
    while let Ok(h) = r.hand_in(&mut keys) {
        // A read part is a slice of the bytes read, not a copy.
        let within = |part: &[u8]| buf.as_ptr_range().contains(&part.as_ptr());
        assert!(within(h.bytes()) && within(h.writes().bytes()));
        match h.outcome() {
            hand::Outcome::Goes => {}
            hand::Outcome::Ended(v) | hand::Outcome::Refused { reason: v, .. } => assert!(within(v)),
        }
        for w in h.writes() {
            assert!(within(w.write.change.bytes()));
            changes += 1;
        }
        hands += 1;
    }
    assert!(r.is_done());
    assert_eq!((hands, changes), (20, 40));
    assert_eq!(keys.capacity(), 0);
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
        // guard; in a record; in a batch of 8 records; and in a hand-in, as
        // its return value and in each of its two changes.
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
        let mut handed = Vec::new();
        let to = hand::Head { resource: [0; 16], group: 1, link: 7, ask: 3 };
        put_hand_in(&mut handed, &to, hand::Outcome::Ended(&v), 2);
        for number in 1..=2 {
            put_number(&mut handed, number);
            handed.extend_from_slice(&ask);
        }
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
            // The hand-in's read takes the room; its walk takes none.
            assert_eq!(hand::read(&handed, keys).unwrap().writes().count(), 2);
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
