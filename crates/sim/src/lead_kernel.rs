//! The kernel's path: [`KernelPath`], what one copy runs when the world
//! runs the kernel in place of the model's path (the kernel's design, 2.8
//! and 2.9).
//!
//! It drives one `kernel::Group` through its door, `Group::step`, and
//! reads the group's views. Its own work is only to turn the world's types
//! into the kernel's and back:
//! - an ask's write into SHAPES 7.5's bytes, read back strictly with
//!   `wire`, and its reply token from the world's names for where the
//!   answer goes;
//! - a call's ask into the parts the kernel's judge reads of it, its row
//!   key written as SHAPES 5.1's list and read back strictly, and a call a
//!   take hands up, which names only its reply token, back into the
//!   world's ask;
//! - the kernel's answers, judgements, notices and view items into the
//!   world's;
//! - the log's entries into the kernel's views over their bytes.
//!
//! Before each call it arms the rule switch: every rule on, or the one
//! rule a plant turns off. Since step B9 that plant is
//! [`Plant::RuleOff`], one id of the design's 4.1 (`KERNEL_PLANTS`); the
//! page's own plants are the model's path's, and the adapter refuses them.
//!
//! What is built: the door, at step B1 of the kernel's build (DESIGN 6),
//! the apply from the log's bytes, at step B4, the judge, at step B5, at
//! step B6 the seal, the batch's place in the log, the commit, the
//! apply from the judge's tail rows and a gain with nothing to fold, at
//! step B7 a gain that folds the log's tail, a loss, a drop and a cut, and
//! at step B8 the take, the listen and the reads as of the last take. The
//! apply from bytes reads and checks each entry's bytes itself, the
//! batch's checksum among them (`batch-checksum.1`), so the adapter checks
//! none. The seal leaves the sealed batch in the effects, and the adapter
//! takes it out by swap, leaving a buffer of the same room for the next
//! seal (DESIGN 2.4). [`KernelPath::open`] and [`KernelPath::waiting`] show
//! a test the open batch and the answers waiting. A take hands on its
//! notices with their bytes copied out of the arena, and a read hands on
//! its bytes copied out of the buffer it lends the kernel. At step D1 a
//! call is judged, by the kernel's own input for it, and a take hands on
//! the calls the kernel hands up: the adapter keeps the ask of each call
//! the kernel took, by its reply token, until a loss. The hand-in's
//! function is not built yet, so a run stops at a hand-in, with a panic
//! that names the input and the step that builds it. The adapter accepts
//! only `kag-c0`, the option stage B builds, with or without calls, since a
//! copy is made with no configuration: the hand-in's bytes are a named
//! panic until their step, so a whole seed runs writes-only, because the
//! run asks for it, and a seed with calls stops at its first hand-in.
//!
//! It shares no code with the plain model (`tests/rules.rs` checks).

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use kernel::{CallAsk, Chunks, Effects, Group, GroupOpts, Input, Reply};
use wire::ask::{put_ask_write, AskParts};
use wire::change::{Step, Type};
use wire::value::{put_value, Value};
use wire::{Keys, Reader};

use crate::lead::{Answer, AnswerOut, Ask, AskBody, Bytes, CallUp, ChangeKind, ClientRule, EndItem, Guard, HandIn};
use crate::lead::{Judged, Kernel, Key, LogEntry, Notice, NumberedVisit, Path, PathTally, Plant, Plantable};
use crate::lead::{RowVisit, StreamOption, TableItem, Taken, Val, Verdict, Version, SLOTS};
use crate::num::ix;

/// The resource the world runs: the simulator's zero resource id, as the
/// plain model writes it in a batch's head.
pub const RESOURCE: [u8; 16] = [0; 16];

/// The one option the kernel's path runs before stage D: `kag-c0`.
pub const BUILT: StreamOption = StreamOption { kernel: Kernel::Kag, client: ClientRule::C0 };

/// One copy of one group, run by the kernel.
#[derive(Debug)]
pub struct KernelPath {
    chunks: Chunks,
    g: Group,
    fx: Effects,
    /// The ask's write, as SHAPES 7.5's bytes, made again for each ask.
    scratch: Vec<u8>,
    /// The write's value, as SHAPES 4's bytes.
    value: Vec<u8>,
    /// The room a strict read keeps a wide object's keys in.
    keys: Keys,
    /// The rule a plant switches off on this copy (`Plant::RuleOff`).
    off: Option<&'static str>,
    /// The world's number of this group, which a call handed up names.
    group: u32,
    /// The ask of each call the kernel took in the term this copy leads
    /// in, by its reply token: a call the kernel hands up names only that
    /// token, and the world wants the ask. A loss empties it; until then
    /// the kernel's own set says which calls run.
    calls: BTreeMap<Reply, Ask>,
}

impl KernelPath {
    /// Arms the rule switch for this copy's call: the planted rule off, or
    /// every rule on. A planted world and a clean one run one after the
    /// other on one thread, so each call sets the switch it needs.
    fn arm(&self) {
        match self.off {
            Some(id) => rule::switch_off(id),
            None => rule::switch_all_on(),
        }
    }

    /// One step through the door, checked as [`door`] checks it.
    fn step(&mut self, i: Input<'_>) {
        door(&mut self.g, &mut self.chunks, &mut self.fx, i);
    }

    /// The step's answers, each as the world sends it.
    fn answers(&self, out: &mut Vec<AnswerOut>) {
        out.extend(self.fx.answers.iter().map(answer_out));
    }

    /// The step's judgements, as the `judge` monitor compares them.
    fn judged(&self) -> Vec<Judged> {
        self.fx.judged.iter().map(judged).collect()
    }
}

impl KernelPath {
    /// The judge's open batch: its records as SHAPES 5.2 writes them, one
    /// after another, and how many there are, before the seal hands them
    /// on as a batch.
    #[must_use]
    pub fn open(&self) -> (Vec<u8>, u32) {
        self.arm();
        let (bytes, count) = self.g.open();
        (bytes.to_vec(), count)
    }

    /// Each answer waiting for a commit, in the order judged, as the world
    /// will send it once what it waits on commits.
    pub fn waiting(&self, out: &mut Vec<AnswerOut>) {
        self.arm();
        self.g.waiting(&mut |a| out.push(answer_out(&a)));
    }
}

impl KernelPath {
    /// E2: judges `asks` handed to the kernel in one step, as a leader's
    /// step hands on all the asks it took, so the kernel warms them
    /// together and judges each at the log end the asks before it left. One
    /// judgement an ask, in order; the answers that go at once go in `out`.
    /// A call comes to the kernel by its own input, so each run of writes
    /// between two calls is one step, and each call a step of its own.
    /// The world judges one ask a call; a test gives several here.
    pub fn judge_all(&mut self, asks: &[Ask], out: &mut Vec<AnswerOut>) -> Vec<Judged> {
        self.arm();
        let mut js = Vec::with_capacity(asks.len());
        for run in asks.chunk_by(|a, b| !a.body.is_call() && !b.body.is_call()) {
            if run[0].body.is_call() {
                js.push(self.call(&run[0], out));
            } else {
                js.extend(self.writes(run, out));
            }
        }
        js
    }

    /// One step of writes: `asks`, none a call, warmed together.
    fn writes(&mut self, asks: &[Ask], out: &mut Vec<AnswerOut>) -> Vec<Judged> {
        let writes: Vec<Vec<u8>> = asks
            .iter()
            .map(|a| {
                let mut w = Vec::new();
                write_of(a, &mut w, &mut self.value);
                w
            })
            .collect();
        let given: Vec<kernel::Ask<'_>> =
            asks.iter().zip(&writes).map(|(a, w)| kernel_ask(a, w, &mut self.keys)).collect();
        door(&mut self.g, &mut self.chunks, &mut self.fx, Input::Asks(&given));
        self.answers(out);
        let j = self.judged();
        assert_eq!(j.len(), asks.len(), "the kernel's path: each ask gives one judgement");
        j
    }

    /// E2: one call through the door, by its own input: the parts the
    /// judge reads of it, its row key as SHAPES 5.1's list. When the
    /// kernel takes it, its ask is kept for the take that hands it up.
    fn call(&mut self, ask: &Ask, out: &mut Vec<AnswerOut>) -> Judged {
        // A root call has no row; the world sends none to a group's kernel.
        let key = ask.body.key().expect("the kernel's path: a root call is never judged by a group's kernel");
        let mut scratch = core::mem::take(&mut self.scratch);
        scratch.clear();
        wire::change::put_steps(&mut scratch, &key_steps(key));
        let rows = Reader::new(&scratch).steps().expect("the kernel's path: a call's row key reads back as SHAPES 5.1");
        let given = CallAsk {
            reply: reply_of(ask),
            stream: ask.stream,
            number: ask.number,
            floor: ask.floor,
            copy: u64::from(ask.copy),
            before: ask.before,
            rows,
        };
        door(&mut self.g, &mut self.chunks, &mut self.fx, Input::Call(given));
        self.scratch = scratch;
        self.answers(out);
        let mut j = self.judged();
        assert_eq!(j.len(), 1, "the kernel's path: one call gives one judgement");
        let j = j.remove(0);
        if j.verdict == Verdict::Call {
            self.calls.insert(reply_of(ask), ask.clone());
        }
        j
    }
}

/// A world's ask's write as SHAPES 7.5's bytes, into `out`; `value` is room
/// for its value's bytes.
fn write_of(ask: &Ask, out: &mut Vec<u8>, value: &mut Vec<u8>) {
    let AskBody::Write(c) = &ask.body else { panic!("the kernel's path: a call is judged by its own input") };
    let rows = key_steps(&c.key);
    let path: Vec<Step<'_>> = c.path.iter().map(|s| Step::Text(text(s))).collect();
    let (ty, value) = match &c.kind {
        ChangeKind::Set(v) => {
            value.clear();
            put_value(value, &value_of(v));
            (Type::Update, Some(value.as_slice()))
        }
        ChangeKind::Remove => (Type::Remove, None),
    };
    let guard = match c.guard {
        Guard::None => wire::ask::Guard::None,
        Guard::Version(v) => wire::ask::Guard::Version(guard_to(v)),
    };
    put_ask_write(out, ty, &rows, &path, None, value, guard);
}

/// The kernel's ask for a world's ask whose write's bytes are `write`, read
/// back strictly; `keys` is the room the read keeps a wide object's keys in.
fn kernel_ask<'a>(ask: &Ask, write: &'a [u8], keys: &mut Keys) -> kernel::Ask<'a> {
    let write =
        Reader::new(write).ask_write(keys).expect("the kernel's path: a world's write reads back as SHAPES 7.5");
    let parts = AskParts {
        stream: ask.stream,
        number: ask.number,
        floor: ask.floor,
        copy: u64::from(ask.copy),
        before: ask.before,
        count: 1,
        write,
    };
    kernel::Ask { reply: reply_of(ask), parts }
}

impl Plantable for KernelPath {
    /// The kernel's plants switch one rule id off (step B9). The page's
    /// plants are the model's path's own forms, so the kernel refuses them
    /// by name, and no run passes with a plant it never planted.
    fn set_plant(&mut self, p: Plant) {
        self.off = match p {
            Plant::None => None,
            Plant::RuleOff(id) => Some(id),
            _ => panic!("the kernel's path: the plant {} is the model's path's; the kernel's plants switch a rule id off (KERNEL_PLANTS)", p.id()),
        };
    }
}

impl Path for KernelPath {
    const BYTES: Bytes = Bytes::Shapes;
    /// The kernel builds no table of running calls in slice 1 (its design,
    /// 2.5 step 1), so a world on this path runs its model with the table
    /// dial off.
    const CALL_TABLE: bool = false;

    fn new_copy(_server: u32, group: u32, opt: StreamOption) -> KernelPath {
        if opt != BUILT {
            panic!("the kernel's path: the option {opt:?} is not built for the kernel; stage B builds kag-c0");
        }
        let group = u16::try_from(group).expect("a group number fits 16 bits");
        KernelPath {
            chunks: Chunks::new(),
            g: Group::new(&GroupOpts { resource: RESOURCE, group, slots: SLOTS }),
            fx: Effects::new(),
            scratch: Vec::new(),
            value: Vec::new(),
            keys: Keys::new(),
            off: None,
            group: u32::from(group),
            calls: BTreeMap::new(),
        }
    }

    fn judge(&mut self, ask: &Ask, out: &mut Vec<AnswerOut>) -> Judged {
        self.arm();
        if ask.body.is_call() {
            return self.call(ask, out);
        }
        let mut scratch = core::mem::take(&mut self.scratch);
        scratch.clear();
        write_of(ask, &mut scratch, &mut self.value);
        let asks = [kernel_ask(ask, &scratch, &mut self.keys)];
        door(&mut self.g, &mut self.chunks, &mut self.fx, Input::Asks(&asks));
        self.scratch = scratch;
        self.answers(out);
        let mut j = self.judged();
        assert_eq!(j.len(), 1, "the kernel's path: one ask gives one judgement");
        j.remove(0)
    }

    fn batch(&mut self, clock: u64) -> Option<Vec<u8>> {
        self.arm();
        // The seal swaps the sealed batch into the effects and opens the
        // next with the buffer it found there (DESIGN 2.4).
        self.step(Input::Seal { clock });
        if self.fx.batch.is_empty() {
            return None;
        }
        // The world's log keeps the entry, as Raft does, so the buffer the
        // next seal takes is a new one, with the room this batch needed:
        // one heap call a batch (2.4).
        let mut sealed = Vec::with_capacity(self.fx.batch.capacity());
        core::mem::swap(&mut sealed, &mut self.fx.batch);
        Some(sealed)
    }

    fn appended(&mut self, index: u64, term: u64) {
        self.arm();
        self.step(Input::Appended { index, term });
    }

    fn dropped(&mut self, target: Option<u32>, tail: &[LogEntry], out: &mut Vec<AnswerOut>) {
        self.arm();
        let tail = entries(tail);
        door(&mut self.g, &mut self.chunks, &mut self.fx, Input::Dropped { target, tail: &tail });
        self.answers(out);
    }

    fn committed(&mut self, c: u64, out: &mut Vec<AnswerOut>) {
        self.arm();
        self.step(Input::Committed { index: c });
        self.answers(out);
    }

    fn apply(&mut self, e: &LogEntry) -> u32 {
        self.arm();
        self.step(Input::Apply(entry(e)));
        self.fx.made
    }

    fn gained(&mut self, term: u64, tail: &[LogEntry]) {
        self.arm();
        let tail = entries(tail);
        door(&mut self.g, &mut self.chunks, &mut self.fx, Input::Gained { term, tail: &tail });
    }

    fn lost(&mut self, out: &mut Vec<AnswerOut>) {
        self.arm();
        self.step(Input::Lost);
        self.answers(out);
        // No call of the term runs on: the kernel answered each above.
        self.calls.clear();
    }

    fn cut(&mut self, from: u64) {
        self.arm();
        self.step(Input::Cut { from });
    }

    fn applied(&self) -> u64 {
        self.arm();
        self.g.applied()
    }

    fn rows(&self, f: &mut RowVisit<'_>) {
        self.arm();
        self.g.rows(&self.chunks, &mut |k, v, b| f(k, version_from(v), b));
    }

    fn table(&self, f: &mut dyn FnMut(TableItem)) {
        self.arm();
        self.g.table(&mut |t| f(table_item(t)));
    }

    fn log_end(&self, f: &mut dyn FnMut(EndItem)) {
        self.arm();
        self.g.log_end(&self.chunks, &mut |e| f(end_item(e)));
    }

    fn tally(&self) -> PathTally {
        self.arm();
        tally_of(&self.g.tally())
    }

    fn hand_in(&mut self, _h: &HandIn, out: &mut Vec<AnswerOut>) -> Vec<Judged> {
        self.arm();
        // The hand-in's bytes (SHAPES 10.2) come with `wire::hand` at step
        // D2, with the kernel's own hand-in: until then the door's panic
        // names that step.
        self.step(Input::HandIn(&[]));
        self.answers(out);
        self.judged()
    }

    fn take(&mut self) -> Taken {
        self.arm();
        self.step(Input::Take);
        let notices = self.fx.notices.iter().map(|n| notice(n, &self.fx.arena)).collect();
        // Each call handed up, as the world's: the ask the kernel took,
        // found again by its reply token, this group and the term.
        let calls = self
            .fx
            .calls
            .iter()
            .map(|c| {
                let ask = self.calls.get(&c.reply).expect("the kernel's path: a call handed up is one this copy took");
                CallUp { ask: ask.clone(), group: self.group, term: c.term }
            })
            .collect();
        Taken { notices, listened: self.fx.listened, calls }
    }

    fn taken(&self) -> u64 {
        self.arm();
        self.g.taken()
    }

    fn read(&self, key: &Key) -> Option<(Version, Vec<u8>)> {
        self.arm();
        let (mut k, mut out) = (Vec::new(), Vec::new());
        wire::change::put_steps(&mut k, &key_steps(key));
        self.g.read(&self.chunks, &k, &mut out).map(|(v, b)| (version_from(v), b.to_vec()))
    }

    fn read_pass(&self, f: &mut NumberedVisit<'_>) {
        self.arm();
        self.g.read_pass(&self.chunks, &mut |row, k, v, b| f(row, k, version_from(v), b));
    }

    fn key_at(&self, row: u32) -> Option<Vec<u8>> {
        self.arm();
        let mut out = Vec::new();
        self.g.key_at(&self.chunks, row, &mut out).map(<[u8]>::to_vec)
    }

    fn listen(&mut self, on: bool) {
        self.arm();
        self.step(Input::Listen(on));
    }
}

/// The parts of a step's effects a `Path` call hands on to the world, as
/// bits: its answers, its judgements, the sealed batch, what a take gives
/// (notices, their bytes, calls handed up and whether something listened),
/// and the count of notices an apply made.
const ANSWERS: u8 = 1;
const JUDGED: u8 = 1 << 1;
const BATCH: u8 = 1 << 2;
const TAKE: u8 = 1 << 3;
const MADE: u8 = 1 << 4;

/// The parts of the effects that the `Path` call giving input `i` hands
/// on to the world: `judge` and `hand_in` the answers and the judgements,
/// `batch` the batch, `dropped`, `committed` and `lost` the answers,
/// `apply` the count of notices made, `take` what a take gives, and
/// `appended`, `gained`, `cut` and `listen` nothing. Every call reads its
/// mask here, so a test pins them all.
const fn reads(i: &Input<'_>) -> u8 {
    match i {
        Input::Asks(_) | Input::Call(_) | Input::HandIn(_) => ANSWERS | JUDGED,
        Input::Seal { .. } => BATCH,
        Input::Dropped { .. } | Input::Committed { .. } | Input::Lost => ANSWERS,
        Input::Apply(_) => MADE,
        Input::Take => TAKE,
        Input::Appended { .. } | Input::Gained { .. } | Input::Cut { .. } | Input::Listen(_) => 0,
    }
}

/// One step of `g` through its door, then the check that it filled only
/// the parts of the effects its `Path` call hands on ([`reads`]).
fn door(g: &mut Group, c: &mut Chunks, fx: &mut Effects, i: Input<'_>) {
    let (name, bits) = (input_name(&i), reads(&i));
    g.step(c, i, fx);
    unread(fx, name, bits);
}

/// An input's name, as the door's panics give it.
fn input_name(i: &Input<'_>) -> &'static str {
    match i {
        Input::Asks(_) => "Asks",
        Input::Call(_) => "Call",
        Input::HandIn(_) => "HandIn",
        Input::Seal { .. } => "Seal",
        Input::Appended { .. } => "Appended",
        Input::Dropped { .. } => "Dropped",
        Input::Committed { .. } => "Committed",
        Input::Apply(_) => "Apply",
        Input::Gained { .. } => "Gained",
        Input::Lost => "Lost",
        Input::Cut { .. } => "Cut",
        Input::Take => "Take",
        Input::Listen(_) => "Listen",
    }
}

/// Stops the run when the step for `input` filled a part of the effects
/// that its `Path` call does not hand on (`reads`): the world has no way to
/// get it, so it would be dropped unseen. An answer given at the wrong input
/// could then hide behind a client's resend; this names it at once.
fn unread(fx: &Effects, input: &str, reads: u8) {
    let parts = [
        (ANSWERS, "answers", !fx.answers.is_empty()),
        (JUDGED, "judgements", !fx.judged.is_empty()),
        (BATCH, "a batch", !fx.batch.is_empty()),
        (TAKE, "notices", !fx.notices.is_empty()),
        (TAKE, "notice bytes", !fx.arena.is_empty()),
        (TAKE, "calls handed up", !fx.calls.is_empty()),
        (TAKE, "a listener's flag", fx.listened),
        (MADE, "a count of notices made", fx.made != 0),
    ];
    for (bit, what, filled) in parts {
        assert!(
            !filled || reads & bit != 0,
            "the kernel's path: Input::{input} gave {what}, which the world never gets from it"
        );
    }
}

/// A step of the world's, which is always text.
fn text(s: &[u8]) -> &str {
    core::str::from_utf8(s).expect("the kernel's path: a world's step is text")
}

/// A world's key as SHAPES 5.1's row key: the partition, then the row if
/// the key has one, each a text step.
fn key_steps(k: &Key) -> Vec<Step<'_>> {
    let mut s = Vec::with_capacity(2);
    s.push(Step::Text(text(&k.partition)));
    if let Some(r) = &k.row {
        s.push(Step::Text(text(r)));
    }
    s
}

/// A world's value as SHAPES 4's.
fn value_of(v: &Val) -> Value {
    let text = |b: &[u8]| String::from(text(b));
    match v {
        Val::Null => Value::Null,
        Val::Undef => Value::Undefined,
        Val::Bool(b) => Value::Bool(*b),
        Val::Int(n) => Value::Int(*n),
        Val::Text(t) => Value::Text(text(t)),
        Val::Obj(fs) => Value::Object(fs.iter().map(|(k, v)| (text(k), value_of(v))).collect()),
    }
}

/// A world's guard as the kernel's version (SHAPES 3.1). The world draws
/// a stale guard one below the version its client knows; for a key the
/// client never knew, (0, 0), that wraps to a sequence of 2^64 - 1, past
/// the 47 bits SHAPES 3 holds. Such a guard matches no version. Nor does
/// the largest sequence a version holds, since a seed writes far fewer than
/// 2^47 records to a slot: so a sequence past it goes as that one. Slice
/// 1's epoch is 0, so an epoch past SHAPES's split is no world's, and stops
/// the run by name.
fn guard_to(v: Version) -> wire::Version {
    let seq = v.seq.min(wire::version::SEQ_MAX);
    wire::Version::new(v.epoch, seq)
        .unwrap_or_else(|e| panic!("the kernel's path: a guard's epoch {} is past SHAPES 3's split: {e:?}", v.epoch))
}

/// The kernel's version as the world's.
fn version_from(v: wire::Version) -> Version {
    Version { epoch: v.epoch(), seq: v.seq() }
}

/// The reply token of an ask: where its answer goes first, the endpoint
/// whose session made it, and its session's numbers.
fn reply_of(a: &Ask) -> Reply {
    Reply { link: a.reply, tag: a.origin, ask: a.link_ask, session: a.session }
}

/// The kernel's answer as the world sends it, to the endpoint its reply
/// token names.
fn answer_out(a: &kernel::Answer) -> AnswerOut {
    let r = a.reply;
    AnswerOut {
        to: r.link,
        answer: Answer {
            origin: r.tag,
            session: r.session,
            link_ask: r.ask,
            copy: u32::try_from(a.copy).expect("the kernel's path: a copy number the world sent fits 32 bits"),
            code: a.code,
            version: a.version.map(version_from),
            current: a.current.map(version_from),
            skipped: a.skipped,
            leader: a.server,
            result: None,
        },
    }
}

fn verdict(v: kernel::Verdict) -> Verdict {
    match v {
        kernel::Verdict::Taken(v) => Verdict::Taken(version_from(v)),
        kernel::Verdict::Nothing(v) => Verdict::Nothing(version_from(v)),
        kernel::Verdict::Conflict(v) => Verdict::Conflict(version_from(v)),
        kernel::Verdict::Refused(c) => Verdict::Refused(c),
        kernel::Verdict::Gap => Verdict::Gap,
        kernel::Verdict::Retry => Verdict::Retry,
        kernel::Verdict::Repeat => Verdict::Repeat,
        kernel::Verdict::NoLeader => Verdict::NoLeader,
        kernel::Verdict::Call => Verdict::Call,
        kernel::Verdict::Dropped => Verdict::Dropped,
    }
}

fn judged(j: &kernel::Judged) -> Judged {
    Judged { verdict: verdict(j.verdict), stamped: j.stamped.map(version_from), mark: j.mark }
}

fn table_item(t: kernel::TableItem) -> TableItem {
    match t {
        kernel::TableItem::Seq { slot, seq } => TableItem::Seq { slot, seq },
        kernel::TableItem::Mark { slot, stream, mark } => TableItem::Mark { slot, stream, mark },
        kernel::TableItem::Kept { slot, stream, number, code, version, current, index } => TableItem::Kept {
            slot,
            stream,
            number,
            code,
            version: version.map(version_from),
            current: current.map(version_from),
            index,
        },
        kernel::TableItem::Time(t) => TableItem::Time(t),
    }
}

fn end_item(e: kernel::EndItem<'_>) -> EndItem {
    match e {
        kernel::EndItem::Row { key, version, here, overlay } => {
            EndItem::Row { key: key.to_vec(), version: version_from(version), here, overlay }
        }
        kernel::EndItem::Seq { slot, seq } => EndItem::Seq { slot, seq },
        kernel::EndItem::Mark { slot, stream, mark } => EndItem::Mark { slot, stream, mark },
        kernel::EndItem::Kept { slot, stream, number, code, version, current, index } => EndItem::Kept {
            slot,
            stream,
            number,
            code,
            version: version.map(version_from),
            current: current.map(version_from),
            index,
        },
        kernel::EndItem::Time(t) => EndItem::Time(t),
    }
}

/// The kernel's notice as the world's: its bytes copied out of the arena.
fn notice(n: &kernel::Notice, arena: &[u8]) -> Notice {
    let bytes = n.bytes.map(|s| {
        let at = ix(s.at);
        arena[at..at + ix(s.len)].to_vec()
    });
    Notice { row: n.row, version: version_from(n.version), remove: n.removed(), same: n.same(), bytes }
}

/// What the group counted, as the world's tally. The free list's two
/// counts stay 0: the kernel has no free list in slice 1.
fn tally_of(t: &kernel::Tally) -> PathTally {
    PathTally {
        repeats: t.repeats,
        repeats_tail: t.repeats_tail,
        gaps: t.gaps,
        end_differs: t.end_differs,
        overlay_only: t.overlay_only,
        absent: t.absent,
        never_written: t.never_written,
        conflicts: t.conflicts,
        nothing: t.nothing,
        from_parts: t.from_parts,
        earlier_from_bytes: t.earlier_from_bytes,
        places_given: 0,
        places_held: 0,
        calls_taken: t.calls_taken,
        hands_dropped: t.hands_dropped,
    }
}

/// A log entry as the kernel's view over its bytes.
fn entry(e: &LogEntry) -> kernel::Entry<'_> {
    kernel::Entry { index: e.index, term: e.term, data: &e.data }
}

/// The log's entries as the kernel's views over their bytes.
fn entries(tail: &[LogEntry]) -> Vec<kernel::Entry<'_>> {
    tail.iter().map(entry).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use kernel::Span;

    fn key(p: &str, r: Option<&str>) -> Key {
        Key { group: 0, partition: p.as_bytes().to_vec(), row: r.map(|r| r.as_bytes().to_vec()) }
    }

    #[test]
    fn a_reply_token_comes_back_as_the_answer_the_world_sends() {
        let ask = Ask {
            group: 1,
            origin: 4,
            reply: 2,
            relayed: true,
            session: 77,
            link_ask: 9,
            copy: 3,
            writer: crate::lead::Writer::Session(77),
            inside: None,
            stream: 77,
            number: 5,
            before: 4,
            floor: 1,
            body: AskBody::Write(crate::lead::Change {
                key: key("p", Some("r")),
                path: Vec::new(),
                kind: ChangeKind::Remove,
                guard: Guard::None,
            }),
        };
        let a = kernel::Answer {
            reply: reply_of(&ask),
            copy: u64::from(ask.copy),
            code: 141,
            version: None,
            current: Some(wire::Version::new(0, 6).expect("a version")),
            skipped: false,
            server: Some(1),
        };
        let out = answer_out(&a);
        assert_eq!(out.to, 2, "the answer goes first where the ask came from");
        let w = out.answer;
        assert_eq!((w.origin, w.session, w.link_ask, w.copy), (4, 77, 9, 3));
        assert_eq!((w.code, w.version, w.current, w.leader), (141, None, Some(Version { epoch: 0, seq: 6 }), Some(1)));
    }

    #[test]
    fn a_world_key_is_the_row_key_list_shapes_writes() {
        // SHAPES 5.1: a count, then each step as tag 1 and its text.
        let mut b = Vec::new();
        wire::change::put_steps(&mut b, &key_steps(&key("ab", Some("c"))));
        assert_eq!(b, [2, 1, 2, b'a', b'b', 1, 1, b'c']);
        b.clear();
        wire::change::put_steps(&mut b, &key_steps(&key("ab", None)));
        assert_eq!(b, [1, 1, 2, b'a', b'b']);
    }

    #[test]
    fn values_versions_and_view_items_carry_over() {
        let v = Val::Obj(vec![(b"a".to_vec(), Val::Int(-3)), (b"b".to_vec(), Val::Text(b"x".to_vec()))]);
        let want = Value::Object(vec![("a".into(), Value::Int(-3)), ("b".into(), Value::Text("x".into()))]);
        assert_eq!(value_of(&v), want);
        assert_eq!(value_of(&Val::Undef), Value::Undefined);
        let w = Version { epoch: 2, seq: 9 };
        assert_eq!(version_from(guard_to(w)), w);
        let k = wire::Version::new(0, 4).expect("a version");
        assert_eq!(verdict(kernel::Verdict::Conflict(k)), Verdict::Conflict(Version { epoch: 0, seq: 4 }));
        assert_eq!(verdict(kernel::Verdict::Refused(15)), Verdict::Refused(15));
        let kept = kernel::TableItem::Kept {
            slot: 1,
            stream: 2,
            number: 3,
            code: 0,
            version: Some(k),
            current: None,
            index: 7,
        };
        let want = TableItem::Kept {
            slot: 1,
            stream: 2,
            number: 3,
            code: 0,
            version: Some(Version { epoch: 0, seq: 4 }),
            current: None,
            index: 7,
        };
        assert_eq!(table_item(kept), want);
        let row = kernel::EndItem::Row { key: b"k", version: k, here: true, overlay: true };
        let want =
            EndItem::Row { key: b"k".to_vec(), version: Version { epoch: 0, seq: 4 }, here: true, overlay: true };
        assert_eq!(end_item(row), want);
    }

    #[test]
    fn a_notice_copies_its_bytes_from_the_arena() {
        let v = wire::Version::new(0, 2).expect("a version");
        let arena = b"xxhello";
        let n = kernel::Notice { flags: 0, row: 4, version: v, bytes: Some(Span { at: 2, len: 5 }) };
        let w = notice(&n, arena);
        assert_eq!((w.row, w.remove, w.same, w.bytes.as_deref()), (4, false, false, Some(&b"hello"[..])));
        // A field remove that found nothing: the row is still there.
        let remove = Type::Remove.code();
        let n = kernel::Notice { flags: remove | kernel::Notice::SAME, row: 1, version: v, bytes: None };
        let w = notice(&n, arena);
        assert_eq!((w.remove, w.same, w.bytes), (false, true, None), "a field remove reads as a removed row");
        // A whole remove: the row is gone.
        let n = kernel::Notice { flags: remove | kernel::Notice::GONE, row: 1, version: v, bytes: None };
        let w = notice(&n, arena);
        assert_eq!((w.remove, w.same, w.bytes), (true, false, None));
    }

    /// The world's write of a whole row, with `guard`.
    fn guarded(guard: Guard) -> Ask {
        Ask {
            group: 1,
            origin: 4,
            reply: 2,
            relayed: false,
            session: 77,
            link_ask: 9,
            copy: 0,
            writer: crate::lead::Writer::Session(77),
            inside: None,
            stream: 77,
            number: 1,
            before: 0,
            floor: 0,
            body: AskBody::Write(crate::lead::Change {
                key: key("p", None),
                path: Vec::new(),
                kind: ChangeKind::Set(Val::Int(3)),
                guard,
            }),
        }
    }

    #[test]
    fn a_stale_guard_on_a_key_never_known_reaches_the_judge() {
        // The world's stale draw is one below the version its client knows
        // (lead_client.rs), and a key never known is (0, 0): so it wraps to
        // a sequence of 2^64 - 1, past SHAPES 3's 47 bits. It must reach
        // the judge, not stop in the adapter, and be refused `conflict`
        // with the row's version, (0, 0), as any guard but (0, 0) is.
        let never = Version::default();
        let stale = Guard::Version(Version { epoch: never.epoch, seq: never.seq.wrapping_sub(1) });
        let five = Guard::Version(Version { epoch: 0, seq: 5 });
        let one = Version { epoch: 0, seq: 1 };
        let cases = [
            (stale, Verdict::Conflict(never)),
            (Guard::Version(never), Verdict::Taken(one)),
            (five, Verdict::Conflict(never)),
            (Guard::None, Verdict::Taken(one)),
        ];
        for (guard, want) in cases {
            let mut p = KernelPath::new_copy(0, 1, BUILT);
            let mut out = Vec::new();
            let j = p.judge(&guarded(guard), &mut out);
            assert_eq!(j.verdict, want, "{guard:?}");
            let mut waits = Vec::new();
            p.waiting(&mut waits);
            // A first send's refusal rests on no record, so it goes at
            // once; a take waits on its record.
            let (now, later) = if want == Verdict::Taken(one) { (0, 1) } else { (1, 0) };
            assert_eq!((out.len(), waits.len()), (now, later), "{guard:?}");
            let (_, records) = p.open();
            assert_eq!(records, u32::try_from(later).unwrap(), "{guard:?}");
        }
    }

    #[test]
    fn a_guard_past_shapes_goes_as_the_largest_sequence_and_matches_no_version() {
        let past = Version { epoch: 0, seq: u64::MAX };
        let sent = guard_to(past);
        assert_eq!((sent.epoch(), sent.seq()), (0, wire::version::SEQ_MAX));
        // Every version a version can hold sits at or below it, and a seed
        // stamps none near it, so it matches none, as the world's did.
        assert!(sent > wire::Version::new(0, 1 << 40).expect("a version"));
        // A guard SHAPES holds goes as it is.
        for v in [Version::default(), Version { epoch: 0, seq: 9 }, Version { epoch: 3, seq: wire::version::SEQ_MAX }] {
            assert_eq!(version_from(guard_to(v)), v);
        }
        // An epoch past the split is no world's: slice 1's epoch is 0.
        extern crate std;
        let wide = Version { epoch: wire::version::EPOCH_MAX + 1, seq: 0 };
        let stop = std::panic::catch_unwind(|| guard_to(wide)).expect_err("no such epoch");
        let msg = stop.downcast_ref::<String>().expect("a panic's text");
        assert_eq!(msg, "the kernel's path: a guard's epoch 65536 is past SHAPES 3's split: EpochTooBig");
    }

    #[test]
    fn a_step_that_fills_a_part_its_call_does_not_hand_on_stops_the_run() {
        // Each part, filled, and the bit of the call that hands it on.
        extern crate std;
        let reply = Reply { link: 1, tag: 2, ask: 3, session: 4 };
        let v = wire::Version::new(0, 1).expect("a version");
        type Fill = fn(&mut Effects, Reply, wire::Version);
        let parts: [(&str, u8, Fill); 8] = [
            ("answers", ANSWERS, |fx, reply, _| {
                let a = kernel::Answer {
                    reply,
                    copy: 0,
                    code: 0,
                    version: None,
                    current: None,
                    skipped: false,
                    server: None,
                };
                fx.answers.push(a);
            }),
            ("judgements", JUDGED, |fx, _, _| {
                fx.judged.push(kernel::Judged { verdict: kernel::Verdict::Gap, stamped: None, mark: 1 });
            }),
            ("a batch", BATCH, |fx, _, _| fx.batch.push(1)),
            ("notices", TAKE, |fx, _, v| fx.notices.push(kernel::Notice { flags: 0, row: 0, version: v, bytes: None })),
            ("notice bytes", TAKE, |fx, _, _| fx.arena.push(1)),
            ("calls handed up", TAKE, |fx, reply, _| fx.calls.push(kernel::CallUp { reply, term: 1 })),
            ("a listener's flag", TAKE, |fx, _, _| fx.listened = true),
            ("a count of notices made", MADE, |fx, _, _| fx.made = 1),
        ];
        let all = ANSWERS | JUDGED | BATCH | TAKE | MADE;
        for (what, bit, fill) in parts {
            let mut fx = Effects::new();
            fill(&mut fx, reply, v);
            unread(&fx, "Lost", bit);
            unread(&fx, "Lost", all);
            let stop = std::panic::catch_unwind(|| unread(&fx, "Lost", all & !bit)).expect_err(what);
            let msg = stop.downcast_ref::<String>().expect("a panic's text");
            assert_eq!(
                *msg,
                std::format!("the kernel's path: Input::Lost gave {what}, which the world never gets from it")
            );
        }
        unread(&Effects::new(), "Cut", 0);
        let none = [0u8];
        let rows = Reader::new(&none).steps().expect("a list of no step");
        let call = CallAsk { reply, stream: 1, number: 1, floor: 0, copy: 0, before: 0, rows };
        let names = [
            (Input::Asks(&[]), "Asks"),
            (Input::Call(call), "Call"),
            (Input::HandIn(&[]), "HandIn"),
            (Input::Seal { clock: 0 }, "Seal"),
            (Input::Appended { index: 0, term: 0 }, "Appended"),
            (Input::Dropped { target: None, tail: &[] }, "Dropped"),
            (Input::Committed { index: 0 }, "Committed"),
            (Input::Apply(kernel::Entry { index: 0, term: 0, data: &[] }), "Apply"),
            (Input::Gained { term: 0, tail: &[] }, "Gained"),
            (Input::Lost, "Lost"),
            (Input::Cut { from: 0 }, "Cut"),
            (Input::Take, "Take"),
            (Input::Listen(true), "Listen"),
        ];
        for (i, name) in names {
            assert_eq!(input_name(&i), name);
        }
    }

    #[test]
    fn each_path_call_hands_on_its_own_parts_of_the_effects() {
        // Each `Path` call, the input it gives, and the parts it hands on
        // (the kernel's design, 2.9). A mask too wide would let an effect
        // given at the wrong input pass unseen; one too narrow stops a run
        // that is right.
        let none = [0u8];
        let rows = Reader::new(&none).steps().expect("a list of no step");
        let call = CallAsk { reply: Reply::default(), stream: 1, number: 1, floor: 0, copy: 0, before: 0, rows };
        let calls = [
            ("judge", Input::Asks(&[]), ANSWERS | JUDGED),
            ("judge, a call", Input::Call(call), ANSWERS | JUDGED),
            ("hand_in", Input::HandIn(&[]), ANSWERS | JUDGED),
            ("batch", Input::Seal { clock: 0 }, BATCH),
            ("appended", Input::Appended { index: 0, term: 0 }, 0),
            ("dropped", Input::Dropped { target: None, tail: &[] }, ANSWERS),
            ("committed", Input::Committed { index: 0 }, ANSWERS),
            ("apply", Input::Apply(kernel::Entry { index: 0, term: 0, data: &[] }), MADE),
            ("gained", Input::Gained { term: 0, tail: &[] }, 0),
            ("lost", Input::Lost, ANSWERS),
            ("cut", Input::Cut { from: 0 }, 0),
            ("take", Input::Take, TAKE),
            ("listen", Input::Listen(true), 0),
        ];
        for (call, input, bits) in &calls {
            assert_eq!(reads(input), *bits, "{call}");
        }
    }

    #[test]
    fn an_apply_hands_on_the_count_of_notices_it_made() {
        // Built at step B4: the apply is the first input a copy takes
        // through the door without a panic.
        use wire::batch::{begin, seal, Head};
        use wire::change::put_change;
        use wire::record::{put_change_record, Numbers};
        let mut p = KernelPath::new_copy(0, 0, BUILT);
        assert_eq!(p.apply(&LogEntry { index: 1, term: 1, data: Vec::new() }), 0);
        let mut data = Vec::new();
        begin(&mut data);
        let k = key("p", Some("x"));
        let mut value = Vec::new();
        put_value(&mut value, &Value::Int(5));
        for seq in 1..=2 {
            let mut bytes = Vec::new();
            put_change(&mut bytes, &key_steps(&k), &[], None, Some(&value));
            let mut keys = Keys::new();
            let change = Reader::new(&bytes).change(Type::Update, false, &mut keys).expect("a change");
            put_change_record(&mut data, seq, &Numbers { stream: 1, number: seq, floor: 0 }, &change);
        }
        seal(&mut data, &Head { resource: RESOURCE, group: 0, term: 1, base: 1, time: 0 }, 2).expect("a batch");
        assert_eq!(p.apply(&LogEntry { index: 2, term: 1, data }), 2);
        assert_eq!(p.applied(), 2);
        let mut rows = Vec::new();
        p.rows(&mut |_, v, b| rows.push((v, b.to_vec())));
        assert_eq!(rows, vec![(Version { epoch: 0, seq: 2 }, value)]);
    }

    #[test]
    fn a_new_copy_shows_only_zeros_and_a_gain_folds_the_tail() {
        let mut p = KernelPath::new_copy(0, 1, BUILT);
        assert_eq!((p.applied(), p.taken(), p.tally()), (0, 0, PathTally::default()));
        let mut seen = 0;
        p.rows(&mut |_, _, _| seen += 1);
        p.read_pass(&mut |_, _, _, _| seen += 1);
        assert_eq!(seen, 0);
        // Its tables and log end show each slot's sequence and the time,
        // all 0, as the model's new copy does (E12).
        let mut table = Vec::new();
        p.table(&mut |t| table.push(t));
        let zero = [TableItem::Seq { slot: 0, seq: 0 }, TableItem::Seq { slot: 1, seq: 0 }, TableItem::Time(0)];
        assert_eq!(table, zero);
        let mut end = Vec::new();
        p.log_end(&mut |e| end.push(e));
        assert_eq!(end, [EndItem::Seq { slot: 0, seq: 0 }, EndItem::Seq { slot: 1, seq: 0 }, EndItem::Time(0)]);
        let mut waits = Vec::new();
        p.waiting(&mut waits);
        assert_eq!((p.open(), waits.len()), ((Vec::new(), 0), 0));
        assert_eq!((p.read(&key("p", None)), p.key_at(0)), (None, None));
        p.set_plant(Plant::None);
        // A gain with nothing to fold is built (step B6): a new copy takes
        // the term, and a seal of no record gives no batch.
        let tail = [LogEntry { index: 1, term: 1, data: Vec::new() }];
        p.gained(1, &tail);
        assert_eq!(p.batch(5), None);
        // A gain with records to fold is built (step B7): a new copy that
        // gains with the old leader's batch in its tail shows at its log end
        // what the old leader judged, and has applied nothing.
        let mut out = Vec::new();
        p.judge(&guarded(Guard::None), &mut out);
        let data = p.batch(6).expect("a batch");
        p.appended(2, 1);
        let mut q = KernelPath::new_copy(0, 1, BUILT);
        let tail = [LogEntry { index: 1, term: 1, data: Vec::new() }, LogEntry { index: 2, term: 1, data }];
        q.gained(2, &tail);
        let (mut want, mut got) = (Vec::new(), Vec::new());
        p.log_end(&mut |e| want.push(e));
        q.log_end(&mut |e| got.push(e));
        assert_eq!(got, want);
        assert!(got.iter().any(|e| matches!(e, EndItem::Row { .. })), "the folded row is at the log end");
        assert_eq!(q.applied(), 0);
    }

    #[test]
    fn a_sealed_batch_leaves_by_swap_and_the_next_seal_finds_room() {
        // DESIGN 2.4: the caller takes the batch out by swap and leaves a
        // buffer with room in its place, which the next seal opens the
        // batch after with.
        let mut p = KernelPath::new_copy(0, 1, BUILT);
        p.gained(1, &[]);
        let mut out = Vec::new();
        let mut ask = guarded(Guard::None);
        for (n, clock) in [(1u64, 7u64), (2, 8)] {
            (ask.number, ask.before) = (n, n - 1);
            p.judge(&ask, &mut out);
            let sealed = p.batch(clock).expect("a batch");
            let read = wire::batch::read(&sealed, &mut Keys::new()).expect("the sealed batch reads strictly");
            assert_eq!((read.head().term, read.head().base, read.head().time, read.count()), (1, n, clock, 1));
            assert!(p.fx.batch.is_empty(), "the batch left the effects");
            assert!(p.fx.batch.capacity() >= sealed.len(), "the buffer left for the next seal has the room");
            assert_eq!(p.open(), (Vec::new(), 0), "the open batch is empty");
            p.appended(n, 1);
        }
    }

    /// The world's call on the row `p/r`, number `number` of stream 77.
    fn called(number: u64, link_ask: u64) -> Ask {
        let call = crate::lead::Call {
            method: crate::lead::Method::Empty,
            path: Some(key("p", Some("r"))),
            other: None,
            pick: 0,
        };
        Ask { link_ask, number, before: number - 1, body: AskBody::Call(call), ..guarded(Guard::None) }
    }

    #[test]
    fn a_call_is_judged_by_its_own_input_and_a_take_hands_its_ask_on() {
        // Step D1: the call's take logs the take record, answers nothing,
        // and the next take hands up the world's ask, this group and the
        // term, once.
        let mut p = KernelPath::new_copy(0, 3, BUILT);
        p.gained(2, &[]);
        let mut out = Vec::new();
        let first = called(1, 9);
        let j = p.judge(&first, &mut out);
        let one = Version { epoch: 0, seq: 1 };
        assert_eq!(j, Judged { verdict: Verdict::Call, stamped: Some(one), mark: 1 });
        assert_eq!((out.len(), p.open().1), (0, 1), "no answer; the take record alone");
        // A copy is a repeat: no second record, and no second call up.
        let copy = Ask { copy: 1, ..first.clone() };
        assert_eq!(p.judge(&copy, &mut out).verdict, Verdict::Repeat);
        assert_eq!((out.len(), p.open().1), (0, 1));
        // Several asks at once: the writes around a call are steps of
        // their own, and each ask gives its judgement, in order.
        let write = |number, link_ask| Ask { number, before: number - 1, link_ask, ..guarded(Guard::None) };
        let asks = [write(2, 10), called(3, 11), write(4, 12), write(5, 13)];
        let js = p.judge_all(&asks, &mut out);
        let verdicts: Vec<Verdict> = js.iter().map(|j| j.verdict).collect();
        let v = |seq| Version { epoch: 0, seq };
        assert_eq!(verdicts, [Verdict::Taken(v(2)), Verdict::Call, Verdict::Taken(v(4)), Verdict::Taken(v(5))]);
        let t = p.take();
        let up = |ask: &Ask| CallUp { ask: ask.clone(), group: 3, term: 2 };
        assert_eq!(t.calls, [up(&first), up(&asks[1])]);
        assert!(p.take().calls.is_empty(), "a call goes up once");
        // A loss answers `unknown` each answer that waited, in the order
        // judged, the call's copy among them, then each running call; and
        // none runs after.
        p.lost(&mut out);
        let codes: Vec<(u64, u32, u8)> =
            out.iter().map(|o| (o.answer.link_ask, o.answer.copy, o.answer.code)).collect();
        let unknown = crate::lead::UNKNOWN;
        let waited = [(9, 1, unknown), (10, 0, unknown), (12, 0, unknown), (13, 0, unknown)];
        assert_eq!(codes, [waited.as_slice(), &[(9, 0, unknown), (11, 0, unknown)]].concat());
        assert!(p.calls.is_empty());
    }

    #[test]
    fn a_kernel_plant_names_the_rule_each_call_switches_off() {
        // Step B9: the world's plant reaches the copy as the rule its calls
        // arm off; no plant arms every rule on. Nothing is called here, so
        // no rule is switched in this test run (the design, 4.5).
        let mut p = KernelPath::new_copy(0, 1, BUILT);
        assert_eq!(p.off, None, "a new copy switches nothing off");
        p.set_plant(Plant::RuleOff("writer-time.3"));
        assert_eq!(p.off, Some("writer-time.3"));
        p.set_plant(Plant::None);
        assert_eq!(p.off, None, "no plant: every rule on");
    }
}
