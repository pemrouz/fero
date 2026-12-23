//! The kernel's event tables (the kernel's design, 5.2): for each event of
//! the leader-path page, E2 to E13, inputs through the door and the facts
//! expected after each, written by hand from the page. They drive one
//! `kernel::Group` alone, with no Raft and no world, so they run in
//! milliseconds.
//!
//! `cargo test -p sim` runs every table with every rule on. `sim-run
//! kernel-events --off <id>` runs them with one rule switched off, to see
//! that rule bite (the design's gate 10): a rule held by a table's code
//! turns that table red. A test here never switches a rule off, since the
//! one switch is shared by every thread of a test run.
//!
//! At step B1 the door is built and no input's function is, so the first
//! table is E12's: a restart's new copy holds nothing, which needs no
//! input. Each later step adds its events' tables as it builds them. Step
//! B4 adds E7's apply from the log's bytes and E11's follower, whose
//! batches are written here by hand with `wire`'s writers. Step B5 adds
//! E2's asks and E4's judge, whose asks are written here by hand too. Step
//! B6 adds E5's seal, E6's commit and E7's apply from the judge's tail
//! rows, and E4 seals, commits and applies its records the leader's way.
//! Step B7 adds E5's dropped proposal, E8's gain, E9's loss and E10's cut.
//! Step B8 adds E13's take, with and without a listener, and its reads as
//! of the last take. Step D1 adds the call: E2's call taken, a copy of it
//! and a call refused `gap`, E5's call in a dropped batch and E9's call at
//! a loss. A call's ask is written here by hand, as the parts the kernel's
//! judge reads of it. Step D2 adds the hand-in: E3's hand-in that goes on
//! and one that ends, the end alone, a throw and the late hand-ins, E5's
//! hand-ins at a drop and E9's at a loss. A hand-in is written here by
//! hand too, as SHAPES 10.2's bytes, with `wire`'s writers. Step D3 adds
//! `retry` behind a live call: E2's rule with E3's end of the run, which
//! asks are behind, and the run gone at E5's drop and at E9's loss. The
//! server's S6, its kernel half, adds to E13's listener table a row's
//! bytes before and the rows a take gives to read again (SHAPES 10.6 field
//! 5, 10.3 kind 8), in that table, so the list of tables is as it was.
//!
//! Stage M's M2 and M3 add the deriver's design's kernel rows (its 5.4), a
//! deriver's marked writes and bare marks through the same door. Their
//! events are named `KM1` to `KM7`, so they do not clash with the
//! leader-path page's planted mistakes M1 to M7. `KM3`, a marked write's
//! refusal on a first send, came once the owner read `client-sessions.7`
//! as a limit (V5-49 item 5) and `srchi-marks.6` was built.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::lead::{MOVED, NO_LEADER, RESOURCE, RETRY, SLOTS, THREW, UNKNOWN};
use crate::num::{ix, len64};
use kernel::chunks::CHUNK;
use kernel::judge::{ABSENT_ROW, BAD_KEY, BAD_SHAPE, CONFLICT, GAP, LEFT_OUT, SPARSE_HOLE};
use kernel::{Answer, CallAsk, Chunks, Effects, EndItem, Entry, Group, GroupOpts, Input, Reply, TableItem, Verdict};
use wire::ask::{begin_ask, put_ask_marked_write, put_ask_write, AskHead, AskKind, AskParts, Guard, Item, NO_PATH};
use wire::batch::{begin, seal, Head};
use wire::change::{put_change, put_steps, Step, Type};
use wire::hand::{put_hand_in, put_number};
use wire::record::{
    put_change_record, put_outcome_record, Body, Numbers, Outcome, HAS_MARK, KIND_OUTCOME, MARK_STREAM,
};
use wire::slot::slot_of;
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Version};

/// One group, the resource's chunks and the effects of its last step: what
/// a table drives.
#[derive(Debug)]
pub struct Bench {
    pub chunks: Chunks,
    pub g: Group,
    pub fx: Effects,
    /// The batches a table holds sealed and not yet applied, by index,
    /// which an ask's step gives the judge through the door (the kernel's
    /// design 2.5, "How the judge reads the log end for `shape-rule.2`").
    pub held: Vec<(u64, Vec<u8>)>,
}

impl Bench {
    /// A new group of the world's shape: the world's resource id, group 0,
    /// the world's two slots.
    #[must_use]
    pub fn new() -> Bench {
        let o =
            GroupOpts { resource: RESOURCE, group: 0, slots: SLOTS, held: (0, SLOTS), key: kernel::index::Key::FIXED };
        Bench { chunks: Chunks::new(), g: Group::new(&o), fx: Effects::new(), held: Vec::new() }
    }

    /// One input through the door, with the batches held given to it.
    /// The bench keeps them as a driver does (the kernel's design 2.5): a
    /// batch sealed by [`seal_open`] as index 0 until it is appended, the
    /// entries a gain or a drop hands, each let go at its apply, all at a
    /// loss, those past the cut at a cut.
    pub fn step(&mut self, i: Input<'_>) {
        match &i {
            Input::Appended { index, .. } => {
                if let Some(h) = self.held.iter_mut().find(|h| h.0 == 0) {
                    h.0 = *index;
                }
            }
            Input::Apply(e) => self.held.retain(|h| h.0 == 0 || h.0 > e.index),
            Input::Gained { tail, .. } | Input::Dropped { tail, .. } => {
                self.held = tail.iter().map(|e| (e.index, e.data.to_vec())).collect();
            }
            Input::Lost => self.held.clear(),
            Input::Cut { from } => self.held.retain(|h| h.0 == 0 || h.0 < *from),
            _ => {}
        }
        self.g.step_held(&mut self.chunks, i, &self.held, &mut self.fx);
    }
}

impl Default for Bench {
    fn default() -> Bench {
        Bench::new()
    }
}

/// One event table: a name, the page's event it holds, and the run, which
/// gives what went wrong.
#[derive(Debug)]
pub struct Table {
    pub name: &'static str,
    pub event: &'static str,
    pub run: fn(&mut Bench) -> Result<(), String>,
}

/// Every table, in the page's order of events, then the deriver's
/// design's kernel rows.
pub const TABLES: [Table; 37] = [
    Table { name: "asks", event: "E2", run: asks },
    Table { name: "call", event: "E2", run: call_table },
    Table { name: "call-copy", event: "E2", run: call_copy_table },
    Table { name: "call-gap", event: "E2", run: call_gap_table },
    Table { name: "retry", event: "E2", run: retry_table },
    Table { name: "retry-part", event: "E2", run: retry_part_table },
    Table { name: "hand", event: "E3", run: hand_table },
    Table { name: "hand-end", event: "E3", run: hand_end_table },
    Table { name: "hand-threw", event: "E3", run: hand_threw_table },
    Table { name: "hand-late", event: "E3", run: hand_late_table },
    Table { name: "judge", event: "E4", run: judge_table },
    Table { name: "seal", event: "E5", run: seal_table },
    Table { name: "drop", event: "E5", run: drop_table },
    Table { name: "call-drop", event: "E5", run: call_drop_table },
    Table { name: "hand-drop", event: "E5", run: hand_drop_table },
    Table { name: "retry-drop", event: "E5", run: retry_drop_table },
    Table { name: "commit", event: "E6", run: commit_table },
    Table { name: "apply-bytes", event: "E7", run: apply_bytes },
    Table { name: "apply-rows", event: "E7", run: apply_rows },
    Table { name: "gain", event: "E8", run: gain_table },
    Table { name: "loss", event: "E9", run: loss_table },
    Table { name: "call-loss", event: "E9", run: call_loss_table },
    Table { name: "hand-loss", event: "E9", run: hand_loss_table },
    Table { name: "retry-loss", event: "E9", run: retry_loss_table },
    Table { name: "cut", event: "E10", run: cut_table },
    Table { name: "follower", event: "E11", run: follower },
    Table { name: "new-copy", event: "E12", run: new_copy },
    Table { name: "take", event: "E13", run: take_table },
    Table { name: "listen", event: "E13", run: listen_table },
    Table { name: "reads", event: "E13", run: reads_table },
    Table { name: "mark-write", event: "KM1", run: mark_write },
    Table { name: "mark-repeat", event: "KM2", run: mark_repeat },
    Table { name: "mark-refused", event: "KM3", run: mark_refused },
    Table { name: "mark-bare", event: "KM4", run: mark_bare },
    Table { name: "mark-left-out", event: "KM5", run: mark_left_out },
    Table { name: "marks-of", event: "KM6", run: marks_of },
    Table { name: "mark-new-leader", event: "KM7", run: mark_new_leader },
];

/// Runs one table on a new bench: with every rule on, or with the rule
/// `off` switched off. The switch is left as the run set it.
///
/// # Errors
/// What the table saw go wrong.
///
/// # Panics
/// When an input the table gives is not built yet, as the door's panic
/// names it.
pub fn run(t: &Table, off: Option<&str>) -> Result<(), String> {
    match off {
        Some(id) => rule::switch_off(id),
        None => rule::switch_all_on(),
    }
    (t.run)(&mut Bench::new())
}

/// `Ok` when `good`, else what was wanted.
fn want(good: bool, what: &str) -> Result<(), String> {
    if good {
        Ok(())
    } else {
        Err(String::from(what))
    }
}

/// One record of a table's batch, on the row `["p", row]`.
enum Rec<'a> {
    /// A write of `value` at the field path `path`; a whole-row set when
    /// the path is empty.
    Set(&'a str, &'a [&'a str], Value),
    /// A remove at `path`; the whole row's when it is empty.
    Remove(&'a str, &'a [&'a str]),
    /// An outcome that changes no row: a remove of nothing.
    Nothing(&'a str),
    /// A call taken on the row, in the call's own partition
    /// ([`call_part`]): the take record, an outcome with no change.
    Call(&'a str),
    /// The record a handed-in write leaves: this record in the slot
    /// leader's own stream, 0, its number its sequence and its floor that
    /// number (the kernel's design, 2.8).
    Own(&'a Rec<'a>),
}

/// The text steps of `names`.
fn steps<'a>(names: &[&'a str]) -> Vec<Step<'a>> {
    names.iter().map(|s| Step::Text(s)).collect()
}

/// A row key's bytes, as a place holds them: SHAPES 5.1's row-key list.
fn key(row: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, &steps(&["p", row]));
    out
}

/// The partition a table's call on `row` goes to: one of its own, in
/// `p`'s slot. While a call of a stream to a partition runs, a later ask
/// of that stream to that partition is refused `retry`
/// (`stream-numbers.16`), so a table that takes several calls of stream 1,
/// or a write of it beside one, gives each call a partition no other ask
/// of the table names. It shares `p`'s slot, so the stream, its numbers
/// and the slot's sequences are what they would be on `p`. With the slot
/// taken from the whole row key, `record-key.1`'s off form, the call's key
/// also falls where `["p", row]` falls, so a table reads the same there.
fn call_part(row: &str) -> String {
    let whole = |part: &str| {
        let mut out = Vec::new();
        put_steps(&mut out, &steps(&[part, row]));
        slot_of(&out, 1)
    };
    (0u32..)
        .map(|n| format!("{row}@{n}"))
        .find(|part| slot_of(part.as_bytes(), 1) == slot_of(b"p", 1) && whole(part) == whole("p"))
        .expect("some partition falls in each slot")
}

/// A call's row key: `row` in the call's own partition.
fn call_key(row: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, &steps(&[&call_part(row), row]));
    out
}

/// A value's bytes (SHAPES 4).
fn bytes(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

/// An object of int fields.
fn obj(fields: &[(&str, i32)]) -> Value {
    Value::Object(fields.iter().map(|&(k, n)| (String::from(k), Value::Int(n))).collect())
}

/// A batch of `recs` as a leader of `term` seals it, its first record at
/// offset `base`. Each record's sequence is its offset, so a row's version
/// after a record is (0, that offset). A record is in stream 1, numbered by
/// its sequence with floor 0, unless it is a handed-in write's.
fn batch(term: u64, base: u64, recs: &[Rec<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    begin(&mut out);
    let mut keys = Keys::new();
    for (seq, r) in (base..).zip(recs) {
        let (r, n) = match r {
            Rec::Own(inner) => (*inner, Numbers { stream: 0, number: seq, floor: seq }),
            other => (other, Numbers { stream: 1, number: seq, floor: 0 }),
        };
        let mut change = Vec::new();
        let (ty, row, path, value) = match r {
            Rec::Set(row, path, v) => (Type::Update, row, path, Some(bytes(v))),
            Rec::Remove(row, path) => (Type::Remove, row, path, None),
            Rec::Own(_) => unreachable!("a table's own record holds a record of another kind"),
            Rec::Nothing(row) | Rec::Call(row) => {
                let call = matches!(r, Rec::Call(_));
                let outcome = if call { Outcome::CallTaken } else { Outcome::Nothing };
                let part = if call { call_part(row) } else { String::from("p") };
                put_steps(&mut change, &steps(&[&part, row]));
                let rows = Reader::new(&change).steps().expect("a row key reads back");
                put_outcome_record(&mut out, seq, &n, &rows, outcome);
                continue;
            }
        };
        put_change(&mut change, &steps(&["p", row]), &steps(path), None, value.as_deref());
        let c = Reader::new(&change).change(ty, false, &mut keys).expect("a change reads back");
        put_change_record(&mut out, seq, &n, &c);
    }
    let head = Head { resource: RESOURCE, group: 0, term, base, time: 0 };
    let count = u32::try_from(recs.len()).expect("a table's batch is short");
    seal(&mut out, &head, count).expect("a table's batch seals");
    out
}

/// Applies `data` as entry `index` of `term`.
fn apply(b: &mut Bench, index: u64, term: u64, data: &[u8]) {
    b.step(Input::Apply(Entry { index, term, data }));
}

/// `Ok` when the applied rows are `rows`, each a row's name, the sequence
/// of its version and its value, as a set; else what was wanted, and what
/// the group holds.
fn want_rows(b: &Bench, rows: &[(&str, u64, Value)], what: &str) -> Result<(), String> {
    let mut held = Vec::new();
    b.g.rows(&b.chunks, &mut |k, v, val| held.push((k.to_vec(), v.epoch(), v.seq(), val.to_vec())));
    held.sort();
    let mut wanted: Vec<_> = rows.iter().map(|(r, seq, v)| (key(r), 0, *seq, bytes(v))).collect();
    wanted.sort();
    want(held == wanted, &format!("{what}: the rows are {held:?}"))
}

/// `Ok` when every place's log end is its applied version and presence: a
/// follower keeps no log-end facts apart from the applied ones.
fn want_end_applied(b: &Bench, what: &str) -> Result<(), String> {
    for k in 0..b.chunks.count() {
        for at in 0..CHUNK {
            let row = Chunks::row(k, at);
            let p = b.chunks.place(row);
            if (p.end(), p.here_at_end()) != (p.applied(), p.here_applied()) {
                let (end, here) = (p.end(), p.here_at_end());
                return Err(format!("{what}: row {row}'s log end is {end:?} {here}, not its applied state"));
            }
        }
    }
    Ok(())
}

/// One ask of a table, in stream 1 unless it names another, on the row
/// `["p", row]`: its write and its numbers.
#[derive(Clone)]
struct Ask<'a> {
    row: &'a str,
    path: &'a [&'a str],
    /// The value set; `None` for a remove.
    value: Option<Value>,
    /// The version guard's sequence, under epoch 0.
    guard: Option<u64>,
    number: u64,
    before: u64,
    floor: u64,
    copy: u64,
    stream: u64,
    /// Bit 6 of the write's kind byte: a deriver's marked write.
    marked: bool,
    /// A deriver's bare mark to this output slot, in place of the write.
    bare: Option<u16>,
    /// How many items the ask says it holds.
    count: u64,
    /// A `lock` guard in place of the version guard: slice 4 leaves it out
    /// until A3.
    lock: bool,
}

/// A write of `value` at the field path `path` (a whole-row set when it is
/// empty), numbered `number` right after `number - 1`.
fn set<'a>(row: &'a str, path: &'a [&'a str], value: Value, number: u64) -> Ask<'a> {
    Ask {
        row,
        path,
        value: Some(value),
        guard: None,
        number,
        before: number - 1,
        floor: 0,
        copy: 0,
        stream: 1,
        marked: false,
        bare: None,
        count: 1,
        lock: false,
    }
}

/// A deriver reader's name part, bits 12 to 62 of its streams.
const NAME: u64 = 0x3_9cf6_1f15_2e4a;

/// The deriver reader's stream on source slot `source`.
const fn deriver(source: u64) -> u64 {
    MARK_STREAM | (NAME << 12) | source
}

/// A deriver's marked write of `value` to the whole row, numbered `number`
/// in [`deriver`]`(7)` right after `before`.
fn marked(row: &str, value: Value, number: u64, before: u64) -> Ask<'_> {
    Ask { stream: deriver(7), marked: true, before, ..set(row, &[], value, number) }
}

/// A deriver's bare mark to output slot `slot`, numbered `number` in
/// [`deriver`]`(7)` right after `before`.
fn bare(slot: u16, number: u64, before: u64) -> Ask<'static> {
    Ask { stream: deriver(7), bare: Some(slot), before, ..set("x", &[], Value::Null, number) }
}

/// A remove at `path`, the whole row's when it is empty.
fn remove<'a>(row: &'a str, path: &'a [&'a str], number: u64) -> Ask<'a> {
    Ask { value: None, ..set(row, path, Value::Null, number) }
}

impl Ask<'_> {
    fn guard(self, seq: u64) -> Self {
        Ask { guard: Some(seq), ..self }
    }
    fn copy(self, copy: u64) -> Self {
        Ask { copy, ..self }
    }
    fn before(self, before: u64) -> Self {
        Ask { before, ..self }
    }
    fn floor(self, floor: u64) -> Self {
        Ask { floor, ..self }
    }
    fn stream(self, stream: u64) -> Self {
        Ask { stream, ..self }
    }
    fn marked(self, marked: bool) -> Self {
        Ask { marked, ..self }
    }
    fn count(self, count: u64) -> Self {
        Ask { count, ..self }
    }
    fn lock(self) -> Self {
        Ask { lock: true, ..self }
    }

    /// The write's bytes (SHAPES 7.5 fields 14 and 15), bit 6 set when it
    /// is marked.
    fn write(&self) -> Vec<u8> {
        let value = self.value.as_ref().map(bytes);
        let ty = if self.value.is_some() { Type::Update } else { Type::Remove };
        let guard = match (self.lock, self.guard) {
            (true, _) => Guard::Lock("l", version(1)),
            (false, Some(seq)) => Guard::Version(version(seq)),
            (false, None) => Guard::None,
        };
        let (rows, path) = (steps(&["p", self.row]), steps(self.path));
        let put = if self.marked { put_ask_marked_write } else { put_ask_write };
        let mut out = Vec::new();
        put(&mut out, ty, &rows, &path, None, value.as_deref(), guard);
        out
    }
}

/// The version of sequence `seq` under epoch 0.
fn version(seq: u64) -> Version {
    Version::new(0, seq).expect("a table's sequence is small")
}

/// Gives `asks` through the door in one step. Each answer's reply token
/// carries the ask's number.
fn judge(b: &mut Bench, asks: &[Ask<'_>]) {
    let writes: Vec<Vec<u8>> = asks.iter().map(Ask::write).collect();
    let mut keys = Keys::new();
    let mut list = Vec::new();
    for (a, w) in asks.iter().zip(&writes) {
        let item = match a.bare {
            Some(slot) => Item::Mark(slot),
            None => Item::Write(Reader::new(w).ask_write(&mut keys).expect("a table's write reads back")),
        };
        let (stream, number, floor, copy, before, count) = (a.stream, a.number, a.floor, a.copy, a.before, a.count);
        let parts = AskParts { stream, number, floor, copy, before, count, item };
        list.push(kernel::Ask { reply: Reply { link: 0, tag: 0, ask: a.number, session: 1 }, parts });
    }
    b.step(Input::Asks(&list));
}

/// An answer as a table reads it: the ask's number, its copy, its code,
/// the sequences of its version and its current, and whether it is
/// skipped.
type Said = (u64, u64, u8, Option<u64>, Option<u64>, bool);

fn said(a: &Answer) -> Said {
    (a.reply.ask, a.copy, a.code, a.version.map(|v| v.seq()), a.current.map(|v| v.seq()), a.skipped)
}

/// Done, with the version of sequence `seq`.
fn done(number: u64, copy: u64, seq: u64) -> Said {
    (number, copy, 0, Some(seq), None, false)
}

/// The answers the last step gave at once.
fn now(b: &Bench) -> Vec<Said> {
    b.fx.answers.iter().map(said).collect()
}

/// Every answer waiting for a commit, in the order judged.
fn waiting(b: &Bench) -> Vec<Said> {
    let mut out = Vec::new();
    b.g.waiting(&mut |a| out.push(said(&a)));
    out
}

/// The last step's verdicts.
fn verdicts(b: &Bench) -> Vec<Verdict> {
    b.fx.judged.iter().map(|j| j.verdict).collect()
}

/// `Ok` when the last step's verdicts are `want` and its answers given at
/// once are `at_once`.
fn want_judged(b: &Bench, want_v: &[Verdict], at_once: &[Said], what: &str) -> Result<(), String> {
    let got = verdicts(b);
    want(got == want_v, &format!("{what}: the verdicts are {got:?}"))?;
    let got = now(b);
    want(got == at_once, &format!("{what}: the answers given at once are {got:?}"))
}

/// `Ok` when the newest answers waiting are `last`.
fn want_waiting(b: &Bench, last: &[Said], what: &str) -> Result<(), String> {
    let w = waiting(b);
    let tail = w.get(w.len().saturating_sub(last.len())..).unwrap_or_default();
    want(tail == last, &format!("{what}: the answers waiting end {tail:?}"))
}

/// The log-end facts of row `["p", row]`: its version's sequence, whether
/// it is there, and whether only the overlay holds it.
fn end_row(b: &Bench, row: &str) -> Option<(u64, bool, bool)> {
    let want_key = key(row);
    let mut found = None;
    b.g.log_end(&b.chunks, &mut |e| {
        if let EndItem::Row { key, version, here, overlay } = e {
            if key == want_key.as_slice() {
                found = Some((version.seq(), here, overlay));
            }
        }
    });
    found
}

/// Stream 1's mark at the log end, in the slot of partition `p`.
fn end_mark(b: &Bench) -> Option<u64> {
    let slot = p_slot();
    let mut found = None;
    b.g.log_end(&b.chunks, &mut |e| {
        if let EndItem::Mark { slot: s, stream: 1, mark } = e {
            if s == slot {
                found = Some(mark);
            }
        }
    });
    found
}

/// The slot of partition `p` in the world's two slots.
fn p_slot() -> u32 {
    u32::from(slot_of(b"p", 1))
}

/// How many records the open batch holds.
fn records(b: &Bench) -> u32 {
    b.g.open().1
}

/// What the resets have reached so far, as PK7 counts it: the tail rows
/// they walked; the places read and written, each counted inside the one
/// way to it, whoever reaches it; and the streams the stream table handed
/// out and the slots whose sequences were read or written, each counted
/// inside its table.
fn reached(b: &Bench) -> [u64; 5] {
    let t = b.g.tally();
    [t.reset_rows, b.chunks.reads(), b.chunks.writes(), t.streams_reached, t.slots_reached]
}

/// Stream 1's kept answer for `number` at the log end: the index of the
/// entry that holds its record, 0 while that has none.
fn kept_index(b: &Bench, number: u64) -> Option<u64> {
    let mut found = None;
    b.g.log_end(&b.chunks, &mut |e| {
        if let EndItem::Kept { stream: 1, number: n, index, .. } = e {
            if n == number {
                found = Some(index);
            }
        }
    });
    found
}

/// Writer time at the log end.
fn end_time(b: &Bench) -> Option<u64> {
    let mut found = None;
    b.g.log_end(&b.chunks, &mut |e| {
        if let EndItem::Time(t) = e {
            found = Some(t);
        }
    });
    found
}

/// Stream 1's applied mark, in the slot of partition `p`.
fn applied_mark(b: &Bench) -> Option<u64> {
    let slot = p_slot();
    let mut found = None;
    b.g.table(&mut |t| {
        if let TableItem::Mark { slot: s, stream: 1, mark } = t {
            if s == slot {
                found = Some(mark);
            }
        }
    });
    found
}

/// A gain of `term` with nothing to fold: a new copy leads.
fn gain(b: &mut Bench, term: u64) {
    b.step(Input::Gained { term, tail: &[] });
}

/// A gain of `term` with the log's tail `tail`: each entry past the
/// applied state, as its index, its term and its bytes.
fn gain_on(b: &mut Bench, term: u64, tail: &[(u64, u64, &[u8])]) {
    let entries: Vec<Entry<'_>> = tail.iter().map(|&(index, term, data)| Entry { index, term, data }).collect();
    b.step(Input::Gained { term, tail: &entries });
}

/// The whole log end as a table compares two copies: each item, as a set.
fn ends(b: &Bench) -> Vec<String> {
    let mut out = Vec::new();
    b.g.log_end(&b.chunks, &mut |e| out.push(format!("{e:?}")));
    out.sort();
    out
}

/// The log end as [`ends`] gives it, each key's facts without whether only
/// the overlay holds it: an apply moves a key from the overlay to its place
/// and leaves its facts as they were.
fn facts(b: &Bench) -> Vec<String> {
    let mut out = Vec::new();
    b.g.log_end(&b.chunks, &mut |e| {
        out.push(match e {
            EndItem::Row { key, version, here, .. } => format!("Row {key:?} {version:?} {here}"),
            other => format!("{other:?}"),
        });
    });
    out.sort();
    out
}

/// `Ok` when the whole log end is the applied state: each place's facts,
/// no key in the overlay, and each slot's sequence, each stream's mark and
/// kept answers and writer time as applied.
fn want_end_is_applied(b: &Bench, what: &str) -> Result<(), String> {
    want_end_applied(b, what)?;
    let (mut overlay, mut end) = (0u32, Vec::new());
    b.g.log_end(&b.chunks, &mut |e| match e {
        EndItem::Row { overlay: true, .. } => overlay += 1,
        EndItem::Row { .. } => {}
        EndItem::Seq { slot, seq } => end.push(TableItem::Seq { slot, seq }),
        EndItem::Mark { slot, stream, mark } => end.push(TableItem::Mark { slot, stream, mark }),
        EndItem::Kept { slot, stream, number, code, version, current, index } => {
            end.push(TableItem::Kept { slot, stream, number, code, version, current, index });
        }
        EndItem::Time(t) => end.push(TableItem::Time(t)),
    });
    want(overlay == 0, &format!("{what}: {overlay} keys are still in the overlay"))?;
    let mut applied = table_of(b);
    applied.sort_unstable();
    end.sort_unstable();
    want(end == applied, &format!("{what}: the log end's tables are {end:?}, applied {applied:?}"))
}

/// The head's offset and term of a sealed batch, and its records' bytes.
fn sealed_parts(data: &[u8], what: &str) -> Result<(u64, u64, Vec<u8>), String> {
    let mut keys = Keys::new();
    let read = wire::batch::read(data, &mut keys).map_err(|why| format!("{what}: the batch does not read: {why:?}"))?;
    Ok((read.head().base, read.head().term, read.records_bytes().to_vec()))
}

/// Seals the open batch with `clock` and takes the sealed batch out of the
/// effects by swap, leaving a buffer of its room for the next seal (the
/// kernel's design, 2.4). Empty when the open batch held no record.
fn seal_open(b: &mut Bench, clock: u64) -> Vec<u8> {
    b.step(Input::Seal { clock });
    let mut sealed = Vec::with_capacity(b.fx.batch.capacity());
    core::mem::swap(&mut sealed, &mut b.fx.batch);
    if !sealed.is_empty() {
        b.held.push((0, sealed.clone()));
    }
    sealed
}

/// The leader's whole way for its open batch: sealed with `clock`,
/// appended as entry `index` of `term`, committed and applied. Gives the
/// answers the commit sent, and the batch.
fn seal_through(b: &mut Bench, index: u64, term: u64, clock: u64) -> (Vec<Said>, Vec<u8>) {
    let data = seal_open(b, clock);
    b.step(Input::Appended { index, term });
    b.step(Input::Committed { index });
    let sent = now(b);
    apply(b, index, term, &data);
    (sent, data)
}

/// Each applied row as a table compares two copies: key, version and
/// value, in the order places were given.
fn rows_of(b: &Bench) -> Vec<(Vec<u8>, Version, Vec<u8>)> {
    let mut out = Vec::new();
    b.g.rows(&b.chunks, &mut |k, v, val| out.push((k.to_vec(), v, val.to_vec())));
    out
}

/// The applied tables as a table compares two copies.
fn table_of(b: &Bench) -> Vec<TableItem> {
    let mut out = Vec::new();
    b.g.table(&mut |t| out.push(t));
    out
}

/// E2, the asks a step hands the leader: their keys hashed, then their key
/// index entries found, then their places touched, before any is judged;
/// then each judged in order, as if each came in a step of its own. Each
/// ask probes the key index once, at the warming, and goes on from there
/// when judged: a new key judged again after its take in the same step
/// finds its entry by going on from its hole, which its take filled, with
/// no second probe (CP3). A repeat finds no entry, since the stream check
/// answers it first. A call's take through E4's stream check is stage D's.
fn asks(b: &mut Bench) -> Result<(), String> {
    let asks = [
        set("arow", &[], obj(&[]), 1),
        set("brow", &[], Value::Int(2), 2),
        set("arow", &["f"], Value::Int(3), 3),
        set("brow", &[], Value::Int(2), 2).copy(1),
        set("crow", &[], Value::Int(9), 9).before(8),
        set("brow", &[], Value::Int(4), 4).guard(1),
        remove("drow", &[], 4),
    ];
    judge(b, &asks);
    let v = version;
    let want_v = [
        Verdict::Taken(v(1)),
        Verdict::Taken(v(2)),
        Verdict::Taken(v(3)),
        Verdict::Repeat,
        Verdict::Gap,
        Verdict::Conflict(v(2)),
        Verdict::Nothing(Version::ZERO),
    ];
    want_judged(b, &want_v, &[(9, 0, GAP, None, None, false)], "the step")?;
    let w = [done(1, 0, 1), done(2, 0, 2), done(3, 0, 3), done(2, 1, 2), (4, 0, CONFLICT, None, Some(2), false)];
    want_waiting(b, &[w.as_slice(), &[done(4, 0, 0)]].concat(), "the step")?;
    want(records(b) == 4, "the three takes and the remove of nothing are the open batch's records")?;
    let t = b.g.tally();
    let probes = (t.index_finds, t.stream_finds);
    want(probes == (7, 7), &format!("one probe of each table for each ask: {probes:?}"))?;
    // The same asks, one a step.
    let mut one = Bench::new();
    let mut at_once = Vec::new();
    for a in &asks {
        judge(&mut one, core::slice::from_ref(a));
        at_once.extend(now(&one));
    }
    want(at_once == now(b), "one a step, the same answers go at once")?;
    want(waiting(&one) == waiting(b), "one a step, the same answers wait")?;
    want(one.g.open() == b.g.open(), "one a step, the open batch holds the same bytes")?;
    let mut ends = [Vec::new(), Vec::new()];
    for (bench, end) in [&*b, &one].into_iter().zip(&mut ends) {
        bench.g.log_end(&bench.chunks, &mut |e| end.push(format!("{e:?}")));
    }
    want(ends[0] == ends[1], "one a step, the same log end")
}

/// E4, the judge, one write at a time, at the log end, in
/// `writer-judging.7`'s order: a repeat at or below the mark answered from
/// its kept answer once that has committed; `gap` at once; a stale guard
/// refused `conflict` with the row's version, a first send's resting with
/// no record and a resend's logged; a field write to a row not there
/// refused `absent-row`; a remove of nothing logged with the row's
/// version; a take, its record in the open batch, its facts at the log end
/// (a new key's in the overlay), its answer kept and waiting. A floor
/// drops kept answers, and a repeat of one dropped is `skipped`. Applied,
/// the records move each new key to its place and note each number; the
/// judge then reads the log end, not the applied state. Applied in part,
/// a place keeps a log end past its record, and a key leaving the overlay
/// takes the overlay's facts (2.6 of the kernel's design). Each batch is
/// sealed, appended, committed and applied the leader's way (E5 to E7),
/// and a commit sends every answer waiting on its batch. Since V5-50 (step
/// B11c), a field write below bytes by a name refused `bad-shape` as a
/// final refusal: a first send's resting with no record, a resend's logged,
/// and a late first copy given the kept refusal (`shape-rule.3`).
fn judge_table(b: &mut Bench) -> Result<(), String> {
    let v = version;
    gain(b, 1);
    judge(b, &[set("x", &[], obj(&[]), 1)]);
    want_judged(b, &[Verdict::Taken(v(1))], &[], "a whole-row set of a new key")?;
    want_waiting(b, &[done(1, 0, 1)], "the take")?;
    want(end_row(b, "x") == Some((1, true, true)), "a new key's facts are in the overlay")?;
    want(end_mark(b) == Some(1) && records(b) == 1, "the take raised the mark and wrote a record")?;
    judge(b, &[set("x", &["a"], Value::Int(1), 2)]);
    want_judged(b, &[Verdict::Taken(v(2))], &[], "a field write to the key in the overlay")?;
    want(end_row(b, "x") == Some((2, true, true)), "the field write moved the overlay's version")?;
    judge(b, &[set("x", &["a"], Value::Int(1), 2).copy(1)]);
    want_judged(b, &[Verdict::Repeat], &[], "a copy at the mark")?;
    want_waiting(b, &[done(2, 1, 2)], "a repeat waits on its kept answer in the open batch")?;
    judge(b, &[set("x", &[], obj(&[]), 5).before(4)]);
    want_judged(b, &[Verdict::Gap], &[(5, 0, GAP, None, None, false)], "a number before above the mark")?;
    want(records(b) == 2 && end_mark(b) == Some(2), "a gap changes nothing")?;
    let stale = set("x", &[], obj(&[]), 3).guard(1);
    judge(b, core::slice::from_ref(&stale));
    want_judged(b, &[Verdict::Conflict(v(2))], &[], "a stale guard, first sent")?;
    want_waiting(b, &[(3, 0, CONFLICT, None, Some(2), false)], "a first send's refusal rests on the open batch")?;
    want(records(b) == 2 && end_mark(b) == Some(2), "a first send's refusal logs nothing")?;
    judge(b, &[stale.clone().copy(1)]);
    want_judged(b, &[Verdict::Conflict(v(2))], &[], "the stale guard resent")?;
    want(records(b) == 3 && end_mark(b) == Some(3), "a resend's refusal is logged")?;
    judge(b, &[stale.copy(2)]);
    want_judged(b, &[Verdict::Repeat], &[], "the stale guard sent once more")?;
    want_waiting(b, &[(3, 2, CONFLICT, None, Some(2), false)], "it gets the kept refusal")?;
    judge(b, &[set("y", &["a"], Value::Int(1), 4)]);
    want_judged(b, &[Verdict::Refused(ABSENT_ROW)], &[], "a field write to a row not there")?;
    want(records(b) == 3 && end_row(b, "y").is_none(), "absent-row, first sent, logs nothing")?;
    judge(b, &[remove("z", &[], 4)]);
    want_judged(b, &[Verdict::Nothing(Version::ZERO)], &[], "a remove of a row never written")?;
    want_waiting(b, &[done(4, 0, 0)], "a remove of nothing is answered with the row's version")?;
    want(records(b) == 4 && end_row(b, "z").is_none(), "it logs a record and leaves no row")?;
    judge(b, &[remove("x", &[], 5)]);
    want_judged(b, &[Verdict::Taken(v(5))], &[], "a whole remove of the key in the overlay")?;
    want(end_row(b, "x") == Some((5, false, true)), "the key is gone at the log end")?;
    // The writer's floor drops the answers kept below it. Row w's key has
    // another slot than its partition's: its record goes in p's slot.
    judge(b, &[set("w", &[], Value::Int(1), 6).floor(2)]);
    want_judged(b, &[Verdict::Taken(v(6))], &[], "a write with floor 2, in partition p's slot")?;
    judge(b, &[set("x", &["a"], Value::Int(1), 1).copy(1), set("x", &["a"], Value::Int(1), 2).copy(2)]);
    want_judged(b, &[Verdict::Repeat, Verdict::Repeat], &[], "two copies below the mark")?;
    let skipped = (1, 1, 0, None, None, true);
    want_waiting(b, &[skipped, done(2, 2, 2)], "1 was dropped by the floor and is skipped; 2 is kept")?;
    // Applied: each key leaves the overlay for a place, and each number is
    // noted in the applied stream table.
    let before = waiting(b);
    let (sent, _) = seal_through(b, 1, 1, 4);
    want(sent == before, &format!("the commit sent every answer waiting, in the order judged: {sent:?}"))?;
    want(waiting(b).is_empty(), "no answer waits once its batch has committed")?;
    want_rows(b, &[("w", 6, Value::Int(1))], "applied, x was removed and w is there")?;
    want(end_row(b, "x") == Some((5, false, false)), "x has a place, removed")?;
    want(end_row(b, "w") == Some((6, true, false)), "w has a place")?;
    let mut table = Vec::new();
    b.g.table(&mut |t| table.push(t));
    let ps = p_slot();
    let seqs: Vec<u64> = table
        .iter()
        .filter_map(|t| match t {
            TableItem::Seq { slot, seq } if *slot == ps => Some(*seq),
            _ => None,
        })
        .collect();
    want(seqs == [6], &format!("p's slot applied sequence 6: {seqs:?}"))?;
    let mark = table.iter().find_map(|t| match t {
        TableItem::Mark { slot, stream: 1, mark } if *slot == ps => Some(*mark),
        _ => None,
    });
    want(mark == Some(6), &format!("the applied mark is the last number: {mark:?}"))?;
    let kept: Vec<(u64, u64)> = table
        .iter()
        .filter_map(|t| match t {
            TableItem::Kept { number, index, .. } => Some((*number, *index)),
            _ => None,
        })
        .collect();
    want(kept == [(2, 1), (3, 1), (4, 1), (5, 1), (6, 1)], &format!("kept from the floor, in entry 1: {kept:?}"))?;
    want(table.last() == Some(&TableItem::Time(4)), "the batch's writer time is applied")?;
    // The judge reads the log end: w's version there moves past its
    // applied one.
    judge(b, &[set("w", &[], Value::Int(2), 7).guard(6)]);
    want_judged(b, &[Verdict::Taken(v(7))], &[], "a write guarded by w's version")?;
    let entry2 = seal_open(b, 5);
    b.step(Input::Appended { index: 2, term: 1 });
    judge(b, &[set("w", &[], Value::Int(3), 8).guard(7)]);
    want_judged(b, &[Verdict::Taken(v(8))], &[], "a write guarded by w's log-end version, not its applied one")?;
    judge(b, &[remove("w", &[], 9), remove("w", &[], 10)]);
    let nothing = Verdict::Nothing(v(9));
    want_judged(b, &[Verdict::Taken(v(9)), nothing], &[], "a remove, then a remove of the row gone at the log end")?;
    // Part of what was judged applied: a place keeps a log end past its
    // record, and a key leaving the overlay takes the overlay's facts.
    b.step(Input::Committed { index: 2 });
    apply(b, 2, 1, &entry2);
    want(end_row(b, "w") == Some((9, false, false)), "w's record 7 applied alone: w stays gone at the log end")?;
    judge(b, &[remove("w", &[], 11)]);
    want_judged(b, &[Verdict::Nothing(v(9))], &[], "a remove of w after its record 7 applied")?;
    judge(b, &[set("n", &[], obj(&[]), 12)]);
    let entry3 = seal_open(b, 6);
    b.step(Input::Appended { index: 3, term: 1 });
    judge(b, &[set("n", &["a"], Value::Int(1), 13)]);
    b.step(Input::Committed { index: 3 });
    apply(b, 3, 1, &entry3);
    want(
        end_row(b, "n") == Some((13, true, false)),
        "n's whole set applied alone: its place holds the field write's version",
    )?;
    judge(b, &[set("n", &["a"], Value::Int(2), 14).guard(13)]);
    want_judged(b, &[Verdict::Taken(v(14))], &[], "a write guarded by n's log-end version")?;
    // A field write below bytes by a name that is not an index or `length`
    // (`shape-rule.3`, V5-50): refused `bad-shape`, a final refusal. A
    // first send's logs nothing and rests on the open batch; a resend's is
    // logged and raises the mark, so a late first copy is a repeat that
    // gets the kept refusal.
    let bytes = Value::Object(vec![(String::from("b"), Value::Bytes(vec![1, 2]))]);
    judge(b, &[set("q", &[], bytes, 15)]);
    want_judged(b, &[Verdict::Taken(v(15))], &[], "a row holding bytes")?;
    let below = set("q", &["b", "c"], Value::Int(1), 16);
    let held = records(b);
    judge(b, core::slice::from_ref(&below));
    want_judged(b, &[Verdict::Refused(BAD_SHAPE)], &[], "a field write below bytes, first sent")?;
    want(records(b) == held && end_mark(b) == Some(15), "a first send's bad-shape logs nothing")?;
    want_waiting(b, &[(16, 0, BAD_SHAPE, None, None, false)], "it rests on the open batch")?;
    judge(b, &[below.clone().copy(1)]);
    want_judged(b, &[Verdict::Refused(BAD_SHAPE)], &[], "the write below bytes resent")?;
    want(records(b) == held + 1 && end_mark(b) == Some(16), "a resend's bad-shape is logged")?;
    judge(b, &[below.copy(0)]);
    want_judged(b, &[Verdict::Repeat], &[], "the late first copy")?;
    want_waiting(b, &[(16, 0, BAD_SHAPE, None, None, false)], "it gets the kept refusal")?;
    shape_rows(b)
}

/// E4's rows of `shape-rule.2` (V5-59; the kernel's design 2.5 and 4.1):
/// on a row holding an array, a text and null, applied, a field write
/// below the text or null, or on the array by a name or an index past its
/// end, is refused `bad-shape`; a step `__proto__` `bad-key`; a remove of
/// the array's own item `sparse-hole`; an index inside the array and an
/// append at its length are taken. Then that append is sealed and
/// appended but not applied, and the judge reads it through the door: a
/// write at the index past the new end is refused, one at the new length
/// taken.
fn shape_rows(b: &mut Bench) -> Result<(), String> {
    let v = version;
    let refused = |b: &Bench, code: u8, what: &str| want(verdicts(b) == [Verdict::Refused(code)], what);
    let array = Value::Array(vec![Value::Int(1), Value::Int(2)]);
    let row = Value::Object(vec![
        (String::from("a"), array),
        (String::from("t"), Value::Text(String::from("ab"))),
        (String::from("n"), Value::Null),
    ]);
    judge(b, &[set("s", &[], row, 17)]);
    want_judged(b, &[Verdict::Taken(v(17))], &[], "a row holding an array, a text and null")?;
    seal_through(b, 4, 1, 7);
    let one = || Value::Int(1);
    // A first send's refusal leaves the mark where it was, so each is
    // numbered right after the last take.
    judge(b, &[set("s", &["t", "x"], one(), 18).before(17)]);
    refused(b, BAD_SHAPE, "a field write below a text")?;
    judge(b, &[set("s", &["n", "x"], one(), 19).before(17)]);
    refused(b, BAD_SHAPE, "a field write below null")?;
    judge(b, &[set("s", &["a", "x"], one(), 20).before(17)]);
    refused(b, BAD_SHAPE, "a field write on an array by a name")?;
    judge(b, &[set("s", &["a", "5"], one(), 21).before(17)]);
    refused(b, BAD_SHAPE, "a field write on an array past its end")?;
    judge(b, &[set("s", &["__proto__"], one(), 22).before(17)]);
    refused(b, BAD_KEY, "a step __proto__")?;
    judge(b, &[remove("s", &["a", "0"], 23).before(17)]);
    refused(b, SPARSE_HOLE, "a remove of an array's own item")?;
    want(records(b) == 0, "a first send's refusal logs nothing")?;
    judge(b, &[set("s", &["a", "0"], one(), 24).before(17)]);
    want_judged(b, &[Verdict::Taken(v(18))], &[], "an index inside the array")?;
    judge(b, &[set("s", &["a", "2"], one(), 25)]);
    want_judged(b, &[Verdict::Taken(v(19))], &[], "an append at the array's length")?;
    // Sealed and appended, not applied: the judge reads it through the
    // door, where the array is three items long.
    seal_open(b, 8);
    b.step(Input::Appended { index: 5, term: 1 });
    judge(b, &[set("s", &["a", "4"], one(), 26)]);
    refused(b, BAD_SHAPE, "past the end the held append left")?;
    judge(b, &[set("s", &["a", "3"], one(), 27).before(25)]);
    want_judged(b, &[Verdict::Taken(v(20))], &[], "an append at the length the held append left")
}

/// E5, the seal and the batch's place in the log. A seal of no record
/// gives no batch. A seal fills the head: the resource and group, the term
/// the copy leads in, the offset of its first record, the writer time,
/// never back (`writer-time.3`), and the count; then the checksum
/// (`batch-checksum.1`). The batch holds the judge's records as it wrote
/// them, each with its slot's sequence (`slot-sequence.1`) and its
/// writer's numbers (`stream-numbers.5`), and the next batch starts where
/// it ends. A kept answer names its batch until the batch has a place in
/// the log, then the entry's index (2.6 of the kernel's design).
fn seal_table(b: &mut Bench) -> Result<(), String> {
    b.step(Input::Seal { clock: 9 });
    want(b.fx.batch.is_empty(), "a seal of no record gives no batch")?;
    gain(b, 2);
    judge(b, &[set("x", &[], obj(&[]), 1), set("x", &["a"], Value::Int(1), 2).floor(1), remove("z", &[], 3)]);
    let written = b.g.open().0.to_vec();
    want(records(b) == 3, "the judge wrote three records")?;
    want(kept_index(b, 1) == Some(0), "a kept answer in the open batch names no index")?;
    let data = seal_open(b, 1_000);
    want(records(b) == 0, "the seal empties the open batch")?;
    let mut keys = Keys::new();
    let read = wire::batch::read(&data, &mut keys).map_err(|why| format!("the sealed batch does not read: {why:?}"))?;
    let h = read.head();
    let head = (h.resource, h.group, h.term, h.base, h.time, read.count());
    let what = format!("the head names the group, term 2, offset 1, the clock and three records: {head:?}");
    want(head == (RESOURCE, 0, 2, 1, 1_000, 3), &what)?;
    want(read.records_bytes() == written.as_slice(), "the batch holds the judge's records as it wrote them")?;
    let numbers: Vec<(u64, u64, u64)> = read
        .records()
        .map(|r| match r.body {
            Body::Change { numbers: n, .. } | Body::Outcome { numbers: n, .. } | Body::Mark { numbers: n, .. } => {
                (r.seq, n.number, n.floor)
            }
            Body::Skipped { .. } => (r.seq, 0, 0),
        })
        .collect();
    let what = format!("each record has its slot's sequence and its writer's numbers: {numbers:?}");
    want(numbers == [(1, 1, 0), (2, 2, 1), (3, 3, 0)], &what)?;
    want(kept_index(b, 1) == Some(0), "sealed, a kept answer names no index until its batch has a place")?;
    b.step(Input::Appended { index: 4, term: 2 });
    want(kept_index(b, 1) == Some(4), "appended, a kept answer names its entry's index")?;
    // The clock goes back; writer time does not.
    judge(b, &[set("y", &[], Value::Int(1), 4)]);
    let data = seal_open(b, 5);
    let read = wire::batch::read(&data, &mut keys).map_err(|why| format!("the next batch does not read: {why:?}"))?;
    let (base, time) = (read.head().base, read.head().time);
    let what = format!("the next batch starts at offset 4 and keeps writer time 1000: {base}, {time}");
    want((base, time) == (4, 1_000), &what)?;
    want(end_time(b) == Some(1_000), "writer time at the log end is the batch's")?;
    want(b.g.applied() == 0 && applied_mark(b).is_none(), "nothing is applied before a commit")
}

/// E5, a dropped proposal (`writer-judging.11`): Raft dropped the newest
/// batch sealed. Each answer resting on it or on the open batch goes now,
/// in the order judged: `moved` naming the transfer's target, or
/// `no-leader` naming none when there is none. The answers on an entry
/// already appended wait on. The log end is built again without the
/// batch dropped, as a gain with the same tail builds it, so the judge
/// takes the resent writes again and the next batch starts where the
/// dropped one did. The leader's own batches of its term still apply from
/// its tail rows.
fn drop_table(b: &mut Bench) -> Result<(), String> {
    let v = version;
    gain(b, 1);
    apply(b, 1, 1, &[]);
    judge(b, &[set("x", &[], obj(&[("a", 1)]), 1), set("y", &[], Value::Int(2), 2)]);
    let e2 = seal_open(b, 3);
    b.step(Input::Appended { index: 2, term: 1 });
    judge(
        b,
        &[set("x", &["a"], Value::Int(5), 3), set("w", &[], obj(&[]), 4), set("y", &[], Value::Int(3), 5).guard(9)],
    );
    let what = "two takes, then a first send's refusal resting on the open batch";
    want_judged(b, &[Verdict::Taken(v(3)), Verdict::Taken(v(4)), Verdict::Conflict(v(2))], &[], what)?;
    let _ = seal_open(b, 4);
    b.step(Input::Dropped { target: Some(2), tail: &[Entry { index: 2, term: 1, data: &e2 }] });
    let moved = |n| (n, 0, MOVED, None, None, false);
    let got = now(b);
    want(got == [moved(3), moved(4), moved(5)], &format!("the dropped batch's answers go `moved`: {got:?}"))?;
    want(b.fx.answers.iter().all(|a| a.server == Some(2)), "each `moved` names the transfer's target")?;
    want(waiting(b) == [done(1, 0, 1), done(2, 0, 2)], "the answers on entry 2 wait on")?;
    // A copy that gains with entry 2 in its tail builds the same log end.
    let mut g = Bench::new();
    apply(&mut g, 1, 1, &[]);
    gain_on(&mut g, 1, &[(2, 1, &e2)]);
    want(ends(b) == ends(&g), &format!("the log end built again: {:?}, a gain's {:?}", ends(b), ends(&g)))?;
    // The writer sends its writes again; they are taken again, at the same
    // versions, and the next batch starts where the dropped one did.
    let again = [set("x", &["a"], Value::Int(5), 3), set("w", &[], obj(&[]), 4)];
    judge(b, &again);
    judge(&mut g, &again);
    want_judged(b, &[Verdict::Taken(v(3)), Verdict::Taken(v(4))], &[], "the writes sent again")?;
    let e3 = seal_open(b, 5);
    let (mine, theirs) = (sealed_parts(&e3, "the next batch")?, sealed_parts(&seal_open(&mut g, 5), "a gain's batch")?);
    want(mine.0 == 3 && mine == theirs, &format!("the next batch starts at offset 3, as a gain's does: {mine:?}"))?;
    b.step(Input::Appended { index: 3, term: 1 });
    b.step(Input::Committed { index: 3 });
    let got = now(b);
    let all = [done(1, 0, 1), done(2, 0, 2), done(3, 0, 3), done(4, 0, 4)];
    want(got == all, &format!("the commit sends them: {got:?}"))?;
    apply(b, 2, 1, &e2);
    apply(b, 3, 1, &e3);
    want_rows(b, &[("x", 3, obj(&[("a", 5)])), ("y", 2, Value::Int(2)), ("w", 4, obj(&[]))], "applied")?;
    let parts = b.g.tally().from_parts;
    want(parts == 2, &format!("entries 2 and 3 are the leader's own, applied from tail rows: {parts}"))?;
    // With no leader known, a dropped batch's answers go `no-leader`.
    judge(b, &[set("q", &[], Value::Int(1), 5)]);
    let _ = seal_open(b, 6);
    b.step(Input::Dropped { target: None, tail: &[] });
    let got = now(b);
    want(got == [(5, 0, NO_LEADER, None, None, false)], &format!("with no target, `no-leader`: {got:?}"))?;
    want(b.fx.answers.iter().all(|a| a.server.is_none()), "`no-leader` names no server")
}

/// E6, the commit: an answer waits until the entry that holds its record
/// commits, then goes, in the order judged: a take's and a remove of
/// nothing's (`writer-judging.10`), a resend's logged refusal's
/// (`writer-judging.2`), and each answer that rests on the batch with no
/// record of its own. A commit below the entry sends nothing. A first
/// send's refusal rests on the open batch if it holds records, else on the
/// newest batch not yet committed, else it goes at once (2.5 of the
/// kernel's design). A repeat waits for the commit of the answer it was
/// kept for, and once that has committed goes at once
/// (`stream-numbers.8`).
fn commit_table(b: &mut Bench) -> Result<(), String> {
    let v = version;
    gain(b, 1);
    judge(b, &[set("x", &[], obj(&[]), 1)]);
    want_judged(b, &[Verdict::Taken(v(1))], &[], "a take waits for its commit")?;
    judge(b, &[set("x", &[], obj(&[]), 1).copy(2)]);
    want_judged(b, &[Verdict::Repeat], &[], "a repeat waits for the commit of its kept answer")?;
    judge(b, &[set("x", &[], obj(&[]), 2).guard(5).copy(1)]);
    want_judged(b, &[Verdict::Conflict(v(1))], &[], "a resend's logged refusal waits for its commit")?;
    judge(b, &[remove("z", &[], 3)]);
    want_judged(b, &[Verdict::Nothing(Version::ZERO)], &[], "a remove of nothing waits for its commit")?;
    let _ = seal_open(b, 1);
    b.step(Input::Appended { index: 2, term: 1 });
    // The open batch is empty, and batch 0 has not committed: a first
    // send's refusal rests on batch 0.
    judge(b, &[set("x", &[], obj(&[]), 4).guard(9)]);
    want_judged(b, &[Verdict::Conflict(v(1))], &[], "a first send's refusal rests on the newest batch")?;
    // Batch 1: a take, and a first send's refusal resting on it while open.
    // A first send's refusal leaves the mark where it was, so the number
    // after it comes right after the mark.
    judge(b, &[set("y", &[], Value::Int(1), 5).before(3), set("y", &[], Value::Int(2), 6).guard(9)]);
    want_judged(b, &[Verdict::Taken(v(4)), Verdict::Conflict(v(4))], &[], "a take, then a refusal on the open batch")?;
    let _ = seal_open(b, 2);
    b.step(Input::Appended { index: 3, term: 1 });
    b.step(Input::Committed { index: 1 });
    want(now(b).is_empty(), "a commit below the batch's entry sends nothing")?;
    b.step(Input::Committed { index: 2 });
    let refused = |n, copy, at| (n, copy, CONFLICT, None, Some(at), false);
    let first = [done(1, 0, 1), done(1, 2, 1), refused(2, 1, 1), done(3, 0, 0), refused(4, 0, 1)];
    let got = now(b);
    want(got == first, &format!("entry 2's commit sends batch 0's answers in the order judged: {got:?}"))?;
    want(waiting(b) == [done(5, 0, 4), refused(6, 0, 4)], "batch 1's answers wait")?;
    want(kept_index(b, 1) == Some(2) && kept_index(b, 5) == Some(3), "each kept answer names its entry")?;
    b.step(Input::Committed { index: 3 });
    let got = now(b);
    want(got == [done(5, 0, 4), refused(6, 0, 4)], &format!("entry 3's commit sends batch 1's: {got:?}"))?;
    want(waiting(b).is_empty(), "nothing waits once every batch has committed")?;
    judge(b, &[set("y", &[], Value::Int(3), 7).before(5).guard(9)]);
    let what = "every batch committed and the open batch empty, a first send's refusal goes at once";
    want_judged(b, &[Verdict::Conflict(v(4))], &[refused(7, 0, 4)], what)?;
    judge(b, &[set("x", &[], obj(&[]), 1).copy(3)]);
    want_judged(b, &[Verdict::Repeat], &[done(1, 3, 1)], "a repeat of an answer kept on a committed entry goes at once")
}

/// E7 from the log's bytes: a new key takes a place at its first
/// whole-row set, and a later whole-row set finds that place through the
/// key index (`row-store.1`); a field write and a field remove apply to
/// the row's bytes (`fold-all.1`); the version moves even when the value
/// does not (`row-version.1`); and each record that moved a version makes
/// a notice. A record on a row that is not there changes nothing, and nor
/// does a refused edit; a removed row's place keeps its remove's version.
/// A long row takes a write in place and one of another length. As a
/// follower, each place's log end stays its applied state.
fn apply_bytes(b: &mut Bench) -> Result<(), String> {
    let one = obj(&[("a", 1)]);
    let recs = [Rec::Set("x", &[], one), Rec::Set("x", &["a"], Value::Int(2)), Rec::Set("x", &["a"], Value::Int(2))];
    apply(b, 1, 1, &batch(1, 1, &recs));
    want(b.g.applied() == 1, "entry 1 is applied")?;
    want(b.fx.made == 3, &format!("each of entry 1's three records made a notice, not {}", b.fx.made))?;
    let what = "after entry 1, the field write is in the row, and its version moved at the write of the same value";
    want_rows(b, &[("x", 3, obj(&[("a", 2)]))], what)?;
    want_end_applied(b, "after entry 1")?;
    let recs = [Rec::Set("x", &[], obj(&[("a", 3), ("b", 4)])), Rec::Remove("x", &["b"]), Rec::Remove("y", &[])];
    apply(b, 2, 1, &batch(1, 4, &recs));
    want(b.fx.made == 2, &format!("entry 2's set and field remove made a notice each, not {}", b.fx.made))?;
    let what = "after entry 2, the second set found the row's place, the field remove applied, and the remove of a row not there changed nothing";
    want_rows(b, &[("x", 5, obj(&[("a", 3)]))], what)?;
    want_end_applied(b, "after entry 2")?;
    // A long row: a leaf written in place, one of another length, and a
    // refused edit, which makes no notice and keeps the version.
    let recs = [
        Rec::Set("x", &[], wide(Value::Int(1), Value::Int(2))),
        Rec::Set("x", &["a"], Value::Int(9)),
        Rec::Set("x", &["b"], Value::Text(String::from("longer"))),
        Rec::Set("x", &["toString"], Value::Int(1)),
    ];
    apply(b, 3, 1, &batch(1, 7, &recs));
    want(
        b.fx.made == 3,
        &format!("entry 3's two writes and set made a notice each, the refused edit none, not {}", b.fx.made),
    )?;
    let after = wide(Value::Int(9), Value::Text(String::from("longer")));
    want_rows(
        b,
        &[("x", 9, after)],
        "after entry 3, the long row took both writes and kept its version at the refused edit",
    )?;
    let p = b.chunks.place(0);
    want(!p.is_inline() && p.value_len() > 88, "the long row's value is held past its place")?;
    want_end_applied(b, "after entry 3")?;
    // A whole remove, then records on the row not there.
    let recs = [Rec::Remove("x", &[]), Rec::Remove("x", &[]), Rec::Set("x", &["a"], Value::Int(1))];
    apply(b, 4, 1, &batch(1, 11, &recs));
    want(b.fx.made == 1, &format!("entry 4's first remove made a notice, the rest none, not {}", b.fx.made))?;
    want_rows(b, &[], "after entry 4, the row is gone")?;
    let p = b.chunks.place(0);
    let kept = (p.applied().seq(), p.here_applied());
    want(kept == (11, false), &format!("the removed row's place keeps the version of its remove, not {kept:?}"))?;
    want_end_applied(b, "after entry 4")
}

/// A row past a place's 88 bytes: `a` and `b`, then 24 int fields more.
fn wide(a: Value, b: Value) -> Value {
    let mut fields = vec![(String::from("a"), a), (String::from("b"), b)];
    fields.extend((0..24).map(|k| (format!("f{k}"), Value::Int(k))));
    Value::Object(fields)
}

/// E7 from the judge's tail rows: the leader applies its own entry from
/// what its judge kept, with no hash and no parse (`row-store.2`), only
/// when the entry is the one it appended in the term it leads in
/// (`row-store.9`), and makes the rows, versions, notices and tables a
/// follower makes from the entry's bytes. Each record's number is noted in
/// the applied table (`stream-numbers.5`). A key judged with no place
/// leaves the overlay for one at its first whole-row set applied, taking
/// the overlay's log-end facts, even when the judge took a later field
/// write of it. An entry of another term at the index the leader appended
/// applies from its own bytes.
fn apply_rows(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    judge(
        b,
        &[
            set("x", &[], obj(&[("a", 1)]), 1),
            set("x", &["a"], Value::Int(2), 2),
            set("y", &[], Value::Int(1), 3),
            remove("y", &[], 4),
            set("x", &["b"], Value::Int(3), 5),
            remove("z", &[], 6),
        ],
    );
    let (_, data) = seal_through(b, 2, 1, 7);
    apply(&mut f, 2, 1, &data);
    let (mine, theirs) = (b.g.tally().from_parts, f.g.tally().from_parts);
    want(
        (mine, theirs) == (1, 0),
        &format!("the leader applied from its tail rows, the follower from bytes: {mine}, {theirs}"),
    )?;
    want(b.fx.made == 5 && f.fx.made == 5, "each record that moved a version made a notice, on both")?;
    want(rows_of(b) == rows_of(&f), "the leader's rows are the follower's")?;
    want(table_of(b) == table_of(&f), "the leader's applied tables are the follower's")?;
    want(b.g.window() == f.g.window(), "the leader's notices are the follower's")?;
    want(applied_mark(b) == Some(6), "the applied mark is the last number")?;
    want_rows(b, &[("x", 5, obj(&[("a", 2), ("b", 3)]))], "x took its field writes; y was set and removed")?;
    // A key's first whole set applied while the judge has taken a later
    // field write of it.
    judge(b, &[set("k", &[], obj(&[]), 7)]);
    let entry3 = seal_open(b, 8);
    b.step(Input::Appended { index: 3, term: 1 });
    judge(b, &[set("k", &["a"], Value::Int(1), 8)]);
    b.step(Input::Committed { index: 3 });
    apply(b, 3, 1, &entry3);
    apply(&mut f, 3, 1, &entry3);
    want(end_row(b, "k") == Some((8, true, false)), "k has a place, which holds its field write's log-end facts")?;
    want(rows_of(b) == rows_of(&f) && b.g.window() == f.g.window(), "entry 3 made the follower's rows and notices")?;
    // Entry 4 is another term's at the index the leader appended its batch
    // at: in a world the loss comes first (E9's table), here the door is
    // given it alone. The entry applies from its own bytes, not the tail rows.
    let _ = seal_open(b, 9);
    b.step(Input::Appended { index: 4, term: 1 });
    b.step(Input::Committed { index: 4 });
    let theirs = batch(2, 8, &[Rec::Set("q", &[], Value::Int(5))]);
    apply(b, 4, 2, &theirs);
    let what = "entry 4, of term 2, applied from its bytes: q is there, and k's field write is not";
    want_rows(b, &[("x", 5, obj(&[("a", 2), ("b", 3)])), ("k", 7, obj(&[])), ("q", 8, Value::Int(5))], what)
}

/// E8, a gain: before any judgement the log end is built again from the
/// applied state and the log's tail (`writer-judging.5`). A follower that
/// gains with the old leader's last batch in its tail, and a new leader's
/// empty entry after it, holds the old leader's log end, judges the next
/// asks as the old leader does, and seals its first batch where the old
/// leader's next would start, with the same records. The folded entry
/// applies from its bytes, and the log end the new leader judged past it
/// holds through that apply: on a key with a place whose log end is its
/// record there, on one with a place written past its record, and on one
/// that moves from the overlay to its place; its own batch applies from
/// its tail rows.
fn gain_table(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    judge(b, &[set("x", &[], obj(&[("a", 1)]), 1), set("y", &[], Value::Int(2), 2), remove("z", &[], 3)]);
    let (_, e2) = seal_through(b, 2, 1, 4);
    apply(&mut f, 2, 1, &e2);
    let stale = set("y", &[], Value::Int(3), 7).guard(1);
    judge(
        b,
        &[
            set("x", &["a"], Value::Int(5), 4),
            set("w", &[], obj(&[]), 5),
            remove("y", &[], 6),
            stale.clone().copy(1),
            set("w", &["b"], Value::Int(1), 8).guard(9),
        ],
    );
    let e3 = seal_open(b, 6);
    b.step(Input::Appended { index: 3, term: 1 });
    gain_on(&mut f, 3, &[(3, 1, &e3), (4, 2, &[])]);
    want(ends(&f) == ends(b), &format!("the gain built the old leader's log end: {:?}, {:?}", ends(&f), ends(b)))?;
    want(f.g.applied() == 2 && rows_of(&f) == rows_of(b), "the gain applied nothing")?;
    // The same asks on both: a field write guarded by w's version at the
    // log end, a repeat of a number in entry 3, a gap, the stale write
    // sent once more, and a set of y, which has a place, past its remove
    // in entry 3. x's log end stays at its record there.
    let next = [
        set("w", &["b"], Value::Int(1), 8).guard(5),
        set("x", &["a"], Value::Int(5), 4).copy(2),
        set("q", &[], Value::Int(1), 11).before(10),
        stale.copy(2),
        set("y", &[], Value::Int(4), 9),
    ];
    judge(b, &next);
    let (vb, nb, wb) = (verdicts(b), now(b), waiting(b));
    judge(&mut f, &next);
    let what = format!("the new leader judges as the old one: {:?} {:?}, {vb:?} {nb:?}", verdicts(&f), now(&f));
    want(verdicts(&f) == vb && now(&f) == nb, &what)?;
    want(wb.ends_with(&waiting(&f)), &format!("the same answers wait: {:?}", waiting(&f)))?;
    want(vb.first() == Some(&Verdict::Taken(version(8))), "the guard read w's version at the log end")?;
    let old = sealed_parts(&seal_open(b, 7), "the old leader's batch")?;
    let fdata = seal_open(&mut f, 7);
    let new = sealed_parts(&fdata, "the new leader's batch")?;
    let what = format!("the first batch starts at offset 8, of term 3, with the same records: {new:?}, {old:?}");
    want(old.0 == 8 && (new.0, new.1, &new.2) == (old.0, 3, &old.2), &what)?;
    // The new leader appends its batch after its own empty entry; then the
    // old leader's entry commits and applies from its bytes, and the log
    // end holds: x's place keeps its record's facts, y's the set past
    // entry 3 gave, and w's new place the overlay's.
    f.step(Input::Appended { index: 5, term: 3 });
    let before = facts(&f);
    f.step(Input::Committed { index: 3 });
    let sent = now(&f);
    let repeats = [done(4, 2, 4), (7, 2, CONFLICT, None, Some(6), false)];
    want(sent == repeats, &format!("entry 3's commit sends the repeats of its records' answers: {sent:?}"))?;
    apply(&mut f, 3, 1, &e3);
    want(f.g.tally().from_parts == 0, "the old leader's entry applies from its bytes")?;
    want(facts(&f) == before, &format!("the log end holds through the apply: {:?}, {before:?}", facts(&f)))?;
    let mut y = Vec::new();
    f.g.log_end(&f.chunks, &mut |e| {
        if let EndItem::Row { key: k, version: v, here, overlay } = e {
            if k == key("y").as_slice() {
                y.push((v, here, overlay));
            }
        }
    });
    want(y == [(version(9), true, false)], &format!("y's place keeps its log end past entry 3's record: {y:?}"))?;
    let mut g = Bench::new();
    for (i, t, d) in [(1, 1, &[][..]), (2, 1, &e2), (3, 1, &e3)] {
        apply(&mut g, i, t, d);
    }
    want(rows_of(&f) == rows_of(&g) && table_of(&f) == table_of(&g), "the apply made a follower's rows and tables")?;
    apply(&mut f, 4, 2, &[]);
    f.step(Input::Committed { index: 5 });
    let sent = now(&f);
    let what = format!("entry 5's commit sends its two takes' answers: {sent:?}");
    want(sent == [done(8, 0, 8), done(9, 0, 9)] && waiting(&f).is_empty(), &what)?;
    apply(&mut f, 5, 3, &fdata);
    want(f.g.tally().from_parts == 1, "the new leader's own batch applies from its tail rows")
}

/// E9, a loss: every answer waiting goes now, `unknown`, in the order
/// judged (`writer-judging.3`); the log end goes back to the applied state
/// (`writer-judging.5`), at a cost of at most one place, one stream and
/// one slot a tail row, counted wherever each is read or written (PK7);
/// nothing waits and the open batch is empty. Rows judged in the term
/// lost never apply in another (`row-store.9`): another leader's entry at
/// the index the copy appended applies from its own bytes, as on a
/// follower. The copy then gains again as a follower does.
fn loss_table(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    judge(b, &[set("x", &[], obj(&[("a", 1)]), 1), set("y", &[], Value::Int(2), 2)]);
    let (_, e2) = seal_through(b, 2, 1, 3);
    apply(&mut f, 2, 1, &e2);
    // Entry 3 holds a field write and a resend's logged refusal, and a
    // first send's refusal rests on it; the open batch holds a take and a
    // remove of nothing.
    let stale = set("y", &[], Value::Int(3), 4).guard(1);
    judge(b, &[set("x", &["a"], Value::Int(5), 3), stale.copy(1), set("y", &[], Value::Int(3), 5).guard(1)]);
    let _ = seal_open(b, 4);
    b.step(Input::Appended { index: 3, term: 1 });
    judge(b, &[set("w", &[], obj(&[]), 6).before(4), remove("z", &[], 7)]);
    let before = waiting(b);
    want(before.len() == 5 && records(b) == 2, &format!("five answers wait: {before:?}"))?;
    let was = reached(b);
    b.step(Input::Lost);
    let now_reached = reached(b);
    let unknown: Vec<Said> = before.iter().map(|w| (w.0, w.1, UNKNOWN, None, None, false)).collect();
    let got = now(b);
    want(got == unknown, &format!("each answer waiting goes `unknown`, in the order judged: {got:?}"))?;
    want(waiting(b).is_empty() && records(b) == 0, "nothing waits, and the open batch is empty")?;
    want_end_is_applied(b, "after the loss")?;
    // The places are counted inside the only two ways to a place, to read
    // it and to write it, and the streams and slots inside their tables,
    // so a walk of every place, stream or slot made beside the reset
    // shows, wherever it is made, whether it reads each one or writes it:
    // of the four tail rows, the field write's is on x's place and the
    // resend's logged refusal's on y's; w's is in the overlay, and the
    // remove of nothing names none; each row puts back its stream and its
    // slot. The views read above read every place, so the counts are taken
    // right after the loss.
    let reset: Vec<u64> = (0..5).map(|i| now_reached[i] - was[i]).collect();
    let what = format!(
        "the reset walked the four tail rows, read no place, wrote x's and y's, and put back the stream and the \
         slot of each row: {reset:?}"
    );
    want(reset == [4, 0, 2, 4, 4], &what)?;
    // Another leader, of term 2, wrote entry 3: it applies from its bytes.
    let theirs = batch(2, 3, &[Rec::Set("q", &[], Value::Int(5))]);
    b.step(Input::Cut { from: 3 });
    for g in [&mut *b, &mut f] {
        g.step(Input::Committed { index: 3 });
        apply(g, 3, 2, &theirs);
    }
    let what = "entry 3 of term 2 applied from its bytes: q is there, and x's field write is not";
    want_rows(b, &[("x", 1, obj(&[("a", 1)])), ("y", 2, Value::Int(2)), ("q", 3, Value::Int(5))], what)?;
    want(rows_of(b) == rows_of(&f) && table_of(b) == table_of(&f), "the rows and tables are a follower's")?;
    // It gains again, as the follower does.
    gain(b, 3);
    gain(&mut f, 3);
    want(ends(b) == ends(&f), &format!("the gain again: {:?}, a follower's {:?}", ends(b), ends(&f)))?;
    let next = [set("q", &[], Value::Int(6), 4).guard(3), set("w", &["a"], Value::Int(1), 5)];
    judge(b, &next);
    let vb = verdicts(b);
    judge(&mut f, &next);
    want(vb == verdicts(&f) && b.g.open() == f.g.open(), "it judges as the follower does")?;
    want(
        vb == [Verdict::Taken(version(4)), Verdict::Refused(ABSENT_ROW)],
        &format!("q's guard holds; w is not there: {vb:?}"),
    )
}

/// E10, a cut: the log is cut from an index. No row, table or log-end
/// fact changes, on a follower or on a copy whose own entry was cut after
/// its loss, and the entry written at that index next applies from its
/// bytes.
fn cut_table(b: &mut Bench) -> Result<(), String> {
    apply(b, 1, 1, &[]);
    apply(b, 2, 1, &batch(1, 1, &[Rec::Set("x", &[], obj(&[]))]));
    let seen = (rows_of(b), table_of(b), ends(b), b.g.applied());
    b.step(Input::Cut { from: 3 });
    want((rows_of(b), table_of(b), ends(b), b.g.applied()) == seen, "a follower's cut changes nothing")?;
    apply(b, 3, 2, &batch(2, 2, &[Rec::Set("y", &[], Value::Int(1))]));
    want_rows(b, &[("x", 1, obj(&[])), ("y", 2, Value::Int(1))], "the entry at the cut index applied")?;
    // A copy that led, appended entry 2 and lost: its entry is cut, and the
    // new leader's entry 2 applies from its bytes.
    let mut l = Bench::new();
    gain(&mut l, 1);
    apply(&mut l, 1, 1, &[]);
    judge(&mut l, &[set("x", &[], Value::Int(1), 1)]);
    let _ = seal_open(&mut l, 1);
    l.step(Input::Appended { index: 2, term: 1 });
    l.step(Input::Lost);
    let seen = (rows_of(&l), table_of(&l), ends(&l), l.g.applied());
    l.step(Input::Cut { from: 2 });
    want((rows_of(&l), table_of(&l), ends(&l), l.g.applied()) == seen, "the cut of its own entry changes nothing")?;
    l.step(Input::Committed { index: 2 });
    apply(&mut l, 2, 2, &batch(2, 1, &[Rec::Set("y", &[], Value::Int(1))]));
    want_rows(&l, &[("y", 1, Value::Int(1))], "the new leader's entry 2 applied from its bytes")?;
    want(l.g.tally().from_parts == 0, "nothing applied from tail rows")
}

/// E11, a follower applies: E7 from the log's bytes, each entry once and
/// in order, across a new leader's own empty entry and a new term. An
/// outcome record takes an offset and changes no row, and so do a refused
/// edit and records on a removed row. Each place's log end stays its
/// applied state, the removed row's too.
fn follower(b: &mut Bench) -> Result<(), String> {
    apply(b, 1, 1, &[]);
    want(b.g.applied() == 1 && b.fx.made == 0, "a new leader's empty entry is applied and makes no notice")?;
    let recs = [Rec::Set("x", &[], obj(&[])), Rec::Nothing("z"), Rec::Set("y", &[], Value::Int(7))];
    apply(b, 2, 1, &batch(1, 1, &recs));
    want(b.fx.made == 2, &format!("entry 2's two sets made a notice each, not {}", b.fx.made))?;
    want_rows(b, &[("x", 1, obj(&[])), ("y", 3, Value::Int(7))], "after entry 2")?;
    want_end_applied(b, "after entry 2")?;
    let recs = [Rec::Set("x", &["k"], Value::Int(1)), Rec::Remove("y", &[])];
    apply(b, 3, 2, &batch(2, 4, &recs));
    want(b.g.applied() == 3, "entry 3 is applied")?;
    want(b.fx.made == 2, &format!("entry 3's field write and remove made a notice each, not {}", b.fx.made))?;
    let what = "after entry 3, of term 2, the field write is in the row and the removed row is gone";
    want_rows(b, &[("x", 4, obj(&[("k", 1)]))], what)?;
    want_end_applied(b, "after entry 3")?;
    // A refused edit, and records on the removed row: no notice, and each
    // row keeps its version.
    let recs = [Rec::Remove("x", &["toString"]), Rec::Set("y", &["k"], Value::Int(1)), Rec::Remove("y", &[])];
    apply(b, 4, 2, &batch(2, 6, &recs));
    want(b.fx.made == 0, &format!("entry 4 made no notice, not {}", b.fx.made))?;
    want_rows(b, &[("x", 4, obj(&[("k", 1)]))], "after entry 4, the refused edit kept the row and its version")?;
    let p = b.chunks.place(1);
    let kept = (p.applied().seq(), p.here_applied());
    want(kept == (5, false), &format!("the removed row's place keeps the version of its remove, not {kept:?}"))?;
    want_end_applied(b, "after entry 4")
}

/// E12, a restart: memory goes. A new copy has counted nothing, applied
/// nothing and taken nothing; it has no row, applied or at the log end; its
/// slot sequences, stream table and writer time hold only zeros; and a read
/// finds nothing. The counts are read first, since the reads after them
/// reach every slot and are counted (PK7).
fn new_copy(b: &mut Bench) -> Result<(), String> {
    want(b.g.tally() == kernel::Tally::default(), "a new copy has counted nothing")?;
    want(b.g.applied() == 0, "a new copy has applied nothing")?;
    want(b.g.taken() == 0, "a new copy has taken nothing")?;
    let mut rows = 0u32;
    b.g.rows(&b.chunks, &mut |_, _, _| rows += 1);
    b.g.read_pass(&b.chunks, &mut |_, _, _, _| rows += 1);
    want(rows == 0, "a new copy has no row")?;
    let mut table = Vec::new();
    b.g.table(&mut |t| table.push(t));
    let zero = |t: &TableItem| matches!(t, TableItem::Seq { seq: 0, .. } | TableItem::Time(0));
    want(table.iter().all(zero), &format!("a new copy's applied tables hold only zeros: {table:?}"))?;
    let mut end = Vec::new();
    b.g.log_end(&b.chunks, &mut |e| {
        if !matches!(e, EndItem::Seq { seq: 0, .. } | EndItem::Time(0)) {
            end.push(format!("{e:?}"));
        }
    });
    want(end.is_empty(), &format!("a new copy's log end holds only zeros: {end:?}"))?;
    let mut out = Vec::new();
    want(b.g.read(&b.chunks, &[1, 1, 1, b'p'], &mut out).is_none(), "a new copy's read finds nothing")?;
    want(b.g.key_at(&b.chunks, 0, &mut out).is_none(), "a new copy has no row number 0")
}

/// A notice as a table reads it after a take: its flags, its row number,
/// the sequence of its version, and its bytes copied out of the arena.
type Noted = (u8, u32, u64, Option<Vec<u8>>);

/// What the last take handed on, in the order made.
fn noted(b: &Bench) -> Vec<Noted> {
    let bytes = |s: kernel::Span| b.fx.arena[ix(s.at)..ix(s.at) + ix(s.len)].to_vec();
    b.fx.notices.iter().map(|n| (n.flags, n.row, n.version.seq(), n.bytes.map(bytes))).collect()
}

/// `Ok` when the last take handed on exactly `wanted`, whether something
/// listened is `listened`, each notice with bit 2 has its bytes before,
/// and the arena holds exactly the bytes of the notices, of their bytes
/// before and of the rows to read again.
fn want_taken(b: &Bench, wanted: &[Noted], listened: bool, what: &str) -> Result<(), String> {
    let got = noted(b);
    want(got == wanted, &format!("{what}: the take handed on {got:?}"))?;
    let listener = b.fx.listened;
    want(listener == listened, &format!("{what}: the take says something listened: {listener}"))?;
    let firsts = b.fx.notices.iter().filter(|n| n.before()).count();
    let befores = b.fx.before.len();
    want(firsts == befores, &format!("{what}: {firsts} notices with bit 2, {befores} bytes before"))?;
    let carried: u32 = b.fx.notices.iter().filter_map(|n| n.bytes.map(|s| s.len)).sum::<u32>()
        + b.fx.before.iter().map(|s| s.len).sum::<u32>()
        + b.fx.again.iter().filter_map(|a| a.before.map(|(_, s)| s.len)).sum::<u32>();
    let arena = b.fx.arena.len();
    want(ix(carried) == arena, &format!("{what}: the arena holds {arena} bytes, the take's spans {carried}"))
}

/// E13, the take with nothing listening (CP5). The take hands on one
/// notice for each row the window's records reached, in the order of each
/// row's first record (spec/SURFACE.md 5.15): its last record's change type
/// and version, bit 3 only if every record left the row as it was, bit 5
/// for a row there as the last take left it and not now, its row number,
/// and no bytes, with the arena empty. A row made and taken out in the
/// window gets none. It sets the taken index to the applied one. A record
/// that moved no version is no record of the row's, and a take of an empty
/// window hands on nothing.
fn take_table(b: &mut Bench) -> Result<(), String> {
    b.step(Input::Take);
    want_taken(b, &[], false, "a new copy's first take")?;
    want(b.g.taken() == 0, "a new copy's first take has taken nothing")?;
    apply(b, 1, 1, &[]);
    let recs = [
        Rec::Set("x", &[], obj(&[("a", 1)])),
        Rec::Set("y", &[], Value::Int(7)),
        Rec::Set("x", &["a"], Value::Int(1)),
        Rec::Nothing("z"),
        Rec::Remove("x", &["b"]),
        Rec::Remove("y", &[]),
        Rec::Remove("y", &[]),
    ];
    apply(b, 2, 1, &batch(1, 1, &recs));
    want(b.g.taken() == 0, "an apply leaves the taken index")?;
    b.step(Input::Take);
    let (set, cut) = (Type::Update.code(), Type::Remove.code());
    let (same, gone) = (kernel::Notice::SAME, kernel::Notice::GONE);
    // x made, left as it was, then a field it lacks removed: one notice,
    // the last record's; y made and taken out: none.
    want_taken(b, &[(cut, 0, 5, None)], false, "the take after entry 2")?;
    want(b.g.taken() == 2, "the take sets the taken index to the applied one")?;
    b.step(Input::Take);
    want_taken(b, &[], false, "a take of an empty window")?;
    want(b.g.taken() == 2, "a take of an empty window keeps the taken index")?;
    // Every record of x leaves it as it was: bit 3; y made again.
    let recs = [Rec::Set("x", &["a"], Value::Int(1)), Rec::Remove("x", &["b"]), Rec::Set("y", &[], Value::Int(4))];
    apply(b, 3, 1, &batch(1, 8, &recs));
    b.step(Input::Take);
    want_taken(b, &[(cut | same, 0, 9, None), (set, 1, 10, None)], false, "the take after entry 3")?;
    // y there as the last take left it, written, then taken out: bit 5.
    apply(b, 4, 1, &batch(1, 11, &[Rec::Set("y", &[], Value::Int(5)), Rec::Remove("y", &[])]));
    b.step(Input::Take);
    want_taken(b, &[(cut | gone, 1, 12, None)], false, "the take after entry 4")
}

/// E13 with a listener (`row-store.4`). `Listen` switches the listener at
/// the next take, so the window open when it was asked runs as it was.
/// While something listens, a row's one notice carries its bytes as the
/// take leaves it, a long row's among them, unless its records left it as
/// it was or took it out; and the take says whether something listened in
/// the window it closed. Every notice, while something listens, has bit 2
/// and the row as the last take left it, or no row (SHAPES 10.6 field 5;
/// spec/SURFACE.md 5.15). At a take something listens to whose window had
/// nothing listening at some moment since the take before, the take gives
/// each row the window's notices named, once, in row number order, as the
/// last take left it, in place of the notices (SHAPES 10.3 kind 8): the
/// take that turns listening on, and one after listening went off and came
/// back. The take that turns it off gives notices, and a key removed and
/// set again keeps its row number.
fn listen_table(b: &mut Bench) -> Result<(), String> {
    let (set, cut) = (Type::Update.code(), Type::Remove.code());
    let (first, gone) = (kernel::Notice::BEFORE, kernel::Notice::GONE);
    b.step(Input::Listen(true));
    apply(b, 1, 1, &[]);
    apply(b, 2, 1, &batch(1, 1, &[Rec::Set("x", &[], obj(&[("a", 1)]))]));
    b.step(Input::Take);
    want_taken(b, &[], false, "the window open at the listen")?;
    want_reread(b, &[], &[(0, None)], "the window open at the listen")?;
    let recs = [
        Rec::Set("x", &["a"], Value::Int(2)),
        Rec::Set("x", &["a"], Value::Int(2)),
        Rec::Set("y", &[], wide(Value::Int(1), Value::Int(2))),
        Rec::Remove("x", &[]),
        Rec::Set("y", &["a"], Value::Int(3)),
    ];
    apply(b, 3, 1, &batch(1, 2, &recs));
    b.step(Input::Take);
    // x written, then taken out: bit 5, no bytes; y made long, then written.
    let wanted =
        [(cut | gone | first, 0, 5, None), (set | first, 1, 6, Some(bytes(&wide(Value::Int(3), Value::Int(2)))))];
    want_taken(b, &wanted, true, "the first window with a listener")?;
    want_reread(b, &[Some(bytes(&obj(&[("a", 1)]))), None], &[], "the first window with a listener")?;
    // Off and on again between two takes: some of the window's records
    // could have been applied while nothing listened.
    b.step(Input::Listen(false));
    apply(b, 4, 1, &batch(1, 7, &[Rec::Set("y", &[], Value::Int(8)), Rec::Set("z", &[], Value::Int(1))]));
    b.step(Input::Listen(true));
    apply(b, 5, 1, &batch(1, 9, &[Rec::Set("x", &[], Value::Int(4)), Rec::Remove("x", &[])]));
    b.step(Input::Take);
    want_taken(b, &[], true, "the window listening went off and came back in")?;
    let y = bytes(&wide(Value::Int(3), Value::Int(2)));
    want_reread(b, &[], &[(0, None), (1, Some((6, y))), (2, None)], "the window listening went off and came back in")?;
    b.step(Input::Listen(false));
    apply(b, 6, 1, &batch(1, 11, &[Rec::Set("x", &[], Value::Int(1))]));
    b.step(Input::Take);
    let wanted = [(set | first, 0, 11, Some(bytes(&Value::Int(1))))];
    want_taken(b, &wanted, true, "the window open when the listener left")?;
    want_reread(b, &[None], &[], "the window open when the listener left")?;
    apply(b, 7, 1, &batch(1, 12, &[Rec::Set("x", &[], Value::Int(2))]));
    b.step(Input::Take);
    want_taken(b, &[(set, 0, 12, None)], false, "the window after the listener left")?;
    want_reread(b, &[], &[], "the window after the listener left")?;
    b.step(Input::Listen(true));
    b.step(Input::Take);
    want_taken(b, &[], false, "an empty window that turns listening on")?;
    want_reread(b, &[], &[], "an empty window that turns listening on")
}

/// A row a take gave to read again: its row number, and the sequence of
/// its version and its bytes as the take before left it, or none when it
/// was not there.
type Reread = (u32, Option<(u64, Vec<u8>)>);

/// `Ok` when the last take gave exactly `before` as the bytes before of
/// its notices with bit 2, in order, none for no row, and `again` as its
/// rows to read again.
fn want_reread(b: &Bench, before: &[Option<Vec<u8>>], again: &[Reread], what: &str) -> Result<(), String> {
    let bytes = |s: kernel::Span| b.fx.arena[ix(s.at)..ix(s.at) + ix(s.len)].to_vec();
    let got: Vec<_> = b.fx.before.iter().map(|s| (s.len > 0).then(|| bytes(*s))).collect();
    want(got == before, &format!("{what}: the bytes before are {got:?}"))?;
    let got: Vec<Reread> = b.fx.again.iter().map(|a| (a.row, a.before.map(|(v, s)| (v.seq(), bytes(s))))).collect();
    want(got == again, &format!("{what}: the rows to read again are {got:?}"))
}

/// A row as a read shows it: its name, its row number, the sequence of
/// its version and its value.
type Shown<'a> = (&'a str, u32, u64, Value);

/// `Ok` when the reads show exactly `rows` as of the last take: each by
/// its key and by its number, and all of them, no other, in a pass.
fn want_reads(b: &Bench, rows: &[Shown<'_>], what: &str) -> Result<(), String> {
    let mut out = Vec::new();
    for (name, row, seq, value) in rows {
        let got = b.g.read(&b.chunks, &key(name), &mut out).map(|(v, val)| (v.epoch(), v.seq(), val.to_vec()));
        want(got == Some((0, *seq, bytes(value))), &format!("{what}: the read of {name} gives {got:?}"))?;
        let got = b.g.key_at(&b.chunks, *row, &mut out).map(<[u8]>::to_vec);
        want(got == Some(key(name)), &format!("{what}: row {row}'s key is {got:?}"))?;
    }
    let mut pass = Vec::new();
    b.g.read_pass(&b.chunks, &mut |row, k, v, val| pass.push((row, k.to_vec(), v.epoch(), v.seq(), val.to_vec())));
    pass.sort();
    let mut wanted: Vec<_> = rows.iter().map(|(n, row, seq, v)| (*row, key(n), 0, *seq, bytes(v))).collect();
    wanted.sort();
    want(pass == wanted, &format!("{what}: a pass reads {pass:?}"))
}

/// `Ok` when a read by key finds no row `name` as of the last take.
fn want_unread(b: &Bench, name: &str, what: &str) -> Result<(), String> {
    let mut out = Vec::new();
    let got = b.g.read(&b.chunks, &key(name), &mut out).map(|(v, val)| (v.seq(), val.to_vec()));
    want(got.is_none(), &format!("{what}: the read of {name} gives {got:?}"))
}

/// E13's reads (`row-store.3`). Between two takes a read shows each row as
/// of the last take, by its key, by its number and in a pass: a row the
/// open window changed, twice even, from its saved copy, a long row written
/// in place among them; a row the window took out as it was; and a row the
/// window made not at all. The take moves the reads to the rows as applied,
/// and a row taken out keeps its place and its key. Made again in a later
/// window, that row reads as not there until the next take, from a copy of
/// a row not there, and then in its old place.
fn reads_table(b: &mut Bench) -> Result<(), String> {
    apply(b, 1, 1, &[]);
    let long = wide(Value::Int(1), Value::Int(2));
    let recs =
        [Rec::Set("x", &[], obj(&[("a", 1)])), Rec::Set("y", &[], Value::Int(7)), Rec::Set("w", &[], long.clone())];
    apply(b, 2, 1, &batch(1, 1, &recs));
    want_reads(b, &[], "before the first take")?;
    want_unread(b, "x", "before the first take")?;
    let mut out = Vec::new();
    want(b.g.key_at(&b.chunks, 0, &mut out).is_none(), "before the first take, row 0 was not there")?;
    b.step(Input::Take);
    let first = [("x", 0, 1, obj(&[("a", 1)])), ("y", 1, 2, Value::Int(7)), ("w", 2, 3, long)];
    want_reads(b, &first, "after the first take")?;
    let longer = wide(Value::Int(9), Value::Text(String::from("longer")));
    let recs = [
        Rec::Set("x", &["a"], Value::Int(2)),
        Rec::Set("x", &["b"], Value::Int(3)),
        Rec::Remove("y", &[]),
        Rec::Set("w", &["a"], Value::Int(9)),
        Rec::Set("w", &["b"], Value::Text(String::from("longer"))),
        Rec::Set("z", &[], Value::Int(5)),
    ];
    apply(b, 3, 1, &batch(1, 4, &recs));
    let now = [("x", 5, obj(&[("a", 2), ("b", 3)])), ("w", 8, longer.clone()), ("z", 9, Value::Int(5))];
    want_rows(b, &now, "the rows as applied after entry 3")?;
    want_reads(b, &first, "between the takes")?;
    want_unread(b, "z", "between the takes")?;
    want(b.g.key_at(&b.chunks, 3, &mut out).is_none(), "between the takes, z's row 3 was not there")?;
    b.step(Input::Take);
    let second = [("x", 0, 5, obj(&[("a", 2), ("b", 3)])), ("w", 2, 8, longer), ("z", 3, 9, Value::Int(5))];
    want_reads(b, &second, "after the second take")?;
    want_unread(b, "y", "after the second take")?;
    let got = b.g.key_at(&b.chunks, 1, &mut out).map(<[u8]>::to_vec);
    want(got == Some(key("y")), &format!("after the second take, the row taken out keeps its key, not {got:?}"))?;
    apply(b, 4, 1, &batch(1, 10, &[Rec::Set("y", &[], Value::Int(11))]));
    let now = [
        ("x", 5, obj(&[("a", 2), ("b", 3)])),
        ("y", 10, Value::Int(11)),
        ("w", 8, second[1].3.clone()),
        ("z", 9, Value::Int(5)),
    ];
    want_rows(b, &now, "the rows as applied after entry 4")?;
    want_reads(b, &second, "between the second and third takes")?;
    want_unread(b, "y", "between the second and third takes")?;
    b.step(Input::Take);
    let mut third = second.to_vec();
    third.push(("y", 1, 10, Value::Int(11)));
    want_reads(b, &third, "after the third take")
}

/// One call of a table, in stream 1, on the row `row` of a partition of
/// its own in `p`'s slot ([`call_part`]): its number, the number before
/// it and its copy. Its reply token's link is its copy
/// number, so a table tells a copy's answer from the taken copy's.
#[derive(Clone, Copy)]
struct Called<'a> {
    row: &'a str,
    number: u64,
    before: u64,
    copy: u64,
}

/// A call on `row`, numbered `number` right after `number - 1`.
fn called(row: &str, number: u64) -> Called<'_> {
    Called { row, number, before: number - 1, copy: 0 }
}

impl Called<'_> {
    fn copy(self, copy: u64) -> Self {
        Called { copy, ..self }
    }

    /// The call's reply token.
    fn reply(&self) -> Reply {
        let link = u32::try_from(self.copy).expect("a table's copy number is small");
        Reply { link, tag: 0, ask: self.number, session: 1 }
    }
}

/// Gives one call through the door, by its own input: the parts the judge
/// reads of it, its row key as SHAPES 5.1's list.
fn call(b: &mut Bench, c: &Called<'_>) {
    let rows = call_key(c.row);
    let rows = Reader::new(&rows).steps().expect("a table's row key reads back");
    let (stream, floor) = (1, 0);
    let ask = CallAsk { reply: c.reply(), stream, number: c.number, floor, copy: c.copy, before: c.before, rows };
    b.step(Input::Call(ask));
}

/// `skipped`, to copy `copy` of ask `number`.
fn skipped(number: u64, copy: u64) -> Said {
    (number, copy, 0, None, None, true)
}

/// `unknown`, to copy `copy` of ask `number`.
fn unknown(number: u64, copy: u64) -> Said {
    (number, copy, UNKNOWN, None, None, false)
}

/// The answers the last step gave at once, each with the link of its reply
/// token.
fn now_to(b: &Bench) -> Vec<(u32, Said)> {
    b.fx.answers.iter().map(|a| (a.reply.link, said(a))).collect()
}

/// Every answer waiting, each with the link of its reply token.
fn waiting_to(b: &Bench) -> Vec<(u32, Said)> {
    let mut out = Vec::new();
    b.g.waiting(&mut |a| out.push((a.reply.link, said(&a))));
    out
}

/// A take, and `Ok` when it handed up exactly `calls`, in order, each with
/// its reply token and the term `term`.
fn want_up(b: &mut Bench, calls: &[Called<'_>], term: u64, what: &str) -> Result<(), String> {
    b.step(Input::Take);
    let got: Vec<(Reply, u64)> = b.fx.calls.iter().map(|c| (c.reply, c.term)).collect();
    let wanted: Vec<(Reply, u64)> = calls.iter().map(|c| (c.reply(), term)).collect();
    want(got == wanted, &format!("{what}: the take handed up {got:?}"))
}

/// `Ok` when the last step judged one call taken, stamped with the version
/// of sequence `seq`, its mark the call's number `number`, and answered
/// nothing.
fn want_call(b: &Bench, seq: u64, number: u64, what: &str) -> Result<(), String> {
    want_judged(b, &[Verdict::Call], &[], what)?;
    let j = b.fx.judged[0];
    let good = (j.stamped, j.mark) == (Some(version(seq)), number);
    want(good, &format!("{what}: stamped with the take record's version, the mark the call's number: {j:?}"))
}

/// Stream 1's kept answer for `number` at the log end: its code and its
/// version. Done with no version is how a kept `skipped` shows here: no
/// view holds the `skipped` flag itself, the model's or the kernel's, so
/// a table reads the flag through the answer a copy gets (`call-copy`).
fn end_kept(b: &Bench, number: u64) -> Option<(u8, Option<Version>)> {
    let mut found = None;
    b.g.log_end(&b.chunks, &mut |e| {
        if let EndItem::Kept { stream: 1, number: n, code, version, .. } = e {
            if n == number {
                found = Some((code, version));
            }
        }
    });
    found
}

/// The same, applied.
fn applied_kept(b: &Bench, number: u64) -> Option<(u8, Option<Version>)> {
    let mut found = None;
    b.g.table(&mut |t| {
        if let TableItem::Kept { stream: 1, number: n, code, version, .. } = t {
            if n == number {
                found = Some((code, version));
            }
        }
    });
    found
}

/// E2, a call taken (the kernel's design, 2.5). The call goes through the
/// stream check a write goes through and is taken: the take record goes
/// into the open batch (`stream-numbers.5`), an outcome with no change
/// that holds the slot's next sequence, the call's numbers, its path's
/// row steps and outcome 3, byte for byte what `wire` writes. The
/// judgement is `Call`, stamped with the record's version, and its mark is
/// the call's number. No answer comes at the take, at the commit or at
/// the apply. The log-end mark is the call's number at once and the
/// applied mark after the apply, with `skipped` kept for it. The apply,
/// from the leader's tail rows and from a follower's bytes, writes no row
/// and makes no notice. The next take hands the call up, once, with its
/// reply token and the term. A write of the same writer to another
/// partition of the slot, whose number before is the call's, is taken,
/// with the slot's next sequence.
fn call_table(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 2);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 2, &[]);
    }
    // A write of the same writer first, on another row of the partition:
    // the take record takes the slot's next sequence after it.
    judge(b, &[set("x", &[], Value::Int(1), 1)]);
    let c = called("y", 2);
    call(b, &c);
    want_call(b, 2, 2, "a call's take")?;
    want(waiting(b) == [done(1, 0, 1)], "no answer waits for the call: the write's alone")?;
    want(end_mark(b) == Some(2), "the log-end mark is the call's number at once")?;
    want(end_kept(b, 2) == Some((0, None)), "`skipped` is kept for the call's number at the log end")?;
    let data = seal_open(b, 3);
    let by_hand = batch(2, 1, &[Rec::Set("x", &[], Value::Int(1)), Rec::Call("y")]);
    let (got, wanted) = (sealed_parts(&data, "the sealed batch")?, sealed_parts(&by_hand, "the batch by hand")?);
    let what = format!("the batch holds the write's record, then the take record, byte for byte: {got:?}");
    want(got == wanted, &what)?;
    b.step(Input::Appended { index: 2, term: 2 });
    want_up(b, &[c], 2, "the take after the call")?;
    want_up(b, &[], 2, "the take after that")?;
    b.step(Input::Committed { index: 2 });
    let got = now(b);
    want(got == [done(1, 0, 1)], &format!("the commit answers the write alone: {got:?}"))?;
    for g in [&mut *b, &mut f] {
        apply(g, 2, 2, &data);
        let (made, answers) = (g.fx.made, g.fx.answers.len());
        want(made == 1 && answers == 0, &format!("the apply makes the write's notice alone: {made}, {answers}"))?;
        want_rows(g, &[("x", 1, Value::Int(1))], "the take record writes no row")?;
        want(applied_mark(g) == Some(2), "the applied mark is the call's number after the apply")?;
        want(applied_kept(g, 2) == Some((0, None)), "`skipped` is kept for the call's number, applied")?;
    }
    want(table_of(b) == table_of(&f), "the leader's tables, from its tail rows, are the follower's, from bytes")?;
    want_up(&mut f, &[], 2, "a follower hands up no call")?;
    judge(b, &[set("x", &[], Value::Int(2), 3)]);
    want_judged(b, &[Verdict::Taken(version(3))], &[], "the writer's next write, right after the call's number")
}

/// E2, a copy of a taken call. The kernel keeps no table of running calls
/// (2.5 step 1): the take record put the call's number at the mark, so the
/// copy is a repeat. It logs no second record and no second call goes up.
/// It gets no answer while the take record has not committed, and
/// `skipped` once it has, to the copy's own reply token and copy number;
/// the copy taken gets nothing there. A copy judged after that commit is
/// told `skipped` at once. Each of those copies reads the answer the judge
/// kept at the log end. After the apply, a loss and a gain put the log
/// end back to the applied state, so a copy judged then reads the answer
/// the apply kept, from the leader's tail rows: `skipped` still, at once.
fn call_copy_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let c = called("x", 1);
    call(b, &c);
    want_call(b, 1, 1, "the call's take")?;
    call(b, &c.copy(1));
    want_judged(b, &[Verdict::Repeat], &[], "a copy while the take record is in the open batch")?;
    want(records(b) == 1, "the copy logs no second record")?;
    let data = seal_open(b, 3);
    b.step(Input::Appended { index: 2, term: 1 });
    call(b, &c.copy(2));
    want_judged(b, &[Verdict::Repeat], &[], "a copy once the take record is appended")?;
    want(records(b) == 0, "it logs no record either")?;
    let both = [(1, skipped(1, 1)), (2, skipped(1, 2))];
    let w = waiting_to(b);
    want(w == both, &format!("each copy's `skipped` waits, for its own reply token: {w:?}"))?;
    want_up(b, &[c], 1, "one call goes up, the copy taken")?;
    want_up(b, &[], 1, "no second call goes up")?;
    b.step(Input::Committed { index: 1 });
    let got = now_to(b);
    want(got.is_empty(), &format!("no answer before the take record commits: {got:?}"))?;
    b.step(Input::Committed { index: 2 });
    let got = now_to(b);
    let what = "the take record's commit tells each copy `skipped`, and the copy taken nothing";
    want(got == both, &format!("{what}: {got:?}"))?;
    call(b, &c.copy(3));
    want_judged(b, &[Verdict::Repeat], &[skipped(1, 3)], "a copy after the commit is told at once")?;
    apply(b, 2, 1, &data);
    call(b, &c.copy(4));
    want_judged(b, &[Verdict::Repeat], &[skipped(1, 4)], "and after the apply")?;
    want_up(b, &[], 1, "no copy went up")?;
    // The answer the apply kept, read: the loss answers the call that
    // runs, the gain builds the log end again from the applied state, and
    // a copy judged then is answered from what the apply kept.
    b.step(Input::Lost);
    let got = now_to(b);
    want(got == [(0, unknown(1, 0))], &format!("the loss answers the call that runs `unknown`: {got:?}"))?;
    gain(b, 2);
    call(b, &c.copy(5));
    let what = "a copy after a loss and a gain is told `skipped` at once, from the answer the apply kept";
    want_judged(b, &[Verdict::Repeat], &[skipped(1, 5)], what)?;
    want_up(b, &[], 2, "and no call goes up in the new term")
}

/// E2, a call that meets `gap`: its number before is above the mark, so
/// the stream check refuses it `gap` at once (`stream-numbers.6`), judged
/// `Gap`. It logs no record, so a seal gives no batch; the mark does not
/// move and nothing is kept for its number; nothing is handed up, and no
/// call runs.
fn call_gap_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    judge(b, &[set("x", &[], Value::Int(1), 1)]);
    let _ = seal_through(b, 2, 1, 3);
    // Number 3 names 2 before, and the mark is 1.
    call(b, &called("y", 3));
    let gap = (3, 0, GAP, None, None, false);
    want_judged(b, &[Verdict::Gap], &[gap], "a call whose number before is above the mark")?;
    want(records(b) == 0, "a call refused `gap` logs no record")?;
    want(seal_open(b, 4).is_empty(), "so a seal gives no batch")?;
    want(end_mark(b) == Some(1), "the mark does not move")?;
    want(end_kept(b, 3).is_none(), "nothing is kept for its number")?;
    want_up(b, &[], 1, "nothing is handed up")?;
    b.step(Input::Lost);
    let got = now_to(b);
    want(got.is_empty(), &format!("no call runs, so a loss answers nothing: {got:?}"))
}

/// E5, a call in a dropped batch (2.7). The call whose take record the
/// batch held answers `unknown`, which names no server, while a plain
/// write of the same batch is refused `moved` with the transfer's target.
/// A copy of the call that waited is `unknown` too, and so is a call
/// whose take record is in the open batch behind the one dropped. Those
/// calls leave the running calls: no take hands one up after, and a later
/// loss answers them nothing. The log end is built again, so the call's
/// number is free: the same call sent again is taken. A call whose take
/// record was appended before the drop stays, and goes up. Two such calls
/// stay here, their take records in one entry: a take handed the first up
/// before the drop, so the take after the drop hands up the second alone,
/// and the first never again. A copy of a call whose answer is kept no
/// more, since a later write's floor passed its number, is a repeat told
/// `skipped`, which rests on the log end it was judged on, here the batch
/// sealed: at the drop it is `unknown` too, as any answer to a call's
/// copy, and not `moved`.
fn call_drop_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    // Entry 2 holds the take records of two calls that stay. A take hands
    // the first up before the drop; none comes between the second call's
    // take and the drop.
    let stays = called("x", 1);
    call(b, &stays);
    want_up(b, &[stays], 1, "the first call that stays goes up before the drop")?;
    let later = called("v", 2);
    call(b, &later);
    let e2 = seal_open(b, 3);
    b.step(Input::Appended { index: 2, term: 1 });
    // The batch that will be dropped: a plain write, and a call's take
    // record. The write's floor is past the first call's number, so the
    // answer kept for that number goes.
    let write = set("y", &[], Value::Int(1), 3).floor(2);
    judge(b, core::slice::from_ref(&write));
    let gone = called("z", 4);
    call(b, &gone);
    let _ = seal_open(b, 4);
    // Judged after the seal: a copy of that call, which waits on the take
    // record in the batch sealed; a copy of the first call, a repeat with
    // no answer kept, whose `skipped` rests on the batch sealed; and a
    // call whose take record is in the open batch behind it.
    call(b, &gone.copy(1));
    want_judged(b, &[Verdict::Repeat], &[], "a copy of the call in the batch sealed")?;
    call(b, &stays.copy(1));
    want_judged(b, &[Verdict::Repeat], &[], "a copy of the first call, whose answer is kept no more")?;
    let w = waiting_to(b);
    let rests = [(0, done(3, 0, 3)), (1, skipped(4, 1)), (1, skipped(1, 1))];
    want(w == rests, &format!("the write's answer waits, then each copy's `skipped`: {w:?}"))?;
    call(b, &called("w", 5));
    want_call(b, 5, 5, "a call judged after the seal")?;
    b.step(Input::Dropped { target: Some(2), tail: &[Entry { index: 2, term: 1, data: &e2 }] });
    let got: Vec<(u32, Said, Option<u32>)> = b.fx.answers.iter().map(|a| (a.reply.link, said(a), a.server)).collect();
    let wanted = [
        (0, (3, 0, MOVED, None, None, false), Some(2)),
        (1, unknown(4, 1), None),
        (1, unknown(1, 1), None),
        (0, unknown(4, 0), None),
        (0, unknown(5, 0), None),
    ];
    let what = "the write is `moved` with the target; the two copies, then the two calls, are `unknown` with none";
    want(got == wanted, &format!("{what}: {got:?}"))?;
    let what = "the take after the drop hands up the call that stays and had not gone up, alone";
    want_up(b, &[later], 1, what)?;
    // The log end is built again without the batch, so the numbers after
    // the second call's are free: the writer sends the write and the call
    // again, and both are taken, at the same versions.
    want(end_mark(b) == Some(2), "the mark is the number of the second call that stays")?;
    judge(b, core::slice::from_ref(&write));
    want_judged(b, &[Verdict::Taken(version(3))], &[], "the write sent again")?;
    let again = gone.copy(2);
    call(b, &again);
    want_call(b, 4, 4, "the same call sent again")?;
    want_up(b, &[again], 1, "it goes up, as the copy taken")?;
    // A loss answers the write that waits, then the three calls that run;
    // the call that left with the open batch gets nothing.
    b.step(Input::Lost);
    let got = now_to(b);
    let wanted = [(0, unknown(3, 0)), (0, unknown(1, 0)), (0, unknown(2, 0)), (2, unknown(4, 2))];
    want(got == wanted, &format!("a later loss answers the calls that run, and no call that left: {got:?}"))
}

/// E9, a call at a loss. Each answer that waited goes `unknown`, a
/// waiting copy of a call among them; then each running call answers
/// `unknown`, to the reply token of the copy taken, in the order taken,
/// whether a take handed it up or not. The running calls are gone: the
/// copy gains again with the take record in its tail, the fold puts the
/// call's number at the mark and makes no running call, so the take after
/// hands up nothing. A copy of the call is then a repeat, told `skipped`
/// once the take record commits. The take record that was in the open
/// batch went with the loss, so its call's number is free.
fn call_loss_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    // Entry 2 holds a write and a call's take record.
    judge(b, &[set("x", &[], Value::Int(1), 1)]);
    let c = called("y", 2);
    call(b, &c);
    let e2 = seal_open(b, 3);
    b.step(Input::Appended { index: 2, term: 1 });
    want_up(b, &[c], 1, "the first call goes up before the loss")?;
    // A copy of it waits; a second call is in the open batch, not handed
    // up.
    call(b, &c.copy(1));
    let d = called("z", 3);
    call(b, &d);
    want_call(b, 3, 3, "the second call's take")?;
    b.step(Input::Lost);
    let got = now_to(b);
    let wanted = [(0, unknown(1, 0)), (1, unknown(2, 1)), (0, unknown(2, 0)), (0, unknown(3, 0))];
    let what = "the answers that waited go `unknown`, the copy's among them, then each running call's";
    want(got == wanted, &format!("{what}: {got:?}"))?;
    want(b.fx.answers.iter().all(|a| a.server.is_none()), "`unknown` names no server")?;
    want(waiting(b).is_empty() && records(b) == 0, "nothing waits, and the open batch is empty")?;
    // The copy gains again, with entry 2 in its tail.
    gain_on(b, 2, &[(2, 1, &e2)]);
    want(end_mark(b) == Some(2), "the gain folded the take record: the mark is the first call's number")?;
    want_up(b, &[], 2, "the take after the gain hands up nothing")?;
    call(b, &c.copy(2));
    want_judged(b, &[Verdict::Repeat], &[], "a copy after the gain is a repeat, and waits")?;
    b.step(Input::Committed { index: 2 });
    let got = now_to(b);
    want(got == [(2, skipped(2, 2))], &format!("the take record's commit tells it `skipped`: {got:?}"))?;
    // The second call's take record went with the loss: sent again, the
    // call is taken in the new term, and only it runs there.
    call(b, &d);
    want_call(b, 3, 3, "the second call sent again in the new term")?;
    want_up(b, &[d], 2, "it goes up in the new term")?;
    b.step(Input::Lost);
    let got = now_to(b);
    want(got == [(0, unknown(3, 0))], &format!("a later loss answers the new term's call alone: {got:?}"))
}

/// How a table's hand-in says its turn ended (SHAPES 10.2 fields 3 to 5).
enum Turn {
    /// The handler goes on.
    Goes,
    /// It ended, with this return value.
    Ended(Value),
    /// The app code refused, with this code, one SHAPES 11.7 names, and
    /// this reason.
    Refused(u8, Value),
}

/// Gives one hand-in through the door, as SHAPES 10.2's bytes written with
/// `wire`'s writers: for this group, naming the ask by `to`'s link and ask
/// number, the only parts of a token a hand-in holds. Each change is its
/// number in the run, which is its `Ask`'s number here, then its write as
/// an ask holds one.
fn hand_in(b: &mut Bench, to: Reply, turn: &Turn, changes: &[Ask<'_>]) {
    let head = wire::hand::Head { resource: RESOURCE, group: 0, link: to.link, ask: to.ask };
    let value = match turn {
        Turn::Goes => Vec::new(),
        Turn::Ended(v) | Turn::Refused(_, v) => bytes(v),
    };
    let outcome = match turn {
        Turn::Goes => wire::hand::Outcome::Goes,
        Turn::Ended(_) => wire::hand::Outcome::Ended(&value),
        Turn::Refused(code, _) => wire::hand::Outcome::Refused { code: *code, reason: &value },
    };
    let mut out = Vec::new();
    put_hand_in(&mut out, &head, outcome, len64(changes));
    for c in changes {
        put_number(&mut out, c.number);
        out.extend_from_slice(&c.write());
    }
    b.step(Input::HandIn(&out));
}

/// Which of the last step's answers are handed-in writes': each one's
/// place among the answers and its number in the run.
fn handed(b: &Bench) -> Vec<(u32, u64)> {
    b.fx.hands.iter().map(|h| (h.answer, h.number)).collect()
}

/// Which of the last step's answers are calls' at their handler's end:
/// each one's place among the answers and its value's bytes.
fn ended(b: &Bench) -> Vec<(u32, Vec<u8>)> {
    let value = |s: kernel::Span| b.fx.results[ix(s.at)..ix(s.at) + ix(s.len)].to_vec();
    b.fx.ends.iter().map(|e| (e.answer, value(e.value))).collect()
}

/// Every answer waiting, each with the link of its reply token and, when
/// it is a handed-in write's, its number in the run, else 0.
fn waiting_hands(b: &Bench) -> Vec<(u32, Said, u64)> {
    let mut out = Vec::new();
    b.g.waiting_hands(&mut |a, number| out.push((a.reply.link, said(&a), number)));
    out
}

/// The last step's judgements: each verdict, the version stamped and the
/// mark.
fn stamps(b: &Bench) -> Vec<(Verdict, Option<Version>, u64)> {
    b.fx.judged.iter().map(|j| (j.verdict, j.stamped, j.mark)).collect()
}

/// A stream at the log end: its mark, and each number it keeps an answer
/// for, with the answer's code and version.
type StreamEnd = (Option<u64>, Vec<(u64, u8, Option<Version>)>);

/// The slot leader's own stream, 0, at the log end in the slot of
/// partition `p`.
fn own_end(b: &Bench) -> StreamEnd {
    let slot = p_slot();
    let (mut mark, mut kept) = (None, Vec::new());
    b.g.log_end(&b.chunks, &mut |e| match e {
        EndItem::Mark { slot: s, stream: 0, mark: m } if s == slot => mark = Some(m),
        EndItem::Kept { slot: s, stream: 0, number, code, version, .. } if s == slot => {
            kept.push((number, code, version));
        }
        _ => {}
    });
    kept.sort_unstable();
    (mark, kept)
}

/// The answer of a call itself, by `code`: the call's number, its copy
/// number, and no version.
fn call_said(c: &Called<'_>, code: u8) -> (u32, Said) {
    (c.reply().link, (c.number, c.copy, code, None, None, false))
}

/// The answer to a handed-in write of call `c`: done at the version of
/// sequence `seq`. A handed-in write's answer has the call's token and
/// copy number 0.
fn hand_done(c: &Called<'_>, seq: u64) -> (u32, Said) {
    (c.reply().link, done(c.number, 0, seq))
}

/// `unknown`, to a handed-in write of call `c`.
fn hand_unknown(c: &Called<'_>) -> (u32, Said) {
    (c.reply().link, unknown(c.number, 0))
}

/// `Ok` when the last step dropped a hand-in that named `link` and `ask`,
/// its changes numbered `numbers`: each is answered `unknown` at once, to
/// a token of the hand-in's link and ask number alone, with no server, and
/// `hands` names each with its number; each is judged `Dropped`, with no
/// stamp and mark 0; no call is answered; and the open batch holds no
/// record.
fn want_late(b: &Bench, link: u32, ask: u64, numbers: &[u64], what: &str) -> Result<(), String> {
    let token = Reply { link, tag: 0, ask, session: 0 };
    let each = |a: &Answer| a.reply == token && said(a) == unknown(ask, 0) && a.server.is_none();
    let good = b.fx.answers.len() == numbers.len() && b.fx.answers.iter().all(each);
    let got = &b.fx.answers;
    want(good, &format!("{what}: each change is `unknown` at once, to the hand-in's link and ask number: {got:?}"))?;
    let named: Vec<(u32, u64)> = (0..).zip(numbers.iter().copied()).collect();
    let got = handed(b);
    want(got == named, &format!("{what}: `hands` names each answer with its number in the run: {got:?}"))?;
    want(ended(b).is_empty(), &format!("{what}: no call is answered"))?;
    let got = stamps(b);
    let dropped = got.len() == numbers.len() && got.iter().all(|j| *j == (Verdict::Dropped, None, 0));
    want(dropped, &format!("{what}: each change is judged `Dropped`, with no stamp and mark 0: {got:?}"))?;
    want(records(b) == 0, &format!("{what}: a late hand-in logs no record"))
}

/// E3, a hand-in that goes on, then one that ends (the kernel's design,
/// 2.8). The first holds four changes, numbered 1, 2, 4 and 5 in the run:
/// a whole-row set of a new row; a field write to a row not there; a set
/// of the first row with a stale version guard; and a set of it with the
/// guard of its log-end version. They are judged `Taken` with the slot's
/// next sequence, `Refused` by `absent-row`, `Conflict` with the row's
/// log-end version (`writer-judging.9`), and `Taken` with the sequence
/// after. Each taken write is stamped with its version and its mark is its
/// sequence; each refusal has no stamp, and its mark is the own stream's
/// as it stands. No answer goes at once: all four wait, in the order
/// judged. The batch sealed holds two records, byte for byte what `wire`
/// writes: each in stream 0, numbered by its sequence, its floor that
/// number (`stream-numbers.12`). The log-end mark of stream 0 in the slot
/// is the last sequence, and that number's answer alone is kept. The
/// commit sends the four answers in order, each with the call's reply
/// token, and `hands` names each with its number in the run; the call
/// gets no answer, since its handler goes on. The apply writes the row,
/// from the leader's tail rows and from a follower's bytes, and the two
/// copies' tables agree. The second hand-in ends with a return value and
/// holds one change, numbered 9: a remove of a row not there, judged
/// `Nothing`, a record with no change. No answer goes at once, since the
/// call's answer waits for that record. Its commit sends the write's
/// answer, done with version (0, 0), then the call's: code 0, to the
/// taken copy's reply token and copy number, and `ends` names it with the
/// return value's bytes. The call has left: a later loss answers nothing.
fn hand_table(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    // The call is taken as copy 2 of its ask: its take record is entry 2.
    let c = called("c", 1).copy(2);
    call(b, &c);
    let (_, e2) = seal_through(b, 2, 1, 3);
    apply(&mut f, 2, 1, &e2);
    want_up(b, &[c], 1, "the call goes up")?;
    let changes = [
        set("x", &[], Value::Int(1), 1),
        set("nope", &["f"], Value::Int(1), 2),
        set("x", &[], Value::Int(2), 4).guard(1),
        set("x", &[], Value::Int(3), 5).guard(2),
    ];
    hand_in(b, c.reply(), &Turn::Goes, &changes);
    let got = stamps(b);
    let wanted = [
        (Verdict::Taken(version(2)), Some(version(2)), 2),
        (Verdict::Refused(ABSENT_ROW), None, 2),
        (Verdict::Conflict(version(2)), None, 2),
        (Verdict::Taken(version(3)), Some(version(3)), 3),
    ];
    let what = "taken, `absent-row`, `conflict` with the log-end version, taken; a refusal stamps nothing";
    want(got == wanted, &format!("{what}: {got:?}"))?;
    want(now(b).is_empty(), "no answer goes at once")?;
    let link = c.reply().link;
    let four = [
        (hand_done(&c, 2), 1),
        ((link, (1, 0, ABSENT_ROW, None, None, false)), 2),
        ((link, (1, 0, CONFLICT, None, Some(2), false)), 4),
        (hand_done(&c, 3), 5),
    ];
    let got = waiting_hands(b);
    let wanted = four.map(|((link, said), number)| (link, said, number));
    want(got == wanted, &format!("all four wait, in the order judged, each with its number in the run: {got:?}"))?;
    let got = own_end(b);
    let what = "stream 0's log-end mark is the last sequence, and that number's answer alone is kept";
    want(got == (Some(3), vec![(3, 0, Some(version(3)))]), &format!("{what}: {got:?}"))?;
    let data = seal_open(b, 4);
    let by_hand =
        batch(1, 2, &[Rec::Own(&Rec::Set("x", &[], Value::Int(1))), Rec::Own(&Rec::Set("x", &[], Value::Int(3)))]);
    let (got, wanted) = (sealed_parts(&data, "the sealed batch")?, sealed_parts(&by_hand, "the batch by hand")?);
    let what = "two records, each in stream 0, numbered by its sequence, its floor that number, byte for byte";
    want(got == wanted, &format!("{what}: {got:?}"))?;
    b.step(Input::Appended { index: 3, term: 1 });
    want(now(b).is_empty(), "an append sends nothing")?;
    b.step(Input::Committed { index: 3 });
    let got = now_to(b);
    want(got == four.map(|w| w.0), &format!("the commit sends the four answers in the order judged: {got:?}"))?;
    want(b.fx.answers.iter().all(|a| a.reply == c.reply()), "each answer carries the call's reply token")?;
    let got = handed(b);
    let what = "`hands` names each answer with its number in the run";
    want(got == [(0, 1), (1, 2), (2, 4), (3, 5)], &format!("{what}: {got:?}"))?;
    want(ended(b).is_empty(), "the handler goes on, so the call gets no answer")?;
    for g in [&mut *b, &mut f] {
        apply(g, 3, 1, &data);
        want_rows(g, &[("x", 3, Value::Int(3))], "the apply writes the row")?;
    }
    want(table_of(b) == table_of(&f), "the leader's tables, from its tail rows, are the follower's, from bytes")?;
    // The second hand-in: one change, and the handler's end.
    let value = Value::Text(String::from("fin"));
    hand_in(b, c.reply(), &Turn::Ended(value.clone()), &[remove("gone", &[], 9)]);
    let got = stamps(b);
    let what = "a remove of a row not there is a record with no change, at the slot's next sequence";
    want(got == [(Verdict::Nothing(version(0)), Some(version(4)), 4)], &format!("{what}: {got:?}"))?;
    want(now(b).is_empty(), "no answer at once: the call's answer waits for that record")?;
    let data = seal_open(b, 5);
    let by_hand = batch(1, 4, &[Rec::Own(&Rec::Nothing("gone"))]);
    let (got, wanted) = (sealed_parts(&data, "the second batch")?, sealed_parts(&by_hand, "the batch by hand")?);
    want(got == wanted, &format!("the record with no change, in stream 0, byte for byte: {got:?}"))?;
    b.step(Input::Appended { index: 4, term: 1 });
    b.step(Input::Committed { index: 4 });
    let got = now_to(b);
    let what = "the commit sends the write's answer, done with version (0, 0), then the call's, to the copy taken";
    want(got == [hand_done(&c, 0), call_said(&c, 0)], &format!("{what}: {got:?}"))?;
    want(b.fx.answers.iter().all(|a| a.reply == c.reply()), "both carry the reply token the call was taken with")?;
    want(handed(b) == [(0, 9)], "`hands` names the write's answer with its number in the run")?;
    let got = ended(b);
    want(got == [(1, bytes(&value))], &format!("`ends` names the call's answer with its return value: {got:?}"))?;
    b.step(Input::Lost);
    let got = now_to(b);
    want(got.is_empty(), &format!("the call has left, so a later loss answers nothing: {got:?}"))
}

/// E3 and E6, the end alone (2.5). A call whose take record has committed
/// is ended by a hand-in with no change: its answer goes in that step,
/// with its value, and no judgement is made. Two more calls are taken
/// into the open batch and handed up, and each is ended the same way, the
/// second taken first ended: no answer at once
/// (`writer-judging.10`); none at a commit that does not reach their take
/// records; and the commit that reaches them answers both, in the order
/// taken, each with its own value.
fn hand_end_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let a = called("a", 1);
    call(b, &a);
    let _ = seal_through(b, 2, 1, 3);
    want_up(b, &[a], 1, "the first call goes up")?;
    let one = Value::Text(String::from("one"));
    hand_in(b, a.reply(), &Turn::Ended(one.clone()), &[]);
    let got = now_to(b);
    want(got == [call_said(&a, 0)], &format!("an end whose take record has committed is answered at once: {got:?}"))?;
    let got = ended(b);
    want(got == [(0, bytes(&one))], &format!("with its value: {got:?}"))?;
    want(handed(b).is_empty() && stamps(b).is_empty(), "an end alone is no judgement, and no write's answer")?;
    want(records(b) == 0, "and it logs no record")?;
    // Entry 3 holds a plain write, appended and not committed.
    judge(b, &[set("w", &[], Value::Int(1), 2)]);
    let _ = seal_open(b, 4);
    b.step(Input::Appended { index: 3, term: 1 });
    // Two more calls, taken into the open batch and handed up.
    let (first, second) = (called("b", 3), called("c", 4).copy(1));
    call(b, &first);
    call(b, &second);
    want_up(b, &[first, second], 1, "both go up, their take records in the open batch")?;
    hand_in(b, second.reply(), &Turn::Ended(Value::Int(3)), &[]);
    let got = now_to(b);
    want(got.is_empty() && ended(b).is_empty(), &format!("the call taken second, ended first, waits: {got:?}"))?;
    hand_in(b, first.reply(), &Turn::Ended(Value::Int(2)), &[]);
    let got = now_to(b);
    want(got.is_empty() && ended(b).is_empty(), &format!("and the call taken first waits: {got:?}"))?;
    let got = waiting(b);
    want(got == [done(2, 0, 2)], &format!("an end that waits is no answer of the tail: the write's alone: {got:?}"))?;
    let _ = seal_open(b, 5);
    b.step(Input::Appended { index: 4, term: 1 });
    b.step(Input::Committed { index: 3 });
    let got = now_to(b);
    let what = "a commit that does not reach their take records answers the write alone";
    want(got == [(0, done(2, 0, 2))] && ended(b).is_empty(), &format!("{what}: {got:?}"))?;
    b.step(Input::Committed { index: 4 });
    let got = now_to(b);
    let what = "the commit that reaches their take records answers both, in the order taken";
    want(got == [call_said(&first, 0), call_said(&second, 0)], &format!("{what}: {got:?}"))?;
    let got = ended(b);
    let wanted = [(0, bytes(&Value::Int(2))), (1, bytes(&Value::Int(3)))];
    want(got == wanted, &format!("each with its own value: {got:?}"))?;
    b.step(Input::Lost);
    let got = now_to(b);
    want(got.is_empty(), &format!("no call runs, so a loss answers nothing: {got:?}"))
}

/// E3, a `threw` with writes before it (2.5). A hand-in that goes on
/// holds one set; the next has outcome 2, with the code `threw` and a
/// reason, and one more set. Both sets are taken: the writes made before
/// the throw stay (`methods.10`). The commit sends both writes' answers,
/// then the call's: the code as the hand-in gave it, with the reason's
/// bytes. The apply writes both rows. A second call refused with another
/// code SHAPES 11.7 names (`rule`), and no change, is answered with that
/// code at once: the kernel reads nothing into the code. A code 11.7 does
/// not name never reaches the kernel: the reader of the bytes refuses the
/// hand-in.
fn hand_threw_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let c = called("c", 1);
    call(b, &c);
    let _ = seal_through(b, 2, 1, 3);
    want_up(b, &[c], 1, "the call goes up")?;
    hand_in(b, c.reply(), &Turn::Goes, &[set("x", &[], Value::Int(1), 1)]);
    want_judged(b, &[Verdict::Taken(version(2))], &[], "the set of the hand-in that goes on")?;
    let reason = Value::Text(String::from("boom"));
    hand_in(b, c.reply(), &Turn::Refused(THREW, reason.clone()), &[set("y", &[], Value::Int(2), 2)]);
    want_judged(b, &[Verdict::Taken(version(3))], &[], "the set that comes with the throw is taken too")?;
    want(ended(b).is_empty(), "the call's answer waits for its writes")?;
    let data = seal_open(b, 4);
    b.step(Input::Appended { index: 3, term: 1 });
    b.step(Input::Committed { index: 3 });
    let got = now_to(b);
    let what = "the commit sends both writes' answers, then the call's, with the code as the hand-in gave it";
    want(got == [hand_done(&c, 2), hand_done(&c, 3), call_said(&c, THREW)], &format!("{what}: {got:?}"))?;
    want(handed(b) == [(0, 1), (1, 2)], "`hands` names the two writes' answers")?;
    let got = ended(b);
    want(got == [(2, bytes(&reason))], &format!("`ends` names the call's answer with the reason's bytes: {got:?}"))?;
    apply(b, 3, 1, &data);
    let rows = [("x", 2, Value::Int(1)), ("y", 3, Value::Int(2))];
    want_rows(b, &rows, "the apply writes both rows: the writes before a throw stay")?;
    // A second call, refused with another code 11.7 names: `rule`.
    const RULE: u8 = 52;
    let d = called("d", 2);
    call(b, &d);
    let _ = seal_through(b, 4, 1, 5);
    want_up(b, &[d], 1, "the second call goes up")?;
    hand_in(b, d.reply(), &Turn::Refused(RULE, Value::Undefined), &[]);
    let got = now_to(b);
    want(got == [call_said(&d, RULE)], &format!("another named code is given as it came, at once: {got:?}"))?;
    let got = ended(b);
    want(got == [(0, bytes(&Value::Undefined))], &format!("with its reason, here undefined: {got:?}"))
}

/// E3, late hand-ins (2.8, `stream-numbers.13`). On a copy that leads, a
/// hand-in that names no running call, with two changes and an end: each
/// change is answered `unknown` at once, its reply token the hand-in's
/// link and ask number, and `hands` names it with its number in the run;
/// each is judged `Dropped`, with no stamp and mark 0; no record, so a
/// seal gives no batch; and no call is answered. The same holds for a
/// hand-in of a call that ended and was answered; and of a call taken in
/// an earlier term: after the loss, on the copy that leads in no term,
/// and after the next gain.
fn hand_late_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    // No call was taken with this link and ask number. A hand-in holds
    // only those two of a token.
    let stray = Reply { link: 9, tag: 5, ask: 77, session: 6 };
    let changes = [set("x", &[], Value::Int(1), 3), remove("y", &[], 4)];
    hand_in(b, stray, &Turn::Ended(Value::Int(1)), &changes);
    want_late(b, 9, 77, &[3, 4], "a hand-in that names no running call")?;
    want(seal_open(b, 2).is_empty(), "so a seal gives no batch")?;
    // A call that ended and was answered.
    let c = called("c", 1);
    call(b, &c);
    let _ = seal_through(b, 2, 1, 3);
    want_up(b, &[c], 1, "the first call goes up")?;
    hand_in(b, c.reply(), &Turn::Ended(Value::Int(5)), &[]);
    let got = now_to(b);
    want(got == [call_said(&c, 0)], &format!("the first call ends, and is answered: {got:?}"))?;
    hand_in(b, c.reply(), &Turn::Goes, &[set("x", &[], Value::Int(1), 1)]);
    want_late(b, 0, 1, &[1], "a hand-in of a call that ended and was answered")?;
    want(seal_open(b, 4).is_empty(), "it gives no batch either")?;
    // A call taken in term 1: after the loss, and after the next gain.
    let d = called("d", 2);
    call(b, &d);
    let _ = seal_through(b, 3, 1, 5);
    want_up(b, &[d], 1, "the second call goes up")?;
    b.step(Input::Lost);
    let got = now_to(b);
    want(got == [call_said(&d, UNKNOWN)], &format!("the loss answers the second call `unknown`: {got:?}"))?;
    hand_in(b, d.reply(), &Turn::Goes, &[set("x", &[], Value::Int(2), 1)]);
    want_late(b, 0, 2, &[1], "a hand-in on the copy that leads in no term")?;
    gain(b, 2);
    hand_in(b, d.reply(), &Turn::Ended(Value::Int(1)), &[set("x", &[], Value::Int(3), 2)]);
    want_late(b, 0, 2, &[2], "a hand-in of a call of an earlier term, after the next gain")?;
    want(seal_open(b, 6).is_empty(), "and no batch in the new term")?;
    want_rows(b, &[], "no late change wrote a row")
}

/// E5, hand-ins at a drop (2.7, 2.8). Three calls run. The first call's
/// handed-in write is in an entry appended and not committed, and its
/// handler has ended, so its answer waits. The second call's handed-in
/// write is in the batch dropped, after a plain write. The third call's
/// handed-in write is in the open batch behind it. The drop answers, in
/// order: the plain write `moved` with the target; the second call's
/// write and the third call's write `unknown` with no target, each named
/// in `hands` with its number in the run; then the second call and the
/// third `unknown`. The first call's write keeps waiting, and so does its
/// end: a commit that does not reach its entry sends nothing, and the
/// commit that does sends the write's answer, then the call's with its
/// value. A hand-in of the second call after the drop is late. No take
/// hands a call up after. The log end is built again, so a new call's
/// take record and its handed-in write take sequences the dropped
/// records had.
fn hand_drop_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    // Entry 2 holds the three take records, at sequences 1 to 3.
    let (first, second, third) = (called("a", 1), called("b", 2).copy(1), called("c", 3).copy(2));
    for c in [&first, &second, &third] {
        call(b, c);
    }
    let _ = seal_through(b, 2, 1, 3);
    want_up(b, &[first, second, third], 1, "the three calls go up")?;
    // Entry 3, appended and not committed: the first call's write, and
    // its handler's end.
    hand_in(b, first.reply(), &Turn::Ended(Value::Int(1)), &[set("x", &[], Value::Int(1), 1)]);
    want_judged(b, &[Verdict::Taken(version(4))], &[], "the first call's write")?;
    let e3 = seal_open(b, 4);
    b.step(Input::Appended { index: 3, term: 1 });
    // The batch that will be dropped: a plain write, then the second
    // call's write.
    judge(b, &[set("m", &[], Value::Int(7), 4)]);
    hand_in(b, second.reply(), &Turn::Goes, &[set("y", &[], Value::Int(2), 2)]);
    want_judged(b, &[Verdict::Taken(version(6))], &[], "the second call's write, after the plain write")?;
    let _ = seal_open(b, 5);
    // The third call's write is in the open batch behind it.
    hand_in(b, third.reply(), &Turn::Goes, &[set("z", &[], Value::Int(3), 3)]);
    want_judged(b, &[Verdict::Taken(version(7))], &[], "the third call's write")?;
    b.step(Input::Dropped { target: Some(2), tail: &[Entry { index: 3, term: 1, data: &e3 }] });
    let got: Vec<((u32, Said), Option<u32>)> =
        b.fx.answers.iter().map(|a| ((a.reply.link, said(a)), a.server)).collect();
    let wanted = [
        ((0, (4, 0, MOVED, None, None, false)), Some(2)),
        (hand_unknown(&second), None),
        (hand_unknown(&third), None),
        (call_said(&second, UNKNOWN), None),
        (call_said(&third, UNKNOWN), None),
    ];
    let what = "the plain write is `moved` with the target; the two writes, then the two calls, `unknown` with none";
    want(got == wanted, &format!("{what}: {got:?}"))?;
    let got = handed(b);
    want(got == [(1, 2), (2, 3)], &format!("`hands` names the two writes' answers, each with its number: {got:?}"))?;
    want(ended(b).is_empty(), "`ends` names no call: `unknown` has no value")?;
    let got = waiting_hands(b);
    let (link, write) = hand_done(&first, 4);
    want(got == [(link, write, 1)], &format!("the first call's write keeps waiting: {got:?}"))?;
    b.step(Input::Committed { index: 2 });
    let got = now_to(b);
    want(got.is_empty(), &format!("a commit that does not reach its entry sends nothing: {got:?}"))?;
    b.step(Input::Committed { index: 3 });
    let got = now_to(b);
    let what = "the commit that reaches it sends the write's answer, then the call's";
    want(got == [hand_done(&first, 4), call_said(&first, 0)], &format!("{what}: {got:?}"))?;
    want(handed(b) == [(0, 1)], "`hands` names the write's answer")?;
    let got = ended(b);
    want(got == [(1, bytes(&Value::Int(1)))], &format!("`ends` names the call's answer with its value: {got:?}"))?;
    hand_in(b, second.reply(), &Turn::Ended(Value::Int(2)), &[set("y", &[], Value::Int(4), 4)]);
    want_late(b, 1, 2, &[4], "a hand-in of the second call after the drop")?;
    want_up(b, &[], 1, "no take hands a call up after")?;
    // The log end is built again without the dropped records: number 4 of
    // stream 1 and the slot's sequences 5 and 6 are free.
    let new = called("d", 4);
    call(b, &new);
    want_call(b, 5, 4, "a new call's take record takes the sequence the dropped plain write had")?;
    hand_in(b, new.reply(), &Turn::Goes, &[set("y", &[], Value::Int(9), 1)]);
    let what = "its handed-in write takes the sequence the dropped handed-in write had";
    want_judged(b, &[Verdict::Taken(version(6))], &[], what)
}

/// E9, hand-ins at a loss (2.7, 2.8). A call's handed-in write is in an
/// entry appended and not committed, and another is in the open batch; a
/// second call, taken into the open batch, has ended and waits for its
/// take record. The loss answers the two writes `unknown`, in the order
/// judged, each named in `hands`; then the two calls `unknown`, in the
/// order taken, and `ends` names none, so the second call gets no value.
/// After a gain with the entry in its tail, the fold has put the own
/// stream's log-end mark at the folded record's number, which is its
/// sequence; a hand-in of the first call is late; and a new call's
/// handed-in write takes the slot's next sequence, past the folded
/// record's and the new take record's.
fn hand_loss_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let first = called("a", 1).copy(3);
    call(b, &first);
    let _ = seal_through(b, 2, 1, 3);
    want_up(b, &[first], 1, "the first call goes up")?;
    // Its first write is in entry 3, appended and not committed; its
    // second is in the open batch.
    hand_in(b, first.reply(), &Turn::Goes, &[set("x", &[], Value::Int(1), 1)]);
    want_judged(b, &[Verdict::Taken(version(2))], &[], "the first call's first write")?;
    let e3 = seal_open(b, 4);
    b.step(Input::Appended { index: 3, term: 1 });
    hand_in(b, first.reply(), &Turn::Goes, &[set("x", &[], Value::Int(2), 2)]);
    want_judged(b, &[Verdict::Taken(version(3))], &[], "the first call's second write")?;
    // A second call, taken into the open batch, ends and waits.
    let second = called("d", 2).copy(1);
    call(b, &second);
    want_call(b, 4, 2, "the second call's take")?;
    want_up(b, &[second], 1, "the second call goes up")?;
    hand_in(b, second.reply(), &Turn::Ended(Value::Int(5)), &[]);
    want(now(b).is_empty(), "the second call's end waits for its take record")?;
    b.step(Input::Lost);
    let got = now_to(b);
    let wanted = [hand_unknown(&first), hand_unknown(&first), call_said(&first, UNKNOWN), call_said(&second, UNKNOWN)];
    let what = "the loss answers the two writes `unknown`, in the order judged, then the two calls, in the order taken";
    want(got == wanted, &format!("{what}: {got:?}"))?;
    want(b.fx.answers.iter().all(|a| a.server.is_none()), "`unknown` names no server")?;
    let got = handed(b);
    want(got == [(0, 1), (1, 2)], &format!("`hands` names the two writes' answers: {got:?}"))?;
    want(ended(b).is_empty(), "`ends` names none: the second call gets no value")?;
    want(waiting(b).is_empty() && records(b) == 0, "nothing waits, and the open batch is empty")?;
    // The copy gains again, with entry 3 in its tail.
    gain_on(b, 2, &[(3, 1, &e3)]);
    let got = own_end(b);
    let what = "the fold put the own stream's log-end mark at the folded record's number, its sequence";
    want(got == (Some(2), vec![(2, 0, Some(version(2)))]), &format!("{what}: {got:?}"))?;
    hand_in(b, first.reply(), &Turn::Goes, &[set("x", &[], Value::Int(3), 3)]);
    want_late(b, 3, 1, &[3], "a hand-in of the first call, a call of an earlier term")?;
    // The second call's take record went with the loss, so number 2 of
    // stream 1 is free: a new call takes it, at the slot's next sequence.
    let new = called("n", 2);
    call(b, &new);
    want_call(b, 3, 2, "a new call's take record, past the folded record's sequence")?;
    want_up(b, &[new], 2, "the new call goes up in the new term")?;
    hand_in(b, new.reply(), &Turn::Goes, &[set("x", &[], Value::Int(4), 1)]);
    let got = stamps(b);
    let what = "its handed-in write takes the slot's next sequence, past the new take record's";
    want(got == [(Verdict::Taken(version(4)), Some(version(4)), 4)], &format!("{what}: {got:?}"))
}

/// The partition step D3's tables write to, as a step.
const P: Step<'static> = Step::Text("p");

/// A text partition of `p`'s slot that is not `p` (`same`), or one of the
/// other slot.
fn part_in(same: bool) -> Step<'static> {
    let names = ["q", "r", "s", "t", "u", "v", "w"];
    let found = names.into_iter().find(|n| (slot_of(n.as_bytes(), 1) == slot_of(b"p", 1)) == same);
    Step::Text(found.expect("a partition falls in each of the two slots"))
}

/// One ask from outside in step D3's tables: a whole-row set of 7 on the
/// row `x` of the partition `part`, or a call on its row `c`; in the
/// stream `stream`, with its number, the number before it and its copy.
/// Its reply token's link is 100 times its stream plus its copy, and its
/// ask number is its number: a table tells any two asks apart, and a copy
/// from the copy before, and no two calls share a link and an ask number
/// (SHAPES 10.2 field 2).
#[derive(Clone, Copy)]
struct Out<'a> {
    call: bool,
    stream: u64,
    number: u64,
    before: u64,
    copy: u64,
    part: Step<'a>,
}

/// Writer `stream`'s write to `part`, numbered `number` right after
/// `number - 1`.
fn wrote(stream: u64, number: u64, part: Step<'_>) -> Out<'_> {
    Out { call: false, stream, number, before: number - 1, copy: 0, part }
}

/// Writer `stream`'s call on `part`, numbered `number` right after
/// `number - 1`.
fn asked(stream: u64, number: u64, part: Step<'_>) -> Out<'_> {
    Out { call: true, ..wrote(stream, number, part) }
}

/// An answer in step D3's tables: its token's link, which names the
/// ask's stream and copy, and what it says.
type From = (u32, Said);

fn from(a: &Answer) -> From {
    (a.reply.link, said(a))
}

/// The answers the last step gave at once, each with its token's link.
fn now_from(b: &Bench) -> Vec<From> {
    b.fx.answers.iter().map(from).collect()
}

/// Every answer waiting, each with its token's link.
fn waiting_from(b: &Bench) -> Vec<From> {
    let mut out = Vec::new();
    b.g.waiting(&mut |a| out.push(from(&a)));
    out
}

impl Out<'_> {
    fn copy(self, copy: u64) -> Self {
        Out { copy, ..self }
    }

    fn before(self, before: u64) -> Self {
        Out { before, ..self }
    }

    fn reply(&self) -> Reply {
        let link = u32::try_from(100 * self.stream + self.copy).expect("a table's stream and copy are small");
        Reply { link, tag: 0, ask: self.number, session: self.stream }
    }

    /// The ask's answer by `code`, with no version: to its own token and
    /// copy number.
    fn said(&self, code: u8) -> From {
        (self.reply().link, (self.number, self.copy, code, None, None, false))
    }

    /// Done at the version of sequence `seq`.
    fn done(&self, seq: u64) -> From {
        (self.reply().link, done(self.number, self.copy, seq))
    }

    /// The answer to a write the call's handler handed in: done at the
    /// version of sequence `seq`, with the call's token and copy number 0.
    fn handed_done(&self, seq: u64) -> From {
        (self.reply().link, done(self.number, 0, seq))
    }

    /// Gives the ask through the door: a write by the asks' input, a call
    /// by its own.
    fn give(&self, b: &mut Bench) {
        let rows = [self.part, Step::Text(if self.call { "c" } else { "x" })];
        let (stream, number, floor, copy, before) = (self.stream, self.number, 0, self.copy, self.before);
        if self.call {
            let mut key = Vec::new();
            put_steps(&mut key, &rows);
            let rows = Reader::new(&key).steps().expect("a table's row key reads back");
            b.step(Input::Call(CallAsk { reply: self.reply(), stream, number, floor, copy, before, rows }));
            return;
        }
        let value = bytes(&Value::Int(7));
        let mut w = Vec::new();
        put_ask_write(&mut w, Type::Update, &rows, &[], None, Some(&value), Guard::None);
        let mut keys = Keys::new();
        let write = Reader::new(&w).ask_write(&mut keys).expect("a table's write reads back");
        let parts = AskParts { stream, number, floor, copy, before, count: 1, item: Item::Write(write) };
        b.step(Input::Asks(&[kernel::Ask { reply: self.reply(), parts }]));
    }
}

/// Gives `o` and wants it refused `retry` as the kernel's design fixes it
/// (2.5, "`retry` behind a live call"): the answer at once, code 142, to
/// the ask's own token and copy number, with no version and no server,
/// and named by neither `hands` nor `ends`; judged `Retry`, with no stamp,
/// its mark `mark`, the stream's as it stands; and nothing changed: the
/// whole log end, the open batch's records and the answers that wait are
/// what they were.
fn want_retry(b: &mut Bench, o: &Out<'_>, mark: u64, what: &str) -> Result<(), String> {
    let stood = (ends(b), records(b), waiting_from(b));
    o.give(b);
    let got = &b.fx.answers;
    let one = got.len() == 1 && got[0].reply == o.reply() && from(&got[0]) == o.said(RETRY) && got[0].server.is_none();
    let how = "`retry` at once, to the ask's own token and copy number, with no version and no server";
    want(one, &format!("{what}: {how}: {got:?}"))?;
    want(handed(b).is_empty() && ended(b).is_empty(), &format!("{what}: neither `hands` nor `ends` names it"))?;
    let got = stamps(b);
    let how = "judged `Retry`, with no stamp, the mark the stream's as it stands";
    want(got == [(Verdict::Retry, None, mark)], &format!("{what}: {how}: {got:?}"))?;
    let how = "no record, no mark moved, nothing kept for the number, and no answer more that waits";
    want((ends(b), records(b), waiting_from(b)) == stood, &format!("{what}: {how}"))
}

/// Gives `o` and wants it taken at the slot's sequence `seq`: a write
/// judged `Taken` with that version, a call judged `Call`; stamped with
/// it, the mark the ask's number, and no answer at once.
fn want_taken_at(b: &mut Bench, o: &Out<'_>, seq: u64, what: &str) -> Result<(), String> {
    o.give(b);
    let verdict = if o.call { Verdict::Call } else { Verdict::Taken(version(seq)) };
    let got = stamps(b);
    let how = format!("taken at sequence {seq}, the mark its number");
    want(got == [(verdict, Some(version(seq)), o.number)], &format!("{what}: {how}: {got:?}"))?;
    let got = now_from(b);
    want(got.is_empty(), &format!("{what}: no answer at once: {got:?}"))
}

/// A take, and `Ok` when it handed up exactly `calls`, in order, each with
/// its reply token and the term `term`.
fn want_up_out(b: &mut Bench, calls: &[Out<'_>], term: u64, what: &str) -> Result<(), String> {
    b.step(Input::Take);
    let got: Vec<(Reply, u64)> = b.fx.calls.iter().map(|c| (c.reply, c.term)).collect();
    let wanted: Vec<(Reply, u64)> = calls.iter().map(|c| (c.reply(), term)).collect();
    want(got == wanted, &format!("{what}: the take handed up {got:?}"))
}

/// The open batch sealed, appended as entry `index` of `term` and
/// committed: the answers the commit sent, and the batch, which the table
/// applies once it has read the commit's effects.
fn commit_from(b: &mut Bench, index: u64, term: u64) -> (Vec<From>, Vec<u8>) {
    let data = seal_open(b, index);
    b.step(Input::Appended { index, term });
    b.step(Input::Committed { index });
    (now_from(b), data)
}

/// E2 and E3, `retry` behind a live call: the rule (the kernel's design,
/// 2.5 step 4, `stream-numbers.16`). Writer 1 writes to `p`, number 1,
/// then calls on `p`, number 2, and the call is taken. Its write to `p`
/// numbered 3 is refused `retry`. So is its call on `p` numbered 3, and
/// no take hands that call up. A copy of the write is refused again, to
/// the copy's own token and copy number. Writer 2's write to `p` is
/// taken. A call on `p` in stream 9, which stands for a run's own stream,
/// a nested ask of the run (`stream-numbers.15`), is taken, and the next
/// take hands up the two calls taken, in the order taken. After the
/// commit of the first call's take record a copy of the write is refused
/// still. A hand-in of the first call that goes on, with a set of a row
/// of `p`, is taken in the own stream, and a copy of the write is refused
/// still. A hand-in with one more set ends the call, and the call's
/// answer waits for its records. The next copy of the write is now taken,
/// at the slot's next sequence, though the call's answer has not left;
/// and writer 1's call numbered 4 is taken. The commit sends the two
/// handed-in writes' answers, the write's, then the first call's with its
/// value. A loss answers `unknown` the two calls that still run, in the
/// order taken.
fn retry_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let first = wrote(1, 1, P);
    want_taken_at(b, &first, 1, "writer 1's write to `p`")?;
    let call = asked(1, 2, P);
    want_taken_at(b, &call, 2, "writer 1's call on `p`")?;
    let write = wrote(1, 3, P);
    want_retry(b, &write, 2, "writer 1's next write to `p`, behind its live call")?;
    want_retry(b, &asked(1, 3, P), 2, "writer 1's next call on `p`, behind its live call")?;
    want_retry(b, &write.copy(1), 2, "a copy of the write")?;
    let other = wrote(2, 1, P);
    want_taken_at(b, &other, 3, "writer 2's write to `p`")?;
    let nested = asked(9, 1, P);
    want_taken_at(b, &nested, 4, "a call on `p` in the run's own stream")?;
    want_up_out(b, &[call, nested], 1, "the two calls taken go up in the order taken, and the call refused does not")?;
    let (got, e2) = commit_from(b, 2, 1);
    want(got == [first.done(1), other.done(3)], &format!("the commit answers the two writes: {got:?}"))?;
    apply(b, 2, 1, &e2);
    want_retry(b, &write.copy(2), 2, "a copy of the write, after the take record's commit")?;
    // The first call's handler writes to a row of `p`, and goes on.
    hand_in(b, call.reply(), &Turn::Goes, &[set("h", &[], Value::Int(1), 1)]);
    let got = stamps(b);
    let what = "the handed-in write is taken in the own stream, at the slot's next sequence";
    want(got == [(Verdict::Taken(version(5)), Some(version(5)), 5)], &format!("{what}: {got:?}"))?;
    want_retry(b, &write.copy(3), 2, "a copy of the write, while the handler goes on")?;
    // One more write, and the handler ends: the call's answer waits for
    // its records, and the run is live no more.
    let value = Value::Text(String::from("fin"));
    hand_in(b, call.reply(), &Turn::Ended(value.clone()), &[set("i", &[], Value::Int(2), 2)]);
    let got = stamps(b);
    want(got == [(Verdict::Taken(version(6)), Some(version(6)), 6)], &format!("the handler's last write: {got:?}"))?;
    want(now_from(b).is_empty(), "the end answers nothing yet: the call's answer waits for its records")?;
    let taken = write.copy(4);
    want_taken_at(b, &taken, 7, "the next copy of the write, once the handler ended, though the call's answer waits")?;
    let next = asked(1, 4, P);
    want_taken_at(b, &next, 8, "writer 1's next call on `p`")?;
    let (got, e3) = commit_from(b, 3, 1);
    let wanted = [call.handed_done(5), call.handed_done(6), taken.done(7), call.said(0)];
    let what = "the commit sends the two handed-in writes' answers, the write's, then the first call's";
    want(got == wanted, &format!("{what}: {got:?}"))?;
    want(handed(b) == [(0, 1), (1, 2)], "`hands` names the two handed-in writes' answers")?;
    let got = ended(b);
    want(got == [(3, bytes(&value))], &format!("`ends` names the call's answer with its return value: {got:?}"))?;
    apply(b, 3, 1, &e3);
    b.step(Input::Lost);
    let got = now_from(b);
    let wanted = [nested.said(UNKNOWN), next.said(UNKNOWN)];
    want(got == wanted, &format!("a loss answers `unknown` the two calls that still run, in the order taken: {got:?}"))
}

/// E2, `retry` behind a live call: which asks are behind (2.5, point 2).
/// Writer 1 calls on `p`. Its write to `twin`, another partition of
/// `p`'s slot, right after the call's number, is taken: two partitions
/// that share a slot. Its write to `far`, a partition of the other slot,
/// numbered in that slot, is taken. Its write to `p` is refused. Its call
/// on `twin` is taken, so two of its runs are live in one slot, and its
/// writes to `twin` and to `p` are both refused. Writer 2's write to
/// `twin` is taken. Writer 3 calls on the partition whose step is the
/// text of the one byte 5. Its write to the partition whose step is the
/// number 5, the same payload and so the same slot, is taken, and its
/// write to the text's partition is refused: a step's tag is part of a
/// partition's name. A hand-in with no change ends the call on `twin`
/// while its take record has not committed, so its answer waits: writer
/// 1's write to `twin` is taken now, and its write to `p` is refused
/// still. A loss answers `unknown` the writes that waited, then the three
/// calls, ended or not, in the order taken.
fn retry_part_table(b: &mut Bench) -> Result<(), String> {
    let (twin, far) = (part_in(true), part_in(false));
    // The text of the one byte 5 and the number 5: one payload, so one
    // slot, which is `p`'s or the other. A sequence below is given for
    // each case.
    let (text, number) = (Step::Text("\u{5}"), Step::Number(5));
    let with_p = slot_of(&[5], 1) == slot_of(b"p", 1);
    let seq = |in_p: u64, in_far: u64| if with_p { in_p } else { in_far };
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let on_p = asked(1, 1, P);
    want_taken_at(b, &on_p, 1, "writer 1's call on `p`")?;
    let to_twin = wrote(1, 2, twin);
    want_taken_at(b, &to_twin, 2, "its write to another partition of the slot")?;
    let to_far = wrote(1, 1, far);
    want_taken_at(b, &to_far, 1, "its write to a partition of the other slot")?;
    want_retry(b, &wrote(1, 3, P), 2, "its write to `p`, behind its live call")?;
    let on_twin = asked(1, 3, twin);
    want_taken_at(b, &on_twin, 3, "its call on the other partition of the slot")?;
    want_retry(b, &wrote(1, 4, twin), 3, "its write to the second call's partition")?;
    want_retry(b, &wrote(1, 4, P), 3, "its write to the first call's partition")?;
    let second = wrote(2, 1, twin);
    want_taken_at(b, &second, 4, "writer 2's write to the second call's partition")?;
    let on_text = asked(3, 1, text);
    want_taken_at(b, &on_text, seq(5, 2), "writer 3's call on the text of the byte 5")?;
    let to_number = wrote(3, 2, number);
    want_taken_at(b, &to_number, seq(6, 3), "its write to the number 5: the same payload under another tag")?;
    want_retry(b, &wrote(3, 3, text), 2, "its write to the text of the byte 5")?;
    want_up_out(b, &[on_p, on_twin, on_text], 1, "the three calls go up")?;
    // The second call's handler ends with no change. Its take record has
    // not committed, so its answer waits; the run is live no more.
    hand_in(b, on_twin.reply(), &Turn::Ended(Value::Int(5)), &[]);
    want(now_from(b).is_empty() && stamps(b).is_empty(), "the end alone answers and judges nothing here")?;
    let after = wrote(1, 4, twin);
    want_taken_at(b, &after, seq(7, 5), "writer 1's write to the partition of the call that ended")?;
    want_retry(b, &wrote(1, 5, P), 4, "its write to `p`, whose call still runs")?;
    b.step(Input::Lost);
    let got = now_from(b);
    let wanted = [
        to_twin.said(UNKNOWN),
        to_far.said(UNKNOWN),
        second.said(UNKNOWN),
        to_number.said(UNKNOWN),
        after.said(UNKNOWN),
        on_p.said(UNKNOWN),
        on_twin.said(UNKNOWN),
        on_text.said(UNKNOWN),
    ];
    let what =
        "a loss answers `unknown` the writes that waited, then the three calls, ended or not, in the order taken";
    want(got == wanted, &format!("{what}: {got:?}"))
}

/// E5, `retry` and a dropped batch: the run gone at a drop. Writer 1's
/// call on `p` has its take record in an entry appended and not
/// committed. Writer 2's call on `p` has its take record in the batch
/// sealed after it. A write of each writer to `p`, right after its call's
/// number, is refused. The drop of that batch answers writer 2's call
/// `unknown`, and no ask that was refused: none waited. Writer 1's write,
/// sent again, is refused still: its call's take record was appended, so
/// the run stays, live. Writer 2's write, sent again with the number
/// before it chained past the hole the call left (`stream-numbers.14`),
/// is taken, at the sequence the dropped take record had: the log end
/// was built again, and the run left.
fn retry_drop_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let stays = asked(1, 1, P);
    want_taken_at(b, &stays, 1, "writer 1's call on `p`")?;
    let e2 = seal_open(b, 3);
    b.step(Input::Appended { index: 2, term: 1 });
    let gone = asked(2, 1, P);
    want_taken_at(b, &gone, 2, "writer 2's call on `p`")?;
    let (w1, w2) = (wrote(1, 2, P), wrote(2, 2, P));
    want_retry(b, &w1, 1, "writer 1's write behind its call")?;
    want_retry(b, &w2, 1, "writer 2's write behind its call")?;
    let _ = seal_open(b, 4);
    b.step(Input::Dropped { target: Some(2), tail: &[Entry { index: 2, term: 1, data: &e2 }] });
    let got = now_from(b);
    let what = "the drop answers writer 2's call `unknown`, and no ask that was refused";
    want(got == [gone.said(UNKNOWN)], &format!("{what}: {got:?}"))?;
    want(b.fx.answers.iter().all(|a| a.server.is_none()), "`unknown` names no server")?;
    want_retry(
        b,
        &w1.copy(1),
        1,
        "writer 1's write, sent again: its call's take record was appended, so the run stays",
    )?;
    let what = "writer 2's write, sent again past the hole its call left, at the sequence the dropped take record had";
    want_taken_at(b, &w2.copy(1).before(0), 2, what)?;
    want_up_out(b, &[stays], 1, "the call that stays goes up, alone")
}

/// E9, `retry` and a loss: the run gone at a loss, and the term. Writer
/// 1's call on `p` has its take record in an entry appended and not
/// committed, and its write right after is refused. The loss answers the
/// call `unknown`. The copy gains again with that entry in its tail: the
/// fold puts the call's number at the mark and makes no run. The write,
/// sent again, is taken, though the take record has not committed in the
/// new term and no end ever came: a run is live only in the term that
/// took it. Writer 1's next call on `p` is taken in the new term, and its
/// write after that is refused: the rule holds there. A loss answers the
/// write `unknown`, then the new call.
fn retry_loss_table(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let call = asked(1, 1, P);
    want_taken_at(b, &call, 1, "writer 1's call on `p`")?;
    let e2 = seal_open(b, 3);
    b.step(Input::Appended { index: 2, term: 1 });
    let write = wrote(1, 2, P);
    want_retry(b, &write, 1, "its write behind the call")?;
    b.step(Input::Lost);
    let got = now_from(b);
    want(got == [call.said(UNKNOWN)], &format!("the loss answers the call `unknown`, and nothing else: {got:?}"))?;
    gain_on(b, 2, &[(2, 1, &e2)]);
    want(end_mark(b) == Some(1), "the gain folded the take record: the mark is the call's number")?;
    want_up_out(b, &[], 2, "the gain makes no run: the take after it hands up nothing")?;
    let again = write.copy(1);
    let what = "the write, sent again in the new term: no run is live there, though the take record has not committed";
    want_taken_at(b, &again, 2, what)?;
    let next = asked(1, 3, P);
    want_taken_at(b, &next, 3, "writer 1's next call on `p`, in the new term")?;
    want_retry(b, &wrote(1, 4, P), 3, "its write behind the new term's call")?;
    b.step(Input::Lost);
    let got = now_from(b);
    let wanted = [again.said(UNKNOWN), next.said(UNKNOWN)];
    want(got == wanted, &format!("a loss answers the write `unknown`, then the new call: {got:?}"))
}

/// The other of the world's two slots from partition `p`'s: a bare mark's
/// output slot that no row here takes, so its sequence counts bare marks.
fn q_slot() -> u16 {
    u16::try_from(p_slot() ^ 1).unwrap_or_default()
}

/// Stream `stream`'s mark in `slot`, applied or at the log end: none while
/// that layer has not noted it.
fn mark_in(b: &Bench, slot: u32, stream: u64, applied: bool) -> Option<u64> {
    let mut found = None;
    let mut see = |s: u32, st: u64, mark: u64| {
        if (s, st) == (slot, stream) {
            found = Some(mark);
        }
    };
    if applied {
        b.g.table(&mut |t| {
            if let TableItem::Mark { slot: s, stream: st, mark } = t {
                see(s, st, mark);
            }
        });
    } else {
        b.g.log_end(&b.chunks, &mut |e| {
            if let EndItem::Mark { slot: s, stream: st, mark } = e {
                see(s, st, mark);
            }
        });
    }
    found
}

/// Slot `slot`'s sequence, applied or at the log end.
fn seq_in(b: &Bench, slot: u32, applied: bool) -> Option<u64> {
    let mut found = None;
    if applied {
        b.g.table(&mut |t| {
            if let TableItem::Seq { slot: s, seq } = t {
                if s == slot {
                    found = Some(seq);
                }
            }
        });
    } else {
        b.g.log_end(&b.chunks, &mut |e| {
            if let EndItem::Seq { slot: s, seq } = e {
                if s == slot {
                    found = Some(seq);
                }
            }
        });
    }
    found
}

/// One record of the open batch, as a table reads it: its kind byte, its
/// record kind, its stream and number, and a bare mark's slot.
type Put = (u8, u8, u64, u64, Option<u16>);

/// The open batch's records, each read strictly.
fn open_records(b: &Bench, what: &str) -> Result<Vec<Put>, String> {
    let (bytes, count) = b.g.open();
    let mut r = Reader::new(bytes);
    let mut keys = Keys::new();
    let mut out = Vec::new();
    for _ in 0..count {
        let rec = r.record(&mut keys).map_err(|why| format!("{what}: a record does not read: {why:?}"))?;
        let mut head = Reader::new(rec.bytes);
        let _ = head.varint();
        let kind = head.u8().unwrap_or_default();
        let (numbers, slot) = match rec.body {
            Body::Change { numbers, .. } | Body::Outcome { numbers, .. } => (numbers, None),
            Body::Mark { numbers, slot } => (numbers, Some(slot)),
            Body::Skipped { .. } => return Err(format!("{what}: a record of a kind a reader skips")),
        };
        out.push((kind, (kind >> 2) & 0b111, numbers.stream, numbers.number, slot));
    }
    Ok(out)
}

/// The deriver's marks of name part `h`, as `marks` gives them: each
/// stream's slot, the stream and its mark.
fn marks(b: &Bench, h: u64) -> Vec<(u16, u64, u64)> {
    let mut out = Vec::new();
    b.g.marks(h, &mut |slot, stream, mark| out.push((slot, stream, mark)));
    out
}

/// A bare mark's answer: done, with no version.
fn mark_done(number: u64, copy: u64) -> Said {
    (number, copy, 0, None, None, false)
}

/// KM1 (the deriver's design, 5.4): a marked write above the mark is
/// judged as any write (stage M's M2). Its record carries bit 6 and the
/// reader's stream; the mark rises at the log end, then at the apply,
/// and a follower's apply of the same bytes raises its own. A marked
/// remove of a row not there is logged as any remove of nothing
/// (`judged-writes.4`), an outcome record with bit 6 that raises the mark,
/// done at the commit with the row's version as it stands, and a copy
/// after the commit gets that answer at once.
fn mark_write(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    let (p, n) = (p_slot(), 3 * 256);
    judge(b, &[marked("x", Value::Int(1), n, 0)]);
    want_judged(b, &[Verdict::Taken(version(1))], &[], "a marked write is taken")?;
    let got = open_records(b, "the open batch")?;
    let what = format!("one change record, bit 6 set, the reader's stream and mark: {got:?}");
    want(got == [(HAS_MARK, 0, deriver(7), n, None)], &what)?;
    want(mark_in(b, p, deriver(7), false) == Some(n), "the mark at the log end")?;
    // A marked remove of a row never there: a record with no change.
    let n2 = 4 * 256;
    let nothing = Ask { stream: deriver(7), marked: true, before: n, ..remove("y", &[], n2) };
    judge(b, core::slice::from_ref(&nothing));
    want_judged(b, &[Verdict::Nothing(Version::ZERO)], &[], "a marked remove of a row not there")?;
    let got = open_records(b, "the open batch")?;
    let what = format!("a second record, an outcome with bit 6, the reader's stream and number: {got:?}");
    let outcome = (HAS_MARK | (KIND_OUTCOME << 2), KIND_OUTCOME, deriver(7), n2, None);
    want(got.len() == 2 && got.get(1) == Some(&outcome), &what)?;
    want(mark_in(b, p, deriver(7), false) == Some(n2), "the remove raised the mark at the log end")?;
    want(end_row(b, "y").is_none(), "and made no row")?;
    let what = "both answers wait for the commit, the remove's with the version as it stands";
    want(waiting(b) == [done(n, 0, 1), done(n2, 0, 0)], what)?;
    want(mark_in(b, p, deriver(7), true).is_none(), "no applied mark before the apply")?;
    let (sent, data) = seal_through(b, 2, 1, 1);
    want(sent == [done(n, 0, 1), done(n2, 0, 0)], &format!("the commit sends both done: {sent:?}"))?;
    want(mark_in(b, p, deriver(7), true) == Some(n2), "the applied mark after the apply")?;
    apply(&mut f, 2, 1, &data);
    want(mark_in(&f, p, deriver(7), true) == Some(n2), "a follower's applied mark from the same bytes")?;
    want(table_of(&f) == table_of(b) && rows_of(&f) == rows_of(b), "the follower's tables and rows are the leader's")?;
    judge(b, &[nothing.copy(1)]);
    want_judged(b, &[Verdict::Repeat], &[done(n2, 1, 0)], "a copy after the commit gets its kept answer at once")?;
    want(records(b) == 0, "no record for a copy")
}

/// KM2: a copy of a marked write at or below the mark is a repeat, never
/// judged again: its kept answer, done with its record's version, or,
/// once the reader's floor passes it, `skipped`; no record either way.
fn mark_repeat(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let (n1, n2, n3) = (3 * 256, 5 * 256, 7 * 256);
    judge(b, &[marked("x", Value::Int(1), n1, 0), marked("y", Value::Int(2), n2, n1)]);
    let (sent, _) = seal_through(b, 2, 1, 1);
    want(sent == [done(n1, 0, 1), done(n2, 0, 2)], &format!("both taken: {sent:?}"))?;
    judge(b, &[marked("y", Value::Int(2), n2, n1).copy(1)]);
    want_judged(b, &[Verdict::Repeat], &[done(n2, 1, 2)], "a copy at the mark gets its kept answer")?;
    judge(b, &[marked("z", Value::Int(3), n3, n2).floor(n2)]);
    want_judged(b, &[Verdict::Taken(version(3))], &[], "a write whose floor passes the first")?;
    judge(b, &[marked("x", Value::Int(1), n1, 0).copy(1)]);
    let skipped = (n1, 1, 0, None, None, true);
    want(verdicts(b) == [Verdict::Repeat], "a copy below the floor is a repeat")?;
    want_waiting(b, &[skipped], "below the floor its answer is `skipped`, resting on the open batch")?;
    want(records(b) == 1, "no record for a repeat")?;
    want(mark_in(b, p_slot(), deriver(7), false) == Some(n3), "the mark stays at the newest number")
}

/// KM3 (`srchi-marks.6`, by V5-49 item 5): a deriver's marked write
/// refused on the row is logged on its first send too, an outcome record
/// with bit 6 that raises the mark, so its answer waits for the commit; an
/// unmarked write's first-send refusal beside it is still left out. A copy
/// before the commit waits on the kept refusal, one after it gets the
/// refusal at once, and once the reader's floor passes it, `skipped`. A
/// follower's apply of the same bytes gives the leader's tables, and a
/// resend is logged as before.
fn mark_refused(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    let p = p_slot();
    let (n1, n2, n3, n4, n5) = (3 * 256, 4 * 256, 4 * 256 + 1, 5 * 256, 6 * 256);
    let refusal = HAS_MARK | (KIND_OUTCOME << 2);
    judge(b, &[marked("x", Value::Int(1), n1, 0)]);
    let (_, e2) = seal_through(b, 2, 1, 1);
    // A stale guard and a field write to a row not there, each first sent.
    let stale = marked("x", Value::Int(2), n2, n1).guard(0);
    let absent = Ask { path: &["a"], ..marked("y", Value::Int(3), n3, n2) };
    judge(b, core::slice::from_ref(&stale));
    want_judged(b, &[Verdict::Conflict(version(1))], &[], "a marked write's stale guard, first sent")?;
    let got = open_records(b, "the open batch")?;
    let what = format!("one refusal record, bit 6 set, the reader's stream and number: {got:?}");
    want(got == [(refusal, KIND_OUTCOME, deriver(7), n2, None)], &what)?;
    want(mark_in(b, p, deriver(7), false) == Some(n2), "the refusal raised the mark at the log end")?;
    let conflict = |copy: u64| (n2, copy, CONFLICT, None, Some(1), false);
    want(waiting(b) == [conflict(0)], "its answer waits for its record's commit")?;
    judge(b, core::slice::from_ref(&absent));
    let what = "a marked field write to a row not there, first sent";
    want_judged(b, &[Verdict::Refused(ABSENT_ROW)], &[], what)?;
    let got = open_records(b, "the open batch")?;
    let what = format!("a second refusal record: {got:?}");
    want(got.get(1) == Some(&(refusal, KIND_OUTCOME, deriver(7), n3, None)), &what)?;
    want(mark_in(b, p, deriver(7), false) == Some(n3) && end_row(b, "y").is_none(), "the mark raised, no row")?;
    let absent_row = |copy: u64| (n3, copy, ABSENT_ROW, None, None, false);
    // An unmarked write's stale guard, first sent, is still left out.
    judge(b, &[set("x", &[], Value::Int(9), 1).guard(0)]);
    want_judged(b, &[Verdict::Conflict(version(1))], &[], "an unmarked write's stale guard, first sent")?;
    want(records(b) == 2 && end_mark(b).is_none(), "it is left out of the log, with no mark on its stream")?;
    judge(b, &[stale.clone().copy(1)]);
    want_judged(b, &[Verdict::Repeat], &[], "a copy of the refused write before the commit")?;
    want(records(b) == 2, "a copy puts no record")?;
    let plain = (1, 0, CONFLICT, None, Some(1), false);
    let before = waiting(b);
    let what = format!("every answer waits, in the order judged: {before:?}");
    want(before == [conflict(0), absent_row(0), plain, conflict(1)], &what)?;
    let (sent, e3) = seal_through(b, 3, 1, 2);
    want(sent == before, &format!("the commit sends them in that order: {sent:?}"))?;
    want(mark_in(b, p, deriver(7), true) == Some(n3), "the applied mark is the second refusal's")?;
    let kept: Vec<(u64, u8, Option<u64>)> = table_of(b)
        .iter()
        .filter_map(|t| match t {
            TableItem::Kept { stream, number, code, current, .. } if *stream == deriver(7) => {
                Some((*number, *code, current.map(|v| v.seq())))
            }
            _ => None,
        })
        .collect();
    let what = format!("the applied kept answers: the write's, then both refusals: {kept:?}");
    want(kept == [(n1, 0, None), (n2, CONFLICT, Some(1)), (n3, ABSENT_ROW, None)], &what)?;
    want_rows(b, &[("x", 1, Value::Int(1))], "the refusals change no row")?;
    apply(&mut f, 2, 1, &e2);
    apply(&mut f, 3, 1, &e3);
    want(table_of(&f) == table_of(b) && rows_of(&f) == rows_of(b), "the follower's tables and rows are the leader's")?;
    // After the commit, a copy gets the kept refusal at once.
    judge(b, &[stale.clone().copy(2), absent.clone().copy(1)]);
    let what = "copies after the commit get the kept refusals at once";
    want_judged(b, &[Verdict::Repeat, Verdict::Repeat], &[conflict(2), absent_row(1)], what)?;
    want(records(b) == 0, "no record for a copy")?;
    judge(b, &[marked("z", Value::Int(4), n4, n3).floor(n3)]);
    want_judged(b, &[Verdict::Taken(version(4))], &[], "a write whose floor passes the first refusal")?;
    judge(b, &[stale.copy(3), absent.copy(2)]);
    let what = "below the floor the first is `skipped`; the second is still kept";
    want_judged(b, &[Verdict::Repeat, Verdict::Repeat], &[absent_row(2)], what)?;
    want_waiting(b, &[(n2, 3, 0, None, None, true)], "`skipped` rests on the open batch")?;
    // A resend whose first send never came is logged, as before.
    judge(b, &[marked("x", Value::Int(5), n5, n4).guard(0).copy(1)]);
    want_judged(b, &[Verdict::Conflict(version(1))], &[], "a resend's stale guard")?;
    want(records(b) == 2 && mark_in(b, p, deriver(7), false) == Some(n5), "a resend's refusal is logged")?;
    want_waiting(b, &[(n5, 1, CONFLICT, None, Some(1), false)], "and its answer waits for the commit")
}

/// KM4: a bare mark (`srchi-marks.12`) is a record of its own, kind 2 with
/// bit 6, its slot and its numbers, and no key. A number before above its
/// mark is `gap`; a copy waits on its kept answer, done with no version,
/// and once the floor passes it is `skipped`. Its apply, from tail rows
/// or from bytes, raises its slot's sequence and its mark and makes no
/// notice. A slot the group does not have is left out, with no stream.
/// A bare mark takes its own slot's sequence, slot 1's as well as slot
/// 0's, and in a step among keyed writes it leaves each write its own key.
fn mark_bare(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    let (q, n, n2) = (q_slot(), 3 * 256 + 255, 4 * 256 + 255);
    let qs = u32::from(q);
    judge(b, &[bare(q, n, 0)]);
    want_judged(b, &[Verdict::Taken(version(1))], &[], "a bare mark is taken")?;
    let got = open_records(b, "the open batch")?;
    let what = format!("one record of kind 2, bit 6, its slot and numbers: {got:?}");
    want(got == [(HAS_MARK | (2 << 2), 2, deriver(7), n, Some(q))], &what)?;
    want(mark_in(b, qs, deriver(7), false) == Some(n), "its mark at the log end")?;
    want(seq_in(b, qs, false) == Some(1), "its slot's sequence at the log end")?;
    judge(b, &[bare(q, n2, n + 1)]);
    let what = "a number before above the mark";
    want_judged(b, &[Verdict::Gap], &[(n2, 0, GAP, None, None, false)], what)?;
    judge(b, &[bare(q, n, 0).copy(1)]);
    want_judged(b, &[Verdict::Repeat], &[], "a copy before the commit waits")?;
    want(waiting(b) == [mark_done(n, 0), mark_done(n, 1)], "both wait on the record's commit")?;
    let notices = b.g.window().len();
    let (sent, data) = seal_through(b, 2, 1, 1);
    want(sent == [mark_done(n, 0), mark_done(n, 1)], &format!("the commit sends both, done: {sent:?}"))?;
    want(b.fx.made == 0 && b.g.window().len() == notices, "no notice at its apply from tail rows")?;
    want(b.g.tally().from_parts == 1, "the leader's own entry applies from its tail rows")?;
    want(mark_in(b, qs, deriver(7), true) == Some(n), "its applied mark")?;
    want(seq_in(b, qs, true) == Some(1), "its slot's applied sequence")?;
    apply(&mut f, 2, 1, &data);
    want(f.fx.made == 0 && f.g.window().is_empty(), "no notice at its apply from bytes")?;
    want(mark_in(&f, qs, deriver(7), true) == Some(n), "a follower's applied mark")?;
    want(table_of(&f) == table_of(b), "the follower's tables are the leader's")?;
    judge(b, &[bare(q, n2, n).floor(n + 1)]);
    want_judged(b, &[Verdict::Taken(version(2))], &[], "a bare mark whose floor passes the first")?;
    judge(b, &[bare(q, n, 0).copy(2)]);
    want_waiting(b, &[(n, 2, 0, None, None, true)], "a copy below the floor is `skipped`")?;
    let past = u16::try_from(SLOTS).unwrap_or(u16::MAX);
    judge(b, &[bare(past, 5 * 256 + 255, n2)]);
    let left = (5 * 256 + 255, 0, LEFT_OUT, None, None, false);
    want_judged(b, &[Verdict::Refused(LEFT_OUT)], &[left], "a slot past the group's count is left out")?;
    let streams = marks(b, NAME);
    want(streams.iter().all(|m| m.0 != past), &format!("no stream made for it: {streams:?}"))?;
    want(records(b) == 1, "one record open: the second bare mark")?;
    // A bare mark to slot 1, after a plain write there, takes slot 1's
    // next sequence; slot 0's stays.
    let (p, np) = (p_slot(), 3 * 256 + 255);
    let ps = u16::try_from(p).unwrap_or_default();
    judge(b, &[set("w", &[], Value::Int(1), 1)]);
    want_judged(b, &[Verdict::Taken(version(1))], &[], "a plain write to slot 1")?;
    judge(b, &[bare(ps, np, 0)]);
    want_judged(b, &[Verdict::Taken(version(2))], &[], "a bare mark to slot 1 takes slot 1's sequence")?;
    let what = "slot 1's sequence rose, slot 0's did not";
    want(seq_in(b, p, false) == Some(2) && seq_in(b, qs, false) == Some(2), what)?;
    want(mark_in(b, p, deriver(7), false) == Some(np), "its mark in slot 1 at the log end")?;
    let (sent, e3) = seal_through(b, 3, 1, 2);
    let last = [done(1, 0, 1), mark_done(np, 0)];
    want(sent.ends_with(&last), &format!("the commit sends both done: {sent:?}"))?;
    want(seq_in(b, p, true) == Some(2) && seq_in(b, qs, true) == Some(2), "the applied sequences of both slots")?;
    want(mark_in(b, p, deriver(7), true) == Some(np), "the applied mark in slot 1")?;
    // One step: a write to a new key, a bare mark, and a field write to
    // the key guarded by the first write's version.
    let nq = 5 * 256 + 255;
    let step = [set("v", &[], obj(&[("a", 1)]), 2), bare(q, nq, n2), set("v", &["a"], Value::Int(2), 3).guard(3)];
    judge(b, &step);
    let what = "a write, a bare mark, and a guarded field write to the same key";
    want_judged(b, &[Verdict::Taken(version(3)), Verdict::Taken(version(3)), Verdict::Taken(version(4))], &[], what)?;
    let (sent, e4) = seal_through(b, 4, 1, 3);
    let what = format!("the commit sends each done, in order: {sent:?}");
    want(sent == [done(2, 0, 3), mark_done(nq, 0), done(3, 0, 4)], &what)?;
    want(seq_in(b, p, true) == Some(4) && seq_in(b, qs, true) == Some(3), "the applied sequences after the step")?;
    want_rows(b, &[("v", 4, obj(&[("a", 2)])), ("w", 1, Value::Int(1))], "the rows after the step")?;
    apply(&mut f, 3, 1, &e3);
    apply(&mut f, 4, 1, &e4);
    want(table_of(&f) == table_of(b) && rows_of(&f) == rows_of(b), "the follower's tables and rows are the leader's")
}

/// The body of an `ASK` with `stream` and one write, marked or not, read
/// strictly as the shell reads a client's (SHAPES 7.5).
fn read_ask(stream: u64, mark: bool) -> Result<(), wire::Refused> {
    let mut m = Vec::new();
    let head = AskHead {
        ask: 1,
        kind: AskKind::Write,
        resource: [0; 16],
        check: None,
        stream,
        number: 1,
        floor: 0,
        copy: 0,
        time_left: 0,
        before: 0,
        stage: 0,
        path: NO_PATH,
        count: 1,
        call_id: 1,
    };
    let at = begin_ask(&mut m, &head);
    let put = if mark { put_ask_marked_write } else { put_ask_write };
    put(&mut m, Type::Remove, &steps(&["p", "x"]), &[], None, None, Guard::None);
    wire::frame::end_message(&mut m, at, 0)?;
    let (flags, body) = (m.get(1).copied().unwrap_or_default(), m.get(6..).unwrap_or_default());
    wire::ask::ask(flags, body, &mut Keys::new()).map(|_| ())
}

/// KM5: what slice 1 leaves out leaves no mark: a marked write with a
/// `lock` guard is left out and the same number with a version guard is
/// then taken; an ask of two items is left out. Bit 6 without bit 63, or
/// bit 63 without bit 6, is refused `BadMark` by the whole ask's read, and
/// left out at the judge, which may be given parts no such read checked.
fn mark_left_out(b: &mut Bench) -> Result<(), String> {
    gain(b, 1);
    apply(b, 1, 1, &[]);
    let n = 3 * 256;
    let left = |n: u64| [(n, 0, LEFT_OUT, None, None, false)];
    judge(b, &[marked("x", Value::Int(1), n, 0).lock()]);
    want_judged(b, &[Verdict::Refused(LEFT_OUT)], &left(n), "a `lock` guard is left out")?;
    want(mark_in(b, p_slot(), deriver(7), false).is_none(), "and raises no mark")?;
    judge(b, &[marked("x", Value::Int(1), n, 0).guard(0)]);
    want_judged(b, &[Verdict::Taken(version(1))], &[], "the same number with a version guard is taken")?;
    judge(b, &[marked("y", Value::Int(2), n + 256, n).count(2)]);
    want_judged(b, &[Verdict::Refused(LEFT_OUT)], &left(n + 256), "a count of 2 is left out")?;
    let read = [read_ask(1, true), read_ask(deriver(7), false), read_ask(deriver(7), true), read_ask(1, false)];
    let bad = Err(wire::Refused::BadMark);
    let what = format!("the read refuses a bit 6 that does not match bit 63: {read:?}");
    want(read == [bad, bad, Ok(()), Ok(())], &what)?;
    judge(b, &[set("z", &[], Value::Int(3), 1).marked(true)]);
    want_judged(b, &[Verdict::Refused(LEFT_OUT)], &left(1), "bit 6 on a plain stream is left out")?;
    judge(b, &[marked("z", Value::Int(3), n + 256, n).marked(false)]);
    want_judged(b, &[Verdict::Refused(LEFT_OUT)], &left(n + 256), "bit 63 with no bit 6 is left out")?;
    want(records(b) == 1, "one record: the write taken")?;
    want(mark_in(b, p_slot(), deriver(7), false) == Some(n), "the mark is the taken write's")
}

/// KM6: `marks` (call 6, `srchi-marks.14`) gives the deriver reader's
/// streams of one name part, each with its applied mark, never the log
/// end's: a stream of another name part and a plain stream are not given,
/// nor a stream whose records are all in the tail, and a name part with no
/// stream gives nothing. Since stage M's review a stream is given only at
/// a mark above 0, so the streams the leader's judge made for a marked
/// write left out and for a `gap` are not given either: the leader gives
/// what a follower of the same log gives.
fn marks_of(b: &mut Bench) -> Result<(), String> {
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    let (p, q) = (u16::try_from(p_slot()).unwrap_or_default(), q_slot());
    let other = MARK_STREAM | ((NAME + 1) << 12) | 7;
    let (n, m) = (3 * 256, 4 * 256 + 255);
    judge(
        b,
        &[
            marked("x", Value::Int(1), n, 0),
            bare(q, m, 0).stream(deriver(9)),
            marked("y", Value::Int(2), n, 0).stream(other),
            set("w", &[], Value::Int(3), 1).stream(NAME << 12),
        ],
    );
    let (sent, data) = seal_through(b, 2, 1, 1);
    want(sent.len() == 4, &format!("all four taken: {sent:?}"))?;
    apply(&mut f, 2, 1, &data);
    let mut got = marks(b, NAME);
    got.sort_unstable();
    let mut wanted = vec![(p, deriver(7), n), (q, deriver(9), m)];
    wanted.sort_unstable();
    want(got == wanted, &format!("the name part's two streams, with their marks: {got:?}"))?;
    judge(b, &[marked("x", Value::Int(4), 6 * 256, n), marked("z", Value::Int(5), 7 * 256, 0).stream(deriver(11))]);
    let mut got = marks(b, NAME);
    got.sort_unstable();
    want(got == wanted, &format!("marks in the tail are not given, nor a stream there alone: {got:?}"))?;
    let (left, gapped) = (8 * 256, 9 * 256);
    judge(
        b,
        &[
            marked("v", Value::Int(6), left, 0).stream(deriver(12)).count(2),
            marked("u", Value::Int(7), gapped, left).stream(deriver(13)),
        ],
    );
    let at_once = [(left, 0, LEFT_OUT, None, None, false), (gapped, 0, GAP, None, None, false)];
    want(now(b) == at_once, &format!("a marked write left out, and a gap: {:?}", now(b)))?;
    let mut got = marks(b, NAME);
    got.sort_unstable();
    want(got == wanted, &format!("the streams the judge made for them are not given: {got:?}"))?;
    let mut follower = marks(&f, NAME);
    follower.sort_unstable();
    want(follower == got, &format!("a follower of the same log gives the same: {follower:?}"))?;
    let got = marks(b, NAME + 2);
    want(got.is_empty(), &format!("a name part with no stream gives nothing: {got:?}"))
}

/// KM7: a deriver's records through a change of leader. A marked write and
/// a bare mark in a tail lost with its leader are taken again by the next
/// leader, whose marks are the applied ones; folded at a gain from a kept
/// tail, their copies are repeats. A drop after an appended batch that
/// holds a bare mark folds it again: the next batch starts past it, and
/// the appended entry applies from the rows the fold gave.
fn mark_new_leader(b: &mut Bench) -> Result<(), String> {
    let (q, n, m) = (q_slot(), 3 * 256, 3 * 256 + 255);
    let asks = [marked("x", Value::Int(1), n, 0), bare(q, m, 0)];
    let again: Vec<Ask<'_>> = asks.iter().map(|a| a.clone().copy(1)).collect();
    // A lost tail: the next leader takes both again.
    let mut f = Bench::new();
    gain(b, 1);
    for g in [&mut *b, &mut f] {
        apply(g, 1, 1, &[]);
    }
    judge(b, &asks);
    let _ = seal_open(b, 1);
    b.step(Input::Appended { index: 2, term: 1 });
    b.step(Input::Lost);
    want(mark_in(b, p_slot(), deriver(7), false).is_none(), "a loss sets the mark back to the applied layer")?;
    gain_on(&mut f, 2, &[(2, 2, &[])]);
    judge(&mut f, &again);
    let taken = [Verdict::Taken(version(1)), Verdict::Taken(version(1))];
    want_judged(&f, &taken, &[], "the next leader takes both again")?;
    // A kept tail folded at a gain: their copies are repeats.
    let mut old = Bench::new();
    let mut g = Bench::new();
    gain(&mut old, 1);
    for c in [&mut old, &mut g] {
        apply(c, 1, 1, &[]);
    }
    judge(&mut old, &asks);
    let e2 = seal_open(&mut old, 1);
    old.step(Input::Appended { index: 2, term: 1 });
    gain_on(&mut g, 2, &[(2, 1, &e2), (3, 2, &[])]);
    want(ends(&g) == ends(&old), &format!("the gain built the old leader's log end: {:?}", ends(&g)))?;
    judge(&mut g, &again);
    want_judged(&g, &[Verdict::Repeat, Verdict::Repeat], &[], "folded, their copies are repeats")?;
    g.step(Input::Committed { index: 3 });
    let sent = now(&g);
    want(sent == [done(n, 1, 1), mark_done(m, 1)], &format!("the commit sends their kept answers: {sent:?}"))?;
    apply(&mut g, 2, 1, &e2);
    apply(&mut g, 3, 2, &[]);
    let (gm, gq) = (mark_in(&g, p_slot(), deriver(7), true), mark_in(&g, u32::from(q), deriver(7), true));
    want(gm == Some(n) && gq == Some(m), &format!("both applied marks: {gm:?} {gq:?}"))?;
    // A drop after a batch holding a bare mark was appended.
    let mut d = Bench::new();
    gain(&mut d, 1);
    apply(&mut d, 1, 1, &[]);
    judge(&mut d, &[bare(q, m, 0)]);
    let e2 = seal_open(&mut d, 1);
    d.step(Input::Appended { index: 2, term: 1 });
    judge(&mut d, &[set("y", &[], Value::Int(2), 1)]);
    let _ = seal_open(&mut d, 2);
    d.step(Input::Dropped { target: None, tail: &[Entry { index: 2, term: 1, data: &e2 }] });
    judge(&mut d, &[set("y", &[], Value::Int(2), 1), bare(q, m + 256, m)]);
    let e3 = seal_open(&mut d, 3);
    let (base, ..) = sealed_parts(&e3, "the batch after the drop")?;
    want(base == 2, &format!("the next batch starts past the bare mark: offset {base}"))?;
    d.step(Input::Appended { index: 3, term: 1 });
    d.step(Input::Committed { index: 3 });
    apply(&mut d, 2, 1, &e2);
    apply(&mut d, 3, 1, &e3);
    want(d.g.tally().from_parts == 2, "both entries apply from tail rows, the fold's and the judge's")?;
    let mut h = Bench::new();
    for (i, t, data) in [(1, 1, &[][..]), (2, 1, &e2), (3, 1, &e3)] {
        apply(&mut h, i, t, data);
    }
    want(table_of(&d) == table_of(&h) && rows_of(&d) == rows_of(&h), "a follower's tables and rows")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_table_passes_with_every_rule_on() {
        for t in &TABLES {
            assert_eq!(run(t, None), Ok(()), "table {} ({})", t.name, t.event);
        }
    }

    #[test]
    fn each_table_names_one_event_of_the_page() {
        let events = ["E2", "E3", "E4", "E5", "E6", "E7", "E8", "E9", "E10", "E11", "E12", "E13"];
        // The deriver's design's kernel rows (its 5.4), named apart from
        // the leader-path page's planted mistakes M1 to M7.
        let events = [&events[..], &["KM1", "KM2", "KM3", "KM4", "KM5", "KM6", "KM7"]].concat();
        for (k, t) in TABLES.iter().enumerate() {
            assert!(events.contains(&t.event), "table {} names {}", t.name, t.event);
            assert!(TABLES[..k].iter().all(|o| o.name != t.name), "two tables are named {}", t.name);
        }
    }

    #[test]
    fn a_table_that_sees_a_wrong_fact_fails() {
        // A table that wants a fact the group does not hold reports it, so
        // a rule switched off can be seen by a table that holds it.
        fn wrong(b: &mut Bench) -> Result<(), String> {
            want(b.g.applied() == 1, "a new copy has applied entry 1")
        }
        let t = Table { name: "wrong", event: "E12", run: wrong };
        assert_eq!(run(&t, None), Err(String::from("a new copy has applied entry 1")));
    }
}
