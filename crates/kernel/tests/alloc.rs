//! CP1 (DESIGN 5.5): no heap call a record in steady state, and none a
//! batch when the caller's buffers come back.
//!
//! The workspace forbids `unsafe`, in its tests too, so no counting
//! allocator can watch the calls; that one block waits on the owner
//! (DESIGN 7.3 item 12). Two checks stand in for it, as `wire`'s
//! `tests/alloc.rs` does for its writers and reads:
//! - in every file a record runs through, from the judge to the apply, no
//!   word that makes a heap block of its own appears, but in the items
//!   [`LEFT_OUT`] names, each with its reason: a new group's tables, and
//!   what only a new key or a new stream runs (a table grown, a chunk of
//!   places taken). So a record can make a heap call only by growing one
//!   of the group's own buffers past its room. Nor does a word appear by
//!   which a buffer gives its block back ([`GIVES_BACK`]): the second
//!   check cannot see that, since a buffer that gives its block back and
//!   takes one again holds the same room after each round. The scan
//!   matches words: it cannot see a heap call spelled in a way it does
//!   not list, or made through a type it does not name, nor a buffer let
//!   go with the item that holds it (a list of buffers cut short, a field
//!   written over);
//! - with the `tally` feature, a group fed steady records: whole-row sets
//!   whose values cross a place's 88 bytes both ways, wide rows of 20
//!   keys, field writes of a leaf of its own length and of another, field
//!   removes, and removes and re-adds, all on known keys in streams
//!   already noted, each judged, sealed, appended, committed and applied
//!   from its tail rows, the caller handing each sealed batch on by swap
//!   and giving its buffer back once applied, and a take each step, with
//!   something listening, so each notice carries its row's bytes and each
//!   row edited in a window saves a copy. No buffer gives its block back
//!   (the scan holds that, by word), so a heap call that grows one shows
//!   as more room ([`kernel::Group::room`]). After a warm-up the test
//!   names, no room grows. Since step B8 the sum holds the window's
//!   buffers and the caller's effects, which a take swaps with them.
//!   Since step D2 each step also takes a call and ends the call taken
//!   the step before, by a hand-in with up to two writes: with a write
//!   the end waits for the commit and its value is kept, with none the
//!   answer goes at once, and every fifth call throws. The sum holds the
//!   running calls' room and the effects that name a handed-in write's
//!   answer and an end.
//!   Since stage M's review, one round in four is followed by a step of
//!   deriver's bare marks among removes of keys never made, so the
//!   warming's map of keyed places is filled with 3 to 7 places and its
//!   room is held too (DESIGN 5.5, CP1). Such a step takes its call and
//!   ends the round's by a hand-in with no write, as any step.
//!   Since the reviews of step D3, each step that starts with a call
//!   running also sends one ask behind that call, in its stream and to
//!   its partition, which must be refused `retry`: so the steady state
//!   walks the running calls, compares a name and makes the refusal
//!   (`stream-numbers.16`).
//!   Since the reviews of step D4, two tests more, of the running calls'
//!   names alone: calls overlap round after round, and the older run
//!   leaves while the newer stays, by an end answered at once in one
//!   test and by a drop in the other. A name left behind changes no
//!   answer and shows only as room. The steady state above cannot see
//!   either: its drops are none, and a commit that answers a call closes
//!   every hole an end at once left. `tests/run_stream.rs` holds the same
//!   two ways and the commit's, but reads the room only where the tally
//!   is built, which a run of the kernel's tests alone does not do; this
//!   file's gate names the feature itself (DESIGN 5.4, gate 12).

extern crate alloc;

use std::fs;
use std::path::Path;

/// The files a record runs through: the door, the judge, a call's take
/// and the calls that run, a hand-in, the open batch and the seal, the
/// tail, the apply and the fold, the window and the take, and the tables
/// they read and write.
const FILES: &[&str] = &[
    "group.rs",
    "input.rs",
    "effect.rs",
    "judge.rs",
    "calls.rs",
    "run_stream.rs",
    "hand.rs",
    "end.rs",
    "batch.rs",
    "tail.rs",
    "apply.rs",
    "fold.rs",
    "place.rs",
    "index.rs",
    "overlay.rs",
    "streams.rs",
    "seq.rs",
    "time.rs",
    "big.rs",
    "chunks.rs",
    "window.rs",
    "bytelog.rs",
];

/// The items of a file the scan leaves out, by the line that starts each
/// (its indent aside), and why.
const LEFT_OUT: &[(&str, &str, &str)] = &[
    ("group.rs", "pub fn new(o: &GroupOpts) -> Group {", "a new group, made once"),
    ("index.rs", "pub fn new() -> Index {", "a new group's key index"),
    ("index.rs", "fn grow(table: &mut Table) {", "a table grows for new keys, not for a known key's record"),
    ("streams.rs", "pub(crate) fn new() -> Streams {", "a new group's stream table"),
    ("streams.rs", "fn grow(&mut self) {", "the stream index grows for new streams"),
    ("seq.rs", "pub(crate) fn new(slots: u32) -> Seq {", "a new group's slot sequences"),
    (
        "calls.rs",
        "fn buffer(&mut self) -> u32 {",
        "a new buffer for a kept value, only when more ends wait at once than ever before",
    ),
    ("chunks.rs", "use alloc::boxed::Box;", "a chunk of places is a box"),
    ("chunks.rs", "pub struct Chunks {", "the list of chunks, by its type"),
    ("chunks.rs", "pub fn take(&mut self) -> u32 {", "a new chunk of places, which only new keys reach"),
    ("window.rs", "pub(crate) fn new() -> Window {", "a new group's window, made once"),
    ("time.rs", "use alloc::vec;", "the path that brings `vec!` in, for the readings' list"),
    ("time.rs", "pub(crate) fn new(servers: u32) -> Readings {", "a Node's clock readings, made once"),
    ("apply.rs", "mod tests {", "unit tests"),
    ("window.rs", "mod tests {", "unit tests"),
    ("fold.rs", "mod tests {", "unit tests"),
    ("overlay.rs", "mod tests {", "unit tests"),
    ("streams.rs", "mod tests {", "unit tests"),
];

/// Words that make or may make a heap block of their own. Growing one of
/// the group's own buffers (`push`, `extend_from_slice`, `insert`) is not
/// here: the room check below sees it. A conversion (`Vec::from`,
/// `from_iter`, `.into()`) is here, since a slice made into a vector is a
/// new block whose type the line need not name; so is a vector named with
/// its type (`Vec::<u8>::from`), made by `Default::default`, whose buffer
/// a later push then grows, or made by repeating a slice (`.repeat(`).
/// The scan matches words, so a spelling it does not list passes.
const MAKES: &[&str] = &[
    "vec!",
    "Vec::new",
    "VecDeque::new",
    "Vec::<",
    "VecDeque::<",
    "Vec::default",
    "VecDeque::default",
    "Default::default",
    ".repeat(",
    "with_capacity",
    "Vec::from",
    "VecDeque::from",
    "from_iter",
    ".into()",
    "Into::into",
    "From::from",
    "Box",
    "into_boxed",
    "String",
    "collect(",
    "collect::",
    "to_vec",
    "to_owned",
    "to_string",
    "format!",
    "BTreeMap",
    "BTreeSet",
    "Rc<",
    "Arc<",
    ".clone()",
    "concat",
    ".join(",
    "mem::take",
    "mem::replace",
    ".sort(",
    "sort_by(",
    "sort_by_key(",
    "sort_by_cached_key(",
];

/// Words by which a buffer gives its block back, or is let go with it,
/// so that the next record makes a block anew. The room check below
/// cannot see them: such a buffer holds the same room after each round,
/// and no room when it is read empty. `mem::take`, `mem::replace` and
/// `into_boxed` do the same and are in [`MAKES`]. `shrink_to` is listed
/// beside `shrink_to_fit` though it is the start of that word, so each
/// reads here as it is written in the code. A buffer let go with the item
/// that holds it has no word of its own: a list of buffers cut short
/// (`truncate`, `clear`, `pop`, `remove`, `drain`), or a field written
/// over. The scan cannot see those.
const GIVES_BACK: &[&str] = &["shrink_to_fit", "shrink_to", "split_off", "drop("];

/// Text of a file that holds a word of [`MAKES`] and makes no heap block,
/// passed over with its reason: the file, the text, why.
const NOT_MAKES: &[(&str, &str, &str)] =
    &[("judge.rs", "self.repeat(", "the judge's own answer to a repeat, `Judge::repeat`, not a slice repeated")];

/// How much deeper in brackets the code of a line leaves the file.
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

/// The scan of one file's text: each line, outside the items left out,
/// that holds a word of [`MAKES`] or of [`GIVES_BACK`], and how many items
/// it left out.
fn scan(file: &str, text: &str) -> (Vec<String>, usize) {
    let (mut found, mut left_out) = (Vec::new(), 0);
    let mut depth = 0i64;
    let mut skip: Option<i64> = None;
    for (n, line) in text.lines().enumerate() {
        let code = line.split("//").next().unwrap();
        let at = format!("{file}:{}", n + 1);
        // A panic's message may hold a bracket: the depth counts code.
        let counted =
            if bracket_quoted(code) { code.split('"').step_by(2).collect::<String>() } else { code.to_string() };
        if skip.is_none() && LEFT_OUT.iter().any(|&(f, head, _)| f == file && line.trim() == head) {
            skip = Some(depth);
            left_out += 1;
        }
        depth += depth_change(&counted);
        if let Some(start) = skip {
            if depth <= start {
                skip = None;
            }
            continue;
        }
        let mut code = code.to_string();
        for &(_, text, _) in NOT_MAKES.iter().filter(|n| n.0 == file) {
            code = code.replace(text, " ");
        }
        for word in MAKES {
            if code.contains(word) {
                found.push(format!("{at}: `{word}` may make a heap block: {line}"));
            }
        }
        for word in GIVES_BACK {
            if code.contains(word) {
                found.push(format!("{at}: `{word}` gives a heap block back: {line}"));
            }
        }
    }
    assert_eq!((depth, skip), (0, None), "{file}: the brackets do not balance");
    (found, left_out)
}

#[test]
fn a_record_runs_through_no_word_that_makes_a_heap_block() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut left_out = 0;
    for file in FILES {
        let text = fs::read_to_string(src.join(file)).unwrap();
        let (found, out) = scan(file, &text);
        assert!(found.is_empty(), "{}", found.join("\n"));
        left_out += out;
    }
    // Every item left out is there to be left out, so a renamed one is
    // scanned, not passed over; and so is every text passed over.
    assert_eq!(left_out, LEFT_OUT.len());
    for &(file, text, why) in NOT_MAKES {
        let there = fs::read_to_string(src.join(file)).unwrap().contains(text);
        assert!(there && !why.is_empty(), "{file}: `{text}` is passed over and not there");
    }
}

#[test]
fn the_heap_scan_can_fail() {
    // Each line makes a heap block of its own, a conversion among them,
    // planted in the judge: the scan finds each.
    let planted = [
        "let v: Vec<u8> = Vec::from(bytes);",
        "let v = Vec::<u8>::from_iter(bytes.iter().copied());",
        "let v: Vec<u8> = bytes.into();",
        "let v: Vec<u8> = Into::into(bytes);",
        "let v: Vec<u8> = From::from(bytes);",
        "let q = VecDeque::from([1, 2]);",
        "let v = bytes.to_vec();",
        "let v = bytes.iter().copied().collect::<Vec<u8>>();",
        "let v = Vec::<u8>::from(bytes);",
        "let v = bytes.repeat(1);",
        "let mut v: Vec<u8> = Default::default();\n    v.extend_from_slice(bytes);",
        "let v: Vec<u8> = Vec::default();",
        "let v = self.held.repeat(1);",
    ];
    for line in planted {
        let text = format!("fn judge(bytes: &[u8]) {{\n    {line}\n}}\n");
        let (found, _) = scan("judge.rs", &text);
        assert!(!found.is_empty(), "the scan missed `{line}`");
    }
    // Each line gives a buffer's block back, or lets the buffer go, so
    // the next record would make a block anew with no room to show it:
    // the scan finds each, by its own word.
    let given_back = [
        ("self.values[0].shrink_to_fit();", "shrink_to_fit"),
        ("self.held.shrink_to(0);", "shrink_to"),
        ("let rest = self.held.split_off(0);", "split_off"),
        ("drop(held);", "drop("),
    ];
    for (line, word) in given_back {
        let text = format!("fn judge(&mut self) {{\n    {line}\n}}\n");
        let (found, _) = scan("judge.rs", &text);
        let named = format!("`{word}` gives a heap block back");
        assert!(found.iter().any(|f| f.contains(&named)), "the scan missed `{line}`");
    }
    // The same line in a comment, or in an item left out with its
    // reason, is passed over.
    let commented = "fn judge(bytes: &[u8]) {\n    // Vec::from(bytes) would copy.\n}\n";
    assert_eq!(scan("judge.rs", commented), (Vec::new(), 0));
    // The judge's own answer to a repeat is no slice repeated, in the
    // judge alone.
    let answer = "fn judge(&mut self) {\n    self.repeat(ask, sid, mark, fx);\n}\n";
    assert_eq!(scan("judge.rs", answer), (Vec::new(), 0));
    assert!(!scan("apply.rs", answer).0.is_empty());
    let left = "impl Index {\n    fn grow(table: &mut Table) {\n        let v: Vec<u32> = Vec::from([1]);\n    }\n}\n";
    assert_eq!(scan("index.rs", left), (Vec::new(), 1));
}

#[cfg(feature = "tally")]
mod common;

/// With the `tally` feature: the room of every buffer through steady
/// records.
#[cfg(feature = "tally")]
mod room {
    use alloc::collections::VecDeque;

    use kernel::{CallAsk, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
    use wire::ask::{put_ask_write, AskParts, Guard, Item};
    use wire::change::{put_steps, Step, Type};
    use wire::hand::{put_hand_in, put_number, Head, Outcome};
    use wire::record::MARK_STREAM;
    use wire::value::{put_value, Value};
    use wire::{Keys, Reader};

    use super::common::group;

    const OPTS: GroupOpts = GroupOpts { resource: [9; 16], group: 2, slots: 16, held: (0, 16) };
    /// Known keys, in one partition so one slot, and the writers' streams,
    /// numbered in that slot.
    const KEYS: u64 = 24;
    const STREAMS: usize = 4;
    /// Records a step, which the seal makes one batch.
    const PER: u64 = 8;
    /// Batches committed but not yet applied: the apply lags.
    const LAG: usize = 2;
    /// The first of the two streams the calls are in, past the writers',
    /// and the link they come up on. The calls go in the two streams in
    /// turn: a call behind a live call of its own stream to its own
    /// partition is refused `retry` (`stream-numbers.16`), and each call is
    /// taken while the call of the step before still runs.
    const CALL_STREAM: u64 = 5;
    const CALL_LINK: u32 = 7;
    /// `retry` (SHAPES 11.7), which an ask behind a live call is refused
    /// with.
    const RETRY: u8 = 142;
    /// The most bytes of text a call's value holds.
    const VALUE: u64 = 64;
    /// The deriver's streams (bit 63, a name part each) and the output
    /// slots their bare marks name: each pair is a stream of its own.
    const DERIVERS: [u64; 2] = [MARK_STREAM | (1 << 12), MARK_STREAM | (2 << 12)];
    const OUTPUTS: u16 = 4;
    /// The writer's stream of the removes of keys never made, beside the
    /// steady writers' (1 to `STREAMS`), and the first such key.
    const GONE: u64 = 9;
    const NEVER: u64 = 1_000;

    /// A small seeded source of numbers.
    struct Seeded(u64);

    impl Seeded {
        fn below(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) % n
        }
    }

    /// The row key of known key `k`.
    fn rows(k: u64) -> [String; 2] {
        [String::from("part"), format!("row-{k}")]
    }

    /// A value's bytes.
    fn enc(v: &Value) -> Vec<u8> {
        let mut out = Vec::new();
        put_value(&mut out, v);
        out
    }

    /// A whole row of one of three kinds: short, held in its place; long,
    /// past its place's 88 bytes; or wide, 20 keys.
    fn row(kind: u64, n: u64) -> Value {
        let a = Value::Int(i32::try_from(n % 1000).unwrap());
        match kind {
            0 => Value::Object(vec![("a".into(), a), ("b".into(), Value::Text("short".into()))]),
            1 => {
                let long = "x".repeat(100 + usize::try_from(n % 40).unwrap());
                Value::Object(vec![("a".into(), a), ("b".into(), Value::Text(long))])
            }
            _ => Value::Object(
                core::iter::once(("a".into(), a)).chain((0..19).map(|f| (format!("f{f:02}"), Value::Int(f)))).collect(),
            ),
        }
    }

    /// One ask's write: its type, row key, field path and value.
    struct W {
        ty: Type,
        key: u64,
        path: Vec<&'static str>,
        value: Option<Value>,
    }

    /// One ask of a step: a write on a steady writer's stream, a remove of
    /// a key never made on `GONE`'s, or a deriver's bare mark, by its
    /// deriver and its output slot.
    enum A {
        Write(W),
        Gone(u64),
        Mark(usize, u16),
    }

    /// A step of writes alone.
    fn writes(w: Vec<W>) -> Vec<A> {
        w.into_iter().map(A::Write).collect()
    }

    /// A steady write on a known key: most are whole sets of the three
    /// kinds, then field writes of `a` (its own length) and `b` (another
    /// length, on a short row it stays short), field removes of `b`, and
    /// whole removes. A key removed is re-added by its next write, a whole
    /// set, so no write is refused and no answer rests: `here` says which
    /// keys are there at the log end.
    fn steady(r: &mut Seeded, n: u64, here: &mut [bool]) -> W {
        let key = r.below(KEYS);
        let k = usize::try_from(key).unwrap();
        let pick = if here[k] { r.below(12) } else { 0 };
        let (ty, path, value) = match pick {
            0..=5 => (Type::Update, vec![], Some(row(r.below(3), n))),
            6..=7 => (Type::Update, vec!["a"], Some(Value::Int(i32::try_from(n % 100).unwrap()))),
            8 => (Type::Update, vec!["b"], Some(Value::Text("other".into()))),
            9 => (Type::Remove, vec!["b"], None),
            _ => (Type::Remove, vec![], None),
        };
        here[k] = !(ty == Type::Remove && path.is_empty());
        W { ty, key, path, value }
    }

    /// One write's bytes, as an ask holds one.
    fn put_write(out: &mut Vec<u8>, w: &W) {
        let key = rows(w.key);
        let rows: Vec<Step<'_>> = key.iter().map(|s| Step::Text(s)).collect();
        let path: Vec<Step<'_>> = w.path.iter().map(|s| Step::Text(s)).collect();
        let value = w.value.as_ref().map(enc);
        put_ask_write(out, w.ty, &rows, &path, None, value.as_deref(), Guard::None);
    }

    /// How the call a step ends does so: the writes its handler hands in,
    /// each a whole set, and how many bytes of text its value holds. With
    /// a write the end waits for the step's commit, so the value is kept;
    /// with none the call is answered at once. Every fifth call throws.
    struct Run {
        writes: Vec<W>,
        value: u64,
    }

    /// A handler's write: a whole set of `value` on known key `key`.
    fn handed(key: u64, value: Value) -> W {
        W { ty: Type::Update, key, path: vec![], value: Some(value) }
    }

    /// A steady run: up to two writes, each a whole set of one of the
    /// three kinds on a known key, and a value of a drawn length. It
    /// draws from a source of its own, so the asks' draw is what it was
    /// before the calls came. A handler's set may land on a key an ask
    /// took out: it adds the row again, and the asks' next write to that
    /// key is then a whole set too, which is never refused.
    fn run(r: &mut Seeded, n: u64) -> Run {
        let writes = (0..r.below(3))
            .map(|_| {
                let kind = r.below(3);
                handed(r.below(KEYS), row(kind, n))
            })
            .collect();
        Run { writes, value: r.below(VALUE + 1) }
    }

    /// The caller: one group, its chunks and effects, the log's batches
    /// not yet applied, the free list of buffers, how many calls it gave,
    /// and the call the last take handed up.
    struct Caller {
        g: Group,
        c: Chunks,
        fx: Effects,
        numbers: [u64; STREAMS],
        /// The numbers of `GONE`'s stream, and of each deriver's in each
        /// output slot.
        gone: u64,
        marks: [[u64; OUTPUTS as usize]; DERIVERS.len()],
        index: u64,
        log: VecDeque<(u64, Vec<u8>)>,
        free: Vec<Vec<u8>>,
        calls: u64,
        running: Option<Reply>,
        answered: u64,
    }

    impl Caller {
        /// One step: `asks` judged; one ask more behind the call the last
        /// take handed up, refused `retry`; a call taken; the call the
        /// last take handed up ended by a hand-in, as `run` says; all of
        /// it sealed into a buffer from the free list, appended and
        /// committed; then the batches more than `LAG` behind applied,
        /// each buffer given back once applied; then a take, which hands
        /// the new call up.
        fn step(&mut self, r: &mut Seeded, asks: &[A], run: &Run) {
            let bytes: Vec<Vec<u8>> = asks
                .iter()
                .map(|a| {
                    let mut out = Vec::new();
                    match a {
                        A::Write(w) => put_write(&mut out, w),
                        A::Gone(k) => put_write(&mut out, &W { ty: Type::Remove, key: *k, path: vec![], value: None }),
                        A::Mark(..) => {}
                    }
                    out
                })
                .collect();
            let mut keys = Keys::new();
            let asks: Vec<kernel::Ask<'_>> = asks
                .iter()
                .zip(&bytes)
                .map(|(a, b)| {
                    let (stream, n, item) = match *a {
                        // A bare mark: a deriver's stream, its own number
                        // in its output slot, and no change.
                        A::Mark(d, slot) => (DERIVERS[d], &mut self.marks[d][usize::from(slot)], Item::Mark(slot)),
                        A::Gone(_) => (GONE, &mut self.gone, Item::Write(Reader::new(b).ask_write(&mut keys).unwrap())),
                        A::Write(_) => {
                            let s = r.below(u64::try_from(STREAMS).unwrap());
                            let n = &mut self.numbers[usize::try_from(s).unwrap()];
                            (s + 1, n, Item::Write(Reader::new(b).ask_write(&mut keys).unwrap()))
                        }
                    };
                    *n += 1;
                    // The number before is 0: a field write refused on a
                    // removed row leaves the mark where it was, and the
                    // writer's next ask is not refused `gap` for it.
                    let parts =
                        AskParts { stream, number: *n, floor: n.saturating_sub(8), copy: 0, before: 0, count: 1, item };
                    kernel::Ask { reply: Reply { link: 1, tag: 2, ask: *n, session: 3 }, parts }
                })
                .collect();
            self.g.step(&mut self.c, Input::Asks(&asks), &mut self.fx);
            // Behind the live call: one ask more, a whole-row set on a
            // known key, in the stream of the call the last take handed
            // up, numbered right past that stream's mark. That call runs
            // and its handler has not ended, and every known key is in
            // the calls' one partition, so the ask is refused `retry`, at
            // once, to its own token (`stream-numbers.16`). It leaves no
            // record and moves no mark, so the step's batch is what it
            // was.
            if self.running.is_some() {
                let mut item = Vec::new();
                put_write(&mut item, &W { ty: Type::Update, key: 0, path: vec![], value: Some(row(0, 0)) });
                let mut keys = Keys::new();
                let token = Reply { link: 1, tag: 2, ask: self.calls + 1, session: 4 };
                let parts = AskParts {
                    stream: CALL_STREAM + self.calls % 2,
                    number: self.calls + 1,
                    floor: 0,
                    copy: 0,
                    before: 0,
                    count: 1,
                    item: Item::Write(Reader::new(&item).ask_write(&mut keys).unwrap()),
                };
                self.g.step(&mut self.c, Input::Asks(&[kernel::Ask { reply: token, parts }]), &mut self.fx);
                let said: Vec<(Reply, u8)> = self.fx.answers.iter().map(|a| (a.reply, a.code)).collect();
                assert_eq!(said, [(token, RETRY)], "the ask behind the live call is refused retry, at once");
            }
            // A call, in the other of the calls' two streams than the call
            // before it, on a known key's row.
            self.calls += 1;
            let token = Reply { link: CALL_LINK, tag: 2, ask: self.calls, session: 3 };
            let key = rows(self.calls % KEYS);
            let mut path = Vec::new();
            put_steps(&mut path, &[Step::Text(&key[0]), Step::Text(&key[1])]);
            let ask = CallAsk {
                reply: token,
                stream: CALL_STREAM + self.calls % 2,
                number: self.calls,
                floor: self.calls.saturating_sub(8),
                copy: 0,
                before: 0,
                rows: Reader::new(&path).steps().unwrap(),
            };
            self.g.step(&mut self.c, Input::Call(ask), &mut self.fx);
            // The call the last take handed up ends, with its writes.
            if let Some(call) = self.running.take() {
                let head = Head { resource: OPTS.resource, group: OPTS.group, link: call.link, ask: call.ask };
                let value = enc(&Value::Text("v".repeat(usize::try_from(run.value).unwrap())));
                let outcome = if call.ask % 5 == 0 {
                    Outcome::Refused { code: 56, reason: &value }
                } else {
                    Outcome::Ended(&value)
                };
                let mut hand = Vec::new();
                put_hand_in(&mut hand, &head, outcome, u64::try_from(run.writes.len()).unwrap());
                for (w, number) in run.writes.iter().zip(1..) {
                    put_number(&mut hand, number);
                    put_write(&mut hand, w);
                }
                self.g.step(&mut self.c, Input::HandIn(&hand), &mut self.fx);
                // With no write the call's take record, committed a step
                // ago, is its newest: the answer goes at once.
                assert_eq!(self.fx.ends.len(), usize::from(run.writes.is_empty()));
                self.answered += u64::try_from(self.fx.ends.len()).unwrap();
            }
            // The seal takes a buffer from the free list: the caller puts it
            // in the effects, and takes the sealed batch out by swap.
            let mut buffer = self.free.pop().unwrap_or_default();
            core::mem::swap(&mut self.fx.batch, &mut buffer);
            self.g.step(&mut self.c, Input::Seal { clock: self.index }, &mut self.fx);
            let mut sealed = Vec::new();
            core::mem::swap(&mut self.fx.batch, &mut sealed);
            assert!(!sealed.is_empty(), "every step's writes seal a batch");
            self.index += 1;
            self.g.step(&mut self.c, Input::Appended { index: self.index, term: 1 }, &mut self.fx);
            self.g.step(&mut self.c, Input::Committed { index: self.index }, &mut self.fx);
            // An end that waited leaves at the commit, with its value.
            if let Some(end) = self.fx.ends.first() {
                assert_eq!(u64::from(end.value.len), run.value + 2, "the value kept, whole");
                self.answered += 1;
            }
            assert_eq!(self.answered + 1, self.calls, "each call but the step's own has ended and been answered, once");
            self.log.push_back((self.index, sealed));
            while self.log.len() > LAG {
                let (index, data) = self.log.pop_front().unwrap();
                self.g.step(&mut self.c, Input::Apply(Entry { index, term: 1, data: &data }), &mut self.fx);
                self.free.push(data);
            }
            // The take hands the window on by swap, and its effects come
            // back at the next step.
            self.g.step(&mut self.c, Input::Take, &mut self.fx);
            assert_eq!(self.fx.calls.len(), 1, "the take hands the step's call up");
            self.running = Some(self.fx.calls[0].reply);
        }

        /// The room of the group's buffers and the caller's that go round:
        /// the free list's, the log's and the effects', the notices, their
        /// bytes before, the rows to read again and their bytes among them.
        fn room(&self) -> u64 {
            let cap = |n: usize| u64::try_from(n).unwrap();
            let free: u64 = self.free.iter().map(|b| cap(b.capacity())).sum();
            let log: u64 = self.log.iter().map(|(_, b)| cap(b.capacity())).sum();
            let notices = cap(self.fx.notices.capacity()) * cap(size_of::<kernel::Notice>())
                + cap(self.fx.before.capacity()) * cap(size_of::<kernel::Span>())
                + cap(self.fx.again.capacity()) * cap(size_of::<kernel::Again>());
            let fx = cap(self.fx.answers.capacity()) * 64 + cap(self.fx.batch.capacity());
            let calls = cap(self.fx.calls.capacity()) * cap(size_of::<kernel::CallUp>());
            let hands = cap(self.fx.hands.capacity()) * cap(size_of::<kernel::HandAnswer>());
            let ends = cap(self.fx.ends.capacity()) * cap(size_of::<kernel::CallEnd>());
            let runs = calls + hands + ends + cap(self.fx.results.capacity());
            self.g.room().steady() + free + log + fx + notices + cap(self.fx.arena.capacity()) + runs
        }
    }

    /// The rounds of steady records the test runs, and the warm-up it
    /// names: the rounds in which a buffer may still grow. Buffers of mixed
    /// room go round the long rows' free list, so their growth falls off
    /// slowly (DESIGN 6, B6's row), and a key index table may double once
    /// for a step whose keys all fall in it (CP3's room, 5.6). On this seed
    /// the last room grew in round 1,766 of 60,000 *(measured after a
    /// review of step D2, with a call taken and a call ended each step and
    /// the handlers' writes whole sets of the three kinds on the known
    /// keys; it was round 1,908 before the calls' writes were drawn so,
    /// measured while writing the test and again at step B8)*; the test
    /// checks the 6,000 rounds after a warm-up of 2,000. Without the
    /// windows of the longest rows first, the window's buffers last grew
    /// in round 2,225 of 8,000 *(measured at B8)*: a window of steady
    /// records reaches its most bytes only when the draw puts enough long
    /// rows in one step. A handler's writes are the same: when those
    /// windows' runs hand in short rows, the buffers a sealed batch goes
    /// round in still grow in rounds 3,173, 4,004 and 4,478 *(measured
    /// after that review)*. So each of those windows also ends a call
    /// whose handler hands in two sets of the longest row. At step D2 the
    /// draw was narrowed instead, to short rows on keys of the handlers'
    /// own, after such a red run; it is put back (DESIGN 5.5).
    const ROUNDS: u64 = 8_000;
    const WARM: u64 = 2_000;

    #[test]
    #[allow(clippy::print_stdout)]
    fn steady_records_grow_no_buffer_after_their_warm_up() {
        let mut r = Seeded(7);
        // The runs' own source.
        let mut runs = Seeded(11);
        let mut caller = Caller {
            g: group(&OPTS),
            c: Chunks::new(),
            fx: Effects::new(),
            numbers: [0; STREAMS],
            gone: 0,
            marks: [[0; OUTPUTS as usize]; DERIVERS.len()],
            index: 0,
            log: VecDeque::with_capacity(LAG + 2),
            free: Vec::with_capacity(LAG + 2),
            calls: 0,
            running: None,
            answered: 0,
        };
        caller.g.step(&mut caller.c, Input::Gained { term: 1, tail: &[] }, &mut caller.fx);
        caller.g.step(&mut caller.c, Input::Listen(true), &mut caller.fx);
        // Not steady: every key made, and every stream noted. Each step
        // takes a call, and each but the first ends one, with no write.
        let plain = Run { writes: Vec::new(), value: 0 };
        for k in 0..KEYS {
            let made = W { ty: Type::Update, key: k, path: vec![], value: Some(row(0, k)) };
            caller.step(&mut r, &writes(vec![made]), &plain);
        }
        for _ in 0..STREAMS * 4 {
            let noted = W { ty: Type::Update, key: 0, path: vec![], value: Some(row(0, 0)) };
            caller.step(&mut r, &writes(vec![noted]), &plain);
        }
        // Not steady: `GONE`'s stream noted, and each deriver's in each
        // output slot.
        caller.step(&mut r, &[A::Gone(NEVER)], &plain);
        for d in 0..DERIVERS.len() {
            for slot in 0..OUTPUTS {
                caller.step(&mut r, &[A::Mark(d, slot)], &plain);
            }
        }
        // Not steady: windows of the longest rows, one a step for as many
        // steps as the apply lags and three more, so each of the two
        // buffers of notices' bytes a take swaps, and the saved copies'
        // bytes, reach the room a window of steady records can need. A
        // random draw comes to it only now and then (DESIGN 6, B8's row).
        let longest = row(1, 39);
        for _ in 0..LAG + 3 {
            let step =
                (0..PER).map(|k| W { ty: Type::Update, key: k, path: vec![], value: Some(longest.clone()) }).collect();
            // And a run of the most writes, two, each a set of the longest
            // row, on two known keys past the window's own, whose end waits
            // with the longest value: the worst a steady run hands in.
            let most =
                Run { writes: vec![handed(PER, longest.clone()), handed(PER + 1, longest.clone())], value: VALUE };
            caller.step(&mut r, &writes(step), &most);
        }
        let places = caller.c.count();
        let mut last = caller.room();
        let mut grew = Vec::new();
        let mut n = 0;
        let mut here = vec![true; usize::try_from(KEYS).unwrap()];
        // The bare marks' steps draw from a source of their own, so the
        // steady writes are drawn as they were.
        let mut m = Seeded(11);
        for round in 0..ROUNDS {
            let step: Vec<W> = (0..PER)
                .map(|_| {
                    n += 1;
                    steady(&mut r, n, &mut here)
                })
                .collect();
            let run = run(&mut runs, n);
            caller.step(&mut r, &writes(step), &run);
            // One round in four: a step of 1 to 4 bare marks at places
            // drawn among 3 to 7 removes of keys never made.
            if m.below(4) == 0 {
                let mut asks: Vec<A> = (0..3 + m.below(5)).map(|k| A::Gone(NEVER + k)).collect();
                for _ in 0..1 + m.below(4) {
                    let at = usize::try_from(m.below(u64::try_from(asks.len()).unwrap() + 1)).unwrap();
                    let d = usize::try_from(m.below(u64::try_from(DERIVERS.len()).unwrap())).unwrap();
                    let slot = u16::try_from(m.below(u64::from(OUTPUTS))).unwrap();
                    asks.insert(at, A::Mark(d, slot));
                }
                // The step takes its call and ends the round's with no
                // write, so that call is answered at once.
                caller.step(&mut m, &asks, &plain);
            }
            let now = caller.room();
            if now != last {
                grew.push((round, caller.g.room()));
                last = now;
            }
        }
        assert_eq!(caller.c.count(), places, "steady records take no new chunk of places");
        // The bare marks were taken, not left out: each deriver's applied
        // mark in each output slot is its last number but those of the two
        // batches the apply lags, at most 8.
        for (d, sent) in caller.marks.iter().enumerate() {
            let mut got = [0u64; OUTPUTS as usize];
            caller.g.marks((DERIVERS[d] & !MARK_STREAM) >> 12, &mut |slot, _, mark| got[usize::from(slot)] = mark);
            for (slot, (&mark, &n)) in got.iter().zip(sent).enumerate() {
                assert!(mark > 0 && mark <= n && n - mark <= 8, "deriver {d}, slot {slot}: mark {mark} of {n} sent");
            }
        }
        let late: Vec<_> = grew.iter().filter(|(round, _)| *round >= WARM).collect();
        println!(
            "cp1 reading: {} rooms grew in {ROUNDS} rounds of {PER} records, the last in round {:?}",
            grew.len(),
            grew.last().map(|g| g.0)
        );
        assert!(late.is_empty(), "rooms grew after the warm-up of {WARM} rounds: {late:?}");
    }

    /// `unknown` (SHAPES 11.7), which a drop answers with.
    const UNKNOWN: u8 = 91;

    /// How the older of two running calls leaves, in the two tests below.
    #[derive(Clone, Copy, Debug)]
    enum Leaves {
        /// Its handler ends, every record of its run committed: it is
        /// answered at once.
        End,
        /// Raft drops the batch that holds its handler's write.
        Drop,
    }

    /// The room of the running calls' names where one call always runs
    /// (DESIGN 2.5). Calls overlap for 60 rounds: each is taken while the
    /// one before still runs, each in a stream of its own, on partitions
    /// whose names differ in length. In each round the older run leaves
    /// by `way` while the newer stays, so the newer run's name must move
    /// down to the buffer's start. A name left where it was still reads
    /// true and changes no answer; but then the names never close up, and
    /// their buffer grows by a name a call. So after the tenth round the
    /// running calls' room must stay what it was. Each way runs alone:
    /// no commit answers a call here, and with `Leaves::End` nothing is
    /// dropped, so no other way's close-up hides a name one way left.
    fn a_run_that_leaves_gives_its_names_room_back(way: Leaves) {
        let mut g = group(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        g.step(&mut c, Input::Gained { term: 1, tail: &[] }, &mut fx);
        let value = enc(&Value::Int(1));
        let mut older: Option<(Reply, String)> = None;
        let mut room = 0;
        for round in 0..60u64 {
            // The call is number 1 of its stream.
            let part = "p".repeat(11 + 12 * usize::try_from(round % 5).unwrap());
            let token = Reply { link: CALL_LINK, tag: 2, ask: round + 1, session: 3 };
            let mut path = Vec::new();
            put_steps(&mut path, &[Step::Text(&part), Step::Text("c")]);
            let rows = Reader::new(&path).steps().unwrap();
            let ask = CallAsk { reply: token, stream: 100 + round, number: 1, floor: 0, copy: 0, before: 0, rows };
            g.step(&mut c, Input::Call(ask), &mut fx);
            assert!(fx.answers.is_empty(), "round {round}: the call is taken, and answers nothing yet");
            // Its take record commits and is applied, the one entry of
            // its round: a batch dropped is no entry. The older call's
            // did a round ago.
            g.step(&mut c, Input::Seal { clock: round }, &mut fx);
            let data = core::mem::take(&mut fx.batch);
            assert!(!data.is_empty(), "round {round}: the take record seals a batch");
            let index = round + 1;
            g.step(&mut c, Input::Appended { index, term: 1 }, &mut fx);
            g.step(&mut c, Input::Committed { index }, &mut fx);
            g.step(&mut c, Input::Apply(Entry { index, term: 1, data: &data }), &mut fx);
            if let Some((old, old_part)) = older.take() {
                let head = Head { resource: OPTS.resource, group: OPTS.group, link: old.link, ask: old.ask };
                let mut hand = Vec::new();
                match way {
                    Leaves::End => {
                        // Its handler handed in nothing, and ends.
                        put_hand_in(&mut hand, &head, Outcome::Ended(&value), 0);
                        g.step(&mut c, Input::HandIn(&hand), &mut fx);
                        let said: Vec<(Reply, u8)> = fx.answers.iter().map(|a| (a.reply, a.code)).collect();
                        assert_eq!(said, [(old, 0)], "round {round}: the end is answered at once");
                    }
                    Leaves::Drop => {
                        // Its handler's write is alone in the batch
                        // dropped: the write is `unknown`, then its call.
                        put_hand_in(&mut hand, &head, Outcome::Goes, 1);
                        put_number(&mut hand, 1);
                        let row = [Step::Text(&old_part), Step::Text("h")];
                        put_ask_write(&mut hand, Type::Update, &row, &[], None, Some(&value), Guard::None);
                        g.step(&mut c, Input::HandIn(&hand), &mut fx);
                        assert!(fx.answers.is_empty(), "round {round}: the write waits");
                        g.step(&mut c, Input::Seal { clock: round }, &mut fx);
                        assert!(!fx.batch.is_empty(), "round {round}: the write seals a batch");
                        g.step(&mut c, Input::Dropped { target: Some(2), tail: &[] }, &mut fx);
                        let said: Vec<(Reply, u8)> = fx.answers.iter().map(|a| (a.reply, a.code)).collect();
                        assert_eq!(said, [(old, UNKNOWN); 2], "round {round}: the write, then its call");
                    }
                }
            }
            // The newer run stays: the take hands it up, once.
            g.step(&mut c, Input::Take, &mut fx);
            let up: Vec<Reply> = fx.calls.iter().map(|u| u.reply).collect();
            assert_eq!(up, [token], "round {round}: the newer call goes up");
            older = Some((token, part));
            let now = g.room().calls;
            if round == 9 {
                room = now;
                assert!(room > 0, "the running calls hold room");
            }
            assert!(round <= 9 || now == room, "round {round}: the names' room grew from {room} to {now}, {way:?}");
        }
    }

    #[test]
    fn where_a_call_always_runs_an_end_answered_at_once_gives_its_names_room_back() {
        a_run_that_leaves_gives_its_names_room_back(Leaves::End);
    }

    #[test]
    fn where_a_call_always_runs_a_drop_gives_its_names_room_back() {
        a_run_that_leaves_gives_its_names_room_back(Leaves::Drop);
    }
}

/// CP1 over `src/consensus/` (spec/SHELL.md 2.6, "CP1 with Raft in Node";
/// as built at H4b): each word of [`MAKES`] in its shipped code, by file,
/// counted, with whether it is on the steady path (each batch, each entry
/// or each Raft message) and why it is there. The batch half's bar is one
/// heap call a batch at most; each steady line here is a call past it, a
/// miss for the owner until the port shares an entry's data (2.6), never a
/// looser bar.
const CONSENSUS: &[(&str, &str, u32, bool, &str)] = &[
    ("mod.rs", "BTreeMap", 9, false, "the copies, and a leader's matches, pins and reads in flight, by key: grown at an open, a new voter or a read-back"),
    ("mod.rs", "BTreeSet", 3, false, "the resources whose copies handed out a row this life: grown at a resource's first row"),
    ("mod.rs", "VecDeque::new", 2, false, "the held answers' queue and the restores' queue, made once; they grow to the most held at once"),
    ("mod.rs", "Vec::new", 9, true, "the drive's lists, made once (7), and room a tick fills (1); each message to a peer is a new buffer, a heap call a message (1, steady)"),
    ("mod.rs", "collect(", 6, false, "the copies' keys at a tick (2), a tail at a gain or a drop (2), a read-back's entries (1), a restore's tail (1)"),
    ("mod.rs", ".clone()", 5, true, "a copy's log handle (1); each entry row's batch and each applied entry's bytes are copied from Raft's entry (2, steady); a restore's batches, copied in (2)"),
    ("mod.rs", "to_vec", 1, false, "a read-back's batches, copied in"),
    ("mod.rs", "with_capacity", 1, false, "a read index's context, one a fresh point"),
    ("mod.rs", "mem::take", 1, true, "the answers to applies, taken and stepped back: the list grows anew each step (steady)"),
    ("mod.rs", "vec!", 1, true, "the drain's list of copies to drain, one a drain (steady)"),
    ("log.rs", "Rc<", 1, false, "the log shared by the copy's RawNode and Node, made at an open"),
    ("log.rs", "Default::default", 2, false, "a new or a restored log's voters"),
    ("log.rs", "to_vec", 2, false, "a new or a restored log's voters"),
    ("log.rs", "Vec::new", 1, false, "no entries: an empty list makes no heap block"),
    ("log.rs", "collect(", 1, false, "a read-back's entries below the floor"),
    ("verbs.rs", "Default::default", 3, false, "a message's absent fields: no heap block"),
    ("verbs.rs", "to_vec", 3, true, "each entry's batch copied out of its frame into Raft's entry (1, steady on a follower); a context (2)"),
    ("verbs.rs", "collect(", 1, true, "an APPEND's entries, one list a message (steady on a follower)"),
    ("verbs.rs", "vec!", 2, false, "a read index's one entry, asked or given"),
    ("ping.rs", "BTreeMap", 2, false, "the member links' times, grown at a new link"),
];

/// The port's own copies left on the steady path after H4b's cut (a
/// `Ready` takes its messages since `perf(raft)` at H4b), each a function
/// of `crates/raft/src` that must still be there, and why it copies: the
/// list CP1 owes until the owner allows the counting allocator (kernel
/// DESIGN 7.3 item 12) or an entry's data is shared.
const PORT_STEADY: &[(&str, &str, &str)] = &[
    (
        "rawnode.rs",
        "fn ready_without_accept",
        "the Ready's entries copied from the unstable log, and its committed entries",
    ),
    (
        "rawnode.rs",
        "fn new_storage_append_msg",
        "the storage append's entries copied from the Ready's, and its answers",
    ),
    ("rawnode.rs", "fn new_storage_apply_msg", "the storage apply's entries copied from the Ready's committed entries"),
    ("rawnode.rs", "fn new_storage_apply_resp_msg", "the apply's answer carries the entries again"),
    ("raft.rs", "fn maybe_send_append", "each follower's APPEND copies the entries out of the log"),
    ("storage.rs", "pub fn append", "the memory storage copies each entry in"),
    ("log.rs", "fn next_committed_ents", "the committed entries copied out of the log"),
];

#[test]
fn consensus_s_heap_calls_are_each_listed_with_a_reason() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/consensus");
    let mut files: Vec<String> =
        fs::read_dir(&src).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    files.sort();
    assert_eq!(files, ["log.rs", "mod.rs", "ping.rs", "verbs.rs"], "a new file of src/consensus/ joins the list");
    let mut found: Vec<(String, &str, u32)> = Vec::new();
    for file in &files {
        let text = fs::read_to_string(src.join(file)).unwrap();
        let shipped = text.split("#[cfg(test)]").next().unwrap();
        for word in MAKES {
            let n = shipped.lines().filter(|l| l.split("//").next().unwrap().contains(word)).count();
            if n > 0 {
                found.push((file.clone(), word, u32::try_from(n).unwrap()));
            }
        }
    }
    let mut want: Vec<(String, &str, u32)> = CONSENSUS.iter().map(|c| (c.0.to_string(), c.1, c.2)).collect();
    found.sort();
    want.sort();
    assert_eq!(found, want, "src/consensus/'s heap words, each listed with its count and its reason");
    let port = Path::new(env!("CARGO_MANIFEST_DIR")).join("../raft/src");
    for (file, item, _) in PORT_STEADY {
        let text = fs::read_to_string(port.join(file)).unwrap();
        assert!(text.contains(item), "the port's {file} no longer has `{item}`: the list moves with it");
    }
    assert!(CONSENSUS.iter().any(|c| c.3), "the steady calls are named");
}
