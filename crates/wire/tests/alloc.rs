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
//!   keep its capacity; no read gives the room's block back (only its
//!   caller does, by `Keys::give_back_past`, after a compare), so a heap
//!   call by a read would show as a larger capacity.
//!
//! **No read makes a room for keys.** A room made inside a read takes a
//! block once a wide object fills it, and no caller could keep it warm; the
//! second check cannot see one, since it watches the caller's room. So the
//! scan refuses every way to make one in the files it reads, by the shape
//! of the code and not by a list of makers' names:
//! - `Keys` is named only as the room a caller gives, `&mut Keys` in a
//!   parameter's type, in a `use crate::value::` line that gives it no
//!   second name, and in the line `impl Keys {`. So `Keys::new()`,
//!   `Keys::default()`, a `Keys { .. }` literal, a `Keys` held in a `let`, a
//!   field or a return type, a second name for the type and a trait written
//!   for it are all refused;
//! - no line says `default`, in any case, but the lines [`DEFAULTS`] lists,
//!   each by its whole text and with what it makes: so `Default::default()`,
//!   `<_>::default()`, `unwrap_or_default()` and their kin make no room
//!   where the type is left to the compiler;
//! - no line says `mem::`: `core::mem::take` leaves a new room in the place
//!   of the caller's;
//! - inside `impl Keys { .. }`, no line says `Self` but the maker's, which
//!   is left out by name: no second maker hides behind a method.
//!
//! The room [`set_each`] works in, [`EachRoom`], is the caller's as the
//! room for keys is: its type is left out, it is named in the edit only
//! as `&mut EachRoom`, and given a warm room the edit keeps its capacity.
//!
//! `value_tree` is still left out by name, with its room. The scan reads
//! text, so it has two limits: a maker in a file it does not read is not
//! seen (`tape.rs` holds one, in a read no file here calls), and a new line
//! that says `default` for a good reason must be added to [`DEFAULTS`].

use std::fs;
use std::path::Path;

use wire::answer::{self, put_answer, Answer};
use wire::ask::{self, begin_ask, put_ask_write, AskHead, AskKind, Check, Guard, NO_PATH};
use wire::batch::{self, Head};
use wire::change::{put_change, put_steps, Step, Type};
use wire::crc::crc32;
use wire::edit::{set_each, EachRoom, Edit};
use wire::flow::{
    self, begin_delta, begin_part, begin_snap, end_snap, put_cut_row, put_end, put_piece, put_row, put_run, put_sub,
    SnapPart,
};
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
    "again.rs",
    "frame.rs",
    "cursor.rs",
    "link.rs",
    "answer.rs",
    "flow.rs",
    "hand.rs",
    "raft.rs",
];

/// The items of a file the scan leaves out, by the line that starts each
/// (its indent aside), and why.
const LEFT_OUT: &[(&str, &str, &str)] = &[
    (
        "again.rs",
        "struct Again<'a, 'o> {",
        "holds the buffer the caller gives, `&mut Vec<u8>`, under a lifetime's name",
    ),
    ("edit.rs", "const INHERITED: [&[u8]; 12] = [", "names as bytes: `toString` is a name here, not a type"),
    (
        "edit.rs",
        "pub struct EachRoom {",
        "the room `set_each` works in: the caller's, as the buffer and the room for keys are, kept between calls",
    ),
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
        "mod tests {",
        "the crate's one unit test, E3, which counts the bytes `equals` reads with the count only its build keeps; \
         never shipped",
    ),
    (
        "value.rs",
        "pub fn equals(a: &[u8], b: &[u8]) -> bool {",
        "a compare with a room of its own, as a caller with none calls it; no read or writer calls it, and \
         `equals_in` takes the caller's room",
    ),
];

/// The lines that say `default` and make no room for keys: the file, the
/// line's code, and what it makes. Every other line that says it is
/// refused, since `default` is a maker of whatever type the compiler finds
/// there, a room for keys among them.
const DEFAULTS: &[(&str, &str, &str)] = &[
    ("num.rs", "from.rest.get(..n).unwrap_or_default()", "an empty slice of bytes"),
    ("edit.rs", "buf.get(at..).unwrap_or_default()", "an empty slice of bytes"),
    ("edit.rs", "#[derive(Debug, Default)]", "`EachRoom`'s own `Default`: the maker no line here may call"),
    ("change.rs", "self.rows.slot(mask).unwrap_or_default()", "slot 0, a `u16`"),
    ("version.rs", "#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]", "a version of zero"),
    ("value.rs", "#[derive(Debug, Default)]", "the room's own `Default`: the maker no line here may call"),
    (
        "value.rs",
        "let key = |&(_, at, end): &(u128, u64, u64)| fields.get(ix64(at)..ix64(end)).unwrap_or_default();",
        "an empty slice of bytes",
    ),
    ("value.rs", "let kept = self.kept.get_mut(ix64(mark)..).unwrap_or_default();", "an empty slice of kept keys"),
    ("value.rs", "#[derive(Clone, Copy, Debug, Default)]", "`Walked`: a depth and the tags met, two numbers"),
    ("value.rs", "let mut inner = Walked::default();", "`Walked`: a depth and the tags met, two numbers"),
];

/// Words that make or may make a heap block of their own. The stable sorts
/// make a buffer; `sort_unstable` sorts in place. A room for keys made
/// inside a read takes a block once a wide object fills it, and no caller
/// could keep it warm: so the room is always the caller's, and a walk by
/// structure, such as a hand-in's over its changes, has none. `Keys::new`
/// is here for its plain message; the rules on how `Keys` may be named
/// refuse it too, with every other maker ([`room_fault`]).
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

/// Whether a character can be part of a name.
fn in_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Where `word` stands in `code` as a whole name: the text before each and
/// the text after it.
fn named<'a>(code: &'a str, word: &str) -> Vec<(&'a str, &'a str)> {
    code.match_indices(word)
        .map(|(at, _)| (&code[..at], &code[at + word.len()..]))
        .filter(|(before, after)| !before.ends_with(in_name) && !after.starts_with(in_name))
        .collect()
}

/// Whether a `Keys` with `before` in front of it and `after` behind it is
/// the room a caller gives: `&mut Keys` or `&'k mut Keys`, the type of a
/// parameter or of a part of one, which ends at `)`, `,` or `>`. A maker
/// such as `&mut Keys::new()` goes on past the name, so it is not one.
fn given(before: &str, after: &str) -> bool {
    let Some(head) = before.strip_suffix("mut ") else { return false };
    let lifetime = head.strip_suffix(' ').map(|h| h.trim_end_matches(in_name));
    let borrowed = head.ends_with('&') || lifetime.is_some_and(|h| h.ends_with("&'") && !head.ends_with("' "));
    borrowed && after.starts_with([')', ',', '>'])
}

/// What a line's code does that could make a room for keys inside a read,
/// if anything. `in_room_impl` says the line sits inside `impl Keys { .. }`.
fn room_fault(file: &str, code: &str, in_room_impl: bool) -> Option<&'static str> {
    let line = code.trim();
    // `Keys` is named only as the room a caller gives, in a `use` line that
    // gives it no second name, and in the head of its own `impl`.
    let brought_in = line.starts_with("use crate::value::") && !line.contains(" as ");
    let rooms = named(code, "Keys");
    if !brought_in && line != "impl Keys {" && !rooms.iter().all(|(before, after)| given(before, after)) {
        return Some("a `Keys` that is not the room a caller gives, `&mut Keys`");
    }
    // `default` makes whatever type the compiler finds there.
    if code.to_ascii_lowercase().contains("default") && !DEFAULTS.iter().any(|&(f, l, _)| f == file && l == line) {
        return Some("a `default` that is not listed: it may make a room for keys");
    }
    // `mem::take` leaves a new room in the place of the caller's.
    if code.contains("mem::") {
        return Some("`mem::` may take the caller's room and leave a new one");
    }
    // A second maker of the room, behind a method.
    if in_room_impl && !named(code, "Self").is_empty() {
        return Some("`Self` inside the room's `impl`: a second maker");
    }
    None
}

/// What the scan finds wrong in one file's text, each fault as
/// `file:line: why: the line`; then how many of [`LEFT_OUT`]'s items it
/// left out, and which of [`DEFAULTS`]'s lines it met.
fn faults(file: &str, text: &str) -> (Vec<String>, usize, Vec<usize>) {
    let mut out = Vec::new();
    let (mut left_out, mut defaults) = (0, Vec::new());
    // The depth in brackets before each line; while an item is left out,
    // the depth it started at; and inside the room's `impl`, the depth that
    // started at.
    let mut depth = 0i64;
    let mut skip: Option<i64> = None;
    let mut room_impl: Option<i64> = None;
    for (n, line) in text.lines().enumerate() {
        // The code before a comment; these files hold no `//` in a string.
        let code = line.split("//").next().unwrap();
        let mut fault = |why: &str| out.push(format!("{file}:{}: {why}: {line}", n + 1));
        if bracket_quoted(code) {
            fault("a bracket in a string or a character");
        }
        if skip.is_none() && LEFT_OUT.iter().any(|&(f, head, _)| f == file && line.trim() == head) {
            skip = Some(depth);
            left_out += 1;
        }
        let before = depth;
        depth += depth_change(code);
        if let Some(start) = skip {
            // The item ends on the line that brings the depth back.
            if depth <= start {
                skip = None;
            }
            continue;
        }
        for word in MAKES {
            if code.contains(word) {
                fault(&format!("`{word}` may allocate"));
            }
        }
        if let Some(why) = room_fault(file, code, room_impl.is_some()) {
            fault(why);
        }
        defaults.extend(DEFAULTS.iter().position(|&(f, l, _)| f == file && l == code.trim()));
        if code.trim() == "impl Keys {" {
            room_impl = Some(before);
        } else if room_impl.is_some_and(|start| depth <= start) {
            room_impl = None;
        }
        if code.trim() == "use alloc::vec::Vec;" {
            continue;
        }
        let named = code.matches("Vec").count();
        let given = code.matches("&mut Vec<u8>").count();
        if named != given {
            fault("a `Vec` that is not the buffer a caller gives");
        }
    }
    // The brackets balance, so no item left out ran past its end.
    if (depth, skip) != (0, None) {
        out.push(format!("{file}: the brackets do not balance"));
    }
    (out, left_out, defaults)
}

#[test]
fn a_vec_is_named_only_as_the_buffer_a_caller_gives() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut left_out, mut defaults) = (0, Vec::new());
    for file in FILES {
        let text = fs::read_to_string(src.join(file)).unwrap();
        let (found, left, met) = faults(file, &text);
        assert!(found.is_empty(), "the scan refuses:\n{}", found.join("\n"));
        left_out += left;
        defaults.extend(met);
    }
    // Every item left out is there to be left out, so a renamed one is
    // scanned, not passed over. And every listed `default` is met, so the
    // list holds no line the files no longer have.
    assert_eq!(left_out, LEFT_OUT.len());
    for (i, (file, line, _)) in DEFAULTS.iter().enumerate() {
        assert!(defaults.contains(&i), "{file}: the listed `default` is not there: {line}");
    }
}

/// The scan's check can fail: each way to make a room for keys inside a
/// read, written as a read in a scanned file would write it, is refused,
/// and the ways a caller's room is handed on are not.
#[test]
fn a_room_for_keys_made_inside_a_read_is_refused() {
    let refused = |file: &str, text: &str| {
        let (found, _, _) = faults(file, text);
        assert_eq!(found.len(), 1, "one fault in: {text}\nfound: {found:?}");
        found.into_iter().next().unwrap()
    };
    let read = |line: &str| format!("fn read(r: &mut Reader<'_>, keys: &mut Keys) {{\n    {line}\n}}\n");
    // The room's makers, by name and by a path around the name.
    for line in [
        "let w = r.ask_write(&mut Keys::default())?;",
        "let w = r.ask_write(&mut <Keys>::default())?;",
        "let w = r.ask_write(&mut <Keys as Default>::default())?;",
        "let w = r.ask_write(&mut crate::value::Keys::default())?;",
        "let mut own: Keys = make();",
        "let mut own = Keys { kept: empty() };",
        "let mut own = make::<Keys>();",
        "let own: Option<Keys> = None;",
        "*keys = Keys::fresh();",
    ] {
        assert!(refused("hand.rs", &read(line)).contains("a `Keys` that is not the room"), "{line}");
    }
    // The maker by its own name is refused twice: as a word that may
    // allocate, and as a `Keys` that is not the room a caller gives.
    let (found, _, _) = faults("hand.rs", &read("let w = r.ask_write(&mut Keys::new())?;"));
    assert!(
        found.len() == 2 && found[0].contains("`Keys::new` may allocate") && found[1].contains("a `Keys` that is not")
    );
    // The room under a second name, kept in a type or given by a function.
    for text in [
        "type Room = Keys;\n",
        "use crate::value::Keys as Room;\n",
        "use crate::Keys;\n",
        "struct Own {\n    keys: Keys,\n}\n",
        "fn room() -> Keys {\n    make()\n}\n",
        "fn room(keys: &mut Keys) -> &mut Keys {\n    keys\n}\n",
        "impl Maker for Keys {\n}\n",
    ] {
        assert!(refused("hand.rs", text).contains("a `Keys` that is not the room"), "{text}");
    }
    // `default`, where the compiler finds the type, in any file: a line
    // listed for one file is not listed for another, nor with a word more.
    for line in [
        "let w = r.ask_write(&mut Default::default())?;",
        "let w = r.ask_write(&mut <_>::default())?;",
        "let w = r.ask_write(&mut None.unwrap_or_default())?;",
        "let own = spare.get_or_insert_default();",
        "from.rest.get(..n).unwrap_or_default()",
        "let mut inner = Walked::default();",
    ] {
        assert!(refused("hand.rs", &read(line)).contains("a `default` that is not listed"), "{line}");
    }
    assert!(
        refused("value.rs", &read("let mut inner = Walked::default(); let k = <_>::default();")).contains("`default`")
    );
    assert_eq!(faults("value.rs", &read("let mut inner = Walked::default();")).0, [""; 0]);
    // The caller's room taken out, which leaves a new one in its place.
    for line in ["let w = r.ask_write(&mut core::mem::take(keys))?;", "let own = mem::take(keys);"] {
        assert!(refused("hand.rs", &read(line)).contains("`mem::`"), "{line}");
    }
    assert!(refused("hand.rs", "use core::mem::take;\n").contains("`mem::`"));
    // A second maker inside the room's own `impl`, and none outside it.
    let own = |body: &str| format!("impl Keys {{\n    fn fresh(&self) -> u8 {{\n        {body}\n    }}\n}}\n");
    assert!(
        refused("value.rs", &own("let own = Self { kept: [].into() };")).contains("`Self` inside the room's `impl`")
    );
    assert!(refused("value.rs", &own("let own = Self::new();")).contains("`Self` inside the room's `impl`"));
    let after =
        format!("{}impl Other {{\n    fn eq(&self, other: &Self) -> bool {{\n        true\n    }}\n}}\n", own("0"));
    assert_eq!(faults("value.rs", &after).0, [""; 0]);
    // The caller's room, handed on: each shape the files use.
    for text in [
        "use crate::value::Keys;\n",
        "use crate::value::{Check, Keys};\n",
        "fn read(r: &mut Reader<'_>, keys: &mut Keys) -> Result<u8, Refused> {\n    r.value(keys)\n}\n",
        "fn read(\n    r: &mut Reader<'_>,\n    keys: &mut Keys,\n) -> u8 {\n    0\n}\n",
        "fn row(&mut self, keys: Option<&mut Keys>) -> u8 {\n    0\n}\n",
        "enum Check<'k> {\n    Strict(&'k mut Keys),\n}\n",
        "// let own = Keys::default();\n",
    ] {
        assert_eq!(faults("hand.rs", text).0, [""; 0], "{text}");
    }
    // A borrow that is not of the room's whole name is not one.
    assert!(!given("&'k mut ", "::new())"));
    assert!(!given("&mut ", "::default())"));
    assert!(!given("&' mut ", ")"));
    assert!(!given("mut ", ")"));
    assert!(given("keys: &mut ", ")") && given("Strict(&'k mut ", "),") && given("Option<&mut ", ">)"));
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
fn the_raft_writers_keep_the_buffer_s_block_and_the_reads_make_none() {
    use wire::raft::{self, AppendHead, Appended, Head, Kind, Raft, Vote, Voted};
    let head = Head { group: wire::tape::Group { resource: [7; 16], group: 1 }, from: 1, to: 2, term: 5 };
    let mut batch = 60u32.to_le_bytes().to_vec();
    batch.resize(60, 9);
    let fields = AppendHead { head, prev_term: 4, prev_index: 10, commit: 9, kind: Kind::Entries, context: None };
    let beat = AppendHead { kind: Kind::Heartbeat, context: Some(&[1, 2]), ..fields };
    let ans = Appended {
        head,
        index: 12,
        hint_index: 0,
        hint_term: 0,
        kind: Kind::ReadIndex,
        refused: false,
        context: Some(&[3]),
    };
    let mut buf: Vec<u8> = Vec::with_capacity(1 << 14);
    let (place, room) = (buf.as_ptr(), buf.capacity());
    for _ in 0..10 {
        raft::put_vote(&mut buf, &Vote { head, last_term: 4, last_index: 10, pre: true, transfer: false }).unwrap();
        raft::put_voted(&mut buf, &Voted { head, pre: false, refused: true }).unwrap();
        let at = raft::begin_append(&mut buf, &fields, 2);
        raft::put_entry(&mut buf, 5, None);
        raft::put_entry(&mut buf, 5, Some(&batch));
        raft::end_append(&mut buf, at, &fields).unwrap();
        let at = raft::begin_append(&mut buf, &beat, 0);
        raft::end_append(&mut buf, at, &beat).unwrap();
        raft::put_appended(&mut buf, &ans).unwrap();
        raft::put_timeout_now(&mut buf, &head).unwrap();
    }
    assert_eq!((buf.as_ptr(), buf.capacity()), (place, room));
    // Each read is in place: its parts are slices of the buffer.
    let mut r = Reader::new(&buf);
    let mut n = 0;
    while !r.is_done() {
        let m = r.message().unwrap();
        match raft::read(m.verb, m.flags, m.body, raft::MOST).unwrap() {
            Raft::Append(a) => {
                for e in a.entries() {
                    assert!(e.batch.is_none_or(|b| buf.as_ptr_range().contains(&b.as_ptr())));
                }
            }
            Raft::Appended(a) => assert!(a.context.is_some_and(|c| buf.as_ptr_range().contains(&c.as_ptr()))),
            _ => {}
        }
        n += 1;
    }
    assert_eq!(n, 60);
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
        call_id: 7,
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
        put_sub(&mut buf, 2, &[7; 16], flow::PARTITION, flow::STATE, 0, &at[..1], Some(&[Step::Text("u1")])).unwrap();
        let m = begin_snap(&mut buf, 1, true, true, &at);
        put_row(&mut buf, &key, at[0].1, &v);
        put_row(&mut buf, &key, at[1].1, &v);
        end_snap(&mut buf, m, 2).unwrap();
        // A part of the cut form: a piece, a whole row, then a cut row.
        let m = begin_part(&mut buf, 1, SnapPart { first: false, last: false, cut: true, piece: true }, &[]);
        put_piece(&mut buf, &v);
        put_row(&mut buf, &key, at[0].1, &v);
        put_cut_row(&mut buf, &key, at[1].1, len64(&v) + 1, &v);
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
        assert_eq!(n, 100);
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
fn the_read_that_encodes_again_keeps_the_buffer_s_block() {
    // A call whose argument holds 40 fields, each a float holding a whole
    // number, which the read writes as ints: the buffer it is given, with
    // room, keeps its place and its capacity.
    let arg = enc(&wide(40, &Value::Float(0x3ff0_0000_0000_0000)));
    let head = AskHead {
        ask: 3,
        kind: AskKind::Call,
        resource: [7; 16],
        check: None,
        stream: 9,
        number: 4,
        floor: 2,
        copy: 0,
        call_id: 300,
        time_left: 5000,
        before: 3,
        stage: 0,
        path: &[1, 1, 2, b'u', b'1', 0],
        count: 0,
    };
    let mut sent = Vec::new();
    let m = begin_ask(&mut sent, &head);
    ask::put_call(&mut sent, "add", &arg);
    frame::end_message(&mut sent, m, 0).unwrap();
    let body = &sent[6..];
    assert_eq!(ask::ask(0, body, &mut Keys::new()).err(), Some(Refused::IntAsFloat));
    let mut buf: Vec<u8> = Vec::with_capacity(1 << 12);
    let (place, room) = (buf.as_ptr(), buf.capacity());
    for _ in 0..10 {
        wire::again::ask(0, body, &mut buf).unwrap();
        assert_eq!((buf.as_ptr(), buf.capacity()), (place, room));
    }
    assert!(buf.len() < body.len());
    assert!(ask::ask(0, &buf, &mut Keys::new()).is_ok());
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

/// `set_each` given a warm room and a buffer with room keeps both: the
/// room's capacity and the buffer's block (spec/SURFACE.md 5.12; the
/// kernel's walk keeps both between reads, CP1).
#[test]
fn set_each_keeps_a_warm_room_and_the_buffer_s_block() {
    let field = |k: u32| (format!("k{k:04}"), Value::Int(i32::try_from(k).unwrap()));
    let row = enc(&Value::Object((0..64).map(field).collect()));
    let names: Vec<String> = (0..96).map(|k| format!("k{k:04}")).collect();
    let values: Vec<Vec<u8>> = (0..96).map(|k| enc(&Value::Int(k + 1))).collect();
    let run = |count: usize, room: &mut EachRoom, out: &mut Vec<u8>| {
        let sets = names.iter().zip(&values).take(count).map(|(name, value)| (name.as_bytes(), &value[..]));
        set_each(&row, sets, room, out).1
    };
    let mut room = EachRoom::default();
    let mut out = Vec::with_capacity(4096);
    assert_eq!(run(96, &mut room, &mut out), Some(Edit::Changed));
    let warm = room.room();
    assert!(warm > 0);
    let block = out.as_ptr();
    for count in [2, 17, 64, 96] {
        out.clear();
        assert_eq!(run(count, &mut room, &mut out), Some(Edit::Changed));
        assert_eq!(room.room(), warm, "a run of {count}: the room as the longest run left it");
        assert_eq!(out.as_ptr(), block, "a run of {count}: the buffer's block");
    }
}
