//! What the tables drive and read: the bench, the records, asks and batches
//! they give the door, written by hand with `wire`'s writers, and the facts
//! they want back.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::words::{RESOURCE, SLOTS};
use kernel::chunks::CHUNK;
use kernel::{Answer, Chunks, Effects, EndItem, Entry, Group, GroupOpts, Input, Reply, TableItem, Verdict};
use wire::ask::{put_ask_marked_write, put_ask_op_write, put_ask_write, AskParts, Guard, Item};
use wire::batch::{begin, seal, Head};
use wire::change::{put_change, put_steps, Step, Type};
use wire::op::Op;
use wire::record::{put_change_record, put_outcome_record, Numbers, Outcome};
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
    /// A new group of the tables' shape: their resource id, group 0, and two
    /// slots.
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

/// `Ok` when `good`, else what was wanted.
pub(super) fn want(good: bool, what: &str) -> Result<(), String> {
    if good {
        Ok(())
    } else {
        Err(String::from(what))
    }
}

/// One record of a table's batch, on the row `["p", row]`.
pub(super) enum Rec<'a> {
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
    /// number (the kernel's design, 3.2).
    Own(&'a Rec<'a>),
}

/// The text steps of `names`.
pub(super) fn steps<'a>(names: &[&'a str]) -> Vec<Step<'a>> {
    names.iter().map(|s| Step::Text(s)).collect()
}

/// A row key's bytes, as a place holds them: SHAPES 5.1's row-key list.
pub(super) fn key(row: &str) -> Vec<u8> {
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
pub(super) fn call_key(row: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, &steps(&[&call_part(row), row]));
    out
}

/// A value's bytes (SHAPES 4).
pub(super) fn bytes(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

/// An object of int fields.
pub(super) fn obj(fields: &[(&str, i32)]) -> Value {
    Value::Object(fields.iter().map(|&(k, n)| (String::from(k), Value::Int(n))).collect())
}

/// A batch of `recs` as a leader of `term` seals it, its first record at
/// offset `base`. Each record's sequence is its offset, so a row's version
/// after a record is (0, that offset). A record is in stream 1, numbered by
/// its sequence with floor 0, unless it is a handed-in write's.
pub(super) fn batch(term: u64, base: u64, recs: &[Rec<'_>]) -> Vec<u8> {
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
pub(super) fn apply(b: &mut Bench, index: u64, term: u64, data: &[u8]) {
    b.step(Input::Apply(Entry { index, term, data }));
}

/// `Ok` when the applied rows are `rows`, each a row's name, the sequence
/// of its version and its value, as a set; else what was wanted, and what
/// the group holds.
pub(super) fn want_rows(b: &Bench, rows: &[(&str, u64, Value)], what: &str) -> Result<(), String> {
    let mut held = Vec::new();
    b.g.rows(&b.chunks, &mut |k, v, val| held.push((k.to_vec(), v.epoch(), v.seq(), val.to_vec())));
    held.sort();
    let mut wanted: Vec<_> = rows.iter().map(|(r, seq, v)| (key(r), 0, *seq, bytes(v))).collect();
    wanted.sort();
    want(held == wanted, &format!("{what}: the rows are {held:?}"))
}

/// `Ok` when every place's log end is its applied version and presence: a
/// follower keeps no log-end facts apart from the applied ones.
pub(super) fn want_end_applied(b: &Bench, what: &str) -> Result<(), String> {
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
pub(super) struct Ask<'a> {
    pub(super) row: &'a str,
    pub(super) path: &'a [&'a str],
    /// The value set; `None` for a remove.
    pub(super) value: Option<Value>,
    /// The version guard's sequence, under epoch 0.
    pub(super) guard: Option<u64>,
    pub(super) number: u64,
    pub(super) before: u64,
    pub(super) floor: u64,
    pub(super) copy: u64,
    pub(super) stream: u64,
    /// Bit 6 of the write's kind byte: a deriver's marked write.
    pub(super) marked: bool,
    /// A deriver's bare mark to this output slot, in place of the write.
    pub(super) bare: Option<u16>,
    /// How many items the ask says it holds.
    pub(super) count: u64,
    /// An add whose operand is a text in place of the set: left out until the
    /// owner answers spec/SURFACE.md 7.3 item 11.
    pub(super) text_add: bool,
}

/// A write of `value` at the field path `path` (a whole-row set when it is
/// empty), numbered `number` right after `number - 1`.
pub(super) fn set<'a>(row: &'a str, path: &'a [&'a str], value: Value, number: u64) -> Ask<'a> {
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
        text_add: false,
    }
}

/// A remove at `path`, the whole row's when it is empty.
pub(super) fn remove<'a>(row: &'a str, path: &'a [&'a str], number: u64) -> Ask<'a> {
    Ask { value: None, ..set(row, path, Value::Null, number) }
}

impl Ask<'_> {
    pub(super) fn guard(self, seq: u64) -> Self {
        Ask { guard: Some(seq), ..self }
    }
    pub(super) fn copy(self, copy: u64) -> Self {
        Ask { copy, ..self }
    }
    pub(super) fn before(self, before: u64) -> Self {
        Ask { before, ..self }
    }
    pub(super) fn floor(self, floor: u64) -> Self {
        Ask { floor, ..self }
    }
    pub(super) fn stream(self, stream: u64) -> Self {
        Ask { stream, ..self }
    }
    pub(super) fn marked(self, marked: bool) -> Self {
        Ask { marked, ..self }
    }
    pub(super) fn count(self, count: u64) -> Self {
        Ask { count, ..self }
    }
    pub(super) fn text_add(self) -> Self {
        Ask { text_add: true, ..self }
    }

    /// The write's bytes (SHAPES 7.5 fields 14 and 15), bit 6 set when it
    /// is marked.
    pub(super) fn write(&self) -> Vec<u8> {
        let value = self.value.as_ref().map(bytes);
        let ty = if self.value.is_some() { Type::Update } else { Type::Remove };
        let guard = self.guard.map_or(Guard::None, |seq| Guard::Version(version(seq)));
        let (rows, path) = (steps(&["p", self.row]), steps(self.path));
        let mut out = Vec::new();
        if self.text_add {
            let text = bytes(&Value::Text("a".into()));
            put_ask_op_write(&mut out, self.marked, &rows, &path, &text, guard, Op::Add);
            return out;
        }
        let put = if self.marked { put_ask_marked_write } else { put_ask_write };
        put(&mut out, ty, &rows, &path, None, value.as_deref(), guard);
        out
    }
}

/// The version of sequence `seq` under epoch 0.
pub(super) fn version(seq: u64) -> Version {
    Version::new(0, seq).expect("a table's sequence is small")
}

/// Gives `asks` through the door in one step. Each answer's reply token
/// carries the ask's number.
pub(super) fn judge(b: &mut Bench, asks: &[Ask<'_>]) {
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
pub(super) type Said = (u64, u64, u8, Option<u64>, Option<u64>, bool);

pub(super) fn said(a: &Answer) -> Said {
    (a.reply.ask, a.copy, a.code, a.version.map(|v| v.seq()), a.current.map(|v| v.seq()), a.skipped)
}

/// Done, with the version of sequence `seq`.
pub(super) fn done(number: u64, copy: u64, seq: u64) -> Said {
    (number, copy, 0, Some(seq), None, false)
}

/// The answers the last step gave at once.
pub(super) fn now(b: &Bench) -> Vec<Said> {
    b.fx.answers.iter().map(said).collect()
}

/// Every answer waiting for a commit, in the order judged.
pub(super) fn waiting(b: &Bench) -> Vec<Said> {
    let mut out = Vec::new();
    b.g.waiting(&mut |a| out.push(said(&a)));
    out
}

/// The last step's verdicts.
pub(super) fn verdicts(b: &Bench) -> Vec<Verdict> {
    b.fx.judged.iter().map(|j| j.verdict).collect()
}

/// `Ok` when the last step's verdicts are `want` and its answers given at
/// once are `at_once`.
pub(super) fn want_judged(b: &Bench, want_v: &[Verdict], at_once: &[Said], what: &str) -> Result<(), String> {
    let got = verdicts(b);
    want(got == want_v, &format!("{what}: the verdicts are {got:?}"))?;
    let got = now(b);
    want(got == at_once, &format!("{what}: the answers given at once are {got:?}"))
}

/// `Ok` when the newest answers waiting are `last`.
pub(super) fn want_waiting(b: &Bench, last: &[Said], what: &str) -> Result<(), String> {
    let w = waiting(b);
    let tail = w.get(w.len().saturating_sub(last.len())..).unwrap_or_default();
    want(tail == last, &format!("{what}: the answers waiting end {tail:?}"))
}

/// The log-end facts of row `["p", row]`: its version's sequence, whether
/// it is there, and whether only the overlay holds it.
pub(super) fn end_row(b: &Bench, row: &str) -> Option<(u64, bool, bool)> {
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
pub(super) fn end_mark(b: &Bench) -> Option<u64> {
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

/// The slot of partition `p` in the tables' two slots.
pub(super) fn p_slot() -> u32 {
    u32::from(slot_of(b"p", 1))
}

/// How many records the open batch holds.
pub(super) fn records(b: &Bench) -> u32 {
    b.g.open().1
}

/// What the resets have reached so far, as PK7 counts it: the tail rows
/// they walked; the places read and written, each counted inside the one
/// way to it, whoever reaches it; and the streams the stream table handed
/// out and the slots whose sequences were read or written, each counted
/// inside its table.
pub(super) fn reached(b: &Bench) -> [u64; 5] {
    let t = b.g.tally();
    [t.reset_rows, b.chunks.reads(), b.chunks.writes(), t.streams_reached, t.slots_reached]
}

/// Stream 1's kept answer for `number` at the log end: the index of the
/// entry that holds its record, 0 while that has none.
pub(super) fn kept_index(b: &Bench, number: u64) -> Option<u64> {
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
pub(super) fn end_time(b: &Bench) -> Option<u64> {
    let mut found = None;
    b.g.log_end(&b.chunks, &mut |e| {
        if let EndItem::Time(t) = e {
            found = Some(t);
        }
    });
    found
}

/// Stream 1's applied mark, in the slot of partition `p`.
pub(super) fn applied_mark(b: &Bench) -> Option<u64> {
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
pub(super) fn gain(b: &mut Bench, term: u64) {
    b.step(Input::Gained { term, tail: &[] });
}

/// A gain of `term` with the log's tail `tail`: each entry past the
/// applied state, as its index, its term and its bytes.
pub(super) fn gain_on(b: &mut Bench, term: u64, tail: &[(u64, u64, &[u8])]) {
    let entries: Vec<Entry<'_>> = tail.iter().map(|&(index, term, data)| Entry { index, term, data }).collect();
    b.step(Input::Gained { term, tail: &entries });
}

/// The whole log end as a table compares two copies: each item, as a set.
pub(super) fn ends(b: &Bench) -> Vec<String> {
    let mut out = Vec::new();
    b.g.log_end(&b.chunks, &mut |e| out.push(format!("{e:?}")));
    out.sort();
    out
}

/// The log end as [`ends`] gives it, each key's facts without whether only
/// the overlay holds it: an apply moves a key from the overlay to its place
/// and leaves its facts as they were.
pub(super) fn facts(b: &Bench) -> Vec<String> {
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
pub(super) fn want_end_is_applied(b: &Bench, what: &str) -> Result<(), String> {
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
pub(super) fn sealed_parts(data: &[u8], what: &str) -> Result<(u64, u64, Vec<u8>), String> {
    let mut keys = Keys::new();
    let read = wire::batch::read(data, &mut keys).map_err(|why| format!("{what}: the batch does not read: {why:?}"))?;
    Ok((read.head().base, read.head().term, read.records_bytes().to_vec()))
}

/// Seals the open batch with `clock` and takes the sealed batch out of the
/// effects by swap, leaving a buffer of its room for the next seal (the
/// kernel's design, 2.4). Empty when the open batch held no record.
pub(super) fn seal_open(b: &mut Bench, clock: u64) -> Vec<u8> {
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
pub(super) fn seal_through(b: &mut Bench, index: u64, term: u64, clock: u64) -> (Vec<Said>, Vec<u8>) {
    let data = seal_open(b, clock);
    b.step(Input::Appended { index, term });
    b.step(Input::Committed { index });
    let sent = now(b);
    apply(b, index, term, &data);
    (sent, data)
}

/// Each applied row as a table compares two copies: key, version and
/// value, in the order places were given.
pub(super) fn rows_of(b: &Bench) -> Vec<(Vec<u8>, Version, Vec<u8>)> {
    let mut out = Vec::new();
    b.g.rows(&b.chunks, &mut |k, v, val| out.push((k.to_vec(), v, val.to_vec())));
    out
}

/// The applied tables as a table compares two copies.
pub(super) fn table_of(b: &Bench) -> Vec<TableItem> {
    let mut out = Vec::new();
    b.g.table(&mut |t| out.push(t));
    out
}
