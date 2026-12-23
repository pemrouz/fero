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
//! - a hand-in into SHAPES 10.2's bytes, written with `wire`'s writers,
//!   and the answers the kernel names as a handed-in write's or a call's
//!   at its end back into the world's;
//! - the kernel's answers, judgements, notices and view items into the
//!   world's;
//! - the log's entries into the kernel's views over their bytes.
//!
//! Before each call it arms the rule switch: every rule on, or the one
//! rule a plant turns off. Since step B9 that plant is
//! [`Plant::RuleOff`], one id of the design's 4.1 and 4.2 (`KERNEL_PLANTS`,
//! and with calls `KERNEL_PLANTS_CALLS`). The page's own plants are the
//! model's path's, and the adapter refuses them by name, but for three
//! that are not a path's at all: the client's s01 and s02 and the world's
//! s13 (`KERNEL_WORLD_PLANTS`). Since step D4 it takes those as no
//! switch: every rule stays on, and the client or the world carries the
//! plant.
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
//! the kernel took, by its reply token, until a loss.
//!
//! At step D2 a hand-in goes down (the kernel's design, 2.8):
//! - **A call's token.** The kernel finds a hand-in's call by the link
//!   and the ask number of the token the call was taken with (SHAPES 10.2
//!   field 2), and in a server no two asks share both. The world's
//!   endpoint and count are not that: two asks one server relays may
//!   share both. So a call's token holds a link of the adapter's own,
//!   [`CALL`] and its count of the calls it gave this copy, under which
//!   it keeps the endpoint the answer goes to first.
//! - **Which call.** The model names a call by its session and its ask's
//!   count alone, so the adapter keeps, under that name, the token of the
//!   call the kernel took last. A hand-in for a name it never took goes
//!   down with a token no call has, [`NO_CALL`], and the kernel drops it.
//! - **The numbers.** The model counts a server's handed-in writes from
//!   0, and a number in a run is 1 or more: the count and one. A server's
//!   hand-ins come one at a time, in order, so the numbers of one run
//!   rise.
//! - **The outcome.** An end carries its return value. The model's throw
//!   has a code and no reason: it goes down as outcome 2 with `threw` and
//!   a reason of undefined.
//! - **The answers.** The kernel names each answer to a handed-in write
//!   with the write's number: it goes to the stand-in on this copy's
//!   server, in the stand-in's session, under the model's count. It names
//!   each answer to a call at its end with its value: the return value
//!   is read back with `wire` for a call that is done, and a refusal's
//!   reason is left.
//!
//! The resource id is the world's ([`RESOURCE`]), not all zero: the zero
//! id with group 0 is group "none", which the kernel takes no hand-in
//! for.
//!
//! **The options.** The adapter accepts `kag-c0`, the option the kernel
//! builds, with or without calls, since a copy is made with no
//! configuration. An ask behind a live call is refused `retry` on
//! `kag-c0`, and since step D3 the kernel refuses it so
//! (`stream-numbers.16`): a whole seed runs writes-only when the run asks
//! for it, and with calls. It also accepts the control `ka-c0`
//! ([`StreamOption::CONTROL`]), whose judge is `kag-c0`'s without that
//! refusal: a copy made under it arms `stream-numbers.16` off for the
//! whole run, and the kernel judges such an ask by the steps below (the
//! kernel's design, 2.5 and 2.9). The switch holds one id, so a copy
//! under the control takes no kernel plant: it refuses one by name. The
//! client's and the world's plants switch nothing, so it takes them, and
//! the control's rule stays off.
//!
//! It shares no code with the plain model (`tests/rules.rs` checks).

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use kernel::{CallAsk, Chunks, Effects, Group, GroupOpts, Held, Input, NoneHeld, Reply, Span};
use wire::ask::{put_ask_write, AskParts, Item};
use wire::change::{Step, Type};
use wire::hand::{put_hand_in, put_number, Head, Outcome};
use wire::value::{put_value, Value};
use wire::{Keys, Reader};

use crate::lead::{Answer, AnswerOut, Ask, AskBody, Bytes, CallId, CallUp, Change, ChangeKind, ClientRule, EndItem};
use crate::lead::{Guard, HandIn, HandOutcome, Judged, Kernel, Key, LogEntry, Notice, NumberedVisit, Path, PathTally};
use crate::lead::{Plant, Plantable, RowVisit, StreamOption, TableItem, Taken, Val, Verdict, Version};
use crate::lead::{DONE, KERNEL_WORLD_PLANTS, RESOURCE, SLOTS, THREW};
use crate::num::{ix, len32, len64};

/// The option the kernel builds: `kag-c0`. The kernel's path runs it, and
/// the control `ka-c0` beside it ([`CONTROL_OFF`]).
pub const BUILT: StreamOption = StreamOption { kernel: Kernel::Kag, client: ClientRule::C0 };

/// The rule a copy under the control `ka-c0` runs without, for the whole
/// run: the `retry` behind a live call.
pub const CONTROL_OFF: &str = "stream-numbers.16";

/// Bit 31 of the link in a call's token. The other bits are the adapter's
/// count of the calls it gave the copy, the place in [`KernelPath::tos`]
/// of the endpoint the call's answers go to first. No endpoint of the
/// world has the bit.
const CALL: u32 = 1 << 31;

/// The link of the token no call has: a hand-in for a call this copy
/// never took goes down with it, and the kernel finds no call.
const NO_CALL: u32 = u32::MAX;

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
    /// Whether the copy runs under the control `ka-c0`: with no plant, it
    /// runs with [`CONTROL_OFF`] off.
    control: bool,
    /// The world's number of this group, which a call handed up names.
    group: u32,
    /// The ask of each call the kernel took in the term this copy leads
    /// in, by its reply token: a call the kernel hands up names only that
    /// token, and the world wants the ask. A loss empties it; until then
    /// the kernel's own set says which calls run.
    calls: BTreeMap<Reply, Ask>,
    /// The world's number of this copy's server: the stand-in there gets
    /// the answer to each write it handed in.
    server: u32,
    /// Where each call's answers go first: the endpoint its ask named, at
    /// the count its token's link holds ([`CALL`]).
    tos: Vec<u32>,
    /// The token of the call the kernel took last under each of the
    /// model's names for a call. A loss empties it.
    runs: BTreeMap<CallId, Reply>,
    /// The stand-in's session on this copy's server, which the answer to
    /// a handed-in write names: each hand-in carries it.
    hand_session: u64,
    /// A hand-in's bytes (SHAPES 10.2), made again for each.
    hand: Vec<u8>,
    /// The batches this copy holds sealed and not yet applied, by index,
    /// that the judge reads through the door (the kernel's design 2.5,
    /// "How the judge reads the log end for `shape-rule.2`"): a copy of
    /// each batch it seals, as index 0 until it is appended, and of each
    /// entry a gain or a drop hands it. Each goes at its apply, all at a
    /// loss, those past the cut at a cut. Test code's copy, never the
    /// kernel's.
    held: Vec<(u64, Vec<u8>)>,
    /// The records the open window applied that moved a version, summed
    /// over its applies (`Effects::made`): a take's notices are one a row
    /// (spec/SURFACE.md 5.15), so the world counts records by these.
    records: u64,
}

impl KernelPath {
    /// The rule this copy's calls run without: the planted rule; under
    /// the control `ka-c0`, the control's; or none.
    fn armed(&self) -> Option<&'static str> {
        self.off.or(self.control.then_some(CONTROL_OFF))
    }

    /// Arms the rule switch for this copy's call: one rule off
    /// ([`KernelPath::armed`]), or every rule on. A planted world, a
    /// control and a clean one run one after the other on one thread, so
    /// each call sets the switch it needs.
    fn arm(&self) {
        match self.armed() {
            Some(id) => rule::switch_off(id),
            None => rule::switch_all_on(),
        }
    }

    /// One step through the door, checked as [`door`] checks it.
    fn step(&mut self, i: Input<'_>) {
        door(&mut self.g, &mut self.chunks, &mut self.fx, i, &NoneHeld);
    }

    /// The entries `tail` hands, held from now on in place of any before.
    fn hold(&mut self, tail: &[LogEntry]) {
        self.held.clear();
        self.held.extend(tail.iter().map(|e| (e.index, e.data.clone())));
    }

    /// The step's answers, each as the world sends it. An answer the
    /// effects name as a handed-in write's goes to the stand-in; one they
    /// name as a call's at its end takes its return value.
    fn answers(&self, out: &mut Vec<AnswerOut>) {
        let fx = &self.fx;
        let (mut hands, mut ends) = (fx.hands.iter().peekable(), fx.ends.iter().peekable());
        for (a, i) in fx.answers.iter().zip(0u32..) {
            if let Some(h) = hands.next_if(|h| h.answer == i) {
                out.push(self.hand_out(a, h.number));
                continue;
            }
            let mut o = answer_out(a, &self.tos);
            if let Some(e) = ends.next_if(|e| e.answer == i) {
                // A return value comes with done. A refusal's reason is
                // not the world's to read: the model's throw has none.
                if a.code == DONE {
                    let at = ix(e.value.at);
                    o.answer.result = Some(val_from(&fx.results[at..at + ix(e.value.len)]));
                }
            }
            out.push(o);
        }
        assert!(
            hands.next().is_none() && ends.next().is_none(),
            "the kernel's path: the effects name a handed-in write's answer or a call's end that is no answer of the step, or out of order"
        );
    }

    /// The kernel's answer to a handed-in write numbered `number` in its
    /// run, as the world sends it: to the stand-in on this copy's server,
    /// in the stand-in's session, under the model's count, which is one
    /// below the number.
    fn hand_out(&self, a: &kernel::Answer, number: u64) -> AnswerOut {
        AnswerOut {
            to: self.server,
            answer: Answer {
                origin: self.server,
                session: self.hand_session,
                link_ask: number.checked_sub(1).expect("the kernel's path: a number in a run is 1 or more"),
                copy: u32::try_from(a.copy).expect("the kernel's path: a handed-in write's copy number fits 32 bits"),
                code: a.code,
                version: a.version.map(version_from),
                current: a.current.map(version_from),
                skipped: a.skipped,
                leader: a.server,
                result: None,
            },
        }
    }

    /// The token of a call's ask, new for each call given: a link of the
    /// adapter's own, and the rest as the world's ask names it.
    fn token(&mut self, ask: &Ask) -> Reply {
        let n = len32(&self.tos);
        assert!(n < NO_CALL & !CALL, "the kernel's path: fewer than 2^31 - 1 calls a copy");
        self.tos.push(ask.reply);
        Reply { link: CALL | n, tag: ask.origin, ask: ask.link_ask, session: ask.session }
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
        self.g.waiting_hands(&mut |a, number| {
            out.push(if number == 0 { answer_out(&a, &self.tos) } else { self.hand_out(&a, number) });
        });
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
        door(&mut self.g, &mut self.chunks, &mut self.fx, Input::Asks(&given), &self.held);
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
        let reply = self.token(ask);
        let given = CallAsk {
            reply,
            stream: ask.stream,
            number: ask.number,
            floor: ask.floor,
            copy: u64::from(ask.copy),
            before: ask.before,
            rows,
        };
        door(&mut self.g, &mut self.chunks, &mut self.fx, Input::Call(given), &self.held);
        self.scratch = scratch;
        self.answers(out);
        let mut j = self.judged();
        assert_eq!(j.len(), 1, "the kernel's path: one call gives one judgement");
        let j = j.remove(0);
        if j.verdict == Verdict::Call {
            self.calls.insert(reply, ask.clone());
            self.runs.insert((ask.session, ask.link_ask), reply);
        }
        j
    }
}

/// A world's ask's write as SHAPES 7.5's bytes, into `out`; `value` is room
/// for its value's bytes.
fn write_of(ask: &Ask, out: &mut Vec<u8>, value: &mut Vec<u8>) {
    let AskBody::Write(c) = &ask.body else { panic!("the kernel's path: a call is judged by its own input") };
    put_write(c, out, value);
}

/// A world's change as one write of SHAPES 7.5, fields 14 and 15, into
/// `out`: an ask's write, and a hand-in's. `value` is room for its value's
/// bytes.
fn put_write(c: &Change, out: &mut Vec<u8>, value: &mut Vec<u8>) {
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
        item: Item::Write(write),
    };
    kernel::Ask { reply: reply_of(ask), parts }
}

impl Plantable for KernelPath {
    /// The kernel's plants switch one rule id off (step B9). The page's
    /// plants are the model's path's own forms, so the kernel refuses them
    /// by name, and no run passes with a plant it never planted. Three of
    /// the page's plants are no path's: the client carries s01 and s02 and
    /// the world s13 (`KERNEL_WORLD_PLANTS`), so the kernel takes them as
    /// no switch, with every rule on (step D4; the kernel's design, 4.2).
    /// Under the control `ka-c0` the switch already holds the control's
    /// rule, so a kernel plant is refused by name there too; the control's
    /// rule stays off whatever plant the world carries.
    fn set_plant(&mut self, p: Plant) {
        self.off = match p {
            Plant::None => None,
            Plant::RuleOff(id) if self.control => panic!(
                "the kernel's path: the kernel plant {id} is not read under the control ka-c0, which runs with {CONTROL_OFF} off; the switch holds one rule id"
            ),
            Plant::RuleOff(id) => Some(id),
            p if KERNEL_WORLD_PLANTS.contains(&p) => None,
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

    fn new_copy(server: u32, group: u32, opt: StreamOption) -> KernelPath {
        let control = opt == StreamOption::CONTROL;
        if opt != BUILT && !control {
            panic!(
                "the kernel's path: the option {opt:?} is not built for the kernel; it builds kag-c0, and runs ka-c0 as its control"
            );
        }
        let group = u16::try_from(group).expect("a group number fits 16 bits");
        KernelPath {
            chunks: Chunks::new(),
            g: Group::new(&GroupOpts {
                resource: RESOURCE,
                group,
                slots: SLOTS,
                held: (0, SLOTS),
                key: kernel::index::Key::FIXED,
            }),
            fx: Effects::new(),
            scratch: Vec::new(),
            value: Vec::new(),
            keys: Keys::new(),
            off: None,
            control,
            group: u32::from(group),
            calls: BTreeMap::new(),
            server,
            tos: Vec::new(),
            runs: BTreeMap::new(),
            hand_session: 0,
            hand: Vec::new(),
            held: Vec::new(),
            records: 0,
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
        door(&mut self.g, &mut self.chunks, &mut self.fx, Input::Asks(&asks), &self.held);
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
        self.held.push((0, sealed.clone()));
        Some(sealed)
    }

    fn appended(&mut self, index: u64, term: u64) {
        self.arm();
        self.step(Input::Appended { index, term });
        if let Some(h) = self.held.iter_mut().find(|h| h.0 == 0) {
            h.0 = index;
        }
    }

    fn dropped(&mut self, target: Option<u32>, tail: &[LogEntry], out: &mut Vec<AnswerOut>) {
        self.arm();
        self.hold(tail);
        let tail = entries(tail);
        door(&mut self.g, &mut self.chunks, &mut self.fx, Input::Dropped { target, tail: &tail }, &NoneHeld);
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
        self.held.retain(|h| h.0 == 0 || h.0 > e.index);
        self.records += u64::from(self.fx.made);
        self.fx.made
    }

    fn gained(&mut self, term: u64, tail: &[LogEntry]) {
        self.arm();
        self.hold(tail);
        let tail = entries(tail);
        door(&mut self.g, &mut self.chunks, &mut self.fx, Input::Gained { term, tail: &tail }, &NoneHeld);
    }

    fn lost(&mut self, out: &mut Vec<AnswerOut>) {
        self.arm();
        self.held.clear();
        self.step(Input::Lost);
        self.answers(out);
        // No call of the term runs on: the kernel answered each above.
        self.calls.clear();
        self.runs.clear();
    }

    fn cut(&mut self, from: u64) {
        self.arm();
        self.step(Input::Cut { from });
        self.held.retain(|h| h.0 == 0 || h.0 < from);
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

    fn hand_in(&mut self, h: &HandIn, out: &mut Vec<AnswerOut>) -> Vec<Judged> {
        self.arm();
        self.hand_session = h.session;
        // The call the kernel took last under the model's name for it, or
        // a token no call has.
        let (link, ask) = self.runs.get(&h.call).map_or((NO_CALL, 0), |r| (r.link, r.ask));
        let group = u16::try_from(h.group).expect("a group number fits 16 bits");
        let head = Head { resource: RESOURCE, group, link, ask };
        let mut value = core::mem::take(&mut self.value);
        value.clear();
        let outcome = match &h.outcome {
            HandOutcome::Goes => Outcome::Goes,
            HandOutcome::Ends(v) => {
                put_value(&mut value, &value_of(v));
                Outcome::Ended(&value)
            }
            // The model's throw has a code and no reason.
            HandOutcome::Threw => {
                put_value(&mut value, &Value::Undefined);
                Outcome::Refused { code: THREW, reason: &value }
            }
        };
        let mut bytes = core::mem::take(&mut self.hand);
        bytes.clear();
        put_hand_in(&mut bytes, &head, outcome, len64(&h.changes));
        for (count, c) in &h.changes {
            // The model counts a server's handed-in writes from 0; a
            // number in a run is 1 or more.
            put_number(&mut bytes, count + 1);
            put_write(c, &mut bytes, &mut self.scratch);
        }
        door(&mut self.g, &mut self.chunks, &mut self.fx, Input::HandIn(&bytes), &self.held);
        self.hand = bytes;
        self.value = value;
        self.answers(out);
        let js = self.judged();
        assert_eq!(js.len(), h.changes.len(), "the kernel's path: each handed-in write gives one judgement");
        js
    }

    fn take(&mut self) -> Taken {
        self.arm();
        self.step(Input::Take);
        let (fx, mut before) = (&self.fx, self.fx.before.iter());
        let bytes = |s: Span| fx.arena[ix(s.at)..ix(s.at) + ix(s.len)].to_vec();
        let notices = fx
            .notices
            .iter()
            .map(|n| {
                let b = n.before().then(|| bytes(*before.next().expect("the kernel's path: bit 2 has bytes before")));
                Notice { before: b, ..notice(n, &fx.arena) }
            })
            .collect();
        let again = fx.again.iter().map(|a| (a.row, a.before.map(|(v, s)| (version_from(v), bytes(s))))).collect();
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
        Taken { notices, records: core::mem::take(&mut self.records), listened: self.fx.listened, again, calls }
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
/// Which answers are handed-in writes', with each one's number.
const HANDS: u8 = 1 << 5;
/// Which answers are calls' at their handler's end, and their values.
const ENDS: u8 = 1 << 6;

/// The parts of the effects that the `Path` call giving input `i` hands
/// on to the world: `judge` the answers and the judgements, `hand_in`
/// those and which answers are handed-in writes' and calls' ends, `batch`
/// the batch, `dropped` and `lost` the answers and which are handed-in
/// writes', `committed` those and which are calls' ends, `apply` the count
/// of notices made, `take` what a take gives, and `appended`, `gained`,
/// `cut` and `listen` nothing. Every call reads its mask here, so a test
/// pins them all.
const fn reads(i: &Input<'_>) -> u8 {
    match i {
        Input::Asks(_) | Input::Call(_) => ANSWERS | JUDGED,
        Input::HandIn(_) => ANSWERS | JUDGED | HANDS | ENDS,
        Input::Seal { .. } => BATCH,
        Input::Dropped { .. } | Input::Lost => ANSWERS | HANDS,
        Input::Committed { .. } => ANSWERS | HANDS | ENDS,
        Input::Apply(_) | Input::Opened(..) => MADE,
        Input::Take => TAKE,
        // No world of the simulator feeds a lapse (the kernel's DESIGN 6,
        // stage L); one fills nothing.
        Input::Appended { .. } | Input::Gained { .. } | Input::Cut { .. } | Input::Listen(_) | Input::Lapsed { .. } => {
            0
        }
    }
}

/// The steps that went through the kernel's door in this process, on any
/// copy. Nothing the world decides with reads it.
static DOOR_STEPS: AtomicU64 = AtomicU64::new(0);

/// How many steps went through the kernel's door in this process so far.
/// Only a run on the kernel's path moves it. Where the two paths print
/// the same lines, the runner holds a run it names the kernel's to this:
/// a run that put no step through the door was not the kernel's.
#[must_use]
pub fn door_steps() -> u64 {
    DOOR_STEPS.load(Ordering::Relaxed)
}

/// One step of `g` through its door, then the check that it filled only
/// the parts of the effects its `Path` call hands on ([`reads`]).
fn door(g: &mut Group, c: &mut Chunks, fx: &mut Effects, i: Input<'_>, held: &dyn Held) {
    let (name, bits) = (input_name(&i), reads(&i));
    DOOR_STEPS.fetch_add(1, Ordering::Relaxed);
    g.step_held(c, i, held, fx);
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
        Input::Opened(..) => "Opened",
        Input::Gained { .. } => "Gained",
        Input::Lost => "Lost",
        Input::Cut { .. } => "Cut",
        Input::Take => "Take",
        Input::Listen(_) => "Listen",
        Input::Lapsed { .. } => "Lapsed",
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
        (TAKE, "bytes before", !fx.before.is_empty()),
        (TAKE, "rows to read again", !fx.again.is_empty()),
        (TAKE, "calls handed up", !fx.calls.is_empty()),
        (TAKE, "a listener's flag", fx.listened),
        (MADE, "a count of notices made", fx.made != 0),
        (HANDS, "handed-in writes' answers", !fx.hands.is_empty()),
        (ENDS, "calls' ends", !fx.ends.is_empty()),
        (ENDS, "calls' values", !fx.results.is_empty()),
        // No world writes near 1 MiB, so no path call reads a batch the
        // door said is full (`links.4`; spec/SHELL.md 2.6, "Before H4c's
        // switch").
        (0, "a batch to seal at 1 MiB", fx.full.is_some()),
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
        Val::Bytes(b) => Value::Bytes(b.clone()),
        Val::Array(items) => Value::Array(items.iter().map(value_of).collect()),
        Val::Obj(fs) => Value::Object(fs.iter().map(|(k, v)| (text(k), value_of(v))).collect()),
    }
}

/// A call's return value, SHAPES 4's bytes as the kernel kept them, as the
/// world's value.
fn val_from(bytes: &[u8]) -> Val {
    fn val(v: Value) -> Val {
        match v {
            Value::Null => Val::Null,
            Value::Undefined => Val::Undef,
            Value::Bool(b) => Val::Bool(b),
            Value::Int(n) => Val::Int(n),
            Value::Text(t) => Val::Text(t.into_bytes()),
            Value::Object(fs) => Val::Obj(fs.into_iter().map(|(k, v)| (k.into_bytes(), val(v))).collect()),
            v @ (Value::Float(_) | Value::Array(_) | Value::Bytes(_)) => {
                panic!("the kernel's path: a call's value the world never hands in: {v:?}")
            }
        }
    }
    val(Reader::new(bytes).value_tree().expect("the kernel's path: a call's value reads back as SHAPES 4"))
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
/// token names: the token's link, or for a call's token ([`CALL`]) the
/// endpoint `tos` holds at its count.
fn answer_out(a: &kernel::Answer, tos: &[u32]) -> AnswerOut {
    let r = a.reply;
    let to = if r.link & CALL == 0 { r.link } else { tos[ix(r.link & !CALL)] };
    AnswerOut {
        to,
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
        // The simulator's groups hold every slot, so none is moved.
        kernel::Verdict::Moved => unreachable!("kernel: a slot moved in a group that holds every slot"),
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
    Notice { row: n.row, version: version_from(n.version), remove: n.removed(), same: n.same(), bytes, before: None }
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
            body: AskBody::Write(Change {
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
        let out = answer_out(&a, &[]);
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
            body: AskBody::Write(Change {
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
        let parts: [(&str, u8, Fill); 13] = [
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
            ("bytes before", TAKE, |fx, _, _| fx.before.push(Span { at: 0, len: 0 })),
            ("rows to read again", TAKE, |fx, _, _| fx.again.push(kernel::Again { row: 0, before: None })),
            ("calls handed up", TAKE, |fx, reply, _| fx.calls.push(kernel::CallUp { reply, term: 1 })),
            ("a listener's flag", TAKE, |fx, _, _| fx.listened = true),
            ("a count of notices made", MADE, |fx, _, _| fx.made = 1),
            ("handed-in writes' answers", HANDS, |fx, _, _| {
                fx.hands.push(kernel::HandAnswer { answer: 0, number: 1 });
            }),
            ("calls' ends", ENDS, |fx, _, _| {
                fx.ends.push(kernel::CallEnd { answer: 0, value: Span { at: 0, len: 0 } })
            }),
            ("calls' values", ENDS, |fx, _, _| fx.results.push(1)),
        ];
        let all = ANSWERS | JUDGED | BATCH | TAKE | MADE | HANDS | ENDS;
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
            ("hand_in", Input::HandIn(&[]), ANSWERS | JUDGED | HANDS | ENDS),
            ("batch", Input::Seal { clock: 0 }, BATCH),
            ("appended", Input::Appended { index: 0, term: 0 }, 0),
            ("dropped", Input::Dropped { target: None, tail: &[] }, ANSWERS | HANDS),
            ("committed", Input::Committed { index: 0 }, ANSWERS | HANDS | ENDS),
            ("apply", Input::Apply(kernel::Entry { index: 0, term: 0, data: &[] }), MADE),
            ("gained", Input::Gained { term: 0, tail: &[] }, 0),
            ("lost", Input::Lost, ANSWERS | HANDS),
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

    /// The world's call number `number` of stream 77, on the row `r` of a
    /// partition of its own in `p`'s slot. A later ask of the stream to a
    /// live call's partition is refused `retry` (`stream-numbers.16`), and
    /// the writes here go to `p`; in `p`'s slot the stream's numbers and
    /// the slot's sequences are what they would be on `p`.
    fn called(number: u64, link_ask: u64) -> Ask {
        let mask = u16::try_from(SLOTS - 1).expect("the world's slots fit");
        let slot = |part: &str| wire::slot::slot_of(part.as_bytes(), mask);
        let part = (0u32..)
            .map(|n| alloc::format!("c{number}@{n}"))
            .find(|part| slot(part) == slot("p"))
            .expect("some partition falls in each slot");
        let call = crate::lead::Call {
            method: crate::lead::Method::Empty,
            path: Some(key(&part, Some("r"))),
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

    /// A copy of group `group` on server 7 that leads in term 1, and has
    /// taken `calls`, committed and applied their take records, and handed
    /// each up.
    fn running(group: u32, calls: &[Ask]) -> KernelPath {
        let mut p = KernelPath::new_copy(7, group, BUILT);
        p.gained(1, &[]);
        let mut out = Vec::new();
        for call in calls {
            assert_eq!(p.judge(call, &mut out).verdict, Verdict::Call);
        }
        let data = p.batch(5).expect("the take records");
        p.appended(1, 1);
        p.committed(1, &mut out);
        p.apply(&LogEntry { index: 1, term: 1, data });
        assert_eq!((p.take().calls.len(), out.len()), (calls.len(), 0));
        p
    }

    /// A handler's set of the row `p/row` to `n`, with `guard`.
    fn handed(row: &str, n: i32, guard: Guard) -> Change {
        Change { key: key("p", Some(row)), path: Vec::new(), kind: ChangeKind::Set(Val::Int(n)), guard }
    }

    /// The answer to a handed-in write the model counts as `count`, from a
    /// copy on server 7 to the stand-in's session 500.
    fn to_stand_in(count: u64, code: u8, version: Option<Version>, current: Option<Version>) -> AnswerOut {
        let answer = Answer {
            origin: 7,
            session: 500,
            link_ask: count,
            copy: 0,
            code,
            version,
            current,
            skipped: false,
            leader: None,
            result: None,
        };
        AnswerOut { to: 7, answer }
    }

    /// A call's own answer, to the ask `called` makes: by `code`, with
    /// `result`.
    fn own(ask: &Ask, code: u8, result: Option<Val>) -> AnswerOut {
        let answer = Answer {
            origin: ask.origin,
            session: ask.session,
            link_ask: ask.link_ask,
            copy: ask.copy,
            code,
            version: None,
            current: None,
            skipped: false,
            leader: None,
            result,
        };
        AnswerOut { to: ask.reply, answer }
    }

    #[test]
    fn a_hand_in_goes_down_as_shapes_bytes_and_its_answers_come_back_as_the_worlds() {
        // Step D2. The copy is of group 0, the world's first: its
        // resource id is not zero, so the hand-in names a group.
        let call = called(1, 9);
        let mut p = running(0, core::slice::from_ref(&call));
        let v = |seq| Version { epoch: 0, seq };
        let mut out = Vec::new();
        // One turn: two writes, the model's counts 4 and 5, the second
        // with a stale guard; the handler goes on.
        let stale = Guard::Version(v(1));
        let changes = vec![(4, handed("a", 1, Guard::None)), (5, handed("a", 2, stale))];
        let h = HandIn { group: 0, call: (77, 9), session: 500, changes, outcome: HandOutcome::Goes };
        let js = p.hand_in(&h, &mut out);
        let verdicts: Vec<Verdict> = js.iter().map(|j| j.verdict).collect();
        assert_eq!(verdicts, [Verdict::Taken(v(2)), Verdict::Conflict(v(2))]);
        assert!(out.is_empty(), "the write waits for its record, and the refusal for the log end it was judged on");
        // The bytes it went down as: this group of the world's resource,
        // the call's token's link and ask number, numbers from 1.
        let read = wire::hand::read(&p.hand, &mut Keys::new()).expect("the hand-in reads strictly");
        assert_eq!(read.head(), Head { resource: RESOURCE, group: 0, link: CALL, ask: 9 });
        assert_eq!(read.outcome(), Outcome::Goes);
        assert_eq!(read.writes().map(|w| w.number).collect::<Vec<_>>(), [5, 6]);
        // Each answer waits for the stand-in on this copy's server, under
        // the model's count.
        let writes = [to_stand_in(4, 0, Some(v(2)), None), to_stand_in(5, crate::lead::CONFLICT, None, Some(v(2)))];
        let mut waits = Vec::new();
        p.waiting(&mut waits);
        assert_eq!(waits, writes);
        // The end, with a value: the call's own answer waits for the
        // commit of its run's record, and takes the value back.
        let value = Val::Obj(vec![(b"a".to_vec(), Val::Int(-3)), (b"b".to_vec(), Val::Text(b"x".to_vec()))]);
        let h = HandIn { changes: Vec::new(), outcome: HandOutcome::Ends(value.clone()), ..h };
        assert!(p.hand_in(&h, &mut out).is_empty());
        assert!(out.is_empty());
        assert_eq!(wire::hand::read(&p.hand, &mut Keys::new()).map(|r| r.count()), Ok(0));
        p.batch(6).expect("a batch");
        p.appended(2, 1);
        p.committed(2, &mut out);
        assert_eq!(out, [writes[0].clone(), writes[1].clone(), own(&call, DONE, Some(value))]);
        // The call has left: its next hand-in is late, each write
        // `unknown` at once.
        out.clear();
        let h = HandIn { changes: vec![(6, handed("a", 3, Guard::None))], outcome: HandOutcome::Goes, ..h };
        assert_eq!(p.hand_in(&h, &mut out)[0].verdict, Verdict::Dropped);
        assert_eq!(out, [to_stand_in(6, crate::lead::UNKNOWN, None, None)]);
        assert_eq!(p.tally().hands_dropped, 1);
    }

    #[test]
    fn a_throw_goes_down_with_its_code_and_a_call_never_taken_with_a_token_no_call_has() {
        let call = called(1, 9);
        let mut p = running(1, core::slice::from_ref(&call));
        let mut out = Vec::new();
        // A throw with the write made before it: outcome 2, `threw`, a
        // reason of undefined. Its record has not committed, so the
        // call's answer waits.
        let changes = vec![(0, handed("a", 1, Guard::None))];
        let h = HandIn { group: 1, call: (77, 9), session: 500, changes, outcome: HandOutcome::Threw };
        assert_eq!(p.hand_in(&h, &mut out).len(), 1);
        let read = wire::hand::read(&p.hand, &mut Keys::new()).expect("the hand-in reads strictly");
        let mut undefined = Vec::new();
        put_value(&mut undefined, &Value::Undefined);
        assert_eq!(read.outcome(), Outcome::Refused { code: THREW, reason: &undefined });
        assert_eq!(read.writes().map(|w| w.number).collect::<Vec<_>>(), [1], "the model's count 0 is number 1");
        p.batch(6).expect("a batch");
        p.appended(2, 1);
        p.committed(2, &mut out);
        let v2 = Version { epoch: 0, seq: 2 };
        assert_eq!(out, [to_stand_in(0, 0, Some(v2), None), own(&call, THREW, None)], "a throw has no value");
        // A name this copy never took a call under: the token no call
        // has, so the kernel finds none and drops the hand-in.
        out.clear();
        let changes = vec![(1, handed("a", 2, Guard::None)), (2, handed("b", 2, Guard::None))];
        let h = HandIn { group: 1, call: (5, 5), session: 500, changes, outcome: HandOutcome::Ends(Val::Null) };
        let js = p.hand_in(&h, &mut out);
        assert!(js.iter().all(|j| *j == Judged { verdict: Verdict::Dropped, stamped: None, mark: 0 }));
        let read = wire::hand::read(&p.hand, &mut Keys::new()).expect("the hand-in reads strictly");
        assert_eq!(read.head(), Head { resource: RESOURCE, group: 1, link: NO_CALL, ask: 0 });
        let unknown = crate::lead::UNKNOWN;
        assert_eq!(out, [to_stand_in(1, unknown, None, None), to_stand_in(2, unknown, None, None)]);
        assert_eq!((p.open().1, p.tally().hands_dropped), (0, 2));
    }

    #[test]
    fn two_calls_with_one_endpoint_and_one_count_each_get_their_own_hand_ins() {
        // Two sessions' calls that came by one relay: the same endpoint to
        // answer, and each its session's ninth ask. The world's two
        // numbers do not tell them apart; the adapter's tokens do.
        let first = called(1, 9);
        let second = Ask { session: 78, stream: 78, writer: crate::lead::Writer::Session(78), ..called(1, 9) };
        assert_eq!((first.reply, first.link_ask), (second.reply, second.link_ask));
        let mut p = running(1, &[first.clone(), second.clone()]);
        let mut out = Vec::new();
        let end = |call, n| HandIn {
            group: 1,
            call,
            session: 500,
            changes: Vec::new(),
            outcome: HandOutcome::Ends(Val::Int(n)),
        };
        // The second ends first: every record of its run has committed,
        // so its answer goes at once, to its own session.
        assert!(p.hand_in(&end((78, 9), 2), &mut out).is_empty());
        assert_eq!(out, [own(&second, DONE, Some(Val::Int(2)))]);
        let read = wire::hand::read(&p.hand, &mut Keys::new()).expect("the hand-in reads strictly");
        assert_eq!((read.head().link, read.head().ask), (CALL | 1, 9), "the second call's token");
        out.clear();
        assert!(p.hand_in(&end((77, 9), 1), &mut out).is_empty());
        assert_eq!(out, [own(&first, DONE, Some(Val::Int(1)))]);
        // A loss forgets both names.
        p.lost(&mut out);
        assert!(p.calls.is_empty() && p.runs.is_empty());
    }

    #[test]
    fn a_call_taken_again_under_one_name_gets_its_hand_ins_under_the_token_taken_last() {
        // One name taken twice in a term: a drop takes the call's take
        // record, the kernel answers the call, and its caller sends it
        // again. The kernel holds the second take under a new token, and
        // the model's name for the call is the same, so a hand-in under
        // that name must go down with the token taken last.
        let call = called(1, 9);
        let mut p = KernelPath::new_copy(7, 1, BUILT);
        p.gained(1, &[]);
        let mut out = Vec::new();
        assert_eq!(p.judge(&call, &mut out).verdict, Verdict::Call);
        p.batch(5).expect("the take record");
        p.dropped(None, &[], &mut out);
        assert_eq!(out, [own(&call, crate::lead::UNKNOWN, None)], "the drop ends the call");
        out.clear();
        assert!(p.take().calls.is_empty(), "a call the drop ended is not handed up");
        // Sent again: the same session and count, so the same name; the
        // stream's number is free again.
        let again = Ask { copy: 1, ..call.clone() };
        assert_eq!(p.judge(&again, &mut out).verdict, Verdict::Call);
        assert_eq!(p.runs.len(), 1, "one name");
        let data = p.batch(6).expect("the take record");
        p.appended(1, 1);
        p.committed(1, &mut out);
        p.apply(&LogEntry { index: 1, term: 1, data });
        assert_eq!(p.take().calls, [CallUp { ask: again.clone(), group: 1, term: 1 }]);
        assert!(out.is_empty());
        // The handler's write and its end go down under the second token,
        // so the kernel finds the call that runs: the write is taken and
        // the call's answer waits for the write's record.
        let changes = vec![(0, handed("a", 1, Guard::None))];
        let h = HandIn { group: 1, call: (77, 9), session: 500, changes, outcome: HandOutcome::Ends(Val::Int(4)) };
        let v2 = Version { epoch: 0, seq: 2 };
        let js = p.hand_in(&h, &mut out);
        assert_eq!(js.iter().map(|j| j.verdict).collect::<Vec<_>>(), [Verdict::Taken(v2)]);
        let read = wire::hand::read(&p.hand, &mut Keys::new()).expect("the hand-in reads strictly");
        assert_eq!((read.head().link, read.head().ask), (CALL | 1, 9), "the token taken last");
        assert!(out.is_empty());
        p.batch(7).expect("a batch");
        p.appended(2, 1);
        p.committed(2, &mut out);
        assert_eq!(out, [to_stand_in(0, 0, Some(v2), None), own(&again, DONE, Some(Val::Int(4)))]);
        assert_eq!(p.tally().hands_dropped, 0, "no hand-in found no call");
    }

    #[test]
    fn a_call_value_reads_back_as_the_worlds() {
        let values = [
            Val::Null,
            Val::Undef,
            Val::Bool(true),
            Val::Int(-7),
            Val::Text(b"t".to_vec()),
            Val::Obj(vec![(b"k".to_vec(), Val::Obj(vec![(b"n".to_vec(), Val::Null)]))]),
        ];
        for v in values {
            let mut bytes = Vec::new();
            put_value(&mut bytes, &value_of(&v));
            assert_eq!(val_from(&bytes), v);
        }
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
        assert_eq!(p.armed(), None);
    }

    #[test]
    fn a_copy_under_the_control_runs_without_the_retry_rule_and_takes_no_kernel_plant() {
        // Step D3: `ka-c0` is `kag-c0` with `stream-numbers.16` off for
        // the whole run. No plant leaves it so; a kernel plant would need
        // a second id off, and is refused by name. Nothing is called here,
        // so no rule is switched in this test run.
        extern crate std;
        let mut p = KernelPath::new_copy(0, 1, StreamOption::CONTROL);
        assert_eq!(p.armed(), Some("stream-numbers.16"), "the control's rule is off from the start");
        p.set_plant(Plant::None);
        assert_eq!(p.armed(), Some("stream-numbers.16"), "no plant leaves the control as it is");
        let run =
            std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| p.set_plant(Plant::RuleOff("writer-time.3"))));
        let text = run.expect_err("a kernel plant under the control is refused");
        let text = text.downcast_ref::<String>().expect("a panic's text");
        assert!(text.contains("the kernel plant writer-time.3 is not read under the control ka-c0"), "{text}");
        // The model's path's plants are refused under the control as under
        // `kag-c0`.
        let mut q = KernelPath::new_copy(0, 1, StreamOption::CONTROL);
        let run = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| q.set_plant(Plant::S19)));
        assert!(run.is_err(), "the page's plant is the model's path's");
        assert_eq!(KernelPath::new_copy(0, 1, BUILT).armed(), None, "kag-c0 runs with every rule on");
    }

    #[test]
    fn the_clients_and_the_worlds_plants_switch_nothing_and_every_other_page_plant_is_refused() {
        // Step D4: s01 and s02 are the client's and s13 the world's, so the
        // kernel's path takes them with every rule on, and under the
        // control with the control's rule still off. Every other plant of
        // the page is a form of the model's path, refused by name under
        // both options. Nothing is called here, so no rule is switched in
        // this test run.
        extern crate std;
        use crate::lead::PLANTS;
        for plant in KERNEL_WORLD_PLANTS {
            let mut p = KernelPath::new_copy(0, 1, BUILT);
            p.set_plant(Plant::RuleOff("writer-time.3"));
            p.set_plant(plant);
            assert_eq!(p.armed(), None, "{}: no switch, and the plant before it is gone", plant.id());
            let mut q = KernelPath::new_copy(0, 1, StreamOption::CONTROL);
            q.set_plant(plant);
            assert_eq!(q.armed(), Some(CONTROL_OFF), "{}: the control's rule stays off", plant.id());
        }
        let mut refused = 0;
        for row in PLANTS.iter().filter(|r| !KERNEL_WORLD_PLANTS.contains(&r.plant)) {
            for opt in [BUILT, StreamOption::CONTROL] {
                let mut p = KernelPath::new_copy(0, 1, opt);
                let run = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| p.set_plant(row.plant)));
                let text = run.expect_err("a plant of the model's path is refused");
                let text = text.downcast_ref::<String>().expect("a panic's text");
                assert!(text.contains(&std::format!("the plant {} is the model's path's", row.id)), "{text}");
                refused += 1;
            }
        }
        assert_eq!(refused, 2 * (PLANTS.len() - KERNEL_WORLD_PLANTS.len()), "every other row of the page, under both");
    }
}
