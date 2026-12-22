//! A group's local snapshot's rows (spec/HEAL.md 2.10, "As built in the
//! kernel"; step G2's kernel half): each row a few copies of one group, a
//! cut, a load, an install or a trim, and what it must give. A row returns
//! `Err` naming what it found when the kernel gives something else, so a
//! planted mistake can be told by the rows it turns red
//! (`tests/snap_plants.rs`).
//!
//! A log is made by a leader that judges writes through the door, seals,
//! appends, commits and applies them; other copies apply its entries from
//! their bytes. A snapshot file is written by `wire`'s own writer from a
//! cut's pieces and tables, and read by `wire`'s reader, never by hand.

#![allow(dead_code)]

pub mod rows;

use alloc::collections::BTreeMap;

use kernel::index::Key;
use kernel::snap::{Cut, Load, Piece, Size};
use kernel::{Answer, Ask, CallAsk, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply, TableItem};
use wire::ask::{put_ask_write, AskParts, Guard, Item};
use wire::change::{put_steps, Step, Type};
use wire::file::Header;
use wire::slot::{slot_of, SLOT_MASK};
use wire::snapshot::{put_snapshot, read, Row, Snapshot};
use wire::tape;
use wire::value::{put_value, Value};
use wire::{Keys, Reader, Version};

/// What a row gives: nothing, or what it found.
pub type Said = Result<(), String>;

/// One row of the table.
pub type Case = fn() -> Said;

/// The group the rows cut: one group alone, holding every slot.
pub const OPTS: GroupOpts = GroupOpts { resource: [5; 16], group: 1, slots: 4096, held: (0, 4096), key: Key::FIXED };

/// The session the history ends in the middle of its log, its stream the
/// session's own.
pub const S: u64 = 1;

/// The writers' streams.
pub const WRITERS: [u64; 3] = [11, 12, 13];

/// Each entry of a log: its index, its term and its bytes.
pub type Log = Vec<(u64, u64, Vec<u8>)>;

/// What a write does to its row.
#[derive(Clone, Debug)]
pub enum Op {
    /// A whole-row set.
    Set(Value),
    /// A whole-row remove.
    Remove,
    /// A set of one field of the row.
    Field(&'static str, Value),
    /// A set of a field of a field of the row.
    Deep(&'static str, &'static str, Value),
}

/// One write: its row `[part, row]`, what it does, its stream, its number,
/// the number its writer used before in the row's slot, and its copy.
#[derive(Clone, Debug)]
pub struct W {
    pub part: String,
    pub row: String,
    pub op: Op,
    pub stream: u64,
    pub number: u64,
    pub before: u64,
    pub copy: u64,
}

impl W {
    /// Its row key's list, as the kernel keys a row (SHAPES 5.1 field 2).
    pub fn key(&self) -> Vec<u8> {
        key(&self.part, &self.row)
    }
}

/// A row key's list of two text steps.
pub fn key(part: &str, row: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_steps(&mut out, &[Step::Text(part), Step::Text(row)]);
    out
}

/// A row key's slot, as SHAPES 9 orders rows: its partition's.
pub fn slot(key: &[u8]) -> u16 {
    let steps = Reader::new(key).steps().expect("a row key reads");
    let payload = steps.payload().expect("a row key has a partition");
    slot_of(payload, SLOT_MASK)
}

/// A value's bytes.
pub fn bytes(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    put_value(&mut out, v);
    out
}

/// One copy of the group: its state, its chunks, its effects and the log
/// it holds.
pub struct Copy {
    pub o: GroupOpts,
    pub g: Group,
    pub c: Chunks,
    pub fx: Effects,
    pub term: Option<u64>,
    pub log: Log,
    /// The snapshot it was loaded from: its index and term.
    pub base: (u64, u64),
    pub keys: Keys,
}

/// The rule `tests/snap_plants.rs` switches off, if any, switched off
/// again after each group is made, since `common::group` switches every
/// rule on first.
#[cfg(feature = "switch")]
pub static OFF: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::new(None);

/// A group of `o`, made through `common`, with the plant's rule off again.
fn group(o: &GroupOpts) -> Group {
    let g = crate::common::group(o);
    #[cfg(feature = "switch")]
    if let Some(id) = *OFF.lock().unwrap_or_else(std::sync::PoisonError::into_inner) {
        rule::switch_off(id);
    }
    g
}

impl Copy {
    /// A copy with nothing applied.
    pub fn new(o: &GroupOpts) -> Copy {
        Copy {
            o: *o,
            g: group(o),
            c: Chunks::new(),
            fx: Effects::new(),
            term: None,
            log: Vec::new(),
            base: (0, 0),
            keys: Keys::new(),
        }
    }

    /// A copy that leads in term 1, with nothing to fold.
    pub fn leader(o: &GroupOpts) -> Copy {
        let mut x = Copy::new(o);
        x.gain(1);
        x
    }

    /// The copy gains leadership in `term`, with no tail.
    pub fn gain(&mut self, term: u64) {
        self.step(Input::Gained { term, tail: &[] });
        self.term = Some(term);
    }

    pub fn step(&mut self, i: Input<'_>) {
        self.g.step(&mut self.c, i, &mut self.fx);
    }

    /// The term of the entry at `index`: from the log, or the base's.
    pub fn term_at(&self, index: u64) -> u64 {
        if index == self.base.0 {
            return self.base.1;
        }
        self.log.iter().find(|e| e.0 == index).map_or(0, |e| e.1)
    }

    /// Feeds the lapse of `session`.
    pub fn feed(&mut self, session: u64) {
        self.step(Input::Lapsed { session });
    }

    /// Judges `ws` in one step: the answers that went at once.
    pub fn judge(&mut self, ws: &[W]) -> Vec<Answer> {
        let all: Vec<Vec<u8>> = ws
            .iter()
            .map(|w| {
                let rows = [Step::Text(&w.part), Step::Text(&w.row)];
                let mut out = Vec::new();
                match &w.op {
                    Op::Set(v) => put_ask_write(&mut out, Type::Update, &rows, &[], None, Some(&bytes(v)), Guard::None),
                    Op::Remove => put_ask_write(&mut out, Type::Remove, &rows, &[], None, None, Guard::None),
                    Op::Field(f, v) => {
                        put_ask_write(
                            &mut out,
                            Type::Update,
                            &rows,
                            &[Step::Text(f)],
                            None,
                            Some(&bytes(v)),
                            Guard::None,
                        );
                    }
                    Op::Deep(f, g, v) => {
                        put_ask_write(
                            &mut out,
                            Type::Update,
                            &rows,
                            &[Step::Text(f), Step::Text(g)],
                            None,
                            Some(&bytes(v)),
                            Guard::None,
                        );
                    }
                }
                out
            })
            .collect();
        let mut keys = Keys::new();
        let list: Vec<Ask<'_>> = ws
            .iter()
            .zip(&all)
            .map(|(w, b)| {
                let write = Reader::new(b).ask_write(&mut keys).expect("a test's write reads");
                let parts = AskParts {
                    stream: w.stream,
                    number: w.number,
                    floor: w.number.saturating_sub(2),
                    copy: w.copy,
                    before: w.before,
                    count: 1,
                    item: Item::Write(write),
                };
                Ask { reply: Reply { link: 3, tag: 4, ask: w.number, session: w.stream }, parts }
            })
            .collect();
        self.step(Input::Asks(&list));
        self.fx.answers.clone()
    }

    /// Judges a call of `stream`'s `number` to row `row` of partition
    /// `part`, its `copy`th copy: the answers that went at once.
    pub fn call(&mut self, part: &str, row: &str, stream: u64, number: u64, copy: u64) -> Vec<Answer> {
        let mut rows = Vec::new();
        put_steps(&mut rows, &[Step::Text(part), Step::Text(row)]);
        let ask = CallAsk {
            reply: Reply { link: 3, tag: 4, ask: number, session: stream },
            stream,
            number,
            floor: number.saturating_sub(2),
            copy,
            before: number - 1,
            rows: Reader::new(&rows).steps().expect("a test's row key reads strictly"),
        };
        self.step(Input::Call(ask));
        self.fx.answers.clone()
    }

    /// Judges `ws`, seals at `clock`, appends, commits and applies the
    /// batch, handing it to `cut` first if one is open: its index, none
    /// when the batch holds no record.
    pub fn write(&mut self, ws: &[W], clock: u64, cut: Option<&mut Cut>) -> Option<u64> {
        self.judge(ws);
        self.log_batch(clock, cut)
    }

    /// Seals what the copy judged at `clock`, appends, commits and applies
    /// the batch, handing it to `cut` first if one is open: its index,
    /// none when the batch holds no record.
    pub fn log_batch(&mut self, clock: u64, cut: Option<&mut Cut>) -> Option<u64> {
        self.step(Input::Seal { clock });
        let data = core::mem::take(&mut self.fx.batch);
        if data.is_empty() {
            return None;
        }
        let index = self.last() + 1;
        let term = self.term.expect("a copy that writes leads");
        self.step(Input::Appended { index, term });
        self.log.push((index, term, data));
        self.step(Input::Committed { index });
        let e = self.log.last().cloned().expect("just appended");
        self.apply_entry(&e, cut);
        Some(index)
    }

    /// The last index in its log, or its base.
    pub fn last(&self) -> u64 {
        self.log.last().map_or(self.base.0, |e| e.0)
    }

    /// Applies entry `e`, handing it to `cut` first if one is open, as Node
    /// does: with the mark the cut's read gives, as `Opened`.
    pub fn apply_entry(&mut self, e: &(u64, u64, Vec<u8>), cut: Option<&mut Cut>) {
        let entry = Entry { index: e.0, term: e.1, data: &e.2 };
        let mark = match cut {
            Some(cut) => cut.keep(&self.g, &self.c, entry, None, &mut self.keys),
            None => None,
        };
        match mark {
            Some(m) => self.g.step(&mut self.c, Input::Opened(entry, m), &mut self.fx),
            None => self.g.step(&mut self.c, Input::Apply(entry), &mut self.fx),
        }
        if !self.log.iter().any(|x| x.0 == e.0) {
            self.log.push(e.clone());
        }
    }

    /// Applies each entry of `log` from `from` to `to`, as a follower.
    pub fn follow(&mut self, log: &Log, from: u64, to: u64) {
        for e in log.iter().filter(|e| e.0 >= from && e.0 <= to) {
            self.apply_entry(e, None);
        }
    }

    /// Its rows applied now, sorted as SHAPES 9 orders them.
    pub fn rows(&self) -> Vec<(Vec<u8>, Version, Vec<u8>)> {
        let mut out = Vec::new();
        self.g.rows(&self.c, &mut |k, v, b| out.push((k.to_vec(), v, b.to_vec())));
        out.sort_by(|a, b| (slot(&a.0), &a.0).cmp(&(slot(&b.0), &b.0)));
        out
    }

    /// Its applied tables, sorted.
    pub fn table(&self) -> Vec<TableItem> {
        let mut out = Vec::new();
        self.g.table(&mut |t| out.push(t));
        out.sort();
        out
    }

    /// A row as of the last take: its version and value.
    pub fn read(&self, key: &[u8]) -> Option<(Version, Vec<u8>)> {
        let mut out = Vec::new();
        self.g.read(&self.c, key, &mut out).map(|(v, b)| (v, b.to_vec()))
    }
}

/// A seeded history: `batches` batches of one to four writes from three
/// writers, sets of every kind of value (long rows among them), removes,
/// sets again and field sets, over keys in several slots, two of them
/// sharing a long prefix; and, in the middle, session [`S`]'s lapse, ended
/// in the log. Each batch is sealed at a rising clock.
/// A write that would be refused at once, which logs nothing and so
/// leaves its writer's next number a gap, is never made: a remove or a
/// field set goes only to a row there, a field set only to an object.
pub struct Script {
    rng: u64,
    numbers: [u64; 3],
    clock: u64,
    made: u32,
    /// The rows there, and whether each is an object.
    there: BTreeMap<(String, String), bool>,
    /// Each writer's last number in each slot: a stream is a slot's.
    last: BTreeMap<(u64, u16), u64>,
}

impl Script {
    pub fn new(seed: u64) -> Script {
        Script {
            rng: seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1,
            numbers: [0; 3],
            clock: 1_000,
            made: 0,
            there: BTreeMap::new(),
            last: BTreeMap::new(),
        }
    }

    fn next(&mut self) -> u64 {
        // xorshift64*.
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        self.rng.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 16
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    /// A value of one of six kinds.
    pub fn value(&mut self) -> Value {
        let n = self.below(1_000);
        match self.below(6) {
            0 => Value::Int(i32::try_from(n).unwrap_or(0)),
            1 => Value::Text(format!("t{n}")),
            2 => Value::Text("long ".repeat(60) + &n.to_string()),
            3 => Value::Bytes(vec![u8::try_from(n % 251).unwrap_or(0); 20]),
            4 => Value::Object(vec![("f".into(), Value::Int(7)), ("b".into(), Value::Bytes(vec![1, 2, 3]))]),
            _ => Value::Array(vec![Value::Int(1), Value::Text(format!("a{n}"))]),
        }
    }

    /// A row: a short key in one of eight partitions, or a long one in
    /// partition `p` whose rows share 30 bytes.
    pub fn row(&mut self, rows: u64) -> (String, String) {
        let n = self.below(rows);
        if self.below(4) == 0 {
            ("p".into(), format!("row-with-a-long-common-prefix-{n:04}"))
        } else {
            let part = ["a", "b", "c", "d", "e", "f", "g", "h"][usize::try_from(self.below(8)).unwrap_or(0)];
            (part.into(), format!("r{n}"))
        }
    }

    /// One batch's writes, over `rows` rows a partition.
    pub fn batch(&mut self, rows: u64) -> Vec<W> {
        let count = 1 + self.below(4);
        (0..count)
            .map(|_| {
                let w = usize::try_from(self.below(3)).unwrap_or(0);
                self.numbers[w] += 1;
                let (part, row) = self.row(rows);
                let at = (part.clone(), row.clone());
                let op = match (self.below(6), self.there.get(&at).copied()) {
                    (0, Some(_)) => Op::Remove,
                    (1, Some(true)) => Op::Field("f", Value::Int(i32::try_from(self.below(100)).unwrap_or(0))),
                    _ => Op::Set(self.value()),
                };
                match &op {
                    Op::Remove => {
                        self.there.remove(&at);
                    }
                    Op::Set(v) => {
                        self.there.insert(at, matches!(v, Value::Object(_)));
                    }
                    Op::Field(..) | Op::Deep(..) => {}
                }
                let (stream, number) = (WRITERS[w], self.numbers[w]);
                let before = self.last.insert((stream, slot(&key(&part, &row))), number).unwrap_or(0);
                W { part, row, op, stream, number, before, copy: 0 }
            })
            .collect()
    }

    /// Runs `batches` batches on the leader `l`, handing each to `cut` if
    /// one is open; session [`S`] lapses at the middle one.
    pub fn run(&mut self, l: &mut Copy, batches: u32, rows: u64, mut cut: Option<&mut Cut>) {
        for b in 0..batches {
            self.clock += 1 + self.below(50);
            if self.made == 0 && b == batches / 2 {
                self.made = 1;
                l.feed(S);
                let end = W {
                    part: "a".into(),
                    row: "r0".into(),
                    op: Op::Set(Value::Int(1)),
                    stream: S,
                    number: 1,
                    before: 0,
                    copy: 0,
                };
                l.write(&[end], self.clock, cut.as_deref_mut());
                continue;
            }
            let ws = self.batch(rows);
            l.write(&ws, self.clock, cut.as_deref_mut());
        }
    }
}

/// A leader with `batches` batches of the seeded history applied.
pub fn history(seed: u64, batches: u32) -> Copy {
    let mut l = Copy::leader(&OPTS);
    Script::new(seed).run(&mut l, batches, 40, None);
    l
}

/// A follower of `o` that applied `log` up to `to`.
pub fn follower(o: &GroupOpts, log: &Log, to: u64) -> Copy {
    let mut f = Copy::new(o);
    f.follow(log, 1, to);
    f
}

/// One row of a cut, owned.
pub type Owned = (Vec<u8>, Version, Vec<u8>);

/// A cut of `x`'s group read whole, a piece of `size` a step: its rows,
/// and each piece's row count and bytes.
pub struct Cutted {
    pub cut: Cut,
    pub rows: Vec<Owned>,
    pub pieces: Vec<(u32, u64)>,
    pub steps: u32,
}

/// Cuts `x` whole, in pieces of `size`.
pub fn cut_whole(x: &Copy, size: Size) -> Cutted {
    let mut cut = Cut::open(&x.g);
    let mut piece = Piece::new();
    let mut rows = Vec::new();
    let mut pieces = Vec::new();
    let mut steps = 0;
    loop {
        piece.clear();
        let done = cut.piece(&x.g, &x.c, size, &mut piece);
        steps += 1;
        assert!(steps < 10_000_000, "a cut that never ends");
        if !piece.is_empty() {
            pieces.push((piece.len(), piece.bytes()));
        }
        rows.extend(piece.rows().map(|r| (r.key.to_vec(), r.version, r.bytes.to_vec())));
        if done {
            break;
        }
    }
    Cutted { cut, rows, pieces, steps }
}

/// The snapshot file of a cut's rows and tables, written by `wire`.
pub fn file(o: &GroupOpts, cut: &Cut, term: u64, rows: &[Owned]) -> Vec<u8> {
    let t = cut.tables();
    let streams = t.streams();
    let s = Snapshot {
        header: Header { epoch: 1, member: [9; 16] },
        group: tape::Group { resource: o.resource, group: o.group },
        index: cut.index(),
        term,
        voters: &[1, 2, 3],
        learners: &[],
        cursor: t.cursor(),
        streams: &streams,
        writer_time: t.writer_time(),
        sessions: t.sessions(),
        lapsed: t.lapsed(),
        leases: t.leases(),
    };
    let mut out = Vec::new();
    put_snapshot(&mut out, &s, rows.iter().map(|(key, version, bytes)| Row { key, version: *version, bytes }));
    out
}

/// `x`'s snapshot file at its applied index, cut in pieces of `size`.
pub fn snapshot(x: &Copy, size: Size) -> Vec<u8> {
    let c = cut_whole(x, size);
    file(&x.o, &c.cut, x.term_at(c.cut.index()), &c.rows)
}

/// A new copy of `o` loaded from the snapshot `bytes`, a piece of `size` a
/// step.
pub fn loaded(o: &GroupOpts, bytes: &[u8], size: Size) -> Result<Copy, String> {
    let s = read(bytes).map_err(|e| format!("the snapshot does not read: {e:?}"))?;
    let mut x = Copy::new(o);
    let mut load = Load::begin(&mut x.g, &s);
    let mut rows = s.rows();
    let mut steps = 0u32;
    while !load.piece(&mut x.g, &mut x.c, &mut rows, size) {
        steps += 1;
        if steps > 10_000_000 {
            return Err("a load that never ends".into());
        }
    }
    x.base = (s.index, s.term);
    Ok(x)
}

/// `Err` naming `what` unless `a` equals `b`.
pub fn same<T: PartialEq + core::fmt::Debug>(a: T, b: T, what: &str) -> Said {
    if a == b {
        Ok(())
    } else {
        Err(format!("{what}: {a:?} against {b:?}"))
    }
}

/// `Err` naming `what` unless the two files hold the same bytes; the
/// first byte they differ at.
pub fn same_bytes(a: &[u8], b: &[u8], what: &str) -> Said {
    if a == b {
        return Ok(());
    }
    let at = a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
    Err(format!("{what}: {} and {} bytes, first differ at byte {at}", a.len(), b.len()))
}

/// `Err` naming `what` unless `ok`.
pub fn check(ok: bool, what: &str) -> Said {
    if ok {
        Ok(())
    } else {
        Err(what.to_string())
    }
}

/// Runs `f`, which must panic: `Err` if it returns.
pub fn panics(f: impl FnOnce(), what: &str) -> Said {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(core::panic::AssertUnwindSafe(f));
    std::panic::set_hook(hook);
    check(r.is_err(), what)
}
