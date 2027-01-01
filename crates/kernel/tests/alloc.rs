//! CP1 (DESIGN 5.5): no heap call a record in steady state, and none a
//! batch when the caller's buffers come back.
//!
//! Two checks stand in for watching the heap calls (`scan::heap` says why):
//! - in every file a record runs through, from the judge to the apply, no
//!   word that makes or gives back a heap block appears, but in the items
//!   [`LEFT_OUT`] names, each with its reason: a new group's tables, and
//!   what only a new key or a new stream runs (a table grown, a chunk of
//!   places taken). So a record can make a heap call only by growing one
//!   of the group's own buffers past its room;
//! - with the `tally` feature, a group fed steady records, on known keys in
//!   streams already noted: after a warm-up the test names, no buffer's
//!   room grows ([`kernel::Group::room`]). The records are whole-row sets
//!   whose values cross a place's 88 bytes both ways, wide rows of 20 keys,
//!   field writes of a leaf of its own length and of another, field
//!   removes, and removes and re-adds. Each is judged, sealed, appended,
//!   committed and applied from its tail rows, the caller handing each
//!   sealed batch on by swap and giving its buffer back once applied. Each
//!   step takes, with something listening, so each notice carries its row's
//!   bytes and each row edited in a window saves a copy. The sum holds the
//!   window's buffers and the caller's effects, which a take swaps.
//!
//! Each step also takes a call, and gives the one taken the step before a
//! look and its end, both with up to two writes: the end was judged on the
//! step's other writes, so it waits for their commit and its value is kept.
//! Every fifth call throws, and writes nothing. One ask is sent behind a running call, in its stream
//! and to its partition, and must be refused `retry`, so the steady state
//! walks the running calls, compares a name and makes the refusal
//! (`stream-numbers.16`). One round in four is followed by a step of the
//! deriver's bare marks among removes of keys never made, so the warming's
//! map of keyed places is filled with 3 to 7 places.
//!
//! Two tests hold the running calls' names alone: calls overlap round after
//! round, and the older run leaves while the newer stays, by an end
//! answered at once in one and by a drop in the other. A name left behind
//! changes no answer and shows only as room, and the steady state cannot
//! see it: its drops are none, and a commit that answers a call closes
//! every hole an end at once left.

extern crate alloc;

use std::fs;
use std::path::Path;

use scan::heap::{Source, MAKES};

/// The files a record runs through: the door, the judge and its walk of
/// the log end, a call's take and the calls that run, a step, a batch
/// judged whole, the open batch and the seal, the tail, the apply and the
/// fold, the window and the take, and the tables they read and write, the
/// fence table among them.
const FILES: &[&str] = &[
    "group.rs",
    "input.rs",
    "effect.rs",
    "judge.rs",
    "reckon.rs",
    "end_value.rs",
    "calls.rs",
    "run_stream.rs",
    "step.rs",
    "whole.rs",
    "end.rs",
    "batch.rs",
    "tail.rs",
    "apply.rs",
    "apply/run.rs",
    "fold.rs",
    "place.rs",
    "index.rs",
    "overlay.rs",
    "streams.rs",
    "seq.rs",
    "time.rs",
    "big.rs",
    "chunks.rs",
    "rooms.rs",
    "window.rs",
    "shape.rs",
    "fences.rs",
];

/// The items of a file the scan leaves out, by the line that starts each
/// (its indent aside), and why.
const LEFT_OUT: &[(&str, &str, &str)] = &[
    ("index.rs", "pub fn new(key: Key) -> Index {", "a new group's key index"),
    ("index.rs", "fn grow(table: &mut Table) {", "a table grows for new keys, not for a known key's record"),
    (
        "shape.rs",
        "fn grow(&mut self) {",
        "the walk's open table grows only when more keys have records past their applied version than ever before",
    ),
    ("streams.rs", "pub(crate) fn new(key: Key) -> Streams {", "a new group's stream table"),
    ("streams.rs", "fn grow(&mut self) {", "the stream index grows for new streams"),
    ("fences.rs", "pub(crate) fn new(key: Key) -> Fences {", "a new group's fence table"),
    ("fences.rs", "fn grow(&mut self) {", "the fence index grows for new locks, not for a known lock's write"),
    ("fences.rs", "pub(crate) fn applied(&self) -> (Vec<(u16, Span, Version)>, Vec<u8>) {", "the fences copied as a cut opens"),
    ("seq.rs", "pub(crate) fn new(slots: u32) -> Seq {", "a new group's slot sequences"),
    ("chunks.rs", "pub struct Chunks {", "the list of chunks, by its type"),
    ("chunks.rs", "pub fn take(&mut self, after: Option<u32>) -> u32 {", "a new chunk of places, which only new keys reach"),
    ("group.rs", "pub(crate) fn begins_again(&mut self) {", "a group's tables begin again as saved rows load over its rows"),
    ("chunks.rs", "pub fn back(self, chunks: &mut Chunks) {", "a region's chunks given back as its table is lost"),
    ("chunks.rs", "pub fn new(key: Key) -> Share {", "a new group's share of the chunks"),
    ("rooms.rs", "pub(crate) struct Rooms {", "the blocks of its words, by their type"),
    ("rooms.rs", "pub(crate) fn new(key: Key) -> Rooms {", "a group's rooms, made with its first row in groups"),
    ("rooms.rs", "pub(crate) fn add(", "a new place's words, a block a chunk, which only new keys reach"),
    ("window.rs", "pub(crate) fn new() -> Window {", "a new group's window, made once"),
    ("time.rs", "pub(crate) fn new(servers: u32) -> Readings {", "a Node's clock readings, made once"),
    (
        "end_value.rs",
        "fn give_back(keys: &mut Keys) -> bool {",
        "an `equals` compare's blocks past 64 KiB, given back after it by `wire`'s `Keys::give_back_past` and counted (`compares_given_back`), so a round that gives back and takes again shows in the count, which `expand::a_large_equals_compare_gives_its_room_back` reads; none in steady state",
    ),
];

/// Text of a file that holds a word of [`MAKES`] and makes no heap block,
/// passed over with its reason: the file, the text, how many times it is
/// there, why. The count is pinned, so a new site of the same text is
/// read again, not passed over. A buffer taken and not put back makes no
/// word here: `merges_and_room_writes_keep_their_buffers` sees it, as a
/// buffer left with no room.
const NOT_MAKES: &[(&str, &str, usize, &str)] = &[
    ("judge.rs", "self.repeat(", 2, "the judge's own answer to a repeat, `Judge::repeat`, not a slice repeated: a write's and a bare mark's"),
    (
        "whole.rs",
        "core::mem::take(&mut self.whole.key)",
        2,
        "a merge's or a room write's buffer for its records' keys, taken while each is judged and put back before the write ends, on every way out: no block is made, none given back",
    ),
    (
        "end_value.rs",
        "core::mem::take(&mut self.warm.made)",
        1,
        "an op's result, taken while the row after it is made to be measured, near the row's cap only, and put back after",
    ),
    (
        "whole.rs",
        "core::mem::take(&mut self.whole.steps)",
        1,
        "a room write's given rows' steps, taken and put back as the buffer above",
    ),
    (
        "whole.rs",
        "core::mem::take(&mut self.whole.given)",
        1,
        "where each given row's step sits, taken and put back as the buffer above",
    ),
    (
        "whole.rs",
        "core::mem::take(&mut self.whole.going)",
        1,
        "the keys a room write removes, taken while each is judged and put back before its removes end",
    ),
    (
        "step.rs",
        "core::mem::take(&mut self.whole.walked)",
        1,
        "the walk's two buffers, taken while a step looks at a partition's rows and put back after",
    ),
    ("step.rs", "core::mem::replace(&mut self.stood, false)", 1, "whether the end before stood: one flag"),
    (
        "calls.rs",
        "core::mem::take(&mut self.runs)",
        1,
        "the list of running calls, taken while a commit, a drop or a loss walks it and put back with its room",
    ),
    (
        "apply/run.rs",
        "rows_left.clone()",
        2,
        "the walk over the oldest batch's tail rows, copied to look at the next row after a field set one step deep, and to take a run's later rows for its one pass (spec/SURFACE.md 5.14): an iterator over the tail's own rows, which holds no block",
    ),
];

#[test]
fn a_record_runs_through_no_word_that_makes_a_heap_block() {
    let root = env!("CARGO_MANIFEST_DIR");
    for file in FILES {
        let left_out: Vec<_> = LEFT_OUT.iter().filter(|l| l.0 == *file).map(|l| (l.1, l.2)).collect();
        let kept: Vec<_> = NOT_MAKES.iter().filter(|n| n.0 == *file).map(|n| (n.1, n.3)).collect();
        Source::of(root, file).may_grow().none_but(&left_out, &kept);
    }
    // Each item left out is one item, and each text is there as often as
    // its reason was read for.
    let items = LEFT_OUT.iter().map(|&(file, head, _)| (file, head, 1));
    for (file, text, count) in items.chain(NOT_MAKES.iter().map(|&(file, text, count, _)| (file, text, count))) {
        assert!(FILES.contains(&file), "{file} is not read");
        let there = fs::read_to_string(Path::new(root).join("src").join(file)).unwrap().matches(text).count();
        assert_eq!(there, count, "{file}: `{text}` is passed over {count} times, and there {there}");
    }
}

#[cfg(feature = "tally")]
mod common;

/// The names these rows open, each founded in an earlier life, so each
/// opens at once (spec/HEAL.md 2.3, "Wired in Node and `io`").
#[cfg(feature = "tally")]
const KNOWN: &[kernel::Known<'static>] = &[common::kept("orders")];

/// With the `tally` feature: the room of every buffer through steady
/// records.
#[cfg(feature = "tally")]
mod room {
    use alloc::collections::VecDeque;

    use kernel::{CallAsk, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
    use wire::ask::{put_ask_write, AskParts, Guard, Item};
    use wire::change::{put_steps, Step, Type};
    use wire::num::put_varint;
    use wire::record::MARK_STREAM;
    use wire::step::{flag, put_look, put_question, said, End, Question};
    use wire::value::{put_value, Value};
    use wire::{Keys, Reader};

    use super::common::draw::Seeded;
    use super::common::group;

    const OPTS: GroupOpts =
        GroupOpts { resource: [9; 16], group: 2, slots: 16, held: (0, 16), key: kernel::index::Key::FIXED };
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
    /// turn, each taken while the call of the step before still runs.
    const CALL_STREAM: u64 = 5;
    const CALL_LINK: u32 = 7;
    use wire::code::RETRY;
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

    /// The step of the call a round ends: its writes, each a whole set, and
    /// how many bytes of text its value holds. Every fifth call throws.
    struct Run {
        writes: Vec<W>,
        value: u64,
    }

    /// A step's write: a whole set of `value` on known key `key`.
    fn own(key: u64, value: Value) -> W {
        W { ty: Type::Update, key, path: vec![], value: Some(value) }
    }

    /// A steady run: up to two writes, each a whole set of one of the
    /// three kinds on a known key, and a value of a drawn length. It
    /// draws from a source of its own, so the asks' draw is what it was
    /// before the calls came. A step's set may land on a key an ask
    /// took out: it adds the row again, and the asks' next write to that
    /// key is then a whole set too, which is never refused.
    fn run(r: &mut Seeded, n: u64) -> Run {
        let writes = (0..r.below(3))
            .map(|_| {
                let kind = r.below(3);
                own(r.below(KEYS), row(kind, n))
            })
            .collect();
        Run { writes, value: r.below(VALUE + 1) }
    }

    /// A question's bytes read, as Node reads them.
    fn asked(bytes: &[u8]) -> Question<'_> {
        Reader::new(bytes).question(&mut Keys::new()).expect("a test's question reads strictly")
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
        /// last take handed up asking a look and ending, as `run` says; all of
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
            // The batches sealed and not yet applied, through the door.
            self.g.step_held(&mut self.c, Input::Asks(&asks), &self.log, &mut self.fx);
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
                let ask = [kernel::Ask { reply: token, parts }];
                self.g.step_held(&mut self.c, Input::Asks(&ask), &self.log, &mut self.fx);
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
                let value = enc(&Value::Text("v".repeat(usize::try_from(run.value).unwrap())));
                let throws = call.ask % 5 == 0;
                let writes = if throws { &[][..] } else { &run.writes };
                let end = End { code: if throws { 56 } else { 0 }, value: &value };
                for end in [None, Some(&end)] {
                    let mut b = Vec::new();
                    let flags = if end.is_none() { flag::FIRST } else { 0 };
                    put_question(&mut b, (call.link, call.ask), flags, end, u64::try_from(writes.len()).unwrap());
                    for w in writes {
                        put_write(&mut b, w);
                    }
                    if end.is_none() {
                        // The calls' partition, with every known row in it.
                        let mut part = Vec::new();
                        put_steps(&mut part, &[Step::Text(&rows(0)[0])]);
                        put_varint(&mut b, 1);
                        put_look(&mut b, true, &part);
                    }
                    self.g.step_held(&mut self.c, Input::Step(asked(&b)), &self.log, &mut self.fx);
                    assert_eq!(self.fx.said[0], said::STANDS);
                    assert!(self.fx.ends.is_empty(), "the end waits for the writes before it");
                }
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
            let ends = cap(self.fx.ends.capacity()) * cap(size_of::<kernel::CallEnd>());
            let runs = calls + ends + cap(self.fx.results.capacity()) + cap(self.fx.said.capacity());
            self.g.room().steady() + free + log + fx + notices + cap(self.fx.arena.capacity()) + runs
        }
    }

    /// The rounds of steady records the test runs, and the warm-up it
    /// names: the rounds in which a buffer may still grow. Buffers of mixed
    /// room go round the long rows' free list, so their growth falls off
    /// slowly (DESIGN 6, B6's row), and a key index table may double once
    /// for a step whose keys all fall in it (CP3's room, 5.6). On this seed
    /// the last room grew in round 1,766 of 60,000. Two draws keep it so:
    /// the windows of the longest rows come first, since a window reaches
    /// its most bytes only when the draw puts enough long rows in one step
    /// (without them a buffer grew in round 2,225); and each of those
    /// windows ends a call whose step has two sets of the longest
    /// row (without that, in round 4,478).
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
            let most = Run { writes: vec![own(PER, longest.clone()), own(PER + 1, longest.clone())], value: VALUE };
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

    use wire::code::UNKNOWN;

    /// How the older of two running calls leaves, in the two tests below.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
                let end = End { code: 0, value: &value };
                let (mut b, wrote) = (Vec::new(), u64::from(way == Leaves::Drop));
                put_question(&mut b, (old.link, old.ask), flag::FIRST, Some(&end), wrote);
                let said = |fx: &Effects| fx.answers.iter().map(|a| (a.reply, a.code)).collect::<Vec<(Reply, u8)>>();
                match way {
                    Leaves::End => {
                        // Its step wrote nothing, and nothing waits.
                        g.step(&mut c, Input::Step(asked(&b)), &mut fx);
                        assert_eq!(said(&fx), [(old, 0)], "round {round}: the end is answered at once");
                    }
                    Leaves::Drop => {
                        // Its step's write is alone in the batch dropped.
                        let row = [Step::Text(&old_part), Step::Text("h")];
                        put_ask_write(&mut b, Type::Update, &row, &[], None, Some(&value), Guard::None);
                        g.step(&mut c, Input::Step(asked(&b)), &mut fx);
                        assert!(fx.answers.is_empty(), "round {round}: the end waits");
                        g.step(&mut c, Input::Seal { clock: round }, &mut fx);
                        assert!(!fx.batch.is_empty(), "round {round}: the write seals a batch");
                        g.step(&mut c, Input::Dropped { target: Some(2), tail: &[] }, &mut fx);
                        assert_eq!(said(&fx), [(old, UNKNOWN)], "round {round}: the call");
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

    /// CP1 with whole batches through Raft (spec/SHELL.md 2.6): three
    /// Nodes in a ring, every frame carried at once and every
    /// flush landing at once. The leader of the known keys' group takes
    /// `PER` steady writes a step from a client link, as the group's
    /// steady test draws them, each an ask of its own in one frame; the
    /// step's batch is proposed, sent, answered, committed and applied on
    /// all three, each Node takes what its main thread is owed, and each
    /// ticks once a step. After a warm-up of [`WARM`] steps, in none of
    /// the three does Node's own room grow, nor the groups' room, both
    /// read by [`kernel::Node::room`], in [`STEPS`] steps in all.
    ///
    /// As first written the test drew its steps unlike the group's own
    /// test in two ways, which its first run showed: its writers never
    /// raised their floor, so each stream kept every answer, and it had no
    /// warm-up of its worst case, the windows of the longest rows. Both
    /// are as the group's test has them now. The groups' long rows'
    /// buffers are read apart and printed, not held: they grew a buffer at
    /// steps 2,014, 2,624, 2,844 and 6,469 of a run of 8,000, the open
    /// point that their warm-up holds for one draw (kernel DESIGN 7.2,
    /// "CP1's warm-up holds for one draw"), which this draw meets too
    /// (spec/SHELL.md 2.6).
    mod through_raft {
        use alloc::collections::VecDeque;

        use kernel::{name_hash, Dials, LineCall, Node, NodeIn, NodeOpts, NodeOut, Tape};
        use wire::answer::{Member, DONE};
        use wire::ask::{begin_ask, AskHead, AskKind, NO_PATH};
        use wire::frame::{self, end_message, ANSWER};
        use wire::link::Role;
        use wire::raft::{self as rv, Kind, Raft};
        use wire::Keys;

        use super::super::common::peers::hello;
        use super::super::common::IN_GROUPS;
        use super::{put_write, steady, Seeded, KEYS, PER, STREAMS};

        const IDS: [[u8; 16]; 3] = [[1; 16], [2; 16], [3; 16]];
        const THREE: [Member<'static>; 3] = [
            Member { peer: 1, id: IDS[0], address: "a:1" },
            Member { peer: 2, id: IDS[1], address: "b:2" },
            Member { peer: 3, id: IDS[2], address: "c:3" },
        ];
        const CLIENT: u32 = 100;
        const NAME: &str = "orders";
        /// The steps of the warm-up, and all the steps.
        const WARM: u64 = 500;
        const STEPS: u64 = WARM + 2_000;

        /// Three Nodes, their frames on the way, and the leader each group's
        /// `APPEND`s named last.
        struct Ring {
            nodes: Vec<(Node, Tape, NodeOut)>,
            wire: VecDeque<(u32, u32, Vec<u8>)>,
            leaders: [Option<u32>; 2],
            /// The client's answers `done`, and every answer.
            done: u64,
            answers: u64,
            /// Each Node's take buffer.
            take: Vec<Vec<u8>>,
            /// Each Node's durable mark.
            durable: [u64; 3],
        }

        impl Ring {
            fn new() -> Ring {
                super::super::common::arm();
                let mut nodes = Vec::new();
                for (n, me) in IDS.iter().enumerate() {
                    let o = NodeOpts {
                        project: "shop",
                        member: *me,
                        disk: *me,
                        seed: [u8::try_from(n).unwrap() + 1; 16],
                        index_key: kernel::index::Key::FIXED,
                        members: &THREE,
                        disks: &[],
                        dials: flow::Dials::default(),
                        fresh_ms: 20,
                        session_ms: 1_500,
                        election_ms: 10,
                        consensus: Dials { tick_ms: 1, members_vote: true, ..Dials::default() },
                        threads: kernel::Threads::One,
                        ids: crate::KNOWN,
                        one_box: true,
                    };
                    nodes.push((Node::new(&o), Tape::off(), NodeOut::default()));
                }
                let mut ring = Ring {
                    nodes,
                    wire: VecDeque::new(),
                    leaders: [None; 2],
                    done: 0,
                    answers: 0,
                    take: vec![vec![0; 1 << 20]; 3],
                    durable: [0; 3],
                };
                for n in 0..3u32 {
                    ring.step(n, NodeIn::Line(LineCall::Open { name: NAME, options: IN_GROUPS }));
                    for m in (0..3u32).filter(|&m| m != n) {
                        let h = hello(Role::Member, IDS[m as usize]);
                        ring.step(n, NodeIn::LinkUp { link: m + 1, hello: &h });
                    }
                    ring.step(n, NodeIn::LinkUp { link: CLIENT, hello: &hello(Role::Client, [0; 16]) });
                }
                ring
            }

            /// One step of server `n`, then each frame it sent carried, and
            /// each flush landed, until all is quiet.
            fn step(&mut self, n: u32, i: NodeIn<'_>) {
                self.one(n, i);
                while let Some((to, link, f)) = self.wire.pop_front() {
                    self.one(to, NodeIn::Frame { link, bytes: &f });
                }
            }

            fn one(&mut self, n: u32, i: NodeIn<'_>) {
                let (node, tape, out) = &mut self.nodes[n as usize];
                node.step(i, tape, out);
                assert_eq!(out.closed, [], "server {n} closed a link");
                let (last, looks) = (out.rows.last().map(|r| r.chain), !out.looks.is_empty());
                for (link, f) in &out.frames {
                    let messages = frame::read(f, frame::CAP).unwrap();
                    if *link == CLIENT {
                        for m in messages.messages() {
                            assert_eq!(m.verb, ANSWER);
                            let a = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
                            self.answers += 1;
                            self.done += u64::from(a.code == DONE);
                        }
                        continue;
                    }
                    for m in messages.messages() {
                        if let Ok(Raft::Append(a)) = rv::read(m.verb, m.flags, m.body, rv::MOST) {
                            let h = a.fields.head;
                            if a.fields.kind != Kind::ReadIndex {
                                self.leaders[usize::from(h.group.group)] = Some(u32::try_from(h.from - 1).unwrap());
                            }
                        }
                    }
                    self.wire.push_back((link - 1, n + 1, f.clone()));
                }
                // Each flush lands at once: the mark moves to the last row
                // handed out, if it is past the mark. So does each look, the
                // mark once more.
                if let Some(chain) = last.filter(|&c| c > self.durable[n as usize]) {
                    self.durable[n as usize] = chain;
                    self.one(n, NodeIn::Durable { chain });
                }
                if looks {
                    self.one(n, NodeIn::Durable { chain: self.durable[n as usize] });
                }
            }

            /// A tick at `ms` on every server, and each server's take until
            /// it gives nothing.
            fn tick(&mut self, ms: u64) {
                for n in 0..3u32 {
                    self.step(n, NodeIn::Tick { steady_ns: ms * 1_000_000, wall_ms: 1_700_000_000_000 + ms });
                    loop {
                        let mut buf = core::mem::take(&mut self.take[n as usize]);
                        self.step(n, NodeIn::Line(LineCall::Take(&mut buf)));
                        self.take[n as usize] = buf;
                        if self.nodes[n as usize].2.line == 0 {
                            break;
                        }
                    }
                }
            }

            fn room(&self) -> Vec<(u64, u64, u64)> {
                self.nodes.iter().map(|(node, ..)| node.room()).collect()
            }
        }

        #[test]
        #[allow(clippy::print_stdout)]
        fn whole_batches_through_raft_grow_no_buffer_after_their_warm_up() {
            let mut ring = Ring::new();
            let id = name_hash("shop", NAME);
            // The known keys' partition, and so its group.
            let slot = wire::slot::slot_of(b"part", 4095);
            let group = usize::from(slot >= 2048);
            let mut ms = 0;
            while ring.leaders[group].is_none() {
                ring.tick(ms);
                ms += 1;
                assert!(ms < 200, "no leader in 200 ms");
            }
            let mut r = Seeded(7);
            let mut here = vec![true; usize::try_from(KEYS).unwrap()];
            let mut numbers = [0u64; STREAMS];
            let (mut asks, mut n) = (0u64, 0u64);
            // A frame of `PER` asks: steady writes, or, from key `made` on,
            // whole sets of a short row (`kind` 0) or of the longest (1).
            let mut frame_of = |r: &mut Seeded, made: Option<u64>, here: &mut [bool], kind: u64| {
                let mut f = Vec::new();
                frame::begin(&mut f);
                for k in 0..PER {
                    let w = match made {
                        Some(base) => super::W {
                            ty: wire::change::Type::Update,
                            key: (base + k) % KEYS,
                            path: vec![],
                            value: Some(if kind == 0 { super::row(0, k) } else { super::row(1, 39) }),
                        },
                        None => {
                            n += 1;
                            steady(r, n, here)
                        }
                    };
                    asks += 1;
                    let s = usize::try_from(asks % u64::try_from(STREAMS).unwrap()).unwrap();
                    numbers[s] += 1;
                    // Every ask before is answered within its step, so the
                    // floor is the ask's own number.
                    let head = AskHead {
                        ask: asks,
                        kind: AskKind::Write,
                        resource: id,
                        check: None,
                        stream: u64::try_from(s).unwrap() + 1,
                        number: numbers[s],
                        floor: numbers[s],
                        copy: 0,
                        call_id: asks,
                        time_left: 1_000,
                        before: numbers[s] - 1,
                        stage: 0,
                        path: NO_PATH,
                        count: 1,
                    };
                    let at = begin_ask(&mut f, &head);
                    put_write(&mut f, &w);
                    end_message(&mut f, at, 0).unwrap();
                }
                frame::seal(&mut f, 1, &[]).unwrap();
                f
            };
            for base in (0..KEYS).step_by(usize::try_from(PER).unwrap()) {
                let leader = ring.leaders[group].unwrap();
                let f = frame_of(&mut r, Some(base), &mut here, 0);
                ring.step(leader, NodeIn::Frame { link: CLIENT, bytes: &f });
                ring.tick(ms);
                ms += 1;
            }
            // Not steady, as in the group's own test: windows of the
            // longest rows, here on every known key in turn, so the buffers
            // a batch goes round in and the long rows' reach the room a
            // steady step can need.
            for i in 0..u64::try_from(super::LAG).unwrap() + 3 {
                let leader = ring.leaders[group].unwrap();
                let f = frame_of(&mut r, Some((i * PER) % KEYS), &mut here, 1);
                ring.step(leader, NodeIn::Frame { link: CLIENT, bytes: &f });
                ring.tick(ms);
                ms += 1;
            }
            let mut last = ring.room();
            let mut grew = Vec::new();
            for step in 0..STEPS {
                let leader = ring.leaders[group].unwrap();
                let f = frame_of(&mut r, None, &mut here, 0);
                ring.step(leader, NodeIn::Frame { link: CLIENT, bytes: &f });
                ring.tick(ms);
                ms += 1;
                let now = ring.room();
                for (n, (was, is)) in last.iter().zip(&now).enumerate() {
                    if was.0 != is.0 {
                        grew.push(("groups", step, n, is.0));
                    }
                    if was.1 != is.1 {
                        grew.push(("long rows", step, n, is.1));
                    }
                    if was.2 != is.2 {
                        grew.push(("node", step, n, is.2));
                    }
                }
                last = now;
            }
            assert_eq!(ring.leaders[group], Some(ring.leaders[group].unwrap()), "one leader throughout");
            assert_eq!(ring.done, ring.answers, "every write answered done");
            assert_eq!(
                ring.done,
                STEPS * PER + KEYS + (u64::try_from(super::LAG).unwrap() + 3) * PER,
                "every write answered"
            );
            let applied: Vec<u64> =
                (0..3).map(|n| ring.nodes[n].0.group(1, u16::try_from(group).unwrap()).unwrap().0.applied()).collect();
            assert!(applied.iter().all(|&a| a > STEPS), "every server applied the batches: {applied:?}");
            let last_of = |what: &str| grew.iter().filter(|g| g.0 == what).map(|g| g.1).max();
            println!(
                "cp1 reading through raft: {} rooms grew in {STEPS} steps of {PER} writes; the last: Node's own in \
                 step {:?}, the groups' in step {:?}, their long rows' buffers in step {:?}",
                grew.len(),
                last_of("node"),
                last_of("groups"),
                last_of("long rows")
            );
            let late: Vec<_> = grew.iter().filter(|g| g.0 != "long rows" && g.1 >= WARM).collect();
            assert!(late.is_empty(), "rooms grew after the warm-up of {WARM} steps: {late:?}");
            // The reading above sees a room at two step ends: a list let go
            // and made again inside a step shows the same number. The drive
            // samples its lists when Node's settle begins and ends, and
            // counts the settles that ended with less room than they began.
            let fell: Vec<u64> = ring.nodes.iter().map(|(node, ..)| node.fell()).collect();
            assert_eq!(fell, [0, 0, 0], "a list of the drive let go of its room and made it again");
        }
    }
}

/// CP1 over `src/consensus/` (spec/SHELL.md 2.6): each word of [`MAKES`]
/// in its shipped code, by file, counted, with whether it is a heap call on
/// the steady path (each batch, each entry or each Raft message) and why it is
/// there. The batch half's bar is one heap call a batch at most, the
/// buffer Raft keeps; each steady line here is a call past it, a miss for
/// the owner, never a looser bar.
const CONSENSUS: &[(&str, &str, u32, bool, &str)] = &[
    ("mod.rs", "BTreeMap", 15, false, "the copies, what one made again answers its leader, and a leader's matches, pins, reads in flight and saved rows on their way, by key: grown at an open, a close, a new voter, a read-back or a send; how many rows each resource's copies handed out this life (2 of the 13): grown at a resource's first row"),
    ("mod.rs", "VecDeque::new", 2, false, "the held answers' queue and the restores' queue, made once; they grow to the most held at once"),
    ("mod.rs", "Vec::new", 20, false, "the drive's lists, made once (13), the copies' voters, empty until they are known (1), the home copies that found, which grow at an open of one (1), the test's transfers owed, which grow only with its dial (1), and its turns, which grow at an open (1), each kept with its room; a tick's list of the voters' progress (1), once a tick; the votes an election asks for and a founder's first appends, held until the rows they rest on are flushed (1); a copy's config entries, made at its start, grown at a config entry (1)"),
    ("mod.rs", "collect(", 4, false, "a tail at a gain or a drop (2), a read-back's entries (1), the servers' Raft ids at the drive's making (1)"),
    ("mod.rs", ".clone()", 3, false, "a copy's log handle (1); an applied entry's handle, a count and no heap block (1); with the tally only, once the world asks, each batch sealed, kept for its `after-lapse` monitor (1; no server's build has it)"),
    ("mod.rs", "to_vec", 1, true, "each entry row's batch, copied out of the entry's handle, since a row goes to the journal's thread and a handle cannot (steady, on every copy)"),
    ("mod.rs", "vec!", 1, false, "the turns of the Raft tick, made once"),
    ("mod.rs", "with_capacity", 1, false, "a read index's context, one a fresh point asked here or by a follower"),
    ("mod.rs", "mem::take", 6, false, "the kept lists taken out of the drive while it calls itself and put back with their room (5), and a turn's keys while its copies tick (1): no heap block"),
    ("fill.rs", "Default::default", 2, false, "a made-up snapshot message's absent fields: no heap block"),
    ("fill.rs", "vec!", 1, false, "its config's one voter, once for each saved rows that came whole"),
    ("fill.rs", "collect(", 1, false, "the copies' keys, at a member link's end"),
    ("replay.rs", "collect(", 2, false, "the voters and learners of a save's config"),
    ("replay.rs", "Vec::new", 1, false, "a save's config has no outgoing voters: an empty list makes no heap block"),
    ("log.rs", "Rc<", 1, false, "the log shared by the copy's RawNode and Node, made at an open"),
    ("log.rs", ".clone()", 1, false, "an entry's data handle kept beside its size for the judge's door: a count on the entry's shared bytes, no heap block"),
    ("log.rs", "Vec::new", 1, false, "no entries: an empty list makes no heap block"),
    ("log.rs", "collect(", 1, false, "a read-back's entries below the floor"),
    ("config.rs", ".clone()", 3, false, "a config's three lists in Raft's form, at an open, a restore or a config entry applied; the voters a joint config leaves are none but between growth's joint change and its leave: no heap block"),
    ("config.rs", "Default::default", 3, false, "Raft's absent fields of a config, of a change and of a joint change: no heap block"),
    ("config.rs", "to_vec", 2, false, "a config's voters, at an open under the members' dial (1); the batch of a restore's or a read-back's row, copied in (1)"),
    ("config.rs", "vec!", 1, false, "a joint change's two voters, at its proposal and its apply, once in a group's life; the apply copies the voters it leaves too"),
    ("rows.rs", "to_vec", 1, false, "a journal row's batch, copied out as Node's row at boot or a read-back (a shell's call, not Node's step)"),
    ("verbs.rs", "Default::default", 3, false, "a message's absent fields: no heap block"),
    ("verbs.rs", "to_vec", 3, true, "each entry's batch copied out of its frame, whose buffer the link reuses, into the entry's handle: the copy and the handle, two heap calls a batch (1, steady on a follower); a context (2)"),
    ("verbs.rs", "collect(", 1, true, "an APPEND's entries, one list a message (steady on a follower)"),
    ("verbs.rs", "vec!", 2, false, "a read index's one entry, asked or given"),
    ("voice.rs", "Box", 3, false, "a word to a peer about a fresh read, boxed while it waits for its look: once a read a peer asks (2, and its import)"),
    ("voice.rs", "to_vec", 2, false, "the context another start of the root gave with its read index, kept until its index is known and given back with it: once a fresh read a follower asks"),
    ("voice.rs", "vec!", 1, false, "such an ask's or answer's one entry"),
    ("voice.rs", ".into()", 1, false, "the entry's handle on its context"),
    ("voice.rs", "Default::default", 2, false, "such a message's and its entry's absent fields: no heap block"),
    ("peers.rs", "Default::default", 1, false, "a voter's change's absent fields, once a copy that started with none at its voters' coming: no heap block"),
    ("ping.rs", "BTreeMap", 2, false, "the member links' times, grown at a new link"),
    ("hush.rs", "Box", 3, false, "the quiet copies' shared part, boxed once at the drive's making so the drive moves no more bytes at each settle"),
    ("mod.rs", "Box", 1, false, "the drive's boxed quiet part: no heap call past its making"),
    ("hush.rs", "Vec::new", 8, false, "the quiet copies' lists, made once, each kept with its room (5), and the other voters' ids and numbers and each server's ping time, empty until the voters are known (3)"),
    ("hush.rs", "VecDeque::new", 1, false, "the made-up messages' queue, made once; it grows to the most made in one step"),
    ("hush.rs", "Default::default", 2, false, "a made-up message's absent fields: no heap block"),
    ("hush.rs", "collect(", 1, false, "the copies' keys, at a member link's up"),
    ("hush.rs", "mem::take", 1, false, "the list of copies whose turns move, taken out while they move and put back with its room: no heap block"),
];

/// The port's heap calls on the steady path, each a function of
/// `crates/raft/src` that must still be there, and why it makes one: the
/// list CP1 owes until the owner allows the counting allocator (kernel
/// DESIGN 7.3 item 12). Each is a list of handles: no batch's bytes are
/// copied in the port.
const PORT_STEADY: &[(&str, &str, &str)] = &[
    ("rawnode.rs", "pub fn propose", "the proposal's list of one entry (Go's `MsgProp`), and the entry's handle, which the sealed buffer is moved into"),
    ("raft.rs", "fn maybe_send_append", "each follower's APPEND list, from the log's entries"),
    ("log.rs", "fn next_committed_ents", "the committed entries' list, the log's slice of the storage's entries"),
    (
        "rawnode.rs",
        "fn new_storage_append_msg",
        "the storage append's list of the Ready's entries, and its answers' list, which the message owns as etcd's does",
    ),
    ("rawnode.rs", "fn new_storage_apply_msg", "the storage apply's list of the committed entries, and its answer's"),
    ("rawnode.rs", "fn new_storage_apply_resp_msg", "the apply's answer carries the entries' list again"),
    ("storage.rs", "pub fn compact", "the memory storage's new list at each compaction (Go's `Compact`), once a tick that raises a floor"),
];

#[test]
fn consensus_s_heap_calls_are_each_listed_with_a_reason() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/consensus");
    let mut files: Vec<String> =
        fs::read_dir(&src).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    files.sort();
    assert_eq!(
        files,
        [
            "config.rs",
            "dials.rs",
            "fill.rs",
            "grant.rs",
            "hush.rs",
            "log.rs",
            "mod.rs",
            "peers.rs",
            "ping.rs",
            "replay.rs",
            "rows.rs",
            "verbs.rs",
            "voice.rs"
        ],
        "a new file of src/consensus/ joins the list"
    );
    let mut found: Vec<(String, &str, u32)> = Vec::new();
    for file in &files {
        let text = fs::read_to_string(src.join(file)).unwrap();
        let shipped = scan::shipped(&text).unwrap();
        for word in MAKES {
            let n = shipped.iter().filter(|l| l.bare.contains(word)).count();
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

/// With the `tally` feature: merges and room writes in steady state make no
/// heap call, and put back each of the four buffers they take out of the
/// batch's room (DESIGN 5.5, CP1; spec/SURFACE.md 5.9). The heap scan
/// passes over those takes by text; a buffer not put back is seen here, as
/// a buffer with no room, even when no round grows one.
///
/// After a warm-up at the largest sizes, each round is a `room.set` that
/// gives some rows and removes the others, a take, a merge of a drawn count
/// of keys, a `room.remove()` and a take, each ask judged, sealed,
/// appended, committed and applied. A merge of two keys or more is followed, in its batch, by a
/// field write on the merged row, whose read folds the merge's sets as one
/// run (`wire::edit::set_each`, SURFACE 5.12), and the apply folds each
/// merge's run in one pass too (5.14): every such round is seen to fold a
/// run. The judge's rooms, the walk's, the apply's and the window's with the
/// effects' a take swaps with (rows made, made and removed, and removed,
/// 5.15) are held as the warm-up left them; its warm-up takes a round for
/// each merge size, since the apply's run reads its row once. It runs with
/// nothing listening and with a listener.
#[cfg(feature = "tally")]
mod expand {
    use kernel::{Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};
    use wire::ask::{put_ask_op_write, put_ask_room_write, put_ask_write, AskParts, Guard, Item};
    use wire::change::{Step, Type};
    use wire::op::Op;
    use wire::value::{put_value, Value};
    use wire::{Keys, Reader};

    use super::common::group;

    const OPTS: GroupOpts =
        GroupOpts { resource: [9; 16], group: 2, slots: 16, held: (0, 16), key: kernel::index::Key::FIXED };
    /// The most rows a `room.set` gives, and keys a merge sets.
    const ROWS: u64 = 12;
    const KEYS: u64 = 10;

    /// One group, judging one ask a step, each step sealed and applied.
    struct G {
        g: Group,
        c: Chunks,
        fx: Effects,
        keys: Keys,
        next: u64,
        index: u64,
        /// The rooms after the warm-up, which every ask must leave as they
        /// are.
        want: Option<kernel::tally::Room>,
        /// After the warm-up, the window's room with the effects' a take
        /// swaps with it, which every take must leave as it is.
        window: Option<u64>,
    }

    fn enc(v: &Value) -> Vec<u8> {
        let mut out = Vec::new();
        put_value(&mut out, v);
        out
    }

    /// An object of `n` keys, each a short object.
    fn object(n: u64, prefix: &str, round: u64) -> Value {
        let row = |k: u64| Value::Object(vec![("a".into(), Value::Int(i32::try_from(round % 100 + k).unwrap()))]);
        Value::Object((0..n).map(|k| (format!("{prefix}{k:02}"), row(k))).collect())
    }

    impl G {
        /// A leader, with a listener from its first take when `listen`.
        fn new(listen: bool) -> G {
            let mut g = G {
                g: group(&OPTS),
                c: Chunks::new(),
                fx: Effects::new(),
                keys: Keys::new(),
                next: 1,
                index: 1,
                want: None,
                window: None,
            };
            g.g.step(&mut g.c, Input::Gained { term: 1, tail: &[] }, &mut g.fx);
            if listen {
                g.g.step(&mut g.c, Input::Listen(true), &mut g.fx);
                g.take();
            }
            g
        }

        /// The window's room and the effects' a take swaps with it.
        fn window_room(&self) -> u64 {
            use core::mem::size_of;
            let cap = |n: usize| u64::try_from(n).unwrap();
            let fx = &self.fx;
            self.g.room().window
                + cap(fx.notices.capacity() * size_of::<kernel::Notice>())
                + cap(fx.before.capacity() * size_of::<kernel::Span>())
                + cap(fx.again.capacity() * size_of::<kernel::Again>())
                + cap(fx.arena.capacity())
        }

        /// A take: the window's room held as the warm-up left it.
        fn take(&mut self) {
            self.g.step(&mut self.c, Input::Take, &mut self.fx);
            if let Some(want) = self.window {
                assert_eq!(self.window_room(), want, "the window's room as the warm-up left it");
            }
        }

        /// One ask of the write `w`, judged, sealed and applied: taken.
        fn ask(&mut self, w: &[u8]) {
            self.asks(&[w]);
        }

        /// One ask of each write of `ws`, each judged in a step of its own,
        /// then all sealed in one batch and applied: each taken.
        fn asks(&mut self, ws: &[&[u8]]) {
            let mut number = 0;
            for w in ws {
                number = self.next;
                self.next += 1;
                let w = Reader::new(w).ask_write(&mut self.keys).expect("a test's write reads strictly");
                let parts =
                    AskParts { stream: 1, number, floor: 0, copy: 0, before: 0, count: 1, item: Item::Write(w) };
                let ask = kernel::Ask { reply: Reply { link: 3, tag: 4, ask: number, session: 1 }, parts };
                self.g.step(&mut self.c, Input::Asks(&[ask]), &mut self.fx);
                assert!(self.fx.full.is_none(), "every ask fits");
            }
            let index = self.index;
            self.index += 1;
            self.g.step(&mut self.c, Input::Seal { clock: 5 }, &mut self.fx);
            let data = core::mem::take(&mut self.fx.batch);
            self.g.step(&mut self.c, Input::Appended { index, term: 1 }, &mut self.fx);
            self.g.step(&mut self.c, Input::Committed { index }, &mut self.fx);
            assert!(self.fx.answers.iter().all(|a| a.code == 0), "each write taken: {:?}", self.fx.answers);
            self.g.step(&mut self.c, Input::Apply(Entry { index, term: 1, data: &data }), &mut self.fx);
            if let Some(want) = &self.want {
                let room = self.g.room();
                assert_eq!(room.made, want.made, "ask {number}: each buffer put back, none grown");
                assert_eq!(room.whole, want.whole, "ask {number}: the batch's room as the warm-up left it");
                assert_eq!(room.warm, want.warm, "ask {number}: the warm room as the warm-up left it");
                assert_eq!(room.walk, want.walk, "ask {number}: the walk's room as the warm-up left it");
                assert_eq!(room.apply, want.apply, "ask {number}: the apply's room as the warm-up left it");
            }
        }

        /// `room.set` of `rows` rows of the room `part`, or with none
        /// `room.remove()`.
        fn room(&mut self, rows: Option<u64>, round: u64) {
            let value = rows.map(|n| enc(&object(n, "row-", round)));
            let ty = if value.is_some() { Type::Update } else { Type::Remove };
            let mut w = Vec::new();
            put_ask_room_write(&mut w, ty, &[Step::Text("part")], &[], None, value.as_deref(), Guard::None);
            self.ask(&w);
        }

        /// `op.merge` of `keys` keys on the row `[part, row-00]`, an object,
        /// then in the same batch a field write on the merged row, whose
        /// read folds the merge's sets: as one run from two keys.
        fn merge(&mut self, keys: u64, round: u64) {
            let mut w = Vec::new();
            let rows = [Step::Text("part"), Step::Text("row-00")];
            put_ask_op_write(&mut w, false, &rows, &[], &enc(&object(keys, "k", round)), Guard::None, Op::Merge);
            let mut field = Vec::new();
            let value = enc(&Value::Int(i32::try_from(round).unwrap()));
            let path = [Step::Text("k00"), Step::Text("b")];
            put_ask_write(&mut field, Type::Update, &rows, &path, None, Some(&value), Guard::None);
            let runs = self.g.tally().walk_runs;
            self.asks(&[&w, &field]);
            let run = u64::from(keys > 1);
            assert_eq!(self.g.tally().walk_runs - runs, run, "the field write's read folds the merge's sets as a run");
        }

        /// A plain set of `[part, row-00]` to an object, so a merge finds one.
        fn object_row(&mut self, round: u64) {
            let mut w = Vec::new();
            let rows = [Step::Text("part"), Step::Text("row-00")];
            put_ask_write(&mut w, Type::Update, &rows, &[], None, Some(&enc(&object(1, "k", round))), Guard::None);
            self.ask(&w);
        }

        /// One round: the room's rows given whole, then fewer, so the rest
        /// are removed, and a take; a merge; and the room emptied, and a
        /// take.
        fn round(&mut self, rows: u64, keys: u64, n: u64) {
            self.room(Some(ROWS), n);
            self.room(Some(rows), n);
            self.take();
            self.object_row(n);
            self.merge(keys, n);
            self.room(None, n);
            self.take();
        }
    }

    #[test]
    fn merges_and_room_writes_keep_their_buffers() {
        for listen in [false, true] {
            merges_and_room_writes(listen);
        }
    }

    fn merges_and_room_writes(listen: bool) {
        let mut g = G::new(listen);
        // The warm-up, at the largest sizes: the most keys a merge sets,
        // and the most rows given, removed by the next `room.set` and by
        // `room.remove()`, at the smallest values and the largest.
        g.round(1, KEYS, 0);
        g.round(ROWS - 1, KEYS, 1);
        g.round(ROWS - 1, KEYS, 99);
        // A round for each merge size, at the smallest values and the
        // largest: the apply folds a merge's run in one pass, reading its
        // row once (spec/SURFACE.md 5.14), so the largest row short enough
        // to sit in a place, which the field write after the run reads,
        // comes from a merge of a few keys, not of the most.
        for keys in 1..=KEYS {
            g.round(1, keys, 0);
            g.round(1, keys, 99);
        }
        let room = g.g.room();
        assert!(room.made.iter().all(|&r| r > 0), "each of the four buffers has room after the warm-up: {room:?}");
        g.want = Some(room);
        g.window = Some(g.window_room());
        let mut draw = 7u64;
        for n in 2..200 {
            draw = draw.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let rows = 1 + (draw >> 33) % (ROWS - 1);
            let keys = 1 + (draw >> 45) % KEYS;
            g.round(rows, keys, n);
        }
    }

    /// A set of `[part, row]` to `value`, guarded by `equals` of `operand`
    /// when given, which must pass.
    fn guarded(g: &mut G, row: &str, value: &Value, operand: Option<&Value>) {
        let (value, operand) = (enc(value), operand.map(enc));
        let mut w = Vec::new();
        let rows = [Step::Text("part"), Step::Text(row)];
        let guard = operand.as_deref().map_or(Guard::None, Guard::Equals);
        put_ask_write(&mut w, Type::Update, &rows, &[], None, Some(&value), guard);
        g.ask(&w);
    }

    /// `value`'s keys in reverse order, so a compare walks it out of step.
    fn reversed(value: &Value) -> Value {
        let Value::Object(fields) = value else { unreachable!("an object") };
        Value::Object(fields.iter().rev().cloned().collect())
    }

    /// An `equals` compare keeps its members and their order in the
    /// apply's room for keys. Past 64 KiB it gives them back after the
    /// compare, counted, so one large compare does not hold them for the
    /// group's life; under that it keeps them warm (spec/SURFACE.md 5.11;
    /// CP1).
    #[test]
    fn a_large_equals_compare_gives_its_room_back() {
        let mut g = G::new(false);
        let (wide, narrow) = (object(4_000, "k", 0), object(20, "k", 0));
        guarded(&mut g, "wide", &wide, None);
        guarded(&mut g, "narrow", &narrow, None);
        let before = g.g.room().apply;
        guarded(&mut g, "wide", &wide, Some(&reversed(&wide)));
        assert_eq!(g.g.tally().compares_given_back, 1, "the large compare gave its blocks back");
        assert_eq!(g.g.room().apply, before, "nothing of the large compare kept");
        guarded(&mut g, "narrow", &narrow, Some(&reversed(&narrow)));
        let warm = g.g.room().apply;
        assert!(warm > before, "a small compare keeps its blocks: {warm} against {before}");
        for _ in 0..10 {
            guarded(&mut g, "narrow", &narrow, Some(&reversed(&narrow)));
            assert_eq!(g.g.room().apply, warm, "a small compare's blocks kept warm, not made again");
        }
        assert_eq!(g.g.tally().compares_given_back, 1, "a small compare gives nothing back");
    }
}
