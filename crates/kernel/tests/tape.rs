//! The tape at Node's door (spec/RECORDER.md 5.2, as built at R3): one
//! input a row, with no world.
//!
//! - Each input Node takes goes on the tape as `wire`'s golden file of its
//!   event says, byte for byte; a call or a fact Node does not take yet
//!   panics after its record, and its row checks the same bytes.
//! - The header goes first; a tape of two inputs is `tape-file.txt`.
//! - The digest folds each step's effects in RECORDER 2.4's order, worked
//!   out here with a hash of this file's own, and goes on every `every`
//!   steps, and once more at a clean stop.
//! - Wall 2: each step's effects are the same with a tape and without.
//! - The fault table: after an input that panics, the tape's last event is
//!   that input, whole.
//!
//! Every tape a row writes reads whole with `wire::tape::read`. Each of
//! `input-recorder.1`, `.2`, `.3` and `.6` is switched off in a copy of
//! this test binary, which must fail (RP1 to RP4; the kernel's DESIGN 5.4,
//! gate 10).

#[allow(dead_code)]
mod common;

use core::panic::AssertUnwindSafe;
use std::fs;
use std::panic::catch_unwind;
use std::path::Path;

use kernel::{Entry, Fact, LineCall, Node, NodeIn, NodeOpts, NodeOut, Tape};
use wire::link::{put_hello, Hello, Role};
use wire::tape::{self, Event, Header};

/// Set in a copy of this test binary to the rule id the copy switches off.
#[cfg(feature = "switch")]
const OFF: &str = "KERNEL_TAPE_TEST_OFF";

/// The header of `tape-header.txt`.
const HEADER: Header = Header { epoch: 3, member: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16] };

/// A header's bytes: SHAPES 6.2.
const HEADER_LEN: usize = 36;

const OPTS: NodeOpts<'static> = NodeOpts { project: "shop", member: [1; 16], seed: [7; 16] };

/// Every rule on, then, in a copy of this binary, the one its caller names
/// off.
fn start() {
    common::arm();
    #[cfg(feature = "switch")]
    if let Some(id) = std::env::var_os(OFF) {
        rule::switch_off(id.to_str().unwrap());
    }
}

/// A golden file's bytes.
fn golden(name: &str) -> Vec<u8> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../wire/golden");
    let text = fs::read_to_string(dir.join(format!("{name}.txt"))).unwrap();
    text.lines()
        .skip(1)
        .flat_map(|l| l.split('#').next().unwrap().split_whitespace().map(|t| u8::from_str_radix(t, 16).unwrap()))
        .collect()
}

/// Hex digits to bytes.
fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

/// The tape's events, read whole and strictly.
fn events(t: &Tape) -> Vec<Vec<u8>> {
    let read = tape::read(&t.buf).unwrap_or_else(|r| panic!("the tape does not read: {r:?}"));
    assert_eq!(read.torn, 0, "the tape ends torn");
    let mut out = Vec::new();
    for e in read.iter() {
        let mut one = Vec::new();
        tape::put_event(&mut one, &e);
        out.push(one);
    }
    assert_eq!(out.concat(), read.events, "the events do not write back as read");
    out
}

/// Steps a new Node on one input, with a tape that puts no digest on, and
/// gives the tape and whether the step panicked.
fn one(input: NodeIn<'_>) -> (Tape, bool) {
    start();
    let mut node = Node::new(&OPTS);
    let mut tape = Tape::new(&HEADER, 1 << 20);
    let mut out = NodeOut::default();
    let panicked = catch_unwind(AssertUnwindSafe(|| node.step(input, &mut tape, &mut out))).is_err();
    (tape, panicked)
}

/// A read of resource 3, in `form`, into `buf`.
fn read<'a>(form: u8, operands: &'a [u8], buf: &'a mut [u8]) -> NodeIn<'a> {
    NodeIn::Line(LineCall::Read { resource: 3, form, operands, buf })
}

/// A batch's bytes, as an entry holds them: Node does not read them at
/// S3a, so any bytes stand in.
const BATCH: &[u8] = &[0xb0, 0xb1, 0xb2];

/// Each golden file of an input Node takes, with the input it records, and
/// whether Node panics on it at S3a.
#[test]
fn each_input_goes_on_the_tape_as_its_golden_file() {
    let frame = hex("f501000006000000aabbccdd030000000000");
    let fact = |f: Fact<'static>| NodeIn::Raft { resource: [0; 16], group: 1, fact: f };
    let gained: &[Entry<'static>] = &[
        Entry { index: 5, term: 3, data: BATCH },
        Entry { index: 6, term: 3, data: BATCH },
        Entry { index: 7, term: 3, data: &[] },
    ];
    let dropped: &[Entry<'static>] = &[Entry { index: 5, term: 2, data: BATCH }];
    let (mut take, mut bufs) = (vec![0; 65536], [[0u8; 64]; 6]);
    let [r1, r2, r3, r4, r5, r6] = &mut bufs;
    let ops: Vec<Vec<u8>> =
        ["0201010275310102ac02", "0300ac027f", "0000", "800101010207", "", "0102030405060700"].map(hex).to_vec();
    let rows: Vec<(&str, NodeIn<'_>, bool)> = vec![
        ("tape-frame", NodeIn::Frame { link: 7, bytes: &frame }, false),
        ("tape-link-up", NodeIn::LinkUp { link: 2, hello: &[1, 2, 3] }, false),
        ("tape-link-down", NodeIn::LinkDown { link: 2 }, false),
        ("tape-sent", NodeIn::Sent { link: 3, count: 1500 }, false),
        ("tape-tick", NodeIn::Tick { steady_ns: 5_000_000, wall_ms: 1_700_000_000_005 }, false),
        ("tape-hand-in", NodeIn::Line(LineCall::HandIn(&[1, 2, 3, 4, 5])), true),
        ("tape-take", NodeIn::Line(LineCall::Take(&mut take)), true),
        ("tape-drain", NodeIn::Line(LineCall::Drain { room: 4096 }), false),
        ("tape-read-key", read(1, &ops[0], r1), true),
        ("tape-read-number", read(2, &ops[1], r2), true),
        ("tape-read-pass", read(3, &ops[2], r3), true),
        ("tape-read-pass-partition", read(3, &ops[3], r4), true),
        ("tape-read-count", read(4, &ops[4], r5), true),
        ("tape-read-marks", read(5, &ops[5], r6), true),
        ("tape-listen", NodeIn::Line(LineCall::Listen { resource: 3, on: true, fields: &[1, 1, 1, 1, 0x61] }), true),
        ("tape-listen-off", NodeIn::Line(LineCall::Listen { resource: 3, on: false, fields: &[0] }), true),
        ("tape-open", NodeIn::Line(LineCall::Open { name: "orders", options: &[8, 1, 1, 0x61, 5, 2] }), true),
        ("tape-close", NodeIn::Line(LineCall::Close { resource: 300 }), true),
        ("tape-sub", NodeIn::Line(LineCall::Sub { link: 0, message: &[0x30, 0, 3, 0, 0, 0, 2, 1, 0] }), true),
        ("tape-sub-end", NodeIn::Line(LineCall::Sub { link: 0, message: &[0x33, 0, 0, 0, 0, 0] }), true),
        ("tape-raft-appended", fact(Fact::Appended { index: 5, term: 2 }), true),
        ("tape-raft-committed", fact(Fact::Committed { index: 5 }), true),
        ("tape-raft-apply", fact(Fact::Apply { entry: Entry { index: 6, term: 2, data: BATCH }, first: 40 }), true),
        // An entry that holds no batch has no pointer, whatever `first` is.
        ("tape-raft-apply-none", fact(Fact::Apply { entry: Entry { index: 7, term: 3, data: &[] }, first: 99 }), true),
        ("tape-raft-gained", fact(Fact::Gained { term: 3, tail: gained, first: 40 }), true),
        ("tape-raft-lost", fact(Fact::Lost), true),
        ("tape-raft-dropped", fact(Fact::Dropped { target: None, tail: dropped, first: 40 }), true),
        ("tape-raft-dropped-target", fact(Fact::Dropped { target: Some(1), tail: dropped, first: 40 }), true),
        ("tape-raft-cut", fact(Fact::Cut { from: 5 }), true),
    ];
    assert_eq!(rows.len(), 29);
    for (name, input, panics) in rows {
        let (tape, panicked) = one(input);
        assert_eq!(tape.buf[HEADER_LEN..], golden(name), "{name}: the tape holds other bytes");
        assert_eq!(panicked, panics, "{name}: the step panicked {panicked}");
        assert_eq!(events(&tape).len(), 1, "{name}");
    }
}

#[test]
fn the_header_goes_first_and_two_inputs_make_tape_file() {
    start();
    assert_eq!(Tape::new(&HEADER, 1).buf, golden("tape-header"));
    let mut node = Node::new(&OPTS);
    let mut tape = Tape::new(&HEADER, 1 << 20);
    let mut out = NodeOut::default();
    node.step(NodeIn::Tick { steady_ns: 1_000_000, wall_ms: 1_700_000_000_001 }, &mut tape, &mut out);
    node.step(NodeIn::LinkDown { link: 1 }, &mut tape, &mut out);
    assert_eq!(tape.buf, golden("tape-file"));
    assert_eq!(tape.inputs(), 2);
}

#[test]
#[should_panic(expected = "every 1 step or more")]
fn a_tape_of_every_0_panics() {
    let _ = Tape::new(&HEADER, 0);
}

/// FNV-1a 64, written here apart from `wire`'s.
struct Hash(u64);

impl Hash {
    fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.0 = (self.0 ^ u64::from(x)).wrapping_mul(0x100_0000_01b3);
        }
    }

    /// One step's effects, in RECORDER 2.4's order.
    fn step(&mut self, out: &NodeOut, filled: &[u8]) {
        self.bytes(&u64::try_from(out.frames.len()).unwrap().to_le_bytes());
        for (link, f) in &out.frames {
            self.bytes(&link.to_le_bytes());
            self.bytes(&f[..12]);
        }
        self.bytes(&u64::try_from(out.closed.len()).unwrap().to_le_bytes());
        for (link, code) in &out.closed {
            self.bytes(&link.to_le_bytes());
            self.bytes(&[*code]);
        }
        self.bytes(&u64::try_from(out.proposals.len()).unwrap().to_le_bytes());
        for (resource, group, batch) in &out.proposals {
            self.bytes(resource);
            self.bytes(&group.to_le_bytes());
            self.bytes(&u64::try_from(batch.len()).unwrap().to_le_bytes());
            self.bytes(&batch[batch.len() - 4..]);
        }
        self.bytes(&out.line.to_le_bytes());
        self.bytes(&[u8::from(out.wake)]);
        self.bytes(filled);
    }
}

/// A `HELLO` body.
fn hello(project: &str, role: Role, member: [u8; 16]) -> Vec<u8> {
    let mut m = Vec::new();
    put_hello(&mut m, &Hello { project, version: 1, lowest: 1, role, member, nonce: [5; 16] }).unwrap();
    m[6..].to_vec()
}

/// Seven inputs with effects of every kind Node has at S3a: a link up, a
/// link closed for another project, one closed for a frame that does not
/// read, a drain, a tick.
fn seven() -> Vec<(u32, Vec<u8>, u32)> {
    // (what, bytes, link): 0 a link up, 1 a frame, 2 a drain, 3 a tick.
    vec![
        (0, hello("shop", Role::Client, [0; 16]), 1),
        (0, hello("other", Role::Client, [0; 16]), 2),
        (0, hello("shop", Role::Member, [9; 16]), 3),
        (1, hex("f501000006000000aabbccdd030000000000"), 1),
        (2, Vec::new(), 0),
        (3, Vec::new(), 0),
        (0, hello("shop", Role::Member, [9; 16]), 4),
    ]
}

fn input(what: u32, bytes: &[u8], link: u32) -> NodeIn<'_> {
    match what {
        0 => NodeIn::LinkUp { link, hello: bytes },
        1 => NodeIn::Frame { link, bytes },
        2 => NodeIn::Line(LineCall::Drain { room: 64 }),
        _ => NodeIn::Tick { steady_ns: 9, wall_ms: 10 },
    }
}

#[test]
fn the_digest_folds_each_step_and_goes_on_every_every_steps() {
    for every in [1u32, 3] {
        start();
        let mut node = Node::new(&OPTS);
        let mut tape = Tape::new(&HEADER, every);
        let mut out = NodeOut::default();
        let mut h = Hash(0xcbf2_9ce4_8422_2325);
        let mut wanted = Vec::new();
        let mut closes = 0;
        for (n, (what, bytes, link)) in seven().iter().enumerate() {
            node.step(input(*what, bytes, *link), &mut tape, &mut out);
            closes += out.closed.len();
            h.step(&out, &[]);
            let n = u64::try_from(n).unwrap() + 1;
            if n % u64::from(every) == 0 {
                wanted.push((n, h.0));
            }
            assert_eq!(tape.digest(), h.0, "every {every}, step {n}: another digest");
        }
        // Another project, a frame that does not read, and a member's
        // older link.
        assert_eq!(closes, 3, "the steps did not close the links they should");
        tape.stop();
        if every == 3 {
            wanted.push((7, h.0));
        }
        let digests: Vec<(u64, u64)> = tape::read(&tape.buf)
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                Event::Digest { inputs, digest } => Some((inputs, digest)),
                _ => None,
            })
            .collect();
        assert_eq!(digests, wanted, "every {every}: the digest events");
        // A stop right after a digest puts none more.
        let len = tape.buf.len();
        if every == 1 {
            tape.stop();
            assert_eq!(tape.buf.len(), len);
        }
    }
}

#[test]
fn a_tape_off_records_nothing_and_changes_no_effect() {
    // Wall 2: the same inputs, with a tape and with a tape off, make the
    // same effects and the same asks.
    start();
    let (mut a, mut b) = (Node::new(&OPTS), Node::new(&OPTS));
    let (mut on, mut off) = (Tape::new(&HEADER, 1), Tape::off());
    let (mut x, mut y) = (NodeOut::default(), NodeOut::default());
    let ask = golden("msg-ask-write");
    let mut f = Vec::new();
    wire::frame::begin(&mut f);
    f.extend_from_slice(&ask);
    wire::frame::seal(&mut f, 1, &[]).unwrap();
    let mut list = seven();
    list.push((1, f, 4));
    for (what, bytes, link) in &list {
        a.step(input(*what, bytes, *link), &mut on, &mut x);
        b.step(input(*what, bytes, *link), &mut off, &mut y);
        assert_eq!(x, y);
        assert_eq!(a.asks().collect::<Vec<_>>(), b.asks().collect::<Vec<_>>());
    }
    assert_eq!(a.asks().count(), 1);
    assert!(off.buf.is_empty() && off.inputs() == 0);
    assert_eq!(on.inputs(), 8);
}

/// Runs `inputs` on a new Node until one panics, and gives the tape's
/// events and whether one panicked.
fn until_a_panic(inputs: Vec<NodeIn<'_>>) -> (Vec<Vec<u8>>, bool) {
    start();
    let mut node = Node::new(&OPTS);
    let mut tape = Tape::new(&HEADER, 1 << 20);
    let mut out = NodeOut::default();
    let mut panicked = false;
    for i in inputs {
        if catch_unwind(AssertUnwindSafe(|| node.step(i, &mut tape, &mut out))).is_err() {
            panicked = true;
            break;
        }
    }
    (events(&tape), panicked)
}

/// An event's bytes.
fn event(e: &Event<'_>) -> Vec<u8> {
    let mut b = Vec::new();
    tape::put_event(&mut b, e);
    b
}

#[test]
fn the_fault_table_ends_with_the_input_that_panicked() {
    let up = hello("shop", Role::Client, [0; 16]);
    let mut buf = [0u8; 8];
    let rows: Vec<(Vec<NodeIn<'_>>, Event<'_>)> = vec![
        (
            vec![NodeIn::LinkUp { link: 1, hello: &up }, NodeIn::LinkUp { link: 1, hello: &up }],
            Event::LinkUp { link: 1, hello: &up },
        ),
        (
            vec![NodeIn::Tick { steady_ns: 1, wall_ms: 2 }, NodeIn::Line(LineCall::Take(&mut buf))],
            Event::Take { room: 8 },
        ),
        (
            vec![
                NodeIn::LinkUp { link: 1, hello: &up },
                NodeIn::Raft { resource: [0; 16], group: 1, fact: Fact::Committed { index: 5 } },
            ],
            Event::Raft {
                group: tape::Group { resource: [0; 16], group: 1 },
                fact: tape::fact::COMMITTED,
                index: 5,
                term: 0,
                target: 0,
                entries: (0, 0).into(),
                no_batch: &[],
            },
        ),
    ];
    for (n, (inputs, last)) in rows.into_iter().enumerate() {
        let (events, panicked) = until_a_panic(inputs);
        assert!(panicked, "row {n}: nothing panicked");
        assert_eq!(events.len(), 2, "row {n}: not both inputs on the tape");
        assert_eq!(events.last().unwrap(), &event(&last), "row {n}: the last event is not the input that panicked");
    }
}

#[test]
fn a_frame_that_is_not_one_frame_panics_before_its_record() {
    // The tape could not read it, so it is never an input: the link layer
    // cuts frames by their length field (server/DESIGN.md 2.5).
    let mut cut = hex("f501000006000000aabbccdd030000000000");
    cut.pop();
    let (events, panicked) =
        until_a_panic(vec![NodeIn::Tick { steady_ns: 1, wall_ms: 2 }, NodeIn::Frame { link: 1, bytes: &cut }]);
    assert!(panicked);
    assert_eq!(events.len(), 1, "a frame the tape cannot read went on it");
    for short in [&[][..], &[0xf5, 1, 0, 0, 6][..]] {
        let (events, panicked) = until_a_panic(vec![NodeIn::Frame { link: 1, bytes: short }]);
        assert!(panicked && events.is_empty());
    }
}

/// Runs `test` in a copy of this binary with `id` switched off, and wants
/// it to fail.
#[cfg(feature = "switch")]
fn bites(id: &str, test: &str) {
    if std::env::var_os(OFF).is_some() {
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--test-threads", "1"])
        .env(OFF, id)
        .env_remove("RULE_OFF")
        .env_remove("RULE_HIT_FILE")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(!out.status.success() && text.contains(" 1 failed;"), "the copy with {id} off:\n{text}");
}

/// RP1: an input recorded after the step leaves no record of one that
/// panics.
#[cfg(feature = "switch")]
#[test]
fn rp1_input_recorder_1_off_bites() {
    bites("input-recorder.1", "the_fault_table_ends_with_the_input_that_panicked");
}

/// RP2: a frame recorded as two events.
#[cfg(feature = "switch")]
#[test]
fn rp2_input_recorder_2_off_bites() {
    bites("input-recorder.2", "each_input_goes_on_the_tape_as_its_golden_file");
}

/// RP3: a Raft fact's batches recorded whole.
#[cfg(feature = "switch")]
#[test]
fn rp3_input_recorder_3_off_bites() {
    bites("input-recorder.3", "each_input_goes_on_the_tape_as_its_golden_file");
}

/// RP4: a call over the line not recorded.
#[cfg(feature = "switch")]
#[test]
fn rp4_input_recorder_6_off_bites() {
    bites("input-recorder.6", "each_input_goes_on_the_tape_as_its_golden_file");
}

/// The copies above fail for their rule, not for a test that fails with
/// every rule on: each test they run is green here, and the RP2 to RP4
/// copies fail on the rows of their rule alone.
#[cfg(feature = "switch")]
#[test]
fn the_copies_fail_on_their_rows() {
    if std::env::var_os(OFF).is_some() {
        return;
    }
    for (id, row) in [
        ("input-recorder.2", "tape-frame"),
        ("input-recorder.3", "tape-raft-apply"),
        ("input-recorder.6", "tape-hand-in"),
    ] {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "each_input_goes_on_the_tape_as_its_golden_file", "--test-threads", "1"])
            .env(OFF, id)
            .env_remove("RULE_OFF")
            .env_remove("RULE_HIT_FILE")
            .output()
            .unwrap();
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(text.contains(&format!("{row}: the tape holds other bytes")), "{id} off fails elsewhere:\n{text}");
    }
}
