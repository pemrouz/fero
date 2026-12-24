//! The plain model of notices and takes, and one copy that takes beside
//! it: a test applies the same entries to both, and what each take gives
//! must be the same (`tests/window.rs`, `tests/runs.rs`,
//! `tests/notices.rs`).

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};

use kernel::{Chunks, Effects, Entry, Group, GroupOpts, Input, Notice};
use wire::batch::{begin, read, seal, Head};
use wire::change::{put_change, Step, Type};
use wire::edit::{remove_at, set_at, Edit, Leaf};
use wire::record::{put_change_record, Body, Numbers};
use wire::value::by_value;
use wire::{Keys, Reader, Version};

use super::ask::{steps, v, S};
use super::bench::OPTS;
use super::fold::{one_a_row, Made, Noted};

/// One record: an update (a whole-row set when its path is empty) or a
/// remove (a whole row's when its path is empty), on the row of key `key`.
#[derive(Clone, Debug)]
pub struct Rec {
    pub key: Vec<u8>,
    pub path: Vec<S>,
    pub value: Option<Vec<u8>>,
}

/// A row a take gives to read again: its number, and its version and bytes
/// as the take before left it, or none.
pub type Reread = (u32, Option<(Version, Vec<u8>)>);

/// What a take gave.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Took {
    pub notices: Vec<Noted>,
    pub listened: bool,
    pub again: Vec<Reread>,
}

/// A row as the model keeps it: its number, version and bytes, none once
/// removed.
pub type Kept = (u32, Version, Option<Vec<u8>>);

/// The plain model: each record folded alone, with the notice it alone
/// would make, each row's bytes flag, and the rows as of the last take.
#[derive(Default)]
pub struct Model {
    pub rows: BTreeMap<Vec<u8>, Kept>,
    /// Whether bytes may sit in each row as applied, by key
    /// (`Place::bytes_applied`, which the judge's `shape-rule.3` reads).
    pub bytes: BTreeMap<Vec<u8>, bool>,
    made: u32,
    pub taken: BTreeMap<Vec<u8>, Kept>,
    pub window: Vec<Made>,
    pub listening: bool,
    next: Option<bool>,
    off: bool,
}

impl Model {
    /// Applies each record of an entry's bytes `data`, in turn.
    pub fn entry(&mut self, data: &[u8]) {
        for (rec, v, holds) in changes(data) {
            self.apply(&rec, v, holds);
        }
    }

    /// Applies one record at version `v`, whose value holds bytes if
    /// `holds`, and works out its notice.
    pub fn apply(&mut self, rec: &Rec, v: Version, holds: bool) {
        let whole = rec.path.is_empty();
        let ty = if rec.value.is_some() { Type::Update } else { Type::Remove };
        let (row, old) = match self.rows.get(&rec.key) {
            Some(&(row, _, ref b)) => (row, b.clone()),
            None if whole && rec.value.is_some() => {
                self.made += 1;
                (self.made - 1, None)
            }
            None => return,
        };
        // A row with a place: a whole set's or a whole remove's bytes say
        // alone whether bytes may sit in it, and a field record's add to
        // what was, whatever its edit does, even refused or on a row gone.
        let was = self.bytes.get(&rec.key).is_some_and(|&b| b);
        self.bytes.insert(rec.key.clone(), if whole { holds } else { holds || was });
        let (new, same) = match (&old, &rec.value) {
            (old, Some(value)) if whole => {
                // As `data` 5's lane reads a whole set: only a value held by
                // value can be the row as it was.
                let same =
                    old.as_ref().is_some_and(|o| by_value(value) && o.len() == value.len() && Leaf::Value(o).is(value));
                (Some(value.clone()), same)
            }
            (Some(_), None) if whole => (None, false),
            (None, _) => return,
            (Some(b), value) => {
                let path = steps(&rec.path);
                let mut out = Vec::new();
                let edit = match value {
                    Some(value) => set_at(b, &path[..], value, &mut out),
                    None => remove_at(b, &path[..], &mut out),
                };
                match edit {
                    // A refused edit changes nothing, not even the version.
                    Err(_) => return,
                    Ok(Edit::Same) => (Some(b.clone()), true),
                    Ok(Edit::Changed) => (Some(out), false),
                }
            }
        };
        let flags = ty.code() | if same { Notice::SAME } else { 0 } | if new.is_none() { Notice::GONE } else { 0 };
        self.window.push((flags, row, v));
        self.rows.insert(rec.key.clone(), (row, v, new));
    }

    pub fn listen(&mut self, on: bool) {
        self.next = Some(on);
        self.off |= !on;
    }

    /// A take: the window's notices, folded one a row (spec/SURFACE.md
    /// 5.15); or, when something listens at it and nothing listened at some
    /// moment since the take before, each row they named, once, in row
    /// number order, as the last take left it.
    pub fn take(&mut self) -> Took {
        let listened = self.listening;
        let window = core::mem::take(&mut self.window);
        let t = if self.next.unwrap_or(self.listening) && (self.off || !self.listening) {
            let named: BTreeSet<u32> = window.iter().map(|n| n.1).collect();
            let then = |row: u32| self.taken.values().find(|t| t.0 == row).and_then(|t| t.2.clone().map(|b| (t.1, b)));
            Took { notices: vec![], listened, again: named.into_iter().map(|row| (row, then(row))).collect() }
        } else {
            let by_row = |rows: &BTreeMap<Vec<u8>, Kept>| {
                rows.values().filter_map(|(row, _, b)| b.clone().map(|b| (*row, b))).collect()
            };
            let notices = one_a_row(&window, &by_row(&self.taken), &by_row(&self.rows), listened);
            Took { notices, listened, again: vec![] }
        };
        if let Some(on) = self.next.take() {
            self.listening = on;
        }
        self.off = false;
        self.taken = self.rows.clone();
        t
    }

    /// Each row there, applied: its key, version and bytes, in key order.
    pub fn here(&self) -> Vec<(Vec<u8>, Version, Vec<u8>)> {
        self.rows.iter().filter_map(|(k, (_, v, b))| b.clone().map(|b| (k.clone(), *v, b))).collect()
    }

    /// Each row's log-end facts on a follower, which are its applied ones:
    /// its key, version and presence, in key order.
    pub fn ends(&self) -> Vec<(Vec<u8>, Version, bool)> {
        self.rows.iter().map(|(k, (_, v, b))| (k.clone(), *v, b.is_some())).collect()
    }
}

/// What the take that wrote `fx` gave: each notice's flags, row, version,
/// bytes and bytes before, whether something listened, and the rows to
/// read again.
pub fn took(fx: &Effects) -> Took {
    let cut = |s: kernel::Span| fx.arena[usize::try_from(s.at).unwrap()..][..usize::try_from(s.len).unwrap()].to_vec();
    let mut before = fx.before.iter();
    let notices = fx
        .notices
        .iter()
        .map(|n| (n.flags, n.row, n.version, n.bytes.map(cut), n.before().then(|| cut(*before.next().unwrap()))))
        .collect();
    assert!(before.next().is_none(), "one span before a notice with bit 2");
    let again = fx.again.iter().map(|a| (a.row, a.before.map(|(v, s)| (v, cut(s))))).collect();
    Took { notices, listened: fx.listened, again }
}

/// One group on one copy, fed committed entries in order.
pub struct Copy {
    pub g: Group,
    pub c: Chunks,
    pub fx: Effects,
}

impl Copy {
    pub fn new(opts: &GroupOpts) -> Copy {
        Copy { g: super::group(opts), c: Chunks::new(), fx: Effects::new() }
    }

    /// Applies the committed entry `index` of bytes `data`: the records folded.
    pub fn apply(&mut self, index: u64, data: &[u8]) -> u32 {
        self.g.step(&mut self.c, Input::Apply(Entry { index, term: 1, data }), &mut self.fx);
        self.fx.made
    }

    pub fn listen(&mut self, on: bool) {
        self.g.step(&mut self.c, Input::Listen(on), &mut self.fx);
    }

    pub fn take(&mut self) -> Took {
        self.g.step(&mut self.c, Input::Take, &mut self.fx);
        took(&self.fx)
    }

    /// Row `key`'s version and bytes as of the last take.
    pub fn read(&self, key: &[u8]) -> Option<(Version, Vec<u8>)> {
        let mut out = Vec::new();
        self.g.read(&self.c, key, &mut out).map(|(v, b)| (v, b.to_vec()))
    }
}

/// An entry's bytes: `recs`, the first of sequence `base`, of term 1, all
/// in stream 1.
pub fn entry(base: u64, recs: &[Rec]) -> Vec<u8> {
    entry_in(base, recs, 0)
}

/// An entry's bytes: `recs`, the first of sequence `base`, of term 1. Its
/// records' streams: with `spread` 0 all stream 1; else streams 1 to 3 in
/// turn, `spread` records each, so a run's records may sit in several
/// streams. A record's number is its sequence, and its floor a little
/// below it, by an amount that moves from record to record.
pub fn entry_in(base: u64, recs: &[Rec], spread: u64) -> Vec<u8> {
    let mut out = Vec::new();
    begin(&mut out);
    for (seq, r) in (base..).zip(recs) {
        let mut bytes = Vec::new();
        let mut keys = Keys::new();
        let ty = if r.value.is_some() { Type::Update } else { Type::Remove };
        let mut rows = Reader::new(&r.key);
        let rows: Vec<Step<'_>> = rows.steps().unwrap().collect();
        put_change(&mut bytes, &rows, &steps(&r.path), None, r.value.as_deref());
        let change = Reader::new(&bytes).change(ty, false, &mut keys).unwrap();
        let stream = seq.checked_div(spread).map_or(1, |n| 1 + n % 3);
        let numbers = Numbers { stream, number: seq, floor: seq.saturating_sub(1 + seq * 7 % 6) };
        put_change_record(&mut out, seq, &numbers, &change);
    }
    let head = Head { resource: OPTS.resource, group: OPTS.group, term: 1, base, time: 0 };
    seal(&mut out, &head, u32::try_from(recs.len()).unwrap()).unwrap();
    out
}

/// The changes of an entry's bytes, each with its version and whether its
/// value holds bytes, as the model folds them.
pub fn changes(data: &[u8]) -> Vec<(Rec, Version, bool)> {
    let mut keys = Keys::new();
    let batch = read(data, &mut keys).unwrap();
    let mut out = Vec::new();
    for rec in batch.records() {
        let Body::Change { change, .. } = rec.body else { continue };
        let path = change.path().map(S::from).collect();
        let r = Rec { key: change.rows().bytes().to_vec(), path, value: change.value().map(<[u8]>::to_vec) };
        out.push((r, v(rec.seq), change.holds(wire::value::BYTES)));
    }
    out
}
