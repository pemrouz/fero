//! One copy of a group run by the kernel, [`KernelCopy`], beside the plain
//! model's (the kernel's DESIGN 5.3).
//!
//! It drives one `kernel::Group` through its door, `Group::step`, and
//! reads the group's views. Its own work is only to turn the run's types
//! into the kernel's and back:
//! - an ask's write into SHAPES 7.5's bytes, read back strictly with
//!   `wire`, and its reply token from the run's names for where the
//!   answer goes;
//! - a call's ask into the parts the kernel's judge reads of it, its row
//!   key written as SHAPES 5.1's list and read back strictly, and a call a
//!   take hands up, which names only its reply token, back into the
//!   run's ask;
//! - a hand-in into SHAPES 10.2's bytes, written with `wire`'s writers,
//!   and the answers the kernel names as a handed-in write's or a call's
//!   at its end back into the run's;
//! - the kernel's answers, judgements, notices and view items into the
//!   run's;
//! - the log's entries into the kernel's views over their bytes.
//!
//! The apply from bytes reads and checks each entry's bytes itself, the
//! batch's checksum among them (`batch-checksum.1`), so the adapter checks
//! none. A take hands on its notices with their bytes copied out of the
//! arena, and a read hands on its bytes copied out of the buffer it lends
//! the kernel. A call is judged by the kernel's own input for it, and a take
//! hands on the calls the kernel hands up: the adapter keeps the ask of each
//! call the kernel took, until a loss.
//!
//! A mistake in the adapter shows as the kernel and the plain model parting,
//! so its own tests hold only what no run would show: which parts of the
//! effects each input may fill, and a guard past SHAPES's bits.
//!
//! A hand-in goes down so:
//! - **Which call.** The kernel finds a hand-in's call by the link and the
//!   ask number of the token the call was taken with (SHAPES 10.2 field 2).
//!   The model names a call by its session and its ask's number, so the
//!   adapter keeps the ask of each call the kernel took under that name. A
//!   hand-in for a call it never took goes down with a link no endpoint
//!   has, [`NO_LINK`], and the kernel drops it.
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
//! The resource id is the run's ([`RESOURCE`]), not all zero: the zero
//! id with group 0 is group "none", which the kernel takes no hand-in
//! for.
//!
//! It shares no code with the plain model (`tests/rules.rs` checks).

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use kernel::{CallAsk, Chunks, Effects, Group, GroupOpts, Held, Input, NoneHeld, Reply, Span};
use wire::ask::{put_ask_write, AskParts, Item};
use wire::change::{put_steps, Step, Type};
use wire::hand::{put_hand_in, put_number, Head, Outcome};
use wire::num::put_varint;
use wire::step::{flag, put_look, put_question, said, End};
use wire::value::{put_value, Value};
use wire::{Keys, Reader};

use crate::num::{ix, len64};
use crate::words::{Answer, AnswerOut, Ask, AskBody, CallId, CallUp, Change, ChangeKind, EndItem};
use crate::words::{Guard, HandIn, HandOutcome, Judged, Key, LogEntry, Notice, NumberedVisit, PathTally};
use crate::words::{RowVisit, StepAsk, StepReads, StepSaid, TableItem, Taken, Val, Verdict, Version};
use crate::words::{DONE, RESOURCE, SLOTS, THREW};

/// The link a hand-in names for a call this copy never took: no endpoint
/// has it, so the kernel finds no call.
const NO_LINK: u32 = u32::MAX;

/// One copy of one group, run by the kernel.
#[derive(Debug)]
pub struct KernelCopy {
    chunks: Chunks,
    g: Group,
    fx: Effects,
    /// The ask's write, as SHAPES 7.5's bytes, made again for each ask.
    scratch: Vec<u8>,
    /// The write's value, as SHAPES 4's bytes.
    value: Vec<u8>,
    /// The room a strict read keeps a wide object's keys in.
    keys: Keys,
    /// The run's number of this group, which a call handed up names.
    group: u32,
    /// The ask of each call the kernel took in the term this copy leads in,
    /// under the model's name for it: a call the kernel hands up names only
    /// its reply token, and the run wants the ask. A loss empties it; until
    /// then the kernel's own set says which calls run.
    calls: BTreeMap<CallId, Ask>,
    /// The run's number of this copy's server: the stand-in there gets
    /// the answer to each write it handed in.
    server: u32,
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
    /// (spec/SURFACE.md 5.15), so a run counts records by these.
    records: u64,
}

impl KernelCopy {
    /// One step through the door, checked as [`door`] checks it.
    fn step(&mut self, i: Input<'_>) {
        door(&mut self.g, &mut self.chunks, &mut self.fx, i, &NoneHeld);
    }

    /// The entries `tail` hands, held from now on in place of any before.
    fn hold(&mut self, tail: &[LogEntry]) {
        self.held.clear();
        self.held.extend(tail.iter().map(|e| (e.index, e.data.clone())));
    }

    /// The step's answers, each as the run compares it. An answer the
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
            let mut o = answer_out(a);
            if let Some(e) = ends.next_if(|e| e.answer == i) {
                // A return value comes with done. A refusal's reason is
                // not the run's to read: the model's throw has none.
                if a.code == DONE {
                    let at = ix(e.value.at);
                    o.answer.result = Some(val_from(&fx.results[at..at + ix(e.value.len)]));
                }
            }
            out.push(o);
        }
        assert!(
            hands.next().is_none() && ends.next().is_none(),
            "the kernel's copy: the effects name a handed-in write's answer or a call's end that is no answer of the step, or out of order"
        );
    }

    /// The kernel's answer to a handed-in write numbered `number` in its
    /// run, as the run compares it: to the stand-in on this copy's server,
    /// in the stand-in's session, under the model's count, which is one
    /// below the number.
    fn hand_out(&self, a: &kernel::Answer, number: u64) -> AnswerOut {
        AnswerOut {
            to: self.server,
            answer: Answer {
                origin: self.server,
                session: self.hand_session,
                link_ask: number.checked_sub(1).expect("the kernel's copy: a number in a run is 1 or more"),
                copy: u32::try_from(a.copy).expect("the kernel's copy: a handed-in write's copy number fits 32 bits"),
                code: a.code,
                version: a.version.map(version_from),
                current: a.current.map(version_from),
                skipped: a.skipped,
                leader: a.server,
                result: None,
            },
        }
    }

    /// The step's judgements, as a run compares them.
    fn judged(&self) -> Vec<Judged> {
        self.fx.judged.iter().map(judged).collect()
    }
}

impl KernelCopy {
    /// The judge's open batch: its records as SHAPES 5.2 writes them, one
    /// after another, and how many there are, before the seal hands them
    /// on as a batch.
    #[must_use]
    pub fn open(&self) -> (Vec<u8>, u32) {
        let (bytes, count) = self.g.open();
        (bytes.to_vec(), count)
    }

    /// How many rows were there at the last take (SHAPES 10.1 call 6, form
    /// 4).
    #[must_use]
    pub fn count(&self) -> u64 {
        self.g.count()
    }
}

impl KernelCopy {
    /// E1, E2, E4: judges `asks` at the log end, as a leader's step hands on
    /// all the asks it took: the kernel warms them together and judges each
    /// at the log end the asks before it left. One judgement an ask, in
    /// order; the answers that go at once go in `out`. Only a copy that
    /// leads is asked. A call comes to the kernel by its own input, so each
    /// run of writes between two calls is one step, and each call a step of
    /// its own.
    pub fn judge(&mut self, asks: &[Ask], out: &mut Vec<AnswerOut>) -> Vec<Judged> {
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
        assert_eq!(j.len(), asks.len(), "the kernel's copy: each ask gives one judgement");
        j
    }

    /// E2: one call through the door, by its own input: the parts the
    /// judge reads of it, its row key as SHAPES 5.1's list. When the
    /// kernel takes it, its ask is kept for the take that hands it up.
    fn call(&mut self, ask: &Ask, out: &mut Vec<AnswerOut>) -> Judged {
        let mut scratch = core::mem::take(&mut self.scratch);
        scratch.clear();
        put_steps(&mut scratch, &key_steps(ask.body.key()));
        let rows = Reader::new(&scratch).steps().expect("the kernel's copy: a call's row key reads back as SHAPES 5.1");
        let given = CallAsk {
            reply: reply_of(ask),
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
        assert_eq!(j.len(), 1, "the kernel's copy: one call gives one judgement");
        let j = j.remove(0);
        if j.verdict == Verdict::Call {
            self.calls.insert((ask.session, ask.link_ask), ask.clone());
        }
        j
    }
}

/// A run's ask's write as SHAPES 7.5's bytes, into `out`; `value` is room
/// for its value's bytes.
fn write_of(ask: &Ask, out: &mut Vec<u8>, value: &mut Vec<u8>) {
    let AskBody::Write(c) = &ask.body else { panic!("the kernel's copy: a call is judged by its own input") };
    put_write(c, out, value);
}

/// A run's change as one write of SHAPES 7.5, fields 14 and 15, into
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

/// The kernel's ask for a run's ask whose write's bytes are `write`, read
/// back strictly; `keys` is the room the read keeps a wide object's keys in.
fn kernel_ask<'a>(ask: &Ask, write: &'a [u8], keys: &mut Keys) -> kernel::Ask<'a> {
    let write = Reader::new(write).ask_write(keys).expect("the kernel's copy: a run's write reads back as SHAPES 7.5");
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

impl KernelCopy {
    /// A new copy with nothing applied: a first start or a restart.
    #[must_use]
    pub fn new(server: u32, group: u32) -> KernelCopy {
        let group = u16::try_from(group).expect("a group number fits 16 bits");
        KernelCopy {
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
            group: u32::from(group),
            calls: BTreeMap::new(),
            server,
            hand_session: 0,
            hand: Vec::new(),
            held: Vec::new(),
            records: 0,
        }
    }

    /// E5: the open batch, stamped with writer time, or nothing if it is
    /// empty. `clock` is this copy's clock.
    pub fn batch(&mut self, clock: u64) -> Option<Vec<u8>> {
        self.step(Input::Seal { clock });
        if self.fx.batch.is_empty() {
            return None;
        }
        let sealed = core::mem::take(&mut self.fx.batch);
        self.held.push((0, sealed.clone()));
        Some(sealed)
    }

    /// E5: the last batch has this index and term in the log.
    pub fn appended(&mut self, index: u64, term: u64) {
        self.step(Input::Appended { index, term });
        if let Some(h) = self.held.iter_mut().find(|h| h.0 == 0) {
            h.0 = index;
        }
    }

    /// E5: Raft dropped the last batch. `target` is the server a leader
    /// transfer goes to, if Raft names one; `tail` is the log past the
    /// applied index. Each answer that rests on the batch goes in `out`
    /// (`writer-judging.11`).
    pub fn dropped(&mut self, target: Option<u32>, tail: &[LogEntry], out: &mut Vec<AnswerOut>) {
        self.hold(tail);
        let tail = entries(tail);
        door(&mut self.g, &mut self.chunks, &mut self.fx, Input::Dropped { target, tail: &tail }, &NoneHeld);
        self.answers(out);
    }

    /// E6: the commit index is now `c`.
    pub fn committed(&mut self, c: u64, out: &mut Vec<AnswerOut>) {
        self.step(Input::Committed { index: c });
        self.answers(out);
    }

    /// E7, E11: apply the next committed entry.
    pub fn apply(&mut self, e: &LogEntry) {
        self.step(Input::Apply(entry(e)));
        self.held.retain(|h| h.0 == 0 || h.0 > e.index);
        self.records += u64::from(self.fx.made);
    }

    /// E8: this copy leads in `term`. `tail` is the log past the applied
    /// index.
    pub fn gained(&mut self, term: u64, tail: &[LogEntry]) {
        self.hold(tail);
        let tail = entries(tail);
        door(&mut self.g, &mut self.chunks, &mut self.fx, Input::Gained { term, tail: &tail }, &NoneHeld);
    }

    /// E9: this copy no longer leads.
    pub fn lost(&mut self, out: &mut Vec<AnswerOut>) {
        self.held.clear();
        self.step(Input::Lost);
        self.answers(out);
        // No call of the term runs on: the kernel answered each above.
        self.calls.clear();
    }

    /// E10: the log from index `from` on is cut.
    pub fn cut(&mut self, from: u64) {
        self.step(Input::Cut { from });
        self.held.retain(|h| h.0 == 0 || h.0 < from);
    }

    /// The applied index.
    pub fn applied(&self) -> u64 {
        self.g.applied()
    }

    /// Each row there, applied: the key's bytes, its version, its value's
    /// bytes.
    pub fn rows(&self, f: &mut RowVisit<'_>) {
        self.g.rows(&self.chunks, &mut |k, v, b| f(k, version_from(v), b));
    }

    /// The applied slot sequences, stream table and writer time.
    pub fn table(&self, f: &mut dyn FnMut(TableItem)) {
        self.g.table(&mut |t| f(end_item(t)));
    }

    /// The log-end view a judge reads: each key's version and presence, the
    /// sequences, the marks and the time.
    pub fn log_end(&self, f: &mut dyn FnMut(EndItem)) {
        self.g.log_end(&self.chunks, &mut |e| f(end_item(e)));
    }

    /// What this copy counted.
    pub fn tally(&self) -> PathTally {
        tally_of(&self.g.tally())
    }

    /// E3: a handler's writes and its turn's end, handed in. One judgement
    /// a write, in order. Answers that may go at once go in `out`.
    pub fn hand_in(&mut self, h: &HandIn, out: &mut Vec<AnswerOut>) -> Vec<Judged> {
        self.hand_session = h.session;
        let (link, ask) = self.calls.get(&h.call).map_or((NO_LINK, 0), |a| (a.reply, a.link_ask));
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
        assert_eq!(js.len(), h.changes.len(), "the kernel's copy: each handed-in write gives one judgement");
        js
    }

    /// E3: one question of a step, and what the kernel says to it. Answers
    /// that may go at once go in `out`.
    pub fn ask(&mut self, q: &StepAsk, out: &mut Vec<AnswerOut>) -> StepSaid {
        let (link, ask) = self.calls.get(&q.call).map_or((NO_LINK, 0), |a| (a.reply, a.link_ask));
        let mut value = Vec::new();
        let code = match &q.ends {
            Some(HandOutcome::Ends(v)) => {
                put_value(&mut value, &value_of(v));
                DONE
            }
            // The model's throw has a code and no reason.
            _ => {
                put_value(&mut value, &Value::Undefined);
                THREW
            }
        };
        let end = q.ends.as_ref().map(|_| End { code, value: &value });
        let flags = if q.first { flag::FIRST } else { 0 } | if q.behind { flag::BEHIND } else { 0 };
        let mut bytes = Vec::new();
        put_question(&mut bytes, (link, ask), flags, end.as_ref(), len64(&q.changes));
        q.changes.iter().for_each(|c| put_write(c, &mut bytes, &mut self.scratch));
        if end.is_none() {
            let (partition, key) = match &q.reads {
                StepReads::None => (false, Vec::new()),
                StepReads::Row(key) => (false, key_steps(key)),
                StepReads::Partition(p) => (true, [Step::Text(text(p))].into()),
            };
            put_varint(&mut bytes, u64::from(!key.is_empty()));
            if !key.is_empty() {
                let mut steps = Vec::new();
                put_steps(&mut steps, &key);
                put_look(&mut bytes, partition, &steps);
            }
        }
        let mut r = Reader::new(&bytes);
        let given = r.question(&mut self.keys).expect("the kernel's copy: a run's question reads back as SHAPES 10.2");
        assert!(r.rest().is_empty(), "the kernel's copy: a question's bytes end with it");
        door(&mut self.g, &mut self.chunks, &mut self.fx, Input::Step(given), &self.held);
        self.answers(out);
        said_of(&self.fx.said, q)
    }

    /// Call 2, take: closes the window of notices and gives it, with the
    /// calls handed up since the last take. Reads are then as of this take.
    pub fn take(&mut self) -> Taken {
        self.step(Input::Take);
        let (fx, mut before) = (&self.fx, self.fx.before.iter());
        let bytes = |s: Span| fx.arena[ix(s.at)..ix(s.at) + ix(s.len)].to_vec();
        let notices = fx
            .notices
            .iter()
            .map(|n| {
                let b = n.before().then(|| bytes(*before.next().expect("the kernel's copy: bit 2 has bytes before")));
                Notice { before: b, ..notice(n, &fx.arena) }
            })
            .collect();
        let again = fx.again.iter().map(|a| (a.row, a.before.map(|(v, s)| (version_from(v), bytes(s))))).collect();
        // Each call handed up, as the run's: the ask the kernel took, this
        // group and the term.
        let calls = self
            .fx
            .calls
            .iter()
            .map(|c| {
                let ask = self
                    .calls
                    .get(&(c.reply.session, c.reply.ask))
                    .expect("the kernel's copy: a call handed up is one this copy took");
                CallUp { ask: ask.clone(), group: self.group, term: c.term }
            })
            .collect();
        Taken { notices, records: core::mem::take(&mut self.records), listened: self.fx.listened, again, calls }
    }

    /// The applied index at the last take.
    pub fn taken(&self) -> u64 {
        self.g.taken()
    }

    /// Call 6 by key: the row as of the last take, its version and bytes;
    /// none if it was not there.
    pub fn read(&self, key: &Key) -> Option<(Version, Vec<u8>)> {
        let (mut k, mut out) = (Vec::new(), Vec::new());
        put_steps(&mut k, &key_steps(key));
        self.g.read(&self.chunks, &k, &mut out).map(|(v, b)| (version_from(v), b.to_vec()))
    }

    /// Call 6 by row number, a full pass: each row there as of the last
    /// take, with its row number, key, version and bytes.
    pub fn read_pass(&self, f: &mut NumberedVisit<'_>) {
        self.g.read_pass(&self.chunks, &mut |row, k, v, b| f(row, k, version_from(v), b));
    }

    /// Call 6 by row number: one row's key as of the last take.
    pub fn key_at(&self, row: u32) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        self.g.key_at(&self.chunks, row, &mut out).map(<[u8]>::to_vec)
    }

    /// Call 7, listen: whether something listens to the rows. The notices
    /// switch at the next take.
    pub fn listen(&mut self, on: bool) {
        self.step(Input::Listen(on));
    }
}

/// What the kernel said to the question `q` (SHAPES 10.2), as the run
/// compares it.
fn said_of(bytes: &[u8], q: &StepAsk) -> StepSaid {
    const READS: &str = "the kernel's copy: what is said to a question reads as SHAPES 10.2";
    let r = &mut Reader::new(bytes);
    let row = |r: &mut Reader<'_>, key: Vec<u8>| {
        let version = match r.u8().expect(READS) {
            said::GONE => return None,
            said::ROW => Some(version_from(r.position().expect(READS))),
            _ => None,
        };
        Some((key, version, r.value(&mut Keys::new()).expect(READS).to_vec()))
    };
    let what = match r.u8().expect(READS) {
        said::STANDS => {
            for _ in &q.changes {
                assert_eq!(r.value_tree(), Ok(Value::Undefined), "the kernel's copy: a set or a remove has no result");
            }
            StepSaid::Stands(match &q.reads {
                StepReads::None => Vec::new(),
                StepReads::Row(key) => {
                    let mut bytes = Vec::new();
                    put_steps(&mut bytes, &key_steps(key));
                    row(r, bytes).into_iter().collect()
                }
                StepReads::Partition(_) => {
                    let rows = (0..r.varint().expect(READS)).map(|_| {
                        let key = r.steps().expect(READS).bytes().to_vec();
                        row(r, key).expect("the kernel's copy: a room's rows are there")
                    });
                    // They come in no order that holds: the run's is by key.
                    let mut rows: Vec<_> = rows.collect();
                    rows.sort();
                    rows
                }
            })
        }
        said::REFUSED => {
            let (at, code) = (r.varint().expect(READS), r.u8().expect(READS));
            if r.u8().expect(READS) == 1 {
                r.position().expect(READS);
            }
            StepSaid::Refused { at: u32::try_from(at).expect("few"), code }
        }
        said::CLASH => StepSaid::Clash,
        said::SKIPPED => StepSaid::Skipped,
        said::LATE => StepSaid::Late,
        other => panic!("the kernel's copy: a question was told {other}"),
    };
    assert!(r.rest().is_empty(), "the kernel's copy: what is said to a question ends with it");
    what
}

/// The parts of a step's effects a call of the path hands on, as bits: its
/// answers, its judgements, the sealed batch, what a take gives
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
/// What is said to a step's question.
const SAID: u8 = 1 << 7;

/// The parts of the effects that the path's call giving input `i` hands
/// on: `judge` the answers and the judgements, `hand_in`
/// those and which answers are handed-in writes' and calls' ends, `batch`
/// the batch, `dropped` and `lost` the answers and which are handed-in
/// writes', `committed` those and which are calls' ends, `apply` the count
/// of notices made, `take` what a take gives, and `appended`, `gained`,
/// `cut`, `Taken` and `listen` nothing. Every call reads its mask here, so a test
/// pins them all.
const fn reads(i: &Input<'_>) -> u8 {
    match i {
        Input::Asks(_) | Input::Call(_) => ANSWERS | JUDGED,
        Input::HandIn(_) => ANSWERS | JUDGED | HANDS | ENDS,
        Input::Step(_) => ANSWERS | JUDGED | ENDS | SAID,
        Input::Seal { .. } => BATCH,
        Input::Dropped { .. } | Input::Lost => ANSWERS | HANDS,
        Input::Committed { .. } => ANSWERS | HANDS | ENDS,
        Input::Apply(_) | Input::Opened(..) => MADE,
        Input::Take | Input::Ahead => TAKE,
        // No run beside the plain model feeds a lapse; one fills nothing.
        Input::Appended { .. }
        | Input::Gained { .. }
        | Input::Cut { .. }
        | Input::Taken
        | Input::Listen(_)
        | Input::Lapsed { .. } => 0,
    }
}

/// One step of `g` through its door, then the check that it filled only
/// the parts of the effects its call of the path hands on ([`reads`]).
fn door(g: &mut Group, c: &mut Chunks, fx: &mut Effects, i: Input<'_>, held: &dyn Held) {
    let (name, bits) = (input_name(&i), reads(&i));
    g.step_held(c, i, held, fx);
    unread(fx, name, bits);
}

/// An input's name, as the door's panics give it.
fn input_name(i: &Input<'_>) -> &'static str {
    match i {
        Input::Asks(_) => "Asks",
        Input::Call(_) => "Call",
        Input::HandIn(_) => "HandIn",
        Input::Step(_) => "Step",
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
        Input::Ahead => "Ahead",
        Input::Taken => "Taken",
        Input::Listen(_) => "Listen",
        Input::Lapsed { .. } => "Lapsed",
    }
}

/// Stops the run when the step for `input` filled a part of the effects
/// that its call of the path does not hand on (`reads`): the run would not
/// see it, so an answer given at the wrong input could pass; this names it
/// at once.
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
        (SAID, "a word to a question", !fx.said.is_empty()),
        (HANDS, "handed-in writes' answers", !fx.hands.is_empty()),
        (ENDS, "calls' ends", !fx.ends.is_empty()),
        (ENDS, "calls' values", !fx.results.is_empty()),
        // No run writes near 1 MiB, so no path call reads a batch the
        // door said is full (`links.4`; spec/SHELL.md 2.6).
        (0, "a batch to seal at 1 MiB", fx.full.is_some()),
    ];
    for (bit, what, filled) in parts {
        assert!(
            !filled || reads & bit != 0,
            "the kernel's copy: Input::{input} gave {what}, which no run reads from it"
        );
    }
}

/// A step of the run's, which is always text.
fn text(s: &[u8]) -> &str {
    core::str::from_utf8(s).expect("the kernel's copy: a run's step is text")
}

/// A run's key as SHAPES 5.1's row key: the partition, then the row if
/// the key has one, each a text step.
fn key_steps(k: &Key) -> Vec<Step<'_>> {
    let mut s = Vec::with_capacity(2);
    s.push(Step::Text(text(&k.partition)));
    if let Some(r) = &k.row {
        s.push(Step::Text(text(r)));
    }
    s
}

/// A run's value as SHAPES 4's.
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
/// run's value.
fn val_from(bytes: &[u8]) -> Val {
    fn val(v: Value) -> Val {
        match v {
            Value::Null => Val::Null,
            Value::Undefined => Val::Undef,
            Value::Bool(b) => Val::Bool(b),
            Value::Int(n) => Val::Int(n),
            Value::Text(t) => Val::Text(t.into_bytes()),
            Value::Bytes(b) => Val::Bytes(b),
            Value::Array(items) => Val::Array(items.into_iter().map(val).collect()),
            Value::Object(fs) => Val::Obj(fs.into_iter().map(|(k, v)| (k.into_bytes(), val(v))).collect()),
            Value::Float(x) => panic!("the kernel's copy: no run hands in a float: {x:?}"),
        }
    }
    val(Reader::new(bytes).value_tree().expect("the kernel's copy: a call's value reads back as SHAPES 4"))
}

/// A run's guard as the kernel's version (SHAPES 3.1). A run draws
/// a stale guard one below the version its client knows; for a key the
/// client never knew, (0, 0), that wraps to a sequence of 2^64 - 1, past
/// the 47 bits SHAPES 3 holds. Such a guard matches no version. Nor does
/// the largest sequence a version holds, since a seed writes far fewer than
/// 2^47 records to a slot: so a sequence past it goes as that one. Slice
/// 1's epoch is 0, so an epoch past SHAPES's split is no run's, and stops
/// the run by name.
fn guard_to(v: Version) -> wire::Version {
    let seq = v.seq.min(wire::version::SEQ_MAX);
    wire::Version::new(v.epoch, seq)
        .unwrap_or_else(|e| panic!("the kernel's copy: a guard's epoch {} is past SHAPES 3's split: {e:?}", v.epoch))
}

/// The kernel's version as the run's.
fn version_from(v: wire::Version) -> Version {
    Version { epoch: v.epoch(), seq: v.seq() }
}

/// The reply token of an ask: where its answer goes first, the endpoint
/// whose session made it, and its session's numbers.
fn reply_of(a: &Ask) -> Reply {
    Reply { link: a.reply, tag: a.origin, ask: a.link_ask, session: a.session }
}

/// The kernel's answer as the run compares it, to the endpoint its reply
/// token names.
fn answer_out(a: &kernel::Answer) -> AnswerOut {
    let r = a.reply;
    AnswerOut {
        to: r.link,
        answer: Answer {
            origin: r.tag,
            session: r.session,
            link_ask: r.ask,
            copy: u32::try_from(a.copy).expect("the kernel's copy: a copy number the run sent fits 32 bits"),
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

/// The kernel's notice as the run's: its bytes copied out of the arena.
fn notice(n: &kernel::Notice, arena: &[u8]) -> Notice {
    let bytes = n.bytes.map(|s| {
        let at = ix(s.at);
        arena[at..at + ix(s.len)].to_vec()
    });
    let (version, remove) = (version_from(n.version), n.flags & kernel::Notice::TYPE == Type::Remove.code());
    Notice { row: n.row, version, remove, gone: n.removed(), same: n.same(), bytes, before: None }
}

/// What the group counted, as the run's tally.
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

    #[test]
    fn a_guard_past_shapes_goes_as_the_largest_sequence_and_matches_no_version() {
        let past = Version { epoch: 0, seq: u64::MAX };
        let sent = guard_to(past);
        assert_eq!((sent.epoch(), sent.seq()), (0, wire::version::SEQ_MAX));
        // Every version a version can hold sits at or below it, and a seed
        // stamps none near it, so it matches none, as the run's did.
        assert!(sent > wire::Version::new(0, 1 << 40).expect("a version"));
        // A guard SHAPES holds goes as it is.
        for v in [Version::default(), Version { epoch: 0, seq: 9 }, Version { epoch: 3, seq: wire::version::SEQ_MAX }] {
            assert_eq!(version_from(guard_to(v)), v);
        }
        // An epoch past the split is no run's: slice 1's epoch is 0.
        extern crate std;
        let wide = Version { epoch: wire::version::EPOCH_MAX + 1, seq: 0 };
        let stop = std::panic::catch_unwind(|| guard_to(wide)).expect_err("no such epoch");
        let msg = stop.downcast_ref::<String>().expect("a panic's text");
        assert_eq!(msg, "the kernel's copy: a guard's epoch 65536 is past SHAPES 3's split: EpochTooBig");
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
                fx.ends.push(kernel::CallEnd { answer: 0, value: Span { at: 0, len: 0 }, places: Span::default() })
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
            assert_eq!(*msg, std::format!("the kernel's copy: Input::Lost gave {what}, which no run reads from it"));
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
            (Input::Ahead, "Ahead"),
            (Input::Taken, "Taken"),
            (Input::Listen(true), "Listen"),
        ];
        for (i, name) in names {
            assert_eq!(input_name(&i), name);
        }
    }

    #[test]
    fn each_path_call_hands_on_its_own_parts_of_the_effects() {
        // Each call of the path, the input it gives, and the parts it hands
        // on (`reads`). A mask too wide would let an effect given at the
        // wrong input pass unseen; one too narrow stops a run that is right.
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
            ("take", Input::Ahead, TAKE),
            ("take", Input::Taken, 0),
            ("listen", Input::Listen(true), 0),
        ];
        for (call, input, bits) in &calls {
            assert_eq!(reads(input), *bits, "{call}");
        }
    }
}
